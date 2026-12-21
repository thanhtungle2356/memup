use crate::db::{daily_batches_collection, settings_collection, words_collection};
use crate::llm::router::LlmRouter;
use crate::models::{settings::APP_SETTINGS_ID, AppSettings, DailyBatch, Word, WordStatus};
use crate::services::{
    enrichment::enrich_batch,
    generator::{accept_generated_words, generate_words},
};
use crate::taxonomy::{topic_codes, Cefr};
use bson::{doc, oid::ObjectId};
use chrono::{Datelike, NaiveDate, Utc};
use chrono_tz::Tz;
use futures::TryStreamExt;
use mongodb::Database;
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use tracing::warn;

#[derive(Debug, Error)]
pub enum DailyError {
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[error("invalid target CEFR in settings: {0}")]
    InvalidSettings(String),
}

#[derive(Debug, Clone)]
pub struct TodayBatchResult {
    pub date: String,
    pub settings: AppSettings,
    pub words: Vec<Word>,
}

/// Pure 4-tier candidate selection algorithm (testable without MongoDB).
///
/// Tiers:
/// 1. `cefr == target_cefr`, `tracks` contains `track`, `topics` intersects `focus_topics` (skipped if `focus_topics` is empty)
/// 2. `cefr == target_cefr`, `tracks` contains `track`
/// 3. `cefr < target_cefr` (fill gaps), any track
/// 4. `cefr == target_cefr`, any track
///
/// Within each tier, sorts by source (`memrise` -> `ai_generated` -> `manual` -> `prepedu`),
/// then `source_order` ascending, then `created_at` ascending.
pub fn select_daily_candidates(
    candidates: &[Word],
    excluded_ids: &HashSet<ObjectId>,
    settings: &AppSettings,
) -> Vec<Word> {
    let target = settings.daily_new_words as usize;
    if target == 0 {
        return Vec::new();
    }
    let Some(target_cefr) = Cefr::parse(&settings.target_cefr) else {
        return Vec::new();
    };
    let track = settings.track.trim().to_ascii_lowercase();
    let focus: HashSet<&str> = settings.focus_topics.iter().map(|s| s.as_str()).collect();

    let eligible: Vec<&Word> = candidates
        .iter()
        .filter(|w| {
            w.status == WordStatus::Queued
                && w.labeled
                && w.id.is_some_and(|id| !excluded_ids.contains(&id))
                && w.cefr.as_deref().and_then(Cefr::parse).is_some()
        })
        .collect();

    let mut chosen: Vec<Word> = Vec::with_capacity(target);
    let mut chosen_ids: HashSet<ObjectId> = HashSet::new();

    for tier in 1..=4u8 {
        if chosen.len() >= target {
            break;
        }
        if tier == 1 && focus.is_empty() {
            continue;
        }

        let mut tier_matches: Vec<&Word> = eligible
            .iter()
            .copied()
            .filter(|w| {
                let id = w.id.expect("filtered above");
                if chosen_ids.contains(&id) {
                    return false;
                }
                let word_cefr = w
                    .cefr
                    .as_deref()
                    .and_then(Cefr::parse)
                    .expect("filtered above");
                let has_track = w.tracks.iter().any(|t| t == &track);
                let has_focus = w.topics.iter().any(|t| focus.contains(t.as_str()));

                match tier {
                    1 => word_cefr == target_cefr && has_track && has_focus,
                    2 => word_cefr == target_cefr && has_track,
                    3 => word_cefr < target_cefr,
                    4 => word_cefr == target_cefr,
                    _ => false,
                }
            })
            .collect();

        tier_matches.sort_by(|a, b| {
            a.source
                .daily_priority()
                .cmp(&b.source.daily_priority())
                .then_with(|| {
                    a.source_order
                        .unwrap_or(i64::MAX)
                        .cmp(&b.source_order.unwrap_or(i64::MAX))
                })
                .then_with(|| a.created_at.cmp(&b.created_at))
        });

        for w in tier_matches {
            if chosen.len() >= target {
                break;
            }
            let id = w.id.expect("filtered above");
            if chosen_ids.insert(id) {
                chosen.push(w.clone());
            }
        }
    }

    chosen
}

