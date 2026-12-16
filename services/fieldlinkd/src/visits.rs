//! The visit: its start, its end as done, as an outcome or as not begun, and how it
//! is shown afterwards. Starting and ending lock the job, and everything an end
//! changes is written in one transaction.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use fieldlink_core::catalog::{CaptureKind, Check, Fact, ResultField};
use fieldlink_core::job::Fault as DomainFault;
use fieldlink_core::visit::{self, VisitEnd};
use fieldlink_core::{
    Captured, Catalog, Date, Device, Eligibility, Evidence, FirmFile, FlagKind, HistoryCause, Id,
    JobFacts, JobState, JobType, KeepReason, Outcome, OutcomeReason, Party, Person, complete,
    eligible, explain, photo, scan,
};
use fieldlink_service::auth::FieldApp;
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, blobs, tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson};
use crate::appointment::{Appointment, Status};
use crate::jobs::{Change, Moving, move_jobs};
use crate::kinds;
use crate::results::{self, keep_reason};
use crate::state::{ApiResult, AppState, berlin_day, day_bounds, rfc3339, sql_date};

/// What a closed visit keeps of one capture: what was recorded, and for a photo
/// what the service measured.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Stored {
    /// A reviewed device record in canonical base64.
    Opaque {
        /// The captured value.
        value: String,
    },
    /// A short catalogue-defined text value.
    Text {
        /// The captured value.
        value: String,
    },
    /// A scan as it was read or typed.
    Scan {
        /// The content, byte for byte.
        value: String,
        /// How it came to be.
        entered: api::Entered,
    },
    /// The reading of each register, as typed.
    Reading {
        /// By register code.
        values: BTreeMap<String, String>,
    },
    /// A stored photo. The digest is what the database's guard of a closed visit's
    /// photos reads.
    Photo {
        /// The digest of the stored bytes.
        digest: String,
        /// The measure the service took.
        sharpness: u32,
        /// The threshold the measure was held against.
        threshold: u32,
        /// The stored file's size.
        bytes: u32,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
        /// Why it was kept although not sharp.
        kept: Option<api::KeepInput>,
    },
    /// The chosen option.
    Choice {
        /// The option's id.
        option: String,
    },
}

// ── „Darf er?" ───────────────────────────────────────────────────────────────

/// The firm and the person of a Monteur, as the data directory holds them today. A
/// person the firm's entry no longer holds does nothing.
pub fn firm_and_person<'a>(
    state: &'a AppState,
    firm: &str,
    person: &str,
) -> ApiResult<(&'a FirmFile, &'a Person)> {
    let gone = || Problem::new(ProblemCode::Forbidden, explain::person_gone());
    let firm = state.firm(firm).ok_or_else(gone)?;
    let person = firm.person(person).ok_or_else(gone)?;
    Ok((firm, person))
}

/// „Darf er?" for a firm and, if given, a person, under `catalog`.
pub fn decide(
    catalog: &Catalog,
    job_type: &str,
    firm: &FirmFile,
    person: Option<&Person>,
    on: Date,
) -> ApiResult<Eligibility> {
    let job = Id::parse(job_type).map_err(|_| Problem::internal())?;
    let person = person.map(|person| &person.holder);
    eligible(catalog, &job, &firm.holder(), person, on).map_err(|refusal| {
        tracing::error!(
            code = refusal.code.as_str(),
            "eligibility could not be decided"
        );
        Problem::internal()
    })
}

/// `not-eligible`, with a fault per reason at `/firm` or `/person` and the earliest
/// day that cures them as the member `from`.
pub fn not_eligible(detail: String, answer: &Eligibility) -> Problem {
    let faults = answer
        .reasons
        .iter()
        .map(|reason| Fault {
            field: format!("/{}", reason.subject.as_str()),
            code: reason.code.as_str().to_owned(),
            sentence: reason.sentence.clone(),
        })
        .collect();
    let from = answer.from.map_or(Value::Null, |day| json!(day.iso()));
    Problem::new(ProblemCode::NotEligible, detail)
        .faults(faults)
        .member("from", from)
}

/// The domain's answer in the interface's shape.
pub fn eligibility_view(answer: &Eligibility) -> ApiResult<api::Eligibility> {
    let value = serde_json::to_value(answer).map_err(|_| Problem::internal())?;
    serde_json::from_value(value).map_err(|_| Problem::internal())
}

fn label(code: &str, label: &str) -> api::Label {
    api::Label {
        code: code.to_owned(),
        label: label.to_owned(),
    }
}

fn faults(found: Vec<DomainFault>) -> Vec<Fault> {
    found
        .into_iter()
        .map(|fault| Fault {
            field: fault.field,
            code: fault.code.as_str().to_owned(),
            sentence: fault.sentence,
        })
        .collect()
}

/// The job type of a job under the catalogue version it was created with.
pub async fn job_type_at(
    state: &AppState,
    version: &str,
    job_type: &str,
) -> ApiResult<(Arc<Catalog>, JobType)> {
    let catalog = state.catalog_at(version).await?;
    let found = Id::parse(job_type)
        .ok()
        .and_then(|id| catalog.job(&id).cloned())
        .ok_or_else(Problem::internal)?;
    Ok((catalog, found))
}

// ── A Monteur's jobs ─────────────────────────────────────────────────────────

/// A job as its Monteur sees it, with where it is.
#[derive(Debug, Clone)]
pub struct HisJob {
    /// What a list shows.
    pub job: api::FieldJob,
    /// The street.
    pub street: Option<String>,
    /// The house number.
    pub house_number: Option<String>,
    /// What follows the house number.
    pub addition: Option<String>,
    /// The postcode.
    pub postcode: Option<String>,
    /// The town.
    pub town: Option<String>,
    /// Field-readable label of a reference-routed site.
    pub location_label: Option<String>,
    /// The job document.
    pub document: Value,
}

/// Which of a Monteur's jobs to read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Which {
    /// Only this job.
    pub job: Option<Uuid>,
    /// Only open jobs assigned for this day.
    pub assigned_for: Option<Date>,
    /// Also the jobs he ended on this day.
    pub ended_on: Option<Date>,
    /// Also the job of this visit of his, whatever became of it since.
    pub visited: Option<Uuid>,
}

/// A Monteur's jobs: the placed ones assigned to him, and those his own visit
/// ended on a day, by street and house number. Nothing else of the firm's jobs is
/// within his reach.
pub async fn his_jobs(
    state: &AppState,
    conn: &mut PgConnection,
    monteur: Uuid,
    which: Which,
) -> ApiResult<Vec<HisJob>> {
    let ended = which.ended_on.map(day_bounds);
    // Every branch of the filter needs his assignment or a visit of his. The `IN`
    // says so up front, or the planner reads and sorts every job of the Auftraggeber.
    let rows = sqlx::query(
        "SELECT j.id, j.reference, j.location_label, j.job_type, j.catalog_version, j.customer_name, j.serial, j.document ->> 'install' AS install, j.due, j.state,
                j.failed_visits, j.street, j.house_number, j.addition, j.postcode, j.town,
                j.document, j.not_before, j.returns, a.day AS assigned_day,
                v.id AS visit_id, v.started_at AS visit_started,
                e.ended_at AS closed_at, e.outcome AS closed_outcome,
                ob.rework_defects, ob.rework_note, ob.rework_at
         FROM job j
         LEFT JOIN LATERAL (SELECT o.defects AS rework_defects, o.note AS rework_note,
                                   o.created_at AS rework_at
                            FROM objection o WHERE o.job_id = j.id
                            ORDER BY o.created_at DESC, o.id DESC LIMIT 1) ob ON true
         LEFT JOIN assignment a ON a.job_id = j.id AND a.monteur_id = $1
         LEFT JOIN visit v ON v.job_id = j.id AND v.state = 'open' AND v.monteur_id = $1
         LEFT JOIN LATERAL (
             SELECT c.ended_at, c.outcome, c.monteur_id FROM visit c
             WHERE c.job_id = j.id AND c.state IN ('submitted', 'failed')
             ORDER BY c.ended_at DESC LIMIT 1
         ) e ON true
         WHERE j.id IN (SELECT h.job_id FROM assignment h WHERE h.monteur_id = $1
                        UNION ALL SELECT w.job_id FROM visit w WHERE w.monteur_id = $1)
           AND ($2::uuid IS NULL OR j.id = $2)
           AND ((j.state = 'placed' AND a.job_id IS NOT NULL
                 AND ($3::date IS NULL OR a.day = $3))
             OR (j.state IN ('submitted', 'failed') AND e.monteur_id = $1
                 AND e.ended_at >= $4 AND e.ended_at < $5)
             OR EXISTS (SELECT 1 FROM visit x
                        WHERE x.id = $6 AND x.job_id = j.id AND x.monteur_id = $1))
         ORDER BY j.street, lpad(substring(j.house_number from '^[0-9]*'), 20, '0'),
                  j.house_number, j.addition NULLS FIRST, j.id",
    )
    .bind(monteur)
    .bind(which.job)
    .bind(which.assigned_for.map(sql_date))
    .bind(ended.map(|(start, _)| start))
    .bind(ended.map(|(_, end)| end))
    .bind(which.visited)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(his_job(state, row).await?);
    }
    Ok(out)
}

