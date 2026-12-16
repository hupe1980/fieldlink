//! A job type's appointment policy, and whether an agreement or a written announcement
//! fits it on a given day.
//!
//! ```
//! use fieldlink_core::Date;
//! use fieldlink_core::appointment::{Policy, Precision, Unfit, check_announcement};
//!
//! let today = Date::parse("2027-01-04").unwrap();
//! let policy = Policy::Notice { lead_days: 14 };
//! let late = Date::parse("2027-01-17").unwrap();
//! let other = Date::parse("2027-01-20").unwrap();
//! let unfit = check_announcement(policy, Precision::Half, today, late, other);
//! assert_eq!(unfit, vec![Unfit::TooEarly { earliest: Date::parse("2027-01-18").unwrap() }]);
//! ```

use serde::Serialize;

use crate::date::Date;
use crate::ids::RuleId;

/// The fewest calendar days between a written announcement and the announced day:
/// „mindestens zwei Wochen" (`MsbG` § 38 S. 3, `DE-MsbG-38`).
pub const MIN_LEAD_DAYS: u16 = 14;
/// The most a catalogue may ask for.
pub const MAX_LEAD_DAYS: u16 = 90;
/// The rule a written announcement follows.
pub const NOTICE_RULE: &str = "DE-MsbG-38";

/// How a job type's appointment comes about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum Policy {
    /// Deadline-only work: no appointment with the household.
    None,
    /// The firm agrees day and slot with the household; `window` requires a clock window.
    Agreed {
        /// Only a window with two clock times is an agreement.
        window: bool,
    },
    /// The Auftraggeber agrees the appointment with its customer and states it; the firm
    /// staffs it and never moves it.
    Client {
        /// Only a window with two clock times is an appointment.
        window: bool,
    },
    /// As `Agreed`, and the gMSB may also announce the day in writing.
    Notice {
        /// The calendar days the announcement runs ahead, at least [`MIN_LEAD_DAYS`].
        lead_days: u16,
    },
}

impl Policy {
    /// The catalogue's word for it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Agreed { .. } => "agreed",
            Self::Notice { .. } => "notice",
            Self::Client { .. } => "client",
        }
    }

    /// Whether an agreement must be a clock window.
    pub const fn window(self) -> bool {
        matches!(
            self,
            Self::Agreed { window: true } | Self::Client { window: true }
        )
    }

    /// The lead time of a written announcement, where the policy allows one.
    pub const fn lead_days(self) -> Option<u16> {
        match self {
            Self::Notice { lead_days } => Some(lead_days),
            _ => None,
        }
    }
}

/// A job type's policy and the paragraph it follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppointmentPolicy {
    /// How the appointment comes about.
    #[serde(flatten)]
    pub policy: Policy,
    /// The paragraph the policy follows, where the catalogue names one.
    pub rule: Option<RuleId>,
}

/// How precisely a slot is stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// The whole day.
    Day,
    /// A morning or an afternoon.
    Half,
    /// Two clock times.
    Window,
}

/// Why an agreement or an announcement does not fit the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// The work needs no appointment.
    NoAppointment,
    /// Only a clock window is an agreement for this work.
    WindowRequired,
    /// The work is agreed with the household, never announced.
    NoNotice,
    /// The announced day lies before the first an announcement made today may name.
    TooEarly {
        /// The first permitted day.
        earliest: Date,
    },
    /// The Ersatztermin lies before that day.
    AlternativeTooEarly {
        /// The first permitted day.
        earliest: Date,
    },
    /// The Ersatztermin is the announced day.
    AlternativeSameDay,
    /// The Auftraggeber owns the appointment: the firm cannot state one.
    ClientOwned,
    /// The Auftraggeber stated an appointment for work whose appointment is not its own.
    NotClientOwned,
    /// The stated day lies before today.
    Past,
}

impl Unfit {
    /// The stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoAppointment => "no-appointment",
            Self::WindowRequired => "window-required",
            Self::NoNotice => "no-notice",
            Self::TooEarly { .. } | Self::AlternativeTooEarly { .. } => "too-early",
            Self::AlternativeSameDay => "same-day",
            Self::ClientOwned => "client-owned",
            Self::NotClientOwned => "not-client-owned",
            Self::Past => "past",
        }
    }

    /// The German sentence, to the firm's office.
    pub fn sentence(self) -> String {
        match self {
            Self::NoAppointment => {
                "Für diese Arbeit wird kein Termin vereinbart; es gilt nur die Frist.".to_owned()
            }
            Self::WindowRequired => "Für diese Arbeit braucht der Termin ein Zeitfenster mit \
                                     zwei Uhrzeiten, keinen halben oder ganzen Tag."
                .to_owned(),
            Self::NoNotice => "Diese Arbeit wird mit dem Haushalt vereinbart, nicht \
                               schriftlich angekündigt."
                .to_owned(),
            Self::TooEarly { earliest } => format!(
                "Eine Ankündigung von heute kann frühestens den {} nennen: sie muss mindestens \
                 zwei Wochen vorher beim Haushalt sein (MsbG § 38).",
                earliest.german()
            ),
            Self::AlternativeTooEarly { earliest } => format!(
                "Auch der Ersatztermin wird angekündigt und kann frühestens am {} liegen.",
                earliest.german()
            ),
            Self::AlternativeSameDay => {
                "Der Ersatztermin muss ein anderer Tag sein als der angekündigte.".to_owned()
            }
            Self::ClientOwned => "Den Termin für diese Arbeit vereinbart der Auftraggeber mit \
                                  seinem Kunden; ihr teilt nur jemanden für diesen Tag ein."
                .to_owned(),
            Self::NotClientOwned => "Den Termin für diese Arbeit vereinbart die Firma, nicht \
                                     der Auftraggeber."
                .to_owned(),
            Self::Past => "Der Tag liegt in der Vergangenheit.".to_owned(),
        }
    }
}

