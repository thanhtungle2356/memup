use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyStats {
    pub date: String,
    #[serde(default)]
    pub planted: u32,
    #[serde(default)]
    pub reviewed: u32,
    #[serde(default)]
    pub review_first_try_correct: u32,
}
