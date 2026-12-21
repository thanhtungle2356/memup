use crate::db::{
    daily_stats_collection, mistakes_collection, patterns_collection, settings_collection,
    words_collection,
};
use crate::llm::{json::parse_json, router::LlmRouter};
use crate::models::{
    filter_error_tags, settings::APP_SETTINGS_ID, AppSettings, Mistake, Pattern, Word,
};
use crate::services::sentence_check::{count_words, normalize_sentence};
use async_trait::async_trait;
use bson::{doc, oid::ObjectId};
use chrono::Utc;
use mongodb::{options::UpdateOptions, Database};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::warn;

const GRADE_SYSTEM_PROMPT: &str = "\
You are a kind English teacher for a Vietnamese learner. Return ONLY valid JSON, no markdown, no extra text.";

#[derive(Debug, Error)]
pub enum GradeError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Internal(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct GradeRequest {
    pub kind: String,
    pub pattern_code: String,
    #[serde(default)]
    pub word_id: Option<String>,
    pub user_text: String,
    #[serde(default)]
    pub vi: Option<String>,
    #[serde(default)]
    pub reference_en: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeResponse {
    pub source: String,
    pub correct: Option<bool>,
    pub uses_pattern: Option<bool>,
    pub uses_target_word: Option<bool>,
    pub corrected: String,
    pub explain_vi: String,
    pub error_tags: Vec<String>,
    pub mistake_id: Option<String>,
    pub reference: Option<String>,
    pub ai_gradings_left: u32,
}

#[derive(Debug, Deserialize)]
struct RawGradeJson {
    correct: bool,
    #[serde(default)]
    uses_pattern: bool,
    #[serde(default)]
    uses_target_word: bool,
    #[serde(default)]
    corrected: String,
    #[serde(default)]
    explain_vi: String,
    #[serde(default)]
    error_tags: Vec<String>,
}

#[async_trait]
pub trait GradeStore: Send + Sync {
    async fn find_pattern(&self, code: &str) -> Result<Option<Pattern>, String>;
    async fn find_word(&self, id: ObjectId) -> Result<Option<Word>, String>;
    /// Returns `(used_today, daily_cap)`.
    async fn get_quota(&self, date: &str) -> Result<(u32, u32), String>;
    /// Atomically increment `daily_stats.ai_gradings` and return the new total used today.
    async fn increment_ai_gradings(&self, date: &str) -> Result<u32, String>;
    async fn insert_mistake(&self, mistake: &Mistake) -> Result<ObjectId, String>;
}

pub struct MongoGradeStore<'a> {
    db: &'a Database,
    default_settings: &'a AppSettings,
}

impl<'a> MongoGradeStore<'a> {
    pub fn new(db: &'a Database, default_settings: &'a AppSettings) -> Self {
        Self {
            db,
            default_settings,
        }
    }
}

#[async_trait]
impl<'a> GradeStore for MongoGradeStore<'a> {
    async fn find_pattern(&self, code: &str) -> Result<Option<Pattern>, String> {
        patterns_collection(self.db)
            .find_one(doc! { "code": code })
            .await
            .map_err(|e| e.to_string())
    }

    async fn find_word(&self, id: ObjectId) -> Result<Option<Word>, String> {
        words_collection(self.db)
            .find_one(doc! { "_id": id })
            .await
            .map_err(|e| e.to_string())
    }

    async fn get_quota(&self, date: &str) -> Result<(u32, u32), String> {
        let settings = settings_collection(self.db)
            .find_one(doc! { "_id": APP_SETTINGS_ID })
            .await
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| self.default_settings.clone());

        let used = daily_stats_collection(self.db)
            .find_one(doc! { "date": date })
            .await
            .map_err(|e| e.to_string())?
            .map(|s| s.ai_gradings)
            .unwrap_or(0);

        Ok((used, settings.ai_grading_daily_cap))
    }

    async fn increment_ai_gradings(&self, date: &str) -> Result<u32, String> {
        let opts = UpdateOptions::builder().upsert(true).build();
        daily_stats_collection(self.db)
            .update_one(
                doc! { "date": date },
                doc! {
                    "$inc": { "ai_gradings": 1u32 },
                    "$setOnInsert": {
                        "date": date,
                        "planted": 0u32,
                        "reviewed": 0u32,
                        "review_first_try_correct": 0u32,
                        "pattern_planted": 0u32,
                        "pattern_reviewed": 0u32,
                        "pattern_first_try_correct": 0u32,
                        "mistakes_resolved": 0u32,
                    }
                },
            )
            .with_options(opts)
            .await
            .map_err(|e| e.to_string())?;

        let updated = daily_stats_collection(self.db)
            .find_one(doc! { "date": date })
            .await
            .map_err(|e| e.to_string())?
            .map(|s| s.ai_gradings)
            .unwrap_or(1);
        Ok(updated)
    }

    async fn insert_mistake(&self, mistake: &Mistake) -> Result<ObjectId, String> {
        let res = mistakes_collection(self.db)
            .insert_one(mistake)
            .await
            .map_err(|e| e.to_string())?;
        res.inserted_id
            .as_object_id()
            .ok_or_else(|| "inserted mistake did not return ObjectId".to_string())
    }
}

