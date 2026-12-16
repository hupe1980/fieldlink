//! A visit fact as the role contract `appointment@1`: the profile's fields, and
//! fieldlink's own detail under `extensions["de.fieldlink"]`. Only fixed labels and
//! codes enter it; a person's own words never do.

use fieldlink_core::date::Date;
use serde_json::{Map, Value, json};

/// The profile's name, as every document states it.
const PROFILE: &str = "appointment@1";
/// fieldlink's namespace in `extensions`.
const NAMESPACE: &str = "de.fieldlink";
/// The zone every `on` is a day in.
const ZONE: &str = "Europe/Berlin";

/// fieldlink's detail of a `confirmed` fact: the job, the firm, how the day came about,
/// the Ersatztermin an announcement offers (never its places) and the Auftraggeber's
/// revision of a day it stated. Never a household's wish or the stating person.
pub fn scheduled_extension(
    job_id: uuid::Uuid,
    firm: Option<&str>,
    basis: &str,
    alternative: Option<&crate::api::AlternativeSlot>,
    revision: Option<u32>,
) -> Value {
    let mut extension = json!({ "job_id": job_id, "firm": firm, "basis": basis });
    if let Some(revision) = revision {
        extension["revision"] = json!(revision);
    }
    if let Some(alternative) = alternative {
        let mut slot = Map::new();
        slot.insert("date".to_owned(), json!(alternative.on));
        if let (Some(from), Some(until)) = (&alternative.from, &alternative.until) {
            slot.insert("from".to_owned(), json!(from));
            slot.insert("until".to_owned(), json!(until));
        }
        if let Some(half) = alternative.half_day {
            slot.insert("half_day".to_owned(), json!(half.as_str()));
        }
        extension["alternative"] = Value::Object(slot);
    }
    extension
}

/// The profile's status of a visit fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The firm agreed the day with the customer.
    Confirmed,
    /// The visit was submitted.
    Completed,
    /// The visit ended with an outcome instead of the work.
    Failed,
    /// The agreed day was called off.
    Cancelled,
}

impl Status {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// The part of the day agreed: a window in local wall-clock time `HH:MM`, or a half.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    /// From, until.
    Window(String, String),
    /// `morning` or `afternoon`.
    Half(&'static str),
}

/// One visit fact.
#[derive(Debug, Clone)]
pub struct Appointment<'a> {
    /// The client's reference of the job.
    pub reference: &'a str,
    /// The visit's id, or the job's where no visit exists.
    pub id: String,
    /// What happened.
    pub status: Status,
    /// The day in Europe/Berlin.
    pub on: Date,
    /// The agreed part of the day: on `confirmed`, and repeated on `cancelled`.
    pub slot: Option<Slot>,
    /// The firm's name, where a firm has the job.
    pub performer: Option<&'a str>,
    /// A fixed German label: why it failed or was called off.
    pub reason: Option<String>,
    /// Whose side a failed visit fell on: `customer`, `firm`, `client`, `nobody`;
    /// left out on every other status.
    pub responsible: Option<&'static str>,
    /// fieldlink's own detail.
    pub extension: Value,
}

impl Appointment<'_> {
    /// The `appointment@1` document.
    pub fn document(&self) -> Value {
        let mut data = Map::new();
        data.insert("profile".to_owned(), json!(PROFILE));
        data.insert("client_reference".to_owned(), json!(self.reference));
        data.insert("appointment".to_owned(), json!({ "id": self.id }));
        data.insert("status".to_owned(), json!(self.status.as_str()));
        data.insert(
            "on".to_owned(),
            json!({ "date": self.on.iso(), "zone": ZONE }),
        );
        // The profile allows a slot on an agreed appointment and on its call-off.
        match self
            .slot
            .as_ref()
            .filter(|_| matches!(self.status, Status::Confirmed | Status::Cancelled))
        {
            Some(Slot::Window(from, until)) => {
                data.insert("from".to_owned(), json!(from));
                data.insert("until".to_owned(), json!(until));
            }
            Some(Slot::Half(half)) => {
                data.insert("half_day".to_owned(), json!(half));
            }
            None => {}
        }
        if let Some(performer) = self.performer {
            data.insert("performer".to_owned(), json!(performer));
        }
        if self.status != Status::Confirmed
            && let Some(reason) = &self.reason
        {
            data.insert("reason".to_owned(), json!(reason));
        }
        // The profile weighs blame on a failed visit only.
        if self.status == Status::Failed
            && let Some(responsible) = self.responsible
        {
            data.insert("responsible".to_owned(), json!(responsible));
        }
        data.insert(
            "extensions".to_owned(),
            json!({ NAMESPACE: self.extension }),
        );
        Value::Object(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed() -> Appointment<'static> {
        Appointment {
            reference: "PM-4711",
            id: "v-1".to_owned(),
            status: Status::Failed,
            on: Date::parse("2026-11-04").unwrap(),
            slot: Some(Slot::Window("08:00".to_owned(), "10:00".to_owned())),
            performer: Some("Elektro Meier GmbH"),
            reason: Some("Niemand angetroffen".to_owned()),
            responsible: Some("customer"),
            extension: json!({ "attempt": 1 }),
        }
    }

    #[test]
    fn a_failed_visit_has_no_slot_and_a_confirmed_one_no_reason() {
        let document = failed().document();
        assert_eq!(
            document,
            json!({
                "profile": "appointment@1",
                "client_reference": "PM-4711",
                "appointment": { "id": "v-1" },
                "status": "failed",
                "on": { "date": "2026-11-04", "zone": "Europe/Berlin" },
                "performer": "Elektro Meier GmbH",
                "reason": "Niemand angetroffen",
                "responsible": "customer",
                "extensions": { "de.fieldlink": { "attempt": 1 } },
            })
        );
        let confirmed = Appointment {
            status: Status::Confirmed,
            ..failed()
        }
        .document();
        assert_eq!(confirmed["from"], "08:00");
        assert_eq!(confirmed["until"], "10:00");
        assert!(confirmed.get("reason").is_none() && confirmed.get("responsible").is_none());
        let half = Appointment {
            status: Status::Confirmed,
            slot: Some(Slot::Half("morning")),
            ..failed()
        }
        .document();
        assert_eq!(half["half_day"], "morning");
        assert!(half.get("from").is_none() && half.get("until").is_none());
    }

    #[test]
    fn a_call_off_repeats_the_agreed_slot_and_blames_nobody() {
        let called_off = Appointment {
            status: Status::Cancelled,
            slot: Some(Slot::Half("afternoon")),
            reason: Some("Vom Auftraggeber storniert".to_owned()),
            ..failed()
        }
        .document();
        assert_eq!(called_off["status"], "cancelled");
        assert_eq!(called_off["half_day"], "afternoon");
        assert_eq!(called_off["reason"], "Vom Auftraggeber storniert");
        // The profile refuses `responsible` and `disputed` on `cancelled`.
        assert!(called_off.get("responsible").is_none());
        assert!(called_off.get("disputed").is_none());
    }
}
