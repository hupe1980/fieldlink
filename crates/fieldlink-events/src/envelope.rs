//! fieldlink's events as CloudEvents 1.0, built and opened on [`cloudevents_kit`].
//!
//! [`build`] takes every attribute a fieldlink receiver relies on as a
//! field of [`Attributes`], so none can be left out: `partitionkey`, `correlationid`
//! and the actor (`authtype`, `authid`). The type gives `dataschema`,
//! `dataclassification`, and for personal data `dataregulation` and `datacategory`.
//!
//! ```
//! use fieldlink_events::envelope::{Actor, Attributes, build, open_as};
//! use fieldlink_events::{JOB_PLACED, JOB_CREATED};
//! use time::macros::datetime;
//!
//! let event = build(
//!     &JOB_PLACED,
//!     &Attributes {
//!         id: "0193a1b2-7c3d-7e4f-8a9b-0c1d2e3f4a5b",
//!         source: "urn:fieldlink:fieldlinkd:tenant:stadtwerke",
//!         time: datetime!(2026-12-07 09:30 UTC),
//!         subject: "PM-4711",
//!         partitionkey: "PM-4711",
//!         correlationid: "0193a1b2-7c3d-7e4f-8a9b-000000000001",
//!         causationid: None,
//!         sequence: Some("0000000002"),
//!         actor: Actor { authtype: "system", authid: None },
//!     },
//!     Some(&serde_json::json!({ "client_reference": "PM-4711" })),
//! )?;
//! assert_eq!(event.extension("dataregulation").and_then(|v| v.as_str()), Some("GDPR"));
//! assert!(open_as(&event, JOB_PLACED).is_ok());
//! assert!(open_as(&event, JOB_CREATED).is_err());
//! # Ok::<(), cloudevents_kit::Refusal>(())
//! ```
//!
//! Opening checks shape, never origin: who sent an event is the transport's to prove
//! (a signed webhook, an authenticated request).

use core::fmt;

pub use cloudevents_kit;
use cloudevents_kit::{Data, Event, Refusal};
use time::OffsetDateTime;

use crate::{Classification, EventType, GDPR, PersonalData};

/// What an envelope takes from its type. [`EventType`] is one; a store that keeps
/// what it sent can be another, so an old event keeps the schema it went out with.
pub trait Kind {
    /// The CloudEvents `type`.
    fn name(&self) -> &str;
    /// The `dataschema`.
    fn dataschema(&self) -> &str;
    /// The `dataclassification`.
    fn classification(&self) -> Classification;
    /// The `datacategory` of personal data.
    fn personal_data(&self) -> Option<PersonalData>;
}

impl Kind for EventType {
    fn name(&self) -> &str {
        self.as_str()
    }
    fn dataschema(&self) -> &str {
        EventType::dataschema(*self)
    }
    fn classification(&self) -> Classification {
        EventType::classification(*self)
    }
    fn personal_data(&self) -> Option<PersonalData> {
        EventType::personal_data(*self)
    }
}

/// The content type of every event's `data`.
pub const DATA_CONTENT_TYPE: &str = "application/json";

/// Who caused an event: the CloudEvents Auth Context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor<'a> {
    /// `user`, `app_user`, `service_account` or `system`.
    pub authtype: &'a str,
    /// An id, never a name: `operator:<id>`, `firm:<id>`, a machine's subject.
    pub authid: Option<&'a str>,
}

/// The attributes of one event besides its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attributes<'a> {
    /// Unique per `source`, at most 256 characters.
    pub id: &'a str,
    /// The deployment and tenant.
    pub source: &'a str,
    /// When it happened; written in UTC.
    pub time: OffsetDateTime,
    /// The aggregate: a job's reference, a package, a statement.
    pub subject: &'a str,
    /// The ordering key, normally the subject.
    pub partitionkey: &'a str,
    /// One id for every event one command caused.
    pub correlationid: &'a str,
    /// The received event that caused it.
    pub causationid: Option<&'a str>,
    /// The position among the aggregate's events, zero-padded so string order is count order.
    pub sequence: Option<&'a str>,
    /// Who acted.
    pub actor: Actor<'a>,
}

/// An event of `kind`, with `data` as JSON or without data.
pub fn build(
    kind: &impl Kind,
    attributes: &Attributes<'_>,
    data: Option<&serde_json::Value>,
) -> Result<Event, Refusal> {
    let mut builder = Event::builder(attributes.id, attributes.source, kind.name())
        .time(attributes.time)
        .subject(attributes.subject)
        .dataschema(kind.dataschema())
        .partitionkey(attributes.partitionkey)
        .dataclassification(kind.classification().as_str())
        .correlationid(attributes.correlationid)
        .authtype(attributes.actor.authtype);
    if let Some(category) = kind.personal_data() {
        builder = builder
            .dataregulation(&[GDPR])
            .datacategory(category.as_str());
    }
    if let Some(causation) = attributes.causationid {
        builder = builder.causationid(causation);
    }
    if let Some(sequence) = attributes.sequence {
        builder = builder.sequence(sequence);
    }
    if let Some(authid) = attributes.actor.authid {
        builder = builder.authid(authid);
    }
    builder = match data {
        Some(data) => builder
            .datacontenttype(DATA_CONTENT_TYPE)
            .data(Data::json(data)?),
        None => builder.no_data(),
    };
    builder.build()
}

