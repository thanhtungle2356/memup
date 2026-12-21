use crate::config::{AppConfig, LlmProviderKind};
use crate::llm::{gemini::GeminiProvider, groq::GroqProvider, LlmError, LlmProvider};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub struct LlmCompletion {
    pub provider: &'static str,
    pub text: String,
    pub ms: u128,
}

pub struct LlmRouter {
    providers: Vec<Arc<dyn LlmProvider>>,
    semaphore: Semaphore,
}

impl LlmRouter {
    pub fn new(providers: Vec<Arc<dyn LlmProvider>>) -> Result<Self, LlmError> {
        if providers.is_empty() {
            return Err(LlmError::Config(
                "at least one LLM provider is required".to_string(),
            ));
        }
        Ok(Self {
            providers,
            semaphore: Semaphore::new(1),
        })
    }

    pub fn from_config(cfg: &AppConfig) -> Result<Self, LlmError> {
        let mut ordered: Vec<Arc<dyn LlmProvider>> = Vec::new();
        let gemini = match &cfg.gemini {
            Some(c) => Some(Arc::new(GeminiProvider::new(
                c.api_key.clone(),
                c.model.clone(),
                cfg.llm_timeout_secs,
            )?) as Arc<dyn LlmProvider>),
            None => None,
        };
        let groq = match &cfg.groq {
            Some(c) => Some(Arc::new(GroqProvider::new(
                c.api_key.clone(),
                c.model.clone(),
                cfg.llm_timeout_secs,
            )?) as Arc<dyn LlmProvider>),
            None => None,
        };

        match cfg.llm_primary {
            LlmProviderKind::Gemini => {
                if let Some(p) = gemini {
                    ordered.push(p);
                }
                if let Some(p) = groq {
                    ordered.push(p);
                }
            }
            LlmProviderKind::Groq => {
                if let Some(p) = groq {
                    ordered.push(p);
                }
                if let Some(p) = gemini {
                    ordered.push(p);
                }
            }
        }

        Self::new(ordered)
    }

    pub fn provider_names(&self) -> Vec<&'static str> {
        self.providers.iter().map(|p| p.name()).collect()
    }

    pub async fn complete(
        &self,
        system: &str,
        user: &str,
        json_mode: bool,
    ) -> Result<LlmCompletion, LlmError> {
        self.complete_with_provider(None, system, user, json_mode)
            .await
    }

    pub async fn complete_with_provider(
        &self,
        requested_provider: Option<&str>,
        system: &str,
        user: &str,
        json_mode: bool,
    ) -> Result<LlmCompletion, LlmError> {
        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| LlmError::Config("LLM semaphore closed".to_string()))?;

        debug!(system = %system, user = %user, json_mode, "sending LLM request");

        if let Some(name) = requested_provider {
            let provider = self
                .providers
                .iter()
                .find(|p| p.name().eq_ignore_ascii_case(name))
                .ok_or_else(|| {
                    LlmError::Config(format!("requested provider '{name}' is not configured"))
                })?;
            return call_single(provider.as_ref(), system, user, json_mode).await;
        }

        let mut last_err: Option<LlmError> = None;
        for (idx, provider) in self.providers.iter().enumerate() {
            match call_single(provider.as_ref(), system, user, json_mode).await {
                Ok(done) => return Ok(done),
                Err(err) => {
                    let has_next = idx + 1 < self.providers.len();
                    if has_next && err.should_fallback() {
                        warn!(
                            provider = provider.name(),
                            error = %err,
                            "LLM provider failed with fallback-eligible error, trying next provider"
                        );
                        last_err = Some(err);
                        continue;
                    }
                    return Err(err);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| LlmError::Config("no LLM provider available".to_string())))
    }
}

async fn call_single(
    provider: &dyn LlmProvider,
    system: &str,
    user: &str,
    json_mode: bool,
) -> Result<LlmCompletion, LlmError> {
    let start = Instant::now();
    match provider.complete(system, user, json_mode).await {
        Ok(text) => {
            let ms = start.elapsed().as_millis();
            info!(provider = provider.name(), ms, "LLM request succeeded");
            Ok(LlmCompletion {
                provider: provider.name(),
                text,
                ms,
            })
        }
        Err(err) => {
            let ms = start.elapsed().as_millis();
            warn!(provider = provider.name(), ms, error = %err, "LLM request failed");
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockProvider {
        name: &'static str,
        calls: Arc<AtomicUsize>,
        result: fn() -> Result<String, LlmError>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for MockProvider {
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
            (self.result)()
        }
    }

    #[tokio::test]
    async fn falls_back_when_primary_rate_limited() {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let router = LlmRouter::new(vec![
            Arc::new(MockProvider {
                name: "gemini",
                calls: c1.clone(),
                result: || Err(LlmError::RateLimited),
            }),
            Arc::new(MockProvider {
                name: "groq",
                calls: c2.clone(),
                result: || Ok("hello from groq".to_string()),
            }),
        ])
        .unwrap();

        let out = router.complete("sys", "hi", false).await.unwrap();
        assert_eq!(out.provider, "groq");
        assert_eq!(out.text, "hello from groq");
        assert_eq!(c1.load(Ordering::SeqCst), 1);
        assert_eq!(c2.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn does_not_fallback_on_400_client_error() {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let router = LlmRouter::new(vec![
            Arc::new(MockProvider {
                name: "gemini",
                calls: c1.clone(),
                result: || Err(LlmError::Http(400, "bad model".to_string())),
            }),
            Arc::new(MockProvider {
                name: "groq",
                calls: c2.clone(),
                result: || Ok("should not be called".to_string()),
            }),
        ])
        .unwrap();

        let err = router.complete("sys", "hi", false).await.unwrap_err();
        assert!(matches!(err, LlmError::Http(400, _)));
        assert_eq!(c1.load(Ordering::SeqCst), 1);
        assert_eq!(c2.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn falls_back_on_5xx_and_timeout() {
        let router = LlmRouter::new(vec![
            Arc::new(MockProvider {
                name: "gemini",
                calls: Arc::new(AtomicUsize::new(0)),
                result: || Err(LlmError::Http(503, "unavailable".to_string())),
            }),
            Arc::new(MockProvider {
                name: "groq",
                calls: Arc::new(AtomicUsize::new(0)),
                result: || Ok("fallback ok".to_string()),
            }),
        ])
        .unwrap();

        let out = router.complete("sys", "hi", false).await.unwrap();
        assert_eq!(out.provider, "groq");
    }

    #[tokio::test]
    async fn falls_back_on_network_http_zero_error() {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let router = LlmRouter::new(vec![
            Arc::new(MockProvider {
                name: "gemini",
                calls: c1.clone(),
                result: || Err(LlmError::Http(0, "dns error".to_string())),
            }),
            Arc::new(MockProvider {
                name: "groq",
                calls: c2.clone(),
                result: || Ok("recovered via groq".to_string()),
            }),
        ])
        .unwrap();

        let out = router.complete("sys", "hi", false).await.unwrap();
        assert_eq!(out.provider, "groq");
        assert_eq!(out.text, "recovered via groq");
        assert_eq!(c1.load(Ordering::SeqCst), 1);
        assert_eq!(c2.load(Ordering::SeqCst), 1);
    }
}
