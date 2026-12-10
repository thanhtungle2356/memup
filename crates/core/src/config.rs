use chrono_tz::Tz;
use std::collections::HashMap;
use std::env;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    Missing(&'static str),
    #[error("invalid value for {key}: {reason}")]
    Invalid { key: &'static str, reason: String },
    #[error("at least one LLM provider (GEMINI_API_KEY+GEMINI_MODEL or GROQ_API_KEY+GROQ_MODEL) must be configured")]
    MissingLlmProvider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmProviderKind {
    Gemini,
    Groq,
}

impl LlmProviderKind {
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gemini" => Ok(Self::Gemini),
            "groq" => Ok(Self::Groq),
            other => Err(ConfigError::Invalid {
                key: "LLM_PRIMARY",
                reason: format!("expected 'gemini' or 'groq', got '{other}'"),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCredentials {
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub port: u16,
    pub app_user: String,
    pub app_password: String,
    pub rust_log: String,
    pub app_timezone: Tz,

    pub mongodb_uri: String,
    pub mongodb_db: String,

    pub llm_primary: LlmProviderKind,
    pub gemini: Option<ProviderCredentials>,
    pub groq: Option<ProviderCredentials>,
    pub llm_timeout_secs: u64,

    pub daily_new_words: u32,
    pub default_target_cefr: String,
    pub default_track: String,
}

#[derive(Debug, Clone, Copy)]
pub struct ConfigRequirements {
    pub require_app_password: bool,
    pub require_llm: bool,
}

impl Default for ConfigRequirements {
    fn default() -> Self {
        Self {
            require_app_password: true,
            require_llm: true,
        }
    }
}

impl AppConfig {
    /// Load configuration for the Axum server (requires `MONGODB_URI`, `APP_PASSWORD`, and >=1 LLM provider).
    pub fn from_env() -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        Self::from_env_with(ConfigRequirements::default())
    }

    /// Load configuration for CLI subcommands (`APP_PASSWORD` not required).
    pub fn from_env_cli(require_llm: bool) -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        Self::from_env_with(ConfigRequirements {
            require_app_password: false,
            require_llm,
        })
    }

    pub fn from_env_with(req: ConfigRequirements) -> Result<Self, ConfigError> {
        let map: HashMap<String, String> = env::vars().collect();
        Self::from_map(&map, req)
    }

    pub fn from_map(
        vars: &HashMap<String, String>,
        req: ConfigRequirements,
    ) -> Result<Self, ConfigError> {
        let get = |k: &str| -> Option<String> {
            vars.get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let port = match get("PORT") {
            Some(raw) => raw.parse::<u16>().map_err(|e| ConfigError::Invalid {
                key: "PORT",
                reason: e.to_string(),
            })?,
            None => 8080,
        };

        let app_user = get("APP_USER").unwrap_or_else(|| "me".to_string());
        let app_password = match get("APP_PASSWORD") {
            Some(v) => v,
            None if req.require_app_password => return Err(ConfigError::Missing("APP_PASSWORD")),
            None => String::new(),
        };

        let rust_log = get("RUST_LOG").unwrap_or_else(|| "info".to_string());

        let tz_raw = get("APP_TIMEZONE").unwrap_or_else(|| "Asia/Ho_Chi_Minh".to_string());
        let app_timezone = tz_raw.parse::<Tz>().map_err(|_| ConfigError::Invalid {
            key: "APP_TIMEZONE",
            reason: format!("unknown IANA timezone '{tz_raw}'"),
        })?;

        let mongodb_uri = get("MONGODB_URI").ok_or(ConfigError::Missing("MONGODB_URI"))?;
        let mongodb_db = get("MONGODB_DB").unwrap_or_else(|| "english_daily".to_string());

        let llm_primary = match get("LLM_PRIMARY") {
            Some(raw) => LlmProviderKind::parse(&raw)?,
            None => LlmProviderKind::Gemini,
        };

        let gemini = parse_provider_pair(
            get("GEMINI_API_KEY"),
            get("GEMINI_MODEL"),
            "GEMINI_API_KEY",
            "GEMINI_MODEL",
        )?;
        let groq = parse_provider_pair(
            get("GROQ_API_KEY"),
            get("GROQ_MODEL"),
            "GROQ_API_KEY",
            "GROQ_MODEL",
        )?;

        if req.require_llm && gemini.is_none() && groq.is_none() {
            return Err(ConfigError::MissingLlmProvider);
        }

        let llm_timeout_secs = match get("LLM_TIMEOUT_SECS") {
            Some(raw) => raw.parse::<u64>().map_err(|e| ConfigError::Invalid {
                key: "LLM_TIMEOUT_SECS",
                reason: e.to_string(),
            })?,
            None => 40,
        };

        let daily_new_words = match get("DAILY_NEW_WORDS") {
            Some(raw) => {
                let n = raw.parse::<u32>().map_err(|e| ConfigError::Invalid {
                    key: "DAILY_NEW_WORDS",
                    reason: e.to_string(),
                })?;
                if !(1..=30).contains(&n) {
                    return Err(ConfigError::Invalid {
                        key: "DAILY_NEW_WORDS",
                        reason: "must be between 1 and 30".to_string(),
                    });
                }
                n
            }
            None => 10,
        };

        let default_target_cefr = get("DEFAULT_TARGET_CEFR")
            .unwrap_or_else(|| "A2".to_string())
            .to_ascii_uppercase();
        let default_track = get("DEFAULT_TRACK")
            .unwrap_or_else(|| "general".to_string())
            .to_ascii_lowercase();

        Ok(Self {
            port,
            app_user,
            app_password,
            rust_log,
            app_timezone,
            mongodb_uri,
            mongodb_db,
            llm_primary,
            gemini,
            groq,
            llm_timeout_secs,
            daily_new_words,
            default_target_cefr,
            default_track,
        })
    }
}

fn parse_provider_pair(
    key: Option<String>,
    model: Option<String>,
    key_name: &'static str,
    model_name: &'static str,
) -> Result<Option<ProviderCredentials>, ConfigError> {
    match (key, model) {
        (Some(api_key), Some(model)) => Ok(Some(ProviderCredentials { api_key, model })),
        (Some(_), None) => Err(ConfigError::Missing(model_name)),
        (None, Some(_)) => Err(ConfigError::Missing(key_name)),
        (None, None) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_map() -> HashMap<String, String> {
        HashMap::from([
            (
                "MONGODB_URI".to_string(),
                "mongodb+srv://user:pass@cluster.example.net".to_string(),
            ),
            ("APP_PASSWORD".to_string(), "secret".to_string()),
            ("GEMINI_API_KEY".to_string(), "gem-key".to_string()),
            ("GEMINI_MODEL".to_string(), "gemini-2.5-flash".to_string()),
        ])
    }

    #[test]
    fn missing_mongodb_uri_returns_clear_error() {
        let mut map = valid_map();
        map.remove("MONGODB_URI");
        let err = AppConfig::from_map(&map, ConfigRequirements::default()).unwrap_err();
        assert!(err.to_string().contains("MONGODB_URI"));
    }

    #[test]
    fn missing_app_password_fails_for_server_but_ok_for_cli() {
        let mut map = valid_map();
        map.remove("APP_PASSWORD");
        let server_err = AppConfig::from_map(&map, ConfigRequirements::default()).unwrap_err();
        assert!(server_err.to_string().contains("APP_PASSWORD"));

        let cli_cfg = AppConfig::from_map(
            &map,
            ConfigRequirements {
                require_app_password: false,
                require_llm: true,
            },
        )
        .expect("CLI should not require APP_PASSWORD");
        assert_eq!(cli_cfg.mongodb_db, "english_daily");
    }

    #[test]
    fn missing_all_llm_providers_fails_when_required() {
        let mut map = valid_map();
        map.remove("GEMINI_API_KEY");
        map.remove("GEMINI_MODEL");
        let err = AppConfig::from_map(&map, ConfigRequirements::default()).unwrap_err();
        assert!(matches!(err, ConfigError::MissingLlmProvider));
    }

    #[test]
    fn partial_llm_provider_fails_clearly() {
        let mut map = valid_map();
        map.remove("GEMINI_MODEL");
        let err = AppConfig::from_map(&map, ConfigRequirements::default()).unwrap_err();
        assert!(err.to_string().contains("GEMINI_MODEL"));
    }

    #[test]
    fn valid_config_uses_expected_defaults() {
        let cfg = AppConfig::from_map(&valid_map(), ConfigRequirements::default()).unwrap();
        assert_eq!(cfg.port, 8080);
        assert_eq!(cfg.app_user, "me");
        assert_eq!(cfg.app_timezone, chrono_tz::Asia::Ho_Chi_Minh);
        assert_eq!(cfg.llm_primary, LlmProviderKind::Gemini);
        assert_eq!(cfg.llm_timeout_secs, 40);
        assert_eq!(cfg.daily_new_words, 10);
        assert_eq!(cfg.default_target_cefr, "A2");
        assert_eq!(cfg.default_track, "general");
    }
}
