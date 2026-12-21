use crate::db::{
    daily_stats_collection, intents_collection, mistakes_collection, pattern_progress_collection,
    patterns_collection, progress_collection, sentences_collection, settings_collection,
    words_collection,
};
use crate::llm::router::LlmRouter;
use crate::models::{
    settings::APP_SETTINGS_ID, AppSettings, ExampleSentence, Intent, Mistake, Pattern,
    PatternProgress, Progress, Sentence, Word,
};
use crate::services::sentence_bank::{
    ensure_sentences, pick_sentence_with_fallback, MongoSentenceBankStore,
    DEFAULT_MIN_SENTENCES_PER_PAIR,
};
use crate::services::sentence_check::{build_blank, normalize_sentence, shuffle_tokens};
use bson::{doc, oid::ObjectId};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures::TryStreamExt;
use mongodb::{options::FindOptions, Database};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MAX_MISTAKES_PER_SESSION: usize = 3;
pub const MAX_DUE_PATTERNS_PER_SESSION: usize = 3;
pub const EXERCISES_PER_DUE_PATTERN: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExerciseKind {
    PickIntent,
    FillBlank,
    Reorder,
    Translate,
    Compose,
}

impl ExerciseKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pick_intent" => Some(Self::PickIntent),
            "fill_blank" => Some(Self::FillBlank),
            "reorder" => Some(Self::Reorder),
            "translate" => Some(Self::Translate),
            "compose" => Some(Self::Compose),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    New,
    Mistake,
    Due,
    Extra,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSlot {
    pub slot_kind: SlotKind,
    pub pattern_code: String,
    pub word_id: Option<ObjectId>,
    pub kind: ExerciseKind,
    pub mistake_id: Option<ObjectId>,
    pub exclude_en_key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlantedWord {
    pub word: Word,
    pub planted_at: DateTime<Utc>,
}

pub struct SessionPlanInput<'a> {
    pub intents: &'a [Intent],
    pub patterns: &'a [Pattern],
    pub pattern_progress: &'a [PatternProgress],
    pub planted_words: &'a [PlantedWord],
    pub unresolved_mistakes: &'a [Mistake],
    pub settings: &'a AppSettings,
    pub patterns_planted_today: u32,
    pub now: DateTime<Utc>,
    pub seed: u64,
}

