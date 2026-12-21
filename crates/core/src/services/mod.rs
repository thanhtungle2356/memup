pub mod daily;
pub mod distractors;
pub mod enrichment;
pub mod generator;
pub mod labeling;
pub mod pattern_grade;
pub mod pattern_session;
pub mod sentence_bank;
pub mod sentence_check;
pub mod stats;

pub const LEXICOGRAPHER_SYSTEM_PROMPT: &str = "\
You are an English lexicographer helping a Vietnamese learner.
Return ONLY valid JSON, no markdown, no extra text.
Use American English. Vietnamese translations must be natural Vietnamese, not word-by-word.
Only use values from the allowed lists you are given.";
