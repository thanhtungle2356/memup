use crate::models::ExampleSentence;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
    pub code: String,
    pub name_vi: String,
    pub structure: String,
    pub examples: Vec<ExampleSentence>,
    pub level: u8,
    pub cefr_range: Vec<String>,
    pub fits_pos: Vec<String>,
}
