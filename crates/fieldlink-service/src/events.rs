//! Events: the catalogue of their types, the table they are appended to in the
//! transaction of the change they record, and the `CloudEvents` 1.0 envelope they
//! are read back in.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row as _};

use crate::auth::Actor;
use crate::problem::Problem;
use time::OffsetDateTime;
use uuid::Uuid;

pub mod catalog;

/// Where fieldlink's own schemas are published: `<base><type>.json`, the `$id` of the
/// file under `schemas/events/v1/`. The major version is in the path.
pub const SCHEMA_BASE: &str = "https://fieldlink.dev/schemas/events/v1/";

/// The URI of fieldlink's own schema of a type: its data, or its `de.fieldlink`
/// extension when the data is a role contract.
pub fn own_schema(kind: &str) -> String {
    format!("{SCHEMA_BASE}{kind}.json")
}

/// The `dataschema` of a type's envelope.
pub fn dataschema(kind: &str) -> String {
    match catalog::find(kind).map(|entry| entry.schema) {
        Some(catalog::Schema::Profile(uri)) => uri.to_owned(),
        _ => own_schema(kind),
    }
}

/// The `source` of every event a service emits for a tenant:
/// `urn:fieldlink:<service>:tenant:<tenant>`.
pub fn source(service: &str, tenant: &str) -> String {
    format!("urn:fieldlink:{service}:tenant:{tenant}")
}

/// The `CloudEvents` version of the envelope.
pub const SPEC_VERSION: &str = "1.0";
/// The content type of `data`.
pub const DATA_CONTENT_TYPE: &str = "application/json";

/// What caused a change: who, the chain it belongs to, and the event it answers.
/// Every append and every history row takes one, so none goes unattributed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The chain: one id for every event one command caused.
    pub correlation: Uuid,
    /// The `id` of the received event that caused it.
    pub causation: Option<String>,
    /// Who acted.
    pub actor: Actor,
}

impl Command {
    /// A command of `actor`, the start of a chain.
    pub fn new(actor: Actor) -> Self {
        Self {
            correlation: Uuid::now_v7(),
            causation: None,
            actor,
        }
    }

    /// A command of the service's own clock.
    pub fn pass() -> Self {
        Self::new(Actor::Pass)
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
        Actor::from_request_parts(parts, state).await.map(Self::new)
    }
}

/// An event to append.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    /// The job the event is about, if it is about one; such events are counted per job.
    pub job_id: Option<Uuid>,
    /// The type, such as `de.fieldlink.job.created`.
    pub kind: &'static str,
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

impl StoredEvent {
    /// The event as `CloudEvents` 1.0 structured-mode JSON. The time is the stored
    /// one, which came from the service's clock; nothing here reads a clock. Schema
    /// and classification come from the catalogue; the attribution from the command
    /// that appended it.
    pub fn envelope(&self) -> Value {
        let time = self.time.to_offset(time::UtcOffset::UTC);
        let time = time
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        let mut envelope = serde_json::json!({
            "specversion": SPEC_VERSION,
            "id": self.id,
            "source": self.source,
            "type": self.kind,
            "time": time,
            "subject": self.subject,
            "datacontenttype": DATA_CONTENT_TYPE,
            "dataschema": dataschema(&self.kind),
            "data": self.data,
        });
        let classification = catalog::find(&self.kind)
            .map_or(catalog::Classification::Confidential, |entry| {
                entry.classification
            });
        envelope["dataclassification"] = Value::from(classification.as_str());
        if classification == catalog::Classification::Personal {
            envelope["dataregulation"] = Value::from("GDPR");
            envelope["datacategory"] = Value::from("standard");
        }
        // Every subject names the aggregate: a job's reference, a package, a statement.
        envelope["partitionkey"] = Value::String(self.subject.clone());
        if let Some(sequence) = self.job_seq {
            // Zero-padded, so that the string order is the count's order.
            envelope["sequence"] = Value::String(format!("{sequence:010}"));
        }
        envelope["correlationid"] = Value::String(self.correlation.to_string());
        if let Some(causation) = &self.causation {
            envelope["causationid"] = Value::String(causation.clone());
        }
        envelope["authtype"] = Value::from(self.authtype.as_str());
        if let Some(authid) = &self.authid {
            envelope["authid"] = Value::String(authid.clone());
        }
        envelope
    }
}

/// The advisory lock of every transaction that appends.
const APPEND_LOCK: i64 = 0x6669_656c_6465_0001;

