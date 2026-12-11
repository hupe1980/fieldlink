//! Events: the table they are appended to in the transaction of the change they
//! record, and the `CloudEvents` 1.0 envelope they are read back in. Their types are
//! `fieldlink-events`'; a daemon declares the ones whose data is a role contract.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use cloudevents_kit::Event;
use fieldlink_events::envelope::{self, Actor, Attributes, Kind};
use fieldlink_events::{Classification, EventType, PersonalData};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row as _};

use crate::auth::Actor as Principal;
use crate::problem::Problem;
use time::OffsetDateTime;
use uuid::Uuid;

pub use fieldlink_events::SCHEMA_BASE;

/// The URI of fieldlink's own schema of a type: its data, or its `de.fieldlink`
/// extension when the data is a role contract.
pub fn own_schema(kind: &str) -> String {
    format!("{SCHEMA_BASE}{kind}.json")
}

/// The `source` of every event a service emits for a tenant:
/// `urn:fieldlink:<service>:tenant:<tenant>`.
pub fn source(service: &str, tenant: &str) -> String {
    format!("urn:fieldlink:{service}:tenant:{tenant}")
}

/// What caused a change: who, the chain it belongs to, and the event it answers.
/// Every append and every history row takes one, so none goes unattributed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The chain: one id for every event one command caused.
    pub correlation: Uuid,
    /// The `id` of the received event that caused it.
    pub causation: Option<String>,
    /// Who acted.
    pub actor: Principal,
}

impl Command {
    /// A command of `actor`, the start of a chain.
    pub fn new(actor: Principal) -> Self {
        Self {
            correlation: Uuid::now_v7(),
            causation: None,
            actor,
        }
    }

    /// A command of the service's own clock.
    pub fn pass() -> Self {
        Self::new(Principal::Pass)
    }

    /// The same command, caused by the received event `id`.
    #[must_use]
    pub fn caused_by(mut self, id: &str) -> Self {
        self.causation = Some(id.to_owned());
        self
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Command {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        Principal::from_request_parts(parts, state)
            .await
            .map(Self::new)
    }
}

/// An event to append.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    /// The job the event is about, if it is about one; such events are counted per job.
    pub job_id: Option<Uuid>,
    /// The type.
    pub kind: EventType,
    /// The subject.
    pub subject: String,
    /// The data.
    pub data: Value,
}

/// A stored event.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    /// The id, a UUID v7.
    pub id: Uuid,
    /// The position among all events.
    pub seq: i64,
    /// The source.
    pub source: String,
    /// The type.
    pub kind: String,
    /// The schema `data` followed when it was appended.
    pub dataschema: String,
    /// Its `dataclassification`.
    pub classification: Classification,
    /// Its `datacategory`, for a household's data.
    pub personal: Option<PersonalData>,
    /// The subject.
    pub subject: String,
    /// When it happened.
    pub time: OffsetDateTime,
    /// The chain it belongs to.
    pub correlation: Uuid,
    /// The received event that caused it.
    pub causation: Option<String>,
    /// `CloudEvents` `authtype`.
    pub authtype: String,
    /// `CloudEvents` `authid`.
    pub authid: Option<String>,
    /// The job, for a job event.
    pub job_id: Option<Uuid>,
    /// The position among the job's events, from 1.
    pub job_seq: Option<i64>,
    /// The data.
    pub data: Value,
}

impl Kind for StoredEvent {
    fn name(&self) -> &str {
        &self.kind
    }
    fn dataschema(&self) -> &str {
        &self.dataschema
    }
    fn classification(&self) -> Classification {
        self.classification
    }
    fn personal_data(&self) -> Option<PersonalData> {
        self.personal
    }
}

impl StoredEvent {
    /// The event as a `CloudEvent`, with its data or without. The time is the stored
    /// one, which came from the service's clock; schema and classification are what
    /// the event was appended with; the attribution is the command's.
    ///
    /// # Panics
    /// Never for an event [`append`] stored: it builds every envelope before it writes.
    pub fn cloudevent(&self, with_data: bool) -> Event {
        self.built(with_data)
            .expect("append stores only an event whose envelope builds")
    }

