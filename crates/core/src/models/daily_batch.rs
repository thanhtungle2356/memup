use bson::oid::ObjectId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyBatch {
    pub date: String,
    pub word_ids: Vec<ObjectId>,
    #[serde(default)]
    pub auto_generated: u32,
    pub created_at: DateTime<Utc>,
}
