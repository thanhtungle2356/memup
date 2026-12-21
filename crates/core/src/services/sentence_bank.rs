use crate::db::sentences_collection;
use crate::llm::{json::parse_json, router::LlmRouter};
use crate::models::{Pattern, Sentence, SentenceSource, Word};
use crate::services::sentence_check::{
    contains_token, matches_pattern_signature, max_words_for, normalize_sentence,
    validate_generated, GeneratedSentence,
};
use crate::services::LEXICOGRAPHER_SYSTEM_PROMPT;
use crate::taxonomy::Cefr;
use async_trait::async_trait;
use bson::{doc, oid::ObjectId};
use chrono::Utc;
use futures::TryStreamExt;
use mongodb::{
    error::{ErrorKind, WriteFailure},
    Database,
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use tracing::warn;

pub const DEFAULT_MIN_SENTENCES_PER_PAIR: usize = 2;
pub const MAX_WORDS_PER_LLM_BATCH: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnsureSentencesReport {
    pub requested_pairs: usize,
    pub missing_pairs: usize,
    pub llm_batches: usize,
    pub generated: usize,
    pub rejected: usize,
    pub inserted: usize,
    pub duplicates_skipped: usize,
    pub errors: Vec<String>,
}

#[async_trait]
pub trait SentenceBankStore: Send + Sync {
    async fn count_for_pairs(
        &self,
        pairs: &[(ObjectId, String)],
    ) -> Result<HashMap<(ObjectId, String), usize>, String>;

    /// Insert sentences ignoring duplicate `en_key`. Returns `(inserted, duplicates_skipped)`.
    async fn insert_ignore_duplicates(
        &self,
        sentences: &[Sentence],
    ) -> Result<(usize, usize), String>;
}

pub struct MongoSentenceBankStore<'a> {
    db: &'a Database,
}

impl<'a> MongoSentenceBankStore<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }
}

fn is_duplicate_key_error(err: &mongodb::error::Error) -> bool {
    matches!(
        err.kind.as_ref(),
        ErrorKind::Write(WriteFailure::WriteError(we)) if we.code == 11000
    )
}

