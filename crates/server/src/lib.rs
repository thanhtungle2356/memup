pub mod auth;
pub mod error;
pub mod routes;

use auth::{basic_auth_middleware, BasicAuthConfig};
use axum::{middleware, routing::get, Router};
use std::path::PathBuf;
use tower_http::{services::ServeDir, trace::TraceLayer};

pub fn build_router(auth: BasicAuthConfig, web_dir: PathBuf) -> Router {
    let protected = Router::new()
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
        http::{header, Request, StatusCode},
    };
    use base64::Engine;
    use tower::ServiceExt;

    fn test_router() -> Router {
        let auth = BasicAuthConfig {
            user: "me".to_string(),
            password: "secret".to_string(),
        };
        let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
        build_router(auth, web_dir)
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
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["status"], "ok");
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
        let token = base64::engine::general_purpose::STANDARD.encode("me:secret");
        let resp = test_router()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(header::AUTHORIZATION, format!("Basic {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn root_rejects_wrong_password() {
        let token = base64::engine::general_purpose::STANDARD.encode("me:wrong");
        let resp = test_router()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(header::AUTHORIZATION, format!("Basic {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
}