/// Appends `events` in their order, at `at`. The caller holds the rows the events
/// are about, so the count per job has no gap and no double. An event about a job
/// gets its subject, the client's reference, as `data.client_reference`; a type the
/// catalogue does not declare is refused.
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
    if let Some(unknown) = events
        .iter()
        .find(|event| catalog::find(event.kind).is_none())
    {
        return Err(sqlx::Error::Protocol(format!(
            "the event type {} is not in the catalogue",
            unknown.kind
        )));
    }
    let data: Vec<Value> = events.iter().map(with_reference).collect();
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(APPEND_LOCK)
        .execute(&mut *conn)
        .await?;
    let ids: Vec<Uuid> = events.iter().map(|_| Uuid::now_v7()).collect();
    let jobs: Vec<Option<Uuid>> = events.iter().map(|event| event.job_id).collect();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind).collect();
    let subjects: Vec<&str> = events.iter().map(|event| event.subject.as_str()).collect();
    // A statement has two events in a fixed order: sealed is 1, paid is 2.
    let fixed: Vec<Option<i64>> = events
        .iter()
        .map(|event| match event.kind {
            catalog::STATEMENT_SEALED => Some(1),
            catalog::STATEMENT_PAID => Some(2),
            _ => None,
        })
        .collect();
    sqlx::query(
        "INSERT INTO event (id, source, job_id, job_seq, type, subject, at, data,
                            correlation_id, causation_id, authtype, authid)
         SELECT u.id, $1, u.job_id,
                CASE WHEN u.job_id IS NULL THEN u.fixed
                     ELSE (SELECT COALESCE(MAX(e.job_seq), 0) FROM event e WHERE e.job_id = u.job_id)
                          + ROW_NUMBER() OVER (PARTITION BY u.job_id ORDER BY u.ord)
                END,
                u.type, u.subject, $2, u.data, $9, $10, $11, $12
         FROM UNNEST($3::uuid[], $4::uuid[], $5::text[], $6::text[], $7::jsonb[], $8::bigint[])
              WITH ORDINALITY AS u(id, job_id, type, subject, data, fixed, ord)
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
                correlation_id, causation_id, authtype, authid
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
                correlation_id, causation_id, authtype, authid
         FROM event WHERE subject = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(subject)
    .bind(after)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(stored).collect()
}

