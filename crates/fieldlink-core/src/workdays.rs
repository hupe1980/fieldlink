//! Working days: Monday to Friday, without the holidays the caller names.

use crate::date::Date;

/// The `n`-th working day after `start`: Saturdays, Sundays and the days `is_holiday`
/// names are not counted. `start` itself is never counted, so no days give `start`.
///
/// The calendar ends with the year 9999; a count that would run past it gives the
/// last working day before the end.
pub fn add(start: Date, n: u8, is_holiday: impl Fn(Date) -> bool) -> Date {
    let mut day = start;
    let mut reached = start;
    let mut left = n;
    while left > 0 {
        let Some(next) = day.next() else {
            break;
        };
        day = next;
        if !day.is_weekend() && !is_holiday(day) {
            reached = day;
            left -= 1;
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn none(_: Date) -> bool {
        false
    }

    #[test]
    fn weekends_are_skipped() {
        // Thursday 19 November 2026.
        let start = day("2026-11-19");
        assert_eq!(add(start, 0, none), start);
        assert_eq!(add(start, 1, none), day("2026-11-20"));
        assert_eq!(add(start, 2, none), day("2026-11-23"));
        assert_eq!(add(start, 5, none), day("2026-11-26"));
        // From a Saturday and from a Sunday the first working day is the Monday.
        assert_eq!(add(day("2026-11-21"), 1, none), day("2026-11-23"));
        assert_eq!(add(day("2026-11-22"), 1, none), day("2026-11-23"));
    }

    #[test]
    fn holidays_are_skipped_around_the_end_of_the_year() {
        let holidays = [day("2026-12-25"), day("2026-12-26"), day("2027-01-01")];
        let is_holiday = |date: Date| holidays.contains(&date);
        // Wednesday 23 December 2026: Thursday counts, the 25th to the 27th do not.
        let start = day("2026-12-23");
        assert_eq!(add(start, 1, is_holiday), day("2026-12-24"));
        assert_eq!(add(start, 2, is_holiday), day("2026-12-28"));
        assert_eq!(add(start, 5, is_holiday), day("2026-12-31"));
        // New Year's Day is a Friday: the sixth working day is Monday 4 January.
        assert_eq!(add(start, 6, is_holiday), day("2027-01-04"));
        assert_eq!(add(day("2026-12-31"), 1, is_holiday), day("2027-01-04"));
        assert_eq!(add(day("2026-12-31"), 1, none), day("2027-01-01"));
    }

    #[test]
    fn the_count_ends_with_the_calendar_and_with_a_year_of_holidays() {
        // Friday 31 December 9999 is the last day there is.
        assert_eq!(add(day("9999-12-30"), 1, none), day("9999-12-31"));
        assert_eq!(add(day("9999-12-30"), 30, none), day("9999-12-31"));
        assert_eq!(add(day("9999-12-31"), 3, none), day("9999-12-31"));
        assert_eq!(add(day("9999-12-01"), 255, |_| true), day("9999-12-01"));
    }
}
