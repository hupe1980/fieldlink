//! ISO weeks: Monday to Sunday, numbered as ISO 8601 numbers them.

use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::Weekday;

use crate::date::Date;

/// An ISO week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Week {
    year: u16,
    number: u8,
    monday: Date,
}

impl Week {
    /// The week `day` falls in.
    pub fn of(day: Date) -> Self {
        let inner = day.inner();
        let (year, number, weekday) = inner.to_iso_week_date();
        let back = time::Duration::days(i64::from(weekday.number_days_from_monday()));
        // The Monday before 0000-01-03 is not a day the calendar has; the week starts
        // at the first day there is.
        let monday = inner
            .checked_sub(back)
            .and_then(Date::from_inner)
            .unwrap_or(day);
        Self {
            // A day's ISO year lies within one of its calendar year.
            year: u16::try_from(year).unwrap_or(0),
            number,
            monday,
        }
    }

    /// The ISO year.
    pub const fn year(self) -> u16 {
        self.year
    }

    /// The week's number, 1 to 53.
    pub const fn number(self) -> u8 {
        self.number
    }

    /// The Monday.
    pub const fn from(self) -> Date {
        self.monday
    }

    /// The Sunday; the last day there is for the calendar's last week.
    pub fn to(self) -> Date {
        let mut day = self.monday;
        for _ in 0..6 {
            match day.next() {
                Some(next) => day = next,
                None => break,
            }
        }
        day
    }

    /// `2026-w50`.
    pub fn id(self) -> String {
        format!("{:04}-w{:02}", self.year, self.number)
    }

    /// Reads [`id`](Self::id); a week the calendar lacks is refused.
    pub fn parse(text: &str) -> Option<Self> {
        let (year, number) = text.split_once("-w")?;
        let digits =
            |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
        if !digits(year, 4) || !digits(number, 2) {
            return None;
        }
        let (year, number) = (year.parse::<u16>().ok()?, number.parse::<u8>().ok()?);
        let monday = time::Date::from_iso_week_date(i32::from(year), number, Weekday::Monday)
            .ok()
            .and_then(Date::from_inner)?;
        let week = Self::of(monday);
        (week.year == year && week.number == number).then_some(week)
    }

    /// `KW 50/2026`.
    pub fn label(self) -> String {
        format!("KW {}/{}", self.number, self.year)
    }

    /// The week after; none after the calendar's last week.
    pub fn next(self) -> Option<Self> {
        self.to().next().map(Self::of)
    }
}

/// `2026-w50`.
impl fmt::Display for Week {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id())
    }
}

/// `{ "id": "2026-w50", "label": "KW 50/2026", "from": "2026-12-07", "to": "2026-12-13" }`.
impl Serialize for Week {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Week", 4)?;
        s.serialize_field("id", &self.id())?;
        s.serialize_field("label", &self.label())?;
        s.serialize_field("from", &self.from())?;
        s.serialize_field("to", &self.to())?;
        s.end()
    }
}

/// Reads the object's `id`; the rest is derived.
impl<'de> Deserialize<'de> for Week {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            id: String,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::parse(&wire.id).ok_or_else(|| serde::de::Error::custom("not a week"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn weeks_at_the_turn_of_the_year_follow_iso() {
        assert_eq!(Week::of(day("2026-12-31")).id(), "2026-w53");
        assert_eq!(Week::of(day("2027-01-03")).id(), "2026-w53");
        assert_eq!(Week::of(day("2027-01-04")).id(), "2027-w01");
        assert_eq!(Week::of(day("2026-01-01")).id(), "2026-w01");
        assert_eq!(Week::of(day("2028-01-01")).id(), "2027-w52");
        let w50 = Week::of(day("2026-12-08"));
        assert_eq!(w50.id(), "2026-w50");
        assert_eq!(w50.label(), "KW 50/2026");
        assert_eq!(w50.from(), day("2026-12-07"));
        assert_eq!(w50.to(), day("2026-12-13"));
        assert_eq!(w50.next().unwrap().id(), "2026-w51");
        assert_eq!(Week::of(day("2026-12-28")).next().unwrap().id(), "2027-w01");
    }

    #[test]
    fn every_day_of_2026_to_2028_round_trips() {
        let mut d = day("2026-01-01");
        while d <= day("2028-12-31") {
            let week = Week::of(d);
            assert!(week.from() <= d && d <= week.to(), "{d}");
            assert_eq!(Week::parse(&week.id()), Some(week), "{d}");
            assert_eq!(Week::of(week.from()), week);
            assert_eq!(Week::of(week.to()), week);
            d = d.next().unwrap();
        }
    }

    #[test]
    fn an_id_the_calendar_lacks_is_refused() {
        for bad in [
            "2027-w53", "2026-w00", "2026-w54", "2026-w5", "26-w05", "2026w05", "",
        ] {
            assert_eq!(Week::parse(bad), None, "{bad}");
        }
        assert!(Week::parse("2026-w53").is_some());
    }

    #[test]
    fn a_week_travels_as_an_object() {
        let json = serde_json::to_string(&Week::of(day("2026-12-08"))).unwrap();
        assert_eq!(
            json,
            "{\"id\":\"2026-w50\",\"label\":\"KW 50/2026\",\"from\":\"2026-12-07\",\"to\":\"2026-12-13\"}"
        );
        let back: Week = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id(), "2026-w50");
    }
}
