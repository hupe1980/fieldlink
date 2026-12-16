//! Calendar dates: parsed from `YYYY-MM-DD`, never read from a clock.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::Month;

/// A calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Date(time::Date);

/// The text was not a day the calendar has, written `YYYY-MM-DD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDate;

impl fmt::Display for InvalidDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid date")
    }
}

impl std::error::Error for InvalidDate {}

impl Date {
    /// Parses `YYYY-MM-DD`; a day the calendar does not have is refused, not adjusted.
    pub fn parse(s: &str) -> Result<Self, InvalidDate> {
        let mut parts = s.split('-');
        let (Some(y), Some(m), Some(d), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(InvalidDate);
        };
        let digits = |part: &str, len: usize| {
            (part.len() == len && part.bytes().all(|b| b.is_ascii_digit()))
                .then(|| part.parse::<u16>().ok())
                .flatten()
        };
        let (Some(y), Some(m), Some(d)) = (digits(y, 4), digits(m, 2), digits(d, 2)) else {
            return Err(InvalidDate);
        };
        let (Ok(m), Ok(d)) = (u8::try_from(m), u8::try_from(d)) else {
            return Err(InvalidDate);
        };
        Self::from_ymd(y, m, d).ok_or(InvalidDate)
    }

    /// The day with this year, month (1–12) and day of month, if the calendar has it.
    pub fn from_ymd(year: u16, month: u8, day: u8) -> Option<Self> {
        let month = Month::try_from(month).ok()?;
        time::Date::from_calendar_date(i32::from(year), month, day)
            .ok()
            .map(Self)
    }

    /// The day after this one; none after the last day the calendar has.
    pub fn next(self) -> Option<Self> {
        self.0.next_day().filter(|day| day.year() <= 9999).map(Self)
    }

    /// The day before this one; none before the first day the calendar has.
    pub fn previous(self) -> Option<Self> {
        self.0.previous_day().and_then(Self::from_inner)
    }

    /// The day `days` calendar days later, if the calendar has it.
    pub fn plus_days(self, days: u16) -> Option<Self> {
        self.0
            .checked_add(time::Duration::days(i64::from(days)))
            .and_then(Self::from_inner)
    }

    /// Whether the day is a Saturday or a Sunday.
    pub fn is_weekend(self) -> bool {
        matches!(
            self.0.weekday(),
            time::Weekday::Saturday | time::Weekday::Sunday
        )
    }

    pub(crate) fn inner(self) -> time::Date {
        self.0
    }

    /// The day `inner` is, if its year can be written with four digits.
    pub(crate) fn from_inner(inner: time::Date) -> Option<Self> {
        (0..=9999).contains(&inner.year()).then_some(Self(inner))
    }

    /// `YYYY-MM-DD`.
    pub fn iso(self) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            self.0.year(),
            u8::from(self.0.month()),
            self.0.day()
        )
    }

    /// `TT.MM.JJJJ`, as German text writes a date.
    pub fn german(self) -> String {
        format!(
            "{:02}.{:02}.{:04}",
            self.0.day(),
            u8::from(self.0.month()),
            self.0.year()
        )
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.iso())
    }
}

impl TryFrom<String> for Date {
    type Error = InvalidDate;

    fn try_from(s: String) -> Result<Self, InvalidDate> {
        Self::parse(&s)
    }
}

impl From<Date> for String {
    fn from(date: Date) -> Self {
        date.iso()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_both_forms() {
        let d = Date::parse("2026-12-31").unwrap();
        assert_eq!(d.iso(), "2026-12-31");
        assert_eq!(d.german(), "31.12.2026");
        assert_eq!(Date::parse("0999-01-05").unwrap().german(), "05.01.0999");
    }

    #[test]
    fn a_day_the_calendar_lacks_is_refused() {
        for bad in [
            "2027-02-30",
            "2027-02-29",
            "2027-13-01",
            "2027-00-10",
            "2027-01-00",
            "27-01-12",
            "2027-1-12",
            "2027-01-12T00:00",
            "+2027-01-12",
            "2027-01-12-01",
            "12.01.2027",
            "",
            "２０２７-01-12",
        ] {
            assert!(Date::parse(bad).is_err(), "{bad}");
        }
        assert!(Date::parse("2028-02-29").is_ok());
    }

    #[test]
    fn the_next_day_crosses_months_and_years_and_ends_with_the_calendar() {
        let next = |s: &str| Date::parse(s).unwrap().next().map(Date::iso);
        assert_eq!(next("2026-12-31").as_deref(), Some("2027-01-01"));
        assert_eq!(next("2028-02-28").as_deref(), Some("2028-02-29"));
        assert_eq!(next("9999-12-31"), None);
        assert!(Date::parse("2026-11-21").unwrap().is_weekend());
        assert!(Date::parse("2026-11-22").unwrap().is_weekend());
        assert!(!Date::parse("2026-11-23").unwrap().is_weekend());
    }

    #[test]
    fn dates_order_by_calendar_and_are_iso_strings_on_the_wire() {
        assert!(Date::parse("2026-12-31").unwrap() < Date::parse("2027-01-01").unwrap());
        let d: Date = serde_json::from_str("\"2027-01-12\"").unwrap();
        assert_eq!(serde_json::to_string(&d).unwrap(), "\"2027-01-12\"");
        assert!(serde_json::from_str::<Date>("\"2027-02-30\"").is_err());
    }
}
