use crate::llm::{LlmError, LlmProvider};
use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

pub struct GroqProvider {
    client: Client,
    api_key: String,
    model: String,
}

impl GroqProvider {
    pub fn new(api_key: String, model: String, timeout_secs: u64) -> Result<Self, LlmError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()
            .map_err(|e| LlmError::Config(format!("failed to build reqwest client: {e}")))?;
        Ok(Self {
            client,
            api_key,
            model,
        })
    }
}

#[derive(Deserialize)]
struct GroqResponse {
    choices: Option<Vec<GroqChoice>>,
}

#[derive(Deserialize)]
struct GroqChoice {
    message: Option<GroqMessage>,
}

#[derive(Deserialize)]
struct GroqMessage {
    content: Option<String>,
}

#[async_trait]
impl LlmProvider for GroqProvider {
    fn name(&self) -> &'static str {
        "groq"
    }

    async fn complete(
        &self,
        system: &str,
        user: &str,
        json_mode: bool,
    ) -> Result<String, LlmError> {
        let url = "https://api.groq.com/openai/v1/chat/completions";

        let mut body: Value = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user }
            ]
        });

        if json_mode {
            body["response_format"] = json!({ "type": "json_object" });
        }

        let resp = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    LlmError::Timeout
                } else {
                    LlmError::Http(0, e.to_string())
                }
            })?;

        let status = resp.status().as_u16();
        if status == 429 {
            return Err(LlmError::RateLimited);
        }
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(LlmError::Http(status, truncate(&text, 300)));
        }

        let parsed: GroqResponse = resp
            .json()
            .await
            .map_err(|e| LlmError::BadResponse(format!("invalid Groq response JSON: {e}")))?;

        let text = parsed
            .choices
            .unwrap_or_default()
            .into_iter()
            .next()
            .and_then(|c| c.message)
            .and_then(|m| m.content)
            .unwrap_or_default();

        if text.is_empty() {
            return Err(LlmError::BadResponse(
                "Groq returned empty choice content".to_string(),
            ));
        }

        Ok(text)
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}
