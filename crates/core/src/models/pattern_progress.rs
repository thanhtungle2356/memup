use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternProgress {
    pub pattern_code: String,
    pub level: u8,
    pub due_at: DateTime<Utc>,
    #[serde(default)]
    pub reps: u32,
    #[serde(default)]
    pub lapses: u32,
    pub planted_at: DateTime<Utc>,
    #[serde(default)]
    pub last_reviewed_at: Option<DateTime<Utc>>,
    pub last_result_id: String,
    #[serde(default)]
    pub last_resolve_result_id: Option<String>,
}
