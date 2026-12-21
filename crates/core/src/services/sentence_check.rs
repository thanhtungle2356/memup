use crate::models::{Pattern, Word};
use crate::taxonomy::Cefr;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    EmptyEn,
    MultipleSentences,
    TooLong { actual: usize, max: usize },
    SignatureMismatch,
    MissingTargetForm,
    EmptyVi,
    EmptyContextVi,
    ContextLeaksAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedSentence {
    pub en: String,
    pub vi: String,
    pub context_vi: String,
    pub target_form: String,
}

/// Normalize curly/backtick apostrophes to straight ASCII `'`.
pub fn normalize_apostrophes(s: &str) -> String {
    s.replace(['\u{2019}', '\u{2018}', '`'], "'")
}

/// Canonical sentence normalization:
/// - curly apostrophes -> `'`
/// - lowercase
/// - collapse internal whitespace
/// - strip trailing sentence punctuation (`.`, `?`, `!`)
pub fn normalize_sentence(s: &str) -> String {
    let apos = normalize_apostrophes(s);
    let collapsed = apos
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    collapsed
        .trim_end_matches(['.', '?', '!'])
        .trim()
        .to_string()
}

pub fn count_words(en: &str) -> usize {
    en.split_whitespace().count()
}

/// Check that `en` is a single sentence (at most one sentence-ending punctuation group `.`/`?`/`!`).
pub fn is_single_sentence(en: &str) -> bool {
    let trimmed = en.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut terminal_groups = 0usize;
    let mut in_terminal = false;
    for ch in trimmed.chars() {
        if matches!(ch, '.' | '?' | '!') {
            if !in_terminal {
                terminal_groups += 1;
                in_terminal = true;
            }
        } else {
            in_terminal = false;
        }
    }
    terminal_groups <= 1
}

/// Canonical regex signature for pattern `6@1` (`I'm + V-ing` for near-future plans).
/// Exported as single source of truth so `matches_signature` can exclude `going to` (`5@1`).
pub const PATTERN_6_1_SIGNATURE: &str = r"\b(i'm|i am|we're|we are|he's|she's|they're)\s+\w+ing\b";

/// Case-insensitive regex match after normalizing curly apostrophes.
/// Excludes `going to` future sentences when checking `6@1`'s signature.
pub fn matches_signature(sig: &str, en: &str) -> bool {
    if sig.trim().is_empty() {
        return false;
    }
    let normalized = normalize_apostrophes(en);
    if sig == PATTERN_6_1_SIGNATURE {
        if let Ok(going_to) = RegexBuilder::new(r"\bgoing\s+to\b")
            .case_insensitive(true)
            .build()
        {
            if going_to.is_match(&normalized) {
                return false;
            }
        }
    }
    match RegexBuilder::new(sig).case_insensitive(true).build() {
        Ok(re) => re.is_match(&normalized),
        Err(_) => false,
    }
}

/// Pattern-aware signature check delegating to `matches_signature`.
pub fn matches_pattern_signature(p: &Pattern, en: &str) -> bool {
    matches_signature(&p.signature, en)
}

/// Check whether `en` contains `form` on word boundaries, case-insensitively.
pub fn contains_token(en: &str, form: &str) -> bool {
    let f = normalize_apostrophes(form.trim());
    if f.is_empty() {
        return false;
    }
    let normalized = normalize_apostrophes(en);
    let pattern = format!(r"\b{}\b", regex::escape(&f));
    match RegexBuilder::new(&pattern).case_insensitive(true).build() {
        Ok(re) => re.is_match(&normalized),
        Err(_) => false,
    }
}

/// Maximum allowed words per generated sentence by CEFR level.
pub fn max_words_for(cefr: Cefr) -> usize {
    match cefr {
        Cefr::A1 => 8,
        Cefr::A2 => 10,
        Cefr::B1 => 12,
        Cefr::B2 => 15,
        Cefr::C1 => 18,
        Cefr::C2 => 20,
    }
}

