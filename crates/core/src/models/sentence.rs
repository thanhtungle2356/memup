use crate::models::pattern::Register;
use bson::oid::ObjectId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentenceSource {
    Ai,
    Seed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub pattern_code: String,
    pub intent: String,
    #[serde(default)]
    pub register: Register,
    pub en: String,
    pub en_key: String,
    pub vi: String,
    pub context_vi: String,
    #[serde(default)]
    pub target_word_id: Option<ObjectId>,
    #[serde(default)]
    pub target_form: Option<String>,
    #[serde(default)]
    pub cefr: Option<String>,
    pub source: SentenceSource,
    pub created_at: DateTime<Utc>,
}
