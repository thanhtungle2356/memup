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
    #[serde(default)]
    pub pattern_planted: u32,
    #[serde(default)]
    pub pattern_reviewed: u32,
    #[serde(default)]
    pub pattern_first_try_correct: u32,
    #[serde(default)]
    pub ai_gradings: u32,
    #[serde(default)]
    pub mistakes_resolved: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprint2_daily_stats_deserializes_with_sprint3_defaults() {
        let json = r#"{
            "date": "2026-12-14",
            "planted": 5,
            "reviewed": 12,
            "review_first_try_correct": 10
        }"#;
        let parsed: DailyStats = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.planted, 5);
        assert_eq!(parsed.pattern_planted, 0);
        assert_eq!(parsed.pattern_reviewed, 0);
        assert_eq!(parsed.pattern_first_try_correct, 0);
        assert_eq!(parsed.ai_gradings, 0);
        assert_eq!(parsed.mistakes_resolved, 0);
    }
}
