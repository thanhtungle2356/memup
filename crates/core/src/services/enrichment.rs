use crate::db::{patterns_collection, words_collection};
use crate::importers::prepedu::normalize_ipa;
use crate::llm::{json::parse_json, router::LlmRouter};
use crate::models::{CefrSource, ExampleSentence, Pattern, Word};
use crate::seed::patterns::default_patterns;
use crate::services::LEXICOGRAPHER_SYSTEM_PROMPT;
use crate::taxonomy::{
    filter_valid_topics, filter_valid_tracks, is_valid_pos, normalize_word_key, topic_codes, Cefr,
    TRACKS,
};
use bson::{doc, oid::ObjectId};
use chrono::Utc;
use futures::TryStreamExt;
use mongodb::Database;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tracing::warn;

pub const ENRICH_BATCH_SIZE: usize = 10;
pub const MAX_ENRICH_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EnrichedItem {
    pub word: String,
    #[serde(default)]
    pub lemma: String,
    #[serde(default)]
    pub pos: String,
    #[serde(default)]
    pub ipa: String,
    #[serde(default)]
    pub meaning_vi: String,
    #[serde(default)]
    pub examples: Vec<ExampleSentence>,
    #[serde(default)]
    pub collocations: Vec<String>,
    #[serde(default)]
    pub fit_patterns: Vec<String>,
    #[serde(default)]
    pub cefr: Option<String>,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub topics: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct EnrichedListResponse {
    #[serde(default)]
    pub items: Vec<EnrichedItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedEnrichedItem {
    pub word: String,
    pub word_key: String,
    pub lemma: String,
    pub pos: String,
    pub ipa: String,
    pub meaning_vi: String,
    pub examples: Vec<ExampleSentence>,
    pub collocations: Vec<String>,
    pub fit_patterns: Vec<String>,
    pub cefr: Option<Cefr>,
    pub tracks: Vec<String>,
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct EnrichReport {
    pub requested: usize,
    pub enriched: usize,
    pub failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn format_patterns_for_prompt(patterns: &[Pattern]) -> String {
    patterns
        .iter()
        .map(|p| format!("{}: {}", p.code, p.structure))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn build_enrich_prompt(words: &[Word], patterns: &[Pattern]) -> String {
    let cefr_guide = Cefr::full_guide();
    let tracks = TRACKS.join(", ");
    let topics = topic_codes().join(", ");
    let patterns_list = format_patterns_for_prompt(patterns);

    let words_list = words
        .iter()
        .map(|w| {
            format!(
                "{} | {} | {} | {} | {}",
                w.word,
                w.ipa.as_deref().unwrap_or(""),
                w.meaning_vi,
                w.definition_en.as_deref().unwrap_or(""),
                w.cefr.as_deref().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "Enrich these words for a learner. For each word return:\n\
         - word: exactly as given\n\
         - lemma: base form\n\
         - pos: one of noun, verb, adjective, adverb, preposition, conjunction, pronoun, determiner, phrase, other\n\
         - ipa: American IPA wrapped in slashes\n\
         - meaning_vi: short Vietnamese meaning of the most common sense\n\
         - examples: 2 items {{en, vi}}, following the level guide for the word's CEFR level:\n\
           * examples[0]: a natural sentence using the word, NOT constrained by the patterns below\n\
           * examples[1]: use a pattern from Patterns below ONLY if it sounds genuinely natural; otherwise write another natural sentence\n\
         - collocations: 2-3 common collocations\n\
         - fit_patterns: codes of all patterns below that this word can be used with in a natural sentence (broad sense, not limited to examples[1]; can be empty)\n\
         - cefr, tracks, topics: as in the allowed lists\n\n\
         Level guide:\n\
         {cefr_guide}\n\
         Allowed tracks: [{tracks}]\n\
         Allowed topics: [{topics}]\n\
         Patterns:\n\
         {patterns_list}\n\n\
         Words (word | current IPA | meaning_vi | definition_en | cefr):\n\
         {words_list}\n\n\
         JSON shape: {{\"items\": [ {{...}}, ... ]}}"
    )
}

/// Shared pure validator used by both enrichment (T1.5) and word generation (T1.6).
pub fn validate_enriched_item(
    item: EnrichedItem,
    valid_pattern_codes: &HashSet<String>,
) -> Option<ValidatedEnrichedItem> {
    let word = item.word.split_whitespace().collect::<Vec<_>>().join(" ");
    let word_key = normalize_word_key(&word);
    if word_key.is_empty() {
        return None;
    }

    let pos = item.pos.trim().to_ascii_lowercase();
    if !is_valid_pos(&pos) {
        return None;
    }

    let ipa = normalize_ipa(&item.ipa)?;

    let meaning_vi = item.meaning_vi.trim().to_string();
    if meaning_vi.is_empty() {
        return None;
    }

    let lemma_clean = normalize_word_key(&item.lemma);
    let lemma = if lemma_clean.is_empty() {
        word_key.clone()
    } else {
        lemma_clean
    };

    let examples: Vec<ExampleSentence> = item
        .examples
        .into_iter()
        .filter_map(|ex| {
            let en = ex.en.trim().to_string();
            let vi = ex.vi.trim().to_string();
            if en.is_empty() || vi.is_empty() {
                None
            } else {
                Some(ExampleSentence { en, vi })
            }
        })
        .take(2)
        .collect();
    if examples.len() < 2 {
        return None;
    }

    let collocations: Vec<String> = item
        .collocations
        .into_iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .take(3)
        .collect();

    let mut seen_patterns = HashSet::new();
    let fit_patterns: Vec<String> = item
        .fit_patterns
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| valid_pattern_codes.contains(p) && seen_patterns.insert(p.clone()))
        .collect();

    let cefr = item.cefr.as_deref().and_then(Cefr::parse);
    let mut tracks = filter_valid_tracks(&item.tracks);
    if tracks.len() > 3 {
        tracks.truncate(3);
    }
    let topics = filter_valid_topics(&item.topics, Some(2));

    Some(ValidatedEnrichedItem {
        word,
        word_key,
        lemma,
        pos,
        ipa,
        meaning_vi,
        examples,
        collocations,
        fit_patterns,
        cefr,
        tracks,
        topics,
    })
}

/// Match and validate enriched LLM output against the words that were sent.
pub fn validate_enrichment_batch(
    sent_words: &[Word],
    raw_items: Vec<EnrichedItem>,
    valid_pattern_codes: &HashSet<String>,
) -> HashMap<String, ValidatedEnrichedItem> {
    let sent_keys: HashSet<String> = sent_words
        .iter()
        .map(|w| normalize_word_key(&w.word))
        .collect();

    let mut out = HashMap::new();
    for item in raw_items {
        let Some(valid) = validate_enriched_item(item, valid_pattern_codes) else {
            continue;
        };
        if sent_keys.contains(&valid.word_key) && !out.contains_key(&valid.word_key) {
            out.insert(valid.word_key.clone(), valid);
        }
    }
    out
}

pub async fn load_patterns_or_default(db: &Database) -> Vec<Pattern> {
    match patterns_collection(db).find(doc! {}).await {
        Ok(cursor) => match cursor.try_collect::<Vec<Pattern>>().await {
            Ok(list) if !list.is_empty() => list,
            _ => default_patterns(),
        },
        Err(_) => default_patterns(),
    }
}

/// Build the MongoDB query filter for selecting words eligible for enrichment.
/// Automatic enrichment enforces `enrich_attempts < MAX_ENRICH_ATTEMPTS`;
/// manual retry (`bypass_attempt_limit = true`) omits the attempts cap.
pub fn build_enrich_filter(word_ids: &[ObjectId], bypass_attempt_limit: bool) -> bson::Document {
    let mut filter = doc! {
        "_id": { "$in": word_ids },
        "enriched": false,
    };
    if !bypass_attempt_limit {
        filter.insert("enrich_attempts", doc! { "$lt": MAX_ENRICH_ATTEMPTS });
    }
    filter
}

/// Lazy enrichment for a list of word IDs (automatic flow: enforces `enrich_attempts < 3`).
/// Never throws on LLM failure; returns a report.
pub async fn enrich_batch(db: &Database, llm: &LlmRouter, word_ids: &[ObjectId]) -> EnrichReport {
    enrich_batch_with_options(db, llm, word_ids, false).await
}

/// Manual enrichment trigger (`POST /api/words/enrich`): resets `enrich_attempts = 0`
/// for the requested un-enriched IDs and bypasses the `enrich_attempts < 3` cap.
pub async fn enrich_batch_manual(
    db: &Database,
    llm: &LlmRouter,
    word_ids: &[ObjectId],
) -> EnrichReport {
    enrich_batch_with_options(db, llm, word_ids, true).await
}

async fn enrich_batch_with_options(
    db: &Database,
    llm: &LlmRouter,
    word_ids: &[ObjectId],
    bypass_attempt_limit: bool,
) -> EnrichReport {
    let mut report = EnrichReport {
        requested: word_ids.len(),
        ..Default::default()
    };
    if word_ids.is_empty() {
        return report;
    }

    let coll = words_collection(db);
    if bypass_attempt_limit {
        if let Err(e) = coll
            .update_many(
                doc! { "_id": { "$in": word_ids }, "enriched": false },
                doc! { "$set": { "enrich_attempts": 0u32 } },
            )
            .await
        {
            report.error = Some(format!("failed resetting enrich_attempts: {e}"));
            return report;
        }
    }

    let filter = build_enrich_filter(word_ids, bypass_attempt_limit);

    let words: Vec<Word> = match coll.find(filter).await {
        Ok(cursor) => match cursor.try_collect().await {
            Ok(list) => list,
            Err(e) => {
                report.error = Some(format!("failed reading words to enrich: {e}"));
                return report;
            }
        },
        Err(e) => {
            report.error = Some(format!("failed querying words to enrich: {e}"));
            return report;
        }
    };

    report.requested = words.len();
    if words.is_empty() {
        return report;
    }

    let patterns = load_patterns_or_default(db).await;
    let valid_codes: HashSet<String> = patterns.iter().map(|p| p.code.clone()).collect();

    for chunk in words.chunks(ENRICH_BATCH_SIZE) {
        let prompt = build_enrich_prompt(chunk, &patterns);
        let raw_text = match llm
            .complete(LEXICOGRAPHER_SYSTEM_PROMPT, &prompt, true)
            .await
        {
            Ok(c) => c.text,
            Err(err) => {
                warn!(error = %err, "enrichment LLM call failed");
                report.failed += chunk.len();
                report.error = Some(err.to_string());
                continue;
            }
        };

        let parsed: EnrichedListResponse = match parse_json(&raw_text) {
            Ok(p) => p,
            Err(err) => {
                warn!(error = %err, "enrichment JSON parse failed");
                report.failed += chunk.len();
                report.error = Some(err.to_string());
                for w in chunk {
                    let _ = coll
                        .update_one(
                            doc! { "word_key": &w.word_key },
                            doc! { "$inc": { "enrich_attempts": 1 } },
                        )
                        .await;
                }
                continue;
            }
        };

        let validated_map = validate_enrichment_batch(chunk, parsed.items, &valid_codes);

        for word in chunk {
            let key = normalize_word_key(&word.word);
            if let Some(valid) = validated_map.get(&key) {
                let Ok(examples_bson) = bson::to_bson(&valid.examples) else {
                    report.failed += 1;
                    continue;
                };
                let Ok(now_bson) = bson::to_bson(&Utc::now()) else {
                    report.failed += 1;
                    continue;
                };

                let mut set_doc = doc! {
                    "pos": &valid.pos,
                    "ipa": &valid.ipa,
                    "examples": examples_bson,
                    "collocations": &valid.collocations,
                    "fit_patterns": &valid.fit_patterns,
                    "lemma": &valid.lemma,
                    "meaning_vi_ai": &valid.meaning_vi,
                    "enriched": true,
                    "updated_at": now_bson,
                };

                if word.meaning_vi.trim().is_empty() {
                    set_doc.insert("meaning_vi", &valid.meaning_vi);
                }

                if !word.labeled {
                    let tracks = if valid.tracks.is_empty() {
                        vec!["general".to_string()]
                    } else {
                        valid.tracks.clone()
                    };
                    set_doc.insert("tracks", tracks);
                    set_doc.insert("topics", &valid.topics);
                    set_doc.insert("labeled", true);
                    if let Some(cefr) = valid.cefr {
                        if matches!(word.cefr_source, None | Some(CefrSource::Ai)) {
                            set_doc.insert("cefr", cefr.as_str());
                            set_doc.insert("cefr_source", "ai");
                        }
                    }
                }

                match coll
                    .update_one(
                        doc! { "word_key": &word.word_key },
                        doc! { "$set": set_doc, "$inc": { "enrich_attempts": 1 } },
                    )
                    .await
                {
                    Ok(_) => report.enriched += 1,
                    Err(e) => {
                        warn!(word = %word.word, error = %e, "failed saving enriched word");
                        report.failed += 1;
                    }
                }
            } else {
                let _ = coll
                    .update_one(
                        doc! { "word_key": &word.word_key },
                        doc! { "$inc": { "enrich_attempts": 1 } },
                    )
                    .await;
                report.failed += 1;
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{WordSource, WordStatus};

    fn sample_word(word: &str) -> Word {
        let now = Utc::now();
        Word {
            id: None,
            word: word.to_string(),
            word_key: normalize_word_key(word),
            lemma: None,
            ipa: None,
            meaning_vi: String::new(),
            meaning_vi_ai: None,
            definition_en: Some("a bill".to_string()),
            pos: None,
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: Some("B1".to_string()),
            cefr_source: Some(CefrSource::Memrise),
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Memrise,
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
    fn validates_enrichment_items_and_rejects_bad_entries() {
        let sent = vec![sample_word("invoice"), sample_word("ticket")];
        let valid_codes: HashSet<String> = ["1@1", "10@1"].iter().map(|s| s.to_string()).collect();

        let raw = r#"{
            "items": [
                {
                    "word": "invoice",
                    "lemma": "invoice",
                    "pos": "noun",
                    "ipa": "ˈɪnvɔɪs",
                    "meaning_vi": "hóa đơn",
                    "examples": [
                        {"en": "Please send me the invoice.", "vi": "Làm ơn gửi tôi hóa đơn."},
                        {"en": "I paid the invoice yesterday.", "vi": "Hôm qua tôi đã thanh toán hóa đơn."}
                    ],
                    "collocations": ["send an invoice", "pay an invoice", "issue an invoice", "extra"],
                    "fit_patterns": ["1@1", "99@9", "10@1"],
                    "cefr": "B1",
                    "tracks": ["general", "toeic"],
                    "topics": ["work_office", "money"]
                },
                {
                    "word": "ticket",
                    "lemma": "ticket",
                    "pos": "noun",
                    "ipa": "/ˈtɪkɪt/",
                    "meaning_vi": "vé",
                    "examples": [
                        {"en": "Only one example.", "vi": "Chỉ một ví dụ."}
                    ],
                    "collocations": [],
                    "fit_patterns": []
                },
                {
                    "word": "ghost",
                    "lemma": "ghost",
                    "pos": "noun",
                    "ipa": "/ɡoʊst/",
                    "meaning_vi": "ma",
                    "examples": [
                        {"en": "A ghost.", "vi": "Con ma."},
                        {"en": "Two ghosts.", "vi": "Hai con ma."}
                    ],
                    "collocations": [],
                    "fit_patterns": []
                }
            ]
        }"#;

        let parsed: EnrichedListResponse = parse_json(raw).unwrap();
        let map = validate_enrichment_batch(&sent, parsed.items, &valid_codes);

        assert_eq!(map.len(), 1);
        let inv = map.get("invoice").unwrap();
        assert_eq!(inv.ipa, "/ˈɪnvɔɪs/");
        assert_eq!(inv.collocations.len(), 3);
        assert_eq!(inv.fit_patterns, vec!["1@1", "10@1"]);
        assert_eq!(inv.examples.len(), 2);
        assert!(!map.contains_key("ticket")); // rejected: < 2 examples
        assert!(!map.contains_key("ghost")); // rejected: not in sent batch
    }

    #[test]
    fn enrich_filter_enforces_attempt_limit_only_for_automatic_flow() {
        let ids = vec![ObjectId::new()];

        let auto_filter = build_enrich_filter(&ids, false);
        assert_eq!(
            auto_filter.get_document("enrich_attempts").unwrap(),
            &doc! { "$lt": MAX_ENRICH_ATTEMPTS }
        );

        let manual_filter = build_enrich_filter(&ids, true);
        assert!(!manual_filter.contains_key("enrich_attempts"));
        assert_eq!(manual_filter.get_bool("enriched").unwrap(), false);
    }
}
