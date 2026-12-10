pub mod auth;
pub mod error;
pub mod routes;
pub mod service;

use auth::{basic_auth_middleware, BasicAuthConfig};
use axum::{
    middleware,
    routing::{get, patch, post},
    Router,
};
use memup_core::llm::router::LlmRouter;
use service::AppService;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::{services::ServeDir, trace::TraceLayer};

pub fn build_router(
    auth: BasicAuthConfig,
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
        .route(
            "/api/words",
            get(routes::api::list_words).post(routes::api::create_word),
        )
        .route("/api/words/enrich", post(routes::api::enrich_words))
        .route("/api/words/{id}", patch(routes::api::patch_word))
        .route("/api/generate", post(routes::api::post_generate))
        .route(
            "/api/generate/accept",
            post(routes::api::post_generate_accept),
        )
        .route("/api/patterns", get(routes::api::get_patterns))
        .route(
            "/api/settings",
            get(routes::api::get_settings).put(routes::api::put_settings),
        )
        .with_state(svc);

    let protected = Router::new()
        .merge(dev_routes)
        .merge(api_routes)
        .fallback_service(ServeDir::new(web_dir))
        .layer(middleware::from_fn_with_state(auth, basic_auth_middleware));

    Router::new()
        .route("/health", get(routes::health::health))
        .merge(protected)
        .layer(TraceLayer::new_for_http())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use base64::Engine;
    use chrono::Utc;
    use memup_core::{
        llm::{LlmError, LlmProvider},
        models::{ExampleSentence, Pattern, WordSource, WordStatus},
        seed::patterns::default_patterns,
        services::{
            enrichment::EnrichReport,
            generator::{AcceptReport, GeneratedItem},
        },
        taxonomy::{normalize_word_key, Cefr},
    };
    use service::{
        validate_settings_payload, CreateWordRequest, ListWordsQuery, ListWordsResponse,
        PatchWordRequest, SettingsPayload, TodayWordsResponse, WordDto,
    };
    use std::collections::BTreeMap;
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
            };
            Self {
                settings: Mutex::new(SettingsPayload {
                    daily_new_words: 10,
                    target_cefr: "A2".to_string(),
                    track: "general".to_string(),
                    focus_topics: vec!["food_drink".to_string()],
                }),
                words: Mutex::new(vec![sample]),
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

        async fn list_words(
            &self,
            q: ListWordsQuery,
        ) -> Result<ListWordsResponse, error::ApiError> {
            let words = self.words.lock().await.clone();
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

        async fn list_patterns(&self) -> Result<Vec<Pattern>, error::ApiError> {
            Ok(default_patterns())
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

    fn test_router() -> Router {
        let auth = BasicAuthConfig {
            user: "me".to_string(),
            password: "secret".to_string(),
        };
        let llm = Arc::new(LlmRouter::new(vec![Arc::new(DummyLlm)]).unwrap());
        let svc: Arc<dyn AppService> = Arc::new(MockAppService::new());
        let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
        build_router(auth, llm, svc, web_dir)
    }

    fn auth_header() -> String {
        let token = base64::engine::general_purpose::STANDARD.encode("me:secret");
        format!("Basic {token}")
    }

    #[tokio::test]
    async fn health_is_public_without_auth() {
        let resp = test_router()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn root_requires_basic_auth() {
        let resp = test_router()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert!(resp.headers().contains_key(header::WWW_AUTHENTICATE));
    }

    #[tokio::test]
    async fn taxonomy_and_patterns_and_today_work() {
        let app = test_router();

        let tax_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/taxonomy")
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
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
                    .header(header::AUTHORIZATION, auth_header())
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"provider":null,"prompt":"hello"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ping_resp.status(), StatusCode::OK);
    }
}
