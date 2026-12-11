//! `erasure@1` from the Auftraggeber's systems (G7). fieldlink, the Auftraggeber's
//! processor (Art. 28 GDPR), finds the household's jobs by the references it was
//! given, erases what it holds, keeps what a norm requires, and answers with the
//! profile's Confirmation, in the response and as an event to the subscriptions.

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use fieldlink_core::{HistoryCause, JobState, explain};
use fieldlink_service::auth::{CoordinatorOrSystem, Credential};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, blobs, tx};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api;
use crate::jobs;
use crate::kinds;
use crate::state::{ApiResult, AppState, berlin_day, rfc3339};
use crate::visits;

/// The largest erasure a caller may send.
pub const BODY_LIMIT: usize = 64 * 1024;
/// The most references (`subject` and `also_known_as`) one erasure may name.
pub const MAX_REFERENCES: usize = 100;
/// The confirming system, as the Confirmation names it.
const CONSUMER: &str = "fieldlink";
/// A statement backs the Auftraggeber's Gutschrift, a self-billed invoice: both are
/// accounting vouchers.
const VOUCHER_BASIS: &str = "Art. 17(3)(b) GDPR with § 147 Abs. 1 Nr. 4 AO, § 14b UStG";
/// Years a voucher is kept after the end of the year it was made in
/// (§ 147 Abs. 3, 4 AO; `common/retention.md` of the stack).
const VOUCHER_YEARS: i32 = 8;

/// The vendored profile with the common schemas it names.
pub fn schema() -> Result<jsonschema::Validator, String> {
    let parse = |text: &str| serde_json::from_str::<Value>(text).map_err(|e| e.to_string());
    let mut registry = jsonschema::Registry::new();
    for text in [
        include_str!("../../../schemas/contracts/common/time.schema.json"),
        include_str!("../../../schemas/contracts/common/reference.schema.json"),
    ] {
        let schema = parse(text)?;
        let id = schema["$id"].as_str().unwrap_or_default().to_owned();
        registry = registry.add(id, schema).map_err(|e| e.to_string())?;
    }
    let registry = Box::leak(Box::new(registry.prepare().map_err(|e| e.to_string())?));
    let profile = parse(include_str!(
        "../../../schemas/contracts/profiles/erasure@1.schema.json"
    ))?;
    jsonschema::options()
        .should_validate_formats(true)
        .with_registry(registry)
        .build(&profile)
        .map_err(|e| e.to_string())
}

/// Refuses with `erased` when the household's data of `job` is gone.
pub async fn refuse_erased(conn: &mut PgConnection, job: Uuid) -> ApiResult<()> {
    let erased: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT erased_at FROM job WHERE id = $1")
            .bind(job)
            .fetch_optional(conn)
            .await?
            .flatten();
    match erased {
        Some(at) => Err(Problem::new(
            ProblemCode::Erased,
            explain::erased(&berlin_day(at).german()),
        )),
        None => Ok(()),
    }
}

/// A reference the erasure names.
#[derive(Debug, Deserialize)]
struct Reference {
    kind: String,
    id: String,
}

/// What a valid erasure asks.
struct Erasure {
    event_id: String,
    source: String,
    subject: Value,
    references: Vec<Reference>,
    /// When the person was erased: a reference that outlives the person (a device,
    /// an asset) names only the jobs that arrived up to it.
    erased_at: OffsetDateTime,
    basis: String,
    /// The digest of `data`: a repetition must carry the same.
    digest: String,
}