    fn built(&self, with_data: bool) -> Result<Event, cloudevents_kit::Refusal> {
        let id = self.id.to_string();
        let correlation = self.correlation.to_string();
        // Zero-padded, so that the string order is the count's order.
        let sequence = self.job_seq.map(|sequence| format!("{sequence:010}"));
        let attributes = Attributes {
            id: &id,
            source: &self.source,
            time: self.time,
            subject: &self.subject,
            // Every subject names the aggregate: a job's reference, a package, a statement.
            partitionkey: &self.subject,
            correlationid: &correlation,
            causationid: self.causation.as_deref(),
            sequence: sequence.as_deref(),
            actor: Actor {
                authtype: &self.authtype,
                authid: self.authid.as_deref(),
            },
        };
        envelope::build(self, &attributes, with_data.then_some(&self.data))
    }

    /// The event as `CloudEvents` 1.0 structured-mode JSON.
    ///
    /// # Panics
    /// As [`Self::cloudevent`].
    pub fn envelope(&self) -> Value {
        serde_json::from_slice(&cloudevents_kit::json::to_vec(&self.cloudevent(true)))
            .expect("the kit writes JSON")
    }
}

/// The advisory lock of every transaction that appends.
const APPEND_LOCK: i64 = 0x6669_656c_6465_0001;

/// Takes this transaction's turn at appending. A caller that reads what another
/// append may change takes it before the read; locks of jobs and packages come first.
pub async fn lock(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(APPEND_LOCK)
        .execute(conn)
        .await
        .map(|_| ())
}

/// Appends `events` in their order, at `at`. The caller holds the rows the events
/// are about, so the count per job has no gap and no double. An event about a job
/// gets its subject, the client's reference, as `data.client_reference`; its type's
/// schema and classification are stored with it.
///
/// Appending transactions take turns from here to their end: a position is handed
/// out at the insert, and a reader who has passed it would never see an event that
/// is committed later with a lower one.
pub async fn append(
    conn: &mut PgConnection,
    source: &str,
    at: OffsetDateTime,
    by: &Command,
    events: &[NewEvent],
) -> Result<(), sqlx::Error> {
    if events.is_empty() {
        return Ok(());
    }
    let data: Vec<Value> = events.iter().map(with_reference).collect();
    let ids: Vec<Uuid> = events.iter().map(|_| Uuid::now_v7()).collect();
    // A subject is the client's reference: an envelope the kit refuses fails the
    // command here, never a reader or a delivery later.
    for ((event, data), id) in events.iter().zip(&data).zip(&ids) {
        let probe = StoredEvent {
            id: *id,
            seq: 0,
            source: source.to_owned(),
            kind: event.kind.as_str().to_owned(),
            dataschema: event.kind.dataschema().to_owned(),
            classification: event.kind.classification(),
            personal: event.kind.personal_data(),
            subject: event.subject.clone(),
            time: at,
            job_id: event.job_id,
            job_seq: event.job_id.map(|_| 1),
            data: data.clone(),
            correlation: by.correlation,
            causation: by.causation.clone(),
            authtype: by.actor.authtype().to_owned(),
            authid: by.actor.authid(),
        };
        probe
            .built(true)
            .map_err(|refusal| sqlx::Error::Encode(Box::new(refusal)))?;
    }
    lock(conn).await?;
    let jobs: Vec<Option<Uuid>> = events.iter().map(|event| event.job_id).collect();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    let schemas: Vec<&str> = events.iter().map(|event| event.kind.dataschema()).collect();
    let levels: Vec<&str> = events
        .iter()
        .map(|event| event.kind.classification().as_str())
        .collect();
    let categories: Vec<Option<&str>> = events
        .iter()
        .map(|event| event.kind.personal_data().map(PersonalData::as_str))
        .collect();
    let subjects: Vec<&str> = events.iter().map(|event| event.subject.as_str()).collect();
    // A statement has two events in a fixed order: sealed is 1, paid is 2.
    let fixed: Vec<Option<i64>> = events
        .iter()
        .map(|event| match event.kind {
            fieldlink_events::STATEMENT_SEALED => Some(1),
            fieldlink_events::STATEMENT_PAID => Some(2),
            _ => None,
        })
        .collect();
    sqlx::query(
        "INSERT INTO event (id, source, job_id, job_seq, type, subject, at, data,
                            correlation_id, causation_id, authtype, authid,
                            dataschema, classification, datacategory)
         SELECT u.id, $1, u.job_id,
                CASE WHEN u.job_id IS NULL THEN u.fixed
                     ELSE (SELECT COALESCE(MAX(e.job_seq), 0) FROM event e WHERE e.job_id = u.job_id)
                          + ROW_NUMBER() OVER (PARTITION BY u.job_id ORDER BY u.ord)
                END,
                u.type, u.subject, $2, u.data, $9, $10, $11, $12,
                u.dataschema, u.classification, u.datacategory
         FROM UNNEST($3::uuid[], $4::uuid[], $5::text[], $6::text[], $7::jsonb[], $8::bigint[],
                     $13::text[], $14::text[], $15::text[])
              WITH ORDINALITY AS u(id, job_id, type, subject, data, fixed,
                                   dataschema, classification, datacategory, ord)
         ORDER BY u.ord",
    )
    .bind(source)
    .bind(at)
    .bind(&ids)
    .bind(&jobs)
    .bind(&kinds)
    .bind(&subjects)
    .bind(&data)
    .bind(&fixed)
    .bind(by.correlation)
    .bind(&by.causation)
    .bind(by.actor.authtype())
    .bind(by.actor.authid())
    .bind(&schemas)
    .bind(&levels)
    .bind(&categories)
    .execute(conn)
    .await?;
    Ok(())
}

