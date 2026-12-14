use crate::models::Progress;
use crate::srs::start_of_day_utc;
use bson::oid::ObjectId;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use std::collections::HashSet;

/// Compute consecutive study days ending on `today`, or on `today - 1 day` if `today`
/// has not been studied yet (streak does not break until the end of the day).
pub fn compute_streak(study_dates: &[NaiveDate], today: NaiveDate) -> u32 {
    let set: HashSet<NaiveDate> = study_dates.iter().copied().collect();
    let mut cursor = if set.contains(&today) {
        today
    } else {
        let yesterday = today - Duration::days(1);
        if set.contains(&yesterday) {
            yesterday
        } else {
            return 0;
        }
    };

    let mut streak = 0u32;
    while set.contains(&cursor) {
        streak += 1;
        cursor -= Duration::days(1);
    }
    streak
}

/// Accuracy = `review_first_try_correct / reviewed`, or `None` when `reviewed == 0`.
pub fn compute_accuracy(reviewed: u32, review_first_try_correct: u32) -> Option<f64> {
    if reviewed == 0 {
        None
    } else {
        Some(review_first_try_correct as f64 / reviewed as f64)
    }
}

/// Pure counter for `(due_now, due_tomorrow)` among active (non-skip) word IDs.
/// `due_tomorrow` only counts items due within `[tomorrow 00:00, day_after 00:00)` in `tz`.
pub fn count_due_buckets(
    progresses: &[Progress],
    active_word_ids: &HashSet<ObjectId>,
    now: DateTime<Utc>,
    today: NaiveDate,
    tz: Tz,
) -> (usize, usize) {
    let tomorrow_start = start_of_day_utc(today + Duration::days(1), tz);
    let day_after_start = start_of_day_utc(today + Duration::days(2), tz);

    let mut due_now = 0usize;
    let mut due_tomorrow = 0usize;

    for p in progresses {
        if !active_word_ids.contains(&p.word_id) {
            continue;
        }
        if p.due_at <= now {
            due_now += 1;
        } else if p.due_at >= tomorrow_start && p.due_at < day_after_start {
            due_tomorrow += 1;
        }
    }

    (due_now, due_tomorrow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::srs::plant;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn streak_counts_from_yesterday_when_today_not_studied_yet() {
        let today = d(2026, 12, 14);
        let dates = vec![d(2026, 12, 11), d(2026, 12, 12), d(2026, 12, 13)];
        assert_eq!(compute_streak(&dates, today), 3);
    }

    #[test]
    fn streak_breaks_on_missing_day_and_zero_when_empty() {
        let today = d(2026, 12, 14);
        assert_eq!(compute_streak(&[], today), 0);

        // Studied Dec 10 and Dec 14 (gap Dec 11-13) -> streak = 1
        let dates = vec![d(2026, 12, 10), d(2026, 12, 14)];
        assert_eq!(compute_streak(&dates, today), 1);

        // Studied only Dec 12 (2 days ago) -> streak = 0
        assert_eq!(compute_streak(&[d(2026, 12, 12)], today), 0);
    }

    #[test]
    fn due_tomorrow_only_counts_items_due_during_tomorrow() {
        let tz = chrono_tz::Asia::Ho_Chi_Minh;
        let today = d(2026, 12, 14);
        let now = start_of_day_utc(today, tz) + Duration::hours(10);

        let w_overdue = ObjectId::new();
        let w_tomorrow = ObjectId::new();
        let w_day_after = ObjectId::new();
        let w_skipped = ObjectId::new();

        let p_overdue = plant(w_overdue, d(2026, 12, 12), tz, "r1", 0); // due Dec 13
        let p_tomorrow = plant(w_tomorrow, today, tz, "r2", 0); // due Dec 15
        let mut p_day_after = plant(w_day_after, today, tz, "r3", 0);
        p_day_after.due_at = start_of_day_utc(d(2026, 12, 16), tz); // due Dec 16
        let p_skipped = plant(w_skipped, today, tz, "r4", 0); // due Dec 15, but skipped

        let active: HashSet<ObjectId> = [w_overdue, w_tomorrow, w_day_after].into_iter().collect();
        let (due_now, due_tomorrow) = count_due_buckets(
            &[p_overdue, p_tomorrow, p_day_after, p_skipped],
            &active,
            now,
            today,
            tz,
        );

        assert_eq!(due_now, 1);
        assert_eq!(due_tomorrow, 1);
    }

    #[test]
    fn accuracy_is_none_when_zero_reviewed() {
        assert_eq!(compute_accuracy(0, 0), None);
        assert_eq!(compute_accuracy(4, 3), Some(0.75));
    }
}