/// Receives an `erasure@1` and erases the household's data from the jobs it names.
#[utoipa::path(
    post, path = "/api/v1/erasures", operation_id = "erasure_receive", tag = "erasures",
    request_body(content = api::ErasureEvent, content_type = "application/cloudevents+json", description = "The CloudEvent, structured mode, at most 64 KiB, with `dataschema` `urn:open-utility-stack:erasure:1`."),
    responses(
        (status = 200, description = "The Confirmation: `none-held`, `anonymised`, or `retained` with the statements kept. The same `source` and `id` again answers the same. `invalid-input` for an event the profile refuses; `limit` beyond 64 KiB or 100 references; `conflict` for a used `source` and `id` with another body or from another caller.", body = api::ErasureConfirmation),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn receive(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    Credential(credential): Credential,
    by: Command,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    if body.len() > BODY_LIMIT {
        let detail = format!("Eine Löschung hat höchstens {} KiB.", BODY_LIMIT / 1024);
        return Err(Problem::new(ProblemCode::Limit, detail));
    }
    let erasure = read(&state, &body)?;
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "erasure:{}:{}{}",
            erasure.source.len(),
            erasure.source,
            erasure.event_id
        ))
        .execute(&mut *tx)
        .await?;
    let seen = sqlx::query(
        "SELECT credential, body_digest, confirmation FROM erasure
         WHERE source = $1 AND event_id = $2",
    )
    .bind(&erasure.source)
    .bind(&erasure.event_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(seen) = seen {
        let same = seen.try_get::<String, _>("credential")? == credential
            && seen.try_get::<String, _>("body_digest")? == erasure.digest;
        if !same {
            return Err(Problem::new(ProblemCode::Conflict, message::conflict()));
        }
        return Ok(Json(seen.try_get("confirmation")?));
    }
    let now = state.clock.now();
    let by = by.caused_by(&erasure.event_id);
    let (jobs, removed) = erase(&mut tx, &state, now, &erasure, &by).await?;
    let confirmation = confirmation(&mut tx, now, &erasure, &jobs).await?;
    sqlx::query(
        "INSERT INTO erasure (source, event_id, credential, body_digest, jobs, confirmation, received_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(&erasure.source)
    .bind(&erasure.event_id)
    .bind(&credential)
    .bind(&erasure.digest)
    .bind(i32::try_from(jobs.len()).unwrap_or(i32::MAX))
    .bind(&confirmation)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // `confirm_to` is never read: the answer leaves only over the subscriptions.
    let event = NewEvent {
        job_id: None,
        kind: kinds::ERASURE_CONFIRMED,
        subject: erasure.subject["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        data: confirmation.clone(),
    };
    events::append(&mut tx, &state.source(), now, &by, &[event]).await?;
    tx.commit().await?;
    crate::delivery::wake(&state);
    for digest in removed {
        if visits::drop_file(&state, digest).await.is_err() {
            tracing::error!("an erased photo's file was not removed");
        }
    }
    tracing::info!(
        jobs = jobs.len(),
        outcome = confirmation["outcome"].as_str().unwrap_or_default(),
        "erasure confirmed"
    );
    Ok(Json(confirmation))
}

/// The erasure the body states, or the refusal naming what does not fit.
fn read(state: &AppState, body: &[u8]) -> ApiResult<Erasure> {
    let not_profile = || Problem::invalid(message::not_profile());
    // The kit reads the envelope strictly: the id becomes this answer's causationid.
    let envelope = cloudevents_kit::json::from_slice(body).map_err(|_| not_profile())?;
    let bounded = |text: &str, most: usize| !text.trim().is_empty() && text.len() <= most;
    if !bounded(envelope.id(), 256)
        || !bounded(envelope.source(), 512)
        || envelope.dataschema() != Some(kinds::ERASURE)
    {
        return Err(not_profile());
    }
    let data: Value = envelope.data_as().map_err(|_| not_profile())?;
    let faults: Vec<Fault> = state
        .erasure_schema
        .iter_errors(&data)
        .take(10)
        .map(|error| {
            let pointer = error.instance_path().to_string();
            Fault {
                sentence: message::data(&pointer),
                field: format!("/data{pointer}"),
                code: "profile".to_owned(),
            }
        })
        .collect();
    if !faults.is_empty() {
        return Err(Problem::invalid(message::not_profile()).faults(faults));
    }
    let also = data.get("also_known_as").cloned().unwrap_or(json!([]));
    let mut references: Vec<Reference> = serde_json::from_value(also).map_err(|_| not_profile())?;
    references.push(serde_json::from_value(data["subject"].clone()).map_err(|_| not_profile())?);
    // The subject's id is the Confirmation event's subject.
    if references
        .iter()
        .any(|reference| !fieldlink_core::text::is_plain(&reference.id))
    {
        return Err(not_profile());
    }
    if references.len() > MAX_REFERENCES {
        let detail = message::references(references.len(), MAX_REFERENCES);
        return Err(Problem::new(ProblemCode::Limit, detail));
    }
    let erased_at = data["erased_at"]
        .as_str()
        .and_then(|text| {
            OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).ok()
        })
        .ok_or_else(not_profile)?;
    Ok(Erasure {
        event_id: envelope.id().to_owned(),
        erased_at,
        source: envelope.source().to_owned(),
        subject: data["subject"].clone(),
        references,
        basis: data["basis"].as_str().unwrap_or_default().to_owned(),
        digest: blobs::digest_of(data.to_string().as_bytes()),
    })
}

/// Locks the jobs the references name, ends the open ones as a cancel does, and
/// erases each. Answers the jobs and the photos whose files go after the commit.
async fn erase(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    erasure: &Erasure,
    by: &Command,
) -> ApiResult<(Vec<Uuid>, Vec<String>)> {
    let ids = |kinds: &[&str]| -> Vec<String> {
        erasure
            .references
            .iter()
            .filter(|reference| kinds.is_empty() || kinds.contains(&reference.kind.as_str()))
            .map(|reference| reference.id.clone())
            .collect()
    };
    // Equality only: a reference names one thing, never a prefix of others.
    let packages: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT package_id FROM job
         WHERE (reference = ANY($1)
                OR ((serial = ANY($2) OR document -> 'assets' ?| $3) AND created_at <= $4))
           AND package_id IS NOT NULL
         ORDER BY 1",
    )
    .bind(ids(&["job"]))
    .bind(ids(&["device"]))
    .bind(ids(&[]))
    .bind(erasure.erased_at)
    .fetch_all(&mut *conn)
    .await?;
    // A cancel locks the package before its job; so does this.
    sqlx::query("SELECT id FROM package WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(&packages)
        .execute(&mut *conn)
        .await?;
    let rows = sqlx::query(
        "SELECT id, reference, state, firm, package_id FROM job
         WHERE reference = ANY($1)
            OR ((serial = ANY($2) OR document -> 'assets' ?| $3) AND created_at <= $4)
         ORDER BY id FOR UPDATE",
    )
    .bind(ids(&["job"]))
    .bind(ids(&["device"]))
    .bind(ids(&[]))
    .bind(erasure.erased_at)
    .fetch_all(&mut *conn)
    .await?;
    let jobs: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()?;
    visits::abandon_for_firm(&mut *conn, now, &jobs, None, "erasure", by).await?;
    // `erase_job` changes work orders, which every change of a job does under this lock.
    events::lock(&mut *conn).await?;
    let detail = json!({ "erasure": erasure.event_id, "basis": erasure.basis });
    let mut removed = Vec::new();
    for row in &rows {
        let job = jobs::moving(row)?;
        let id = job.id;
        let open = matches!(
            job.from,
            JobState::Created | JobState::Offered | JobState::Placed | JobState::Unplaced
        );
        let firm: Option<String> = row.try_get("firm")?;
        let mut after = job.from;
        if open {
            let package = row.try_get("package_id")?;
            let cause = HistoryCause::Erased;
            jobs::cancel_locked(
                conn,
                state,
                now,
                job,
                firm.as_deref(),
                package,
                cause,
                &detail,
                by,
            )
            .await?;
            after = JobState::Cancelled;
        }
        let digests: Vec<String> = sqlx::query_scalar("SELECT erase_job($1, $2)")
            .bind(id)
            .bind(now)
            .fetch_all(&mut *conn)
            .await?;
        removed.extend(digests);
        if !open {
            visits::history(
                &mut *conn,
                id,
                now,
                after,
                HistoryCause::Erased,
                &detail,
                by,
            )
            .await?;
        }
    }
    removed.sort();
    removed.dedup();
    Ok((jobs, removed))
}

/// The Confirmation: `none-held` without a job, `retained` while a statement line
/// keeps a job's reference, `anonymised` otherwise.
async fn confirmation(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    erasure: &Erasure,
    jobs: &[Uuid],
) -> ApiResult<Value> {
    let mut confirmation = json!({
        "profile": "erasure@1",
        "subject": erasure.subject,
        "erasure": erasure.event_id,
        "consumer": CONSUMER,
        "done_at": rfc3339(now),
        "outcome": "none-held",
    });
    if jobs.is_empty() {
        return Ok(confirmation);
    }
    // The latest year a matched job's line was sealed in, and whether a line may
    // still come: an accepted or submitted job, or a failed visit paid as a Fehlfahrt.
    let row = sqlx::query(
        "SELECT (SELECT MAX(EXTRACT(YEAR FROM s.sealed_at AT TIME ZONE 'Europe/Berlin'))::int
                 FROM statement_line l JOIN statement s ON s.id = l.statement_id
                 WHERE l.job_id = ANY($1)) AS sealed,
                EXISTS (SELECT 1 FROM job WHERE id = ANY($1)
                        AND (state IN ('submitted', 'accepted', 'failed') OR failed_visits > 0)
                        AND NOT EXISTS (SELECT 1 FROM job_history h
                                        WHERE h.job_id = job.id AND h.cause = 'settled')) AS pending",
    )
    .bind(jobs)
    .fetch_one(&mut *conn)
    .await?;
    let sealed: Option<i32> = row.try_get("sealed")?;
    let pending: bool = row.try_get("pending")?;
    // A line still to be sealed may fall into next year.
    let year: i32 = berlin_day(now).iso()[..4].parse().unwrap_or_default();
    let last = match (sealed, pending) {
        (None, false) => None,
        (sealed, false) => sealed,
        (sealed, true) => Some(sealed.unwrap_or(year).max(year + 1)),
    };
    confirmation["outcome"] = json!("anonymised");
    if let Some(last) = last {
        confirmation["outcome"] = json!("retained");
        confirmation["retained"] = json!([{
            "category": "invoices",
            "basis": VOUCHER_BASIS,
            "until": format!("{}-12-31", last + VOUCHER_YEARS),
        }]);
    }
    Ok(confirmation)
}

/// The refusals of an erasure; they name the profile, so they live with its mapping.
mod message {
    use crate::kinds;

    /// `invalid-input`: an erasure that is no `erasure@1` event.
    pub fn not_profile() -> String {
        format!(
            "Bitte ein CloudEvent 1.0 mit `id`, `source`, `type` und `dataschema` {} senden.",
            kinds::ERASURE
        )
    }

    /// `invalid-input`: `data` the profile refuses at `pointer`.
    pub fn data(pointer: &str) -> String {
        let at = if pointer.is_empty() { "/" } else { pointer };
        format!("`data{at}` passt nicht zum Profil erasure@1.")
    }

    /// `limit`: more references than one erasure may name.
    pub fn references(count: usize, most: usize) -> String {
        format!("Eine Löschung nennt höchstens {most} Verweise, diese nennt {count}.")
    }

    /// `conflict`: the same `source` and `id` with another body or from another caller.
    pub fn conflict() -> String {
        "Eine Löschung mit dieser `source` und `id` kam schon, mit anderem Inhalt oder von \
         einem anderen Absender. Bitte eine neue `id` verwenden."
            .to_owned()
    }
}
