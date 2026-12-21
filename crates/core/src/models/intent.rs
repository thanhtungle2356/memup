use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub code: String,
    pub name_vi: String,
    pub goal_vi: String,
    pub order: u8,
    pub level: u8,
    pub patterns: Vec<String>,
}
