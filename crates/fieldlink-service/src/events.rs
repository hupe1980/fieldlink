//! Events: the catalogue of their types, the table they are appended to in the
//! transaction of the change they record, and the `CloudEvents` 1.0 envelope they
//! are read back in.

use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

/// Every event type, one constant each. A type is `de.fieldlink.<aggregate>.<fact>`,
/// lower case, the words of a segment joined with `-`. No type is spelled anywhere
/// else; `cargo xtask check-event-literals` guards it. The namespace belongs to
/// the daemon that emits it: `fieldlinkd` owns all of these.
pub mod catalog {
    /// A job arrived and is stored.
    pub const JOB_CREATED: &str = "de.fieldlink.job.created";
    /// A firm took the job's Paket.
    pub const JOB_PLACED: &str = "de.fieldlink.job.placed";
    /// The firm cannot take the job's Paket, or did not answer in time.
    pub const JOB_UNPLACED: &str = "de.fieldlink.job.unplaced";
    /// The client cancelled the job.
    pub const JOB_CANCELLED: &str = "de.fieldlink.job.cancelled";
    /// A visit was submitted with complete evidence.
    pub const JOB_SUBMITTED: &str = "de.fieldlink.job.submitted";
    /// The last allowed visit failed, or an outcome ended the job.
    pub const JOB_FAILED: &str = "de.fieldlink.job.failed";
    /// A submitted job was accepted.
    pub const JOB_ACCEPTED: &str = "de.fieldlink.job.accepted";
    /// An objection returned a job to its firm.
    pub const JOB_RETURNED: &str = "de.fieldlink.job.returned";

    /// A firm's weekly statement was sealed.
    pub const STATEMENT_SEALED: &str = "de.fieldlink.statement.sealed";
    /// A paid date was recorded for a sealed statement.
    pub const STATEMENT_PAID: &str = "de.fieldlink.statement.paid";

    /// A visit ended with an outcome instead of the work.
    pub const VISIT_FAILED: &str = "de.fieldlink.visit.failed";

    /// A Paket was called off to its firm.
    pub const PAKET_OFFERED: &str = "de.fieldlink.paket.offered";
    /// The firm took the Paket.
    pub const PAKET_TAKEN: &str = "de.fieldlink.paket.taken";
    /// The firm cannot take the Paket, or did not answer in time.
    pub const PAKET_UNPLACED: &str = "de.fieldlink.paket.unplaced";

    /// Reserved for the test of a subscription.
    pub const TEST_PING: &str = "de.fieldlink.test.ping";

    /// Every event of a job, as a subscription names them.
    pub const JOB_PATTERN: &str = "de.fieldlink.job.*";
    /// Every event of a Paket, as a subscription names them.
    pub const PAKET_PATTERN: &str = "de.fieldlink.paket.*";

    /// Every event of a visit, as a subscription names them.
    pub const VISIT_PATTERN: &str = "de.fieldlink.visit.*";
    /// Every event of a statement, as a subscription names them.
    pub const STATEMENT_PATTERN: &str = "de.fieldlink.statement.*";
    /// Every event.
    pub const ALL_PATTERN: &str = "de.fieldlink.*";

    /// Every type.
    pub const fn all() -> [&'static str; 15] {
        [
            JOB_CREATED,
            JOB_PLACED,
            JOB_UNPLACED,
            JOB_CANCELLED,
            JOB_SUBMITTED,
            JOB_FAILED,
            JOB_ACCEPTED,
            JOB_RETURNED,
            VISIT_FAILED,
            STATEMENT_SEALED,
            STATEMENT_PAID,
            PAKET_OFFERED,
            PAKET_TAKEN,
            PAKET_UNPLACED,
            TEST_PING,
        ]
    }

    /// The subscription patterns: one per aggregate, and one for everything.
    pub const fn patterns() -> [&'static str; 5] {
        [
            JOB_PATTERN,
            PAKET_PATTERN,
            VISIT_PATTERN,
            STATEMENT_PATTERN,
            ALL_PATTERN,
        ]
    }

    /// Whether a subscription that names `pattern` gets events of `kind`: a pattern
    /// covers the types under its prefix, a type covers itself.
    pub fn matches(pattern: &str, kind: &str) -> bool {
        match pattern.strip_suffix('*') {
            Some(prefix) => prefix.ends_with('.') && kind.starts_with(prefix),
            None => pattern == kind,
        }
    }

    /// Whether a subscription may name `text`: one of [`patterns`], or a type that
    /// is stored. The test event is sent on request and never matched.
    pub fn is_subscribable(text: &str) -> bool {
        patterns().contains(&text) || (text != TEST_PING && all().contains(&text))
    }
}

/// Where the schema of a type's `data` is published: `<base><type>.json`. It is the
/// `$id` of the file under `schemas/events/` and the `dataschema` of every envelope,
/// so a subscriber outside this repository can find what it is reading.
pub const SCHEMA_BASE: &str = "https://fieldlink.dev/schemas/events/";