async fn his_job(state: &AppState, row: &PgRow) -> ApiResult<HisJob> {
    let job_type: String = row.try_get("job_type")?;
    let catalog_version: String = row.try_get("catalog_version")?;
    let (_, found) = job_type_at(state, &catalog_version, &job_type).await?;
    let job_state: String = row.try_get("state")?;
    let visit: Option<Uuid> = row.try_get("visit_id")?;
    let started: Option<OffsetDateTime> = row.try_get("visit_started")?;
    let closed_at: Option<OffsetDateTime> = row.try_get("closed_at")?;
    let outcome: Option<String> = row.try_get("closed_outcome")?;
    let assigned: Option<time::Date> = row.try_get("assigned_day")?;
    let (state_code, state_label) = match (job_state.as_str(), visit) {
        ("placed", Some(_)) => (api::FieldJobState::Started, "begonnen".to_owned()),
        ("placed", None) => (api::FieldJobState::Open, "offen".to_owned()),
        ("submitted" | "accepted" | "settled", _) => {
            (api::FieldJobState::Done, "erledigt".to_owned())
        }
        _ => {
            let label = outcome.as_deref().and_then(Outcome::parse);
            let label = label.map_or(JobState::Failed.label(), Outcome::label);
            (api::FieldJobState::Failed, label.to_owned())
        }
    };
    let day = match (assigned, closed_at) {
        (Some(day), _) => crate::state::domain_day(day),
        (None, Some(at)) => berlin_day(at),
        (None, None) => state.today(),
    };
    Ok(HisJob {
        job: api::FieldJob {
            reference: row.try_get("reference")?,
            id: row.try_get("id")?,
            job_type_name: found.name.clone(),
            job_type,
            catalog_version,
            customer_name: row.try_get("customer_name")?,
            serial: row.try_get("serial")?,
            install: row.try_get("install")?,
            due: row.try_get("due")?,
            day: day.iso(),
            state: state_code,
            state_label,
            failed_visits: u32::try_from(row.try_get::<i16, _>("failed_visits")?).unwrap_or(0),
            attempts_allowed: u32::from(found.attempts),
            visit: visit.zip(started).map(|(id, at)| api::OpenVisit {
                id,
                started_at: rfc3339(at),
            }),
            not_before: row
                .try_get::<Option<String>, _>("not_before")?
                .as_deref()
                .and_then(crate::firm::day_of)
                .map(Date::iso),
            rework: crate::acceptance::rework_of_row(row)?,
        },
        location_label: row.try_get("location_label")?,
        street: row.try_get("street")?,
        house_number: row.try_get("house_number")?,
        addition: row.try_get("addition")?,
        postcode: row.try_get("postcode")?,
        town: row.try_get("town")?,
        document: row.try_get("document")?,
    })
}

/// The job of one of a Monteur's visits as an answer shows it after a change. It is
/// found by the visit, so the answer to a request sent again is there on another
/// day and after the job has gone to somebody else.
async fn job_after(
    state: &AppState,
    conn: &mut PgConnection,
    monteur: Uuid,
    job: Uuid,
    visit: Uuid,
) -> ApiResult<HisJob> {
    let which = Which {
        job: Some(job),
        visited: Some(visit),
        ..Which::default()
    };
    let mut found = his_jobs(state, conn, monteur, which).await?;
    found.pop().ok_or_else(Problem::internal)
}

/// His next open job of the same building.
async fn next_in_building(
    state: &AppState,
    conn: &mut PgConnection,
    monteur: Uuid,
    after: &HisJob,
) -> ApiResult<Option<Uuid>> {
    let open = his_jobs(state, conn, monteur, Which::default()).await?;
    let same = |job: &&HisJob| {
        job.job.id != after.job.id
            && job.job.visit.is_none()
            && (&job.street, &job.house_number, &job.addition, &job.postcode)
                == (
                    &after.street,
                    &after.house_number,
                    &after.addition,
                    &after.postcode,
                )
    };
    // A job of the same day comes before one planned for another.
    let today = open
        .iter()
        .filter(same)
        .find(|job| job.job.day == after.job.day);
    Ok(today
        .or_else(|| open.iter().find(same))
        .map(|job| job.job.id))
}

// ── Rows ─────────────────────────────────────────────────────────────────────

/// A visit with its job, both locked: the job first, as every change of a job
/// takes it.
struct Locked {
    visit: Uuid,
    job: results::JobFacts,
    job_type_id: String,
    job_state: String,
    serial: Option<String>,
    failed_visits: i16,
    /// Failed visits since the last return.
    round_failed_visits: i16,
    /// How often the job was returned.
    returns: i16,
    attempt: i16,
    state: String,
    started_at: OffsetDateTime,
    end_digest: Option<String>,
}

/// The visit `id` of this Monteur with its job, locked. A visit of somebody else is
/// as unknown as one that does not exist.
async fn lock(conn: &mut PgConnection, who: &FieldApp, id: Uuid) -> ApiResult<Locked> {
    let job_id: Option<Uuid> =
        sqlx::query_scalar("SELECT job_id FROM visit WHERE id = $1 AND monteur_id = $2")
            .bind(id)
            .bind(who.monteur_id)
            .fetch_optional(&mut *conn)
            .await?;
    let job_id = job_id.ok_or_else(Problem::not_found)?;
    let job = sqlx::query(
        "SELECT id, reference, state, job_type, catalog_version, document, serial, failed_visits,
                round_failed_visits, returns
         FROM job WHERE id = $1 FOR UPDATE",
    )
    .bind(job_id)
    .fetch_one(&mut *conn)
    .await?;
    let visit = sqlx::query(
        "SELECT attempt, state, started_at, end_digest FROM visit WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    if visit.try_get::<&str, _>("state")? == "open" {
        let held: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM assignment a JOIN job j ON j.id = a.job_id
             WHERE a.job_id = $1 AND a.monteur_id = $2 AND j.firm = $3)",
        )
        .bind(job_id)
        .bind(who.monteur_id)
        .bind(&who.firm)
        .fetch_one(&mut *conn)
        .await?;
        if !held {
            return Err(Problem::not_found());
        }
    }
    Ok(Locked {
        visit: id,
        job: results::JobFacts {
            id: job_id,
            reference: job.try_get("reference")?,
            catalog_version: job.try_get("catalog_version")?,
            document: job.try_get("document")?,
        },
        job_type_id: job.try_get("job_type")?,
        job_state: job.try_get("state")?,
        serial: job.try_get("serial")?,
        failed_visits: job.try_get("failed_visits")?,
        round_failed_visits: job.try_get("round_failed_visits")?,
        returns: job.try_get("returns")?,
        attempt: visit.try_get("attempt")?,
        state: visit.try_get("state")?,
        started_at: visit.try_get("started_at")?,
        end_digest: visit.try_get("end_digest")?,
    })
}

fn visit_view(
    id: Uuid,
    job: Uuid,
    attempt: i16,
    state: api::VisitState,
    started: OffsetDateTime,
    ended: Option<OffsetDateTime>,
) -> api::Visit {
    api::Visit {
        id,
        job_id: job,
        attempt: u32::try_from(attempt).unwrap_or(0),
        state,
        started_at: rfc3339(started),
        ended_at: ended.map(rfc3339),
    }
}

