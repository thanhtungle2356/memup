use bson::oid::ObjectId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExampleSentence {
    pub en: String,
    pub vi: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CefrSource {
    Memrise,
    Ai,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordSource {
    Prepedu,
    Memrise,
    AiGenerated,
    Manual,
}

impl WordSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Prepedu => "prepedu",
            Self::Memrise => "memrise",
            Self::AiGenerated => "ai_generated",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "prepedu" => Some(Self::Prepedu),
            "memrise" => Some(Self::Memrise),
            "ai_generated" => Some(Self::AiGenerated),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    /// Priority rank within a daily-batch tier: memrise -> ai_generated -> manual -> prepedu.
    pub fn daily_priority(&self) -> u8 {
        match self {
            Self::Memrise => 0,
            Self::AiGenerated => 1,
            Self::Manual => 2,
            Self::Prepedu => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordStatus {
    Queued,
    Learning,
    Known,
    Skip,
}

impl WordStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Learning => "learning",
            Self::Known => "known",
            Self::Skip => "skip",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "queued" => Some(Self::Queued),
            "learning" => Some(Self::Learning),
            "known" => Some(Self::Known),
            "skip" => Some(Self::Skip),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemriseMeta {
    pub learnable_id: String,
    pub file: String,
    pub growth_level: Option<u32>,
    pub fully_grown: Option<bool>,
    pub learned: Option<bool>,
    pub last_answered_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub word: String,
    pub word_key: String,
    #[serde(default)]
    pub lemma: Option<String>,
    #[serde(default)]
    pub ipa: Option<String>,
    #[serde(default)]
    pub meaning_vi: String,
    #[serde(default)]
    pub meaning_vi_ai: Option<String>,
    #[serde(default)]
    pub definition_en: Option<String>,
    #[serde(default)]
    pub pos: Option<String>,
    #[serde(default)]
    pub examples: Vec<ExampleSentence>,
    #[serde(default)]
    pub collocations: Vec<String>,
    #[serde(default)]
    pub fit_patterns: Vec<String>,
    #[serde(default)]
    pub cefr: Option<String>,
    #[serde(default)]
    pub cefr_source: Option<CefrSource>,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub audio_url: Option<String>,
    pub source: WordSource,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub source_order: Option<i64>,
    #[serde(default)]
    pub memrise: Option<MemriseMeta>,
    pub status: WordStatus,
    #[serde(default)]
    pub labeled: bool,
    #[serde(default)]
    pub enriched: bool,
    #[serde(default)]
    pub enrich_attempts: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Word {
    /// Display Vietnamese meaning: prefers `meaning_vi`, falling back to `meaning_vi_ai`.
    /// Returns `None` if neither has non-whitespace content.
    pub fn meaning_display(&self) -> Option<&str> {
        let primary = self.meaning_vi.trim();
        if !primary.is_empty() {
            return Some(primary);
        }
        self.meaning_vi_ai
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}
