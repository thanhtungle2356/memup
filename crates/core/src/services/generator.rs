use crate::db::{settings_collection, words_collection};
use crate::llm::{json::parse_json, router::LlmRouter, LlmError};
use crate::models::{
    settings::APP_SETTINGS_ID, AppSettings, CefrSource, ExampleSentence, Pattern, Word, WordSource,
    WordStatus,
};
use crate::services::{
    enrichment::{
        format_patterns_for_prompt, load_patterns_or_default, validate_enriched_item, EnrichedItem,
        EnrichedListResponse,
    },
    LEXICOGRAPHER_SYSTEM_PROMPT,
};
use crate::taxonomy::{
    is_valid_topic, is_valid_track, normalize_word_key, topic_codes, Cefr, TRACKS,
};
use bson::doc;
use chrono::{DateTime, Utc};
use futures::TryStreamExt;
use mongodb::{
    options::{FindOptions, UpdateOptions},
    Database,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GeneratorError {
    #[error("invalid argument: {0}")]
    InvalidInput(String),
    #[error("LLM error: {0}")]
    Llm(#[from] LlmError),
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[error("bson error: {0}")]
    Bson(#[from] bson::ser::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedItem {
    pub word: String,
    pub word_key: String,
    pub lemma: String,
    pub pos: String,
    pub ipa: String,
    pub meaning_vi: String,
    pub examples: Vec<ExampleSentence>,
    pub collocations: Vec<String>,
    pub fit_patterns: Vec<String>,
    pub cefr: String,
    pub tracks: Vec<String>,
    pub topics: Vec<String>,
    pub source_ref: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptReport {
    pub inserted: usize,
    pub skipped_duplicates: usize,
}

pub fn build_generate_prompt(
    cefr: Cefr,
    track: &str,
    topic: &str,
    count: usize,
    existing_words: &[String],
    patterns: &[Pattern],
) -> String {
    let tracks = TRACKS.join(", ");
    let topics = topic_codes().join(", ");
    let patterns_list = format_patterns_for_prompt(patterns);
    let existing_list = existing_words.join(", ");

    format!(
        "Suggest {count} useful English words or short phrases.\n\
         Level: {cefr} — {guide}\n\
         Track: {track}\n\
         Topic: {topic}\n\
         Prefer high-frequency words that a learner at this level really needs for this topic.\n\
         Every item must be at level {cefr}; do not include easier or harder words.\n\
         Do NOT include any of these existing words: {existing_list}\n\
         For each item return the same fields as the enrichment task:\n\
         word, lemma, pos, ipa, meaning_vi, examples (2 items {{en, vi}}), collocations, fit_patterns, cefr, tracks, topics.\n\
         - examples[0]: a natural sentence using the word, NOT constrained by the patterns below.\n\
         - examples[1]: use a pattern from Patterns below ONLY if it sounds genuinely natural; otherwise write another natural sentence.\n\
         - fit_patterns: codes of all patterns below that this word can be used with in a natural sentence (broad sense, not limited to examples[1]; can be empty).\n\n\
         Allowed tracks: [{tracks}]\n\
         Allowed topics: [{topics}]\n\
         Patterns:\n\
         {patterns_list}\n\n\
         JSON shape: {{\"items\": [ {{...}}, ... ]}}",
        cefr = cefr.as_str(),
        guide = cefr.guide(),
    )
}

/// Pure validator for generated items (reuses T1.5 `validate_enriched_item`).
pub fn validate_generated_items(
    raw_items: Vec<EnrichedItem>,
    requested_cefr: Cefr,
    requested_track: &str,
    requested_topic: &str,
    valid_pattern_codes: &HashSet<String>,
    existing_word_keys: &HashSet<String>,
    existing_lemmas: &HashSet<String>,
) -> Vec<GeneratedItem> {
    let source_ref = format!(
        "{}/{}/{}",
        requested_cefr.as_str(),
        requested_track,
        requested_topic
    );
    let mut seen_keys = HashSet::new();
    let mut seen_lemmas = HashSet::new();
    let mut out = Vec::new();

    for raw in raw_items {
        let Some(valid) = validate_enriched_item(raw, valid_pattern_codes) else {
            continue;
        };

        let item_cefr = valid.cefr.unwrap_or(requested_cefr);
        if item_cefr.distance(requested_cefr) > 1 {
            continue;
        }

        if existing_word_keys.contains(&valid.word_key)
            || existing_lemmas.contains(&valid.lemma)
            || !seen_keys.insert(valid.word_key.clone())
            || !seen_lemmas.insert(valid.lemma.clone())
        {
            continue;
        }

        let mut tracks = valid.tracks;
        if !tracks.iter().any(|t| t == requested_track) {
            tracks.insert(0, requested_track.to_string());
        }
        tracks.truncate(3);

        let mut topics = valid.topics;
        if !topics.iter().any(|t| t == requested_topic) {
            topics.insert(0, requested_topic.to_string());
        }
        topics.truncate(2);

        out.push(GeneratedItem {
            word: valid.word,
            word_key: valid.word_key,
            lemma: valid.lemma,
            pos: valid.pos,
            ipa: valid.ipa,
            meaning_vi: valid.meaning_vi,
            examples: valid.examples,
            collocations: valid.collocations,
            fit_patterns: valid.fit_patterns,
            cefr: item_cefr.as_str().to_string(),
            tracks,
            topics,
            source_ref: source_ref.clone(),
        });
    }

    out
}

pub async fn generate_words(
    db: &Database,
    llm: &LlmRouter,
    cefr: Cefr,
    track: &str,
    topic: &str,
    count: usize,
) -> Result<Vec<GeneratedItem>, GeneratorError> {
    let track = track.trim().to_ascii_lowercase();
    let topic = topic.trim().to_ascii_lowercase();
    if !is_valid_track(&track) {
        return Err(GeneratorError::InvalidInput(format!(
            "invalid track '{track}'"
        )));
    }
    if !is_valid_topic(&topic) {
        return Err(GeneratorError::InvalidInput(format!(
            "invalid topic '{topic}'"
        )));
    }
    if !(5..=20).contains(&count) {
        return Err(GeneratorError::InvalidInput(
            "count must be between 5 and 20".to_string(),
        ));
    }

    let coll = words_collection(db);

    // Fetch up to 300 existing words matching (cefr, topic) first for the prompt avoid-list.
    let opts = FindOptions::builder().limit(300).build();
    let same_scope_words: Vec<Word> = coll
        .find(doc! { "cefr": cefr.as_str(), "topics": &topic })
        .with_options(opts)
        .await?
        .try_collect()
        .await?;
    let prompt_existing: Vec<String> = same_scope_words
        .iter()
        .map(|w| w.word_key.clone())
        .collect();

    let patterns = load_patterns_or_default(db).await;
    let valid_codes: HashSet<String> = patterns.iter().map(|p| p.code.clone()).collect();

    let prompt = build_generate_prompt(cefr, &track, &topic, count, &prompt_existing, &patterns);
    let completion = llm
        .complete(LEXICOGRAPHER_SYSTEM_PROMPT, &prompt, true)
        .await?;
    let parsed: EnrichedListResponse = parse_json(&completion.text)?;

    // Collect candidate keys & lemmas to check against DB for deduplication.
    let candidate_keys: Vec<String> = parsed
        .items
        .iter()
        .map(|i| normalize_word_key(&i.word))
        .filter(|k| !k.is_empty())
        .collect();
    let candidate_lemmas: Vec<String> = parsed
        .items
        .iter()
        .map(|i| normalize_word_key(&i.lemma))
        .filter(|l| !l.is_empty())
        .collect();

    let mut existing_word_keys = HashSet::new();
    let mut existing_lemmas = HashSet::new();

    if !candidate_keys.is_empty() || !candidate_lemmas.is_empty() {
        let dup_filter = doc! {
            "$or": [
                { "word_key": { "$in": &candidate_keys } },
                { "lemma": { "$in": &candidate_lemmas } },
            ]
        };
        let existing_docs: Vec<Word> = coll.find(dup_filter).await?.try_collect().await?;
        for doc in existing_docs {
            existing_word_keys.insert(doc.word_key);
            if let Some(l) = doc.lemma {
                existing_lemmas.insert(l);
            }
        }
    }

    Ok(validate_generated_items(
        parsed.items,
        cefr,
        &track,
        &topic,
        &valid_codes,
        &existing_word_keys,
        &existing_lemmas,
    ))
}

/// Extract the focus topic for `accept_generated_words(set_focus = true)`:
/// prefers the `<topic>` segment of `source_ref` (`<cefr>/<track>/<topic>`),
/// falling back to `topics.first()`.
pub fn extract_focus_topic(item: &GeneratedItem) -> Option<String> {
    let parts: Vec<&str> = item.source_ref.split('/').collect();
    if parts.len() == 3 {
        let candidate = parts[2].trim().to_ascii_lowercase();
        if is_valid_topic(&candidate) {
            return Some(candidate);
        }
    }
    item.topics
        .first()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| is_valid_topic(t))
}

/// Build the MongoDB `Word` document for an accepted AI-generated item.
pub fn build_accepted_word(item: &GeneratedItem, now: DateTime<Utc>) -> Option<Word> {
    let word_key = normalize_word_key(&item.word);
    if word_key.is_empty() {
        return None;
    }
    let lemma = normalize_word_key(&item.lemma);
    Some(Word {
        id: None,
        word: item.word.clone(),
        word_key: word_key.clone(),
        lemma: Some(if lemma.is_empty() { word_key } else { lemma }),
        ipa: Some(item.ipa.clone()),
        meaning_vi: item.meaning_vi.clone(),
        meaning_vi_ai: Some(item.meaning_vi.clone()),
        definition_en: None,
        pos: Some(item.pos.clone()),
        examples: item.examples.clone(),
        collocations: item.collocations.clone(),
        fit_patterns: item.fit_patterns.clone(),
        cefr: Some(item.cefr.clone()),
        cefr_source: Some(CefrSource::Ai),
        tracks: item.tracks.clone(),
        topics: item.topics.clone(),
        audio_url: None,
        source: WordSource::AiGenerated,
        source_ref: Some(item.source_ref.clone()),
        source_order: None,
        memrise: None,
        status: WordStatus::Queued,
        labeled: true,
        enriched: true,
        enrich_attempts: 0,
        created_at: now,
        updated_at: now,
    })
}

pub async fn accept_generated_words(
    db: &Database,
    items: &[GeneratedItem],
    set_focus: bool,
    default_settings: &AppSettings,
) -> Result<AcceptReport, GeneratorError> {
    let coll = words_collection(db);
    let now = Utc::now();
    let mut report = AcceptReport::default();
    let mut focus_topic_candidate: Option<String> = None;

    for item in items {
        let word_key = normalize_word_key(&item.word);
        let lemma = normalize_word_key(&item.lemma);
        if word_key.is_empty() {
            report.skipped_duplicates += 1;
            continue;
        }

        // Check duplicate by word_key or lemma.
        let exists = coll
            .find_one(doc! {
                "$or": [
                    { "word_key": &word_key },
                    { "lemma": &lemma }
                ]
            })
            .await?
            .is_some();

        if exists {
            report.skipped_duplicates += 1;
            continue;
        }

        if focus_topic_candidate.is_none() {
            focus_topic_candidate = extract_focus_topic(item);
        }

        let Some(word_doc) = build_accepted_word(item, now) else {
            report.skipped_duplicates += 1;
            continue;
        };

        let bson_doc = bson::to_document(&word_doc)?;
        let opts = UpdateOptions::builder().upsert(true).build();
        let res = coll
            .update_one(
                doc! { "word_key": &word_doc.word_key },
                doc! { "$setOnInsert": bson_doc },
            )
            .with_options(opts)
            .await?;

        if res.upserted_id.is_some() {
            report.inserted += 1;
        } else {
            report.skipped_duplicates += 1;
        }
    }

    if set_focus {
        if let Some(topic) = focus_topic_candidate {
            let settings_coll = settings_collection(db);
            let mut current = settings_coll
                .find_one(doc! { "_id": APP_SETTINGS_ID })
                .await?
                .unwrap_or_else(|| default_settings.clone());
            if !current.focus_topics.iter().any(|t| t == &topic) {
                current.focus_topics.push(topic);
                let opts = mongodb::options::ReplaceOptions::builder()
                    .upsert(true)
                    .build();
                settings_coll
                    .replace_one(doc! { "_id": APP_SETTINGS_ID }, &current)
                    .with_options(opts)
                    .await?;
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_generated_items_cefr_distance_and_dedup() {
        let valid_codes: HashSet<String> = ["1@1", "2@1"].iter().map(|s| s.to_string()).collect();
        let existing_keys: HashSet<String> = ["coffee"].iter().map(|s| s.to_string()).collect();
        let existing_lemmas: HashSet<String> = ["eat"].iter().map(|s| s.to_string()).collect();

        let raw = r#"{
            "items": [
                {
                    "word": "appetizer",
                    "lemma": "appetizer",
                    "pos": "noun",
                    "ipa": "/ˈæpətaɪzər/",
                    "meaning_vi": "món khai vị",
                    "examples": [
                        {"en": "We ordered an appetizer.", "vi": "Chúng tôi đã gọi một món khai vị."},
                        {"en": "I'd like a light appetizer.", "vi": "Tôi muốn một món khai vị nhẹ."}
                    ],
                    "collocations": ["order an appetizer"],
                    "fit_patterns": ["2@1"],
                    "cefr": "A2",
                    "tracks": [],
                    "topics": []
                },
                {
                    "word": "gastronomy",
                    "lemma": "gastronomy",
                    "pos": "noun",
                    "ipa": "/ɡæˈstrɑːnəmi/",
                    "meaning_vi": "nghệ thuật ẩm thực",
                    "examples": [
                        {"en": "French gastronomy is famous.", "vi": "Ẩm thực Pháp rất nổi tiếng."},
                        {"en": "He studies gastronomy.", "vi": "Anh ấy học về ẩm thực."}
                    ],
                    "collocations": [],
                    "fit_patterns": [],
                    "cefr": "C1",
                    "tracks": ["general"],
                    "topics": ["food_drink"]
                },
                {
                    "word": "coffee",
                    "lemma": "coffee",
                    "pos": "noun",
                    "ipa": "/ˈkɔːfi/",
                    "meaning_vi": "cà phê",
                    "examples": [
                        {"en": "I like coffee.", "vi": "Tôi thích cà phê."},
                        {"en": "Hot coffee is great.", "vi": "Cà phê nóng rất tuyệt."}
                    ],
                    "collocations": [],
                    "fit_patterns": [],
                    "cefr": "A2",
                    "tracks": ["general"],
                    "topics": ["food_drink"]
                },
                {
                    "word": "eating",
                    "lemma": "eat",
                    "pos": "verb",
                    "ipa": "/ˈiːtɪŋ/",
                    "meaning_vi": "đang ăn",
                    "examples": [
                        {"en": "I am eating lunch.", "vi": "Tôi đang ăn trưa."},
                        {"en": "She is eating rice.", "vi": "Cô ấy đang ăn cơm."}
                    ],
                    "collocations": [],
                    "fit_patterns": [],
                    "cefr": "A2",
                    "tracks": ["general"],
                    "topics": ["food_drink"]
                }
            ]
        }"#;

        let parsed: EnrichedListResponse = parse_json(raw).unwrap();
        let items = validate_generated_items(
            parsed.items,
            Cefr::A2,
            "general",
            "food_drink",
            &valid_codes,
            &existing_keys,
            &existing_lemmas,
        );

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].word, "appetizer");
        assert_eq!(items[0].tracks, vec!["general"]);
        assert_eq!(items[0].topics, vec!["food_drink"]);
        assert_eq!(items[0].source_ref, "A2/general/food_drink");
    }

    #[test]
    fn extract_focus_topic_prefers_source_ref_over_topics_first() {
        let mut item = GeneratedItem {
            word: "appetizer".to_string(),
            word_key: "appetizer".to_string(),
            lemma: "appetizer".to_string(),
            pos: "noun".to_string(),
            ipa: "/ˈæpətaɪzər/".to_string(),
            meaning_vi: "món khai vị".to_string(),
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: "A2".to_string(),
            tracks: vec!["general".to_string()],
            topics: vec!["daily_life".to_string(), "food_drink".to_string()],
            source_ref: "A2/general/food_drink".to_string(),
        };

        // Prefers source_ref topic even when topics[0] is different.
        assert_eq!(extract_focus_topic(&item).as_deref(), Some("food_drink"));

        // Falls back to topics.first() when source_ref has invalid/missing topic.
        item.source_ref = "A2/general/not_a_topic".to_string();
        assert_eq!(extract_focus_topic(&item).as_deref(), Some("daily_life"));

        item.source_ref = "malformed".to_string();
        assert_eq!(extract_focus_topic(&item).as_deref(), Some("daily_life"));

        // Returns None when neither source_ref nor topics[0] is valid.
        item.topics = vec!["invalid".to_string()];
        assert_eq!(extract_focus_topic(&item), None);
    }

    #[test]
    fn build_accepted_word_sets_enrich_attempts_to_zero() {
        let item = GeneratedItem {
            word: "appetizer".to_string(),
            word_key: "appetizer".to_string(),
            lemma: "appetizer".to_string(),
            pos: "noun".to_string(),
            ipa: "/ˈæpətaɪzər/".to_string(),
            meaning_vi: "món khai vị".to_string(),
            examples: vec![],
            collocations: vec!["order an appetizer".to_string()],
            fit_patterns: vec!["2@1".to_string()],
            cefr: "A2".to_string(),
            tracks: vec!["general".to_string()],
            topics: vec!["food_drink".to_string()],
            source_ref: "A2/general/food_drink".to_string(),
        };

        let word = build_accepted_word(&item, Utc::now()).expect("valid word");
        assert_eq!(word.enrich_attempts, 0);
        assert!(word.enriched);
        assert!(word.labeled);
        assert_eq!(word.source, WordSource::AiGenerated);
        assert_eq!(word.cefr_source, Some(CefrSource::Ai));
        assert_eq!(word.status, WordStatus::Queued);
    }
}