pub fn build_grading_prompt(
    kind: &str,
    pattern: &Pattern,
    target_word: &str,
    user_text: &str,
    vi: Option<&str>,
) -> String {
    let task_description = if kind == "translate" {
        format!(
            "Translate this Vietnamese sentence into English: \"{}\"",
            vi.unwrap_or("")
        )
    } else {
        "Write one natural English sentence using the target pattern and target word.".to_string()
    };

    format!(
        "Task type: {kind}\n\
{task_description}\n\
Target pattern: {} {}\n\
Target word: {target_word}\n\
Learner's answer: \"{user_text}\"\n\n\
Rules:\n\
- correct = true only if the sentence is grammatical, natural enough to say,\n\
  uses the target word, follows the target pattern and (for translate) keeps the meaning.\n\
- Ignore capitalization and final punctuation.\n\
- If correct, corrected must equal the learner's sentence.\n\
- explain_vi: 1-2 short Vietnamese sentences about the MAIN error only. Empty if correct.\n\
- error_tags: zero or more of tense, word_order, preposition, article, agreement, vocabulary, spelling, other.\n\n\
JSON shape: {{\"correct\": bool, \"uses_pattern\": bool, \"uses_target_word\": bool, \
\"corrected\": \"\", \"explain_vi\": \"\", \"error_tags\": []}}",
        pattern.code, pattern.structure
    )
}