fn stored(row: &sqlx::postgres::PgRow) -> Result<StoredEvent, sqlx::Error> {
    Ok(StoredEvent {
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
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn types_follow_the_grammar_and_are_unique() {
        let all = catalog::all();
        let unique: BTreeSet<&str> = all.into_iter().collect();
        assert_eq!(unique.len(), all.len());
        for kind in all {
            let segments: Vec<&str> = kind.split('.').collect();
            assert_eq!(segments.len(), 4, "{kind}");
            assert_eq!((segments[0], segments[1]), ("de", "fieldlink"), "{kind}");
            for segment in &segments[2..] {
                let plain = !segment.is_empty()
                    && !segment.starts_with('-')
                    && !segment.ends_with('-')
                    && segment.chars().all(|c| c.is_ascii_lowercase() || c == '-');
                assert!(plain, "{kind}");
            }
        }
        for pattern in catalog::patterns() {
            let prefix = pattern.strip_suffix('*').unwrap();
            assert!(all.iter().any(|kind| kind.starts_with(prefix)), "{pattern}");
        }
        assert_eq!(all.len(), 17);
        assert_eq!(catalog::patterns().len(), 6);
        assert!(catalog::matches(
            catalog::STATEMENT_PATTERN,
            catalog::STATEMENT_SEALED
        ));
        assert!(catalog::matches(
            catalog::STATEMENT_PATTERN,
            catalog::STATEMENT_PAID
        ));
        assert!(!catalog::matches(
            catalog::STATEMENT_PATTERN,
            catalog::JOB_ACCEPTED
        ));
        assert_eq!(
            source("fieldlinkd", "stadtwerke-musterstadt"),
            "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt"
        );
    }

    #[test]
    fn a_pattern_covers_its_aggregate_and_a_type_itself() {
        use catalog::{
            ALL_PATTERN, JOB_CREATED, JOB_PATTERN, JOB_SUBMITTED, PACKAGE_PATTERN, PACKAGE_TAKEN,
            TEST_PING, VISIT_FAILED, VISIT_PATTERN, is_subscribable, matches,
        };
        assert!(matches(JOB_PATTERN, JOB_CREATED) && matches(JOB_PATTERN, JOB_SUBMITTED));
        assert!(!matches(JOB_PATTERN, VISIT_FAILED) && !matches(JOB_PATTERN, PACKAGE_TAKEN));
        assert!(matches(VISIT_PATTERN, VISIT_FAILED) && !matches(VISIT_PATTERN, JOB_CREATED));
        assert!(matches(PACKAGE_PATTERN, PACKAGE_TAKEN));
        for kind in catalog::all() {
            assert!(matches(ALL_PATTERN, kind), "{kind}");
            assert!(matches(kind, kind));
            assert_eq!(
                catalog::patterns()
                    .iter()
                    .filter(|pattern| matches(pattern, kind))
                    .count(),
                if kind == TEST_PING { 1 } else { 2 },
                "{kind}"
            );
            assert_eq!(is_subscribable(kind), kind != TEST_PING);
        }
        assert!(!matches(JOB_SUBMITTED, JOB_CREATED));
        // A prefix ends at a dot: neither a longer word nor a bare star matches.
        let longer = JOB_CREATED.replace(".job.", ".jobs.");
        assert!(!matches(JOB_PATTERN, &longer));
        assert!(!matches("*", JOB_CREATED) && !matches("", JOB_CREATED));
        let half = JOB_PATTERN.replace(".*", "*");
        assert!(!matches(&half, JOB_CREATED));
        for pattern in catalog::patterns() {
            assert!(is_subscribable(pattern));
        }
        assert!(!is_subscribable("*") && !is_subscribable("") && !is_subscribable(&half));
    }

    #[test]
    fn every_type_has_its_schema_and_every_schema_its_type() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/events/v1");
        let mut files = BTreeSet::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let kind = name
                .strip_suffix(".json")
                .unwrap_or_else(|| panic!("{name} is no schema"));
            let schema: Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join(&name)).unwrap()).unwrap();
            assert_eq!(
                schema["$schema"], "https://json-schema.org/draft/2020-12/schema",
                "{name}"
            );
            assert_eq!(schema["$id"], own_schema(kind), "{name}");
            // Closed: a field that is not stated cannot leave.
            assert_eq!(schema["additionalProperties"], false, "{name}");
            assert!(
                schema["title"]
                    .as_str()
                    .is_some_and(|title| !title.is_empty()),
                "{name}"
            );
            assert!(
                schema["description"]
                    .as_str()
                    .is_some_and(|text| text.len() > 20),
                "{name}"
            );
            assert_eq!(schema["type"], "object", "{name}");
            files.insert(kind.to_owned());
        }
        let types: BTreeSet<String> = catalog::all().into_iter().map(str::to_owned).collect();
        assert_eq!(files, types);
    }

    #[test]
    fn an_envelope_carries_partition_sequence_chain_and_actor() {
        let stored = StoredEvent {
            id: Uuid::nil(),
            seq: 7,
            source: source("fieldlinkd", "sw"),
            kind: catalog::JOB_PLACED.to_owned(),
            subject: "PM-4711".to_owned(),
            time: time::macros::datetime!(2026-11-19 08:00:00 +1),
            job_id: Some(Uuid::nil()),
            job_seq: Some(2),
            data: serde_json::json!({ "firm": "elektro-meier" }),
            correlation: Uuid::nil(),
            causation: None,
            authtype: "app_user".to_owned(),
            authid: Some("firm:elektro-meier".to_owned()),
        };
        assert_eq!(
            stored.envelope(),
            serde_json::json!({
                "specversion": "1.0",
                "id": "00000000-0000-0000-0000-000000000000",
                "source": "urn:fieldlink:fieldlinkd:tenant:sw",
                "type": catalog::JOB_PLACED,
                "time": "2026-11-19T07:00:00Z",
                "subject": "PM-4711",
                "datacontenttype": "application/json",
                    "dataschema": format!("https://fieldlink.dev/schemas/events/v1/{}.json", catalog::JOB_PLACED),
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
            kind: catalog::PACKAGE_TAKEN.to_owned(),
            subject: "0193a5c2-package".to_owned(),
            causation: Some("erasure-1".to_owned()),
            authtype: "system".to_owned(),
            authid: None,
            ..stored.clone()
        };
        let envelope = package.envelope();
        assert!(envelope.get("sequence").is_none() && envelope.get("authid").is_none());
        assert_eq!(envelope["partitionkey"], "0193a5c2-package");
        assert_eq!(envelope["causationid"], "erasure-1");
        assert_eq!(envelope["authtype"], "system");
        assert_eq!(envelope["dataclassification"], "confidential");
        assert!(envelope.get("dataregulation").is_none());
        let visit = StoredEvent {
            kind: catalog::VISIT_FAILED.to_owned(),
            ..stored
        };
        assert_eq!(visit.envelope()["dataschema"], catalog::APPOINTMENT);
    }

    #[test]
    fn every_type_is_classified_and_an_event_about_a_job_carries_its_reference() {
        for entry in catalog::ENTRIES {
            assert_eq!(catalog::find(entry.kind), Some(&entry));
            let personal = entry.classification == catalog::Classification::Personal;
            // Everything about a job or a statement names a household's order or a firm.
            let about_people =
                !entry.kind.contains(".package.") && entry.kind != catalog::TEST_PING;
            assert_eq!(personal, about_people, "{}", entry.kind);
        }
        assert!(catalog::find(&catalog::JOB_CREATED.replace("created", "invented")).is_none());
        let event = NewEvent {
            job_id: Some(Uuid::nil()),
            kind: catalog::JOB_CREATED,
            subject: "PM-4711".to_owned(),
            data: serde_json::json!({ "job_id": Uuid::nil(), "client_reference": "forged" }),
        };
        assert_eq!(with_reference(&event)["client_reference"], "PM-4711");
        let package = NewEvent {
            job_id: None,
            kind: catalog::PACKAGE_TAKEN,
            subject: "p".to_owned(),
            data: serde_json::json!({}),
        };
        assert!(with_reference(&package).get("client_reference").is_none());
    }
}