/// The first day an announcement made on `today` may name.
pub fn earliest_announced(today: Date, lead_days: u16) -> Option<Date> {
    today.plus_days(lead_days)
}

/// Whether the firm may agree a slot of `precision` with the household.
pub fn check_agreement(policy: Policy, precision: Precision) -> Result<(), Unfit> {
    match policy {
        Policy::None => Err(Unfit::NoAppointment),
        Policy::Agreed { window: true } if precision != Precision::Window => {
            Err(Unfit::WindowRequired)
        }
        Policy::Agreed { .. } | Policy::Notice { .. } => Ok(()),
        Policy::Client { .. } => Err(Unfit::ClientOwned),
    }
}

/// Every reason the Auftraggeber may not state `day` with a slot of `precision` on
/// `today`; empty when it may.
pub fn check_statement(policy: Policy, precision: Precision, today: Date, day: Date) -> Vec<Unfit> {
    let Policy::Client { window } = policy else {
        return vec![Unfit::NotClientOwned];
    };
    let mut unfit = Vec::new();
    if window && precision != Precision::Window {
        unfit.push(Unfit::WindowRequired);
    }
    if day < today {
        unfit.push(Unfit::Past);
    }
    unfit
}

/// What a statement of a client-owned appointment does against the stored one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionStep {
    /// It is newer: it replaces the appointment.
    Apply,
    /// It is the stored one again: nothing changes.
    Repeat,
    /// It is older, or the same number with other content.
    Stale {
        /// The revision that stands.
        current: u32,
    },
}

/// Orders a statement of `revision` after the stored one, if any; `same` says whether
/// its content equals the stored appointment.
pub const fn revision_step(stored: Option<u32>, revision: u32, same: bool) -> RevisionStep {
    match stored {
        None => RevisionStep::Apply,
        Some(current) if revision > current => RevisionStep::Apply,
        Some(current) if revision == current && same => RevisionStep::Repeat,
        Some(current) => RevisionStep::Stale { current },
    }
}

/// Every reason the firm may not announce `day` with the Ersatztermin `alternative` on
/// `today`; empty when it may.
pub fn check_announcement(
    policy: Policy,
    precision: Precision,
    today: Date,
    day: Date,
    alternative: Date,
) -> Vec<Unfit> {
    let lead_days = match policy {
        Policy::None => return vec![Unfit::NoAppointment],
        Policy::Agreed { .. } => {
            let mut unfit = vec![Unfit::NoNotice];
            unfit.extend(check_agreement(policy, precision).err());
            return unfit;
        }
        Policy::Notice { lead_days } => lead_days,
        Policy::Client { .. } => return vec![Unfit::ClientOwned],
    };
    let mut unfit = Vec::new();
    // Past the calendar's end nothing is early: the day itself was refused as no day.
    if let Some(earliest) = earliest_announced(today, lead_days) {
        if day < earliest {
            unfit.push(Unfit::TooEarly { earliest });
        }
        if alternative < earliest {
            unfit.push(Unfit::AlternativeTooEarly { earliest });
        }
    }
    if alternative == day {
        unfit.push(Unfit::AlternativeSameDay);
    }
    unfit
}

/// The last day the household can take the Ersatztermin of a day announced for `day`.
pub fn take_until(day: Date) -> Option<Date> {
    day.previous()
}

