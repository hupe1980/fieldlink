//! Acceptance: the date at which silence accepts a submitted job, and the closed list
//! of defects an objection names (`DE-BGB-640-2`).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::date::Date;
use crate::explain;
use crate::job::{Fault, FaultCode};
use crate::limits::{MAX_OBJECTION_NOTE_CHARS, exceeds_chars};
use crate::workdays;

/// A defect an objection or a reserved acceptance names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Defect {
    /// The serial does not match.
    SerialMismatch,
    /// A reading is not plausible.
    ReadingImplausible,
    /// A photo cannot be used.
    PhotoUnusable,
    /// Calibration marks or seals are damaged.
    SealsDamaged,
    /// The installation is faulty.
    InstallationFaulty,
    /// Another defect, described in the note.
    Other,
}

impl Defect {
    /// Every defect, in the order of the list.
    pub const ALL: [Self; 6] = [
        Self::SerialMismatch,
        Self::ReadingImplausible,
        Self::PhotoUnusable,
        Self::SealsDamaged,
        Self::InstallationFaulty,
        Self::Other,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SerialMismatch => "serial-mismatch",
            Self::ReadingImplausible => "reading-implausible",
            Self::PhotoUnusable => "photo-unusable",
            Self::SealsDamaged => "seals-damaged",
            Self::InstallationFaulty => "installation-faulty",
            Self::Other => "other",
        }
    }

    /// The defect of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|defect| defect.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::defect(self)
    }

    /// Whether naming it requires a note.
    pub const fn needs_note(self) -> bool {
        matches!(self, Self::Other)
    }
}

impl fmt::Display for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Defect {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown value"))
    }
}

impl Serialize for Defect {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How a job was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    /// Its acceptance date ended without an objection.
    Lapsed,
    /// A person accepted it.
    Person,
    /// The client's system accepted it.
    System,
}

impl How {
    /// Every way.
    pub const ALL: [Self; 3] = [Self::Lapsed, Self::Person, Self::System];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lapsed => "lapsed",
            Self::Person => "person",
            Self::System => "system",
        }
    }

    /// The way of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|how| how.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::how(self)
    }
}

impl<'de> Deserialize<'de> for How {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown value"))
    }
}

