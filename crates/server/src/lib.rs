pub mod auth;
pub mod error;
pub mod routes;
pub mod service;

use auth::{csrf_middleware, session_auth_middleware, AuthState};
use axum::{
    middleware,
    routing::{delete, get, patch, post},
    Router,
};
use memup_core::llm::router::LlmRouter;
use service::AppService;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

pub fn build_router(
    auth: AuthState,
    llm: Arc<LlmRouter>,
    svc: Arc<dyn AppService>,
    web_dir: PathBuf,
) -> Router {
    let dev_routes = Router::new()
        .route("/api/dev/llm-ping", post(routes::dev::llm_ping))
        .with_state(llm);

    let api_routes = Router::new()
        .route("/api/taxonomy", get(routes::api::get_taxonomy))
        .route("/api/today/words", get(routes::api::get_today_words))
        .route("/api/learn/today", get(routes::api::get_learn_today))
        .route("/api/learn/plant", post(routes::api::post_learn_plant))
        .route("/api/review/due", get(routes::api::get_review_due))
        .route("/api/review/result", post(routes::api::post_review_result))
        .route("/api/stats/today", get(routes::api::get_stats_today))
        .route(
            "/api/words",
            get(routes::api::list_words).post(routes::api::create_word),
        )
        .route("/api/words/enrich", post(routes::api::enrich_words))
        .route("/api/words/{id}", patch(routes::api::patch_word))
        .route("/api/words/{id}/known", post(routes::api::post_word_known))
        .route(
            "/api/words/{id}/reset-progress",
            post(routes::api::post_word_reset_progress),
        )
        .route("/api/generate", post(routes::api::post_generate))
        .route(
            "/api/generate/accept",
            post(routes::api::post_generate_accept),
        )
        .route("/api/intents", get(routes::api::get_intents))
        .route("/api/patterns", get(routes::api::get_patterns))
        .route(
            "/api/patterns/session",
            get(routes::api::get_patterns_session),
        )
        .route(
            "/api/patterns/grade",
            post(routes::api::post_patterns_grade),
        )
        .route(
            "/api/patterns/plant",
            post(routes::api::post_patterns_plant),
        )
        .route(
            "/api/patterns/result",
            post(routes::api::post_patterns_result),
        )
        .route(
            "/api/mistakes",
            get(routes::api::get_mistakes).post(routes::api::post_mistakes),
        )
        .route(
            "/api/settings",
            get(routes::api::get_settings).put(routes::api::put_settings),
        )
        .with_state(svc);

    let auth_api_routes = Router::new()
        .route("/api/me", get(routes::auth::get_me))
        .route("/api/sessions", get(routes::auth::list_sessions))
        .route("/api/sessions/{id}", delete(routes::auth::delete_session))
        .route(
            "/api/sessions/revoke-others",
            post(routes::auth::revoke_other_sessions),
        )
        .with_state(auth.clone());

    let protected_api = Router::new()
        .merge(dev_routes)
        .merge(api_routes)
        .merge(auth_api_routes)
        .layer(middleware::from_fn_with_state(
            auth.clone(),
            csrf_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            auth.clone(),
            session_auth_middleware,
        ));

    let public_auth_routes = Router::new()
        .route("/auth/google", get(routes::auth::google_login))
        .route("/auth/google/callback", get(routes::auth::google_callback))
        .with_state(auth.clone());

    let logout_route = Router::new()
        .route("/auth/logout", post(routes::auth::logout))
        .with_state(auth.clone())
        .layer(middleware::from_fn_with_state(
            auth.clone(),
            csrf_middleware,
        ));

    let protected_static = Router::new()
        .fallback_service(ServeDir::new(&web_dir))
        .layer(middleware::from_fn_with_state(
            auth,
            session_auth_middleware,
        ));

    Router::new()
        .route("/health", get(routes::health::health))
        .route_service("/login.html", ServeFile::new(web_dir.join("login.html")))
        .route_service("/app.css", ServeFile::new(web_dir.join("app.css")))
        .merge(public_auth_routes)
        .merge(logout_route)
        .merge(protected_api)
        .merge(protected_static)
        .layer(TraceLayer::new_for_http())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use auth::{
        extract_cookie, sha256_hex, AuthConfig, GoogleOAuthClient, GoogleUserInfo, IpRateLimiter,
        OAuthError, SessionStore, CSRF_HEADER_NAME, CSRF_HEADER_VALUE, OAUTH_COOKIE_NAME,
        SESSION_COOKIE_NAME,
    };
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use bson::oid::ObjectId;
    use chrono::{DateTime, Duration, Utc};
    use memup_core::{
        llm::{LlmError, LlmProvider},
        models::{ExampleSentence, Session, WordSource, WordStatus},
        seed::patterns::{default_intents, default_patterns},
        services::{
            enrichment::EnrichReport,
            generator::{AcceptReport, GeneratedItem},
            pattern_grade::{GradeRequest, GradeResponse},
            pattern_session::{PatternSessionCounts, PatternSessionResponse},
        },
        taxonomy::{normalize_word_key, Cefr},
    };
    use service::{
        validate_settings_payload, CreateMistakeRequest, CreateWordRequest, IntentDto,
        IntentPatternItem, IntentsResponse, LearnCounts, LearnTodayResponse, LearnWordItem,
        ListMistakesQuery, ListMistakesResponse, ListWordsQuery, ListWordsResponse, MistakeDto,
        PatchWordRequest, PatternDto, PatternProgressDto, PatternResultRequest,
        PlantPatternRequest, PlantWordRequest, ProgressDto, ProgressSummary, ReviewDueItem,
        ReviewDueQuery, ReviewDueResponse, ReviewResultRequest, SettingsPayload,
        TodayStatsResponse, TodayWordsResponse, WordDto,
    };
    use std::collections::{BTreeMap, HashMap};
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    struct DummyLlm;

    #[async_trait]
    impl LlmProvider for DummyLlm {
        fn name(&self) -> &'static str {
            "gemini"
        }

        async fn complete(
            &self,
            _system: &str,
            user: &str,
            _json_mode: bool,
        ) -> Result<String, LlmError> {
            Ok(format!("pong: {user}"))
        }
    }

    struct MockAppService {
        settings: Mutex<SettingsPayload>,
        words: Mutex<Vec<WordDto>>,
        progress: Mutex<HashMap<String, ProgressDto>>,
        planted_count: Mutex<u32>,
        reviewed_count: Mutex<u32>,
        pattern_progress: Mutex<HashMap<String, PatternProgressDto>>,
        pattern_planted_count: Mutex<u32>,
        pattern_reviewed_count: Mutex<u32>,
        mistakes: Mutex<Vec<MistakeDto>>,
        mistakes_resolved_count: Mutex<u32>,
        seen_resolve_ids: Mutex<HashMap<String, String>>,
    }

    impl MockAppService {
        fn new() -> Self {
            let now = Utc::now();
            let sample = WordDto {
                id: "507f1f77bcf86cd799439011".to_string(),
                word: "invoice".to_string(),
                word_key: "invoice".to_string(),
                lemma: Some("invoice".to_string()),
                ipa: Some("/ˈɪnvɔɪs/".to_string()),
                meaning_vi: "hóa đơn".to_string(),
                meaning_vi_ai: Some("hóa đơn".to_string()),
                definition_en: Some("a bill".to_string()),
                pos: Some("noun".to_string()),
                examples: vec![
                    ExampleSentence {
                        en: "Please send me the invoice.".to_string(),
                        vi: "Làm ơn gửi tôi hóa đơn.".to_string(),
                    },
                    ExampleSentence {
                        en: "I paid the invoice.".to_string(),
                        vi: "Tôi đã trả hóa đơn.".to_string(),
                    },
                ],
                collocations: vec!["pay an invoice".to_string()],
                fit_patterns: vec!["1@1".to_string()],
                cefr: Some("B1".to_string()),
                cefr_source: None,
                tracks: vec!["general".to_string(), "toeic".to_string()],
                topics: vec!["work_office".to_string()],
                audio_url: None,
                source: WordSource::Prepedu,
                source_ref: None,
                source_order: Some(1),
                memrise: None,
                status: WordStatus::Queued,
                labeled: true,
                enriched: true,
                enrich_attempts: 1,
                created_at: now,
                updated_at: now,
                progress: None,
            };
            Self {
                settings: Mutex::new(SettingsPayload {
                    daily_new_words: 10,
                    target_cefr: "A2".to_string(),
                    track: "general".to_string(),
                    focus_topics: vec!["food_drink".to_string()],
                    accent: "us".to_string(),
                    audio_source: "memrise".to_string(),
                    daily_review_cap: 50,
                    session_chunk: 5,
                    new_patterns_per_day: 1,
                    pattern_session_size: 10,
                    ai_grading_daily_cap: 60,
                    min_words_per_new_pattern: 3,
                }),
                words: Mutex::new(vec![sample]),
                progress: Mutex::new(HashMap::new()),
                planted_count: Mutex::new(0),
                reviewed_count: Mutex::new(0),
                pattern_progress: Mutex::new(HashMap::new()),
                pattern_planted_count: Mutex::new(0),
                pattern_reviewed_count: Mutex::new(0),
                mistakes: Mutex::new(Vec::new()),
                mistakes_resolved_count: Mutex::new(0),
                seen_resolve_ids: Mutex::new(HashMap::new()),
            }
        }
    }

    #[async_trait]
    impl AppService for MockAppService {
        async fn today_words(&self) -> Result<TodayWordsResponse, error::ApiError> {
            let settings = self.settings.lock().await.clone();
            let words = self.words.lock().await.clone();
            Ok(TodayWordsResponse {
                date: "2026-12-10".to_string(),
                settings,
                words,
            })
        }

        async fn learn_today(&self) -> Result<LearnTodayResponse, error::ApiError> {
            let words = self.words.lock().await.clone();
            let prog = self.progress.lock().await.clone();
            let mut items = Vec::new();
            let mut planted = 0;
            for w in words {
                if matches!(w.status, WordStatus::Skip | WordStatus::Known) {
                    continue;
                }
                let ready = !w.meaning_vi.trim().is_empty()
                    || w.meaning_vi_ai
                        .as_deref()
                        .is_some_and(|s| !s.trim().is_empty());
                let p = prog.get(&w.id).cloned();
                if p.is_some() {
                    planted += 1;
                }
                items.push(LearnWordItem {
                    word: w,
                    ready,
                    distractors: None,
                    progress: p,
                });
            }
            let total = items.len();
            Ok(LearnTodayResponse {
                date: "2026-12-14".to_string(),
                chunk_size: 5,
                words: items,
                counts: LearnCounts {
                    total,
                    planted,
                    remaining: total - planted,
                },
            })
        }

        async fn plant_word(&self, req: PlantWordRequest) -> Result<ProgressDto, error::ApiError> {
            let mut words = self.words.lock().await;
            let Some(w) = words.iter_mut().find(|w| w.id == req.word_id) else {
                return Err(error::ApiError::NotFound("word not found".to_string()));
            };
            if !matches!(w.status, WordStatus::Queued | WordStatus::Learning) {
                return Err(error::ApiError::BadRequest("invalid status".to_string()));
            }
            let ready = !w.meaning_vi.trim().is_empty()
                || w.meaning_vi_ai
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            if !ready {
                return Err(error::ApiError::NotReady("not ready".to_string()));
            }

            let mut prog = self.progress.lock().await;
            if let Some(existing) = prog.get(&req.word_id) {
                return Ok(existing.clone());
            }

            let now = Utc::now();
            let dto = ProgressDto {
                word_id: req.word_id.clone(),
                level: 1,
                due_at: now,
                reps: 0,
                lapses: 0,
                plant_mistakes: req.mistakes,
                planted_at: now,
                last_reviewed_at: None,
                last_result_id: req.result_id,
            };
            w.status = WordStatus::Learning;
            prog.insert(req.word_id, dto.clone());
            *self.planted_count.lock().await += 1;
            Ok(dto)
        }

        async fn review_due(
            &self,
            q: ReviewDueQuery,
        ) -> Result<ReviewDueResponse, error::ApiError> {
            let cap = q.limit.unwrap_or(50).clamp(1, 200);
            let now = Utc::now();
            let words = self.words.lock().await.clone();
            let prog = self.progress.lock().await.clone();
            let mut due: Vec<(ProgressDto, WordDto)> = Vec::new();
            for (wid, p) in prog {
                if p.due_at > now {
                    continue;
                }
                if let Some(w) = words
                    .iter()
                    .find(|w| w.id == wid && w.status != WordStatus::Skip)
                {
                    due.push((p, w.clone()));
                }
            }
            due.sort_by_key(|(p, _)| p.due_at);
            let total_due = due.len();
            due.truncate(cap as usize);
            let items = due
                .into_iter()
                .map(|(p, w)| ReviewDueItem {
                    word: w,
                    distractors: None,
                    progress: p,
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
        ) -> Result<ProgressDto, error::ApiError> {
            let mut prog = self.progress.lock().await;
            let Some(existing) = prog.get_mut(&req.word_id) else {
                return Err(error::ApiError::NotFound("progress not found".to_string()));
            };
            if existing.last_result_id == req.result_id {
                return Ok(existing.clone());
            }
            if req.first_try_correct {
                existing.level = (existing.level + 1).min(6);
                existing.reps += 1;
            } else {
                existing.level = existing.level.saturating_sub(2).max(1);
                existing.lapses += 1;
            }
            existing.last_result_id = req.result_id;
            existing.last_reviewed_at = Some(Utc::now());
            *self.reviewed_count.lock().await += 1;
            Ok(existing.clone())
        }

        async fn stats_today(&self) -> Result<TodayStatsResponse, error::ApiError> {
            let planted = *self.planted_count.lock().await;
            let reviewed = *self.reviewed_count.lock().await;
            let pattern_planted = *self.pattern_planted_count.lock().await;
            let pattern_reviewed = *self.pattern_reviewed_count.lock().await;
            let mistakes_resolved = *self.mistakes_resolved_count.lock().await;
            let now = Utc::now();
            let patterns_due = self
                .pattern_progress
                .lock()
                .await
                .values()
                .filter(|p| p.due_at <= now)
                .count();
            let ai_gradings_left = self.settings.lock().await.ai_grading_daily_cap;
            Ok(TodayStatsResponse {
                date: "2026-12-14".to_string(),
                planted,
                reviewed,
                accuracy: if reviewed == 0 { None } else { Some(1.0) },
                due_now: 0,
                due_tomorrow: 0,
                streak: if planted
                    + reviewed
                    + pattern_planted
                    + pattern_reviewed
                    + mistakes_resolved
                    > 0
                {
                    1
                } else {
                    0
                },
                pattern_planted,
                pattern_reviewed,
                patterns_due,
                ai_gradings_left,
                mistakes_resolved,
            })
        }

        async fn list_words(
            &self,
            q: ListWordsQuery,
        ) -> Result<ListWordsResponse, error::ApiError> {
            let mut words = self.words.lock().await.clone();
            let prog = self.progress.lock().await.clone();
            for w in &mut words {
                if let Some(p) = prog.get(&w.id) {
                    w.progress = Some(ProgressSummary {
                        level: p.level,
                        due_at: p.due_at,
                        reps: p.reps,
                        lapses: p.lapses,
                    });
                }
            }
            let total = words.len() as u64;
            let mut stats = BTreeMap::new();
            stats.insert("B1".to_string(), total);
            Ok(ListWordsResponse {
                items: words,
                total,
                page: q.page.unwrap_or(1),
                page_size: q.page_size.unwrap_or(50),
                stats_by_cefr: stats,
            })
        }

        async fn create_word(&self, req: CreateWordRequest) -> Result<WordDto, error::ApiError> {
            let key = normalize_word_key(&req.word);
            let mut list = self.words.lock().await;
            if list.iter().any(|w| w.word_key == key) {
                return Err(error::ApiError::Conflict("duplicate".to_string()));
            }
            let now = Utc::now();
            let dto = WordDto {
                id: "507f1f77bcf86cd799439012".to_string(),
                word: req.word,
                word_key: key,
                lemma: None,
                ipa: req.ipa,
                meaning_vi: req.meaning_vi.unwrap_or_default(),
                meaning_vi_ai: None,
                definition_en: None,
                pos: None,
                examples: vec![],
                collocations: vec![],
                fit_patterns: vec![],
                cefr: req.cefr,
                cefr_source: None,
                tracks: vec![],
                topics: vec![],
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
                progress: None,
            };
            list.push(dto.clone());
            Ok(dto)
        }

        async fn patch_word(
            &self,
            id: &str,
            req: PatchWordRequest,
        ) -> Result<WordDto, error::ApiError> {
            let mut list = self.words.lock().await;
            let Some(found) = list.iter_mut().find(|w| w.id == id) else {
                return Err(error::ApiError::NotFound("not found".to_string()));
            };
            if let Some(status) = req.status.and_then(|s| WordStatus::parse(&s)) {
                found.status = status;
            }
            if let Some(cefr) = req.cefr {
                found.cefr = Some(cefr);
            }
            Ok(found.clone())
        }

        async fn mark_word_known(&self, id: &str) -> Result<WordDto, error::ApiError> {
            let mut list = self.words.lock().await;
            let Some(found) = list.iter_mut().find(|w| w.id == id) else {
                return Err(error::ApiError::NotFound("not found".to_string()));
            };
            found.status = WordStatus::Known;
            found.progress = None;
            self.progress.lock().await.remove(id);
            Ok(found.clone())
        }

        async fn reset_word_progress(&self, id: &str) -> Result<WordDto, error::ApiError> {
            let mut list = self.words.lock().await;
            let Some(found) = list.iter_mut().find(|w| w.id == id) else {
                return Err(error::ApiError::NotFound("not found".to_string()));
            };
            self.progress.lock().await.remove(id);
            found.progress = None;
            if found.status == WordStatus::Learning {
                found.status = WordStatus::Queued;
            }
            Ok(found.clone())
        }

        async fn enrich_words(&self, ids: Vec<String>) -> Result<EnrichReport, error::ApiError> {
            Ok(EnrichReport {
                requested: ids.len(),
                enriched: ids.len(),
                failed: 0,
                error: None,
            })
        }

        async fn generate(
            &self,
            cefr: Cefr,
            track: String,
            topic: String,
            _count: usize,
        ) -> Result<Vec<GeneratedItem>, error::ApiError> {
            Ok(vec![GeneratedItem {
                word: "appetizer".to_string(),
                word_key: "appetizer".to_string(),
                lemma: "appetizer".to_string(),
                pos: "noun".to_string(),
                ipa: "/ˈæpətaɪzər/".to_string(),
                meaning_vi: "món khai vị".to_string(),
                examples: vec![],
                collocations: vec![],
                fit_patterns: vec![],
                cefr: cefr.as_str().to_string(),
                tracks: vec![track.clone()],
                topics: vec![topic.clone()],
                source_ref: format!("{}/{track}/{topic}", cefr.as_str()),
            }])
        }

        async fn accept_generated(
            &self,
            items: Vec<GeneratedItem>,
            _set_focus: bool,
        ) -> Result<AcceptReport, error::ApiError> {
            Ok(AcceptReport {
                inserted: items.len(),
                skipped_duplicates: 0,
            })
        }

        async fn list_intents(&self) -> Result<IntentsResponse, error::ApiError> {
            let patterns = self.list_patterns().await?;
            let pat_map: HashMap<String, PatternDto> =
                patterns.into_iter().map(|p| (p.code.clone(), p)).collect();
            let intents = default_intents()
                .into_iter()
                .map(|i| IntentDto {
                    code: i.code,
                    name_vi: i.name_vi,
                    goal_vi: i.goal_vi,
                    order: i.order,
                    level: i.level,
                    patterns: i
                        .patterns
                        .iter()
                        .filter_map(|c| pat_map.get(c))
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
                        .collect(),
                })
                .collect();
            Ok(IntentsResponse { intents })
        }

        async fn list_patterns(&self) -> Result<Vec<PatternDto>, error::ApiError> {
            let pprog = self.pattern_progress.lock().await.clone();
            Ok(default_patterns()
                .into_iter()
                .map(|p| PatternDto {
                    progress: pprog.get(&p.code).cloned(),
                    available_words: if p.code == "1@1" { 3 } else { 0 },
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
                })
                .collect())
        }

        async fn pattern_session(&self) -> Result<PatternSessionResponse, error::ApiError> {
            Ok(PatternSessionResponse {
                date: "2026-12-21".to_string(),
                new_pattern: None,
                items: vec![],
                counts: PatternSessionCounts {
                    total: 0,
                    new_pattern_items: 0,
                    mistake_items: 0,
                    due_items: 0,
                    extra_items: 0,
                },
                empty_reason: Some("no planted words".to_string()),
            })
        }

        async fn grade_pattern(&self, req: GradeRequest) -> Result<GradeResponse, error::ApiError> {
            if req.user_text.split_whitespace().count() < 2 {
                return Err(error::ApiError::BadRequest("too short".to_string()));
            }
            Ok(GradeResponse {
                source: "ai".to_string(),
                correct: Some(true),
                uses_pattern: Some(true),
                uses_target_word: Some(true),
                corrected: req.user_text,
                explain_vi: String::new(),
                error_tags: vec![],
                mistake_id: None,
                reference: None,
                ai_gradings_left: 59,
            })
        }

        async fn plant_pattern(
            &self,
            req: PlantPatternRequest,
        ) -> Result<PatternProgressDto, error::ApiError> {
            let mut map = self.pattern_progress.lock().await;
            if let Some(existing) = map.get(&req.pattern_code) {
                return Ok(existing.clone());
            }
            let now = Utc::now();
            let dto = PatternProgressDto {
                pattern_code: req.pattern_code.clone(),
                level: 1,
                due_at: now + chrono::Duration::days(1),
                reps: 0,
                lapses: 0,
                planted_at: now,
                last_reviewed_at: None,
                last_result_id: req.result_id,
            };
            map.insert(req.pattern_code, dto.clone());
            *self.pattern_planted_count.lock().await += 1;
            Ok(dto)
        }

        async fn submit_pattern_result(
            &self,
            req: PatternResultRequest,
        ) -> Result<PatternProgressDto, error::ApiError> {
            let mut map = self.pattern_progress.lock().await;
            let Some(existing) = map.get_mut(&req.pattern_code) else {
                return Err(error::ApiError::NotFound(
                    "pattern progress not found".to_string(),
                ));
            };

            if req.resolve_only {
                let mut seen = self.seen_resolve_ids.lock().await;
                if seen.get(&req.pattern_code).map(String::as_str) == Some(req.result_id.as_str()) {
                    return Ok(existing.clone());
                }
                seen.insert(req.pattern_code.clone(), req.result_id.clone());
                drop(seen);

                if req.first_try_correct && !req.resolves_mistake_ids.is_empty() {
                    let mut ms = self.mistakes.lock().await;
                    let mut resolved = 0u32;
                    for m in ms.iter_mut() {
                        if m.pattern_code == req.pattern_code
                            && req.resolves_mistake_ids.contains(&m.id)
                            && m.resolved_at.is_none()
                        {
                            m.resolved_at = Some(Utc::now());
                            resolved += 1;
                        }
                    }
                    *self.mistakes_resolved_count.lock().await += resolved;
                }
                return Ok(existing.clone());
            }

            if existing.last_result_id == req.result_id {
                return Ok(existing.clone());
            }
            if req.first_try_correct && !req.resolves_mistake_ids.is_empty() {
                let mut ms = self.mistakes.lock().await;
                let mut resolved = 0u32;
                for m in ms.iter_mut() {
                    if m.pattern_code == req.pattern_code
                        && req.resolves_mistake_ids.contains(&m.id)
                        && m.resolved_at.is_none()
                    {
                        m.resolved_at = Some(Utc::now());
                        resolved += 1;
                    }
                }
                *self.mistakes_resolved_count.lock().await += resolved;
            }
            if req.first_try_correct {
                existing.level = (existing.level + 1).min(6);
                existing.reps += 1;
            } else {
                existing.level = existing.level.saturating_sub(2).max(1);
                existing.lapses += 1;
            }
            existing.last_result_id = req.result_id;
            existing.last_reviewed_at = Some(Utc::now());
            *self.pattern_reviewed_count.lock().await += 1;
            Ok(existing.clone())
        }

        async fn create_mistake(
            &self,
            req: CreateMistakeRequest,
        ) -> Result<MistakeDto, error::ApiError> {
            let mut ms = self.mistakes.lock().await;
            let dto = MistakeDto {
                id: format!("m-{}", ms.len() + 1),
                pattern_code: req.pattern_code,
                intent: "state_need".to_string(),
                word_id: req.word_id,
                exercise_kind: req.exercise_kind,
                user_text: req.user_text,
                corrected: String::new(),
                explain_vi: String::new(),
                error_tags: vec![],
                self_graded: req.self_graded,
                created_at: Utc::now(),
                resolved_at: None,
            };
            ms.push(dto.clone());
            Ok(dto)
        }

        async fn list_mistakes(
            &self,
            q: ListMistakesQuery,
        ) -> Result<ListMistakesResponse, error::ApiError> {
            let resolved = q.resolved.unwrap_or(false);
            let limit = q.limit.unwrap_or(50) as usize;
            let items = self
                .mistakes
                .lock()
                .await
                .iter()
                .filter(|m| m.resolved_at.is_some() == resolved)
                .filter(|m| {
                    q.pattern_code
                        .as_deref()
                        .map_or(true, |code| m.pattern_code == code)
                })
                .take(limit)
                .cloned()
                .collect();
            Ok(ListMistakesResponse { items })
        }

        async fn get_settings(&self) -> Result<SettingsPayload, error::ApiError> {
            Ok(self.settings.lock().await.clone())
        }

        async fn put_settings(
            &self,
            req: SettingsPayload,
        ) -> Result<SettingsPayload, error::ApiError> {
            let valid = validate_settings_payload(req)?;
            *self.settings.lock().await = valid.clone();
            Ok(valid)
        }
    }

    struct InMemorySessionStore {
        sessions: Mutex<Vec<Session>>,
    }

    impl InMemorySessionStore {
        fn new() -> Self {
            Self {
                sessions: Mutex::new(Vec::new()),
            }
        }

        fn with_sessions(sessions: Vec<Session>) -> Self {
            Self {
                sessions: Mutex::new(sessions),
            }
        }
    }

    #[async_trait]
    impl SessionStore for InMemorySessionStore {
        async fn create_session(&self, mut session: Session) -> Result<Session, error::ApiError> {
            session.id = Some(session.id.unwrap_or_default());
            self.sessions.lock().await.push(session.clone());
            Ok(session)
        }

        async fn find_active_by_token_hash(
            &self,
            token_hash: &str,
            now: DateTime<Utc>,
        ) -> Result<Option<Session>, error::ApiError> {
            let guard = self.sessions.lock().await;
            Ok(guard
                .iter()
                .find(|s| s.token_hash == token_hash && s.expires_at > now)
                .cloned())
        }

        async fn touch_last_seen(
            &self,
            id: ObjectId,
            now: DateTime<Utc>,
        ) -> Result<(), error::ApiError> {
            let mut guard = self.sessions.lock().await;
            if let Some(s) = guard.iter_mut().find(|s| s.id == Some(id)) {
                s.last_seen_at = now;
            }
            Ok(())
        }

        async fn list_active(&self, now: DateTime<Utc>) -> Result<Vec<Session>, error::ApiError> {
            let guard = self.sessions.lock().await;
            let mut items: Vec<Session> = guard
                .iter()
                .filter(|s| s.expires_at > now)
                .cloned()
                .collect();
            items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            Ok(items)
        }

        async fn delete_by_token_hash(&self, token_hash: &str) -> Result<bool, error::ApiError> {
            let mut guard = self.sessions.lock().await;
            let before = guard.len();
            guard.retain(|s| s.token_hash != token_hash);
            Ok(guard.len() < before)
        }

        async fn delete_by_id(&self, id: ObjectId) -> Result<bool, error::ApiError> {
            let mut guard = self.sessions.lock().await;
            let before = guard.len();
            guard.retain(|s| s.id != Some(id));
            Ok(guard.len() < before)
        }

        async fn delete_others(&self, keep_id: ObjectId) -> Result<u64, error::ApiError> {
            let mut guard = self.sessions.lock().await;
            let before = guard.len();
            guard.retain(|s| s.id == Some(keep_id));
            Ok((before - guard.len()) as u64)
        }
    }

    struct MockGoogleOAuthClient {
        userinfo: GoogleUserInfo,
    }

    impl MockGoogleOAuthClient {
        fn allowing(email: &str, name: &str, email_verified: bool) -> Self {
            Self {
                userinfo: GoogleUserInfo {
                    email: email.to_string(),
                    email_verified,
                    name: Some(name.to_string()),
                },
            }
        }
    }

    #[async_trait]
    impl GoogleOAuthClient for MockGoogleOAuthClient {
        async fn exchange_code(
            &self,
            code: &str,
            _code_verifier: &str,
            _redirect_uri: &str,
        ) -> Result<String, OAuthError> {
            if code == "bad-code" {
                return Err(OAuthError::TokenExchange("invalid grant".to_string()));
            }
            Ok("mock-access-token".to_string())
        }

        async fn fetch_userinfo(&self, _access_token: &str) -> Result<GoogleUserInfo, OAuthError> {
            Ok(self.userinfo.clone())
        }
    }

    const TEST_SESSION_TOKEN: &str = "test-raw-session-token-12345";

    fn test_auth_config() -> AuthConfig {
        AuthConfig {
            google_client_id: "test-client-id.apps.googleusercontent.com".to_string(),
            google_client_secret: "test-secret".to_string(),
            app_base_url: "https://memup.onrender.com".to_string(),
            allowed_emails: vec!["me@gmail.com".to_string(), "backup@gmail.com".to_string()],
            session_ttl_days: 30,
        }
    }

    fn build_test_auth_with_seeded_session(
        oauth: Arc<dyn GoogleOAuthClient>,
    ) -> (AuthState, Arc<InMemorySessionStore>) {
        let now = Utc::now();
        let store = Arc::new(InMemorySessionStore::with_sessions(vec![Session {
            id: Some(ObjectId::new()),
            token_hash: sha256_hex(TEST_SESSION_TOKEN),
            email: "me@gmail.com".to_string(),
            name: "Tung".to_string(),
            user_agent: "TestBrowser/1.0".to_string(),
            ip: "127.0.0.1".to_string(),
            created_at: now,
            last_seen_at: now,
            expires_at: now + Duration::days(30),
        }]));
        let auth = AuthState {
            config: test_auth_config(),
            sessions: store.clone(),
            oauth,
            rate_limiter: IpRateLimiter::default_auth(),
        };
        (auth, store)
    }

    fn build_test_app_for_svc(svc: Arc<dyn AppService>) -> Router {
        let (auth, _) = build_test_auth_with_seeded_session(Arc::new(
            MockGoogleOAuthClient::allowing("me@gmail.com", "Tung", true),
        ));
        let llm = Arc::new(LlmRouter::new(vec![Arc::new(DummyLlm)]).unwrap());
        let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
        build_router(auth, llm, svc, web_dir)
    }

    fn test_router() -> Router {
        build_test_app_for_svc(Arc::new(MockAppService::new()))
    }

    fn session_cookie_header() -> String {
        format!("{SESSION_COOKIE_NAME}={TEST_SESSION_TOKEN}")
    }

    #[tokio::test]
    async fn health_and_app_css_are_public_without_auth() {
        let app = test_router();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let css_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/app.css")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(css_resp.status(), StatusCode::OK);

        let login_resp = app
            .oneshot(
                Request::builder()
                    .uri("/login.html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn unauthenticated_root_redirects_to_login_and_api_returns_401() {
        let app = test_router();

        let root_resp = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(root_resp.status(), StatusCode::FOUND);
        assert_eq!(
            root_resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/login.html")
        );

        let api_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/stats/today")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(api_resp.status(), StatusCode::UNAUTHORIZED);
        assert!(!api_resp.headers().contains_key(header::WWW_AUTHENTICATE));
    }

    #[tokio::test]
    async fn oauth_happy_path_creates_hashed_session_and_csrf_and_revocation_work() {
        let store = Arc::new(InMemorySessionStore::new());
        let auth = AuthState {
            config: test_auth_config(),
            sessions: store.clone(),
            oauth: Arc::new(MockGoogleOAuthClient::allowing(
                "Me@Gmail.com",
                "Tung",
                true,
            )),
            rate_limiter: IpRateLimiter::default_auth(),
        };
        let llm = Arc::new(LlmRouter::new(vec![Arc::new(DummyLlm)]).unwrap());
        let svc: Arc<dyn AppService> = Arc::new(MockAppService::new());
        let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let app = build_router(auth, llm, svc, web_dir);

        // 1. GET /auth/google -> 302 to Google + Set-Cookie memup_oauth
        let start_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/google")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_resp.status(), StatusCode::FOUND);
        let loc = start_resp
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(loc.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        let set_cookie = start_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(set_cookie.contains("memup_oauth="));
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Lax"));
        assert!(set_cookie.contains("Secure"));

        // Extract state & cookie pair
        let oauth_cookie_pair = set_cookie.split(';').next().unwrap().to_string();
        let oauth_val = extract_cookie(Some(&oauth_cookie_pair), OAUTH_COOKIE_NAME).unwrap();
        let (state, _verifier) = oauth_val.split_once('.').unwrap();

        // 2. Callback with wrong state -> 302 /login.html?error=invalid_state, no session
        let bad_state_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/google/callback?code=ok&state=wrong-state")
                    .header(header::COOKIE, &oauth_cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_state_resp.status(), StatusCode::FOUND);
        assert_eq!(
            bad_state_resp.headers().get(header::LOCATION).unwrap(),
            "/login.html?error=invalid_state"
        );
        assert!(store.sessions.lock().await.is_empty());

        // 3. Callback with valid state -> 302 /, creates hashed session, sets memup_session cookie
        let cb_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/auth/google/callback?code=good&state={state}"))
                    .header(header::COOKIE, &oauth_cookie_pair)
                    .header(header::USER_AGENT, "Mozilla/5.0 Test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cb_resp.status(), StatusCode::FOUND);
        assert_eq!(cb_resp.headers().get(header::LOCATION).unwrap(), "/");

        let set_cookies: Vec<String> = cb_resp
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect();
        let sess_set = set_cookies
            .iter()
            .find(|c| c.starts_with("memup_session="))
            .expect("memup_session cookie must be set");
        assert!(sess_set.contains("HttpOnly"));
        assert!(sess_set.contains("SameSite=Lax"));
        assert!(sess_set.contains("Secure"));
        let sess_cookie_pair = sess_set.split(';').next().unwrap().to_string();
        let raw_token = extract_cookie(Some(&sess_cookie_pair), SESSION_COOKIE_NAME).unwrap();

        // Verify raw token is NOT stored in DB, only its SHA-256 hash
        let stored_sessions = store.sessions.lock().await.clone();
        assert_eq!(stored_sessions.len(), 1);
        assert_ne!(stored_sessions[0].token_hash, raw_token);
        assert_eq!(stored_sessions[0].token_hash, sha256_hex(&raw_token));
        let session_id = stored_sessions[0].id.unwrap().to_hex();

        // 4. GET /api/me returns 200 with email & session_id
        let me_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(me_resp.status(), StatusCode::OK);
        let me_bytes = axum::body::to_bytes(me_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let me_json: serde_json::Value = serde_json::from_slice(&me_bytes).unwrap();
        assert_eq!(me_json["email"], "me@gmail.com");
        assert_eq!(me_json["name"], "Tung");
        assert_eq!(me_json["session_id"], session_id);

        // 5. CSRF: POST without X-Requested-With -> 403; wrong Origin -> 403
        let no_csrf = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/sessions/revoke-others")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

        let bad_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/sessions/revoke-others")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::ORIGIN, "https://evil.example.com")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

        // 6. Add a second session, list sessions, revoke others, then delete current session
        let other_id = ObjectId::new();
        let now = Utc::now();
        store.sessions.lock().await.push(Session {
            id: Some(other_id),
            token_hash: sha256_hex("other-device-token"),
            email: "me@gmail.com".to_string(),
            name: "Tung".to_string(),
            user_agent: "MobileSafari".to_string(),
            ip: "198.51.100.2".to_string(),
            created_at: now - Duration::hours(1),
            last_seen_at: now - Duration::minutes(10),
            expires_at: now + Duration::days(30),
        });

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/sessions")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(list_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let list_json: serde_json::Value = serde_json::from_slice(&list_bytes).unwrap();
        assert_eq!(list_json["items"].as_array().unwrap().len(), 2);
        assert_eq!(list_json["items"][0]["is_current"], true);
        assert_eq!(list_json["items"][1]["is_current"], false);

        let revoke_others_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/sessions/revoke-others")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::ORIGIN, "https://memup.onrender.com")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revoke_others_resp.status(), StatusCode::OK);
        assert_eq!(store.sessions.lock().await.len(), 1);

        // Delete current session -> old cookie immediately returns 401
        let del_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/sessions/{session_id}"))
                    .header(header::COOKIE, &sess_cookie_pair)
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_resp.status(), StatusCode::OK);

        let after_del = app
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header(header::COOKIE, &sess_cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after_del.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn oauth_rejects_unverified_and_disallowed_emails_without_creating_session() {
        for (email, verified) in [("stranger@gmail.com", true), ("me@gmail.com", false)] {
            let store = Arc::new(InMemorySessionStore::new());
            let auth = AuthState {
                config: test_auth_config(),
                sessions: store.clone(),
                oauth: Arc::new(MockGoogleOAuthClient::allowing(email, "User", verified)),
                rate_limiter: IpRateLimiter::default_auth(),
            };
            let llm = Arc::new(LlmRouter::new(vec![Arc::new(DummyLlm)]).unwrap());
            let svc: Arc<dyn AppService> = Arc::new(MockAppService::new());
            let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
            let app = build_router(auth, llm, svc, web_dir);

            let cb_resp = app
                .oneshot(
                    Request::builder()
                        .uri("/auth/google/callback?code=good&state=s1")
                        .header(header::COOKIE, "memup_oauth=s1.v1")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(cb_resp.status(), StatusCode::FOUND);
            assert_eq!(
                cb_resp.headers().get(header::LOCATION).unwrap(),
                "/login.html?error=forbidden"
            );
            assert!(
                store.sessions.lock().await.is_empty(),
                "must not create session for {email} (verified={verified})"
            );
        }
    }

    #[tokio::test]
    async fn logout_deletes_session_and_invalidates_cookie_immediately() {
        let app = test_router();

        // Logout without CSRF header -> 403
        let bad_logout = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/auth/logout")
                    .header(header::COOKIE, session_cookie_header())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_logout.status(), StatusCode::FORBIDDEN);

        // Logout with CSRF header -> 200 and clears session
        let ok_logout = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/auth/logout")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_logout.status(), StatusCode::OK);
        assert!(ok_logout
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("Max-Age=0"));

        // Old cookie is now 401
        let after = app
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header(header::COOKIE, session_cookie_header())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn taxonomy_and_patterns_and_today_work() {
        let app = test_router();

        let tax_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/taxonomy")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tax_resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(tax_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["cefr"].as_array().unwrap().len(), 6);
        assert_eq!(json["topics"].as_array().unwrap().len(), 19);

        let pat_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/patterns")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pat_resp.status(), StatusCode::OK);

        let today_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/today/words")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(today_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn words_crud_and_settings_validation_work() {
        let app = test_router();

        // Create word
        let create_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/words")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"word":"luggage","meaning_vi":"hành lý","cefr":"A2"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);

        // Duplicate -> 409 conflict
        let dup_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/words")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"word":"luggage"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_resp.status(), StatusCode::CONFLICT);

        // Patch status -> skip
        let patch_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri("/api/words/507f1f77bcf86cd799439011")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"status":"skip","cefr":"B2"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);

        // Invalid settings (daily_new_words = 50) -> 400
        let bad_settings = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/settings")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"daily_new_words":50,"target_cefr":"A2","track":"general","focus_topics":[]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_settings.status(), StatusCode::BAD_REQUEST);

        // Valid settings -> 200
        let ok_settings = app
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/settings")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"daily_new_words":12,"target_cefr":"A1","track":"general","focus_topics":["food_drink"]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_settings.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn generate_and_accept_and_llm_ping_work() {
        let app = test_router();

        let gen_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/generate")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"cefr":"A2","track":"general","topic":"food_drink","count":10}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(gen_resp.status(), StatusCode::OK);

        let ping_resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/dev/llm-ping")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"provider":null,"prompt":"hello"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ping_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn learn_today_and_plant_idempotency_and_not_ready_work() {
        let mock = Arc::new(MockAppService::new());
        // Add an unready word (no meaning_vi) and a skip word
        let _ = mock
            .create_word(CreateWordRequest {
                word: "unready".to_string(),
                meaning_vi: None,
                ipa: None,
                cefr: Some("A1".to_string()),
            })
            .await
            .unwrap();

        let app = build_test_app_for_svc(mock.clone());

        // GET /api/learn/today returns 2 words (invoice ready, unready not ready)
        let learn_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/learn/today")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(learn_resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(learn_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["counts"]["total"], 2);
        assert_eq!(json["counts"]["planted"], 0);
        assert_eq!(json["words"][0]["ready"], true);
        assert_eq!(json["words"][1]["ready"], false);

        // Planting unready word returns 400 not_ready
        let unready_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/learn/plant")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"word_id":"507f1f77bcf86cd799439012","result_id":"r1","mistakes":0}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unready_resp.status(), StatusCode::BAD_REQUEST);
        let ubytes = axum::body::to_bytes(unready_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let ujson: serde_json::Value = serde_json::from_slice(&ubytes).unwrap();
        assert_eq!(ujson["error"]["code"], "not_ready");

        // Planting ready word twice with same result_id is idempotent and increments planted once
        for _ in 0..2 {
            let plant_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/learn/plant")
                        .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            r#"{"word_id":"507f1f77bcf86cd799439011","result_id":"r2","mistakes":1}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(plant_resp.status(), StatusCode::OK);
        }
        assert_eq!(*mock.planted_count.lock().await, 1);
    }

    #[tokio::test]
    async fn review_due_respects_due_at_limit_skip_and_result_idempotency() {
        let mock = Arc::new(MockAppService::new());
        let w2 = mock
            .create_word(CreateWordRequest {
                word: "ticket".to_string(),
                meaning_vi: Some("vé".to_string()),
                ipa: None,
                cefr: Some("A1".to_string()),
            })
            .await
            .unwrap();
        let now = Utc::now();
        {
            let mut prog = mock.progress.lock().await;
            // Word 1: due 2 hours ago
            prog.insert(
                "507f1f77bcf86cd799439011".to_string(),
                ProgressDto {
                    word_id: "507f1f77bcf86cd799439011".to_string(),
                    level: 1,
                    due_at: now - chrono::Duration::hours(2),
                    reps: 0,
                    lapses: 0,
                    plant_mistakes: 0,
                    planted_at: now - chrono::Duration::days(1),
                    last_reviewed_at: None,
                    last_result_id: "p1".to_string(),
                },
            );
            // Word 2: due in the future (must not appear)
            prog.insert(
                w2.id.clone(),
                ProgressDto {
                    word_id: w2.id.clone(),
                    level: 2,
                    due_at: now + chrono::Duration::days(2),
                    reps: 1,
                    lapses: 0,
                    plant_mistakes: 0,
                    planted_at: now - chrono::Duration::days(2),
                    last_reviewed_at: Some(now),
                    last_result_id: "p2".to_string(),
                },
            );
        }

        let app = build_test_app_for_svc(mock.clone());

        let due_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/review/due?limit=1")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(due_resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(due_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["total_due"], 1);
        assert_eq!(json["cap"], 1);
        assert_eq!(json["items"].as_array().unwrap().len(), 1);
        assert_eq!(json["items"][0]["word"]["id"], "507f1f77bcf86cd799439011");

        // Submitting same result_id twice only increments reviewed_count once
        for _ in 0..2 {
            let res_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/review/result")
                        .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            r#"{"word_id":"507f1f77bcf86cd799439011","result_id":"rev-abc","first_try_correct":true}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res_resp.status(), StatusCode::OK);
        }
        assert_eq!(*mock.reviewed_count.lock().await, 1);

        let stats_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/stats/today")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stats_resp.status(), StatusCode::OK);
        let sbytes = axum::body::to_bytes(stats_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let sjson: serde_json::Value = serde_json::from_slice(&sbytes).unwrap();
        assert_eq!(sjson["reviewed"], 1);
        assert_eq!(sjson["streak"], 1);
    }

    #[tokio::test]
    async fn settings_sprint2_validation_and_known_and_reset_progress_work() {
        let mock = Arc::new(MockAppService::new());
        // Plant word 1 so it has progress and status = learning
        let _ = mock
            .plant_word(PlantWordRequest {
                word_id: "507f1f77bcf86cd799439011".to_string(),
                result_id: "p-1".to_string(),
                mistakes: 0,
            })
            .await
            .unwrap();

        let app = build_test_app_for_svc(mock.clone());

        // GET /api/words includes progress summary
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/words")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_resp.status(), StatusCode::OK);
        let lbytes = axum::body::to_bytes(list_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let ljson: serde_json::Value = serde_json::from_slice(&lbytes).unwrap();
        assert_eq!(ljson["items"][0]["progress"]["level"], 1);

        // Out-of-range Sprint 2 settings -> 400
        let bad_accent = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/settings")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"daily_new_words":10,"target_cefr":"A2","track":"general","focus_topics":[],"accent":"au","audio_source":"memrise","daily_review_cap":50,"session_chunk":5}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_accent.status(), StatusCode::BAD_REQUEST);

        let bad_chunk = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/settings")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"daily_new_words":10,"target_cefr":"A2","track":"general","focus_topics":[],"accent":"gb","audio_source":"tts","daily_review_cap":100,"session_chunk":12}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_chunk.status(), StatusCode::BAD_REQUEST);

        // reset-progress reverts learning -> queued and deletes progress
        let reset_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/words/507f1f77bcf86cd799439011/reset-progress")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reset_resp.status(), StatusCode::OK);
        let rbytes = axum::body::to_bytes(reset_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let rjson: serde_json::Value = serde_json::from_slice(&rbytes).unwrap();
        assert_eq!(rjson["status"], "queued");
        assert!(mock.progress.lock().await.is_empty());

        // known sets status = known and deletes progress
        let known_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/words/507f1f77bcf86cd799439011/known")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(known_resp.status(), StatusCode::OK);
        let kbytes = axum::body::to_bytes(known_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let kjson: serde_json::Value = serde_json::from_slice(&kbytes).unwrap();
        assert_eq!(kjson["status"], "known");

        // reset-progress on known keeps status = known
        let reset_known = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/words/507f1f77bcf86cd799439011/reset-progress")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reset_known.status(), StatusCode::OK);
        let rkbytes = axum::body::to_bytes(reset_known.into_body(), usize::MAX)
            .await
            .unwrap();
        let rkjson: serde_json::Value = serde_json::from_slice(&rkbytes).unwrap();
        assert_eq!(rkjson["status"], "known");
    }

    #[tokio::test]
    async fn sprint3_patterns_intents_mistakes_idempotency_settings_and_streak_work() {
        let mock = Arc::new(MockAppService::new());
        let app = build_test_app_for_svc(mock.clone());

        // GET /api/intents returns 7 intents with nested patterns & available_words
        let intents_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/intents")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(intents_resp.status(), StatusCode::OK);
        let ibytes = axum::body::to_bytes(intents_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let ijson: serde_json::Value = serde_json::from_slice(&ibytes).unwrap();
        assert_eq!(ijson["intents"].as_array().unwrap().len(), 7);
        assert_eq!(ijson["intents"][0]["code"], "state_need");
        assert_eq!(ijson["intents"][0]["patterns"][0]["available_words"], 3);

        // POST /api/patterns/plant twice -> pattern_planted increments only once
        for _ in 0..2 {
            let plant_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/patterns/plant")
                        .header(header::COOKIE, session_cookie_header())
                        .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            r#"{"pattern_code":"1@1","result_id":"pp-1","mistakes":0}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(plant_resp.status(), StatusCode::OK);
        }
        assert_eq!(*mock.pattern_planted_count.lock().await, 1);

        // Day with only pattern_planted still maintains streak = 1
        let stats_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/stats/today")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let sbytes = axum::body::to_bytes(stats_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let sjson: serde_json::Value = serde_json::from_slice(&sbytes).unwrap();
        assert_eq!(sjson["pattern_planted"], 1);
        assert_eq!(sjson["streak"], 1);

        // Create two mistakes: m-1 for 1@1 and m-2 for 2@1
        for (code, txt) in [("1@1", "I needing water"), ("2@1", "I like coffee")] {
            let mresp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/mistakes")
                        .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(format!(
                            r#"{{"pattern_code":"{code}","exercise_kind":"compose","user_text":"{txt}","self_graded":true}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(mresp.status(), StatusCode::CREATED);
        }

        // POST /api/patterns/result twice with same result_id -> reps increments once;
        // resolves m-1 (1@1) but NOT m-2 (2@1)
        for _ in 0..2 {
            let rresp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/patterns/result")
                        .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            r#"{"pattern_code":"1@1","result_id":"pr-1","first_try_correct":true,"resolves_mistake_ids":["m-1","m-2"]}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(rresp.status(), StatusCode::OK);
        }
        assert_eq!(*mock.pattern_reviewed_count.lock().await, 1);
        assert_eq!(mock.pattern_progress.lock().await["1@1"].reps, 1);

        // GET /api/mistakes?resolved=false returns only m-2
        let mlist = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/mistakes?resolved=false")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let mbytes = axum::body::to_bytes(mlist.into_body(), usize::MAX)
            .await
            .unwrap();
        let mjson: serde_json::Value = serde_json::from_slice(&mbytes).unwrap();
        assert_eq!(mjson["items"].as_array().unwrap().len(), 1);
        assert_eq!(mjson["items"][0]["id"], "m-2");

        // PUT /api/settings out-of-range Sprint 3 fields -> 400
        let bad_s3 = app
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/settings")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"daily_new_words":10,"target_cefr":"A2","track":"general","focus_topics":[],"new_patterns_per_day":5}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_s3.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn resolve_only_preserves_srs_tracks_mistakes_resolved_keeps_streak_and_is_idempotent() {
        let mock = Arc::new(MockAppService::new());
        // Seed existing pattern_progress planted yesterday (so today's plant/review counts are 0).
        let now = Utc::now();
        let initial_due = now + chrono::Duration::days(3);
        mock.pattern_progress.lock().await.insert(
            "1@1".to_string(),
            PatternProgressDto {
                pattern_code: "1@1".to_string(),
                level: 2,
                due_at: initial_due,
                reps: 1,
                lapses: 0,
                planted_at: now - chrono::Duration::days(2),
                last_reviewed_at: Some(now - chrono::Duration::days(1)),
                last_result_id: "prev-rev".to_string(),
            },
        );

        let app = build_test_app_for_svc(mock.clone());

        // Create 1 mistake for 1@1
        let mresp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/mistakes")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"pattern_code":"1@1","exercise_kind":"compose","user_text":"I needing water","self_graded":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mresp.status(), StatusCode::CREATED);

        // Call resolve_only twice with the same result_id
        for _ in 0..2 {
            let rresp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/patterns/result")
                        .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            r#"{"pattern_code":"1@1","result_id":"res-only-1","first_try_correct":true,"resolves_mistake_ids":["m-1"],"resolve_only":true}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(rresp.status(), StatusCode::OK);
        }

        // SRS unchanged
        let prog = mock.pattern_progress.lock().await["1@1"].clone();
        assert_eq!(prog.level, 2);
        assert_eq!(prog.reps, 1);
        assert_eq!(prog.due_at, initial_due);
        assert_eq!(prog.last_result_id, "prev-rev");

        // pattern_reviewed unchanged, mistakes_resolved == 1 (idempotent), streak == 1
        let stats_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/stats/today")
                    .header(header::COOKIE, session_cookie_header())
                    .header(CSRF_HEADER_NAME, CSRF_HEADER_VALUE)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let sbytes = axum::body::to_bytes(stats_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let sjson: serde_json::Value = serde_json::from_slice(&sbytes).unwrap();
        assert_eq!(sjson["pattern_reviewed"], 0);
        assert_eq!(sjson["mistakes_resolved"], 1);
        assert_eq!(sjson["streak"], 1);
    }
}
