use crate::db::words_collection;
use crate::models::{Word, WordStatus};
use crate::taxonomy::{normalize_word_key, Cefr};
use bson::doc;
use futures::TryStreamExt;
use mongodb::{options::FindOptions, Database};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const DISTRACTOR_COUNT: usize = 3;
pub const MAX_CANDIDATE_POOL: i64 = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distractors {
    pub meanings_vi: Vec<String>,
    pub words: Vec<String>,
}

fn normalize_meaning(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn effective_lemma(w: &Word) -> String {
    w.lemma
        .as_deref()
        .map(normalize_word_key)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| w.word_key.clone())
}

/// Deterministic FNV-1a hash used to vary distractor selection per target word without RNG.
fn deterministic_tie_key(target_key: &str, candidate_key: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in target_key
        .as_bytes()
        .iter()
        .chain(b"|")
        .chain(candidate_key.as_bytes())
    {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Pure distractor selector for a single target word given a pool of candidate words.
///
/// Rules (Sprint 2 v1.1, Section 2.5 & Section 9.3):
/// - Candidate must not be `skip` and must have non-empty `meaning_display()`.
/// - Excludes the target word itself, same `lemma`, and candidates with the same normalized meaning.
/// - Prioritizes same `pos` (when target has `pos`) and same or adjacent CEFR (`±1`).
/// - Returns `None` if fewer than 3 distinct distractors can be formed.
pub fn build_for(word: &Word, candidates: &[Word]) -> Option<Distractors> {
    let target_meaning_norm = word.meaning_display().map(normalize_meaning);
    let target_lemma = effective_lemma(word);
    let target_pos = word
        .pos
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let target_cefr = word.cefr.as_deref().and_then(Cefr::parse);

    let mut ranked: Vec<(u8, u64, &Word, String, String)> = Vec::new();

    for c in candidates {
        if c.status == WordStatus::Skip {
            continue;
        }
        let Some(meaning) = c.meaning_display() else {
            continue;
        };
        if c.word_key == word.word_key {
            continue;
        }
        let cand_lemma = effective_lemma(c);
        if cand_lemma == target_lemma {
            continue;
        }
        let cand_meaning_norm = normalize_meaning(meaning);
        if cand_meaning_norm.is_empty() {
            continue;
        }
        if target_meaning_norm.as_deref() == Some(cand_meaning_norm.as_str()) {
            continue;
        }

        let cand_pos = c
            .pos
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let cand_cefr = c.cefr.as_deref().and_then(Cefr::parse);
        let cefr_dist = match (target_cefr, cand_cefr) {
            (Some(t), Some(cc)) => t.distance(cc),
            _ => u8::MAX,
        };

        let tier = match &target_pos {
            Some(tp) => {
                let same_pos = cand_pos.as_deref() == Some(tp.as_str());
                match (same_pos, cefr_dist) {
                    (true, 0) => 0,
                    (true, 1) => 1,
                    (true, _) => 2,
                    (false, 0) => 3,
                    (false, 1) => 4,
                    (false, _) => 5,
                }
            }
            // When target has no `pos`, ignore `pos` and prioritize CEFR ±1 only.
            None => match cefr_dist {
                0 => 0,
                1 => 1,
                _ => 2,
            },
        };

        let tie = deterministic_tie_key(&word.word_key, &c.word_key);
        ranked.push((tier, tie, c, meaning.to_string(), cand_meaning_norm));
    }

    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut meanings_vi = Vec::with_capacity(DISTRACTOR_COUNT);
    let mut words = Vec::with_capacity(DISTRACTOR_COUNT);
    let mut seen_meanings = HashSet::new();
    let mut seen_words = HashSet::new();
    let mut seen_lemmas = HashSet::new();

    for (_, _, c, meaning, meaning_norm) in ranked {
        let cand_lemma = effective_lemma(c);
        if !seen_words.contains(&c.word_key)
            && !seen_lemmas.contains(&cand_lemma)
            && !seen_meanings.contains(&meaning_norm)
        {
            seen_words.insert(c.word_key.clone());
            seen_lemmas.insert(cand_lemma);
            seen_meanings.insert(meaning_norm);
            meanings_vi.push(meaning);
            words.push(c.word.clone());
            if meanings_vi.len() == DISTRACTOR_COUNT {
                break;
            }
        }
    }

    if meanings_vi.len() < DISTRACTOR_COUNT {
        return None;
    }

    Some(Distractors { meanings_vi, words })
}

/// Load a single shared pool of distractor candidates from MongoDB for an entire batch of words.
pub async fn load_distractor_candidates(
    db: &Database,
    target_words: &[Word],
) -> Result<Vec<Word>, mongodb::error::Error> {
    let coll = words_collection(db);

    let meaning_non_empty = doc! {
        "$or": [
            { "meaning_vi": { "$nin": [bson::Bson::Null, ""] } },
            { "meaning_vi_ai": { "$nin": [bson::Bson::Null, ""] } },
        ]
    };

    let mut cefr_set: HashSet<&'static str> = HashSet::new();
    for w in target_words {
        if let Some(c) = w.cefr.as_deref().and_then(Cefr::parse) {
            for lvl in Cefr::ALL {
                if lvl.distance(c) <= 1 {
                    cefr_set.insert(lvl.as_str());
                }
            }
        }
    }

    let mut scoped_filter = doc! {
        "status": { "$ne": "skip" },
        "$and": [meaning_non_empty.clone()],
    };
    if !cefr_set.is_empty() {
        let cefrs: Vec<&str> = cefr_set.into_iter().collect();
        scoped_filter.insert("cefr", doc! { "$in": cefrs });
    }

    let opts = FindOptions::builder().limit(MAX_CANDIDATE_POOL).build();
    let mut pool: Vec<Word> = coll
        .find(scoped_filter)
        .with_options(opts)
        .await?
        .try_collect()
        .await?;

    // If scoped pool is small, top up from any non-skip word with a Vietnamese meaning.
    if pool.len() < 40 {
        let fallback_filter = doc! {
            "status": { "$ne": "skip" },
            "$and": [meaning_non_empty],
        };
        let fallback_opts = FindOptions::builder().limit(MAX_CANDIDATE_POOL).build();
        let extra: Vec<Word> = coll
            .find(fallback_filter)
            .with_options(fallback_opts)
            .await?
            .try_collect()
            .await?;

        let mut seen: HashSet<String> = pool.iter().map(|w| w.word_key.clone()).collect();
        for w in extra {
            if seen.insert(w.word_key.clone()) {
                pool.push(w);
                if pool.len() >= MAX_CANDIDATE_POOL as usize {
                    break;
                }
            }
        }
    }

    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::WordSource;
    use chrono::Utc;

    fn mk(
        word: &str,
        lemma: Option<&str>,
        pos: Option<&str>,
        cefr: Option<&str>,
        meaning_vi: &str,
        status: WordStatus,
    ) -> Word {
        let now = Utc::now();
        Word {
            id: None,
            word: word.to_string(),
            word_key: normalize_word_key(word),
            lemma: lemma.map(ToString::to_string),
            ipa: None,
            meaning_vi: meaning_vi.to_string(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: pos.map(ToString::to_string),
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: cefr.map(ToString::to_string),
            cefr_source: None,
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Prepedu,
            source_ref: None,
            source_order: None,
            memrise: None,
            status,
            labeled: true,
            enriched: true,
            enrich_attempts: 1,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn builds_three_unique_distractors_prioritizing_same_pos_and_filtering_bad_entries() {
        let target = mk(
            "run",
            Some("run"),
            Some("verb"),
            Some("A1"),
            "chạy",
            WordStatus::Queued,
        );

        let candidates = vec![
            // Same word -> excluded
            mk(
                "run",
                Some("run"),
                Some("verb"),
                Some("A1"),
                "chạy",
                WordStatus::Queued,
            ),
            // Same lemma -> excluded
            mk(
                "running",
                Some("run"),
                Some("verb"),
                Some("A1"),
                "đang chạy",
                WordStatus::Queued,
            ),
            // Same meaning -> excluded
            mk(
                "sprint",
                Some("sprint"),
                Some("verb"),
                Some("A2"),
                " Chạy! ",
                WordStatus::Queued,
            ),
            // Skip status -> excluded
            mk(
                "jump",
                Some("jump"),
                Some("verb"),
                Some("A1"),
                "nhảy",
                WordStatus::Skip,
            ),
            // Empty meaning -> excluded
            mk(
                "walk",
                Some("walk"),
                Some("verb"),
                Some("A1"),
                "   ",
                WordStatus::Queued,
            ),
            // 3 valid same-POS verbs (should beat nouns)
            mk(
                "eat",
                Some("eat"),
                Some("verb"),
                Some("A1"),
                "ăn",
                WordStatus::Queued,
            ),
            mk(
                "sleep",
                Some("sleep"),
                Some("verb"),
                Some("A1"),
                "ngủ",
                WordStatus::Queued,
            ),
            mk(
                "drink",
                Some("drink"),
                Some("verb"),
                Some("A2"),
                "uống",
                WordStatus::Queued,
            ),
            // Duplicate meaning with "ăn" -> must not appear twice
            mk(
                "dine",
                Some("dine"),
                Some("verb"),
                Some("A2"),
                "ăn",
                WordStatus::Queued,
            ),
            // Different POS (noun) -> lower priority than verbs
            mk(
                "apple",
                Some("apple"),
                Some("noun"),
                Some("A1"),
                "quả táo",
                WordStatus::Queued,
            ),
        ];

        let d = build_for(&target, &candidates).expect("should build 3 distractors");
        assert_eq!(d.meanings_vi.len(), 3);
        assert_eq!(d.words.len(), 3);

        // Must prioritize the 3 verbs over "apple"
        assert!(!d.words.contains(&"apple".to_string()));
        assert!(!d.words.contains(&"run".to_string()));
        assert!(!d.words.contains(&"running".to_string()));
        assert!(!d.words.contains(&"sprint".to_string()));
        assert!(!d.words.contains(&"jump".to_string()));
        assert!(!d.words.contains(&"walk".to_string()));

        // No duplicate meanings
        let uniq_m: HashSet<&String> = d.meanings_vi.iter().collect();
        assert_eq!(uniq_m.len(), 3);
    }

    #[test]
    fn returns_none_when_fewer_than_three_valid_candidates() {
        let target = mk(
            "book",
            Some("book"),
            Some("noun"),
            Some("A1"),
            "quyển sách",
            WordStatus::Queued,
        );
        let candidates = vec![
            mk(
                "pen",
                Some("pen"),
                Some("noun"),
                Some("A1"),
                "cây bút",
                WordStatus::Queued,
            ),
            mk(
                "desk",
                Some("desk"),
                Some("noun"),
                Some("A1"),
                "cái bàn",
                WordStatus::Queued,
            ),
        ];
        assert_eq!(build_for(&target, &candidates), None);
    }

    #[test]
    fn target_without_pos_prioritizes_adjacent_cefr() {
        let target = mk("ticket", None, None, Some("A1"), "vé", WordStatus::Queued);
        let candidates = vec![
            mk(
                "a1_word",
                None,
                Some("noun"),
                Some("A1"),
                "nghĩa 1",
                WordStatus::Queued,
            ),
            mk(
                "a2_word",
                None,
                Some("verb"),
                Some("A2"),
                "nghĩa 2",
                WordStatus::Queued,
            ),
            mk(
                "a1_word2",
                None,
                Some("adjective"),
                Some("A1"),
                "nghĩa 3",
                WordStatus::Queued,
            ),
            mk(
                "c2_word",
                None,
                Some("noun"),
                Some("C2"),
                "nghĩa 4",
                WordStatus::Queued,
            ),
        ];
        let d = build_for(&target, &candidates).expect("should pick 3 closest CEFR");
        assert!(!d.words.contains(&"c2_word".to_string()));
    }
}
