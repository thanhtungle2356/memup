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
    pub google_client_id: String,
    pub google_client_secret: String,
    pub app_base_url: String,
    pub allowed_emails: Vec<String>,
    pub session_ttl_days: u32,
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
    pub require_auth: bool,
    pub require_llm: bool,
}

impl Default for ConfigRequirements {
    fn default() -> Self {
        Self {
            require_auth: true,
            require_llm: true,
        }
    }
}

pub fn normalize_email(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

pub fn parse_allowed_emails(raw: &str) -> Result<Vec<String>, ConfigError> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let email = normalize_email(part);
        if email.is_empty() {
            continue;
        }
        if !email.contains('@') || email.chars().any(char::is_whitespace) {
            return Err(ConfigError::Invalid {
                key: "ALLOWED_EMAILS",
                reason: format!("invalid email address '{email}'"),
            });
        }
        if !out.contains(&email) {
            out.push(email);
        }
    }
    if out.is_empty() {
        return Err(ConfigError::Invalid {
            key: "ALLOWED_EMAILS",
            reason: "must contain at least one email address".to_string(),
        });
    }
    Ok(out)
}

fn normalize_base_url(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"));
    match rest {
        Some(host) if !host.is_empty() && !host.contains(char::is_whitespace) => {
            Ok(trimmed.to_string())
        }
        _ => Err(ConfigError::Invalid {
            key: "APP_BASE_URL",
            reason: format!("must start with http:// or https:// with a valid host, got '{raw}'"),
        }),
    }
}

