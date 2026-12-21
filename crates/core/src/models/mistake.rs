use bson::oid::ObjectId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Single source of truth for allowed error tags in `mistakes` and AI grading.
pub const ERROR_TAGS: [&str; 8] = [
    "tense",
    "word_order",
    "preposition",
    "article",
    "agreement",
    "vocabulary",
    "spelling",
    "other",
];

pub fn is_valid_error_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    ERROR_TAGS.contains(&lower.as_str())
}

pub fn filter_error_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in tags {
        let lower = t.as_ref().trim().to_ascii_lowercase();
        if ERROR_TAGS.contains(&lower.as_str()) && seen.insert(lower.clone()) {
            out.push(lower);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mistake {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub pattern_code: String,
    pub intent: String,
    #[serde(default)]
    pub word_id: Option<ObjectId>,
    pub exercise_kind: String,
    pub user_text: String,
    #[serde(default)]
    pub corrected: String,
    #[serde(default)]
    pub explain_vi: String,
    #[serde(default)]
    pub error_tags: Vec<String>,
    #[serde(default)]
    pub self_graded: bool,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub resolved_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_error_tags_drops_unknown_and_deduplicates() {
        let filtered = filter_error_tags(&["Tense", "unknown_tag", "spelling", "tense", "article"]);
        assert_eq!(filtered, vec!["tense", "spelling", "article"]);
    }
}
