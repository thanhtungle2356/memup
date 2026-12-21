use crate::models::{PatternProgress, Progress};
use bson::oid::ObjectId;
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

/// Shared SRS scheduling state used by both F1 (`Progress`) and F2 (`PatternProgress`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SrsState {
    pub level: u8,
    pub due_at: DateTime<Utc>,
    #[serde(default)]
    pub reps: u32,
    #[serde(default)]
    pub lapses: u32,
    pub last_result_id: String,
}

/// SRS interval ladder in days for levels 1..=6.
pub const LADDER_DAYS: [i64; 6] = [1, 3, 7, 14, 30, 90];

pub fn interval_days_for_level(level: u8) -> i64 {
    let idx = level.clamp(1, 6) as usize - 1;
    LADDER_DAYS[idx]
}

/// Compute 00:00:00 of `date` in `tz`, converted to UTC.
pub fn start_of_day_utc(date: NaiveDate, tz: Tz) -> DateTime<Utc> {
    let naive = date
        .and_hms_opt(0, 0, 0)
        .expect("00:00:00 is always a valid wall-clock time");
    let local = tz
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| tz.from_local_datetime(&naive).latest())
        .expect("valid local datetime in timezone");
    local.with_timezone(&Utc)
}

/// Create initial shared `SrsState` when an item is planted (level 1, due tomorrow 00:00 local).
pub fn plant_state(today: NaiveDate, tz: Tz, result_id: &str) -> SrsState {
    let tomorrow = today + Duration::days(1);
    SrsState {
        level: 1,
        due_at: start_of_day_utc(tomorrow, tz),
        reps: 0,
        lapses: 0,
        last_result_id: result_id.to_string(),
    }
}

/// Pure SRS transition on shared `SrsState`.
/// Idempotent: if `result_id == s.last_result_id`, returns `s` unchanged.
pub fn apply_review_state(
    s: &SrsState,
    first_try_correct: bool,
    today: NaiveDate,
    tz: Tz,
    result_id: &str,
) -> SrsState {
    if !result_id.is_empty() && s.last_result_id == result_id {
        return s.clone();
    }

    let mut next = s.clone();
    if first_try_correct {
        next.level = s.level.saturating_add(1).clamp(1, 6);
        let days = interval_days_for_level(next.level);
        next.due_at = start_of_day_utc(today + Duration::days(days), tz);
        next.reps = s.reps.saturating_add(1);
    } else {
        next.level = s.level.saturating_sub(2).max(1);
        next.due_at = start_of_day_utc(today + Duration::days(1), tz);
        next.lapses = s.lapses.saturating_add(1);
    }
    next.last_result_id = result_id.to_string();
    next
}

/// Create initial SRS progress when a word is planted (level 1, due tomorrow 00:00 local).
pub fn plant(
    word_id: ObjectId,
    today: NaiveDate,
    tz: Tz,
    result_id: &str,
    plant_mistakes: u32,
) -> Progress {
    let now = Utc::now();
    let state = plant_state(today, tz, result_id);
    Progress {
        word_id,
        level: state.level,
        due_at: state.due_at,
        reps: state.reps,
        lapses: state.lapses,
        plant_mistakes,
        planted_at: now,
        last_reviewed_at: None,
        last_result_id: state.last_result_id,
    }
}

/// Pure SRS transition for a word review result.
/// Idempotent: if `result_id == p.last_result_id`, returns `p` unchanged.
pub fn apply_review(
    p: &Progress,
    first_try_correct: bool,
    today: NaiveDate,
    tz: Tz,
    result_id: &str,
) -> Progress {
    if !result_id.is_empty() && p.last_result_id == result_id {
        return p.clone();
    }

    let current = SrsState {
        level: p.level,
        due_at: p.due_at,
        reps: p.reps,
        lapses: p.lapses,
        last_result_id: p.last_result_id.clone(),
    };
    let next_state = apply_review_state(&current, first_try_correct, today, tz, result_id);

    let mut next = p.clone();
    next.level = next_state.level;
    next.due_at = next_state.due_at;
    next.reps = next_state.reps;
    next.lapses = next_state.lapses;
    next.last_reviewed_at = Some(Utc::now());
    next.last_result_id = next_state.last_result_id;
    next
}

