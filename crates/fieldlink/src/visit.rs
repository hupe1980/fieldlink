//! How a visit ends when the work cannot be done: the outcome, its reason, who is
//! responsible, and whether the job gets another visit.

use serde::{Serialize, Serializer};

use crate::explain;
use crate::job::{Fault, FaultCode, JobState};
use crate::limits::{MAX_KEEP_NOTE_CHARS, MAX_NOTE_CHARS, exceeds_chars};

/// Implements `Serialize` as the wire value.
macro_rules! wire {
    ($type:ty) => {
        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $type {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = String::deserialize(deserializer)?;
                Self::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown value"))
            }
        }
    };
}

/// Whether an outcome needs a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoRule {
    /// The visit cannot end without one.
    Required,
    /// One may be added.
    Optional,
}

impl PhotoRule {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
        }
    }

    /// The rule of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Required, Self::Optional]
            .into_iter()
            .find(|rule| rule.as_str() == text)
    }
}

wire!(PhotoRule);

/// Why a visit ended without the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// The device could not be reached.
    NoAccess,
    /// Nobody opened.
    NobodyHome,
    /// What was found on site does not allow the work.
    Finding,
    /// The Monteur broke the visit off.
    Aborted,
}

impl Outcome {
    /// Every outcome, in the order a Monteur is offered them.
    pub const ALL: [Self; 4] = [
        Self::NoAccess,
        Self::NobodyHome,
        Self::Finding,
        Self::Aborted,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoAccess => "no-access",
            Self::NobodyHome => "nobody-home",
            Self::Finding => "finding",
            Self::Aborted => "aborted",
        }
    }

    /// The outcome of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::outcome(self)
    }

    /// Whether the outcome needs a photo.
    pub const fn photo(self) -> PhotoRule {
        match self {
            Self::NoAccess | Self::Finding => PhotoRule::Required,
            Self::NobodyHome | Self::Aborted => PhotoRule::Optional,
        }
    }

    /// Whether the outcome ends the job whatever attempts are left: another visit
    /// by the same firm does not cure what was found.
    pub const fn ends_job(self) -> bool {
        matches!(self, Self::Finding)
    }

    /// The reasons of the outcome; one of them is stated unless there is none.
    pub const fn reasons(self) -> &'static [OutcomeReason] {
        match self {
            Self::NoAccess => &[
                OutcomeReason::RoomLocked,
                OutcomeReason::MeterBlocked,
                OutcomeReason::AccessRefused,
            ],
            Self::NobodyHome => &[],
            Self::Finding => &[
                OutcomeReason::CabinetNotCompliant,
                OutcomeReason::InstallationDamaged,
                OutcomeReason::WrongDevice,
                OutcomeReason::Unsafe,
            ],
            Self::Aborted => &[OutcomeReason::MaterialMissing, OutcomeReason::Other],
        }
    }

    /// Who is responsible when the outcome has no reasons.
    pub const fn party(self) -> Option<Party> {
        match self {
            // Nobody was told a day, so nobody failed to be there.
            Self::NobodyHome => Some(Party::Nobody),
            Self::NoAccess | Self::Finding | Self::Aborted => None,
        }
    }
}

wire!(Outcome);

/// The reason of an outcome. Each belongs to exactly one outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OutcomeReason {
    /// The meter room is locked.
    RoomLocked,
    /// The meter is blocked or built in.
    MeterBlocked,
    /// Access was refused.
    AccessRefused,
    /// The meter cabinet is not to standard.
    CabinetNotCompliant,
    /// The installation is damaged.
    InstallationDamaged,
    /// Another device than the job names is installed.
    WrongDevice,
    /// The work cannot be done safely.
    Unsafe,
    /// Material is missing.
    MaterialMissing,
    /// Something else, said in a note.
    Other,
}

