use crate::config::AppConfig;
use serde::{Deserialize, Serialize};

pub const APP_SETTINGS_ID: &str = "app";

pub fn default_accent() -> String {
    "us".to_string()
}

pub fn default_audio_source() -> String {
    "memrise".to_string()
}

pub fn default_daily_review_cap() -> u32 {
    50
}

pub fn default_session_chunk() -> u32 {
    5
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(rename = "_id")]
    pub id: String,
    pub daily_new_words: u32,
    pub target_cefr: String,
    pub track: String,
    #[serde(default)]
    pub focus_topics: Vec<String>,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_audio_source")]
    pub audio_source: String,
    #[serde(default = "default_daily_review_cap")]
    pub daily_review_cap: u32,
    #[serde(default = "default_session_chunk")]
    pub session_chunk: u32,
}

impl AppSettings {
    pub fn from_config_defaults(cfg: &AppConfig) -> Self {
        Self {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: cfg.daily_new_words,
            target_cefr: cfg.default_target_cefr.clone(),
            track: cfg.default_track.clone(),
            focus_topics: Vec::new(),
            accent: default_accent(),
            audio_source: default_audio_source(),
            daily_review_cap: default_daily_review_cap(),
            session_chunk: default_session_chunk(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprint1_settings_document_deserializes_with_sprint2_defaults() {
        let sprint1_json = r#"{
            "_id": "app",
            "daily_new_words": 10,
            "target_cefr": "A2",
            "track": "general",
            "focus_topics": ["food_drink"]
        }"#;

        let parsed: AppSettings = serde_json::from_str(sprint1_json).unwrap();
        assert_eq!(parsed.id, "app");
        assert_eq!(parsed.daily_new_words, 10);
        assert_eq!(parsed.target_cefr, "A2");
        assert_eq!(parsed.track, "general");
        assert_eq!(parsed.focus_topics, vec!["food_drink"]);
        assert_eq!(parsed.accent, "us");
        assert_eq!(parsed.audio_source, "memrise");
        assert_eq!(parsed.daily_review_cap, 50);
        assert_eq!(parsed.session_chunk, 5);
    }
}