/// Pick the topic (from `focus_topics`, or all taxonomy topics if empty) with the fewest
/// eligible queued words matching `target_cefr` and not present in `excluded_ids`.
/// When multiple topics tie for the lowest count, rotates deterministically by day
/// (`date.ordinal() % tied.len()`).
pub fn pick_sparsest_topic(
    queued_words: &[Word],
    focus_topics: &[String],
    target_cefr: Cefr,
    excluded_ids: &HashSet<ObjectId>,
    date: NaiveDate,
) -> String {
    let pool: Vec<&str> = if focus_topics.is_empty() {
        topic_codes()
    } else {
        focus_topics.iter().map(|s| s.as_str()).collect()
    };

    let mut counts: HashMap<&str, usize> = pool.iter().map(|&t| (t, 0)).collect();
    for w in queued_words {
        if w.status != WordStatus::Queued {
            continue;
        }
        if w.cefr.as_deref().and_then(Cefr::parse) != Some(target_cefr) {
            continue;
        }
        if w.id.is_some_and(|id| excluded_ids.contains(&id)) {
            continue;
        }
        for topic in &w.topics {
            if let Some(c) = counts.get_mut(topic.as_str()) {
                *c += 1;
            }
        }
    }

    let Some(min_count) = pool.iter().map(|t| *counts.get(t).unwrap_or(&0)).min() else {
        return "daily_life".to_string();
    };
    let tied: Vec<&str> = pool
        .into_iter()
        .filter(|t| *counts.get(t).unwrap_or(&0) == min_count)
        .collect();
    if tied.is_empty() {
        return "daily_life".to_string();
    }

    let idx = (date.ordinal() as usize) % tied.len();
    tied[idx].to_string()
}

pub fn today_date_string(tz: Tz) -> String {
    Utc::now().with_timezone(&tz).format("%Y-%m-%d").to_string()
}