impl OutcomeReason {
    /// Every reason, in the order of the outcomes.
    pub const ALL: [Self; 9] = [
        Self::RoomLocked,
        Self::MeterBlocked,
        Self::AccessRefused,
        Self::CabinetNotCompliant,
        Self::InstallationDamaged,
        Self::WrongDevice,
        Self::Unsafe,
        Self::MaterialMissing,
        Self::Other,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RoomLocked => "room-locked",
            Self::MeterBlocked => "meter-blocked",
            Self::AccessRefused => "access-refused",
            Self::CabinetNotCompliant => "cabinet-not-compliant",
            Self::InstallationDamaged => "installation-damaged",
            Self::WrongDevice => "wrong-device",
            Self::Unsafe => "unsafe",
            Self::MaterialMissing => "material-missing",
            Self::Other => "other",
        }
    }

    /// The reason of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::outcome_reason(self)
    }

    /// The outcome the reason belongs to.
    pub const fn outcome(self) -> Outcome {
        match self {
            Self::RoomLocked | Self::MeterBlocked | Self::AccessRefused => Outcome::NoAccess,
            Self::CabinetNotCompliant
            | Self::InstallationDamaged
            | Self::WrongDevice
            | Self::Unsafe => Outcome::Finding,
            Self::MaterialMissing | Self::Other => Outcome::Aborted,
        }
    }

    /// Who is responsible. It follows from the reason and is never chosen on site.
    pub const fn party(self) -> Party {
        match self {
            Self::RoomLocked
            | Self::MeterBlocked
            | Self::AccessRefused
            | Self::CabinetNotCompliant => Party::Customer,
            Self::InstallationDamaged | Self::Unsafe => Party::Nobody,
            Self::WrongDevice => Party::Client,
            Self::MaterialMissing | Self::Other => Party::Firm,
        }
    }

    /// Whether the reason says nothing without a note.
    pub const fn needs_note(self) -> bool {
        matches!(self, Self::Other)
    }
}

wire!(OutcomeReason);

/// Who is responsible for a failed visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Party {
    /// The customer at the site.
    Customer,
    /// The firm that does the work.
    Firm,
    /// The Auftraggeber.
    Client,
    /// Nobody.
    Nobody,
}

impl Party {
    /// Every party.
    pub const ALL: [Self; 4] = [Self::Customer, Self::Firm, Self::Client, Self::Nobody];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Customer => "customer",
            Self::Firm => "firm",
            Self::Client => "client",
            Self::Nobody => "nobody",
        }
    }

    /// The party of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|party| party.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::party(self)
    }
}

wire!(Party);

/// Why a photo is kept although it is not sharp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeepReason {
    /// The room is too dark.
    TooDark,
    /// There is no room to step back.
    NoSpace,
    /// The display reflects.
    Glare,
    /// Something else, said in a note.
    Other,
}

impl KeepReason {
    /// Every reason, in the order a Monteur is offered them.
    pub const ALL: [Self; 4] = [Self::TooDark, Self::NoSpace, Self::Glare, Self::Other];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TooDark => "too-dark",
            Self::NoSpace => "no-space",
            Self::Glare => "glare",
            Self::Other => "other",
        }
    }

    /// The reason of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::keep_reason(self)
    }

    /// Whether the reason says nothing without a note.
    pub const fn needs_note(self) -> bool {
        matches!(self, Self::Other)
    }
}

wire!(KeepReason);

/// A note that says something: `None` for an absent or blank one.
fn said(note: Option<&str>) -> Option<&str> {
    note.map(str::trim).filter(|note| !note.is_empty())
}

/// What the evidence holds for a kept photo: the reason's label, or „Anderes: …"
/// with the note.
pub fn kept_text(reason: KeepReason, note: Option<&str>) -> String {
    match (reason.needs_note(), said(note)) {
        (true, Some(note)) => format!("{}: {note}", reason.label()),
        _ => reason.label().to_owned(),
    }
}

/// Checks the reason for keeping a photo, with `field` as the pointer to it: a note
/// where the reason needs one, of at most [`MAX_KEEP_NOTE_CHARS`] characters.
pub fn check_keep(field: &str, reason: KeepReason, note: Option<&str>) -> Result<(), Fault> {
    let at = format!("{field}/note");
    match said(note) {
        None if reason.needs_note() => Err(Fault::new(
            at,
            FaultCode::Missing,
            explain::keep_note_needed(),
        )),
        Some(note) if exceeds_chars(note, MAX_KEEP_NOTE_CHARS) => Err(Fault::new(
            at,
            FaultCode::TooLong,
            explain::note_too_long(MAX_KEEP_NOTE_CHARS),
        )),
        _ => Ok(()),
    }
}

/// How a Monteur ends a visit without the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitEnd {
    /// The outcome.
    pub outcome: Outcome,
    /// Its reason.
    pub reason: Option<OutcomeReason>,
    /// What the Monteur wrote.
    pub note: Option<String>,
    /// The digest of the outcome's photo.
    pub photo: Option<String>,
}