/// One history row of a job, in the caller's transaction. A failed visit and an
/// acknowledgement leave the state as it was.
pub async fn history(
    conn: &mut PgConnection,
    job: Uuid,
    now: OffsetDateTime,
    state: JobState,
    cause: HistoryCause,
    detail: &Value,
    by: &Command,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO job_history (id, job_id, seq, at, from_state, to_state, cause, detail, actor)
         VALUES ($1, $2,
                 (SELECT COALESCE(MAX(h.seq), 0) + 1 FROM job_history h WHERE h.job_id = $2),
                 $3, $4, $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(job)
    .bind(now)
    .bind(state.as_str())
    .bind(cause.as_str())
    .bind(detail)
    .bind(by.actor.record())
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes a flag, in the caller's transaction.
pub async fn flag(
    conn: &mut PgConnection,
    job: Option<Uuid>,
    kind: FlagKind,
    detail: &Value,
    now: OffsetDateTime,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO job_flag (id, job_id, kind, detail, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(job)
    .bind(kind.as_str())
    .bind(detail)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Removes the photos of a visit that `keep` does not name, rows and files. A file
/// goes only when no other visit holds the same bytes. A failure here loses
/// nothing that was asked for, so it is logged and not answered.
pub async fn drop_photos(state: &AppState, visit: Uuid, keep: &[String]) {
    let dropped = async {
        let digests: Vec<String> = sqlx::query_scalar(
            "DELETE FROM photo WHERE visit_id = $1 AND NOT (digest = ANY($2)) RETURNING digest",
        )
        .bind(visit)
        .bind(keep)
        .fetch_all(&state.pool)
        .await?;
        Ok::<_, sqlx::Error>(digests)
    };
    let Ok(mut digests) = dropped.await else {
        tracing::error!(visit_id = %visit, "replaced photos were not removed");
        return;
    };
    digests.sort();
    digests.dedup();
    let mut failed = 0;
    for digest in digests {
        if drop_file(state, digest).await.is_err() {
            failed += 1;
        }
    }
    if failed > 0 {
        tracing::error!(visit_id = %visit, failed, "a replaced photo's file was not removed");
    }
}

/// Removes the file of `digest` unless a row still names it, under the lock an
/// upload of the same bytes takes.
pub async fn drop_file(state: &AppState, digest: String) -> ApiResult<()> {
    let mut tx = tx::begin(&state.pool).await?;
    crate::photos::lock_blob(&mut tx, &digest).await?;
    let held: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM photo WHERE digest = $1)")
        .bind(&digest)
        .fetch_one(&mut *tx)
        .await?;
    if !held {
        let store = state.blobs.clone();
        tokio::task::spawn_blocking(move || store.delete(&digest))
            .await
            .map_err(|_| Problem::internal())?
            .map_err(|_| Problem::internal())?;
    }
    tx.commit().await?;
    Ok(())
}

/// Ends the open visits of `jobs` as not begun, for the firm's office (`by`
/// `firm`) or an erasure: a visit whose Monteur cannot end it must not hold its
/// job. `monteur` narrows to his
/// visits. The caller holds the jobs' rows; the visits count as no attempt, as one
/// a Monteur takes back does. Answers the visits, whose photos the caller drops
/// after its commit.
pub async fn abandon_for_firm(
    conn: &mut PgConnection,
    now: OffsetDateTime,
    jobs: &[Uuid],
    monteur: Option<Uuid>,
    by: &str,
    command: &Command,
) -> ApiResult<Vec<Uuid>> {
    let open = sqlx::query(
        "SELECT v.id, v.job_id, v.attempt, j.state FROM visit v JOIN job j ON j.id = v.job_id
         WHERE v.job_id = ANY($1) AND v.state = 'open' AND ($2::uuid IS NULL OR v.monteur_id = $2)
         ORDER BY v.id FOR UPDATE OF v",
    )
    .bind(jobs)
    .bind(monteur)
    .fetch_all(&mut *conn)
    .await?;
    let mut ended = Vec::with_capacity(open.len());
    for row in &open {
        let (visit, job): (Uuid, Uuid) = (row.try_get("id")?, row.try_get("job_id")?);
        sqlx::query("UPDATE visit SET state = 'abandoned', ended_at = $2 WHERE id = $1")
            .bind(visit)
            .bind(now)
            .execute(&mut *conn)
            .await?;
        let job_state = JobState::parse(&row.try_get::<String, _>("state")?);
        let job_state = job_state.ok_or_else(Problem::internal)?;
        let attempt: i16 = row.try_get("attempt")?;
        let detail = json!({ "visit_id": visit, "attempt": attempt, "by": by });
        let cause = HistoryCause::VisitAbandoned;
        history(&mut *conn, job, now, job_state, cause, &detail, command).await?;
        tracing::info!(job_id = %job, visit_id = %visit, by, "visit abandoned");
        ended.push(visit);
    }
    Ok(ended)
}

/// How far a phone's clock may run ahead of the service's.
const CLOCK_TOLERANCE: time::Duration = time::Duration::minutes(5);

/// The phone's finish time, if it sent one: not before the start, not ahead of the
/// service's clock. The receipt time stays the service's own.
fn finished_at(
    claim: Option<&str>,
    started: OffsetDateTime,
    now: OffsetDateTime,
) -> ApiResult<Option<OffsetDateTime>> {
    let Some(claim) = claim else { return Ok(None) };
    let refuse = |code: &str, sentence: &str| {
        Problem::invalid(sentence).faults(vec![Fault {
            field: "/finished_at".to_owned(),
            code: code.to_owned(),
            sentence: sentence.to_owned(),
        }])
    };
    let at = OffsetDateTime::parse(claim, &time::format_description::well_known::Rfc3339)
        .map_err(|_| refuse("not-a-time", explain::finished_not_a_time()))?;
    // The start is published in whole seconds; a phone that knows only that may claim it.
    if at < started.replace_nanosecond(0).unwrap_or(started) {
        return Err(refuse("before-start", explain::finished_before_start()));
    }
    if at > now + CLOCK_TOLERANCE {
        return Err(refuse("in-future", explain::finished_in_future()));
    }
    Ok(Some(at.max(started)))
}

// ── The start ────────────────────────────────────────────────────────────────

/// Begins a visit of one of his jobs.
#[utoipa::path(
    post, path = "/api/v1/field/jobs/{id}/visit", operation_id = "field_visit_start", tag = "field",
    params(("id" = Uuid, Path, description = "The job.")),
    request_body = api::Empty,
    responses(
        (status = 201, description = "The visit. His own open visit of the job is answered with `200`. `not-eligible` when firm or person may not do the work today; `wrong-state` when the job is not placed or today lies before its `not_before` day; `conflict` when someone else's visit is open.", body = api::Visit),
        (status = 200, description = "His own open visit of the job, begun before.", body = api::Visit),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn field_visit_start(
    State(state): State<AppState>,
    who: FieldApp,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<(StatusCode, Json<api::Visit>)> {
    let (firm, person) = firm_and_person(&state, &who.firm, &who.person)?;
    let mut tx = tx::begin(&state.pool).await?;
    // Only a job assigned to him is his to begin; any other is unknown to him.
    let job = sqlx::query(
        "SELECT j.state, j.job_type, j.catalog_version, j.failed_visits, j.not_before, j.returns
         FROM job j JOIN assignment a ON a.job_id = j.id
         WHERE j.id = $1 AND a.monteur_id = $2 AND j.firm = $3 FOR UPDATE OF j",
    )
    .bind(id)
    .bind(who.monteur_id)
    .bind(&who.firm)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::not_found)?;
    crate::jobs::check_site_authority(&state, &mut tx, id, &who.firm).await?;
    let open = sqlx::query(
        "SELECT id, monteur_id, attempt, started_at FROM visit WHERE job_id = $1 AND state = 'open'",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(open) = open {
        if open.try_get::<Uuid, _>("monteur_id")? != who.monteur_id {
            return Err(Problem::new(
                ProblemCode::Conflict,
                explain::visit_conflict(),
            ));
        }
        let visit = visit_view(
            open.try_get("id")?,
            id,
            open.try_get("attempt")?,
            api::VisitState::Open,
            open.try_get("started_at")?,
            None,
        );
        return Ok((StatusCode::OK, Json(visit)));
    }
    if job.try_get::<String, _>("state")? != JobState::Placed.as_str() {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::job_not_placed(),
        ));
    }
    let job_type: String = job.try_get("job_type")?;
    let version: String = job.try_get("catalog_version")?;
    let (catalog, found) = job_type_at(&state, &version, &job_type).await?;
    let today = state.today();
    // The job's earliest day holds on site too, whatever day it was assigned for.
    let not_before: Option<String> = job.try_get("not_before")?;
    if let Some(first) = not_before
        .as_deref()
        .and_then(crate::firm::day_of)
        .filter(|first| today < *first)
    {
        return Err(
            Problem::invalid(explain::visit_before(first)).faults(vec![Fault {
                field: "/day".to_owned(),
                code: "before-not-before".to_owned(),
                sentence: explain::visit_before(first),
            }]),
        );
    }
    let answer = decide(&catalog, &job_type, firm, Some(person), today)?;
    if !answer.eligible {
        let detail = explain::person_not_eligible(&person.holder.name, &found.name, today);
        return Err(not_eligible(detail, &answer));
    }
    let now = state.clock.now();
    let visit = Uuid::now_v7();
    // Every visit that closed came before this one: the failed ones and, for each
    // return, the submission it returned.
    let attempt = job
        .try_get::<i16, _>("failed_visits")?
        .saturating_add(job.try_get::<i16, _>("returns")?)
        .saturating_add(1);
    sqlx::query(
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link, state,
                            started_at, catalog_version, round)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'open', $8, $9, $10)",
    )
    .bind(visit)
    .bind(id)
    .bind(attempt)
    .bind(who.monteur_id)
    .bind(&who.firm)
    .bind(&who.person)
    .bind(who.link_id)
    .bind(now)
    .bind(&version)
    .bind(job.try_get::<i16, _>("returns")?)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, visit_id = %visit, attempt, "visit started");
    let view = visit_view(visit, id, attempt, api::VisitState::Open, now, None);
    Ok((StatusCode::CREATED, Json(view)))
}