fn build_unavailable_reference(
    kind: &str,
    reference_en: Option<&str>,
    pattern: &Pattern,
) -> String {
    if kind == "translate" {
        if let Some(r) = reference_en.map(str::trim).filter(|s| !s.is_empty()) {
            return r.to_string();
        }
    }
    pattern
        .examples
        .iter()
        .map(|ex| format!("{} — {}", ex.en, ex.vi))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Grade a `translate` or `compose` submission according to Section 4.4 & 7.2.
pub async fn grade_submission(
    store: &dyn GradeStore,
    llm: &LlmRouter,
    date_str: &str,
    req: GradeRequest,
) -> Result<GradeResponse, GradeError> {
    let kind = req.kind.trim().to_ascii_lowercase();
    if kind != "translate" && kind != "compose" {
        return Err(GradeError::BadRequest(format!(
            "invalid exercise kind '{}'; expected 'translate' or 'compose'",
            req.kind
        )));
    }

    let user_text = req.user_text.trim();
    if user_text.is_empty() || count_words(user_text) < 2 {
        return Err(GradeError::BadRequest(
            "answer must contain at least 2 words".to_string(),
        ));
    }

    let pattern = store
        .find_pattern(req.pattern_code.trim())
        .await
        .map_err(GradeError::Internal)?
        .ok_or_else(|| GradeError::NotFound(format!("pattern '{}' not found", req.pattern_code)))?;

    let word_oid = match req
        .word_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(
            ObjectId::parse_str(raw)
                .map_err(|_| GradeError::BadRequest(format!("invalid word_id '{raw}'")))?,
        ),
        None => None,
    };

    let target_word = match word_oid {
        Some(oid) => store
            .find_word(oid)
            .await
            .map_err(GradeError::Internal)?
            .map(|w| w.word)
            .unwrap_or_default(),
        None => String::new(),
    };

    let (used, cap) = store
        .get_quota(date_str)
        .await
        .map_err(GradeError::Internal)?;
    let left_before = cap.saturating_sub(used);

    // 1. Exact match shortcut for `translate` (no LLM call, no quota spent).
    if kind == "translate" {
        if let Some(ref ref_en) = req.reference_en {
            if !ref_en.trim().is_empty()
                && normalize_sentence(user_text) == normalize_sentence(ref_en)
            {
                return Ok(GradeResponse {
                    source: "exact".to_string(),
                    correct: Some(true),
                    uses_pattern: Some(true),
                    uses_target_word: Some(true),
                    corrected: user_text.to_string(),
                    explain_vi: String::new(),
                    error_tags: Vec::new(),
                    mistake_id: None,
                    reference: None,
                    ai_gradings_left: left_before,
                });
            }
        }
    }

    // 2. Daily cap check.
    if used >= cap {
        return Ok(GradeResponse {
            source: "unavailable".to_string(),
            correct: None,
            uses_pattern: None,
            uses_target_word: None,
            corrected: String::new(),
            explain_vi: String::new(),
            error_tags: Vec::new(),
            mistake_id: None,
            reference: Some(build_unavailable_reference(
                &kind,
                req.reference_en.as_deref(),
                &pattern,
            )),
            ai_gradings_left: 0,
        });
    }

    // 3. Call LLM providers sequentially, falling back on transport OR malformed/invalid JSON.
    let prompt = build_grading_prompt(&kind, &pattern, &target_word, user_text, req.vi.as_deref());

    let mut valid_ai: Option<RawGradeJson> = None;
    for provider_name in llm.provider_names() {
        let completion = match llm
            .complete_with_provider(Some(provider_name), GRADE_SYSTEM_PROMPT, &prompt, true)
            .await
        {
            Ok(c) => c,
            Err(err) => {
                warn!(provider = provider_name, error = %err, "grading provider call failed");
                continue;
            }
        };

        let parsed: RawGradeJson = match parse_json(&completion.text) {
            Ok(v) => v,
            Err(err) => {
                warn!(provider = provider_name, error = %err, "grading JSON parse failed");
                continue;
            }
        };

        // Spec 7.2: if correct == false and corrected is empty, treat as malformed and try next provider.
        if !parsed.correct && parsed.corrected.trim().is_empty() {
            warn!(
                provider = provider_name,
                "grading response had correct=false with empty corrected; trying next provider"
            );
            continue;
        }

        valid_ai = Some(parsed);
        break;
    }

    let Some(raw) = valid_ai else {
        return Ok(GradeResponse {
            source: "unavailable".to_string(),
            correct: None,
            uses_pattern: None,
            uses_target_word: None,
            corrected: String::new(),
            explain_vi: String::new(),
            error_tags: Vec::new(),
            mistake_id: None,
            reference: Some(build_unavailable_reference(
                &kind,
                req.reference_en.as_deref(),
                &pattern,
            )),
            ai_gradings_left: left_before,
        });
    };

    // Valid AI result received -> increment daily quota counter.
    let new_used = store
        .increment_ai_gradings(date_str)
        .await
        .map_err(GradeError::Internal)?;
    let ai_gradings_left = cap.saturating_sub(new_used);

    // Section 4.4.2: compose requires correct && uses_pattern && uses_target_word; translate only requires correct.
    let final_correct = if kind == "compose" {
        raw.correct && raw.uses_pattern && raw.uses_target_word
    } else {
        raw.correct
    };

    let clean_tags = filter_error_tags(&raw.error_tags);
    let corrected = if final_correct || raw.corrected.trim().is_empty() {
        user_text.to_string()
    } else {
        raw.corrected.trim().to_string()
    };
    let explain_vi = if final_correct {
        String::new()
    } else {
        raw.explain_vi.trim().to_string()
    };

    let mistake_id = if !final_correct {
        let mistake = Mistake {
            id: None,
            pattern_code: pattern.code.clone(),
            intent: pattern.intent.clone(),
            word_id: word_oid,
            exercise_kind: kind,
            user_text: user_text.to_string(),
            corrected: corrected.clone(),
            explain_vi: explain_vi.clone(),
            error_tags: clean_tags.clone(),
            self_graded: false,
            created_at: Utc::now(),
            resolved_at: None,
        };
        let oid = store
            .insert_mistake(&mistake)
            .await
            .map_err(GradeError::Internal)?;
        Some(oid.to_hex())
    } else {
        None
    };

    Ok(GradeResponse {
        source: "ai".to_string(),
        correct: Some(final_correct),
        uses_pattern: Some(raw.uses_pattern),
        uses_target_word: Some(raw.uses_target_word),
        corrected,
        explain_vi,
        error_tags: clean_tags,
        mistake_id,
        reference: None,
        ai_gradings_left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{LlmError, LlmProvider};
    use crate::models::{WordSource, WordStatus};
    use crate::seed::patterns::default_patterns;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::sync::Mutex;

    struct InMemoryGradeStore {
        patterns: Vec<Pattern>,
        words: Vec<Word>,
        used: Mutex<u32>,
        cap: u32,
        mistakes: Mutex<Vec<Mistake>>,
    }

    impl InMemoryGradeStore {
        fn new(used: u32, cap: u32) -> Self {
            let now = Utc::now();
            let word = Word {
                id: Some(ObjectId::parse_str("507f1f77bcf86cd799439011").unwrap()),
                word: "umbrella".to_string(),
                word_key: "umbrella".to_string(),
                lemma: Some("umbrella".to_string()),
                ipa: None,
                meaning_vi: "cái ô".to_string(),
                meaning_vi_ai: None,
                definition_en: None,
                pos: Some("noun".to_string()),
                examples: vec![],
                collocations: vec![],
                fit_patterns: vec!["12@1".to_string()],
                cefr: Some("A2".to_string()),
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
            };
            Self {
                patterns: default_patterns(),
                words: vec![word],
                used: Mutex::new(used),
                cap,
                mistakes: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl GradeStore for InMemoryGradeStore {
        async fn find_pattern(&self, code: &str) -> Result<Option<Pattern>, String> {
            Ok(self.patterns.iter().find(|p| p.code == code).cloned())
        }

        async fn find_word(&self, id: ObjectId) -> Result<Option<Word>, String> {
            Ok(self.words.iter().find(|w| w.id == Some(id)).cloned())
        }

        async fn get_quota(&self, _date: &str) -> Result<(u32, u32), String> {
            Ok((*self.used.lock().await, self.cap))
        }

        async fn increment_ai_gradings(&self, _date: &str) -> Result<u32, String> {
            let mut u = self.used.lock().await;
            *u += 1;
            Ok(*u)
        }

        async fn insert_mistake(&self, mistake: &Mistake) -> Result<ObjectId, String> {
            let oid = ObjectId::new();
            let mut m = mistake.clone();
            m.id = Some(oid);
            self.mistakes.lock().await.push(m);
            Ok(oid)
        }
    }

    struct StubProvider {
        name: &'static str,
        calls: Arc<AtomicUsize>,
        reply: Result<String, ()>,
    }

    #[async_trait]
    impl LlmProvider for StubProvider {
        fn name(&self) -> &'static str {
            self.name
        }

        async fn complete(
            &self,
            _system: &str,
            _user: &str,
            _json_mode: bool,
        ) -> Result<String, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match &self.reply {
                Ok(s) => Ok(s.clone()),
                Err(()) => Err(LlmError::RateLimited),
            }
        }
    }

    #[tokio::test]
    async fn rejects_empty_or_single_word_and_unknown_pattern() {
        let store = InMemoryGradeStore::new(0, 60);
        let llm = LlmRouter::new(vec![Arc::new(StubProvider {
            name: "p1",
            calls: Arc::new(AtomicUsize::new(0)),
            reply: Ok("{}".to_string()),
        })])
        .unwrap();

        let err1 = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "compose".to_string(),
                pattern_code: "12@1".to_string(),
                word_id: None,
                user_text: "Hello".to_string(),
                vi: None,
                reference_en: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err1, GradeError::BadRequest(_)));

        let err2 = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "compose".to_string(),
                pattern_code: "99@1".to_string(),
                word_id: None,
                user_text: "I need water".to_string(),
                vi: None,
                reference_en: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err2, GradeError::NotFound(_)));
    }

    #[tokio::test]
    async fn translate_exact_match_skips_llm_and_quota() {
        let store = InMemoryGradeStore::new(10, 60);
        let calls = Arc::new(AtomicUsize::new(0));
        let llm = LlmRouter::new(vec![Arc::new(StubProvider {
            name: "p1",
            calls: calls.clone(),
            reply: Ok("should not be called".to_string()),
        })])
        .unwrap();

        let resp = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "translate".to_string(),
                pattern_code: "2@1".to_string(),
                word_id: None,
                user_text: "i’d like a black coffee".to_string(),
                vi: Some("Tôi muốn một ly cà phê đen.".to_string()),
                reference_en: Some("I'd like a black coffee.".to_string()),
            },
        )
        .await
        .unwrap();

        assert_eq!(resp.source, "exact");
        assert_eq!(resp.correct, Some(true));
        assert_eq!(resp.ai_gradings_left, 50);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn cap_reached_returns_unavailable_without_calling_llm() {
        let store = InMemoryGradeStore::new(60, 60);
        let calls = Arc::new(AtomicUsize::new(0));
        let llm = LlmRouter::new(vec![Arc::new(StubProvider {
            name: "p1",
            calls: calls.clone(),
            reply: Ok("{}".to_string()),
        })])
        .unwrap();

        let resp = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "compose".to_string(),
                pattern_code: "12@1".to_string(),
                word_id: Some("507f1f77bcf86cd799439011".to_string()),
                user_text: "I didn't bring my umbrella.".to_string(),
                vi: None,
                reference_en: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(resp.source, "unavailable");
        assert_eq!(resp.correct, None);
        assert!(resp.reference.is_some());
        assert_eq!(resp.ai_gradings_left, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn wrong_answer_creates_mistake_filters_unknown_tags_and_falls_back_on_bad_json() {
        let store = InMemoryGradeStore::new(0, 60);
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let llm = LlmRouter::new(vec![
            Arc::new(StubProvider {
                name: "gemini",
                calls: c1.clone(),
                // Bad response: correct=false with empty corrected -> must try next provider
                reply: Ok(
                    r#"{"correct":false,"uses_pattern":true,"uses_target_word":true,"corrected":"","explain_vi":"sai","error_tags":["tense"]}"#
                        .to_string(),
                ),
            }),
            Arc::new(StubProvider {
                name: "groq",
                calls: c2.clone(),
                reply: Ok(
                    r#"{"correct":false,"uses_pattern":true,"uses_target_word":true,"corrected":"I didn't bring my umbrella.","explain_vi":"Sau didn't dùng động từ nguyên mẫu.","error_tags":["tense","bogus_tag"]}"#
                        .to_string(),
                ),
            }),
        ])
        .unwrap();

        let resp = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "compose".to_string(),
                pattern_code: "12@1".to_string(),
                word_id: Some("507f1f77bcf86cd799439011".to_string()),
                user_text: "I didn't brought my umbrella.".to_string(),
                vi: None,
                reference_en: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(c1.load(Ordering::SeqCst), 1);
        assert_eq!(c2.load(Ordering::SeqCst), 1);
        assert_eq!(resp.source, "ai");
        assert_eq!(resp.correct, Some(false));
        assert_eq!(resp.corrected, "I didn't bring my umbrella.");
        assert_eq!(resp.error_tags, vec!["tense"]);
        assert!(resp.mistake_id.is_some());
        assert_eq!(resp.ai_gradings_left, 59);
        assert_eq!(store.mistakes.lock().await.len(), 1);
    }

    #[tokio::test]
    async fn all_providers_broken_returns_unavailable_without_spending_quota() {
        let store = InMemoryGradeStore::new(5, 60);
        let llm = LlmRouter::new(vec![
            Arc::new(StubProvider {
                name: "gemini",
                calls: Arc::new(AtomicUsize::new(0)),
                reply: Ok("not json at all".to_string()),
            }),
            Arc::new(StubProvider {
                name: "groq",
                calls: Arc::new(AtomicUsize::new(0)),
                reply: Err(()),
            }),
        ])
        .unwrap();

        let resp = grade_submission(
            &store,
            &llm,
            "2026-12-21",
            GradeRequest {
                kind: "translate".to_string(),
                pattern_code: "1@1".to_string(),
                word_id: None,
                user_text: "I need phone".to_string(),
                vi: Some("Tôi cần điện thoại".to_string()),
                reference_en: Some("I need a phone.".to_string()),
            },
        )
        .await
        .unwrap();

        assert_eq!(resp.source, "unavailable");
        assert_eq!(resp.reference.as_deref(), Some("I need a phone."));
        assert_eq!(resp.ai_gradings_left, 55);
    }
}