impl VisitEnd {
    /// Reads an ending from its wire values; an outcome or a reason that does not
    /// exist is a fault on `/outcome` or `/reason`.
    pub fn read(
        outcome: &str,
        reason: Option<&str>,
        note: Option<String>,
        photo: Option<String>,
    ) -> Result<Self, Vec<Fault>> {
        let mut faults = Vec::new();
        let read_outcome = Outcome::parse(outcome);
        if read_outcome.is_none() {
            faults.push(Fault::new(
                "/outcome",
                FaultCode::NotAnOutcome,
                explain::not_an_outcome(),
            ));
        }
        let read_reason = reason.filter(|reason| !reason.is_empty()).map(|reason| {
            let read = OutcomeReason::parse(reason);
            if read.is_none() {
                faults.push(not_a_reason(read_outcome));
            }
            read
        });
        match (read_outcome, read_reason) {
            (Some(outcome), None) => Ok(Self {
                outcome,
                reason: None,
                note,
                photo,
            }),
            (Some(outcome), Some(Some(reason))) => Ok(Self {
                outcome,
                reason: Some(reason),
                note,
                photo,
            }),
            _ => Err(faults),
        }
    }
}

fn not_a_reason(outcome: Option<Outcome>) -> Fault {
    Fault::new(
        "/reason",
        FaultCode::NotAReason,
        explain::not_a_reason(outcome),
    )
}

/// Checks an ending and says who is responsible, or every fault: the reason belongs
/// to the outcome and is stated exactly when the outcome has reasons, the note has at
/// most [`MAX_NOTE_CHARS`] characters and is there when the reason needs it, and the
/// photo is there when the outcome requires it.
pub fn check_end(end: &VisitEnd) -> Result<Party, Vec<Fault>> {
    let mut faults = Vec::new();
    let reasons = end.outcome.reasons();
    let party = match end.reason {
        Some(reason) if reasons.contains(&reason) => Some(reason.party()),
        Some(_) => {
            faults.push(not_a_reason(Some(end.outcome)));
            None
        }
        None if reasons.is_empty() => end.outcome.party(),
        None => {
            faults.push(Fault::new(
                "/reason",
                FaultCode::Missing,
                explain::reason_needed(),
            ));
            None
        }
    };
    match said(end.note.as_deref()) {
        None if end.reason.is_some_and(OutcomeReason::needs_note) => faults.push(Fault::new(
            "/note",
            FaultCode::Missing,
            explain::note_needed(),
        )),
        Some(note) if exceeds_chars(note, MAX_NOTE_CHARS) => faults.push(Fault::new(
            "/note",
            FaultCode::TooLong,
            explain::note_too_long(MAX_NOTE_CHARS),
        )),
        _ => {}
    }
    let has_photo = end.photo.as_deref().is_some_and(|photo| !photo.is_empty());
    if end.outcome.photo() == PhotoRule::Required && !has_photo {
        faults.push(Fault::new(
            "/photo",
            FaultCode::Missing,
            explain::outcome_photo_needed(),
        ));
    }
    match party {
        Some(party) if faults.is_empty() => Ok(party),
        _ => Err(faults),
    }
}