/// The `source` of every event a service emits for a tenant:
/// `urn:fieldlink:<service>:tenant:<tenant>`.
pub fn source(service: &str, tenant: &str) -> String {
    format!("urn:fieldlink:{service}:tenant:{tenant}")
}

/// The `CloudEvents` version of the envelope.
pub const SPEC_VERSION: &str = "1.0";
/// The content type of `data`.
pub const DATA_CONTENT_TYPE: &str = "application/json";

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
    /// The job, for a job event.
    pub job_id: Option<Uuid>,
    /// The position among the job's events, from 1.
    pub job_seq: Option<i64>,
    /// The data.
    pub data: Value,
}

impl StoredEvent {
    /// The event as `CloudEvents` 1.0 structured-mode JSON. The time is the stored
    /// one, which came from the service's clock; nothing here reads a clock. The
    /// count per job is the `sequence` extension attribute, a string.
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
            "dataschema": format!("{SCHEMA_BASE}{}.json", self.kind),
            "data": self.data,
        });
        if let Some(sequence) = self.job_seq {
            envelope["sequence"] = Value::String(sequence.to_string());
        }
        envelope
    }
}

/// The advisory lock of every transaction that appends.
const APPEND_LOCK: i64 = 0x6669_656c_6465_0001;

/// Appends `events` in their order, at `at`. The caller holds the rows the events
/// are about, so the count per job has no gap and no double.
///
/// Appending transactions take turns from here to their end: a position is handed
/// out at the insert, and a reader who has passed it would never see an event that
/// is committed later with a lower one.
pub async fn append(
    conn: &mut PgConnection,
    source: &str,
    at: OffsetDateTime,
    events: &[NewEvent],
) -> Result<(), sqlx::Error> {
    if events.is_empty() {
        return Ok(());
    }
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(APPEND_LOCK)
        .execute(&mut *conn)
        .await?;
    let ids: Vec<Uuid> = events.iter().map(|_| Uuid::now_v7()).collect();
    let jobs: Vec<Option<Uuid>> = events.iter().map(|event| event.job_id).collect();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind).collect();
    let subjects: Vec<&str> = events.iter().map(|event| event.subject.as_str()).collect();
    let data: Vec<&Value> = events.iter().map(|event| &event.data).collect();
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
        "INSERT INTO event (id, source, job_id, job_seq, type, subject, at, data)
         SELECT u.id, $1, u.job_id,
                CASE WHEN u.job_id IS NULL THEN u.fixed
                     ELSE (SELECT COALESCE(MAX(e.job_seq), 0) FROM event e WHERE e.job_id = u.job_id)
                          + ROW_NUMBER() OVER (PARTITION BY u.job_id ORDER BY u.ord)
                END,
                u.type, u.subject, $2, u.data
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
    .execute(conn)
    .await?;
    Ok(())
}

/// At most `limit` events after position `after`, in order.
pub async fn page(pool: &PgPool, after: i64, limit: i64) -> Result<Vec<StoredEvent>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, seq, source, type, subject, at, job_id, job_seq, data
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
        "SELECT id, seq, source, type, subject, at, job_id, job_seq, data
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
        assert_eq!(all.len(), 15);
        assert_eq!(catalog::patterns().len(), 5);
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
            ALL_PATTERN, JOB_CREATED, JOB_PATTERN, JOB_SUBMITTED, PAKET_PATTERN, PAKET_TAKEN,
            TEST_PING, VISIT_FAILED, VISIT_PATTERN, is_subscribable, matches,
        };
        assert!(matches(JOB_PATTERN, JOB_CREATED) && matches(JOB_PATTERN, JOB_SUBMITTED));
        assert!(!matches(JOB_PATTERN, VISIT_FAILED) && !matches(JOB_PATTERN, PAKET_TAKEN));
        assert!(matches(VISIT_PATTERN, VISIT_FAILED) && !matches(VISIT_PATTERN, JOB_CREATED));
        assert!(matches(PAKET_PATTERN, PAKET_TAKEN));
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
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/events");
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
            assert_eq!(schema["$id"], format!("{SCHEMA_BASE}{name}"), "{name}");
            // A subscriber ignores what it does not know, so a field can be added.
            assert!(schema.get("additionalProperties").is_none(), "{name}");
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
    fn an_envelope_is_structured_mode_json_with_the_sequence_as_a_string() {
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
                "dataschema": "https://fieldlink.dev/schemas/events/de.fieldlink.job.placed.json",
                "sequence": "2",
                "data": { "firm": "elektro-meier" },
            })
        );
        let paket = StoredEvent {
            job_id: None,
            job_seq: None,
            ..stored
        };
        assert!(paket.envelope().get("sequence").is_none());
    }
}
