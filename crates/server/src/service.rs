use crate::error::ApiError;
use async_trait::async_trait;
use bson::{doc, oid::ObjectId};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use futures::TryStreamExt;
use memup_core::{
    db::{
        daily_stats_collection, intents_collection, mistakes_collection,
        pattern_progress_collection, patterns_collection, progress_collection, settings_collection,
        words_collection,
    },
    importers::prepedu::normalize_ipa,
    llm::router::LlmRouter,
    models::{
        settings::{
            default_accent, default_ai_grading_daily_cap, default_audio_source,
            default_daily_review_cap, default_min_words_per_new_pattern,
            default_new_patterns_per_day, default_pattern_session_size, default_session_chunk,
            APP_SETTINGS_ID,
        },
        AppSettings, CefrSource, DailyStats, ExampleSentence, Intent, MemriseMeta, Mistake,
        Pattern, PatternProgress, Progress, Register, Word, WordSource, WordStatus,
    },
    seed::patterns::{default_intents, default_patterns},
    services::{
        daily::get_or_create_today_batch,
        distractors::{build_for, load_distractor_candidates, Distractors},
        enrichment::{enrich_batch_manual, EnrichReport},
        generator::{
            accept_generated_words, generate_words, AcceptReport, GeneratedItem, GeneratorError,
        },
        labeling::label_batch,
        pattern_grade::{
            grade_submission, GradeError, GradeRequest, GradeResponse, MongoGradeStore,
        },
        pattern_session::{build_session, PatternSessionResponse},
        stats::{compute_accuracy, compute_streak, count_due_buckets},
    },
    srs,
    taxonomy::{is_valid_topic, is_valid_track, normalize_word_key, Cefr},
};
use mongodb::{
    error::{ErrorKind, WriteFailure},
    options::{FindOptions, ReplaceOptions, UpdateOptions},
    Database,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use tracing::warn;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressSummary {
    pub level: u8,
    pub due_at: DateTime<Utc>,
    pub reps: u32,
    pub lapses: u32,
}

impl From<&Progress> for ProgressSummary {
    fn from(p: &Progress) -> Self {
        Self {
            level: p.level,
            due_at: p.due_at,
            reps: p.reps,
            lapses: p.lapses,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordDto {
    pub id: String,
    pub word: String,
    pub word_key: String,
    pub lemma: Option<String>,
    pub ipa: Option<String>,
    pub meaning_vi: String,
    pub meaning_vi_ai: Option<String>,
    pub definition_en: Option<String>,
    pub pos: Option<String>,
    pub examples: Vec<ExampleSentence>,
    pub collocations: Vec<String>,
    pub fit_patterns: Vec<String>,
    pub cefr: Option<String>,
    pub cefr_source: Option<CefrSource>,
    pub tracks: Vec<String>,
    pub topics: Vec<String>,
    pub audio_url: Option<String>,
    pub source: WordSource,
    pub source_ref: Option<String>,
    pub source_order: Option<i64>,
    pub memrise: Option<MemriseMeta>,
    pub status: WordStatus,
    pub labeled: bool,
    pub enriched: bool,
    pub enrich_attempts: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub progress: Option<ProgressSummary>,
}

impl From<Word> for WordDto {
    fn from(w: Word) -> Self {
        Self {
            id: w.id.map(|id| id.to_hex()).unwrap_or_default(),
            word: w.word,
            word_key: w.word_key,
            lemma: w.lemma,
            ipa: w.ipa,
            meaning_vi: w.meaning_vi,
            meaning_vi_ai: w.meaning_vi_ai,
            definition_en: w.definition_en,
            pos: w.pos,
            examples: w.examples,
            collocations: w.collocations,
            fit_patterns: w.fit_patterns,
            cefr: w.cefr,
            cefr_source: w.cefr_source,
            tracks: w.tracks,
            topics: w.topics,
            audio_url: w.audio_url,
            source: w.source,
            source_ref: w.source_ref,
            source_order: w.source_order,
            memrise: w.memrise,
            status: w.status,
            labeled: w.labeled,
            enriched: w.enriched,
            enrich_attempts: w.enrich_attempts,
            created_at: w.created_at,
            updated_at: w.updated_at,
            progress: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressDto {
    pub word_id: String,
    pub level: u8,
    pub due_at: DateTime<Utc>,
    pub reps: u32,
    pub lapses: u32,
    pub plant_mistakes: u32,
    pub planted_at: DateTime<Utc>,
    pub last_reviewed_at: Option<DateTime<Utc>>,
    pub last_result_id: String,
}

impl From<Progress> for ProgressDto {
    fn from(p: Progress) -> Self {
        Self {
            word_id: p.word_id.to_hex(),
            level: p.level,
            due_at: p.due_at,
            reps: p.reps,
            lapses: p.lapses,
            plant_mistakes: p.plant_mistakes,
            planted_at: p.planted_at,
            last_reviewed_at: p.last_reviewed_at,
            last_result_id: p.last_result_id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnWordItem {
    pub word: WordDto,
    pub ready: bool,
    pub distractors: Option<Distractors>,
    pub progress: Option<ProgressDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnCounts {
    pub total: usize,
    pub planted: usize,
    pub remaining: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnTodayResponse {
    pub date: String,
    pub chunk_size: u32,
    pub words: Vec<LearnWordItem>,
    pub counts: LearnCounts,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlantWordRequest {
    pub word_id: String,
    pub result_id: String,
    #[serde(default)]
    pub mistakes: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReviewDueQuery {
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewDueItem {
    pub word: WordDto,
    pub distractors: Option<Distractors>,
    pub progress: ProgressDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewDueResponse {
    pub items: Vec<ReviewDueItem>,
    pub total_due: usize,
    pub cap: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReviewResultRequest {
    pub word_id: String,
    pub result_id: String,
    pub first_try_correct: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayStatsResponse {
    pub date: String,
    pub planted: u32,
    pub reviewed: u32,
    pub accuracy: Option<f64>,
    pub due_now: usize,
    pub due_tomorrow: usize,
    pub streak: u32,
    pub pattern_planted: u32,
    pub pattern_reviewed: u32,
    pub patterns_due: usize,
    pub ai_gradings_left: u32,
    pub mistakes_resolved: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternProgressDto {
    pub pattern_code: String,
    pub level: u8,
    pub due_at: DateTime<Utc>,
    pub reps: u32,
    pub lapses: u32,
    pub planted_at: DateTime<Utc>,
    pub last_reviewed_at: Option<DateTime<Utc>>,
    pub last_result_id: String,
}

impl From<PatternProgress> for PatternProgressDto {
    fn from(p: PatternProgress) -> Self {
        Self {
            pattern_code: p.pattern_code,
            level: p.level,
            due_at: p.due_at,
            reps: p.reps,
            lapses: p.lapses,
            planted_at: p.planted_at,
            last_reviewed_at: p.last_reviewed_at,
            last_result_id: p.last_result_id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternDto {
    pub code: String,
    pub name_vi: String,
    pub structure: String,
    pub examples: Vec<ExampleSentence>,
    pub level: u8,
    pub cefr_range: Vec<String>,
    pub fits_pos: Vec<String>,
    pub intent: String,
    pub register: Register,
    pub note_vi: String,
    pub progress: Option<PatternProgressDto>,
    pub available_words: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentPatternItem {
    pub code: String,
    pub name_vi: String,
    pub structure: String,
    pub register: Register,
    pub note_vi: String,
    pub examples: Vec<ExampleSentence>,
    pub progress: Option<PatternProgressDto>,
    pub available_words: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentDto {
    pub code: String,
    pub name_vi: String,
    pub goal_vi: String,
    pub order: u8,
    pub level: u8,
    pub patterns: Vec<IntentPatternItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentsResponse {
    pub intents: Vec<IntentDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlantPatternRequest {
    pub pattern_code: String,
    pub result_id: String,
    #[serde(default)]
    pub mistakes: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatternResultRequest {
    pub pattern_code: String,
    pub result_id: String,
    pub first_try_correct: bool,
    #[serde(default)]
    pub resolves_mistake_ids: Vec<String>,
    #[serde(default)]
    pub resolve_only: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateMistakeRequest {
    pub pattern_code: String,
    #[serde(default)]
    pub word_id: Option<String>,
    pub exercise_kind: String,
    pub user_text: String,
    #[serde(default = "default_true")]
    pub self_graded: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListMistakesQuery {
    pub resolved: Option<bool>,
    pub pattern_code: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MistakeDto {
    pub id: String,
    pub pattern_code: String,
    pub intent: String,
    pub word_id: Option<String>,
    pub exercise_kind: String,
    pub user_text: String,
    pub corrected: String,
    pub explain_vi: String,
    pub error_tags: Vec<String>,
    pub self_graded: bool,
    pub created_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

impl From<Mistake> for MistakeDto {
    fn from(m: Mistake) -> Self {
        Self {
            id: m.id.map(|id| id.to_hex()).unwrap_or_default(),
            pattern_code: m.pattern_code,
            intent: m.intent,
            word_id: m.word_id.map(|id| id.to_hex()),
            exercise_kind: m.exercise_kind,
            user_text: m.user_text,
            corrected: m.corrected,
            explain_vi: m.explain_vi,
            error_tags: m.error_tags,
            self_graded: m.self_graded,
            created_at: m.created_at,
            resolved_at: m.resolved_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListMistakesResponse {
    pub items: Vec<MistakeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayWordsResponse {
    pub date: String,
    pub settings: SettingsPayload,
    pub words: Vec<WordDto>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListWordsQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub cefr: Option<String>,
    pub track: Option<String>,
    pub topic: Option<String>,
    pub labeled: Option<bool>,
    pub enriched: Option<bool>,
    pub q: Option<String>,
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListWordsResponse {
    pub items: Vec<WordDto>,
    pub total: u64,
    pub page: u64,
    pub page_size: u64,
    pub stats_by_cefr: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateWordRequest {
    pub word: String,
    pub meaning_vi: Option<String>,
    pub ipa: Option<String>,
    pub cefr: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PatchWordRequest {
    pub status: Option<String>,
    pub meaning_vi: Option<String>,
    pub ipa: Option<String>,
    pub examples: Option<Vec<ExampleSentence>>,
    pub cefr: Option<String>,
    pub tracks: Option<Vec<String>>,
    pub topics: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsPayload {
    pub daily_new_words: u32,
    pub target_cefr: String,
    pub track: String,
    pub focus_topics: Vec<String>,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_audio_source")]
    pub audio_source: String,
    #[serde(default = "default_daily_review_cap")]
    pub daily_review_cap: u32,
    #[serde(default = "default_session_chunk")]
    pub session_chunk: u32,
    #[serde(default = "default_new_patterns_per_day")]
    pub new_patterns_per_day: u32,
    #[serde(default = "default_pattern_session_size")]
    pub pattern_session_size: u32,
    #[serde(default = "default_ai_grading_daily_cap")]
    pub ai_grading_daily_cap: u32,
    #[serde(default = "default_min_words_per_new_pattern")]
    pub min_words_per_new_pattern: u32,
}

impl From<AppSettings> for SettingsPayload {
    fn from(s: AppSettings) -> Self {
        Self {
            daily_new_words: s.daily_new_words,
            target_cefr: s.target_cefr,
            track: s.track,
            focus_topics: s.focus_topics,
            accent: s.accent,
            audio_source: s.audio_source,
            daily_review_cap: s.daily_review_cap,
            session_chunk: s.session_chunk,
            new_patterns_per_day: s.new_patterns_per_day,
            pattern_session_size: s.pattern_session_size,
            ai_grading_daily_cap: s.ai_grading_daily_cap,
            min_words_per_new_pattern: s.min_words_per_new_pattern,
        }
    }
}

#[async_trait]
pub trait AppService: Send + Sync {
    async fn today_words(&self) -> Result<TodayWordsResponse, ApiError>;
    async fn learn_today(&self) -> Result<LearnTodayResponse, ApiError>;
    async fn plant_word(&self, req: PlantWordRequest) -> Result<ProgressDto, ApiError>;
    async fn review_due(&self, q: ReviewDueQuery) -> Result<ReviewDueResponse, ApiError>;
    async fn submit_review_result(&self, req: ReviewResultRequest)
        -> Result<ProgressDto, ApiError>;
    async fn stats_today(&self) -> Result<TodayStatsResponse, ApiError>;
    async fn list_words(&self, q: ListWordsQuery) -> Result<ListWordsResponse, ApiError>;
    async fn create_word(&self, req: CreateWordRequest) -> Result<WordDto, ApiError>;
    async fn patch_word(&self, id: &str, req: PatchWordRequest) -> Result<WordDto, ApiError>;
    async fn mark_word_known(&self, id: &str) -> Result<WordDto, ApiError>;
    async fn reset_word_progress(&self, id: &str) -> Result<WordDto, ApiError>;
    async fn enrich_words(&self, ids: Vec<String>) -> Result<EnrichReport, ApiError>;
    async fn generate(
        &self,
        cefr: Cefr,
        track: String,
        topic: String,
        count: usize,
    ) -> Result<Vec<GeneratedItem>, ApiError>;
    async fn accept_generated(
        &self,
        items: Vec<GeneratedItem>,
        set_focus: bool,
    ) -> Result<AcceptReport, ApiError>;
    async fn list_intents(&self) -> Result<IntentsResponse, ApiError>;
    async fn list_patterns(&self) -> Result<Vec<PatternDto>, ApiError>;
    async fn pattern_session(&self) -> Result<PatternSessionResponse, ApiError>;
    async fn grade_pattern(&self, req: GradeRequest) -> Result<GradeResponse, ApiError>;
    async fn plant_pattern(&self, req: PlantPatternRequest)
        -> Result<PatternProgressDto, ApiError>;
    async fn submit_pattern_result(
        &self,
        req: PatternResultRequest,
    ) -> Result<PatternProgressDto, ApiError>;
    async fn create_mistake(&self, req: CreateMistakeRequest) -> Result<MistakeDto, ApiError>;
    async fn list_mistakes(&self, q: ListMistakesQuery) -> Result<ListMistakesResponse, ApiError>;
    async fn get_settings(&self) -> Result<SettingsPayload, ApiError>;
    async fn put_settings(&self, req: SettingsPayload) -> Result<SettingsPayload, ApiError>;
}

pub struct MongoAppService {
    db: Database,
    llm: Arc<LlmRouter>,
    tz: Tz,
    default_settings: AppSettings,
}

impl MongoAppService {
    pub fn new(db: Database, llm: Arc<LlmRouter>, tz: Tz, default_settings: AppSettings) -> Self {
        Self {
            db,
            llm,
            tz,
            default_settings,
        }
    }
}

#[async_trait]
impl AppService for MongoAppService {
    async fn today_words(&self) -> Result<TodayWordsResponse, ApiError> {
        let res = get_or_create_today_batch(&self.db, &self.llm, self.tz, &self.default_settings)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(TodayWordsResponse {
            date: res.date,
            settings: res.settings.into(),
            words: res.words.into_iter().map(WordDto::from).collect(),
        })
    }

    async fn learn_today(&self) -> Result<LearnTodayResponse, ApiError> {
        let res = get_or_create_today_batch(&self.db, &self.llm, self.tz, &self.default_settings)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let visible: Vec<Word> = res
            .words
            .into_iter()
            .filter(|w| !matches!(w.status, WordStatus::Skip | WordStatus::Known))
            .collect();

        let word_ids: Vec<ObjectId> = visible.iter().filter_map(|w| w.id).collect();
        let mut progress_map: HashMap<ObjectId, Progress> = HashMap::new();
        if !word_ids.is_empty() {
            let docs: Vec<Progress> = progress_collection(&self.db)
                .find(doc! { "word_id": { "$in": &word_ids } })
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?
                .try_collect()
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;
            for p in docs {
                progress_map.insert(p.word_id, p);
            }
        }

        let candidates = load_distractor_candidates(&self.db, &visible)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let mut items = Vec::with_capacity(visible.len());
        let mut planted = 0usize;
        for w in visible {
            let ready = w.meaning_display().is_some();
            let distractors = if ready {
                build_for(&w, &candidates)
            } else {
                None
            };
            let prog =
                w.id.and_then(|id| progress_map.remove(&id))
                    .map(ProgressDto::from);
            if prog.is_some() {
                planted += 1;
            }
            items.push(LearnWordItem {
                word: WordDto::from(w),
                ready,
                distractors,
                progress: prog,
            });
        }

        let total = items.len();
        let remaining = total.saturating_sub(planted);
        Ok(LearnTodayResponse {
            date: res.date,
            chunk_size: res.settings.session_chunk,
            words: items,
            counts: LearnCounts {
                total,
                planted,
                remaining,
            },
        })
    }

    async fn plant_word(&self, req: PlantWordRequest) -> Result<ProgressDto, ApiError> {
        let oid = ObjectId::parse_str(&req.word_id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word_id '{}'", req.word_id)))?;
        let result_id = req.result_id.trim();
        if result_id.is_empty() {
            return Err(ApiError::BadRequest(
                "result_id must not be empty".to_string(),
            ));
        }

        let words_coll = words_collection(&self.db);
        let word = words_coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{}' not found", req.word_id)))?;

        if !matches!(word.status, WordStatus::Queued | WordStatus::Learning) {
            return Err(ApiError::BadRequest(format!(
                "word status '{}' cannot be planted",
                word.status.as_str()
            )));
        }

        if word.meaning_display().is_none() {
            return Err(ApiError::NotReady(
                "word does not have a Vietnamese meaning yet".to_string(),
            ));
        }

        let today = Utc::now().with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();
        let new_progress = srs::plant(oid, today, self.tz, result_id, req.mistakes);
        let prog_coll = progress_collection(&self.db);

        match prog_coll.insert_one(&new_progress).await {
            Ok(_) => {
                let now_bson =
                    bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?;
                let _ = words_coll
                    .update_one(
                        doc! { "_id": oid },
                        doc! { "$set": { "status": "learning", "updated_at": now_bson } },
                    )
                    .await;

                let opts = UpdateOptions::builder().upsert(true).build();
                let _ = daily_stats_collection(&self.db)
                    .update_one(
                        doc! { "date": &date_str },
                        doc! {
                            "$inc": { "planted": 1u32 },
                            "$setOnInsert": {
                                "date": &date_str,
                                "reviewed": 0u32,
                                "review_first_try_correct": 0u32
                            }
                        },
                    )
                    .with_options(opts)
                    .await;

                Ok(ProgressDto::from(new_progress))
            }
            Err(err) if is_duplicate_key_error(&err) => {
                let existing = prog_coll
                    .find_one(doc! { "word_id": oid })
                    .await
                    .map_err(|e| ApiError::Internal(e.to_string()))?
                    .ok_or_else(|| {
                        ApiError::Internal("duplicate progress disappeared".to_string())
                    })?;
                Ok(ProgressDto::from(existing))
            }
            Err(err) => Err(ApiError::Internal(err.to_string())),
        }
    }

    async fn review_due(&self, q: ReviewDueQuery) -> Result<ReviewDueResponse, ApiError> {
        let settings = settings_collection(&self.db)
            .find_one(doc! { "_id": APP_SETTINGS_ID })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or_else(|| self.default_settings.clone());

        let cap = q.limit.unwrap_or(settings.daily_review_cap).clamp(1, 200);
        let now_bson = bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?;

        let opts = FindOptions::builder().sort(doc! { "due_at": 1 }).build();
        let due_progress: Vec<Progress> = progress_collection(&self.db)
            .find(doc! { "due_at": { "$lte": now_bson } })
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        if due_progress.is_empty() {
            return Ok(ReviewDueResponse {
                items: Vec::new(),
                total_due: 0,
                cap,
            });
        }

        let due_ids: Vec<ObjectId> = due_progress.iter().map(|p| p.word_id).collect();
        // Exclude `status = skip` in the query (keep `learning` and `known` with progress).
        let active_words: Vec<Word> = words_collection(&self.db)
            .find(doc! {
                "_id": { "$in": &due_ids },
                "status": { "$ne": "skip" }
            })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let mut words_by_id: HashMap<ObjectId, Word> = active_words
            .into_iter()
            .filter_map(|w| w.id.map(|id| (id, w)))
            .collect();

        // Preserve due_at ascending order; count total_due before applying cap.
        let mut eligible: Vec<(Progress, Word)> = Vec::new();
        for p in due_progress {
            if let Some(w) = words_by_id.remove(&p.word_id) {
                eligible.push((p, w));
            }
        }

        let total_due = eligible.len();
        eligible.truncate(cap as usize);

        let target_words: Vec<Word> = eligible.iter().map(|(_, w)| w.clone()).collect();
        let candidates = load_distractor_candidates(&self.db, &target_words)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let items = eligible
            .into_iter()
            .map(|(p, w)| {
                let distractors = build_for(&w, &candidates);
                ReviewDueItem {
                    word: WordDto::from(w),
                    distractors,
                    progress: ProgressDto::from(p),
                }
            })
            .collect();

        Ok(ReviewDueResponse {
            items,
            total_due,
            cap,
        })
    }

    async fn submit_review_result(
        &self,
        req: ReviewResultRequest,
    ) -> Result<ProgressDto, ApiError> {
        let oid = ObjectId::parse_str(&req.word_id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word_id '{}'", req.word_id)))?;
        let result_id = req.result_id.trim();
        if result_id.is_empty() {
            return Err(ApiError::BadRequest(
                "result_id must not be empty".to_string(),
            ));
        }

        let prog_coll = progress_collection(&self.db);
        let existing = prog_coll
            .find_one(doc! { "word_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| {
                ApiError::NotFound(format!("progress for word '{}' not found", req.word_id))
            })?;

        if existing.last_result_id == result_id {
            return Ok(ProgressDto::from(existing));
        }

        let today = Utc::now().with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();
        let next = srs::apply_review(&existing, req.first_try_correct, today, self.tz, result_id);

        let due_bson =
            bson::to_bson(&next.due_at).map_err(|e| ApiError::Internal(e.to_string()))?;
        let reviewed_bson =
            bson::to_bson(&next.last_reviewed_at).map_err(|e| ApiError::Internal(e.to_string()))?;

        // Atomic idempotent update: only apply if last_result_id != result_id.
        let updated = prog_coll
            .find_one_and_update(
                doc! { "word_id": oid, "last_result_id": { "$ne": result_id } },
                doc! {
                    "$set": {
                        "level": next.level as i32,
                        "due_at": due_bson,
                        "reps": next.reps,
                        "lapses": next.lapses,
                        "last_reviewed_at": reviewed_bson,
                        "last_result_id": result_id,
                    }
                },
            )
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        if updated.is_some() {
            let correct_inc: u32 = if req.first_try_correct { 1 } else { 0 };
            let opts = UpdateOptions::builder().upsert(true).build();
            let _ = daily_stats_collection(&self.db)
                .update_one(
                    doc! { "date": &date_str },
                    doc! {
                        "$inc": {
                            "reviewed": 1u32,
                            "review_first_try_correct": correct_inc,
                        },
                        "$setOnInsert": {
                            "date": &date_str,
                            "planted": 0u32,
                        }
                    },
                )
                .with_options(opts)
                .await;
            return Ok(ProgressDto::from(next));
        }

        // Another concurrent request with the same result_id already applied it.
        let current = prog_coll
            .find_one(doc! { "word_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| {
                ApiError::NotFound(format!("progress for word '{}' not found", req.word_id))
            })?;
        Ok(ProgressDto::from(current))
    }

    async fn stats_today(&self) -> Result<TodayStatsResponse, ApiError> {
        let now = Utc::now();
        let today = now.with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();

        let all_stats: Vec<DailyStats> = daily_stats_collection(&self.db)
            .find(doc! {})
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let mut planted = 0u32;
        let mut reviewed = 0u32;
        let mut first_try_correct = 0u32;
        let mut pattern_planted = 0u32;
        let mut pattern_reviewed = 0u32;
        let mut ai_gradings_used = 0u32;
        let mut mistakes_resolved = 0u32;
        let mut study_dates: Vec<NaiveDate> = Vec::new();

        for s in all_stats {
            if s.date == date_str {
                planted = s.planted;
                reviewed = s.reviewed;
                first_try_correct = s.review_first_try_correct;
                pattern_planted = s.pattern_planted;
                pattern_reviewed = s.pattern_reviewed;
                ai_gradings_used = s.ai_gradings;
                mistakes_resolved = s.mistakes_resolved;
            }
            if s.planted + s.reviewed + s.pattern_planted + s.pattern_reviewed + s.mistakes_resolved
                > 0
            {
                if let Ok(parsed) = NaiveDate::parse_from_str(&s.date, "%Y-%m-%d") {
                    study_dates.push(parsed);
                }
            }
        }

        let settings = settings_collection(&self.db)
            .find_one(doc! { "_id": APP_SETTINGS_ID })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or_else(|| self.default_settings.clone());
        let ai_gradings_left = settings
            .ai_grading_daily_cap
            .saturating_sub(ai_gradings_used);

        let now_bson = bson::to_bson(&now).map_err(|e| ApiError::Internal(e.to_string()))?;
        let patterns_due = pattern_progress_collection(&self.db)
            .count_documents(doc! { "due_at": { "$lte": now_bson } })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))? as usize;

        let streak = compute_streak(&study_dates, today);
        let accuracy = compute_accuracy(reviewed, first_try_correct);

        // Fetch progress due before day_after_tomorrow to compute due_now & due_tomorrow.
        let day_after_start = srs::start_of_day_utc(today + chrono::Duration::days(2), self.tz);
        let day_after_bson =
            bson::to_bson(&day_after_start).map_err(|e| ApiError::Internal(e.to_string()))?;
        let candidate_progress: Vec<Progress> = progress_collection(&self.db)
            .find(doc! { "due_at": { "$lt": day_after_bson } })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let (due_now, due_tomorrow) = if candidate_progress.is_empty() {
            (0, 0)
        } else {
            let ids: Vec<ObjectId> = candidate_progress.iter().map(|p| p.word_id).collect();
            let active_words: Vec<Word> = words_collection(&self.db)
                .find(doc! {
                    "_id": { "$in": &ids },
                    "status": { "$ne": "skip" }
                })
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?
                .try_collect()
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;
            let active_ids: HashSet<ObjectId> =
                active_words.into_iter().filter_map(|w| w.id).collect();
            count_due_buckets(&candidate_progress, &active_ids, now, today, self.tz)
        };

        Ok(TodayStatsResponse {
            date: date_str,
            planted,
            reviewed,
            accuracy,
            due_now,
            due_tomorrow,
            streak,
            pattern_planted,
            pattern_reviewed,
            patterns_due,
            ai_gradings_left,
            mistakes_resolved,
        })
    }

    async fn list_words(&self, q: ListWordsQuery) -> Result<ListWordsResponse, ApiError> {
        let page = q.page.unwrap_or(1).max(1);
        let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
        let skip = (page - 1) * page_size;

        let mut filter = doc! {};
        if let Some(src) = q.source.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = WordSource::parse(src)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid source '{src}'")))?;
            filter.insert("source", parsed.as_str());
        }
        if let Some(status) = q.status.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = WordStatus::parse(status)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid status '{status}'")))?;
            filter.insert("status", parsed.as_str());
        }
        if let Some(cefr) = q.cefr.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = Cefr::parse(cefr)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{cefr}'")))?;
            filter.insert("cefr", parsed.as_str());
        }
        if let Some(track) = q.track.as_deref().filter(|s| !s.trim().is_empty()) {
            let t = track.trim().to_ascii_lowercase();
            if !is_valid_track(&t) {
                return Err(ApiError::BadRequest(format!("invalid track '{track}'")));
            }
            filter.insert("tracks", t);
        }
        if let Some(topic) = q.topic.as_deref().filter(|s| !s.trim().is_empty()) {
            let t = topic.trim().to_ascii_lowercase();
            if !is_valid_topic(&t) {
                return Err(ApiError::BadRequest(format!("invalid topic '{topic}'")));
            }
            filter.insert("topics", t);
        }
        if let Some(labeled) = q.labeled {
            filter.insert("labeled", labeled);
        }
        if let Some(enriched) = q.enriched {
            filter.insert("enriched", enriched);
        }
        if let Some(search) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let escaped = regex_escape(search);
            filter.insert(
                "$or",
                vec![
                    doc! { "word": { "$regex": &escaped, "$options": "i" } },
                    doc! { "meaning_vi": { "$regex": &escaped, "$options": "i" } },
                    doc! { "definition_en": { "$regex": &escaped, "$options": "i" } },
                ],
            );
        }

        let coll = words_collection(&self.db);
        let total = coll
            .count_documents(filter.clone())
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let opts = FindOptions::builder()
            .skip(skip)
            .limit(page_size as i64)
            .sort(doc! { "created_at": -1, "word_key": 1 })
            .build();
        let items: Vec<Word> = coll
            .find(filter)
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        // Fetch progress for all word IDs on the current page in one `$in` query.
        let page_ids: Vec<ObjectId> = items.iter().filter_map(|w| w.id).collect();
        let mut prog_by_word: HashMap<ObjectId, ProgressSummary> = HashMap::new();
        if !page_ids.is_empty() {
            let progs: Vec<Progress> = progress_collection(&self.db)
                .find(doc! { "word_id": { "$in": &page_ids } })
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?
                .try_collect()
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;
            for p in progs {
                prog_by_word.insert(p.word_id, ProgressSummary::from(&p));
            }
        }

        // Compute counts by CEFR across the collection for the stats bar.
        let mut stats_by_cefr = BTreeMap::new();
        for level in Cefr::ALL {
            let count = coll
                .count_documents(doc! { "cefr": level.as_str() })
                .await
                .unwrap_or(0);
            stats_by_cefr.insert(level.as_str().to_string(), count);
        }

        let item_dtos: Vec<WordDto> = items
            .into_iter()
            .map(|w| {
                let wid = w.id;
                let mut dto = WordDto::from(w);
                if let Some(id) = wid {
                    dto.progress = prog_by_word.remove(&id);
                }
                dto
            })
            .collect();

        Ok(ListWordsResponse {
            items: item_dtos,
            total,
            page,
            page_size,
            stats_by_cefr,
        })
    }

    async fn create_word(&self, req: CreateWordRequest) -> Result<WordDto, ApiError> {
        let word = req.word.split_whitespace().collect::<Vec<_>>().join(" ");
        let word_key = normalize_word_key(&word);
        if word_key.is_empty() {
            return Err(ApiError::BadRequest("word must not be empty".to_string()));
        }

        let (cefr, cefr_source) = match req.cefr.as_deref().map(str::trim).filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let parsed = Cefr::parse(raw)
                    .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{raw}'")))?;
                (Some(parsed.as_str().to_string()), Some(CefrSource::Manual))
            }
            None => (None, None),
        };

        let ipa = req.ipa.as_deref().and_then(normalize_ipa);
        let meaning_vi = req.meaning_vi.unwrap_or_default().trim().to_string();

        let coll = words_collection(&self.db);
        if coll
            .find_one(doc! { "word_key": &word_key })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .is_some()
        {
            return Err(ApiError::Conflict(format!("word '{word}' already exists")));
        }

        let now = Utc::now();
        let new_word = Word {
            id: Some(ObjectId::new()),
            word,
            word_key: word_key.clone(),
            lemma: None,
            ipa,
            meaning_vi,
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: Vec::new(),
            collocations: Vec::new(),
            fit_patterns: Vec::new(),
            cefr,
            cefr_source,
            tracks: Vec::new(),
            topics: Vec::new(),
            audio_url: None,
            source: WordSource::Manual,
            source_ref: None,
            source_order: None,
            memrise: None,
            status: WordStatus::Queued,
            labeled: false,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        };

        coll.insert_one(&new_word)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        // Automatically label the single manually added word; swallow LLM errors so creation succeeds.
        if let Err(err) = label_batch(&self.db, &self.llm, std::slice::from_ref(&new_word)).await {
            warn!(error = %err, word = %new_word.word, "auto-labeling manual word failed");
        }

        let reloaded = coll
            .find_one(doc! { "word_key": &word_key })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or(new_word);

        Ok(WordDto::from(reloaded))
    }

    async fn patch_word(&self, id: &str, req: PatchWordRequest) -> Result<WordDto, ApiError> {
        let oid = ObjectId::parse_str(id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word id '{id}'")))?;

        let mut set_doc = doc! {
            "updated_at": bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?,
        };

        if let Some(status_raw) = req.status {
            let status = WordStatus::parse(&status_raw)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid status '{status_raw}'")))?;
            set_doc.insert("status", status.as_str());
        }
        if let Some(meaning) = req.meaning_vi {
            set_doc.insert("meaning_vi", meaning.trim());
        }
        if let Some(ipa_raw) = req.ipa {
            let normalized = normalize_ipa(&ipa_raw);
            match normalized {
                Some(v) => {
                    set_doc.insert("ipa", v);
                }
                None => {
                    set_doc.insert("ipa", bson::Bson::Null);
                }
            }
        }
        if let Some(examples) = req.examples {
            let b = bson::to_bson(&examples).map_err(|e| ApiError::Internal(e.to_string()))?;
            set_doc.insert("examples", b);
        }
        if let Some(cefr_raw) = req.cefr {
            let cefr = Cefr::parse(&cefr_raw)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{cefr_raw}'")))?;
            set_doc.insert("cefr", cefr.as_str());
            set_doc.insert("cefr_source", "manual");
        }
        if let Some(tracks) = req.tracks {
            for t in &tracks {
                if !is_valid_track(t) {
                    return Err(ApiError::BadRequest(format!("invalid track '{t}'")));
                }
            }
            let normalized: Vec<String> = tracks
                .into_iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect();
            set_doc.insert("tracks", normalized);
        }
        if let Some(topics) = req.topics {
            for t in &topics {
                if !is_valid_topic(t) {
                    return Err(ApiError::BadRequest(format!("invalid topic '{t}'")));
                }
            }
            let normalized: Vec<String> = topics
                .into_iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect();
            set_doc.insert("topics", normalized);
        }

        let coll = words_collection(&self.db);
        let res = coll
            .update_one(doc! { "_id": oid }, doc! { "$set": set_doc })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        if res.matched_count == 0 {
            return Err(ApiError::NotFound(format!("word '{id}' not found")));
        }

        let updated = coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{id}' not found")))?;

        Ok(WordDto::from(updated))
    }

    async fn mark_word_known(&self, id: &str) -> Result<WordDto, ApiError> {
        let oid = ObjectId::parse_str(id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word id '{id}'")))?;
        let coll = words_collection(&self.db);
        let now_bson = bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?;
        let res = coll
            .update_one(
                doc! { "_id": oid },
                doc! { "$set": { "status": "known", "updated_at": now_bson } },
            )
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        if res.matched_count == 0 {
            return Err(ApiError::NotFound(format!("word '{id}' not found")));
        }

        progress_collection(&self.db)
            .delete_one(doc! { "word_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let updated = coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{id}' not found")))?;
        Ok(WordDto::from(updated))
    }

    async fn reset_word_progress(&self, id: &str) -> Result<WordDto, ApiError> {
        let oid = ObjectId::parse_str(id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word id '{id}'")))?;
        let coll = words_collection(&self.db);
        let existing = coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{id}' not found")))?;

        progress_collection(&self.db)
            .delete_one(doc! { "word_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        // Only revert status to `queued` when currently `learning`; preserve `known` and `skip`.
        if existing.status == WordStatus::Learning {
            let now_bson =
                bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?;
            coll.update_one(
                doc! { "_id": oid },
                doc! { "$set": { "status": "queued", "updated_at": now_bson } },
            )
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        }

        let updated = coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{id}' not found")))?;
        Ok(WordDto::from(updated))
    }

    async fn enrich_words(&self, ids: Vec<String>) -> Result<EnrichReport, ApiError> {
        let mut oids = Vec::with_capacity(ids.len());
        for raw in ids {
            let oid = ObjectId::parse_str(&raw)
                .map_err(|_| ApiError::BadRequest(format!("invalid word id '{raw}'")))?;
            oids.push(oid);
        }
        Ok(enrich_batch_manual(&self.db, &self.llm, &oids).await)
    }

    async fn generate(
        &self,
        cefr: Cefr,
        track: String,
        topic: String,
        count: usize,
    ) -> Result<Vec<GeneratedItem>, ApiError> {
        generate_words(&self.db, &self.llm, cefr, &track, &topic, count)
            .await
            .map_err(|e| match e {
                GeneratorError::InvalidInput(msg) => ApiError::BadRequest(msg),
                GeneratorError::Llm(err) => ApiError::LlmUnavailable(err.to_string()),
                other => ApiError::Internal(other.to_string()),
            })
    }

    async fn accept_generated(
        &self,
        items: Vec<GeneratedItem>,
        set_focus: bool,
    ) -> Result<AcceptReport, ApiError> {
        accept_generated_words(&self.db, &items, set_focus, &self.default_settings)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))
    }

    async fn list_intents(&self) -> Result<IntentsResponse, ApiError> {
        let patterns_with_meta = self.list_patterns().await?;
        let pat_map: HashMap<String, PatternDto> = patterns_with_meta
            .into_iter()
            .map(|p| (p.code.clone(), p))
            .collect();

        let opts = FindOptions::builder().sort(doc! { "order": 1 }).build();
        let mut intents: Vec<Intent> = intents_collection(&self.db)
            .find(doc! {})
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        if intents.is_empty() {
            intents = default_intents();
        }

        let out = intents
            .into_iter()
            .map(|intent| {
                let items = intent
                    .patterns
                    .iter()
                    .filter_map(|code| pat_map.get(code))
                    .map(|p| IntentPatternItem {
                        code: p.code.clone(),
                        name_vi: p.name_vi.clone(),
                        structure: p.structure.clone(),
                        register: p.register,
                        note_vi: p.note_vi.clone(),
                        examples: p.examples.clone(),
                        progress: p.progress.clone(),
                        available_words: p.available_words,
                    })
                    .collect();
                IntentDto {
                    code: intent.code,
                    name_vi: intent.name_vi,
                    goal_vi: intent.goal_vi,
                    order: intent.order,
                    level: intent.level,
                    patterns: items,
                }
            })
            .collect();

        Ok(IntentsResponse { intents: out })
    }

    async fn list_patterns(&self) -> Result<Vec<PatternDto>, ApiError> {
        let coll = patterns_collection(&self.db);
        let opts = FindOptions::builder().sort(doc! { "code": 1 }).build();
        let mut patterns: Vec<Pattern> = coll
            .find(doc! {})
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        if patterns.is_empty() {
            patterns = default_patterns();
        }

        let prog_docs: Vec<PatternProgress> = pattern_progress_collection(&self.db)
            .find(doc! {})
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        let mut prog_map: HashMap<String, PatternProgressDto> = prog_docs
            .into_iter()
            .map(|p| (p.pattern_code.clone(), PatternProgressDto::from(p)))
            .collect();

        // Count planted active words matching each pattern code via `fit_patterns`.
        let word_progs: Vec<Progress> = progress_collection(&self.db)
            .find(doc! {})
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        let planted_ids: Vec<ObjectId> = word_progs.into_iter().map(|p| p.word_id).collect();

        let mut avail_counts: HashMap<String, usize> = HashMap::new();
        if !planted_ids.is_empty() {
            let planted_words: Vec<Word> = words_collection(&self.db)
                .find(doc! {
                    "_id": { "$in": &planted_ids },
                    "status": { "$ne": "skip" }
                })
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?
                .try_collect()
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;
            for w in planted_words {
                for code in w.fit_patterns {
                    *avail_counts.entry(code).or_insert(0) += 1;
                }
            }
        }

        Ok(patterns
            .into_iter()
            .map(|p| {
                let available_words = avail_counts.get(&p.code).copied().unwrap_or(0);
                let progress = prog_map.remove(&p.code);
                PatternDto {
                    code: p.code,
                    name_vi: p.name_vi,
                    structure: p.structure,
                    examples: p.examples,
                    level: p.level,
                    cefr_range: p.cefr_range,
                    fits_pos: p.fits_pos,
                    intent: p.intent,
                    register: p.register,
                    note_vi: p.note_vi,
                    progress,
                    available_words,
                }
            })
            .collect())
    }

    async fn pattern_session(&self) -> Result<PatternSessionResponse, ApiError> {
        build_session(&self.db, &self.llm, self.tz, &self.default_settings)
            .await
            .map_err(ApiError::Internal)
    }

    async fn grade_pattern(&self, req: GradeRequest) -> Result<GradeResponse, ApiError> {
        let today = Utc::now().with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();
        let store = MongoGradeStore::new(&self.db, &self.default_settings);
        grade_submission(&store, &self.llm, &date_str, req)
            .await
            .map_err(|e| match e {
                GradeError::BadRequest(msg) => ApiError::BadRequest(msg),
                GradeError::NotFound(msg) => ApiError::NotFound(msg),
                GradeError::Internal(msg) => ApiError::Internal(msg),
            })
    }

    async fn plant_pattern(
        &self,
        req: PlantPatternRequest,
    ) -> Result<PatternProgressDto, ApiError> {
        let code = req.pattern_code.trim();
        let result_id = req.result_id.trim();
        if code.is_empty() || result_id.is_empty() {
            return Err(ApiError::BadRequest(
                "pattern_code and result_id must not be empty".to_string(),
            ));
        }

        let exists = patterns_collection(&self.db)
            .find_one(doc! { "code": code })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        if exists.is_none() {
            return Err(ApiError::NotFound(format!("pattern '{code}' not found")));
        }

        let today = Utc::now().with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();
        let new_prog = srs::plant_pattern(code, today, self.tz, result_id);
        let coll = pattern_progress_collection(&self.db);

        match coll.insert_one(&new_prog).await {
            Ok(_) => {
                let opts = UpdateOptions::builder().upsert(true).build();
                let _ = daily_stats_collection(&self.db)
                    .update_one(
                        doc! { "date": &date_str },
                        doc! {
                            "$inc": { "pattern_planted": 1u32 },
                            "$setOnInsert": {
                                "date": &date_str,
                                "planted": 0u32,
                                "reviewed": 0u32,
                                "review_first_try_correct": 0u32,
                                "pattern_reviewed": 0u32,
                                "pattern_first_try_correct": 0u32,
                                "ai_gradings": 0u32,
                                "mistakes_resolved": 0u32,
                            }
                        },
                    )
                    .with_options(opts)
                    .await;
                Ok(PatternProgressDto::from(new_prog))
            }
            Err(err) if is_duplicate_key_error(&err) => {
                let existing = coll
                    .find_one(doc! { "pattern_code": code })
                    .await
                    .map_err(|e| ApiError::Internal(e.to_string()))?
                    .ok_or_else(|| {
                        ApiError::Internal("duplicate pattern_progress disappeared".to_string())
                    })?;
                Ok(PatternProgressDto::from(existing))
            }
            Err(err) => Err(ApiError::Internal(err.to_string())),
        }
    }

    async fn submit_pattern_result(
        &self,
        req: PatternResultRequest,
    ) -> Result<PatternProgressDto, ApiError> {
        let code = req.pattern_code.trim();
        let result_id = req.result_id.trim();
        if code.is_empty() || result_id.is_empty() {
            return Err(ApiError::BadRequest(
                "pattern_code and result_id must not be empty".to_string(),
            ));
        }

        let coll = pattern_progress_collection(&self.db);
        let existing = coll
            .find_one(doc! { "pattern_code": code })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| {
                ApiError::NotFound(format!("pattern progress for '{code}' not found"))
            })?;

        let today = Utc::now().with_timezone(&self.tz).date_naive();
        let date_str = today.format("%Y-%m-%d").to_string();

        if req.resolve_only {
            if existing.last_resolve_result_id.as_deref() == Some(result_id) {
                return Ok(PatternProgressDto::from(existing));
            }
            // Idempotent atomic gate by result_id without modifying any SRS field.
            let gated = coll
                .find_one_and_update(
                    doc! { "pattern_code": code, "last_resolve_result_id": { "$ne": result_id } },
                    doc! { "$set": { "last_resolve_result_id": result_id } },
                )
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;

            if gated.is_some() && req.first_try_correct && !req.resolves_mistake_ids.is_empty() {
                let oids: Vec<ObjectId> = req
                    .resolves_mistake_ids
                    .iter()
                    .filter_map(|s| ObjectId::parse_str(s.trim()).ok())
                    .collect();
                if !oids.is_empty() {
                    let now_bson = bson::to_bson(&Utc::now())
                        .map_err(|e| ApiError::Internal(e.to_string()))?;
                    let res = mistakes_collection(&self.db)
                        .update_many(
                            doc! {
                                "_id": { "$in": oids },
                                "pattern_code": code,
                                "resolved_at": bson::Bson::Null,
                            },
                            doc! { "$set": { "resolved_at": now_bson } },
                        )
                        .await
                        .map_err(|e| ApiError::Internal(e.to_string()))?;

                    if res.modified_count > 0 {
                        let opts = UpdateOptions::builder().upsert(true).build();
                        let _ = daily_stats_collection(&self.db)
                            .update_one(
                                doc! { "date": &date_str },
                                doc! {
                                    "$inc": { "mistakes_resolved": res.modified_count as u32 },
                                    "$setOnInsert": {
                                        "date": &date_str,
                                        "planted": 0u32,
                                        "reviewed": 0u32,
                                        "review_first_try_correct": 0u32,
                                        "pattern_planted": 0u32,
                                        "pattern_reviewed": 0u32,
                                        "pattern_first_try_correct": 0u32,
                                        "ai_gradings": 0u32,
                                    }
                                },
                            )
                            .with_options(opts)
                            .await;
                    }
                }
            }
            return Ok(PatternProgressDto::from(existing));
        }

        if existing.last_result_id == result_id {
            return Ok(PatternProgressDto::from(existing));
        }

        let next =
            srs::apply_pattern_review(&existing, req.first_try_correct, today, self.tz, result_id);

        let due_bson =
            bson::to_bson(&next.due_at).map_err(|e| ApiError::Internal(e.to_string()))?;
        let reviewed_bson =
            bson::to_bson(&next.last_reviewed_at).map_err(|e| ApiError::Internal(e.to_string()))?;

        let updated = coll
            .find_one_and_update(
                doc! { "pattern_code": code, "last_result_id": { "$ne": result_id } },
                doc! {
                    "$set": {
                        "level": next.level as i32,
                        "due_at": due_bson,
                        "reps": next.reps,
                        "lapses": next.lapses,
                        "last_reviewed_at": reviewed_bson,
                        "last_result_id": result_id,
                    }
                },
            )
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        if updated.is_some() {
            let mut resolved_count = 0u32;
            if req.first_try_correct && !req.resolves_mistake_ids.is_empty() {
                let oids: Vec<ObjectId> = req
                    .resolves_mistake_ids
                    .iter()
                    .filter_map(|s| ObjectId::parse_str(s.trim()).ok())
                    .collect();
                if !oids.is_empty() {
                    let now_bson = bson::to_bson(&Utc::now())
                        .map_err(|e| ApiError::Internal(e.to_string()))?;
                    if let Ok(res) = mistakes_collection(&self.db)
                        .update_many(
                            doc! {
                                "_id": { "$in": oids },
                                "pattern_code": code,
                                "resolved_at": bson::Bson::Null,
                            },
                            doc! { "$set": { "resolved_at": now_bson } },
                        )
                        .await
                    {
                        resolved_count = res.modified_count as u32;
                    }
                }
            }

            let correct_inc: u32 = if req.first_try_correct { 1 } else { 0 };
            let opts = UpdateOptions::builder().upsert(true).build();
            let _ = daily_stats_collection(&self.db)
                .update_one(
                    doc! { "date": &date_str },
                    doc! {
                        "$inc": {
                            "pattern_reviewed": 1u32,
                            "pattern_first_try_correct": correct_inc,
                            "mistakes_resolved": resolved_count,
                        },
                        "$setOnInsert": {
                            "date": &date_str,
                            "planted": 0u32,
                            "reviewed": 0u32,
                            "review_first_try_correct": 0u32,
                            "pattern_planted": 0u32,
                            "ai_gradings": 0u32,
                        }
                    },
                )
                .with_options(opts)
                .await;
            return Ok(PatternProgressDto::from(next));
        }

        let current = coll
            .find_one(doc! { "pattern_code": code })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| {
                ApiError::NotFound(format!("pattern progress for '{code}' not found"))
            })?;
        Ok(PatternProgressDto::from(current))
    }

    async fn create_mistake(&self, req: CreateMistakeRequest) -> Result<MistakeDto, ApiError> {
        let code = req.pattern_code.trim();
        let user_text = req.user_text.trim();
        if code.is_empty() || user_text.is_empty() {
            return Err(ApiError::BadRequest(
                "pattern_code and user_text must not be empty".to_string(),
            ));
        }

        let pat = patterns_collection(&self.db)
            .find_one(doc! { "code": code })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("pattern '{code}' not found")))?;

        let word_id = match req
            .word_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Some(
                ObjectId::parse_str(raw)
                    .map_err(|_| ApiError::BadRequest(format!("invalid word_id '{raw}'")))?,
            ),
            None => None,
        };

        let mut mistake = Mistake {
            id: None,
            pattern_code: pat.code,
            intent: pat.intent,
            word_id,
            exercise_kind: req.exercise_kind.trim().to_ascii_lowercase(),
            user_text: user_text.to_string(),
            corrected: String::new(),
            explain_vi: String::new(),
            error_tags: Vec::new(),
            self_graded: req.self_graded,
            created_at: Utc::now(),
            resolved_at: None,
        };

        let res = mistakes_collection(&self.db)
            .insert_one(&mistake)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        mistake.id = res.inserted_id.as_object_id();
        Ok(MistakeDto::from(mistake))
    }

    async fn list_mistakes(&self, q: ListMistakesQuery) -> Result<ListMistakesResponse, ApiError> {
        let mut filter = doc! {};
        let resolved = q.resolved.unwrap_or(false);
        if resolved {
            filter.insert("resolved_at", doc! { "$ne": bson::Bson::Null });
        } else {
            filter.insert("resolved_at", bson::Bson::Null);
        }
        if let Some(code) = q
            .pattern_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            filter.insert("pattern_code", code);
        }

        let limit = q.limit.unwrap_or(50).clamp(1, 200) as i64;
        let opts = FindOptions::builder()
            .sort(doc! { "created_at": -1 })
            .limit(limit)
            .build();
        let docs: Vec<Mistake> = mistakes_collection(&self.db)
            .find(filter)
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        Ok(ListMistakesResponse {
            items: docs.into_iter().map(MistakeDto::from).collect(),
        })
    }

    async fn get_settings(&self) -> Result<SettingsPayload, ApiError> {
        let s = settings_collection(&self.db)
            .find_one(doc! { "_id": APP_SETTINGS_ID })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or_else(|| self.default_settings.clone());
        Ok(s.into())
    }

    async fn put_settings(&self, req: SettingsPayload) -> Result<SettingsPayload, ApiError> {
        let validated = validate_settings_payload(req)?;
        let doc_val = AppSettings {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: validated.daily_new_words,
            target_cefr: validated.target_cefr.clone(),
            track: validated.track.clone(),
            focus_topics: validated.focus_topics.clone(),
            accent: validated.accent.clone(),
            audio_source: validated.audio_source.clone(),
            daily_review_cap: validated.daily_review_cap,
            session_chunk: validated.session_chunk,
            new_patterns_per_day: validated.new_patterns_per_day,
            pattern_session_size: validated.pattern_session_size,
            ai_grading_daily_cap: validated.ai_grading_daily_cap,
            min_words_per_new_pattern: validated.min_words_per_new_pattern,
        };
        let opts = ReplaceOptions::builder().upsert(true).build();
        settings_collection(&self.db)
            .replace_one(doc! { "_id": APP_SETTINGS_ID }, &doc_val)
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(validated)
    }
}

pub fn validate_settings_payload(req: SettingsPayload) -> Result<SettingsPayload, ApiError> {
    if !(1..=30).contains(&req.daily_new_words) {
        return Err(ApiError::BadRequest(
            "daily_new_words must be between 1 and 30".to_string(),
        ));
    }
    let cefr = Cefr::parse(&req.target_cefr).ok_or_else(|| {
        ApiError::BadRequest(format!("invalid target_cefr '{}'", req.target_cefr))
    })?;
    let track = req.track.trim().to_ascii_lowercase();
    if !is_valid_track(&track) {
        return Err(ApiError::BadRequest(format!(
            "invalid track '{}'",
            req.track
        )));
    }
    let mut focus_topics = Vec::new();
    for topic in req.focus_topics {
        let t = topic.trim().to_ascii_lowercase();
        if !is_valid_topic(&t) {
            return Err(ApiError::BadRequest(format!("invalid topic '{topic}'")));
        }
        if !focus_topics.contains(&t) {
            focus_topics.push(t);
        }
    }

    let accent = req.accent.trim().to_ascii_lowercase();
    if !matches!(accent.as_str(), "us" | "gb") {
        return Err(ApiError::BadRequest(format!(
            "invalid accent '{}'; expected 'us' or 'gb'",
            req.accent
        )));
    }
    let audio_source = req.audio_source.trim().to_ascii_lowercase();
    if !matches!(audio_source.as_str(), "memrise" | "tts") {
        return Err(ApiError::BadRequest(format!(
            "invalid audio_source '{}'; expected 'memrise' or 'tts'",
            req.audio_source
        )));
    }
    if !(10..=200).contains(&req.daily_review_cap) {
        return Err(ApiError::BadRequest(
            "daily_review_cap must be between 10 and 200".to_string(),
        ));
    }
    if !(3..=10).contains(&req.session_chunk) {
        return Err(ApiError::BadRequest(
            "session_chunk must be between 3 and 10".to_string(),
        ));
    }
    if req.new_patterns_per_day > 3 {
        return Err(ApiError::BadRequest(
            "new_patterns_per_day must be between 0 and 3".to_string(),
        ));
    }
    if !(5..=20).contains(&req.pattern_session_size) {
        return Err(ApiError::BadRequest(
            "pattern_session_size must be between 5 and 20".to_string(),
        ));
    }
    if req.ai_grading_daily_cap > 300 {
        return Err(ApiError::BadRequest(
            "ai_grading_daily_cap must be between 0 and 300".to_string(),
        ));
    }
    if !(1..=10).contains(&req.min_words_per_new_pattern) {
        return Err(ApiError::BadRequest(
            "min_words_per_new_pattern must be between 1 and 10".to_string(),
        ));
    }

    Ok(SettingsPayload {
        daily_new_words: req.daily_new_words,
        target_cefr: cefr.as_str().to_string(),
        track,
        focus_topics,
        accent,
        audio_source,
        daily_review_cap: req.daily_review_cap,
        session_chunk: req.session_chunk,
        new_patterns_per_day: req.new_patterns_per_day,
        pattern_session_size: req.pattern_session_size,
        ai_grading_daily_cap: req.ai_grading_daily_cap,
        min_words_per_new_pattern: req.min_words_per_new_pattern,
    })
}

fn is_duplicate_key_error(err: &mongodb::error::Error) -> bool {
    match err.kind.as_ref() {
        ErrorKind::Write(WriteFailure::WriteError(we)) => we.code == 11000,
        _ => false,
    }
}

fn regex_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(
            c,
            '.' | '+' | '*' | '?' | '^' | '$' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