/// Create initial SRS progress when a pattern is planted (level 1, due tomorrow 00:00 local).
pub fn plant_pattern(
    pattern_code: impl Into<String>,
    today: NaiveDate,
    tz: Tz,
    result_id: &str,
) -> PatternProgress {
    let now = Utc::now();
    let state = plant_state(today, tz, result_id);
    PatternProgress {
        pattern_code: pattern_code.into(),
        level: state.level,
        due_at: state.due_at,
        reps: state.reps,
        lapses: state.lapses,
        planted_at: now,
        last_reviewed_at: None,
        last_result_id: state.last_result_id,
        last_resolve_result_id: None,
    }
}

/// Pure SRS transition for a pattern review result.
/// Idempotent: if `result_id == p.last_result_id`, returns `p` unchanged.
pub fn apply_pattern_review(
    p: &PatternProgress,
    first_try_correct: bool,
    today: NaiveDate,
    tz: Tz,
    result_id: &str,
) -> PatternProgress {
    if !result_id.is_empty() && p.last_result_id == result_id {
        return p.clone();
    }

    let current = SrsState {
        level: p.level,
        due_at: p.due_at,
        reps: p.reps,
        lapses: p.lapses,
        last_result_id: p.last_result_id.clone(),
    };
    let next_state = apply_review_state(&current, first_try_correct, today, tz, result_id);

    let mut next = p.clone();
    next.level = next_state.level;
    next.due_at = next_state.due_at;
    next.reps = next_state.reps;
    next.lapses = next_state.lapses;
    next.last_reviewed_at = Some(Utc::now());
    next.last_result_id = next_state.last_result_id;
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn start_of_day_utc_vietnam_timezone() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let date = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let expected = Utc.with_ymd_and_hms(2026, 12, 14, 17, 0, 0).unwrap();
        assert_eq!(start_of_day_utc(date, tz), expected);
    }

    #[test]
    fn correct_reviews_advance_through_all_levels_and_cap_at_6() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let wid = ObjectId::new();
        let day0 = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let mut p = plant(wid, day0, tz, "plant-1", 2);
        assert_eq!(p.level, 1);
        assert_eq!(p.plant_mistakes, 2);
        assert_eq!(p.due_at, start_of_day_utc(day0 + Duration::days(1), tz));

        // 1 -> 2 (3d), 2 -> 3 (7d), 3 -> 4 (14d), 4 -> 5 (30d), 5 -> 6 (90d), 6 -> 6 (90d)
        let expectations = [(2u8, 3i64), (3, 7), (4, 14), (5, 30), (6, 90), (6, 90)];
        for (i, (expected_level, expected_days)) in expectations.iter().enumerate() {
            let review_day = day0 + Duration::days((i as i64) + 1);
            p = apply_review(&p, true, review_day, tz, &format!("rev-{i}"));
            assert_eq!(p.level, *expected_level);
            assert_eq!(p.reps, (i as u32) + 1);
            assert_eq!(
                p.due_at,
                start_of_day_utc(review_day + Duration::days(*expected_days), tz)
            );
        }
    }

    #[test]
    fn wrong_reviews_drop_two_levels_floor_at_one_and_due_tomorrow() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let wid = ObjectId::new();
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let tomorrow_utc = start_of_day_utc(today + Duration::days(1), tz);

        // Level 6 -> 4
        let mut p6 = plant(wid, today, tz, "p6", 0);
        p6.level = 6;
        let after6 = apply_review(&p6, false, today, tz, "fail-6");
        assert_eq!(after6.level, 4);
        assert_eq!(after6.lapses, 1);
        assert_eq!(after6.due_at, tomorrow_utc);

        // Level 2 -> 1
        let mut p2 = plant(wid, today, tz, "p2", 0);
        p2.level = 2;
        let after2 = apply_review(&p2, false, today, tz, "fail-2");
        assert_eq!(after2.level, 1);
        assert_eq!(after2.due_at, tomorrow_utc);

        // Level 1 -> 1
        let p1 = plant(wid, today, tz, "p1", 0);
        let after1 = apply_review(&p1, false, today, tz, "fail-1");
        assert_eq!(after1.level, 1);
        assert_eq!(after1.due_at, tomorrow_utc);
    }

    #[test]
    fn overdue_correct_review_schedules_from_today_not_old_due() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let wid = ObjectId::new();
        let planted_day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let p = plant(wid, planted_day, tz, "plant-1", 0);
        // Due was Dec 2; user reviews on Dec 7 (5 days overdue).
        let today = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let next = apply_review(&p, true, today, tz, "rev-overdue");
        assert_eq!(next.level, 2);
        assert_eq!(next.due_at, start_of_day_utc(today + Duration::days(3), tz));
    }

    #[test]
    fn duplicate_result_id_is_idempotent() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let wid = ObjectId::new();
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let p = plant(wid, today, tz, "plant-1", 0);
        let first = apply_review(&p, true, today, tz, "same-id");
        let second = apply_review(&first, false, today + Duration::days(5), tz, "same-id");
        assert_eq!(first, second);
    }

    #[test]
    fn pattern_correct_reviews_advance_through_all_levels_and_cap_at_6() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let day0 = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let mut p = plant_pattern("2@1", day0, tz, "plant-1");
        assert_eq!(p.pattern_code, "2@1");
        assert_eq!(p.level, 1);
        assert_eq!(p.due_at, start_of_day_utc(day0 + Duration::days(1), tz));

        let expectations = [(2u8, 3i64), (3, 7), (4, 14), (5, 30), (6, 90), (6, 90)];
        for (i, (expected_level, expected_days)) in expectations.iter().enumerate() {
            let review_day = day0 + Duration::days((i as i64) + 1);
            p = apply_pattern_review(&p, true, review_day, tz, &format!("pat-rev-{i}"));
            assert_eq!(p.level, *expected_level);
            assert_eq!(p.reps, (i as u32) + 1);
            assert_eq!(
                p.due_at,
                start_of_day_utc(review_day + Duration::days(*expected_days), tz)
            );
        }
    }

    #[test]
    fn pattern_wrong_reviews_drop_two_levels_floor_at_one_and_due_tomorrow() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let tomorrow_utc = start_of_day_utc(today + Duration::days(1), tz);

        let mut p6 = plant_pattern("1@1", today, tz, "p6");
        p6.level = 6;
        let after6 = apply_pattern_review(&p6, false, today, tz, "fail-6");
        assert_eq!(after6.level, 4);
        assert_eq!(after6.lapses, 1);
        assert_eq!(after6.due_at, tomorrow_utc);

        let mut p2 = plant_pattern("1@1", today, tz, "p2");
        p2.level = 2;
        let after2 = apply_pattern_review(&p2, false, today, tz, "fail-2");
        assert_eq!(after2.level, 1);
        assert_eq!(after2.due_at, tomorrow_utc);

        let p1 = plant_pattern("1@1", today, tz, "p1");
        let after1 = apply_pattern_review(&p1, false, today, tz, "fail-1");
        assert_eq!(after1.level, 1);
        assert_eq!(after1.due_at, tomorrow_utc);
    }

    #[test]
    fn pattern_overdue_and_duplicate_result_id_behave_like_f1() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let planted_day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let p = plant_pattern("3@1", planted_day, tz, "plant-1");
        let today = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let first = apply_pattern_review(&p, true, today, tz, "same-id");
        assert_eq!(first.level, 2);
        assert_eq!(
            first.due_at,
            start_of_day_utc(today + Duration::days(3), tz)
        );
        let second = apply_pattern_review(&first, false, today + Duration::days(5), tz, "same-id");
        assert_eq!(first, second);
    }
}