// ── The submission ───────────────────────────────────────────────────────────

/// The upload of a visit a submission names for a capture: the newest with that
/// digest.
struct Upload {
    sharpness: u32,
    threshold: u32,
    bytes: u32,
    width: u32,
    height: u32,
    /// How many different pictures its capture had by then, this one included.
    pictures: u32,
}

async fn upload(
    conn: &mut PgConnection,
    visit: Uuid,
    capture: &str,
    digest: &str,
) -> ApiResult<Option<Upload>> {
    let row = sqlx::query(
        "SELECT p.sharpness, p.threshold, p.bytes, p.width, p.height,
                (SELECT COUNT(DISTINCT q.digest) FROM photo q
                 WHERE q.visit_id = p.visit_id AND q.capture = p.capture
                   AND q.upload <= p.upload) AS pictures
         FROM photo p
         WHERE p.visit_id = $1 AND p.capture = $2 AND p.digest = $3
         ORDER BY p.upload DESC LIMIT 1",
    )
    .bind(visit)
    .bind(capture)
    .bind(digest)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        let number = |column: &str| {
            row.try_get::<i32, _>(column)
                .map(|value| u32::try_from(value).unwrap_or(0))
        };
        Ok(Upload {
            sharpness: number("sharpness")?,
            threshold: number("threshold")?,
            bytes: number("bytes")?,
            width: number("width")?,
            height: number("height")?,
            pictures: u32::try_from(row.try_get::<i64, _>("pictures")?).unwrap_or(0),
        })
    })
    .transpose()
}

/// What the service holds of a submission: the evidence the domain decides over
/// and what the visit keeps. A photo is what was uploaded to this visit and that
/// capture, its finding what the service measured, and a reason for keeping it
/// counts only where the upload allowed one; nothing a client states about a
/// photo is read. A digest that names no such upload leaves its capture without
/// evidence.
async fn held(
    conn: &mut PgConnection,
    visit: Uuid,
    request: &api::SubmitVisit,
) -> ApiResult<Result<(Evidence, BTreeMap<String, Stored>), Vec<Fault>>> {
    let mut evidence = Evidence::default();
    let mut stored = BTreeMap::new();
    let mut found = Vec::new();
    for (name, input) in &request.captures {
        let field = format!("/captures/{name}");
        let Ok(id) = Id::parse(name) else {
            found.push(Fault {
                field,
                code: "unknown-capture".to_owned(),
                sentence: explain::unknown_capture(name),
            });
            continue;
        };
        let (captured, retained) = match input {
            api::CaptureInput::Opaque { value } => (
                Captured::Opaque(value.clone()),
                Stored::Opaque {
                    value: value.clone(),
                },
            ),
            api::CaptureInput::Text { value } => (
                Captured::Text(value.clone()),
                Stored::Text {
                    value: value.clone(),
                },
            ),
            api::CaptureInput::Reading { values } => (
                Captured::Reading(values.clone()),
                Stored::Reading {
                    values: values.clone(),
                },
            ),
            api::CaptureInput::Choice { option } => (
                Captured::Choice(option.clone()),
                Stored::Choice {
                    option: option.clone(),
                },
            ),
            api::CaptureInput::Scan { value, entered } => {
                if value.len() > fieldlink_core::limits::MAX_SCAN_BYTES {
                    found.push(Fault {
                        field: format!("{field}/value"),
                        code: "too-long".to_owned(),
                        sentence: explain::scan_too_long(),
                    });
                    continue;
                }
                (
                    Captured::Scan(value.clone()),
                    Stored::Scan {
                        value: value.clone(),
                        entered: *entered,
                    },
                )
            }
            api::CaptureInput::Photo { digest, kept } => {
                let Some(upload) = upload(conn, visit, name, digest).await? else {
                    continue;
                };
                let sharp = upload.sharpness >= upload.threshold;
                let may_keep = !sharp && photo::may_keep(upload.pictures);
                let kept = kept.as_ref().filter(|_| may_keep);
                if let Some(kept) = kept {
                    let reason = keep_reason(kept.reason);
                    let at = format!("{field}/kept");
                    if let Err(fault) = visit::check_keep(&at, reason, kept.note.as_deref()) {
                        found.extend(faults(vec![fault]));
                        continue;
                    }
                }
                let text = kept
                    .map(|kept| visit::kept_text(keep_reason(kept.reason), kept.note.as_deref()));
                (
                    Captured::Photo {
                        digest: digest.clone(),
                        findings: BTreeMap::from([(Check::Sharp, sharp)]),
                        kept: text,
                    },
                    Stored::Photo {
                        digest: digest.clone(),
                        sharpness: upload.sharpness,
                        threshold: upload.threshold,
                        bytes: upload.bytes,
                        width: upload.width,
                        height: upload.height,
                        kept: kept.cloned(),
                    },
                )
            }
        };
        evidence.captures.insert(id, captured);
        stored.insert(name.clone(), retained);
    }
    Ok(if found.is_empty() {
        Ok((evidence, stored))
    } else {
        Err(found)
    })
}

/// The facts a job brings to its completeness decision.
fn job_facts(locked: &Locked, job_type: &JobType) -> JobFacts {
    let stated: Vec<String> = locked
        .job
        .document
        .get("facts")
        .and_then(|facts| serde_json::from_value(facts.clone()).ok())
        .unwrap_or_default();
    let mut facts: Vec<Id> = Vec::new();
    for fact in &stated {
        if let Ok(id) = Id::parse(fact)
            && !facts.contains(&id)
        {
            facts.push(id);
        }
    }
    JobFacts {
        device: locked.serial.clone().map(|serial| Device { serial }),
        registers: locked.job.registers(job_type),
        facts,
    }
}

/// What a submitted visit sent, from its result document and the captures that filled it.
fn done_summary(
    state: &AppState,
    job_type: &JobType,
    document: &Value,
    next: Option<Uuid>,
) -> api::VisitSummary {
    let lines = if document["old_device"].is_object() {
        device_lines(document)
    } else {
        capture_lines(job_type, &document["data"])
    };
    api::VisitSummary {
        title: explain::summary_done().to_owned(),
        recipient: state.directory.auftraggeber.name.clone(),
        lines,
        held: document["marks"]
            .as_array()
            .is_some_and(|marks| !marks.is_empty()),
        next_job_id: next,
    }
}

/// A device exchange's lines: both serials with their readings, the seals and the photos.
fn device_lines(document: &Value) -> Vec<api::SummaryLine> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let line = |label: &str, value: String| api::SummaryLine {
        label: label.to_owned(),
        value,
    };
    let mut lines = Vec::new();
    let mut photos = 0_u32;
    for (key, name) in [
        ("old_device", explain::summary::OLD),
        ("new_device", explain::summary::NEW),
    ] {
        let device = &document[key];
        lines.push(line(name, text(&device["serial"])));
        for reading in device["readings"].as_array().into_iter().flatten() {
            lines.push(line(
                &text(&reading["register"]),
                explain::reading_german(
                    reading["value"].as_str().unwrap_or_default(),
                    reading["unit"].as_str().unwrap_or_default(),
                ),
            ));
        }
        if device["photo"].is_object() {
            photos += 1;
        }
    }
    if let Some(seals) = document["seals"]["label"].as_str() {
        lines.push(line(explain::summary::SEALS, seals.to_owned()));
    }
    lines.push(line(explain::summary::PHOTOS, photos.to_string()));
    lines
}

