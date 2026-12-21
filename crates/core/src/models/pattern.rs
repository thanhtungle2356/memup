use crate::models::ExampleSentence;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Register {
    #[default]
    Neutral,
    Polite,
    Casual,
}

impl Register {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Polite => "polite",
            Self::Casual => "casual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
    pub code: String,
    pub name_vi: String,
    pub structure: String,
    pub examples: Vec<ExampleSentence>,
    pub level: u8,
    pub cefr_range: Vec<String>,
    pub fits_pos: Vec<String>,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub register: Register,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub note_vi: String,
}
