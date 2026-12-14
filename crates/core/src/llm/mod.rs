pub mod gemini;
pub mod groq;
pub mod json;
pub mod router;

use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("LLM provider rate limited")]
    RateLimited,
    #[error("LLM provider request timed out")]
    Timeout,
    #[error("LLM HTTP error {0}: {1}")]
    Http(u16, String),
    #[error("LLM bad response: {0}")]
    BadResponse(String),
    #[error("LLM configuration error: {0}")]
    Config(String),
}

impl LlmError {
    pub fn should_fallback(&self) -> bool {
        match self {
            Self::RateLimited | Self::Timeout => true,
            Self::Http(code, _) => *code == 0 || *code >= 500,
            Self::BadResponse(_) | Self::Config(_) => false,
        }
    }
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &'static str;

    /// Return raw text from the provider. When `json_mode` is true, requests JSON output.
    async fn complete(&self, system: &str, user: &str, json_mode: bool)
        -> Result<String, LlmError>;
}