pub async fn get_or_create_today_batch(
    db: &Database,
    llm: &LlmRouter,
    tz: Tz,
    default_settings: &AppSettings,
) -> Result<TodayBatchResult, DailyError> {
    let today_date = Utc::now().with_timezone(&tz).date_naive();
    let date = today_date.format("%Y-%m-%d").to_string();
    let batches_coll = daily_batches_collection(db);
    let settings = settings_collection(db)
        .find_one(doc! { "_id": APP_SETTINGS_ID })
        .await?
        .unwrap_or_else(|| default_settings.clone());

    if let Some(existing_batch) = batches_coll.find_one(doc! { "date": &date }).await? {
        let words = load_and_enrich_batch_words(db, llm, &existing_batch.word_ids).await?;
        return Ok(TodayBatchResult {
            date,
            settings,
            words,
        });
    }

    // Gather all word IDs already used in previous daily batches.
    let past_batches: Vec<DailyBatch> = batches_coll.find(doc! {}).await?.try_collect().await?;
    let mut excluded_ids: HashSet<ObjectId> = HashSet::new();
    for b in past_batches {
        for id in b.word_ids {
            excluded_ids.insert(id);
        }
    }

    let words_coll = words_collection(db);
    let mut candidates: Vec<Word> = words_coll
        .find(doc! { "status": "queued", "labeled": true })
        .await?
        .try_collect()
        .await?;

    let mut selected = select_daily_candidates(&candidates, &excluded_ids, &settings);
    let mut auto_generated = 0u32;

    if selected.len() < settings.daily_new_words as usize {
        if let Some(target_cefr) = Cefr::parse(&settings.target_cefr) {
            let missing = settings.daily_new_words as usize - selected.len();
            let gen_count = missing.clamp(5, 20);
            let topic = pick_sparsest_topic(
                &candidates,
                &settings.focus_topics,
                target_cefr,
                &excluded_ids,
                today_date,
            );
            auto_generated = 1;

            match generate_words(db, llm, target_cefr, &settings.track, &topic, gen_count).await {
                Ok(generated) if !generated.is_empty() => {
                    if let Err(err) =
                        accept_generated_words(db, &generated, false, default_settings).await
                    {
                        warn!(error = %err, "auto-accept of generated words failed");
                    } else {
                        candidates = words_coll
                            .find(doc! { "status": "queued", "labeled": true })
                            .await?
                            .try_collect()
                            .await?;
                        selected = select_daily_candidates(&candidates, &excluded_ids, &settings);
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    warn!(error = %err, "auto-generation for daily batch failed; returning available words");
                }
            }
        }
    }

    let word_ids: Vec<ObjectId> = selected.iter().filter_map(|w| w.id).collect();
    let new_batch = DailyBatch {
        date: date.clone(),
        word_ids: word_ids.clone(),
        auto_generated,
        created_at: Utc::now(),
    };

    // Handle concurrent creation race via unique `date` index.
    let final_ids = match batches_coll.insert_one(&new_batch).await {
        Ok(_) => word_ids,
        Err(err) => {
            if let Some(winner) = batches_coll.find_one(doc! { "date": &date }).await? {
                winner.word_ids
            } else {
                return Err(DailyError::Mongo(err));
            }
        }
    };

    let words = load_and_enrich_batch_words(db, llm, &final_ids).await?;
    Ok(TodayBatchResult {
        date,
        settings,
        words,
    })
}

async fn load_and_enrich_batch_words(
    db: &Database,
    llm: &LlmRouter,
    word_ids: &[ObjectId],
) -> Result<Vec<Word>, DailyError> {
    if word_ids.is_empty() {
        return Ok(Vec::new());
    }

    // Lazy enrich any un-enriched words (errors are swallowed inside enrich_batch).
    let _ = enrich_batch(db, llm, word_ids).await;

    let words_coll = words_collection(db);
    let docs: Vec<Word> = words_coll
        .find(doc! { "_id": { "$in": word_ids } })
        .await?
        .try_collect()
        .await?;

    let mut by_id: HashMap<ObjectId, Word> = docs
        .into_iter()
        .filter_map(|w| w.id.map(|id| (id, w)))
        .collect();

    Ok(word_ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CefrSource, WordSource};
    use crate::taxonomy::normalize_word_key;

    fn make_candidate(
        word: &str,
        cefr: &str,
        tracks: &[&str],
        topics: &[&str],
        source: WordSource,
        order: Option<i64>,
        labeled: bool,
    ) -> Word {
        let now = Utc::now();
        Word {
            id: Some(ObjectId::new()),
            word: word.to_string(),
            word_key: normalize_word_key(word),
            lemma: None,
            ipa: None,
            meaning_vi: "nghĩa".to_string(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: Some(cefr.to_string()),
            cefr_source: Some(CefrSource::Ai),
            tracks: tracks.iter().map(|s| s.to_string()).collect(),
            topics: topics.iter().map(|s| s.to_string()).collect(),
            audio_url: None,
            source,
            source_ref: None,
            source_order: order,
            memrise: None,
            status: WordStatus::Queued,
            labeled,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        }
    }

    fn test_settings(n: u32, cefr: &str, track: &str, focus: &[&str]) -> AppSettings {
        AppSettings {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: n,
            target_cefr: cefr.to_string(),
            track: track.to_string(),
            focus_topics: focus.iter().map(|s| s.to_string()).collect(),
            accent: "us".to_string(),
            audio_source: "memrise".to_string(),
            daily_review_cap: 50,
            session_chunk: 5,
            new_patterns_per_day: 1,
            pattern_session_size: 10,
            ai_grading_daily_cap: 60,
            min_words_per_new_pattern: 3,
        }
    }

    #[test]
    fn selects_across_tiers_and_orders_by_source_priority() {
        let w_prep_t1 = make_candidate(
            "t1_prep",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            Some(1),
            true,
        );
        let w_mem_t1 = make_candidate(
            "t1_mem",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Memrise,
            None,
            true,
        );
        let w_ai_t1 = make_candidate(
            "t1_ai",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::AiGenerated,
            None,
            true,
        );
        let w_t2 = make_candidate(
            "t2_word",
            "A2",
            &["general"],
            &["health"],
            WordSource::Memrise,
            None,
            true,
        );
        let w_t3 = make_candidate(
            "t3_lower",
            "A1",
            &["toeic"],
            &["health"],
            WordSource::Prepedu,
            Some(2),
            true,
        );
        let w_t4 = make_candidate(
            "t4_other_track",
            "A2",
            &["ielts"],
            &["academic"],
            WordSource::Prepedu,
            Some(3),
            true,
        );
        let w_unlabeled = make_candidate(
            "unlabeled",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Memrise,
            None,
            false,
        );
        let w_past = make_candidate(
            "past_batch",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Memrise,
            None,
            true,
        );

        let excluded: HashSet<ObjectId> = [w_past.id.unwrap()].into_iter().collect();
        let candidates = vec![
            w_prep_t1,
            w_mem_t1,
            w_ai_t1,
            w_t2,
            w_t3,
            w_t4,
            w_unlabeled,
            w_past,
        ];

        let settings = test_settings(6, "A2", "general", &["food_drink"]);
        let picked = select_daily_candidates(&candidates, &excluded, &settings);
        let names: Vec<&str> = picked.iter().map(|w| w.word.as_str()).collect();

        assert_eq!(
            names,
            vec![
                "t1_mem",
                "t1_ai",
                "t1_prep",
                "t2_word",
                "t3_lower",
                "t4_other_track"
            ]
        );
    }

    #[test]
    fn picks_sparsest_topic_from_focus_topics() {
        let w1 = make_candidate(
            "a",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );
        let w2 = make_candidate(
            "b",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );
        let w3 = make_candidate(
            "c",
            "A2",
            &["general"],
            &["travel"],
            WordSource::Prepedu,
            None,
            true,
        );
        let date = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let topic = pick_sparsest_topic(
            &[w1, w2, w3],
            &["food_drink".to_string(), "travel".to_string()],
            Cefr::A2,
            &HashSet::new(),
            date,
        );
        assert_eq!(topic, "travel");
    }

    #[test]
    fn pick_sparsest_topic_rotates_tied_topics_by_day_ordinal() {
        let focus = vec![
            "food_drink".to_string(),
            "travel".to_string(),
            "health".to_string(),
        ];
        // All 3 topics tie at count = 0.
        // 2026-01-01 -> ordinal 1 -> 1 % 3 = 1 ("travel")
        // 2026-01-02 -> ordinal 2 -> 2 % 3 = 2 ("health")
        // 2026-01-03 -> ordinal 3 -> 3 % 3 = 0 ("food_drink")
        let d1 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();

        assert_eq!(
            pick_sparsest_topic(&[], &focus, Cefr::A2, &HashSet::new(), d1),
            "travel"
        );
        assert_eq!(
            pick_sparsest_topic(&[], &focus, Cefr::A2, &HashSet::new(), d2),
            "health"
        );
        assert_eq!(
            pick_sparsest_topic(&[], &focus, Cefr::A2, &HashSet::new(), d3),
            "food_drink"
        );
    }

    #[test]
    fn pick_sparsest_topic_ignores_other_cefr_and_excluded_ids() {
        // food_drink has 1 eligible A2 word, plus 2 B1 words and 2 excluded A2 words (must be ignored).
        let food_a2 = make_candidate(
            "bread",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );
        let food_b1_1 = make_candidate(
            "cuisine",
            "B1",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );
        let food_b1_2 = make_candidate(
            "beverage",
            "B1",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );
        let food_excluded = make_candidate(
            "soup",
            "A2",
            &["general"],
            &["food_drink"],
            WordSource::Prepedu,
            None,
            true,
        );

        // travel has 2 eligible A2 words -> food_drink (1) is sparser than travel (2).
        let travel_a2_1 = make_candidate(
            "ticket",
            "A2",
            &["general"],
            &["travel"],
            WordSource::Prepedu,
            None,
            true,
        );
        let travel_a2_2 = make_candidate(
            "hotel",
            "A2",
            &["general"],
            &["travel"],
            WordSource::Prepedu,
            None,
            true,
        );

        let excluded: HashSet<ObjectId> = [food_excluded.id.unwrap()].into_iter().collect();
        let date = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let topic = pick_sparsest_topic(
            &[
                food_a2,
                food_b1_1,
                food_b1_2,
                food_excluded,
                travel_a2_1,
                travel_a2_2,
            ],
            &["food_drink".to_string(), "travel".to_string()],
            Cefr::A2,
            &excluded,
            date,
        );
        assert_eq!(topic, "food_drink");
    }
}