#[async_trait]
impl<'a> SentenceBankStore for MongoSentenceBankStore<'a> {
    async fn count_for_pairs(
        &self,
        pairs: &[(ObjectId, String)],
    ) -> Result<HashMap<(ObjectId, String), usize>, String> {
        let mut counts = HashMap::new();
        if pairs.is_empty() {
            return Ok(counts);
        }
        let word_ids: Vec<ObjectId> = pairs
            .iter()
            .map(|(wid, _)| *wid)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let pattern_codes: Vec<String> = pairs
            .iter()
            .map(|(_, code)| code.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let docs: Vec<Sentence> = sentences_collection(self.db)
            .find(doc! {
                "target_word_id": { "$in": word_ids },
                "pattern_code": { "$in": pattern_codes },
            })
            .await
            .map_err(|e| e.to_string())?
            .try_collect()
            .await
            .map_err(|e| e.to_string())?;

        for s in docs {
            if let Some(wid) = s.target_word_id {
                *counts.entry((wid, s.pattern_code)).or_insert(0) += 1;
            }
        }
        Ok(counts)
    }

    async fn insert_ignore_duplicates(
        &self,
        sentences: &[Sentence],
    ) -> Result<(usize, usize), String> {
        let coll = sentences_collection(self.db);
        let mut inserted = 0usize;
        let mut dup = 0usize;
        for s in sentences {
            match coll.insert_one(s).await {
                Ok(_) => inserted += 1,
                Err(err) if is_duplicate_key_error(&err) => dup += 1,
                Err(err) => return Err(err.to_string()),
            }
        }
        Ok((inserted, dup))
    }
}

#[derive(Debug, Deserialize)]
struct LlmSentencesResponse {
    #[serde(default)]
    items: Vec<LlmSentencePairItem>,
}

#[derive(Debug, Deserialize)]
struct LlmSentencePairItem {
    word: String,
    pattern_code: String,
    #[serde(default)]
    sentences: Vec<GeneratedSentence>,
}

/// Build Prompt 7.1 for a batch of `(word, pattern)` pairs sharing a CEFR level.
pub fn build_generation_prompt(
    cefr: Cefr,
    patterns: &[&Pattern],
    pairs: &[(&Word, &Pattern)],
) -> String {
    let max_words = max_words_for(cefr);
    let mut seen_pat = HashSet::new();
    let patterns_list = patterns
        .iter()
        .filter(|p| seen_pat.insert(p.code.as_str()))
        .map(|p| {
            format!(
                "{} (intent: {}, register: {}): {}",
                p.code,
                p.intent,
                p.register.as_str(),
                p.structure
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let pairs_list = pairs
        .iter()
        .map(|(w, p)| {
            let pos = w.pos.as_deref().unwrap_or("other");
            let meaning = w.meaning_display().unwrap_or("");
            format!("{} | {} | {} | {}", w.word, pos, meaning, p.code)
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "Write natural example sentences for an English learner at level {cefr}.\n\
For each (word, pattern) pair below, write 2 different sentences. Each sentence must:\n\
- follow the pattern's structure,\n\
- contain the target word in the exact surface form you report in target_form,\n\
- be ONE short everyday sentence, at most {max_words} words,\n\
- sound like something a real person would say (not a textbook sentence).\n\
Also return for each sentence:\n\
- vi: natural Vietnamese translation\n\
- context_vi: ONE Vietnamese sentence describing the situation that makes a speaker say it,\n\
  without containing or translating the English sentence\n\n\
Patterns:\n\
{patterns_list}\n\n\
Pairs (word | pos | meaning_vi | pattern_code):\n\
{pairs_list}\n\n\
JSON shape: {{\"items\": [{{\"word\": \"\", \"pattern_code\": \"\", \
\"sentences\": [{{\"en\": \"\", \"vi\": \"\", \"context_vi\": \"\", \"target_form\": \"\"}}]}}]}}"
    )
}

/// Ensure each `(word, pattern)` pair has at least `min_per_pair` cached sentences.
/// Never returns an error on LLM failure; instead records errors in the report so callers can fall back.
pub async fn ensure_sentences(
    store: &dyn SentenceBankStore,
    llm: &LlmRouter,
    pairs: &[(&Word, &Pattern)],
    min_per_pair: usize,
) -> EnsureSentencesReport {
    let mut report = EnsureSentencesReport {
        requested_pairs: pairs.len(),
        ..Default::default()
    };

    let keyed_pairs: Vec<(ObjectId, String, &Word, &Pattern)> = pairs
        .iter()
        .filter_map(|(w, p)| w.id.map(|id| (id, p.code.clone(), *w, *p)))
        .collect();
    if keyed_pairs.is_empty() {
        return report;
    }

    let lookup_keys: Vec<(ObjectId, String)> = keyed_pairs
        .iter()
        .map(|(id, code, _, _)| (*id, code.clone()))
        .collect();

    let existing_counts = match store.count_for_pairs(&lookup_keys).await {
        Ok(c) => c,
        Err(err) => {
            warn!(error = %err, "failed to count existing sentences");
            report.errors.push(err);
            return report;
        }
    };

    // Deduplicate missing pairs and group by CEFR level.
    let mut seen_pair = HashSet::new();
    let mut by_cefr: BTreeMap<Cefr, Vec<(&Word, &Pattern)>> = BTreeMap::new();
    for (wid, code, w, p) in keyed_pairs {
        if !seen_pair.insert((wid, code.clone())) {
            continue;
        }
        let current = existing_counts.get(&(wid, code)).copied().unwrap_or(0);
        if current < min_per_pair {
            let cefr = w.cefr.as_deref().and_then(Cefr::parse).unwrap_or(Cefr::A2);
            by_cefr.entry(cefr).or_default().push((w, p));
            report.missing_pairs += 1;
        }
    }

    for (cefr, cefr_pairs) in by_cefr {
        // Chunk by at most MAX_WORDS_PER_LLM_BATCH unique words per request.
        let mut batch: Vec<(&Word, &Pattern)> = Vec::new();
        let mut batch_words: HashSet<ObjectId> = HashSet::new();

        let mut batches: Vec<Vec<(&Word, &Pattern)>> = Vec::new();
        for (w, p) in cefr_pairs {
            let wid = w.id.unwrap();
            if !batch_words.contains(&wid) && batch_words.len() >= MAX_WORDS_PER_LLM_BATCH {
                batches.push(std::mem::take(&mut batch));
                batch_words.clear();
            }
            batch_words.insert(wid);
            batch.push((w, p));
        }
        if !batch.is_empty() {
            batches.push(batch);
        }

        for chunk in batches {
            report.llm_batches += 1;
            let pats: Vec<&Pattern> = chunk.iter().map(|(_, p)| *p).collect();
            let prompt = build_generation_prompt(cefr, &pats, &chunk);
            let completion = match llm
                .complete(LEXICOGRAPHER_SYSTEM_PROMPT, &prompt, true)
                .await
            {
                Ok(c) => c,
                Err(err) => {
                    warn!(error = %err, "sentence generation LLM call failed");
                    report.errors.push(err.to_string());
                    continue;
                }
            };

            let parsed: LlmSentencesResponse = match parse_json(&completion.text) {
                Ok(v) => v,
                Err(err) => {
                    warn!(error = %err, "failed to parse sentence generation JSON");
                    report.errors.push(err.to_string());
                    continue;
                }
            };

            // Index chunk pairs for quick lookup by (word_key, pattern_code)
            let mut pair_lookup: HashMap<(String, String), (&Word, &Pattern)> = HashMap::new();
            for (w, p) in &chunk {
                pair_lookup.insert((w.word_key.clone(), p.code.clone()), (*w, *p));
            }

            let now = Utc::now();
            let mut to_insert: Vec<Sentence> = Vec::new();
            let mut local_en_keys: HashSet<String> = HashSet::new();

            for item in parsed.items {
                let wkey = item
                    .word
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_ascii_lowercase();
                let Some(&(w, p)) = pair_lookup.get(&(wkey, item.pattern_code.clone())) else {
                    report.rejected += item.sentences.len();
                    continue;
                };

                for gs in item.sentences {
                    report.generated += 1;
                    if validate_generated(&gs, p, w).is_err() {
                        report.rejected += 1;
                        continue;
                    }
                    let en_key = normalize_sentence(&gs.en);
                    if !local_en_keys.insert(en_key.clone()) {
                        report.duplicates_skipped += 1;
                        continue;
                    }
                    to_insert.push(Sentence {
                        id: None,
                        pattern_code: p.code.clone(),
                        intent: p.intent.clone(),
                        register: p.register,
                        en: gs.en.trim().to_string(),
                        en_key,
                        vi: gs.vi.trim().to_string(),
                        context_vi: gs.context_vi.trim().to_string(),
                        target_word_id: w.id,
                        target_form: Some(gs.target_form.trim().to_string()),
                        cefr: w.cefr.clone(),
                        source: SentenceSource::Ai,
                        created_at: now,
                    });
                }
            }

            if !to_insert.is_empty() {
                match store.insert_ignore_duplicates(&to_insert).await {
                    Ok((ins, dup)) => {
                        report.inserted += ins;
                        report.duplicates_skipped += dup;
                    }
                    Err(err) => {
                        warn!(error = %err, "failed to insert generated sentences");
                        report.errors.push(err);
                    }
                }
            }
        }
    }

    report
}

/// Match a word's example sentence against `word.fit_patterns` using pattern signatures.
/// Returns the first matching `Pattern` (with `5@1` prioritized before `6@1`).
pub fn match_word_example_to_pattern<'a>(
    example_en: &str,
    word: &Word,
    patterns: &'a [Pattern],
) -> Option<&'a Pattern> {
    let has_word = contains_token(example_en, &word.word)
        || word
            .lemma
            .as_deref()
            .is_some_and(|l| contains_token(example_en, l));
    if !has_word {
        return None;
    }

    let mut candidates: Vec<&Pattern> = patterns
        .iter()
        .filter(|p| word.fit_patterns.contains(&p.code))
        .collect();
    // Ensure 5@1 is checked before 6@1 if both are in fit_patterns.
    candidates.sort_by_key(|p| if p.code == "5@1" { 0 } else { 1 });

    candidates
        .into_iter()
        .find(|p| matches_pattern_signature(p, example_en))
}

/// 3-tier fallback selector for a `(pattern, optional word)` slot:
/// 1. Cached sentences in `sentences` for `(pattern_code, word_id)`
/// 2. Runtime fallback from `word.examples` containing the word and matching `pattern.signature`
/// 3. Seed sentences (`source = Seed`) for `pattern_code`
pub fn pick_sentence_with_fallback(
    pattern: &Pattern,
    word: Option<&Word>,
    cached: &[Sentence],
    seed_sentences: &[Sentence],
    exclude_en_keys: &HashSet<String>,
) -> Option<Sentence> {
    let now = Utc::now();

    // Tier 1: cached AI sentences for (pattern_code, word_id)
    if let Some(w) = word {
        if let Some(wid) = w.id {
            let matching: Vec<&Sentence> = cached
                .iter()
                .filter(|s| s.pattern_code == pattern.code && s.target_word_id == Some(wid))
                .collect();
            if let Some(s) = matching
                .iter()
                .find(|s| !exclude_en_keys.contains(&s.en_key))
                .or_else(|| matching.first())
            {
                return Some((*s).clone());
            }
        }

        // Tier 2: runtime fallback from `word.examples`
        if word_fits_pattern(w, &pattern.code) {
            for ex in &w.examples {
                let target_form = if contains_token(&ex.en, &w.word) {
                    Some(w.word.clone())
                } else {
                    w.lemma
                        .as_deref()
                        .filter(|l| contains_token(&ex.en, l))
                        .map(|l| l.to_string())
                };
                if let Some(tf) = target_form {
                    if matches_pattern_signature(pattern, &ex.en) {
                        let en_key = normalize_sentence(&ex.en);
                        if !exclude_en_keys.contains(&en_key) {
                            return Some(Sentence {
                                id: None,
                                pattern_code: pattern.code.clone(),
                                intent: pattern.intent.clone(),
                                register: pattern.register,
                                en: ex.en.clone(),
                                en_key,
                                vi: ex.vi.clone(),
                                context_vi: format!(
                                    "Tình huống giao tiếp cần dùng cấu trúc {} ({}).",
                                    pattern.name_vi, pattern.structure
                                ),
                                target_word_id: w.id,
                                target_form: Some(tf),
                                cefr: w.cefr.clone(),
                                source: SentenceSource::Seed,
                                created_at: now,
                            });
                        }
                    }
                }
            }
        }
    }

    // Tier 3: seed sentences for pattern_code
    let seeds: Vec<&Sentence> = seed_sentences
        .iter()
        .filter(|s| s.pattern_code == pattern.code)
        .collect();
    seeds
        .iter()
        .find(|s| !exclude_en_keys.contains(&s.en_key))
        .or_else(|| seeds.first())
        .map(|s| (*s).clone())
}

fn word_fits_pattern(w: &Word, pattern_code: &str) -> bool {
    w.fit_patterns.iter().any(|c| c == pattern_code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{LlmError, LlmProvider};
    use crate::models::{ExampleSentence, WordSource, WordStatus};
    use crate::seed::patterns::{default_patterns, default_seed_sentences};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::sync::Mutex;

    struct InMemorySentenceStore {
        sentences: Mutex<Vec<Sentence>>,
    }

    impl InMemorySentenceStore {
        fn new() -> Self {
            Self {
                sentences: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl SentenceBankStore for InMemorySentenceStore {
        async fn count_for_pairs(
            &self,
            pairs: &[(ObjectId, String)],
        ) -> Result<HashMap<(ObjectId, String), usize>, String> {
            let guard = self.sentences.lock().await;
            let set: HashSet<(ObjectId, String)> = pairs.iter().cloned().collect();
            let mut counts = HashMap::new();
            for s in guard.iter() {
                if let Some(wid) = s.target_word_id {
                    let key = (wid, s.pattern_code.clone());
                    if set.contains(&key) {
                        *counts.entry(key).or_insert(0) += 1;
                    }
                }
            }
            Ok(counts)
        }

        async fn insert_ignore_duplicates(
            &self,
            sentences: &[Sentence],
        ) -> Result<(usize, usize), String> {
            let mut guard = self.sentences.lock().await;
            let mut existing: HashSet<String> = guard.iter().map(|s| s.en_key.clone()).collect();
            let mut ins = 0;
            let mut dup = 0;
            for s in sentences {
                if existing.insert(s.en_key.clone()) {
                    guard.push(s.clone());
                    ins += 1;
                } else {
                    dup += 1;
                }
            }
            Ok((ins, dup))
        }
    }

    struct MockLlm {
        calls: Arc<AtomicUsize>,
        response: Result<String, LlmError>,
    }

    #[async_trait]
    impl LlmProvider for MockLlm {
        fn name(&self) -> &'static str {
            "mock"
        }

        async fn complete(
            &self,
            _system: &str,
            _user: &str,
            _json_mode: bool,
        ) -> Result<String, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match &self.response {
                Ok(s) => Ok(s.clone()),
                Err(_) => Err(LlmError::RateLimited),
            }
        }
    }

    fn make_word(word: &str, cefr: &str, fit: &[&str], examples: Vec<ExampleSentence>) -> Word {
        let now = Utc::now();
        Word {
            id: Some(ObjectId::new()),
            word: word.to_string(),
            word_key: word.to_ascii_lowercase(),
            lemma: Some(word.to_string()),
            ipa: None,
            meaning_vi: "cà phê".to_string(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: Some("noun".to_string()),
            examples,
            collocations: vec![],
            fit_patterns: fit.iter().map(|s| s.to_string()).collect(),
            cefr: Some(cefr.to_string()),
            cefr_source: None,
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Manual,
            source_ref: None,
            source_order: None,
            memrise: None,
            status: WordStatus::Learning,
            labeled: true,
            enriched: true,
            enrich_attempts: 1,
            created_at: now,
            updated_at: now,
        }
    }

    #[tokio::test]
    async fn ensure_sentences_filters_invalid_and_is_idempotent_on_rerun() {
        let patterns = default_patterns();
        let p2 = patterns.iter().find(|p| p.code == "2@1").unwrap();
        let w = make_word("coffee", "A1", &["2@1"], vec![]);

        let llm_json = r#"{
            "items": [{
                "word": "coffee",
                "pattern_code": "2@1",
                "sentences": [
                    {
                        "en": "I'd like a hot coffee.",
                        "vi": "Tôi muốn một ly cà phê nóng.",
                        "context_vi": "Bạn gọi đồ uống ấm vào buổi sáng lạnh.",
                        "target_form": "coffee"
                    },
                    {
                        "en": "I want a coffee.",
                        "vi": "Tôi muốn cà phê.",
                        "context_vi": "Sai mẫu 2@1.",
                        "target_form": "coffee"
                    },
                    {
                        "en": "We'd like two iced coffee cups.",
                        "vi": "Chúng tôi muốn hai ly cà phê đá.",
                        "context_vi": "Bạn và bạn mình gọi đồ uống mát ở quán.",
                        "target_form": "coffee"
                    }
                ]
            }]
        }"#;

        let calls = Arc::new(AtomicUsize::new(0));
        let llm = LlmRouter::new(vec![Arc::new(MockLlm {
            calls: calls.clone(),
            response: Ok(llm_json.to_string()),
        })])
        .unwrap();
        let store = InMemorySentenceStore::new();

        let report1 = ensure_sentences(&store, &llm, &[(&w, p2)], 2).await;
        assert_eq!(report1.inserted, 2);
        assert_eq!(report1.rejected, 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Second run: already has 2 sentences, should not call LLM or insert duplicates.
        let report2 = ensure_sentences(&store, &llm, &[(&w, p2)], 2).await;
        assert_eq!(report2.missing_pairs, 0);
        assert_eq!(report2.inserted, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn llm_failure_returns_report_and_fallbacks_work() {
        let patterns = default_patterns();
        let seeds = default_seed_sentences();
        let p1 = patterns.iter().find(|p| p.code == "1@1").unwrap();
        let p2 = patterns.iter().find(|p| p.code == "2@1").unwrap();

        let w = make_word(
            "ticket",
            "A1",
            &["1@1", "2@1"],
            vec![ExampleSentence {
                en: "I need a train ticket.".to_string(),
                vi: "Tôi cần một vé tàu.".to_string(),
            }],
        );

        let llm = LlmRouter::new(vec![Arc::new(MockLlm {
            calls: Arc::new(AtomicUsize::new(0)),
            response: Err(LlmError::RateLimited),
        })])
        .unwrap();
        let store = InMemorySentenceStore::new();

        let report = ensure_sentences(&store, &llm, &[(&w, p1)], 2).await;
        assert_eq!(report.inserted, 0);
        assert_eq!(report.errors.len(), 1);

        // Fallback tier 2: word.examples matches 1@1 signature
        let picked_p1 = pick_sentence_with_fallback(p1, Some(&w), &[], &seeds, &HashSet::new())
            .expect("fallback from word.examples");
        assert_eq!(picked_p1.en, "I need a train ticket.");
        assert_eq!(picked_p1.pattern_code, "1@1");

        // match_word_example_to_pattern assigns example to 1@1 (not 2@1)
        let matched = match_word_example_to_pattern("I need a train ticket.", &w, &patterns)
            .expect("should match 1@1");
        assert_eq!(matched.code, "1@1");

        // Fallback tier 3: 2@1 has no matching word.examples -> uses seed sentence
        let picked_p2 = pick_sentence_with_fallback(p2, Some(&w), &[], &seeds, &HashSet::new())
            .expect("fallback from seed");
        assert_eq!(picked_p2.pattern_code, "2@1");
        assert!(picked_p2.target_word_id.is_none());
    }
}