impl Serialize for How {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The acceptance date of a job submitted on `submitted` (its Berlin day): that many
/// working days later, counted without the days `is_holiday` names.
pub fn accept_by(submitted: Date, working_days: u8, is_holiday: impl Fn(Date) -> bool) -> Date {
    workdays::add(submitted, working_days, is_holiday)
}

/// Whether the acceptance date has ended on `today`: from the day after it on.
pub fn lapsed(accept_by: Date, today: Date) -> bool {
    today > accept_by
}

/// The defects of an objection: at least one, each of the list and named once; `other`
/// needs a note, and a note has at most 500 characters.
pub fn check_objection(defects: &[&str], note: Option<&str>) -> Result<Vec<Defect>, Vec<Fault>> {
    let mut faults = Vec::new();
    if defects.is_empty() {
        faults.push(Fault::new(
            "/defects",
            FaultCode::Missing,
            explain::defects_missing(),
        ));
    }
    let named = check_list(defects, &mut faults);
    note_faults(&named, note, &mut faults);
    if faults.is_empty() {
        Ok(named)
    } else {
        Err(faults)
    }
}

/// The defects reserved at acceptance: as for an objection, but none is fine.
pub fn check_reserved(defects: &[&str]) -> Result<Vec<Defect>, Vec<Fault>> {
    let mut faults = Vec::new();
    let named = check_list(defects, &mut faults);
    if faults.is_empty() {
        Ok(named)
    } else {
        Err(faults)
    }
}

fn check_list(defects: &[&str], faults: &mut Vec<Fault>) -> Vec<Defect> {
    let mut named = Vec::new();
    for (index, text) in defects.iter().enumerate() {
        let field = format!("/defects/{index}");
        match Defect::parse(text) {
            None => faults.push(Fault::new(
                field,
                FaultCode::NotADefect,
                explain::not_a_defect(),
            )),
            Some(defect) if named.contains(&defect) => faults.push(Fault::new(
                field,
                FaultCode::Duplicate,
                explain::defect_twice(),
            )),
            Some(defect) => named.push(defect),
        }
    }
    named
}

fn note_faults(defects: &[Defect], note: Option<&str>, faults: &mut Vec<Fault>) {
    let note = note.filter(|note| !note.trim().is_empty());
    match note {
        None if defects.iter().any(|defect| defect.needs_note()) => faults.push(Fault::new(
            "/note",
            FaultCode::Missing,
            explain::defect_note_missing(),
        )),
        Some(note) if exceeds_chars(note, MAX_OBJECTION_NOTE_CHARS) => faults.push(Fault::new(
            "/note",
            FaultCode::TooLong,
            explain::note_too_long(MAX_OBJECTION_NOTE_CHARS),
        )),
        _ => {}
    }
}

/// The completion notice's sentence (`DE-BGB-640-2`).
pub fn notice_sentence(firm_name: &str, reference: &str, accept_by: Date) -> String {
    explain::notice(firm_name, reference, accept_by)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    /// The public holidays of Nordrhein-Westfalen around the turn of 2026.
    fn nw(date: Date) -> bool {
        [
            "2026-11-01",
            "2026-12-25",
            "2026-12-26",
            "2027-01-01",
            "2027-03-26",
            "2027-03-29",
        ]
        .into_iter()
        .any(|holiday| day(holiday) == date)
    }

    #[test]
    fn ten_working_days_in_nw_from_a_friday_before_christmas_end_on_the_fifth_of_january() {
        assert_eq!(accept_by(day("2026-12-18"), 10, nw), day("2027-01-05"));
    }

    #[test]
    fn ten_working_days_from_a_thursday_in_november_end_two_weeks_later() {
        assert_eq!(accept_by(day("2026-11-19"), 10, nw), day("2026-12-03"));
        assert_eq!(accept_by(day("2026-11-19"), 1, nw), day("2026-11-20"));
        assert_eq!(accept_by(day("2026-11-20"), 1, nw), day("2026-11-23"));
    }

    #[test]
    fn fifteen_working_days_never_reach_thirty_calendar_days() {
        let mut start = day("2026-01-01");
        while start <= day("2028-12-31") {
            let end = accept_by(start, 15, nw);
            let calendar = (end.inner() - start.inner()).whole_days();
            assert!(calendar <= 30, "{start}: {calendar}");
            start = start.next().unwrap();
        }
    }

    #[test]
    fn a_submission_lands_on_its_berlin_day_across_the_change_to_winter_time() {
        use crate::job::Timestamp;
        // Winter time began on 25.10.2026 at 03:00 summer time.
        let late = Timestamp::parse("2026-10-24T21:59:00Z").unwrap(); // 23:59 summer time
        let early = Timestamp::parse("2026-10-24T22:01:00Z").unwrap(); // 00:01 on the 25th
        assert_eq!(late.day(), day("2026-10-24"));
        assert_eq!(early.day(), day("2026-10-25"));
        let winter_late = Timestamp::parse("2026-10-25T22:59:00Z").unwrap(); // 23:59 winter
        let winter_early = Timestamp::parse("2026-10-25T23:01:00Z").unwrap(); // 00:01 on the 26th
        assert_eq!(winter_late.day(), day("2026-10-25"));
        assert_eq!(winter_early.day(), day("2026-10-26"));
        // Saturday 24.10.: the first working day after it is Monday 26.10.
        assert_eq!(accept_by(late.day(), 1, nw), day("2026-10-26"));
        assert_eq!(accept_by(winter_early.day(), 1, nw), day("2026-10-27"));
        // 23:59 on Friday 18.12.2026 in Berlin is 22:59 UTC.
        let friday = Timestamp::parse("2026-12-18T22:59:00Z").unwrap();
        assert_eq!(accept_by(friday.day(), 10, nw), day("2027-01-05"));
        let saturday = Timestamp::parse("2026-12-18T23:01:00Z").unwrap();
        assert_eq!(saturday.day(), day("2026-12-19"));
    }

    #[test]
    fn the_date_lapses_the_day_after_it_not_on_it() {
        let by = day("2026-12-03");
        assert!(!lapsed(by, day("2026-12-02")));
        assert!(!lapsed(by, by));
        assert!(lapsed(by, day("2026-12-04")));
    }

    #[test]
    fn an_objection_names_at_least_one_defect_of_the_list() {
        let faults = check_objection(&[], None).unwrap_err();
        assert_eq!(faults.len(), 1);
        assert_eq!(
            (faults[0].field.as_str(), faults[0].code.as_str()),
            ("/defects", "missing")
        );
        assert_eq!(faults[0].sentence, "Bitte mindestens einen Mangel nennen.");

        let faults = check_objection(&["serial-mismatch", "dented"], None).unwrap_err();
        assert_eq!(
            (faults[0].field.as_str(), faults[0].code.as_str()),
            ("/defects/1", "not-a-defect")
        );
        assert!(faults[0].sentence.contains("serial-mismatch"));

        let faults = check_objection(&["photo-unusable", "photo-unusable"], None).unwrap_err();
        assert_eq!(
            (faults[0].field.as_str(), faults[0].code.as_str()),
            ("/defects/1", "duplicate")
        );

        let faults = check_objection(&["other"], None).unwrap_err();
        assert_eq!(
            (faults[0].field.as_str(), faults[0].code.as_str()),
            ("/note", "missing")
        );
        assert_eq!(faults[0].sentence, "Bitte den Mangel kurz beschreiben.");
        assert!(check_objection(&["other"], Some("  ")).is_err());

        let long = "x".repeat(501);
        let faults = check_objection(&["seals-damaged"], Some(&long)).unwrap_err();
        assert_eq!(
            (faults[0].field.as_str(), faults[0].code.as_str()),
            ("/note", "too-long")
        );
        assert_eq!(faults[0].sentence, "Die Notiz hat höchstens 500 Zeichen.");

        assert_eq!(
            check_objection(&["serial-mismatch", "other"], Some(&"ä".repeat(500))).unwrap(),
            [Defect::SerialMismatch, Defect::Other]
        );
        assert_eq!(
            check_objection(&["installation-faulty"], None).unwrap(),
            [Defect::InstallationFaulty]
        );
    }

    #[test]
    fn reserved_defects_may_be_none_but_must_be_of_the_list() {
        assert_eq!(check_reserved(&[]).unwrap(), []);
        assert_eq!(
            check_reserved(&["reading-implausible"]).unwrap(),
            [Defect::ReadingImplausible]
        );
        let faults = check_reserved(&["x"]).unwrap_err();
        assert_eq!(faults[0].code.as_str(), "not-a-defect");
    }

    #[test]
    fn defects_and_ways_have_their_labels() {
        let labels: Vec<&str> = Defect::ALL.into_iter().map(Defect::label).collect();
        assert_eq!(
            labels,
            [
                "Zählernummer stimmt nicht",
                "Zählerstand nicht plausibel",
                "Foto nicht verwertbar",
                "Eichmarken oder Plomben beschädigt",
                "Einbau fehlerhaft",
                "Anderer Mangel"
            ]
        );
        for defect in Defect::ALL {
            assert_eq!(Defect::parse(defect.as_str()), Some(defect));
        }
        let ways: Vec<&str> = How::ALL.into_iter().map(How::label).collect();
        assert_eq!(
            ways,
            [
                "Frist abgelaufen",
                "von einer Person",
                "vom System des Auftraggebers"
            ]
        );
    }

    #[test]
    fn the_notice_names_firm_reference_date_and_the_statute() {
        assert_eq!(
            notice_sentence("Elektro Meier GmbH", "PM-4712", day("2026-12-03")),
            "Elektro Meier GmbH meldet den Auftrag PM-4712 als fertiggestellt und bittet um \
             Abnahme bis zum 03.12.2026. Wird die Abnahme bis dahin nicht unter Angabe \
             mindestens eines Mangels verweigert, gilt die Leistung als abgenommen \
             (§ 640 Abs. 2 BGB)."
        );
    }
}