/// The job's state after a visit failed with `outcome`, when `failed_before` visits
/// had failed already and the job type allows `allowed`.
pub const fn after_failure(failed_before: u8, allowed: u8, outcome: Outcome) -> JobState {
    if outcome.ends_job() || failed_before.saturating_add(1) >= allowed {
        JobState::Failed
    } else {
        JobState::Placed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(outcome: Outcome, reason: Option<OutcomeReason>) -> VisitEnd {
        VisitEnd {
            outcome,
            reason,
            note: reason
                .is_some_and(OutcomeReason::needs_note)
                .then(|| "Leiter vergessen".to_owned()),
            photo: Some("sha256:aa".to_owned()),
        }
    }

    fn codes(faults: &[Fault]) -> Vec<(String, &'static str)> {
        faults
            .iter()
            .map(|fault| (fault.field.clone(), fault.code.as_str()))
            .collect()
    }

    #[test]
    fn every_pair_of_outcome_and_reason_has_the_party_of_the_table() {
        use OutcomeReason as R;
        use Party as P;
        let table = [
            (Outcome::NoAccess, Some(R::RoomLocked), P::Customer),
            (Outcome::NoAccess, Some(R::MeterBlocked), P::Customer),
            (Outcome::NoAccess, Some(R::AccessRefused), P::Customer),
            (Outcome::NobodyHome, None, P::Nobody),
            (Outcome::Finding, Some(R::CabinetNotCompliant), P::Customer),
            (Outcome::Finding, Some(R::InstallationDamaged), P::Nobody),
            (Outcome::Finding, Some(R::WrongDevice), P::Client),
            (Outcome::Finding, Some(R::Unsafe), P::Nobody),
            (Outcome::Aborted, Some(R::MaterialMissing), P::Firm),
            (Outcome::Aborted, Some(R::Other), P::Firm),
        ];
        for (outcome, reason, party) in table {
            assert_eq!(check_end(&end(outcome, reason)), Ok(party), "{outcome:?}");
        }
        // Every other pair is refused: a reason belongs to exactly one outcome.
        for outcome in Outcome::ALL {
            for reason in OutcomeReason::ALL {
                let listed = table.contains(&(outcome, Some(reason), reason.party()));
                assert_eq!(reason.outcome() == outcome, listed);
                assert_eq!(outcome.reasons().contains(&reason), listed);
                if !listed {
                    let faults = check_end(&end(outcome, Some(reason))).unwrap_err();
                    assert_eq!(codes(&faults), [("/reason".to_owned(), "not-a-reason")]);
                }
            }
            let without = check_end(&end(outcome, None));
            if outcome.reasons().is_empty() {
                assert!(without.is_ok());
            } else {
                assert_eq!(
                    codes(&without.unwrap_err()),
                    [("/reason".to_owned(), "missing")]
                );
            }
        }
    }

    #[test]
    fn a_photo_is_required_where_the_obstacle_can_be_shown() {
        for outcome in Outcome::ALL {
            let required = matches!(outcome, Outcome::NoAccess | Outcome::Finding);
            assert_eq!(outcome.photo() == PhotoRule::Required, required);
            let mut ending = end(outcome, outcome.reasons().first().copied());
            for absent in [None, Some(String::new())] {
                ending.photo = absent;
                let result = check_end(&ending);
                if required {
                    assert_eq!(
                        codes(&result.unwrap_err()),
                        [("/photo".to_owned(), "missing")]
                    );
                } else {
                    assert!(result.is_ok());
                }
            }
        }
    }

    #[test]
    fn a_note_is_bounded_and_required_only_for_other() {
        let mut ending = end(Outcome::Aborted, Some(OutcomeReason::Other));
        for blank in [None, Some(String::new()), Some(" \n".to_owned())] {
            ending.note = blank;
            assert_eq!(
                codes(&check_end(&ending).unwrap_err()),
                [("/note".to_owned(), "missing")]
            );
        }
        ending.note = Some("ä".repeat(500));
        assert_eq!(check_end(&ending), Ok(Party::Firm));
        ending.note = Some("ä".repeat(501));
        let faults = check_end(&ending).unwrap_err();
        assert_eq!(codes(&faults), [("/note".to_owned(), "too-long")]);
        assert!(faults[0].sentence.contains("500"));

        let mut ending = end(Outcome::NobodyHome, None);
        ending.note = None;
        assert_eq!(check_end(&ending), Ok(Party::Nobody));
        ending.note = Some("x".repeat(501));
        assert!(check_end(&ending).is_err());
    }

    #[test]
    fn every_fault_of_an_ending_is_reported_at_once() {
        let ending = VisitEnd {
            outcome: Outcome::Finding,
            reason: Some(OutcomeReason::Other),
            note: None,
            photo: None,
        };
        assert_eq!(
            codes(&check_end(&ending).unwrap_err()),
            [
                ("/reason".to_owned(), "not-a-reason"),
                ("/note".to_owned(), "missing"),
                ("/photo".to_owned(), "missing"),
            ]
        );
    }

    #[test]
    fn an_ending_is_read_from_its_wire_values() {
        let read = VisitEnd::read("no-access", Some("room-locked"), None, None).unwrap();
        assert_eq!(read.outcome, Outcome::NoAccess);
        assert_eq!(read.reason, Some(OutcomeReason::RoomLocked));
        let none = VisitEnd::read("nobody-home", Some(""), None, None).unwrap();
        assert_eq!(none.reason, None);
        assert_eq!(
            codes(&VisitEnd::read("gone", Some("fog"), None, None).unwrap_err()),
            [
                ("/outcome".to_owned(), "not-an-outcome"),
                ("/reason".to_owned(), "not-a-reason"),
            ]
        );
        assert_eq!(
            codes(&VisitEnd::read("aborted", Some("fog"), None, None).unwrap_err()),
            [("/reason".to_owned(), "not-a-reason")]
        );
    }

    #[test]
    fn a_finding_ends_the_job_and_so_does_the_last_attempt() {
        for outcome in Outcome::ALL {
            assert_eq!(outcome.ends_job(), outcome == Outcome::Finding);
        }
        assert_eq!(after_failure(0, 2, Outcome::NoAccess), JobState::Placed);
        assert_eq!(after_failure(1, 2, Outcome::NoAccess), JobState::Failed);
        assert_eq!(after_failure(0, 1, Outcome::NobodyHome), JobState::Failed);
        assert_eq!(after_failure(0, 9, Outcome::Finding), JobState::Failed);
        assert_eq!(after_failure(7, 9, Outcome::Aborted), JobState::Placed);
        assert_eq!(after_failure(8, 9, Outcome::Aborted), JobState::Failed);
        assert_eq!(after_failure(255, 9, Outcome::Aborted), JobState::Failed);
    }

    #[test]
    fn a_kept_photo_states_its_reason_in_words() {
        assert_eq!(kept_text(KeepReason::TooDark, None), "Zu dunkel im Raum");
        assert_eq!(
            kept_text(KeepReason::NoSpace, Some("ignored")),
            "Kein Platz für Abstand"
        );
        assert_eq!(kept_text(KeepReason::Glare, None), "Anzeige spiegelt");
        assert_eq!(
            kept_text(KeepReason::Other, Some(" Zähler hinter Rohr ")),
            "Anderes: Zähler hinter Rohr"
        );
        assert_eq!(kept_text(KeepReason::Other, None), "Anderes");

        assert!(check_keep("/captures/p/kept", KeepReason::Glare, None).is_ok());
        let missing = check_keep("/captures/p/kept", KeepReason::Other, Some(" ")).unwrap_err();
        assert_eq!(missing.field, "/captures/p/kept/note");
        assert_eq!(missing.code.as_str(), "missing");
        assert!(check_keep("/k", KeepReason::Other, Some(&"x".repeat(200))).is_ok());
        let long = check_keep("/k", KeepReason::TooDark, Some(&"x".repeat(201))).unwrap_err();
        assert_eq!(long.code.as_str(), "too-long");
        assert!(long.sentence.contains("200"));
    }

    #[test]
    fn wire_values_and_labels_are_the_stated_ones() {
        let outcomes: Vec<_> = Outcome::ALL.map(|o| (o.as_str(), o.label())).to_vec();
        assert_eq!(
            outcomes,
            [
                ("no-access", "Kein Zugang"),
                ("nobody-home", "Niemand angetroffen"),
                ("finding", "Befund vor Ort"),
                ("aborted", "Abgebrochen"),
            ]
        );
        let parties: Vec<_> = Party::ALL.map(|p| (p.as_str(), p.label())).to_vec();
        assert_eq!(
            parties,
            [
                ("customer", "Kunde"),
                ("firm", "Firma"),
                ("client", "Auftraggeber"),
                ("nobody", "niemand"),
            ]
        );
        for outcome in Outcome::ALL {
            assert_eq!(Outcome::parse(outcome.as_str()), Some(outcome));
        }
        for reason in OutcomeReason::ALL {
            assert_eq!(OutcomeReason::parse(reason.as_str()), Some(reason));
        }
        for reason in KeepReason::ALL {
            assert_eq!(KeepReason::parse(reason.as_str()), Some(reason));
            assert_eq!(reason.needs_note(), reason == KeepReason::Other);
        }
        for party in Party::ALL {
            assert_eq!(Party::parse(party.as_str()), Some(party));
        }
        assert_eq!(Outcome::parse("done"), None);
        assert_eq!(
            serde_json::to_string(&(Outcome::NoAccess, OutcomeReason::Other, Party::Client))
                .unwrap(),
            r#"["no-access","other","client"]"#
        );
    }
}