/// The data as stored: an event about a job carries the job's reference as written by
/// the client, so no emitter can get it wrong.
fn with_reference(event: &NewEvent) -> Value {
    let mut data = event.data.clone();
    if event.job_id.is_some()
        && let Some(members) = data.as_object_mut()
    {
        members.insert(
            "client_reference".to_owned(),
            Value::String(event.subject.clone()),
        );
    }
    data
}

/// At most `limit` events after position `after`, in order.
pub async fn page(pool: &PgPool, after: i64, limit: i64) -> Result<Vec<StoredEvent>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, seq, source, type, subject, at, job_id, job_seq, data,
                correlation_id, causation_id, authtype, authid,
                dataschema, classification, datacategory
         FROM event WHERE seq > $1 ORDER BY seq LIMIT $2",
    )
    .bind(after)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(stored).collect()
}

/// At most `limit` events of one subject after position `after`, in order.
pub async fn page_of_subject(
    pool: &PgPool,
    subject: &str,
    after: i64,
    limit: i64,
) -> Result<Vec<StoredEvent>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, seq, source, type, subject, at, job_id, job_seq, data,
                correlation_id, causation_id, authtype, authid,
                dataschema, classification, datacategory
         FROM event WHERE subject = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(subject)
    .bind(after)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(stored).collect()
}

