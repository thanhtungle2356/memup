use crate::config::AppConfig;
use serde::{Deserialize, Serialize};

pub const APP_SETTINGS_ID: &str = "app";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(rename = "_id")]
    pub id: String,
    pub daily_new_words: u32,
    pub target_cefr: String,
    pub track: String,
    #[serde(default)]
    pub focus_topics: Vec<String>,
}

impl AppSettings {
    pub fn from_config_defaults(cfg: &AppConfig) -> Self {
        Self {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: cfg.daily_new_words,
            target_cefr: cfg.default_target_cefr.clone(),
            track: cfg.default_track.clone(),
            focus_topics: Vec::new(),
        }
    }
}