#[derive(Debug, Clone)]
pub struct SessionPlan {
    pub new_pattern: Option<Pattern>,
    pub new_pattern_intro_words: Vec<Word>,
    pub slots: Vec<SessionSlot>,
    pub empty_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickIntentOption {
    pub id: String,
    pub en: String,
    pub intent: String,
    pub intent_name_vi: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickIntentPayload {
    pub context_vi: String,
    pub options: Vec<PickIntentOption>,
    pub answer_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FillBlankPayload {
    pub en_with_blank: String,
    pub vi: String,
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderPayload {
    pub vi: String,
    pub tokens: Vec<String>,
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslatePayload {
    pub vi: String,
    pub reference_en: String,
    pub target_word: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposePayload {
    pub structure: String,
    pub target_word: String,
    pub hint_vi: String,
    pub examples: Vec<ExampleSentence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExerciseItem {
    pub id: String,
    pub kind: ExerciseKind,
    pub slot_kind: SlotKind,
    pub pattern_code: String,
    pub intent: String,
    pub word_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mistake_id: Option<String>,
    pub audio_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pick_intent: Option<PickIntentPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_blank: Option<FillBlankPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reorder: Option<ReorderPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translate: Option<TranslatePayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compose: Option<ComposePayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntroWordDto {
    pub id: String,
    pub word: String,
    pub meaning_vi: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiblingPatternNote {
    pub code: String,
    pub name_vi: String,
    pub structure: String,
    pub register: String,
    pub note_vi: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPatternIntro {
    pub pattern: Pattern,
    pub intent: Intent,
    pub siblings: Vec<SiblingPatternNote>,
    pub intro_words: Vec<IntroWordDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternSessionCounts {
    pub total: usize,
    pub new_pattern_items: usize,
    pub mistake_items: usize,
    pub due_items: usize,
    pub extra_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternSessionResponse {
    pub date: String,
    pub new_pattern: Option<NewPatternIntro>,
    pub items: Vec<ExerciseItem>,
    pub counts: PatternSessionCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty_reason: Option<String>,
}

/// Review exercise kind by current SRS level of the pattern (Section 4.3).
pub fn review_kind_for_pattern_level(level: u8, seed: u64) -> ExerciseKind {
    match level {
        0 | 1 => ExerciseKind::PickIntent,
        2 => ExerciseKind::FillBlank,
        3 => ExerciseKind::Reorder,
        4 => ExerciseKind::Translate,
        _ => {
            if seed.is_multiple_of(2) {
                ExerciseKind::Compose
            } else {
                ExerciseKind::Translate
            }
        }
    }
}

/// Choose at most 1 new pattern to unlock today following intent order (Section 3.1),
/// skipping already-planted patterns and patterns with fewer than `min_words_per_new_pattern`
/// matching planted words.
pub fn choose_new_pattern(
    intents: &[Intent],
    patterns: &[Pattern],
    existing_progress: &[PatternProgress],
    planted_words: &[PlantedWord],
    settings: &AppSettings,
    patterns_planted_today: u32,
) -> Option<(Pattern, Vec<Word>)> {
    if settings.new_patterns_per_day == 0 || patterns_planted_today >= settings.new_patterns_per_day
    {
        return None;
    }

    let planted_codes: HashSet<&str> = existing_progress
        .iter()
        .map(|p| p.pattern_code.as_str())
        .collect();
    let pat_map: HashMap<&str, &Pattern> = patterns.iter().map(|p| (p.code.as_str(), p)).collect();

    let mut ordered_intents: Vec<&Intent> = intents.iter().collect();
    ordered_intents.sort_by_key(|i| i.order);

    let min_words = settings.min_words_per_new_pattern as usize;

    for intent in ordered_intents {
        for code in &intent.patterns {
            if planted_codes.contains(code.as_str()) {
                continue;
            }
            let Some(&pat) = pat_map.get(code.as_str()) else {
                continue;
            };
            let mut matching: Vec<&PlantedWord> = planted_words
                .iter()
                .filter(|pw| pw.word.fit_patterns.iter().any(|c| c == code))
                .collect();
            // Prefer most recently planted words first.
            matching.sort_by_key(|a| std::cmp::Reverse(a.planted_at));
            if matching.len() >= min_words {
                let words = matching.into_iter().map(|pw| pw.word.clone()).collect();
                return Some((pat.clone(), words));
            }
        }
    }

    None
}

fn pick_word_for_pattern(
    pattern_code: &str,
    planted_words: &[PlantedWord],
    used_word_ids: &mut HashSet<ObjectId>,
    used_for_this_pattern: &HashSet<ObjectId>,
) -> Option<ObjectId> {
    let mut matching: Vec<&PlantedWord> = planted_words
        .iter()
        .filter(|pw| pw.word.id.is_some() && pw.word.fit_patterns.iter().any(|c| c == pattern_code))
        .collect();
    matching.sort_by_key(|a| std::cmp::Reverse(a.planted_at));

    if matching.is_empty() {
        return None;
    }

    // 1. Prefer a word not used anywhere in this session yet.
    if let Some(pw) = matching
        .iter()
        .find(|pw| !used_word_ids.contains(&pw.word.id.unwrap()))
    {
        let id = pw.word.id.unwrap();
        used_word_ids.insert(id);
        return Some(id);
    }

    // 2. Otherwise prefer a word not yet used for this same pattern in this session.
    if let Some(pw) = matching
        .iter()
        .find(|pw| !used_for_this_pattern.contains(&pw.word.id.unwrap()))
    {
        let id = pw.word.id.unwrap();
        used_word_ids.insert(id);
        return Some(id);
    }

    // 3. Fallback: rotate to most recent matching word.
    matching.first().and_then(|pw| pw.word.id)
}

/// Pure session planner following Section 4.5 priority order.
pub fn plan_session(input: &SessionPlanInput<'_>) -> SessionPlan {
    let max_size = input.settings.pattern_session_size as usize;
    let mut slots: Vec<SessionSlot> = Vec::new();
    let mut used_word_ids: HashSet<ObjectId> = HashSet::new();
    let mut used_by_pattern: HashMap<String, HashSet<ObjectId>> = HashMap::new();

    // 1. New pattern today (intro + 3 planting exercises: pick_intent, fill_blank, reorder)
    let chosen_new = choose_new_pattern(
        input.intents,
        input.patterns,
        input.pattern_progress,
        input.planted_words,
        input.settings,
        input.patterns_planted_today,
    );

    let (new_pattern, new_pattern_intro_words) = match chosen_new {
        Some((pat, intro_words)) => {
            let plant_kinds = [
                ExerciseKind::PickIntent,
                ExerciseKind::FillBlank,
                ExerciseKind::Reorder,
            ];
            let mut pat_used = HashSet::new();
            for kind in plant_kinds {
                if slots.len() >= max_size {
                    break;
                }
                let wid = pick_word_for_pattern(
                    &pat.code,
                    input.planted_words,
                    &mut used_word_ids,
                    &pat_used,
                );
                if let Some(id) = wid {
                    pat_used.insert(id);
                }
                slots.push(SessionSlot {
                    slot_kind: SlotKind::New,
                    pattern_code: pat.code.clone(),
                    word_id: wid,
                    kind,
                    mistake_id: None,
                    exclude_en_key: None,
                });
            }
            used_by_pattern.insert(pat.code.clone(), pat_used);
            (Some(pat), intro_words)
        }
        None => (None, Vec::new()),
    };

    // 2. Unresolved mistakes: up to 3 oldest distinct (pattern_code, word_id) pairs.
    let mut sorted_mistakes: Vec<&Mistake> = input
        .unresolved_mistakes
        .iter()
        .filter(|m| m.resolved_at.is_none())
        .collect();
    sorted_mistakes.sort_by_key(|m| m.created_at);

    let mut seen_mistake_pairs: HashSet<(String, Option<ObjectId>)> = HashSet::new();
    let mut mistake_added = 0usize;
    for m in sorted_mistakes {
        if slots.len() >= max_size || mistake_added >= MAX_MISTAKES_PER_SESSION {
            break;
        }
        let pair_key = (m.pattern_code.clone(), m.word_id);
        if !seen_mistake_pairs.insert(pair_key) {
            continue;
        }
        let kind = ExerciseKind::parse(&m.exercise_kind).unwrap_or(ExerciseKind::Translate);
        if let Some(wid) = m.word_id {
            used_word_ids.insert(wid);
            used_by_pattern
                .entry(m.pattern_code.clone())
                .or_default()
                .insert(wid);
        }
        let exclude = if !m.corrected.trim().is_empty() {
            Some(normalize_sentence(&m.corrected))
        } else if !m.user_text.trim().is_empty() {
            Some(normalize_sentence(&m.user_text))
        } else {
            None
        };
        slots.push(SessionSlot {
            slot_kind: SlotKind::Mistake,
            pattern_code: m.pattern_code.clone(),
            word_id: m.word_id,
            kind,
            mistake_id: m.id,
            exclude_en_key: exclude,
        });
        mistake_added += 1;
    }

    // 3. Due patterns: up to 3 most overdue, 2 exercises each with 2 different words.
    let mut due_patterns: Vec<&PatternProgress> = input
        .pattern_progress
        .iter()
        .filter(|p| p.due_at <= input.now)
        .collect();
    due_patterns.sort_by_key(|p| p.due_at);

    for (idx, pp) in due_patterns
        .into_iter()
        .take(MAX_DUE_PATTERNS_PER_SESSION)
        .enumerate()
    {
        if slots.len() >= max_size {
            break;
        }
        let kind = review_kind_for_pattern_level(pp.level, input.seed.wrapping_add(idx as u64));
        let pat_used = used_by_pattern.entry(pp.pattern_code.clone()).or_default();
        for _ in 0..EXERCISES_PER_DUE_PATTERN {
            if slots.len() >= max_size {
                break;
            }
            let wid = pick_word_for_pattern(
                &pp.pattern_code,
                input.planted_words,
                &mut used_word_ids,
                pat_used,
            );
            if let Some(id) = wid {
                pat_used.insert(id);
            }
            slots.push(SessionSlot {
                slot_kind: SlotKind::Due,
                pattern_code: pp.pattern_code.clone(),
                word_id: wid,
                kind,
                mistake_id: None,
                exclude_en_key: None,
            });
        }
    }

    // 4. Extra practice from planted patterns (lowest level first) if room remains.
    if slots.len() < max_size && !input.pattern_progress.is_empty() {
        let mut planted_sorted: Vec<&PatternProgress> = input.pattern_progress.iter().collect();
        planted_sorted.sort_by_key(|p| (p.level, p.due_at));

        let mut cursor = 0usize;
        while slots.len() < max_size {
            let pp = planted_sorted[cursor % planted_sorted.len()];
            let kind = review_kind_for_pattern_level(
                pp.level,
                input.seed.wrapping_add((cursor + 17) as u64),
            );
            let pat_used = used_by_pattern.entry(pp.pattern_code.clone()).or_default();
            let wid = pick_word_for_pattern(
                &pp.pattern_code,
                input.planted_words,
                &mut used_word_ids,
                pat_used,
            );
            if let Some(id) = wid {
                pat_used.insert(id);
            }
            slots.push(SessionSlot {
                slot_kind: SlotKind::Extra,
                pattern_code: pp.pattern_code.clone(),
                word_id: wid,
                kind,
                mistake_id: None,
                exclude_en_key: None,
            });
            cursor += 1;
            // Safety guard if planted_sorted is somehow empty
            if cursor > max_size * 2 {
                break;
            }
        }
    }

    let empty_reason = if slots.is_empty() {
        if input.planted_words.is_empty() {
            Some(
                "Bạn chưa trồng từ nào ở F1. Hãy học ít nhất 3 từ trước khi luyện mẫu câu nhé!"
                    .to_string(),
            )
        } else {
            Some(format!(
                "Chưa có mẫu câu nào đủ {} từ đã trồng phù hợp và chưa có mẫu đến hạn ôn.",
                input.settings.min_words_per_new_pattern
            ))
        }
    } else {
        None
    };

    SessionPlan {
        new_pattern,
        new_pattern_intro_words,
        slots,
        empty_reason,
    }
}

/// Build an `ExerciseItem` for a planned slot from a selected sentence and distractor pool.
#[allow(clippy::too_many_arguments)]
pub fn build_exercise(
    id: String,
    slot: &SessionSlot,
    sentence: &Sentence,
    pattern: &Pattern,
    word: Option<&Word>,
    other_intent_sentences: &[Sentence],
    intent_names: &HashMap<String, String>,
    seed: u64,
) -> ExerciseItem {
    let target_word_str = word
        .map(|w| w.word.clone())
        .or_else(|| sentence.target_form.clone())
        .unwrap_or_default();

    // Determine effective kind with graceful degradation if blank/reorder cannot be built.
    let mut effective_kind = slot.kind;
    let mut fill_blank_payload = None;
    let mut reorder_payload = None;

    if effective_kind == ExerciseKind::FillBlank {
        let blank_target = sentence
            .target_form
            .as_deref()
            .or_else(|| word.map(|w| w.word.as_str()));
        if let Some(target) = blank_target {
            if let Some(en_with_blank) = build_blank(&sentence.en, target) {
                fill_blank_payload = Some(FillBlankPayload {
                    en_with_blank,
                    vi: sentence.vi.clone(),
                    answer: target.to_string(),
                });
            } else {
                effective_kind = ExerciseKind::PickIntent;
            }
        } else {
            effective_kind = ExerciseKind::PickIntent;
        }
    }

    if effective_kind == ExerciseKind::Reorder {
        if let Some(tokens) = shuffle_tokens(&sentence.en, seed) {
            reorder_payload = Some(ReorderPayload {
                vi: sentence.vi.clone(),
                tokens,
                answer: sentence.en.clone(),
            });
        } else {
            effective_kind = ExerciseKind::PickIntent;
        }
    }

    let mut pick_intent_payload = None;
    let mut translate_payload = None;
    let mut compose_payload = None;

    match effective_kind {
        ExerciseKind::PickIntent => {
            pick_intent_payload = Some(build_pick_intent(
                sentence,
                other_intent_sentences,
                intent_names,
                seed,
            ));
        }
        ExerciseKind::FillBlank => {}
        ExerciseKind::Reorder => {}
        ExerciseKind::Translate => {
            translate_payload = Some(TranslatePayload {
                vi: sentence.vi.clone(),
                reference_en: sentence.en.clone(),
                target_word: target_word_str,
            });
        }
        ExerciseKind::Compose => {
            let hint_vi = word
                .and_then(|w| w.meaning_display())
                .map(|m| {
                    format!(
                        "Dùng từ '{}' ({m}) theo mẫu {}.",
                        target_word_str, pattern.structure
                    )
                })
                .unwrap_or_else(|| format!("Đặt một câu theo mẫu {}.", pattern.structure));
            compose_payload = Some(ComposePayload {
                structure: pattern.structure.clone(),
                target_word: target_word_str,
                hint_vi,
                examples: pattern.examples.clone(),
            });
        }
    }

    ExerciseItem {
        id,
        kind: effective_kind,
        slot_kind: slot.slot_kind,
        pattern_code: pattern.code.clone(),
        intent: pattern.intent.clone(),
        word_id: slot.word_id.map(|oid| oid.to_hex()),
        mistake_id: slot.mistake_id.map(|oid| oid.to_hex()),
        audio_text: sentence.en.clone(),
        pick_intent: pick_intent_payload,
        fill_blank: fill_blank_payload,
        reorder: reorder_payload,
        translate: translate_payload,
        compose: compose_payload,
    }
}

fn build_pick_intent(
    correct: &Sentence,
    pool: &[Sentence],
    intent_names: &HashMap<String, String>,
    seed: u64,
) -> PickIntentPayload {
    // Group candidate distractors by intent != correct.intent
    let mut by_intent: HashMap<&str, Vec<&Sentence>> = HashMap::new();
    for s in pool {
        if s.intent != correct.intent {
            by_intent.entry(s.intent.as_str()).or_default().push(s);
        }
    }

    let mut other_intents: Vec<&str> = by_intent.keys().copied().collect();
    other_intents.sort();
    // Deterministic shuffle of intents using seed
    let mut state = seed.wrapping_add(0x517C_C1B7_2722_0A95);
    for i in (1..other_intents.len()).rev() {
        state = splitmix64(state);
        let j = (state as usize) % (i + 1);
        other_intents.swap(i, j);
    }

    let mut chosen: Vec<(&Sentence, bool)> = vec![(correct, true)];
    for intent_code in other_intents.into_iter().take(3) {
        let candidates = &by_intent[intent_code];
        state = splitmix64(state);
        let pick = candidates[(state as usize) % candidates.len()];
        chosen.push((pick, false));
    }

    // Shuffle the 4 options
    for i in (1..chosen.len()).rev() {
        state = splitmix64(state);
        let j = (state as usize) % (i + 1);
        chosen.swap(i, j);
    }

    let labels = ["a", "b", "c", "d"];
    let mut answer_id = "a".to_string();
    let mut options = Vec::with_capacity(chosen.len());
    for (idx, (s, is_correct)) in chosen.into_iter().enumerate() {
        let opt_id = labels.get(idx).copied().unwrap_or("x").to_string();
        if is_correct {
            answer_id = opt_id.clone();
        }
        let intent_name_vi = intent_names
            .get(&s.intent)
            .cloned()
            .unwrap_or_else(|| s.intent.clone());
        options.push(PickIntentOption {
            id: opt_id,
            en: s.en.clone(),
            intent: s.intent.clone(),
            intent_name_vi,
        });
    }

    PickIntentPayload {
        context_vi: correct.context_vi.clone(),
        options,
        answer_id,
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// DB-connected session builder: loads state, runs `plan_session`, calls `ensure_sentences`
/// once for all missing `(word, pattern)` pairs, and constructs all exercise payloads.
pub async fn build_session(
    db: &Database,
    llm: &LlmRouter,
    tz: Tz,
    default_settings: &AppSettings,
) -> Result<PatternSessionResponse, String> {
    let now = Utc::now();
    let today = now.with_timezone(&tz).date_naive();
    let date_str = today.format("%Y-%m-%d").to_string();

    let settings = settings_collection(db)
        .find_one(doc! { "_id": APP_SETTINGS_ID })
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| default_settings.clone());

    let intent_opts = FindOptions::builder().sort(doc! { "order": 1 }).build();
    let intents: Vec<Intent> = intents_collection(db)
        .find(doc! {})
        .with_options(intent_opts)
        .await
        .map_err(|e| e.to_string())?
        .try_collect()
        .await
        .map_err(|e| e.to_string())?;

    let patterns: Vec<Pattern> = patterns_collection(db)
        .find(doc! {})
        .await
        .map_err(|e| e.to_string())?
        .try_collect()
        .await
        .map_err(|e| e.to_string())?;

    let pattern_progress: Vec<PatternProgress> = pattern_progress_collection(db)
        .find(doc! {})
        .await
        .map_err(|e| e.to_string())?
        .try_collect()
        .await
        .map_err(|e| e.to_string())?;

    let word_progress: Vec<Progress> = progress_collection(db)
        .find(doc! {})
        .await
        .map_err(|e| e.to_string())?
        .try_collect()
        .await
        .map_err(|e| e.to_string())?;

    let planted_ids: Vec<ObjectId> = word_progress.iter().map(|p| p.word_id).collect();
    let planted_at_map: HashMap<ObjectId, DateTime<Utc>> = word_progress
        .iter()
        .map(|p| (p.word_id, p.planted_at))
        .collect();

    let active_words: Vec<Word> = if planted_ids.is_empty() {
        Vec::new()
    } else {
        words_collection(db)
            .find(doc! {
                "_id": { "$in": &planted_ids },
                "status": { "$ne": "skip" }
            })
            .await
            .map_err(|e| e.to_string())?
            .try_collect()
            .await
            .map_err(|e| e.to_string())?
    };

    let planted_words: Vec<PlantedWord> = active_words
        .into_iter()
        .filter_map(|w| {
            let wid = w.id?;
            let planted_at = *planted_at_map.get(&wid)?;
            Some(PlantedWord {
                word: w,
                planted_at,
            })
        })
        .collect();

    let mistake_opts = FindOptions::builder()
        .sort(doc! { "created_at": 1 })
        .build();
    let unresolved_mistakes: Vec<Mistake> = mistakes_collection(db)
        .find(doc! { "resolved_at": bson::Bson::Null })
        .with_options(mistake_opts)
        .await
        .map_err(|e| e.to_string())?
        .try_collect()
        .await
        .map_err(|e| e.to_string())?;

    let patterns_planted_today = daily_stats_collection(db)
        .find_one(doc! { "date": &date_str })
        .await
        .map_err(|e| e.to_string())?
        .map(|s| s.pattern_planted)
        .unwrap_or(0);

    let seed = now.timestamp_millis() as u64;
    let plan = plan_session(&SessionPlanInput {
        intents: &intents,
        patterns: &patterns,
        pattern_progress: &pattern_progress,
        planted_words: &planted_words,
        unresolved_mistakes: &unresolved_mistakes,
        settings: &settings,
        patterns_planted_today,
        now,
        seed,
    });

    if plan.slots.is_empty() {
        return Ok(PatternSessionResponse {
            date: date_str,
            new_pattern: None,
            items: Vec::new(),
            counts: PatternSessionCounts {
                total: 0,
                new_pattern_items: 0,
                mistake_items: 0,
                due_items: 0,
                extra_items: 0,
            },
            empty_reason: plan.empty_reason,
        });
    }

    let pat_map: HashMap<&str, &Pattern> = patterns.iter().map(|p| (p.code.as_str(), p)).collect();
    let word_map: HashMap<ObjectId, &Word> = planted_words
        .iter()
        .filter_map(|pw| pw.word.id.map(|id| (id, &pw.word)))
        .collect();
    let intent_map: HashMap<&str, &Intent> = intents.iter().map(|i| (i.code.as_str(), i)).collect();
    let intent_names: HashMap<String, String> = intents
        .iter()
        .map(|i| (i.code.clone(), i.name_vi.clone()))
        .collect();

    // Collect unique (word, pattern) pairs and call ensure_sentences ONCE.
    let mut pairs_to_ensure: Vec<(&Word, &Pattern)> = Vec::new();
    let mut seen_ensure = HashSet::new();
    for slot in &plan.slots {
        if let (Some(wid), Some(&pat)) = (slot.word_id, pat_map.get(slot.pattern_code.as_str())) {
            if let Some(&w) = word_map.get(&wid) {
                if seen_ensure.insert((wid, pat.code.clone())) {
                    pairs_to_ensure.push((w, pat));
                }
            }
        }
    }

    if !pairs_to_ensure.is_empty() {
        let store = MongoSentenceBankStore::new(db);
        let _ = ensure_sentences(
            &store,
            llm,
            &pairs_to_ensure,
            DEFAULT_MIN_SENTENCES_PER_PAIR,
        )
        .await;
    }

    // Load all seed sentences + cached sentences for the target word IDs in this session.
    let session_word_ids: Vec<ObjectId> = plan
        .slots
        .iter()
        .filter_map(|s| s.word_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let all_sentences: Vec<Sentence> = if session_word_ids.is_empty() {
        sentences_collection(db)
            .find(doc! { "source": "seed" })
            .await
            .map_err(|e| e.to_string())?
            .try_collect()
            .await
            .map_err(|e| e.to_string())?
    } else {
        sentences_collection(db)
            .find(doc! {
                "$or": [
                    { "source": "seed" },
                    { "target_word_id": { "$in": &session_word_ids } },
                ]
            })
            .await
            .map_err(|e| e.to_string())?
            .try_collect()
            .await
            .map_err(|e| e.to_string())?
    };

    let seed_sentences: Vec<Sentence> = all_sentences
        .iter()
        .filter(|s| s.source == crate::models::SentenceSource::Seed)
        .cloned()
        .collect();

    let mut used_en_keys: HashSet<String> = HashSet::new();
    let mut items = Vec::with_capacity(plan.slots.len());
    let mut new_pattern_items = 0usize;
    let mut mistake_items = 0usize;
    let mut due_items = 0usize;
    let mut extra_items = 0usize;

    for (idx, slot) in plan.slots.iter().enumerate() {
        let Some(&pat) = pat_map.get(slot.pattern_code.as_str()) else {
            continue;
        };
        let word = slot.word_id.and_then(|wid| word_map.get(&wid).copied());

        let mut exclude = used_en_keys.clone();
        if let Some(ref ex_key) = slot.exclude_en_key {
            exclude.insert(ex_key.clone());
        }

        let Some(sentence) =
            pick_sentence_with_fallback(pat, word, &all_sentences, &seed_sentences, &exclude)
        else {
            continue;
        };
        used_en_keys.insert(sentence.en_key.clone());

        let item_id = format!("ex-{}-{idx}", ObjectId::new().to_hex());
        let item = build_exercise(
            item_id,
            slot,
            &sentence,
            pat,
            word,
            &all_sentences,
            &intent_names,
            seed.wrapping_add((idx as u64 + 1) * 31),
        );
        match slot.slot_kind {
            SlotKind::New => new_pattern_items += 1,
            SlotKind::Mistake => mistake_items += 1,
            SlotKind::Due => due_items += 1,
            SlotKind::Extra => extra_items += 1,
        }
        items.push(item);
    }

    let new_pattern_intro = plan.new_pattern.and_then(|pat| {
        let intent = (*intent_map.get(pat.intent.as_str())?).clone();
        let siblings = intent
            .patterns
            .iter()
            .filter(|c| *c != &pat.code)
            .filter_map(|c| pat_map.get(c.as_str()))
            .map(|sp| SiblingPatternNote {
                code: sp.code.clone(),
                name_vi: sp.name_vi.clone(),
                structure: sp.structure.clone(),
                register: sp.register.as_str().to_string(),
                note_vi: sp.note_vi.clone(),
            })
            .collect();
        let intro_words = plan
            .new_pattern_intro_words
            .into_iter()
            .take(8)
            .map(|w| IntroWordDto {
                id: w.id.map(|id| id.to_hex()).unwrap_or_default(),
                word: w.word.clone(),
                meaning_vi: w.meaning_display().unwrap_or("").to_string(),
            })
            .collect();
        Some(NewPatternIntro {
            pattern: pat,
            intent,
            siblings,
            intro_words,
        })
    });

    Ok(PatternSessionResponse {
        date: date_str,
        new_pattern: new_pattern_intro,
        counts: PatternSessionCounts {
            total: items.len(),
            new_pattern_items,
            mistake_items,
            due_items,
            extra_items,
        },
        items,
        empty_reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{WordSource, WordStatus};
    use crate::seed::patterns::{default_intents, default_patterns, default_seed_sentences};
    use chrono::Duration;

    fn test_settings() -> AppSettings {
        AppSettings {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: 10,
            target_cefr: "A2".to_string(),
            track: "general".to_string(),
            focus_topics: vec![],
            accent: "us".to_string(),
            audio_source: "memrise".to_string(),
            daily_review_cap: 50,
            session_chunk: 5,
            new_patterns_per_day: 1,
            pattern_session_size: 10,
            ai_grading_daily_cap: 60,
            min_words_per_new_pattern: 3,
        }
    }

    fn make_planted(word: &str, fit: &[&str], hours_ago: i64) -> PlantedWord {
        let now = Utc::now();
        PlantedWord {
            word: Word {
                id: Some(ObjectId::new()),
                word: word.to_string(),
                word_key: word.to_ascii_lowercase(),
                lemma: Some(word.to_string()),
                ipa: None,
                meaning_vi: format!("nghĩa {word}"),
                meaning_vi_ai: None,
                definition_en: None,
                pos: Some("noun".to_string()),
                examples: vec![],
                collocations: vec![],
                fit_patterns: fit.iter().map(|s| s.to_string()).collect(),
                cefr: Some("A1".to_string()),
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
            },
            planted_at: now - Duration::hours(hours_ago),
        }
    }

    fn make_progress(code: &str, level: u8, due_hours_offset: i64) -> PatternProgress {
        let now = Utc::now();
        PatternProgress {
            pattern_code: code.to_string(),
            level,
            due_at: now + Duration::hours(due_hours_offset),
            reps: level as u32,
            lapses: 0,
            planted_at: now - Duration::days(5),
            last_reviewed_at: None,
            last_result_id: "r0".to_string(),
            last_resolve_result_id: None,
        }
    }

    #[test]
    fn no_new_pattern_when_fewer_than_min_words_and_returns_empty_reason() {
        let intents = default_intents();
        let patterns = default_patterns();
        let settings = test_settings();
        let planted = vec![
            make_planted("phone", &["1@1"], 1),
            make_planted("water", &["1@1"], 2),
        ];

        let plan = plan_session(&SessionPlanInput {
            intents: &intents,
            patterns: &patterns,
            pattern_progress: &[],
            planted_words: &planted,
            unresolved_mistakes: &[],
            settings: &settings,
            patterns_planted_today: 0,
            now: Utc::now(),
            seed: 42,
        });

        assert!(plan.new_pattern.is_none());
        assert!(plan.slots.is_empty());
        assert!(plan.empty_reason.is_some());
    }

    #[test]
    fn opens_new_pattern_by_intent_order_and_respects_daily_cap() {
        let intents = default_intents();
        let patterns = default_patterns();
        let settings = test_settings();
        // 3 words fit 3@1 (intent order 2) and 3 words fit 8@1 (intent order 4), none fit 1@1 or 2@1
        let planted = vec![
            make_planted("help", &["3@1", "8@1"], 1),
            make_planted("open", &["3@1", "8@1"], 2),
            make_planted("carry", &["3@1", "8@1"], 3),
        ];

        let chosen = choose_new_pattern(&intents, &patterns, &[], &planted, &settings, 0)
            .expect("should pick 3@1");
        assert_eq!(chosen.0.code, "3@1");

        // Already planted 1 pattern today -> cannot unlock another.
        assert!(choose_new_pattern(&intents, &patterns, &[], &planted, &settings, 1).is_none());
    }

    #[test]
    fn caps_mistakes_at_3_due_at_3_patterns_x_2_and_respects_session_size() {
        let intents = default_intents();
        let patterns = default_patterns();
        let mut settings = test_settings();
        settings.pattern_session_size = 10;
        settings.new_patterns_per_day = 0;

        let planted: Vec<PlantedWord> = (0..12)
            .map(|i| make_planted(&format!("word{i}"), &["1@1", "2@1", "3@1", "4@1"], i))
            .collect();

        let now = Utc::now();
        let mistakes: Vec<Mistake> = (0..5)
            .map(|i| Mistake {
                id: Some(ObjectId::new()),
                pattern_code: "1@1".to_string(),
                intent: "state_need".to_string(),
                word_id: planted[i].word.id,
                exercise_kind: "compose".to_string(),
                user_text: "bad".to_string(),
                corrected: "good".to_string(),
                explain_vi: "sai".to_string(),
                error_tags: vec!["tense".to_string()],
                self_graded: false,
                created_at: now - Duration::hours(10 - i as i64),
                resolved_at: None,
            })
            .collect();

        let progress = vec![
            make_progress("1@1", 1, -48),
            make_progress("2@1", 2, -24),
            make_progress("3@1", 3, -12),
            make_progress("4@1", 4, -6),
        ];

        let plan = plan_session(&SessionPlanInput {
            intents: &intents,
            patterns: &patterns,
            pattern_progress: &progress,
            planted_words: &planted,
            unresolved_mistakes: &mistakes,
            settings: &settings,
            patterns_planted_today: 0,
            now,
            seed: 7,
        });

        assert!(plan.slots.len() <= settings.pattern_session_size as usize);
        let mistake_slots = plan
            .slots
            .iter()
            .filter(|s| s.slot_kind == SlotKind::Mistake)
            .count();
        let due_slots = plan
            .slots
            .iter()
            .filter(|s| s.slot_kind == SlotKind::Due)
            .count();
        assert_eq!(mistake_slots, 3);
        assert_eq!(due_slots, 6); // 3 due patterns * 2 each

        // Verify unique words across slots when enough words exist
        let word_ids: Vec<ObjectId> = plan.slots.iter().filter_map(|s| s.word_id).collect();
        let unique: HashSet<ObjectId> = word_ids.iter().copied().collect();
        assert_eq!(word_ids.len(), unique.len());
    }

    #[test]
    fn review_kind_matches_level_table() {
        assert_eq!(
            review_kind_for_pattern_level(1, 0),
            ExerciseKind::PickIntent
        );
        assert_eq!(review_kind_for_pattern_level(2, 0), ExerciseKind::FillBlank);
        assert_eq!(review_kind_for_pattern_level(3, 0), ExerciseKind::Reorder);
        assert_eq!(review_kind_for_pattern_level(4, 0), ExerciseKind::Translate);
        assert_eq!(review_kind_for_pattern_level(5, 0), ExerciseKind::Compose);
        assert_eq!(review_kind_for_pattern_level(5, 1), ExerciseKind::Translate);
        assert_eq!(review_kind_for_pattern_level(6, 0), ExerciseKind::Compose);
    }

    #[test]
    fn build_exercise_pick_intent_has_4_distinct_intents_and_single_answer() {
        let intents = default_intents();
        let patterns = default_patterns();
        let seeds = default_seed_sentences();
        let intent_names: HashMap<String, String> =
            intents.into_iter().map(|i| (i.code, i.name_vi)).collect();
        let pat = patterns.iter().find(|p| p.code == "2@1").unwrap();
        let correct_sentence = seeds.iter().find(|s| s.pattern_code == "2@1").unwrap();

        let slot = SessionSlot {
            slot_kind: SlotKind::New,
            pattern_code: pat.code.clone(),
            word_id: None,
            kind: ExerciseKind::PickIntent,
            mistake_id: None,
            exclude_en_key: None,
        };

        let item = build_exercise(
            "ex-1".to_string(),
            &slot,
            correct_sentence,
            pat,
            None,
            &seeds,
            &intent_names,
            99,
        );

        let pi = item.pick_intent.expect("pick_intent payload");
        assert_eq!(pi.options.len(), 4);
        let opt_intents: HashSet<&str> = pi.options.iter().map(|o| o.intent.as_str()).collect();
        assert_eq!(
            opt_intents.len(),
            4,
            "all 4 options must be from 4 distinct intents"
        );
        let answers: Vec<_> = pi.options.iter().filter(|o| o.id == pi.answer_id).collect();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].en, correct_sentence.en);
    }
}
