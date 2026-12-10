use crate::db::words_collection;
use crate::llm::{json::parse_json, router::LlmRouter, LlmError};
use crate::models::{CefrSource, Word, WordSource};
use crate::services::LEXICOGRAPHER_SYSTEM_PROMPT;
use crate::taxonomy::{
    filter_valid_topics, filter_valid_tracks, normalize_word_key, topic_codes, Cefr, TRACKS,
};
use bson::doc;
use chrono::Utc;
use futures::TryStreamExt;
use mongodb::{options::FindOptions, Database};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use thiserror::Error;
use tracing::warn;

pub const LABEL_BATCH_SIZE: usize = 50;

#[derive(Debug, Error)]
pub enum LabelingError {
    #[error("LLM error: {0}")]
    Llm(#[from] LlmError),
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[error("bson error: {0}")]
    Bson(#[from] bson::ser::Error),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LabelItem {
    pub word: String,
    pub cefr: String,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub topics: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct LabelResponse {
    #[serde(default)]
    items: Vec<LabelItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedLabel {
    pub word_key: String,
    pub cefr_to_set: Option<String>,
    pub tracks: Vec<String>,
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LabelReport {
    pub requested: usize,
    pub labeled: usize,
    pub skipped: usize,
    pub rate_limited: bool,
    pub remaining: usize,
}

pub fn build_label_prompt(words: &[Word]) -> String {
    let tracks = TRACKS.join(", ");
    let topics = topic_codes().join(", ");
    let words_list = words
        .iter()
        .map(|w| {
            let meaning = if !w.meaning_vi.is_empty() {
                w.meaning_vi.as_str()
            } else {
                w.definition_en.as_deref().unwrap_or("")
            };
            let current_cefr = w.cefr.as_deref().unwrap_or("");
            format!("{} | {} | {}", w.word, meaning, current_cefr)
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "Label each word. Return for each:\n\
         - word: exactly as given\n\
         - cefr: one of A1, A2, B1, B2, C1, C2 (the level at which learners usually meet the most common sense)\n\
         - tracks: 1-3 of [{tracks}]\n\
         - topics: 1-2 of [{topics}]\n\n\
         Words (word | meaning or definition | current cefr if known):\n\
         {words_list}\n\n\
         JSON shape: {{\"items\": [{{\"word\": \"\", \"cefr\": \"\", \"tracks\": [], \"topics\": []}}]}}"
    )
}

/// Pure validation of raw LLM label items against the batch of sent words.
pub fn validate_label_items(sent_words: &[Word], raw_items: Vec<LabelItem>) -> Vec<ValidatedLabel> {
    let sent_map: HashMap<String, &Word> = sent_words
        .iter()
        .map(|w| (normalize_word_key(&w.word), w))
        .collect();

    let mut seen = HashMap::new();
    let mut out = Vec::new();

    for item in raw_items {
        let key = normalize_word_key(&item.word);
        let Some(existing) = sent_map.get(&key) else {
            continue;
        };
        if seen.contains_key(&key) {
            continue;
        }
        let Some(parsed_cefr) = Cefr::parse(&item.cefr) else {
            continue;
        };

        let mut tracks = filter_valid_tracks(&item.tracks);
        if tracks.is_empty() {
            tracks.push("general".to_string());
        } else if tracks.len() > 3 {
            tracks.truncate(3);
        }

        let topics = filter_valid_topics(&item.topics, Some(2));

        // Preserve Memrise and manual CEFR; only set CEFR when source is None or AI.
        let can_update_cefr = matches!(existing.cefr_source, None | Some(CefrSource::Ai));
        let cefr_to_set = if can_update_cefr {
            Some(parsed_cefr.as_str().to_string())
        } else {
            None
        };

        seen.insert(key.clone(), ());
        out.push(ValidatedLabel {
            word_key: existing.word_key.clone(),
            cefr_to_set,
            tracks,
            topics,
        });
    }

    out
}

/// Label a small slice of words (e.g., 1 manually added word or a batch up to 50).
pub async fn label_batch(
    db: &Database,
    llm: &LlmRouter,
    words: &[Word],
) -> Result<LabelReport, LabelingError> {
    let mut report = LabelReport {
        requested: words.len(),
        ..Default::default()
    };
    if words.is_empty() {
        return Ok(report);
    }

    let coll = words_collection(db);
    let prompt = build_label_prompt(words);
    let completion = llm
        .complete(LEXICOGRAPHER_SYSTEM_PROMPT, &prompt, true)
        .await?;
    let parsed: LabelResponse = parse_json(&completion.text)?;
    let validated = validate_label_items(words, parsed.items);

    for item in &validated {
        let mut set_doc = doc! {
            "tracks": &item.tracks,
            "topics": &item.topics,
            "labeled": true,
            "updated_at": bson::to_bson(&Utc::now())?,
        };
        if let Some(cefr) = &item.cefr_to_set {
            set_doc.insert("cefr", cefr);
            set_doc.insert("cefr_source", "ai");
        }
        coll.update_one(
            doc! { "word_key": &item.word_key },
            doc! { "$set": set_doc },
        )
        .await?;
        report.labeled += 1;
    }

    report.skipped = words.len().saturating_sub(report.labeled);
    Ok(report)
}

/// CLI bulk labeling loop: processes unlabeled non-skip words in chunks of 50 with a 5s pause.
pub async fn run_cli_labeling(
    db: &Database,
    llm: &LlmRouter,
    limit: usize,
    source_filter: Option<WordSource>,
    sleep_secs: u64,
) -> Result<LabelReport, LabelingError> {
    let coll = words_collection(db);
    let mut filter = doc! {
        "labeled": false,
        "status": { "$ne": "skip" }
    };
    if let Some(src) = source_filter {
        filter.insert("source", src.as_str());
    }

    let opts = FindOptions::builder().limit(limit as i64).build();
    let words: Vec<Word> = coll
        .find(filter)
        .with_options(opts)
        .await?
        .try_collect()
        .await?;

    let mut total = LabelReport {
        requested: words.len(),
        remaining: words.len(),
        ..Default::default()
    };

    let chunks: Vec<&[Word]> = words.chunks(LABEL_BATCH_SIZE).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        match label_batch(db, llm, chunk).await {
            Ok(batch_rep) => {
                total.labeled += batch_rep.labeled;
                total.skipped += batch_rep.skipped;
                total.remaining = total.remaining.saturating_sub(chunk.len());
                println!(
                    "Batch {}/{}: labeled={} skipped={} remaining={}",
                    idx + 1,
                    chunks.len(),
                    batch_rep.labeled,
                    batch_rep.skipped,
                    total.remaining
                );
            }
            Err(LabelingError::Llm(LlmError::RateLimited)) => {
                warn!("all LLM providers rate limited; stopping bulk labeling");
                total.rate_limited = true;
                break;
            }
            Err(err) => {
                warn!(error = %err, "batch labeling error; continuing to next batch");
                total.skipped += chunk.len();
                total.remaining = total.remaining.saturating_sub(chunk.len());
            }
        }

        if idx + 1 < chunks.len() && sleep_secs > 0 {
            tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
        }
    }

    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::WordStatus;

    fn make_word(word: &str, cefr: Option<&str>, cefr_source: Option<CefrSource>) -> Word {
        let now = Utc::now();
        Word {
            id: None,
            word: word.to_string(),
            word_key: normalize_word_key(word),
            lemma: None,
            ipa: None,
            meaning_vi: String::new(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: cefr.map(ToString::to_string),
            cefr_source,
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Prepedu,
            source_ref: None,
            source_order: None,
            memrise: None,
            status: WordStatus::Queued,
            labeled: false,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn validates_labels_filters_unknown_taxonomy_and_preserves_memrise_cefr() {
        let sent = vec![
            make_word("invoice", None, None),
            make_word("ticket", Some("A1"), Some(CefrSource::Memrise)),
            make_word("coffee", None, None),
        ];

        let raw_json = r#"{
            "items": [
                {
                    "word": "invoice",
                    "cefr": "b1",
                    "tracks": ["toeic", "invalid_track"],
                    "topics": ["work_office", "money", "extra_topic", "fake"]
                },
                {
                    "word": "ticket",
                    "cefr": "B2",
                    "tracks": [],
                    "topics": ["travel"]
                },
                {
                    "word": "coffee",
                    "cefr": "Z9",
                    "tracks": ["general"],
                    "topics": ["food_drink"]
                },
                {
                    "word": "hallucinated",
                    "cefr": "A1",
                    "tracks": ["general"],
                    "topics": ["daily_life"]
                }
            ]
        }"#;

        let parsed: LabelResponse = parse_json(raw_json).unwrap();
        let validated = validate_label_items(&sent, parsed.items);

        assert_eq!(validated.len(), 2);

        // invoice: AI CEFR applied, invalid track stripped, topics capped at 2
        assert_eq!(validated[0].word_key, "invoice");
        assert_eq!(validated[0].cefr_to_set.as_deref(), Some("B1"));
        assert_eq!(validated[0].tracks, vec!["toeic"]);
        assert_eq!(validated[0].topics, vec!["work_office", "money"]);

        // ticket: Memrise CEFR NOT overwritten, empty tracks defaults to ["general"]
        assert_eq!(validated[1].word_key, "ticket");
        assert_eq!(validated[1].cefr_to_set, None);
        assert_eq!(validated[1].tracks, vec!["general"]);
        assert_eq!(validated[1].topics, vec!["travel"]);
    }
}