/// Any other result's lines: each shared capture under its label, a choice by its option's
/// label, and a signed record by its label alone, since its bytes say nothing to a person.
fn capture_lines(job_type: &JobType, data: &Value) -> Vec<api::SummaryLine> {
    let mut lines = Vec::new();
    for (_, capture) in job_type.captures() {
        let value = match capture.fills {
            Some(ResultField::OutcomeCode) => data["outcome_code"].as_str(),
            Some(ResultField::TestReference) => data["test_reference"].as_str(),
            Some(ResultField::Observation) => data["observations"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|seen| seen["capture"].as_str() == Some(capture.id.as_str()))
                .and_then(|seen| seen["value"].as_str()),
            Some(ResultField::Record) if data["record_b64"].is_string() => Some(""),
            _ => None,
        };
        let Some(value) = value else { continue };
        let value = match &capture.kind {
            CaptureKind::Choice { options } => options
                .iter()
                .find(|option| option.id.as_str() == value)
                .map_or(value, |option| option.label.as_str()),
            _ => value,
        };
        lines.push(api::SummaryLine {
            label: capture.label.clone(),
            value: value.to_owned(),
        });
    }
    lines
}

/// The answer to a submission, from what is stored: the same for the request that
/// closed the visit and for its repetition.
async fn submitted_answer(
    state: &AppState,
    conn: &mut PgConnection,
    who: &FieldApp,
    locked: &Locked,
) -> ApiResult<api::VisitEnded> {
    let ended: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT ended_at FROM visit WHERE id = $1")
            .bind(locked.visit)
            .fetch_one(&mut *conn)
            .await?;
    let document: String = sqlx::query_scalar(
        "SELECT document FROM result WHERE job_id = $1
         ORDER BY created_at DESC, visit_id DESC LIMIT 1",
    )
    .bind(locked.job.id)
    .fetch_one(&mut *conn)
    .await?;
    let document: Value = serde_json::from_str(&document).map_err(|_| Problem::internal())?;
    let (_, job_type) =
        job_type_at(state, &locked.job.catalog_version, &locked.job_type_id).await?;
    let job = job_after(state, conn, who.monteur_id, locked.job.id, locked.visit).await?;
    let next = next_in_building(state, conn, who.monteur_id, &job).await?;
    Ok(api::VisitEnded {
        visit: visit_view(
            locked.visit,
            locked.job.id,
            locked.attempt,
            api::VisitState::Submitted,
            locked.started_at,
            ended,
        ),
        summary: done_summary(state, &job_type, &document, next),
        job: job.job,
    })
}

/// Submits a visit's evidence. The service decides again whether it is complete.
#[utoipa::path(
    post, path = "/api/v1/field/visits/{id}/submit", operation_id = "field_submit", tag = "field",
    params(("id" = Uuid, Path, description = "His open visit.")),
    request_body = api::SubmitVisit,
    responses(
        (status = 200, description = "The visit is closed and the job submitted. The same body again gets the same answer; another body `wrong-state`. `not-complete` with a fault per unmet item; `not-eligible`; `invalid-input`.", body = api::VisitEnded),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction from the lock to the commit, in the order it decides and writes"
)]
pub async fn field_submit(
    State(state): State<AppState>,
    who: FieldApp,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::SubmitVisit>,
) -> ApiResult<Json<api::VisitEnded>> {
    let (firm, person) = firm_and_person(&state, &who.firm, &who.person)?;
    let body = serde_json::to_vec(&request).map_err(|_| Problem::internal())?;
    let digest = blobs::digest_of(&body);
    let mut tx = tx::begin(&state.pool).await?;
    let locked = lock(&mut tx, &who, id).await?;
    if locked.state != "open" {
        // The same content again is the first answer; anything else comes too late.
        if locked.state == "submitted" && locked.end_digest.as_deref() == Some(digest.as_str()) {
            return Ok(Json(
                submitted_answer(&state, &mut tx, &who, &locked).await?,
            ));
        }
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::visit_closed(),
        ));
    }
    crate::jobs::check_site_authority(&state, &mut tx, locked.job.id, &who.firm).await?;
    if locked.job_state != JobState::Placed.as_str() {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::job_not_placed(),
        ));
    }
    let (catalog, job_type) =
        job_type_at(&state, &locked.job.catalog_version, &locked.job_type_id).await?;
    // The work was allowed or not on the day it began, whenever the phone sends it.
    let day = berlin_day(locked.started_at);
    let answer = decide(&catalog, &locked.job_type_id, firm, Some(person), day)?;
    if !answer.eligible {
        let detail = explain::person_not_eligible(&person.holder.name, &job_type.name, day);
        return Err(not_eligible(detail, &answer));
    }
    let (evidence, mut stored) = match held(&mut tx, id, &request).await? {
        Ok(held) => held,
        Err(found) => {
            return Err(Problem::invalid(explain::submission_invalid()).faults(found));
        }
    };
    let facts = job_facts(&locked, &job_type);
    let completeness = complete(&catalog, &job_type.id, &facts, &evidence).map_err(|refusal| {
        Problem::invalid(refusal.sentence.clone()).faults(vec![Fault {
            field: "/captures".to_owned(),
            code: refusal.code.as_str().to_owned(),
            sentence: refusal.sentence,
        }])
    })?;
    if !completeness.complete {
        let unmet = completeness
            .items
            .iter()
            .map(|item| Fault {
                field: match &item.register {
                    Some(register) => format!("/captures/{}/values/{register}", item.capture),
                    None => format!("/captures/{}", item.capture),
                },
                code: item.code.as_str().to_owned(),
                sentence: item.sentence.clone(),
            })
            .collect();
        return Err(Problem::new(ProblemCode::NotComplete, explain::not_complete()).faults(unmet));
    }

    let now = state.clock.now();
    let finished = finished_at(request.finished_at.as_deref(), locked.started_at, now)?;
    let decision = decision_record(&state, &catalog, &job_type, firm, person, day)?;
    let terms = crate::acceptance::job_terms(&state, &mut tx, locked.job.id).await?;
    // A validation-only capture has served its purpose when completeness passes.
    for (_, capture) in job_type.captures() {
        if !job_type.exposes_capture(capture) {
            stored.remove(capture.id.as_str());
        }
    }
    let captures = serde_json::to_value(&stored).map_err(|_| Problem::internal())?;
    sqlx::query(
        "UPDATE visit SET state = 'submitted', ended_at = $2, ended_link = $3, captures = $4,
                          completeness = $5, end_digest = $6, eligibility = $7, finished_at = $8
         WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .bind(who.link_id)
    .bind(&captures)
    .bind(serde_json::to_value(&completeness).map_err(|_| Problem::internal())?)
    .bind(&digest)
    .bind(&decision)
    .bind(finished)
    .execute(&mut *tx)
    .await?;
    let firm_name = firm.name.clone();
    let notice = crate::acceptance::issue_notice(
        &state,
        &mut tx,
        &crate::acceptance::NewNotice {
            job: locked.job.id,
            visit: id,
            reference: &locked.job.reference,
            firm: &who.firm,
            firm_name: &firm_name,
            at: now,
            working_days: terms.acceptance_working_days,
            link: who.link_id,
        },
    )
    .await?;
    let submission = results::Submission {
        visit: id,
        attempt: locked.attempt,
        started_at: locked.started_at,
        finished_at: finished,
        firm: &who.firm,
        firm_name: &firm_name,
        person: &who.person,
        captures: &stored,
    };
    let named = results::store(
        &state,
        &mut tx,
        now,
        &job_type,
        &locked.job,
        Some(&submission),
        id,
    )
    .await?;
    let marks: Vec<Value> = completeness
        .marks
        .iter()
        .map(|mark| json!({ "code": mark.code.as_str(), "label": explain::photo_kept_label() }))
        .collect();
    let data = Appointment {
        reference: &locked.job.reference,
        id: id.to_string(),
        status: Status::Completed,
        // The day of the work: a visit finished in a cellar and sent after midnight keeps its day.
        on: berlin_day(finished.unwrap_or(now)),
        slot: None,
        performer: Some(&firm_name),
        reason: None,
        responsible: None,
        extension: json!({
            "job_id": locked.job.id,
            "visit_id": id,
            "attempt": locked.attempt,
            "firm": who.firm,
            "result": named.event(),
            "started_at": rfc3339(locked.started_at),
            "ended_at": rfc3339(now),
            "held": !marks.is_empty(),
            "marks": marks,
            "accept_by": notice.accept_by.iso(),
            "returns": locked.returns,
        }),
    }
    .document();
    let event = |job: &Moving| NewEvent {
        job_id: Some(job.id),
        kind: kinds::JOB_SUBMITTED,
        subject: job.reference.clone(),
        data: data.clone(),
    };
    let moving = Moving {
        id: locked.job.id,
        reference: locked.job.reference.clone(),
        from: JobState::Placed,
    };
    let detail = json!({ "visit_id": id, "attempt": locked.attempt });
    let change = Change {
        to: JobState::Submitted,
        cause: HistoryCause::Submitted,
        detail: &detail,
        by: &by,
    };
    move_jobs(&mut tx, &state, now, &[moving], &change, Some(&event)).await?;
    for mark in &completeness.marks {
        let detail = json!({
            "visit_id": id,
            "capture": mark.capture.as_str(),
            "reason": mark.reason,
        });
        flag(
            &mut tx,
            Some(locked.job.id),
            FlagKind::PhotoKept,
            &detail,
            now,
        )
        .await?;
    }
    // The sample is decided once, at the first submission; a mark never holds a job.
    if locked.returns == 0
        && fieldlink_core::sample::picked(
            &state.sample_key.0,
            &locked.job.id.to_string(),
            terms.sample_percent,
        )
    {
        let detail = json!({ "visit_id": id });
        flag(&mut tx, Some(locked.job.id), FlagKind::Sample, &detail, now).await?;
    }
    sqlx::query("DELETE FROM assignment WHERE job_id = $1")
        .bind(locked.job.id)
        .execute(&mut *tx)
        .await?;
    let answer = submitted_answer(&state, &mut tx, &who, &locked).await?;
    tx.commit().await?;
    tracing::info!(job_id = %locked.job.id, visit_id = %id, "visit submitted");
    crate::delivery::wake(&state);
    let named: Vec<String> = stored
        .values()
        .filter_map(|capture| match capture {
            Stored::Photo { digest, .. } => Some(digest.clone()),
            _ => None,
        })
        .collect();
    drop_photos(&state, id, &named).await;
    Ok(Json(answer))
}

