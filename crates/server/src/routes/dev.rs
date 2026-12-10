use crate::error::ApiError;
use axum::{extract::State, Json};
use memup_core::llm::{router::LlmRouter, LlmError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct LlmPingRequest {
    pub provider: Option<String>,
    pub prompt: String,
}

#[derive(Debug, Serialize)]
pub struct LlmPingResponse {
    pub provider: &'static str,
    pub text: String,
    pub ms: u128,
}

pub async fn llm_ping(
    State(llm): State<Arc<LlmRouter>>,
    Json(req): Json<LlmPingRequest>,
) -> Result<Json<LlmPingResponse>, ApiError> {
    if req.prompt.trim().is_empty() {
        return Err(ApiError::BadRequest("prompt must not be empty".to_string()));
    }
    let out = llm
        .complete_with_provider(
            req.provider.as_deref(),
            "You are a concise test assistant.",
            &req.prompt,
            false,
        )
        .await
        .map_err(|e| match e {
            LlmError::Config(msg) => ApiError::BadRequest(msg),
            other => ApiError::LlmUnavailable(other.to_string()),
        })?;

    Ok(Json(LlmPingResponse {
        provider: out.provider,
        text: out.text,
        ms: out.ms,
    }))
}