/// A stored event from a row with every column of `event`.
pub fn stored(row: &sqlx::postgres::PgRow) -> Result<StoredEvent, sqlx::Error> {
    let level: String = row.try_get("classification")?;
    let category: Option<String> = row.try_get("datacategory")?;
    let unknown = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    Ok(StoredEvent {
        dataschema: row.try_get("dataschema")?,
        classification: Classification::parse(&level).ok_or_else(|| unknown("classification"))?,
        personal: match category {
            Some(text) => Some(PersonalData::parse(&text).ok_or_else(|| unknown("category"))?),
            None => None,
        },
        id: row.try_get("id")?,
        seq: row.try_get("seq")?,
        source: row.try_get("source")?,
        kind: row.try_get("type")?,
        subject: row.try_get("subject")?,
        time: row.try_get("at")?,
        job_id: row.try_get("job_id")?,
        job_seq: row.try_get("job_seq")?,
        data: row.try_get("data")?,
        correlation: row.try_get("correlation_id")?,
        causation: row.try_get("causation_id")?,
        authtype: row.try_get("authtype")?,
        authid: row.try_get("authid")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fieldlink_events::{JOB_CREATED, JOB_PLACED, PACKAGE_TAKEN};

    fn stored(kind: EventType) -> StoredEvent {
        StoredEvent {
            id: Uuid::nil(),
            seq: 7,
            source: source("fieldlinkd", "sw"),
            kind: kind.as_str().to_owned(),
            dataschema: kind.dataschema().to_owned(),
            classification: kind.classification(),
            personal: kind.personal_data(),
            subject: "PM-4711".to_owned(),
            time: time::macros::datetime!(2026-11-19 08:00:00 +1),
            job_id: Some(Uuid::nil()),
            job_seq: Some(2),
            data: serde_json::json!({ "firm": "elektro-meier" }),
            correlation: Uuid::nil(),
            causation: None,
            authtype: "app_user".to_owned(),
            authid: Some("firm:elektro-meier".to_owned()),
        }
    }

    #[test]
    fn an_envelope_carries_partition_sequence_chain_and_actor() {
        assert_eq!(
            source("fieldlinkd", "stadtwerke-musterstadt"),
            "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt"
        );
        assert_eq!(
            stored(JOB_PLACED).envelope(),
            serde_json::json!({
                "specversion": "1.0",
                "id": "00000000-0000-0000-0000-000000000000",
                "source": "urn:fieldlink:fieldlinkd:tenant:sw",
                "type": JOB_PLACED.as_str(),
                "time": "2026-11-19T07:00:00Z",
                "subject": "PM-4711",
                "datacontenttype": "application/json",
                "dataschema": own_schema(JOB_PLACED.as_str()),
                "dataclassification": "confidential",
                "dataregulation": "GDPR",
                "datacategory": "standard",
                "sequence": "0000000002",
                "partitionkey": "PM-4711",
                "correlationid": "00000000-0000-0000-0000-000000000000",
                "authtype": "app_user",
                "authid": "firm:elektro-meier",
                "data": { "firm": "elektro-meier" },
            })
        );
        let package = StoredEvent {
            job_id: None,
            job_seq: None,
            subject: "0193a5c2-package".to_owned(),
            causation: Some("erasure-1".to_owned()),
            authtype: "system".to_owned(),
            authid: None,
            ..stored(PACKAGE_TAKEN)
        };
        let envelope = package.envelope();
        assert!(envelope.get("sequence").is_none() && envelope.get("authid").is_none());
        assert_eq!(envelope["partitionkey"], "0193a5c2-package");
        assert_eq!(envelope["causationid"], "erasure-1");
        assert_eq!(envelope["authtype"], "system");
        assert_eq!(envelope["dataclassification"], "confidential");
        assert!(envelope.get("dataregulation").is_none());
        // The schema is the stored one, whatever the type says today.
        let role = StoredEvent {
            dataschema: "urn:example:appointment:1".to_owned(),
            ..stored(JOB_PLACED)
        };
        assert_eq!(role.envelope()["dataschema"], "urn:example:appointment:1");
        assert!(role.cloudevent(false).data().is_none());
    }

    #[test]
    fn an_event_about_a_job_carries_its_reference() {
        let event = NewEvent {
            job_id: Some(Uuid::nil()),
            kind: JOB_CREATED,
            subject: "PM-4711".to_owned(),
            data: serde_json::json!({ "job_id": Uuid::nil(), "client_reference": "forged" }),
        };
        assert_eq!(with_reference(&event)["client_reference"], "PM-4711");
        let package = NewEvent {
            job_id: None,
            kind: PACKAGE_TAKEN,
            subject: "p".to_owned(),
            data: serde_json::json!({}),
        };
        assert!(with_reference(&package).get("client_reference").is_none());
    }
}