impl AppConfig {
    /// Load configuration for the Axum server (requires `MONGODB_URI`, Google OAuth env vars, and >=1 LLM provider).
    pub fn from_env() -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        Self::from_env_with(ConfigRequirements::default())
    }

    /// Load configuration for CLI subcommands (auth env vars not required).
    pub fn from_env_cli(require_llm: bool) -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        Self::from_env_with(ConfigRequirements {
            require_auth: false,
            require_llm,
        })
    }

    pub fn from_env_with(req: ConfigRequirements) -> Result<Self, ConfigError> {
        let map: HashMap<String, String> = env::vars().collect();
        Self::from_map(&map, req)
    }

    pub fn is_email_allowed(&self, email: &str) -> bool {
        let normalized = normalize_email(email);
        self.allowed_emails.iter().any(|e| e == &normalized)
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
        let app_password = get("APP_PASSWORD").unwrap_or_default();

        let google_client_id = match get("GOOGLE_CLIENT_ID") {
            Some(v) => v,
            None if req.require_auth => return Err(ConfigError::Missing("GOOGLE_CLIENT_ID")),
            None => String::new(),
        };
        let google_client_secret = match get("GOOGLE_CLIENT_SECRET") {
            Some(v) => v,
            None if req.require_auth => return Err(ConfigError::Missing("GOOGLE_CLIENT_SECRET")),
            None => String::new(),
        };
        let app_base_url = match get("APP_BASE_URL") {
            Some(raw) => normalize_base_url(&raw)?,
            None if req.require_auth => return Err(ConfigError::Missing("APP_BASE_URL")),
            None => String::new(),
        };
        let allowed_emails = match get("ALLOWED_EMAILS") {
            Some(raw) => parse_allowed_emails(&raw)?,
            None if req.require_auth => return Err(ConfigError::Missing("ALLOWED_EMAILS")),
            None => Vec::new(),
        };
        let session_ttl_days = match get("SESSION_TTL_DAYS") {
            Some(raw) => {
                let d = raw.parse::<u32>().map_err(|e| ConfigError::Invalid {
                    key: "SESSION_TTL_DAYS",
                    reason: e.to_string(),
                })?;
                if !(1..=90).contains(&d) {
                    return Err(ConfigError::Invalid {
                        key: "SESSION_TTL_DAYS",
                        reason: "must be between 1 and 90".to_string(),
                    });
                }
                d
            }
            None => 30,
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
            google_client_id,
            google_client_secret,
            app_base_url,
            allowed_emails,
            session_ttl_days,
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
            (
                "GOOGLE_CLIENT_ID".to_string(),
                "1234.apps.googleusercontent.com".to_string(),
            ),
            (
                "GOOGLE_CLIENT_SECRET".to_string(),
                "GOCSPX-secret".to_string(),
            ),
            (
                "APP_BASE_URL".to_string(),
                "https://memup.onrender.com/".to_string(),
            ),
            (
                "ALLOWED_EMAILS".to_string(),
                " Me@Gmail.com , backup@gmail.com , me@gmail.com ".to_string(),
            ),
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
    fn missing_google_oauth_vars_fail_for_server_but_ok_for_cli() {
        for key in [
            "GOOGLE_CLIENT_ID",
            "GOOGLE_CLIENT_SECRET",
            "APP_BASE_URL",
            "ALLOWED_EMAILS",
        ] {
            let mut map = valid_map();
            map.remove(key);
            let server_err = AppConfig::from_map(&map, ConfigRequirements::default()).unwrap_err();
            assert!(
                server_err.to_string().contains(key),
                "expected error to mention {key}, got: {server_err}"
            );
        }

        let mut cli_map = valid_map();
        cli_map.remove("GOOGLE_CLIENT_ID");
        cli_map.remove("GOOGLE_CLIENT_SECRET");
        cli_map.remove("APP_BASE_URL");
        cli_map.remove("ALLOWED_EMAILS");

        let cli_cfg = AppConfig::from_map(
            &cli_map,
            ConfigRequirements {
                require_auth: false,
                require_llm: true,
            },
        )
        .expect("CLI should not require auth env vars");
        assert_eq!(cli_cfg.mongodb_db, "english_daily");
        assert!(cli_cfg.allowed_emails.is_empty());
    }

    #[test]
    fn allowed_emails_are_normalized_and_checked_case_insensitively() {
        let cfg = AppConfig::from_map(&valid_map(), ConfigRequirements::default()).unwrap();
        assert_eq!(
            cfg.allowed_emails,
            vec!["me@gmail.com".to_string(), "backup@gmail.com".to_string()]
        );
        assert!(cfg.is_email_allowed("ME@GMAIL.COM"));
        assert!(cfg.is_email_allowed("  backup@gmail.com "));
        assert!(!cfg.is_email_allowed("stranger@gmail.com"));
    }

    #[test]
    fn invalid_allowed_emails_or_ttl_or_base_url_fail() {
        let mut map = valid_map();
        map.insert("ALLOWED_EMAILS".to_string(), " , ".to_string());
        assert!(AppConfig::from_map(&map, ConfigRequirements::default()).is_err());

        let mut map = valid_map();
        map.insert("ALLOWED_EMAILS".to_string(), "not-an-email".to_string());
        assert!(AppConfig::from_map(&map, ConfigRequirements::default()).is_err());

        let mut map = valid_map();
        map.insert("SESSION_TTL_DAYS".to_string(), "0".to_string());
        assert!(AppConfig::from_map(&map, ConfigRequirements::default()).is_err());

        let mut map = valid_map();
        map.insert("SESSION_TTL_DAYS".to_string(), "91".to_string());
        assert!(AppConfig::from_map(&map, ConfigRequirements::default()).is_err());

        let mut map = valid_map();
        map.insert("APP_BASE_URL".to_string(), "ftp://example.com".to_string());
        assert!(AppConfig::from_map(&map, ConfigRequirements::default()).is_err());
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
        assert_eq!(cfg.app_base_url, "https://memup.onrender.com");
        assert_eq!(cfg.session_ttl_days, 30);
        assert_eq!(cfg.app_timezone, chrono_tz::Asia::Ho_Chi_Minh);
        assert_eq!(cfg.llm_primary, LlmProviderKind::Gemini);
        assert_eq!(cfg.llm_timeout_secs, 40);
        assert_eq!(cfg.daily_new_words, 10);
        assert_eq!(cfg.default_target_cefr, "A2");
        assert_eq!(cfg.default_track, "general");
    }
}