// ── An outcome, and a visit taken back ───────────────────────────────────────

/// What a visit that ended with an outcome sent.
fn ended_summary(
    state: &AppState,
    outcome: Outcome,
    reason: Option<OutcomeReason>,
    party: Party,
    attempt: i16,
    job: &HisJob,
    next: Option<Uuid>,
) -> api::VisitSummary {
    let line = |label: &str, value: &str| api::SummaryLine {
        label: label.to_owned(),
        value: value.to_owned(),
    };
    let mut lines = vec![line(explain::summary::OUTCOME, outcome.label())];
    if let Some(reason) = reason {
        lines.push(line(explain::summary::REASON, reason.label()));
    }
    lines.push(line(explain::summary::RESPONSIBLE, party.label()));
    let visit = explain::attempt_of(
        u32::try_from(attempt).unwrap_or(0),
        job.job.attempts_allowed,
    );
    lines.push(line(explain::summary::VISIT, &visit));
    api::VisitSummary {
        title: explain::summary_ended().to_owned(),
        recipient: state.directory.auftraggeber.name.clone(),
        lines,
        held: job.job.state == api::FieldJobState::Failed,
        next_job_id: next,
    }
}

/// The answer to an outcome, from what is stored.
async fn failed_answer(
    state: &AppState,
    conn: &mut PgConnection,
    who: &FieldApp,
    locked: &Locked,
) -> ApiResult<api::VisitEnded> {
    let row = sqlx::query("SELECT ended_at, outcome, reason, party FROM visit WHERE id = $1")
        .bind(locked.visit)
        .fetch_one(&mut *conn)
        .await?;
    let text = |column: &str| row.try_get::<Option<String>, _>(column);
    let outcome = text("outcome")?.as_deref().and_then(Outcome::parse);
    let party = text("party")?.as_deref().and_then(Party::parse);
    let (Some(outcome), Some(party)) = (outcome, party) else {
        return Err(Problem::internal());
    };
    let reason = text("reason")?.as_deref().and_then(OutcomeReason::parse);
    // A job that stays with the firm is still assigned; one that failed is his of today.
    let job = job_after(state, conn, who.monteur_id, locked.job.id, locked.visit).await?;
    let next = next_in_building(state, conn, who.monteur_id, &job).await?;
    Ok(api::VisitEnded {
        visit: visit_view(
            locked.visit,
            locked.job.id,
            locked.attempt,
            api::VisitState::Failed,
            locked.started_at,
            row.try_get("ended_at")?,
        ),
        summary: ended_summary(state, outcome, reason, party, locked.attempt, &job, next),
        job: job.job,
    })
}

/// Ends a visit without the work, with an outcome.
#[utoipa::path(
    post, path = "/api/v1/field/visits/{id}/outcome", operation_id = "field_outcome", tag = "field",
    params(("id" = Uuid, Path, description = "His open visit.")),
    request_body = api::OutcomeInput,
    responses(
        (status = 200, description = "The visit is closed. The job stays with the firm, or has failed. The same body again gets the same answer; another body `wrong-state`. `invalid-input` with faults on `/outcome`, `/reason`, `/note` and `/photo`.", body = api::VisitEnded),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction from the lock to the commit, in the order it writes"
)]
pub async fn field_outcome(
    State(state): State<AppState>,
    who: FieldApp,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::OutcomeInput>,
) -> ApiResult<Json<api::VisitEnded>> {
    let (firm, _) = firm_and_person(&state, &who.firm, &who.person)?;
    let body = serde_json::to_vec(&request).map_err(|_| Problem::internal())?;
    let digest = blobs::digest_of(&body);
    let mut tx = tx::begin(&state.pool).await?;
    let locked = lock(&mut tx, &who, id).await?;
    if locked.state != "open" {
        if locked.state == "failed" && locked.end_digest.as_deref() == Some(digest.as_str()) {
            return Ok(Json(failed_answer(&state, &mut tx, &who, &locked).await?));
        }
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::visit_closed(),
        ));
    }
    crate::jobs::check_site_authority(&state, &mut tx, locked.job.id, &who.firm).await?;
    if locked.job_state != JobState::Placed.as_str() {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::job_not_placed(),
        ));
    }
    let refused = |found: Vec<DomainFault>| {
        Problem::invalid(explain::outcome_invalid()).faults(faults(found))
    };
    // A photo is one that was uploaded to this visit as the outcome's.
    let photo = match request.photo.as_deref().filter(|digest| !digest.is_empty()) {
        Some(named) => upload(&mut tx, id, "outcome", named)
            .await?
            .map(|_| named.to_owned()),
        None => None,
    };
    let end = VisitEnd::read(
        &request.outcome,
        request.reason.as_deref(),
        request.note.clone(),
        photo,
    )
    .map_err(refused)?;
    let party = visit::check_end(&end).map_err(refused)?;
    let note = end
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());

    let (catalog, job_type) =
        job_type_at(&state, &locked.job.catalog_version, &locked.job_type_id).await?;
    if !job_type.profile().allowed_outcomes.contains(&end.outcome) {
        let detail = "Dieser Abschluss ist für den Auftragstyp nicht freigegeben.";
        return Err(Problem::invalid(detail).faults(vec![Fault {
            field: "/outcome".to_owned(),
            code: "outcome-not-allowed".to_owned(),
            sentence: detail.to_owned(),
        }]));
    }
    // A rework round counts its attempts afresh.
    let before = u8::try_from(locked.round_failed_visits).unwrap_or(u8::MAX);
    let after = visit::after_failure(before, job_type.attempts, end.outcome);
    let decision = match firm_and_person(&state, &who.firm, &who.person) {
        Ok((firm, person)) => decision_record(
            &state,
            &catalog,
            &job_type,
            firm,
            person,
            berlin_day(locked.started_at),
        )?,
        Err(_) => json!({ "firm": null, "person": null, "nachweise": [] }),
    };
    let last = after == JobState::Failed;
    let now = state.clock.now();
    let finished = finished_at(request.finished_at.as_deref(), locked.started_at, now)?;
    sqlx::query(
        "UPDATE visit SET state = 'failed', ended_at = $2, ended_link = $3, outcome = $4,
                          reason = $5, party = $6, note = $7, outcome_photo = $8, end_digest = $9,
                          eligibility = $10, finished_at = $11
         WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .bind(who.link_id)
    .bind(end.outcome.as_str())
    .bind(end.reason.map(OutcomeReason::as_str))
    .bind(party.as_str())
    .bind(note)
    .bind(end.photo.as_deref())
    .bind(&digest)
    .bind(&decision)
    .bind(finished)
    .execute(&mut *tx)
    .await?;
    let failed_visits = locked.failed_visits.saturating_add(1);
    sqlx::query(
        "UPDATE job SET failed_visits = $2, round_failed_visits = round_failed_visits + 1
         WHERE id = $1",
    )
    .bind(locked.job.id)
    .bind(failed_visits)
    .execute(&mut *tx)
    .await?;
    let detail = json!({
        "visit_id": id,
        "attempt": locked.attempt,
        "outcome": end.outcome.as_str(),
        "reason": end.reason.map(OutcomeReason::as_str),
    });
    let cause = HistoryCause::VisitFailed;
    history(
        &mut tx,
        locked.job.id,
        now,
        JobState::Placed,
        cause,
        &detail,
        &by,
    )
    .await?;
    let coded = |code: &str, label: &str| json!({ "code": code, "label": label });
    let outcome = coded(end.outcome.as_str(), end.outcome.label());
    let responsible = coded(party.as_str(), party.label());
    // A sentence staff read: the outcome, and its reason where it has one.
    let sentence = end.reason.map_or_else(
        || end.outcome.label().to_owned(),
        |reason| format!("{}: {}", end.outcome.label(), reason.label()),
    );
    let visit_failed = NewEvent {
        job_id: Some(locked.job.id),
        kind: kinds::VISIT_FAILED,
        subject: locked.job.reference.clone(),
        data: Appointment {
            reference: &locked.job.reference,
            id: id.to_string(),
            status: Status::Failed,
            // The day of the work, as for a submission.
            on: berlin_day(finished.unwrap_or(now)),
            slot: None,
            performer: Some(&firm.name),
            reason: Some(sentence),
            responsible: Some(party.as_str()),
            extension: json!({
                "job_id": locked.job.id,
                "visit_id": id,
                "attempt": locked.attempt,
                "attempts_allowed": job_type.attempts,
                "firm": who.firm,
                "outcome": outcome,
                "reason": end.reason.map(|reason| coded(reason.as_str(), reason.label())),
                "photo": end.photo.is_some(),
                "final": last,
                "ended_at": rfc3339(now),
            }),
        }
        .document(),
    };
    events::append(&mut tx, &state.source(), now, &by, &[visit_failed]).await?;
    if last {
        let named = results::store(&state, &mut tx, now, &job_type, &locked.job, None, id).await?;
        let data = json!({
            "job_id": locked.job.id,
            "failed_visits": failed_visits,
            "outcome": outcome,
            "responsible": responsible,
            "result": named.event(),
        });
        let event = |job: &Moving| NewEvent {
            job_id: Some(job.id),
            kind: kinds::JOB_FAILED,
            subject: job.reference.clone(),
            data: data.clone(),
        };
        let moving = Moving {
            id: locked.job.id,
            reference: locked.job.reference.clone(),
            from: JobState::Placed,
        };
        let detail = json!({ "visit_id": id, "failed_visits": failed_visits });
        let change = Change {
            to: JobState::Failed,
            cause: HistoryCause::Failed,
            detail: &detail,
            by: &by,
        };
        move_jobs(&mut tx, &state, now, &[moving], &change, Some(&event)).await?;
        let detail = json!({
            "visit_id": id,
            "failed_visits": failed_visits,
            "outcome": end.outcome.as_str(),
            "party": party.as_str(),
        });
        flag(
            &mut tx,
            Some(locked.job.id),
            FlagKind::JobFailed,
            &detail,
            now,
        )
        .await?;
        sqlx::query("DELETE FROM assignment WHERE job_id = $1")
            .bind(locked.job.id)
            .execute(&mut *tx)
            .await?;
    }
    let answer = failed_answer(&state, &mut tx, &who, &locked).await?;
    tx.commit().await?;
    tracing::info!(
        job_id = %locked.job.id,
        visit_id = %id,
        outcome = end.outcome.as_str(),
        last,
        "visit ended with an outcome"
    );
    crate::delivery::wake(&state);
    let keep: Vec<String> = end.photo.into_iter().collect();
    drop_photos(&state, id, &keep).await;
    Ok(Json(answer))
}

