use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Cefr {
    A1,
    A2,
    B1,
    B2,
    C1,
    C2,
}

impl Cefr {
    pub const ALL: [Cefr; 6] = [Cefr::A1, Cefr::A2, Cefr::B1, Cefr::B2, Cefr::C1, Cefr::C2];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "A1" => Some(Self::A1),
            "A2" => Some(Self::A2),
            "B1" => Some(Self::B1),
            "B2" => Some(Self::B2),
            "C1" => Some(Self::C1),
            "C2" => Some(Self::C2),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::A1 => "A1",
            Self::A2 => "A2",
            Self::B1 => "B1",
            Self::B2 => "B2",
            Self::C1 => "C1",
            Self::C2 => "C2",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            Self::A1 => 1,
            Self::A2 => 2,
            Self::B1 => 3,
            Self::B2 => 4,
            Self::C1 => 5,
            Self::C2 => 6,
        }
    }

    pub fn distance(self, other: Self) -> u8 {
        self.rank().abs_diff(other.rank())
    }

    pub fn guide(&self) -> &'static str {
        match self {
            Self::A1 => "Concrete everyday words, basic objects & actions; example sentences <= 8 words, present simple.",
            Self::A2 => "Familiar situations (shopping, travel, family); example sentences <= 10 words, may use past simple.",
            Self::B1 => "Work, travel, opinions, common phrasal verbs; example sentences <= 12 words.",
            Self::B2 => "Abstract words, collocations, common idioms; example sentences <= 15 words.",
            Self::C1 => "Academic, formal, nuanced meanings; example sentences <= 18 words.",
            Self::C2 => "Rare, precise, high-register words; example sentences <= 20 words.",
        }
    }

    pub fn full_guide() -> String {
        Self::ALL
            .iter()
            .map(|c| format!("- {}: {}", c.as_str(), c.guide()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl fmt::Display for Cefr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub const TRACKS: [&str; 4] = ["general", "toeic", "ielts", "toefl"];

pub const VALID_POS: [&str; 10] = [
    "noun",
    "verb",
    "adjective",
    "adverb",
    "preposition",
    "conjunction",
    "pronoun",
    "determiner",
    "phrase",
    "other",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicInfo {
    pub code: &'static str,
    pub label_vi: &'static str,
}

pub const TOPICS: [TopicInfo; 19] = [
    TopicInfo {
        code: "daily_life",
        label_vi: "Sinh hoạt hằng ngày",
    },
    TopicInfo {
        code: "food_drink",
        label_vi: "Ăn uống",
    },
    TopicInfo {
        code: "shopping",
        label_vi: "Mua sắm",
    },
    TopicInfo {
        code: "travel",
        label_vi: "Du lịch",
    },
    TopicInfo {
        code: "transport",
        label_vi: "Đi lại, phương tiện",
    },
    TopicInfo {
        code: "home",
        label_vi: "Nhà cửa",
    },
    TopicInfo {
        code: "family_relationships",
        label_vi: "Gia đình, quan hệ",
    },
    TopicInfo {
        code: "work_office",
        label_vi: "Công việc, văn phòng",
    },
    TopicInfo {
        code: "business",
        label_vi: "Kinh doanh",
    },
    TopicInfo {
        code: "money",
        label_vi: "Tiền bạc, tài chính",
    },
    TopicInfo {
        code: "health",
        label_vi: "Sức khỏe",
    },
    TopicInfo {
        code: "education",
        label_vi: "Học tập",
    },
    TopicInfo {
        code: "technology",
        label_vi: "Công nghệ",
    },
    TopicInfo {
        code: "entertainment",
        label_vi: "Giải trí, phim ảnh, âm nhạc",
    },
    TopicInfo {
        code: "sports_hobbies",
        label_vi: "Thể thao, sở thích",
    },
    TopicInfo {
        code: "nature_weather",
        label_vi: "Thiên nhiên, thời tiết",
    },
    TopicInfo {
        code: "emotions_personality",
        label_vi: "Cảm xúc, tính cách",
    },
    TopicInfo {
        code: "society_news",
        label_vi: "Xã hội, tin tức",
    },
    TopicInfo {
        code: "academic",
        label_vi: "Học thuật",
    },
];

pub const STOPWORDS: [&str; 72] = [
    "a",
    "an",
    "the",
    "and",
    "or",
    "but",
    "if",
    "so",
    "as",
    "than",
    "then",
    "of",
    "to",
    "in",
    "on",
    "at",
    "by",
    "for",
    "with",
    "from",
    "into",
    "upon",
    "up",
    "down",
    "out",
    "off",
    "over",
    "under",
    "about",
    "i",
    "me",
    "my",
    "you",
    "your",
    "yourself",
    "he",
    "him",
    "his",
    "himself",
    "she",
    "her",
    "herself",
    "it",
    "its",
    "itself",
    "we",
    "us",
    "our",
    "they",
    "them",
    "their",
    "themselves",
    "this",
    "that",
    "these",
    "those",
    "who",
    "whom",
    "whose",
    "which",
    "what",
    "be",
    "do",
    "have",
    "will",
    "would",
    "can",
    "could",
    "may",
    "might",
    "should",
    "not",
];

// Additional short function words from the spec stopword list.
const EXTRA_STOPWORDS: [&str; 3] = ["no", "yes", "yeah"];

pub fn is_valid_track(track: &str) -> bool {
    let lower = track.trim().to_ascii_lowercase();
    TRACKS.contains(&lower.as_str())
}

pub fn is_valid_topic(topic: &str) -> bool {
    let lower = topic.trim().to_ascii_lowercase();
    TOPICS.iter().any(|t| t.code == lower)
}

pub fn is_valid_pos(pos: &str) -> bool {
    let lower = pos.trim().to_ascii_lowercase();
    VALID_POS.contains(&lower.as_str())
}

pub fn filter_valid_tracks<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let lower = item.as_ref().trim().to_ascii_lowercase();
        if TRACKS.contains(&lower.as_str()) && seen.insert(lower.clone()) {
            out.push(lower);
        }
    }
    out
}

pub fn filter_valid_topics<S: AsRef<str>>(items: &[S], max_len: Option<usize>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let lower = item.as_ref().trim().to_ascii_lowercase();
        if TOPICS.iter().any(|t| t.code == lower) && seen.insert(lower.clone()) {
            out.push(lower);
            if let Some(limit) = max_len {
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    out
}

pub fn topic_codes() -> Vec<&'static str> {
    TOPICS.iter().map(|t| t.code).collect()
}

/// Normalize a word or short phrase into a canonical deduplication key:
/// lowercase, trim, collapse any internal whitespace to a single ASCII space.
pub fn normalize_word_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn is_stopword(word_key: &str) -> bool {
    let key = normalize_word_key(word_key);
    STOPWORDS.contains(&key.as_str()) || EXTRA_STOPWORDS.contains(&key.as_str())
}

#[derive(Debug, Clone, Serialize)]
pub struct TaxonomyResponse {
    pub cefr: Vec<&'static str>,
    pub tracks: Vec<&'static str>,
    pub topics: Vec<TopicInfo>,
}

pub fn taxonomy_payload() -> TaxonomyResponse {
    TaxonomyResponse {
        cefr: Cefr::ALL.iter().map(|c| c.as_str()).collect(),
        tracks: TRACKS.to_vec(),
        topics: TOPICS.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cefr_ordering_and_case_insensitive_parse() {
        assert!(Cefr::A1 < Cefr::A2);
        assert!(Cefr::A2 < Cefr::B1);
        assert!(Cefr::B1 < Cefr::B2);
        assert!(Cefr::B2 < Cefr::C1);
        assert!(Cefr::C1 < Cefr::C2);
        assert_eq!(Cefr::parse("b1"), Some(Cefr::B1));
        assert_eq!(Cefr::parse("B1"), Some(Cefr::B1));
        assert_eq!(Cefr::parse("  a2 "), Some(Cefr::A2));
        assert_eq!(Cefr::parse("D1"), None);
    }

    #[test]
    fn unknown_topics_and_tracks_are_filtered_out() {
        let topics = filter_valid_topics(
            &["food_drink", "unknown_topic", "travel", "health"],
            Some(2),
        );
        assert_eq!(topics, vec!["food_drink", "travel"]);

        let tracks = filter_valid_tracks(&["TOEIC", "sat", "general", "toeic"]);
        assert_eq!(tracks, vec!["toeic", "general"]);
    }

    #[test]
    fn normalize_word_key_and_stopwords() {
        assert_eq!(normalize_word_key("  According   To \t "), "according to");
        assert!(is_stopword("the"));
        assert!(is_stopword("  ABOUT "));
        assert!(is_stopword("yeah"));
        assert!(!is_stopword("invoice"));
    }
}