/// Whether the Ersatztermin of a day announced for `day` can be taken on `today`.
pub fn takeable(today: Date, day: Date) -> bool {
    today < day
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_owned_appointment_is_the_clients_alone() {
        let client = Policy::Client { window: true };
        let today = d("2027-01-04");
        assert_eq!(
            check_agreement(client, Precision::Window),
            Err(Unfit::ClientOwned)
        );
        assert_eq!(
            check_announcement(
                client,
                Precision::Window,
                today,
                d("2027-02-01"),
                d("2027-02-02")
            ),
            vec![Unfit::ClientOwned]
        );
        assert!(check_statement(client, Precision::Window, today, today).is_empty());
        assert_eq!(
            check_statement(client, Precision::Half, today, d("2027-01-03")),
            vec![Unfit::WindowRequired, Unfit::Past]
        );
        assert_eq!(
            check_statement(
                Policy::Agreed { window: false },
                Precision::Day,
                today,
                today
            ),
            vec![Unfit::NotClientOwned]
        );
        assert!(
            check_statement(
                Policy::Client { window: false },
                Precision::Day,
                today,
                today
            )
            .is_empty()
        );
    }

    #[test]
    fn only_a_newer_revision_applies() {
        assert_eq!(revision_step(None, 1, false), RevisionStep::Apply);
        assert_eq!(revision_step(Some(2), 3, false), RevisionStep::Apply);
        assert_eq!(revision_step(Some(2), 2, true), RevisionStep::Repeat);
        assert_eq!(
            revision_step(Some(2), 2, false),
            RevisionStep::Stale { current: 2 }
        );
        assert_eq!(
            revision_step(Some(2), 1, true),
            RevisionStep::Stale { current: 2 }
        );
    }

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    const NOTICE: Policy = Policy::Notice { lead_days: 14 };

    #[test]
    fn fourteen_days_is_the_first_permitted_day() {
        let today = d("2027-01-04");
        assert!(
            check_announcement(
                NOTICE,
                Precision::Half,
                today,
                d("2027-01-18"),
                d("2027-01-19")
            )
            .is_empty()
        );
        assert_eq!(
            check_announcement(
                NOTICE,
                Precision::Half,
                today,
                d("2027-01-17"),
                d("2027-01-19")
            ),
            vec![Unfit::TooEarly {
                earliest: d("2027-01-18")
            }]
        );
    }

    #[test]
    fn the_alternative_needs_the_lead_and_another_day() {
        let today = d("2027-01-04");
        assert_eq!(
            check_announcement(
                NOTICE,
                Precision::Day,
                today,
                d("2027-01-20"),
                d("2027-01-10")
            ),
            vec![Unfit::AlternativeTooEarly {
                earliest: d("2027-01-18")
            }]
        );
        assert_eq!(
            check_announcement(
                NOTICE,
                Precision::Day,
                today,
                d("2027-01-20"),
                d("2027-01-20")
            ),
            vec![Unfit::AlternativeSameDay]
        );
    }

    #[test]
    fn a_longer_lead_moves_the_earliest_day() {
        let policy = Policy::Notice { lead_days: 21 };
        let unfit = check_announcement(
            policy,
            Precision::Day,
            d("2027-01-04"),
            d("2027-01-24"),
            d("2027-01-28"),
        );
        assert_eq!(
            unfit,
            vec![Unfit::TooEarly {
                earliest: d("2027-01-25")
            }]
        );
    }

    #[test]
    fn none_refuses_every_appointment() {
        assert_eq!(
            check_agreement(Policy::None, Precision::Window),
            Err(Unfit::NoAppointment)
        );
        assert_eq!(
            check_announcement(
                Policy::None,
                Precision::Day,
                d("2027-01-04"),
                d("2027-02-01"),
                d("2027-02-02")
            ),
            vec![Unfit::NoAppointment]
        );
    }

    #[test]
    fn a_window_type_takes_only_a_window() {
        let policy = Policy::Agreed { window: true };
        assert_eq!(
            check_agreement(policy, Precision::Half),
            Err(Unfit::WindowRequired)
        );
        assert_eq!(
            check_agreement(policy, Precision::Day),
            Err(Unfit::WindowRequired)
        );
        assert_eq!(check_agreement(policy, Precision::Window), Ok(()));
    }

    #[test]
    fn consent_needs_no_lead_time() {
        assert_eq!(check_agreement(NOTICE, Precision::Day), Ok(()));
        assert_eq!(
            check_agreement(Policy::Agreed { window: false }, Precision::Half),
            Ok(())
        );
    }

    #[test]
    fn an_agreed_type_is_never_announced() {
        let unfit = check_announcement(
            Policy::Agreed { window: false },
            Precision::Day,
            d("2027-01-04"),
            d("2027-02-01"),
            d("2027-02-02"),
        );
        assert_eq!(unfit, vec![Unfit::NoNotice]);
    }

    #[test]
    fn the_ersatztermin_is_takeable_until_the_day_before() {
        let day = d("2027-01-18");
        assert_eq!(take_until(day), Some(d("2027-01-17")));
        assert!(takeable(d("2027-01-17"), day));
        assert!(!takeable(day, day));
    }

    #[test]
    fn every_reason_has_a_sentence_and_names_the_day() {
        let earliest = d("2027-01-18");
        for unfit in [
            Unfit::NoAppointment,
            Unfit::WindowRequired,
            Unfit::NoNotice,
            Unfit::TooEarly { earliest },
            Unfit::AlternativeTooEarly { earliest },
            Unfit::AlternativeSameDay,
        ] {
            assert!(!unfit.sentence().is_empty(), "{}", unfit.code());
        }
        assert!(
            Unfit::TooEarly { earliest }
                .sentence()
                .contains("18.01.2027")
        );
    }
}