/// Takes a begun visit back; it counts nothing.
#[utoipa::path(
    post, path = "/api/v1/field/visits/{id}/abandon", operation_id = "field_abandon", tag = "field",
    params(("id" = Uuid, Path, description = "His open visit.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The job, open again. `wrong-state` unless the visit is open.", body = api::VisitAbandoned),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn field_abandon(
    State(state): State<AppState>,
    who: FieldApp,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::VisitAbandoned>> {
    let mut tx = tx::begin(&state.pool).await?;
    let locked = lock(&mut tx, &who, id).await?;
    if locked.state != "open" {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::visit_closed(),
        ));
    }
    let now = state.clock.now();
    sqlx::query(
        "UPDATE visit SET state = 'abandoned', ended_at = $2, ended_link = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .bind(who.link_id)
    .execute(&mut *tx)
    .await?;
    let job_state = JobState::parse(&locked.job_state).ok_or_else(Problem::internal)?;
    let detail = json!({ "visit_id": id, "attempt": locked.attempt });
    let cause = HistoryCause::VisitAbandoned;
    history(&mut tx, locked.job.id, now, job_state, cause, &detail, &by).await?;
    let job = job_after(&state, &mut tx, who.monteur_id, locked.job.id, id).await?;
    tx.commit().await?;
    tracing::info!(job_id = %locked.job.id, visit_id = %id, "visit abandoned");
    drop_photos(&state, id, &[]).await;
    Ok(Json(api::VisitAbandoned { job: job.job }))
}

// ── A job's visits, as the Auftraggeber and the firm see them ────────────────

fn photo_view(row: &PgRow, kept: Option<&api::KeepInput>) -> ApiResult<api::PhotoView> {
    let number = |column: &str| {
        row.try_get::<i32, _>(column)
            .map(|value| u32::try_from(value).unwrap_or(0))
    };
    let (sharpness, threshold) = (number("sharpness")?, number("threshold")?);
    Ok(api::PhotoView {
        digest: row.try_get("digest")?,
        bytes: number("bytes")?,
        width: number("width")?,
        height: number("height")?,
        sharpness,
        threshold,
        sharp: sharpness >= threshold,
        kept: kept.map(kept_view),
    })
}

fn kept_view(kept: &api::KeepInput) -> api::KeptView {
    let reason: KeepReason = keep_reason(kept.reason);
    api::KeptView {
        reason: label(reason.as_str(), reason.label()),
        note: kept.note.clone(),
    }
}

/// The evidence of a submitted visit in step order.
fn capture_views(
    job_type: &JobType,
    registers: &[fieldlink_core::Register],
    serial: Option<&str>,
    stored: &BTreeMap<String, Stored>,
) -> Vec<api::CaptureView> {
    let mut out = Vec::new();
    for (step, capture) in job_type.captures() {
        let Some(recorded) = stored.get(capture.id.as_str()) else {
            continue;
        };
        let mut view = api::CaptureView {
            text: None,
            step: step.id.as_str().to_owned(),
            step_label: step.label.clone(),
            capture: capture.id.as_str().to_owned(),
            label: capture.label.clone(),
            kind: api::RecordedKind::Scan,
            scan: None,
            readings: None,
            photo: None,
            choice: None,
        };
        match recorded {
            Stored::Text { value } => {
                view.kind = api::RecordedKind::Text;
                view.text = Some(value.clone());
            }
            Stored::Opaque { .. } => view.kind = api::RecordedKind::Opaque,
            Stored::Scan { value, entered } => {
                let compared = matches!(
                    capture.kind,
                    CaptureKind::Scan {
                        expect: Some(Fact::DeviceSerial)
                    }
                );
                view.scan = Some(api::ScanView {
                    raw: value.clone(),
                    serial: scan::serial_of(value).to_owned(),
                    entered: *entered,
                    expected: serial.filter(|_| compared).map(str::to_owned),
                });
            }
            Stored::Reading { values } => {
                view.kind = api::RecordedKind::Reading;
                let readings = registers.iter().filter_map(|register| {
                    Some(api::ReadingView {
                        register: register.code.clone(),
                        unit: match register.unit {
                            fieldlink_core::Unit::KWh => api::Unit::KWh,
                            fieldlink_core::Unit::M3 => api::Unit::M3,
                        },
                        value: values.get(&register.code)?.clone(),
                    })
                });
                view.readings = Some(readings.collect());
            }
            Stored::Photo {
                digest,
                sharpness,
                threshold,
                bytes,
                width,
                height,
                kept,
            } => {
                view.kind = api::RecordedKind::Photo;
                view.photo = Some(api::PhotoView {
                    digest: digest.clone(),
                    bytes: *bytes,
                    width: *width,
                    height: *height,
                    sharpness: *sharpness,
                    threshold: *threshold,
                    sharp: sharpness >= threshold,
                    kept: kept.as_ref().map(kept_view),
                });
            }
            Stored::Choice { option } => {
                view.kind = api::RecordedKind::Choice;
                let chosen = match &capture.kind {
                    CaptureKind::Choice { options } => {
                        options.iter().find(|known| known.id.as_str() == option)
                    }
                    _ => None,
                };
                view.choice = Some(api::ChoiceView {
                    option: option.clone(),
                    label: chosen.map_or_else(|| option.clone(), |known| known.label.clone()),
                });
            }
        }
        out.push(view);
    }
    out
}

/// „Darf er?" as decided when a visit closes, with the Nachweis records it was held
/// against: what the record shows a year later, whatever the directory says then.
pub fn decision_record(
    _state: &AppState,
    catalog: &Catalog,
    job_type: &JobType,
    firm: &FirmFile,
    person: &Person,
    on: Date,
) -> ApiResult<Value> {
    let of_firm = decide(catalog, job_type.id.as_str(), firm, None, on)?;
    let mut of_person = decide(catalog, job_type.id.as_str(), firm, Some(person), on)?;
    of_person
        .reasons
        .retain(|reason| reason.subject == fieldlink_core::Subject::Person);
    of_person.eligible = of_person.reasons.is_empty();
    if of_person.eligible {
        of_person.from = None;
    }
    let mut nachweise = Vec::new();
    for (subject, holder, requirements) in [
        ("firm", &firm.holder(), &job_type.requires_firm),
        ("person", &person.holder, &job_type.requires_person),
    ] {
        for requirement in requirements {
            let kind = catalog.nachweis_kinds().get(&requirement.nachweis);
            for record in holder
                .nachweise
                .iter()
                .filter(|record| record.kind == requirement.nachweis)
            {
                nachweise.push(json!({
                    "subject": subject,
                    "kind": requirement.nachweis.as_str(),
                    "label": kind.map_or(requirement.nachweis.as_str(), |kind| kind.label.as_str()),
                    "holder": holder.name,
                    "scope": requirement.scope.as_ref().map(Id::as_str),
                    "valid_from": record.valid_from.iso(),
                    "valid_until": record.valid_until.map(Date::iso),
                    "rule": kind.and_then(|kind| kind.rule.as_ref()).map(fieldlink_core::RuleId::as_str),
                }));
            }
        }
    }
    Ok(json!({
        "firm": serde_json::to_value(&of_firm).map_err(|_| Problem::internal())?,
        "person": serde_json::to_value(&of_person).map_err(|_| Problem::internal())?,
        "nachweise": nachweise,
    }))
}

/// „Darf er?" for firm and person on the day a visit began, under the visit's
/// catalogue version; `None` when the data directory no longer holds them.
fn visit_eligibility(
    state: &AppState,
    catalog: &Catalog,
    job_type: &str,
    firm: &str,
    person: &str,
    on: Date,
) -> Option<api::VisitEligibility> {
    let firm = state.firm(firm)?;
    let person = firm.person(person)?;
    let of_firm = decide(catalog, job_type, firm, None, on).ok()?;
    let mut of_person = decide(catalog, job_type, firm, Some(person), on).ok()?;
    // The person's answer is about the person: the firm's reasons are the firm's.
    of_person
        .reasons
        .retain(|reason| reason.subject == fieldlink_core::Subject::Person);
    of_person.eligible = of_person.reasons.is_empty();
    if of_person.eligible {
        of_person.from = None;
    }
    Some(api::VisitEligibility {
        firm: eligibility_view(&of_firm).ok()?,
        person: eligibility_view(&of_person).ok()?,
    })
}

/// The visits of a job, oldest first. Who did a visit is said once it is closed.
#[allow(
    clippy::too_many_lines,
    reason = "one view, field by field, from the visit's row"
)]
pub async fn views(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Vec<api::VisitView>> {
    let visits = sqlx::query(
        "SELECT v.id, v.attempt, v.state, v.started_at, v.ended_at, v.finished_at, v.firm, v.person,
                v.catalog_version, v.captures, v.outcome, v.reason, v.note,
                COALESCE(settled_party(v.id, v.party), v.party) AS party,
                EXISTS (SELECT 1 FROM statement_line l WHERE l.visit_id = v.id) AS on_statement,
                v.outcome_photo, m.name AS person_name
         FROM visit v JOIN monteur m ON m.id = v.monteur_id
         WHERE v.job_id = $1 ORDER BY v.started_at, v.id",
    )
    .bind(job)
    .fetch_all(&mut *conn)
    .await?;
    if visits.is_empty() {
        return Ok(Vec::new());
    }
    let row = sqlx::query(
        "SELECT reference, job_type, catalog_version, document, serial FROM job WHERE id = $1",
    )
    .bind(job)
    .fetch_one(&mut *conn)
    .await?;
    let facts = results::JobFacts {
        id: job,
        reference: row.try_get("reference")?,
        catalog_version: row.try_get("catalog_version")?,
        document: row.try_get("document")?,
    };
    let job_type_id: String = row.try_get("job_type")?;
    let serial: Option<String> = row.try_get("serial")?;
    let ids = visits
        .iter()
        .map(|visit| visit.try_get("id"))
        .collect::<Result<Vec<Uuid>, _>>()?;
    let mut disputes = crate::disputes::of_visits(conn, &ids).await?;
    let mut out = Vec::with_capacity(visits.len());
    for visit in &visits {
        let id: Uuid = visit.try_get("id")?;
        let version: String = visit.try_get("catalog_version")?;
        let (catalog, job_type) = job_type_at(state, &version, &job_type_id).await?;
        let state_text: String = visit.try_get("state")?;
        let visit_state = match state_text.as_str() {
            "open" => api::VisitState::Open,
            "submitted" => api::VisitState::Submitted,
            "failed" => api::VisitState::Failed,
            _ => api::VisitState::Abandoned,
        };
        let closed = visit_state != api::VisitState::Open;
        let firm: String = visit.try_get("firm")?;
        let person: String = visit.try_get("person")?;
        let started: OffsetDateTime = visit.try_get("started_at")?;
        let text = |column: &str| visit.try_get::<Option<String>, _>(column);
        let outcome = text("outcome")?.as_deref().and_then(Outcome::parse);
        let reason = text("reason")?.as_deref().and_then(OutcomeReason::parse);
        let party = text("party")?.as_deref().and_then(Party::parse);
        let outcome_photo = match text("outcome_photo")? {
            Some(digest) => {
                let photo = sqlx::query(
                    "SELECT digest, bytes, width, height, sharpness, threshold FROM photo
                     WHERE visit_id = $1 AND digest = $2 ORDER BY upload DESC LIMIT 1",
                )
                .bind(id)
                .bind(digest)
                .fetch_optional(&mut *conn)
                .await?;
                photo.map(|row| photo_view(&row, None)).transpose()?
            }
            None => None,
        };
        let stored: BTreeMap<String, Stored> = visit
            .try_get::<Option<Value>, _>("captures")?
            .and_then(|captures| serde_json::from_value(captures).ok())
            .unwrap_or_default();
        let registers = facts.registers(&job_type);
        let known = state.firm(&firm).and_then(|firm| firm.person(&person));
        let name = match known {
            Some(person) => person.holder.name.clone(),
            None => visit.try_get("person_name")?,
        };
        let on = berlin_day(started);
        out.push(api::VisitView {
            id,
            attempt: u32::try_from(visit.try_get::<i16, _>("attempt")?).unwrap_or(0),
            state: visit_state,
            started_at: rfc3339(started),
            ended_at: visit
                .try_get::<Option<OffsetDateTime>, _>("ended_at")?
                .map(rfc3339),
            finished_at: visit
                .try_get::<Option<OffsetDateTime>, _>("finished_at")?
                .map(rfc3339),
            firm_name: state.firm_name(&firm),
            person: closed.then(|| api::VisitPerson {
                id: person.clone(),
                name,
            }),
            outcome: outcome.map(|outcome| label(outcome.as_str(), outcome.label())),
            reason: reason.map(|reason| label(reason.as_str(), reason.label())),
            responsible: party.map(|party| label(party.as_str(), party.label())),
            dispute: disputes.remove(&id).map(Into::into),
            on_statement: visit.try_get("on_statement")?,
            note: text("note")?,
            outcome_photo,
            captures: capture_views(&job_type, &registers, serial.as_deref(), &stored),
            eligibility: if closed {
                visit_eligibility(state, &catalog, &job_type_id, &firm, &person, on)
            } else {
                None
            },
            firm,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn a_finish_at_the_published_start_second_is_the_start() {
        let started = datetime!(2026-11-19 07:00:00.654321 UTC);
        let now = datetime!(2026-11-19 07:10:00 UTC);
        let taken = finished_at(Some("2026-11-19T07:00:00Z"), started, now).unwrap();
        assert_eq!(taken, Some(started));
        assert!(finished_at(Some("2026-11-19T06:59:59Z"), started, now).is_err());
        let later = finished_at(Some("2026-11-19T07:05:00Z"), started, now).unwrap();
        assert_eq!(later, Some(datetime!(2026-11-19 07:05:00 UTC)));
    }
}
