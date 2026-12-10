pub mod auth;
pub mod error;
pub mod routes;

use auth::{basic_auth_middleware, BasicAuthConfig};
use axum::{
    middleware,
    routing::{get, post},
    Router,
};
use memup_core::llm::router::LlmRouter;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::{services::ServeDir, trace::TraceLayer};

pub fn build_router(auth: BasicAuthConfig, llm: Arc<LlmRouter>, web_dir: PathBuf) -> Router {
    let protected = Router::new()
        .route("/api/dev/llm-ping", post(routes::dev::llm_ping))
        .with_state(llm)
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
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use base64::Engine;
    use memup_core::llm::{LlmError, LlmProvider};
    use tower::ServiceExt;

    struct DummyLlm;

    #[async_trait::async_trait]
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

    fn test_router() -> Router {
        let auth = BasicAuthConfig {
            user: "me".to_string(),
            password: "secret".to_string(),
        };
        let llm = Arc::new(LlmRouter::new(vec![Arc::new(DummyLlm)]).unwrap());
        let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
        build_router(auth, llm, web_dir)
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
    async fn root_accepts_valid_basic_auth() {
        let resp = test_router()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(header::AUTHORIZATION, auth_header())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn llm_ping_works_with_auth() {
        let resp = test_router()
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
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["provider"], "gemini");
        assert_eq!(json["text"], "pong: hello");
    }
}