pub fn validate_generated(s: &GeneratedSentence, p: &Pattern, w: &Word) -> Result<(), Reject> {
    let en = s.en.trim();
    if en.is_empty() {
        return Err(Reject::EmptyEn);
    }
    if !is_single_sentence(en) {
        return Err(Reject::MultipleSentences);
    }
    let cefr = w.cefr.as_deref().and_then(Cefr::parse).unwrap_or(Cefr::A2);
    let max = max_words_for(cefr);
    let actual = count_words(en);
    if actual > max {
        return Err(Reject::TooLong { actual, max });
    }
    if !matches_pattern_signature(p, en) {
        return Err(Reject::SignatureMismatch);
    }
    if s.target_form.trim().is_empty() || !contains_token(en, &s.target_form) {
        return Err(Reject::MissingTargetForm);
    }
    if s.vi.trim().is_empty() {
        return Err(Reject::EmptyVi);
    }
    if s.context_vi.trim().is_empty() {
        return Err(Reject::EmptyContextVi);
    }
    let norm_en = normalize_sentence(en);
    let norm_ctx = normalize_sentence(&s.context_vi);
    if !norm_en.is_empty() && norm_ctx.contains(&norm_en) {
        return Err(Reject::ContextLeaksAnswer);
    }
    Ok(())
}

/// Replace the first case-insensitive word-boundary occurrence of `target_form` in `en` with `___`.
pub fn build_blank(en: &str, target_form: &str) -> Option<String> {
    let form = normalize_apostrophes(target_form.trim());
    if form.is_empty() {
        return None;
    }
    let normalized = normalize_apostrophes(en);
    let pattern = format!(r"\b{}\b", regex::escape(&form));
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .ok()?;
    let m = re.find(&normalized)?;
    let mut out = String::with_capacity(normalized.len() + 3);
    out.push_str(&normalized[..m.start()]);
    out.push_str("___");
    out.push_str(&normalized[m.end()..]);
    Some(out)
}