/// Why a received event is not one of `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mismatch {
    /// Its `type` is another.
    OtherType,
    /// Its `dataschema` is not the type's.
    OtherSchema,
    /// It has no `time`.
    NoTime,
    /// It has no `partitionkey`.
    NoPartitionKey,
    /// It has no `dataclassification`.
    Unclassified,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OtherType => "the event is of another type",
            Self::OtherSchema => "the event's dataschema is not the type's",
            Self::NoTime => "the event has no time",
            Self::NoPartitionKey => "the event has no partitionkey",
            Self::Unclassified => "the event has no dataclassification",
        })
    }
}

impl core::error::Error for Mismatch {}

/// Checks that `event` is one of `kind` with the attributes a receiver orders and
/// classifies by.
pub fn open_as(event: &Event, kind: EventType) -> Result<(), Mismatch> {
    if event.ty() != kind.as_str() {
        return Err(Mismatch::OtherType);
    }
    if event.dataschema() != Some(kind.dataschema()) {
        return Err(Mismatch::OtherSchema);
    }
    if event.time().is_none() {
        return Err(Mismatch::NoTime);
    }
    let text = |name| event.extension(name).and_then(|value| value.as_str());
    if text("partitionkey").is_none() {
        return Err(Mismatch::NoPartitionKey);
    }
    if text("dataclassification").is_none() {
        return Err(Mismatch::Unclassified);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JOB_CREATED, PACKAGE_TAKEN, TEST_PING};
    use time::macros::datetime;

    fn attributes() -> Attributes<'static> {
        Attributes {
            id: "e-1",
            source: "urn:fieldlink:fieldlinkd:tenant:t",
            time: datetime!(2026-12-07 10:00 +01:00),
            subject: "PM-1",
            partitionkey: "PM-1",
            correlationid: "c-1",
            causationid: Some("x-1"),
            sequence: None,
            actor: Actor {
                authtype: "user",
                authid: Some("operator:anna"),
            },
        }
    }

    fn json(event: &Event) -> serde_json::Value {
        serde_json::from_slice(&cloudevents_kit::json::to_vec(event)).unwrap()
    }

    #[test]
    fn every_required_attribute_is_written() {
        let event = build(&JOB_CREATED, &attributes(), Some(&serde_json::json!({}))).unwrap();
        let envelope = json(&event);
        assert_eq!(envelope["time"], "2026-12-07T09:00:00Z");
        for (name, value) in [
            ("dataschema", JOB_CREATED.dataschema()),
            ("partitionkey", "PM-1"),
            ("dataclassification", "confidential"),
            ("dataregulation", "GDPR"),
            ("datacategory", "standard"),
            ("correlationid", "c-1"),
            ("causationid", "x-1"),
            ("authtype", "user"),
            ("authid", "operator:anna"),
            ("datacontenttype", DATA_CONTENT_TYPE),
        ] {
            assert_eq!(envelope[name], value, "{name}");
        }
    }

    #[test]
    fn data_free_and_impersonal_types_carry_no_regulation() {
        let event = build(&PACKAGE_TAKEN, &attributes(), None).unwrap();
        let envelope = json(&event);
        assert!(envelope.get("dataregulation").is_none() && envelope.get("data").is_none());
        let ping = json(&build(&TEST_PING, &attributes(), None).unwrap());
        assert_eq!(ping["dataclassification"], "public");
    }

    #[test]
    fn opening_refuses_each_missing_piece() {
        let event = build(&JOB_CREATED, &attributes(), None).unwrap();
        assert_eq!(open_as(&event, JOB_CREATED), Ok(()));
        assert_eq!(open_as(&event, PACKAGE_TAKEN), Err(Mismatch::OtherType));
        let strip = |name: &str| {
            let mut envelope = json(&event);
            envelope.as_object_mut().unwrap().remove(name);
            cloudevents_kit::json::from_slice(&serde_json::to_vec(&envelope).unwrap()).unwrap()
        };
        assert_eq!(open_as(&strip("time"), JOB_CREATED), Err(Mismatch::NoTime));
        assert_eq!(
            open_as(&strip("partitionkey"), JOB_CREATED),
            Err(Mismatch::NoPartitionKey)
        );
        assert_eq!(
            open_as(&strip("dataclassification"), JOB_CREATED),
            Err(Mismatch::Unclassified)
        );
        assert_eq!(
            open_as(&strip("dataschema"), JOB_CREATED),
            Err(Mismatch::OtherSchema)
        );
    }
}