/// Deterministic Fisher-Yates shuffle of sentence tokens (stripping trailing `.?!` so
/// punctuation does not spoil the last token). Returns `None` if fewer than 2 distinct tokens.
pub fn shuffle_tokens(en: &str, seed: u64) -> Option<Vec<String>> {
    let cleaned = normalize_apostrophes(en)
        .trim()
        .trim_end_matches(['.', '?', '!'])
        .trim()
        .to_string();
    let original: Vec<String> = cleaned.split_whitespace().map(|t| t.to_string()).collect();
    if original.len() <= 1 {
        return None;
    }
    // If all tokens are identical, shuffling cannot produce a different order.
    if original.iter().all(|t| t == &original[0]) {
        return None;
    }

    let mut tokens = original.clone();
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    for i in (1..tokens.len()).rev() {
        // SplitMix64 step
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let j = (z as usize) % (i + 1);
        tokens.swap(i, j);
    }

    if tokens == original {
        // Guarantee different order by rotating until unequal.
        for rot in 1..tokens.len() {
            tokens.rotate_left(1);
            if tokens != original {
                break;
            }
            let _ = rot;
        }
    }

    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{WordSource, WordStatus};
    use crate::seed::patterns::default_patterns;
    use chrono::Utc;

    fn sample_word(word: &str, cefr: &str) -> Word {
        let now = Utc::now();
        Word {
            id: None,
            word: word.to_string(),
            word_key: word.to_ascii_lowercase(),
            lemma: Some(word.to_string()),
            ipa: None,
            meaning_vi: "nghĩa".to_string(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: Some("noun".to_string()),
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec!["1@1".to_string()],
            cefr: Some(cefr.to_string()),
            cefr_source: None,
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Manual,
            source_ref: None,
            source_order: None,
            memrise: None,
            status: WordStatus::Learning,
            labeled: true,
            enriched: true,
            enrich_attempts: 1,
            created_at: now,
            updated_at: now,
        }
    }

    fn pattern_by_code(code: &str) -> Pattern {
        default_patterns()
            .into_iter()
            .find(|p| p.code == code)
            .expect("pattern exists")
    }

    #[test]
    fn normalize_sentence_handles_curly_apostrophes_case_punctuation_and_spaces() {
        assert_eq!(
            normalize_sentence("  I’d   like  a  black coffee!  "),
            "i'd like a black coffee"
        );
        assert_eq!(
            normalize_sentence("Could you open the window?"),
            "could you open the window"
        );
    }

    #[test]
    fn all_12_signatures_match_positive_and_reject_negative_examples() {
        let cases: [(&str, &str, &str); 12] = [
            ("1@1", "I need to go.", "I want to go."),
            ("2@1", "I’d like a tea.", "I like tea."),
            ("3@1", "Could you pass the salt?", "Can you pass the salt?"),
            ("4@1", "May I come in?", "I can come in."),
            ("5@1", "I'm going to buy a bike.", "I will buy a bike."),
            ("6@1", "We're meeting at noon.", "We meet at noon."),
            ("7@1", "She has to leave early.", "She should leave early."),
            ("8@1", "Shall I open the door?", "Will I open the door?"),
            (
                "9@1",
                "I visited Da Nang last month.",
                "I visit Da Nang every year.",
            ),
            ("10@1", "I bought some bread.", "I buy some bread."),
            ("11@1", "I went to the park.", "I went home."),
            ("12@1", "I didn’t see him.", "I saw him."),
        ];

        for (code, pos, neg) in cases {
            let p = pattern_by_code(code);
            assert!(
                matches_pattern_signature(&p, pos),
                "{code} should match '{pos}'"
            );
            assert!(
                !matches_pattern_signature(&p, neg),
                "{code} should NOT match '{neg}'"
            );
        }

        // Directly verify matches_signature for 5@1 vs 6@1 with "going to"
        let p5 = pattern_by_code("5@1");
        let p6 = pattern_by_code("6@1");
        assert!(matches_signature(&p5.signature, "I'm going to buy milk"));
        assert!(!matches_signature(&p6.signature, "I'm going to buy milk"));
        assert!(matches_signature(
            &p6.signature,
            "I'm meeting my friend tonight"
        ));
    }

    #[test]
    fn validate_generated_checks_every_rejection_reason() {
        let p = pattern_by_code("1@1");
        let w_a1 = sample_word("umbrella", "A1");

        // Valid
        let ok = GeneratedSentence {
            en: "I need an umbrella today.".to_string(),
            vi: "Hôm nay tôi cần một chiếc ô.".to_string(),
            context_vi: "Trời sắp mưa và bạn nói với bạn mình.".to_string(),
            target_form: "umbrella".to_string(),
        };
        assert_eq!(validate_generated(&ok, &p, &w_a1), Ok(()));

        // Empty en
        let mut s = ok.clone();
        s.en = "   ".to_string();
        assert_eq!(validate_generated(&s, &p, &w_a1), Err(Reject::EmptyEn));

        // Multiple sentences
        let mut s = ok.clone();
        s.en = "I need an umbrella. It is raining.".to_string();
        assert_eq!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::MultipleSentences)
        );

        // Too long for A1 (max 8)
        let mut s = ok.clone();
        s.en = "I really need a very big blue umbrella right now today.".to_string();
        assert!(matches!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::TooLong { max: 8, .. })
        ));

        // Signature mismatch
        let mut s = ok.clone();
        s.en = "I bought an umbrella today.".to_string();
        assert_eq!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::SignatureMismatch)
        );

        // Missing target_form
        let mut s = ok.clone();
        s.en = "I need a jacket today.".to_string();
        assert_eq!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::MissingTargetForm)
        );

        // Empty vi
        let mut s = ok.clone();
        s.vi = " ".to_string();
        assert_eq!(validate_generated(&s, &p, &w_a1), Err(Reject::EmptyVi));

        // Empty context_vi
        let mut s = ok.clone();
        s.context_vi = "".to_string();
        assert_eq!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::EmptyContextVi)
        );

        // Context leaks answer
        let mut s = ok.clone();
        s.context_vi = "Khi bạn nói I need an umbrella today với bạn bè.".to_string();
        assert_eq!(
            validate_generated(&s, &p, &w_a1),
            Err(Reject::ContextLeaksAnswer)
        );
    }

    #[test]
    fn build_blank_replaces_first_word_boundary_match() {
        assert_eq!(
            build_blank("I’d like a black coffee.", "coffee"),
            Some("I'd like a black ___.".to_string())
        );
        assert_eq!(
            build_blank("Coffee is good, I like coffee.", "coffee"),
            Some("___ is good, I like coffee.".to_string())
        );
        assert_eq!(build_blank("I need a pen.", "pencil"), None);
    }

    #[test]
    fn shuffle_tokens_never_returns_original_order_and_rejects_single_word() {
        assert_eq!(shuffle_tokens("Hello!", 42), None);
        assert_eq!(shuffle_tokens("go go", 42), None);

        let sentence = "I'd like a black coffee.";
        let original: Vec<String> = vec!["I'd", "like", "a", "black", "coffee"]
            .into_iter()
            .map(String::from)
            .collect();
        for seed in 0..50u64 {
            let shuffled = shuffle_tokens(sentence, seed).expect("shuffled tokens");
            assert_ne!(shuffled, original, "seed {seed} returned original order");
            let mut sorted_a = shuffled.clone();
            let mut sorted_b = original.clone();
            sorted_a.sort();
            sorted_b.sort();
            assert_eq!(sorted_a, sorted_b);
        }
    }
}
