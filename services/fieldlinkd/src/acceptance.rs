//! Acceptance: the completion notice of a submission, acceptance by a person, a system
//! or the passing of the date, and the objection that returns a job for rework.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use fieldlink_core::accept::{self, Defect, How};
use fieldlink_core::framework::FrameworkTerms;
use fieldlink_core::limits::MAX_ACCEPT_JOBS;
use fieldlink_core::{Date, FlagKind, HistoryCause, JobState, explain};
use fieldlink_service::auth::{CoordinatorOrSystem, Credential};
use fieldlink_service::events::{Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, Role, tx};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson, ApiQuery};
use crate::jobs::{Change, Moving, move_jobs};
use crate::kinds;
use crate::state::{ApiResult, AppState, berlin_day, domain_day, rfc3339, sql_date};

/// The terms of the framework version a job's package was called off under.
pub async fn job_terms(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Arc<FrameworkTerms>> {
    let version: Option<String> = sqlx::query_scalar(
        "SELECT p.framework_version FROM job j JOIN package p ON p.id = j.package_id WHERE j.id = $1",
    )
    .bind(job)
    .fetch_optional(&mut *conn)
    .await?;
    let version = version.ok_or_else(Problem::internal)?;
    state.terms_at(&version).await?.ok_or_else(|| {
        tracing::error!(version, "a job's framework version is not stored");
        Problem::internal()
    })
}

/// A submission's notice, about to be issued.
pub struct NewNotice<'a> {
    /// The job.
    pub job: Uuid,
    /// The submitted visit.
    pub visit: Uuid,
    /// The client's reference.
    pub reference: &'a str,
    /// The firm's id.
    pub firm: &'a str,
    /// The firm's name.
    pub firm_name: &'a str,
    /// The instant of submission.
    pub at: OffsetDateTime,
    /// The framework's acceptance window.
    pub working_days: u8,
    /// The id of the Monteur's link that submitted.
    pub link: Uuid,
}

/// An issued notice.
pub struct Issued {
    /// The notice.
    pub id: Uuid,
    /// Its acceptance date.
    pub accept_by: Date,
}

/// Issues the completion notice of a submission, in the caller's transaction: the
/// acceptance date is the submission's Berlin day plus the framework's working days
/// in the Auftraggeber's Bundesland, computed once and stored.
pub async fn issue_notice(
    state: &AppState,
    conn: &mut PgConnection,
    notice: &NewNotice<'_>,
) -> ApiResult<Issued> {
    let accept_by = accept::accept_by(berlin_day(notice.at), notice.working_days, |day| {
        state.is_holiday(day)
    });
    let sentence = accept::notice_sentence(notice.firm_name, notice.reference, accept_by);
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO notice (id, job_id, visit_id, firm, submitted_at, accept_by, sentence,
                             actor, credential, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'monteur', $8, $5)",
    )
    .bind(id)
    .bind(notice.job)
    .bind(notice.visit)
    .bind(notice.firm)
    .bind(notice.at)
    .bind(sql_date(accept_by))
    .bind(&sentence)
    .bind(notice.link.to_string())
    .execute(conn)
    .await?;
    Ok(Issued { id, accept_by })
}

fn coded(code: &str, label: &str) -> api::Label {
    api::Label {
        code: code.to_owned(),
        label: label.to_owned(),
    }
}

fn defects(codes: &[String]) -> Vec<api::Label> {
    codes
        .iter()
        .map(|code| {
            let label = Defect::parse(code).map_or_else(|| code.clone(), |d| d.label().to_owned());
            coded(code, &label)
        })
        .collect()
}

/// The rework of a job from the columns `state`, `returns`, `rework_defects`,
/// `rework_note` and `rework_at` of a row: its latest objection while placed again.
pub fn rework_of_row(row: &PgRow) -> ApiResult<Option<api::Rework>> {
    let job_state: String = row.try_get("state")?;
    let returns: i16 = row.try_get("returns")?;
    let at: Option<OffsetDateTime> = row.try_get("rework_at")?;
    if job_state != JobState::Placed.as_str() || returns == 0 {
        return Ok(None);
    }
    let Some(at) = at else {
        return Ok(None);
    };
    Ok(Some(api::Rework {
        returns: u32::try_from(returns).unwrap_or(0),
        returned_at: rfc3339(at),
        defects: defects(&row.try_get::<Vec<String>, _>("rework_defects")?),
        note: row.try_get("rework_note")?,
    }))
}

/// The SQL that gives a job's row the columns [`rework_of_row`] reads.
pub const REWORK_JOIN: &str = "LEFT JOIN LATERAL (SELECT o.defects AS rework_defects, \
     o.note AS rework_note, o.created_at AS rework_at FROM objection o WHERE o.job_id = j.id \
     ORDER BY o.created_at DESC, o.id DESC LIMIT 1) ob ON true";

fn notice_view(state: &AppState, row: &PgRow) -> ApiResult<api::Notice> {
    let firm: String = row.try_get("firm")?;
    Ok(api::Notice {
        id: row.try_get("id")?,
        visit_id: row.try_get("visit_id")?,
        submitted_at: rfc3339(row.try_get("submitted_at")?),
        accept_by: domain_day(row.try_get("accept_by")?).iso(),
        firm_name: state.firm_name(&firm),
        firm,
        sentence: row.try_get("sentence")?,
    })
}

/// A job's notices, oldest first.
pub async fn notices(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Vec<api::Notice>> {
    let rows = sqlx::query(
        "SELECT id, visit_id, firm, submitted_at, accept_by, sentence FROM notice
         WHERE job_id = $1 ORDER BY created_at, id",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    rows.iter().map(|row| notice_view(state, row)).collect()
}

/// A job's acceptance.
pub async fn acceptance(conn: &mut PgConnection, job: Uuid) -> ApiResult<Option<api::Acceptance>> {
    let row = sqlx::query(
        "SELECT accepted_on, how, reserved, actor, recorded_at FROM acceptance WHERE job_id = $1",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        let how: String = row.try_get("how")?;
        let actor: String = row.try_get("actor")?;
        Ok(api::Acceptance {
            accepted_on: domain_day(row.try_get("accepted_on")?).iso(),
            how: coded(&how, How::parse(&how).map_or("", How::label)),
            reserved: defects(&row.try_get::<Vec<String>, _>("reserved")?),
            by: match actor.as_str() {
                "pass" => api::AcceptedBy::Pass,
                "system" => api::AcceptedBy::System,
                _ => api::AcceptedBy::Coordinator,
            },
            recorded_at: rfc3339(row.try_get("recorded_at")?),
        })
    })
    .transpose()
}

/// A job's objections, oldest first.
pub async fn objections(conn: &mut PgConnection, job: Uuid) -> ApiResult<Vec<api::Objection>> {
    let rows = sqlx::query(
        "SELECT id, notice_id, defects, note, actor, created_at FROM objection
         WHERE job_id = $1 ORDER BY created_at, id",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let actor: String = row.try_get("actor")?;
            Ok(api::Objection {
                id: row.try_get("id")?,
                notice_id: row.try_get("notice_id")?,
                created_at: rfc3339(row.try_get("created_at")?),
                defects: defects(&row.try_get::<Vec<String>, _>("defects")?),
                note: row.try_get("note")?,
                by: if actor == "system" {
                    api::ObjectedBy::System
                } else {
                    api::ObjectedBy::Coordinator
                },
            })
        })
        .collect()
}

/// Why a person is asked to look at a job: its kept photos and the sample.
pub async fn marks(conn: &mut PgConnection, job: Uuid) -> ApiResult<Vec<api::Mark>> {
    let rows = sqlx::query(
        "SELECT kind, detail, seen_at FROM job_flag
         WHERE job_id = $1 AND kind IN ('photo-kept', 'sample') ORDER BY id",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let detail: Value = row.try_get("detail")?;
            let seen = row
                .try_get::<Option<OffsetDateTime>, _>("seen_at")?
                .is_some();
            Ok(if kind == "sample" {
                api::Mark {
                    kind: api::MarkKind::Sample,
                    label: FlagKind::Sample.label().to_owned(),
                    detail: None,
                    seen,
                }
            } else {
                api::Mark {
                    kind: api::MarkKind::PhotoKept,
                    label: FlagKind::PhotoKept.label().to_owned(),
                    detail: detail["reason"].as_str().map(str::to_owned),
                    seen,
                }
            })
        })
        .collect()
}

/// What a job placed after a return has to do again; `None` otherwise.
pub async fn rework(
    conn: &mut PgConnection,
    job: Uuid,
    job_state: &str,
    returns: i16,
) -> ApiResult<Option<api::Rework>> {
    if job_state != JobState::Placed.as_str() || returns == 0 {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT defects, note, created_at FROM objection WHERE job_id = $1
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(api::Rework {
            returns: u32::try_from(returns).unwrap_or(0),
            returned_at: rfc3339(row.try_get("created_at")?),
            defects: defects(&row.try_get::<Vec<String>, _>("defects")?),
            note: row.try_get("note")?,
        })
    })
    .transpose()
}

// ── Accepting and objecting ──────────────────────────────────────────────────

/// A submitted job and its current notice, locked.
struct Waiting {
    id: Uuid,
    reference: String,
    firm: String,
    returns: i16,
    notice: Uuid,
}

/// Why a job cannot be accepted or objected to now: accepted since a day, returned by
/// an objection to its latest notice, or otherwise not waiting.
fn not_waiting(accepted_on: Option<Date>, objected: bool) -> Problem {
    match accepted_on {
        Some(on) => Problem::new(ProblemCode::WrongState, explain::accepted_since(on))
            .member("accepted_on", json!(on.iso())),
        None if objected => Problem::new(ProblemCode::WrongState, explain::objected_meanwhile()),
        None => Problem::new(
            ProblemCode::WrongState,
            explain::not_waiting_for_acceptance(),
        ),
    }
}

/// Locks job `id` and reads it with its current notice. A job that is not submitted,
/// or whose acceptance date has ended, is refused naming the date it was or is
/// accepted. `Ok(None)` for an unknown id.
async fn lock_waiting(
    state: &AppState,
    conn: &mut PgConnection,
    id: Uuid,
) -> ApiResult<Option<Result<Waiting, Problem>>> {
    let job =
        sqlx::query("SELECT id, reference, state, firm, returns FROM job WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(job) = job else {
        return Ok(None);
    };
    let job_state: String = job.try_get("state")?;
    if job_state != JobState::Submitted.as_str() {
        let accepted: Option<time::Date> =
            sqlx::query_scalar("SELECT accepted_on FROM acceptance WHERE job_id = $1")
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?;
        // Returned: the latest notice ended with an objection.
        let objected: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM objection o
                            WHERE o.notice_id = (SELECT n.id FROM notice n WHERE n.job_id = $1
                                                 ORDER BY n.created_at DESC, n.id DESC LIMIT 1))",
        )
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        return Ok(Some(Err(not_waiting(accepted.map(domain_day), objected))));
    }
    let notice = sqlx::query(
        "SELECT id, accept_by FROM notice WHERE job_id = $1 ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    let accept_by = domain_day(notice.try_get("accept_by")?);
    if accept::lapsed(accept_by, state.today()) {
        // The date has ended: silence decided, whether or not the pass has run.
        return Ok(Some(Err(not_waiting(Some(accept_by), false))));
    }
    Ok(Some(Ok(Waiting {
        id,
        reference: job.try_get("reference")?,
        firm: job
            .try_get::<Option<String>, _>("firm")?
            .unwrap_or_default(),
        returns: job.try_get("returns")?,
        notice: notice.try_get("id")?,
    })))
}

/// The marks of a job that leaves `submitted` are seen: nothing is left to look at.
async fn marks_seen(conn: &mut PgConnection, job: Uuid, now: OffsetDateTime) -> ApiResult<()> {
    sqlx::query(
        "UPDATE job_flag SET seen_at = $2
         WHERE job_id = $1 AND seen_at IS NULL AND kind IN ('photo-kept', 'sample')",
    )
    .bind(job)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Who accepts.
struct Acceptor<'a> {
    how: How,
    actor: &'a str,
    credential: &'a str,
    by: &'a Command,
}

/// Accepts each job on its date, in the caller's transaction: the rows, the states, the
/// history, the events; the marks are seen. Set-based, as the pass accepts thousands.
#[allow(
    clippy::too_many_lines,
    reason = "one write of each kind, in the order they land"
)]
async fn accept_jobs(
    state: &AppState,
    conn: &mut PgConnection,
    now: OffsetDateTime,
    jobs: &[(Waiting, Date)],
    reserved: &[Defect],
    who: &Acceptor<'_>,
) -> ApiResult<()> {
    if jobs.is_empty() {
        return Ok(());
    }
    let codes: Vec<&str> = reserved.iter().map(|defect| defect.as_str()).collect();
    let ids: Vec<Uuid> = jobs.iter().map(|(job, _)| job.id).collect();
    let notices: Vec<Uuid> = jobs.iter().map(|(job, _)| job.notice).collect();
    let days: Vec<time::Date> = jobs.iter().map(|(_, on)| sql_date(*on)).collect();
    sqlx::query(
        "INSERT INTO acceptance (job_id, notice_id, accepted_on, how, reserved, actor,
                                 credential, recorded_at, operator_id, operator_name)
         SELECT u.job_id, u.notice_id, u.accepted_on, $4, $5, $6, $7, $8, $9, $10
         FROM UNNEST($1::uuid[], $2::uuid[], $3::date[]) AS u(job_id, notice_id, accepted_on)",
    )
    .bind(&ids)
    .bind(&notices)
    .bind(&days)
    .bind(who.how.as_str())
    .bind(&codes)
    .bind(who.actor)
    .bind(who.credential)
    .bind(now)
    .bind(who.by.actor.operator().map(|operator| &operator.id))
    .bind(who.by.actor.operator().map(|operator| &operator.name))
    .execute(&mut *conn)
    .await?;
    let rows: Vec<PgRow> = sqlx::query(
        "SELECT n.id AS notice, r.shape, r.digest, r.visit_id, v.ended_at
         FROM result r JOIN notice n ON n.visit_id = r.visit_id JOIN visit v ON v.id = r.visit_id
         WHERE n.id = ANY($1)",
    )
    .bind(&notices)
    .fetch_all(&mut *conn)
    .await?;
    let mut results = std::collections::HashMap::with_capacity(rows.len());
    for row in &rows {
        let notice: Uuid = row.try_get("notice")?;
        results.insert(
            notice,
            (
                row.try_get::<String, _>("shape")?,
                row.try_get::<String, _>("digest")?,
                row.try_get::<Uuid, _>("visit_id")?,
                row.try_get::<OffsetDateTime, _>("ended_at")?,
            ),
        );
    }
    let reserved_json: Vec<Value> = reserved
        .iter()
        .map(|defect| json!({ "code": defect.as_str(), "label": defect.label() }))
        .collect();
    let mut data = std::collections::HashMap::with_capacity(jobs.len());
    for (job, on) in jobs {
        let Some((shape, digest, visit, done_at)) = results.get(&job.notice) else {
            tracing::error!(job_id = %job.id, "a notice without its result");
            return Err(Problem::internal());
        };
        data.insert(
            job.id,
            json!({
                "job_id": job.id,
                "accepted_on": on.iso(),
                "how": { "code": who.how.as_str(), "label": who.how.label() },
                "reserved": reserved_json,
                "notice_id": job.notice,
                "result": {
                    "shape": shape,
                    "href": crate::results::visit_href(state, job.id, *visit),
                    "digest": digest,
                    "done_at": crate::state::rfc3339(*done_at),
                },
            }),
        );
    }
    let event = |moving: &Moving| NewEvent {
        job_id: Some(moving.id),
        kind: kinds::JOB_ACCEPTED,
        subject: moving.reference.clone(),
        data: data.get(&moving.id).cloned().unwrap_or(Value::Null),
    };
    // The history's detail names the date: one change per date.
    let mut by_day: std::collections::BTreeMap<Date, Vec<Moving>> =
        std::collections::BTreeMap::new();
    for (job, on) in jobs {
        by_day.entry(*on).or_default().push(Moving {
            id: job.id,
            reference: job.reference.clone(),
            from: JobState::Submitted,
        });
    }
    for (on, moving) in &by_day {
        let detail = json!({ "how": who.how.as_str(), "actor": who.actor, "accepted_on": on.iso(),
                             "reserved": codes });
        let change = Change {
            to: JobState::Accepted,
            cause: HistoryCause::Accepted,
            detail: &detail,
            by: who.by,
        };
        move_jobs(conn, state, now, moving, &change, Some(&event)).await?;
    }
    sqlx::query(
        "UPDATE job_flag SET seen_at = $2
         WHERE job_id = ANY($1) AND seen_at IS NULL AND kind IN ('photo-kept', 'sample')",
    )
    .bind(&ids)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn actor(role: Role) -> (&'static str, How) {
    if role == Role::System {
        ("system", How::System)
    } else {
        ("coordinator", How::Person)
    }
}

fn faults_of(found: Vec<fieldlink_core::job::Fault>) -> Vec<Fault> {
    found
        .into_iter()
        .map(|fault| Fault {
            field: fault.field,
            code: fault.code.as_str().to_owned(),
            sentence: fault.sentence,
        })
        .collect()
}

/// Returns `job` to its firm, in the caller's transaction: the objection, the job
/// placed again and unassigned with its failed visits counted afresh, the history, the
/// event without the note, a flag from the second return, the rework e-mail.
#[expect(clippy::too_many_arguments, reason = "the parts of one return")]
async fn return_job(
    state: &AppState,
    conn: &mut PgConnection,
    now: OffsetDateTime,
    job: &Waiting,
    named: &[Defect],
    note: Option<&str>,
    who: (&str, &str),
    by: &Command,
) -> ApiResult<()> {
    let codes: Vec<&str> = named.iter().map(|defect| defect.as_str()).collect();
    sqlx::query(
        "INSERT INTO objection (id, job_id, notice_id, defects, note, actor, credential,
                                created_at, operator_id, operator_name)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(Uuid::now_v7())
    .bind(job.id)
    .bind(job.notice)
    .bind(&codes)
    .bind(note)
    .bind(who.0)
    .bind(who.1)
    .bind(now)
    .bind(by.actor.operator().map(|operator| &operator.id))
    .bind(by.actor.operator().map(|operator| &operator.name))
    .execute(&mut *conn)
    .await?;
    let returns = job.returns.saturating_add(1);
    let labelled: Vec<Value> = named
        .iter()
        .map(|defect| json!({ "code": defect.as_str(), "label": defect.label() }))
        .collect();
    let data = json!({
        "job_id": job.id,
        "notice_id": job.notice,
        "defects": labelled,
        "returns": returns,
        "firm": job.firm,
    });
    let event = |moving: &Moving| NewEvent {
        job_id: Some(moving.id),
        kind: kinds::JOB_RETURNED,
        subject: moving.reference.clone(),
        data: data.clone(),
    };
    let detail = json!({ "returns": returns, "defects": codes, "actor": who.0 });
    let change = Change {
        to: JobState::Placed,
        cause: HistoryCause::Returned,
        detail: &detail,
        by,
    };
    let moving = Moving {
        id: job.id,
        reference: job.reference.clone(),
        from: JobState::Submitted,
    };
    move_jobs(conn, state, now, &[moving], &change, Some(&event)).await?;
    sqlx::query("UPDATE job SET returns = $2, round_failed_visits = 0 WHERE id = $1")
        .bind(job.id)
        .bind(returns)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM assignment WHERE job_id = $1")
        .bind(job.id)
        .execute(&mut *conn)
        .await?;
    marks_seen(conn, job.id, now).await?;
    if returns >= 2 {
        let detail = json!({ "returns": returns, "defects": codes });
        crate::visits::flag(conn, Some(job.id), FlagKind::ReturnedAgain, &detail, now).await?;
    }
    if let Some(framework) = state.framework(&job.firm) {
        let labels: Vec<&str> = named.iter().map(|defect| defect.label()).collect();
        let message = crate::mail::rework(
            &state.directory.auftraggeber.name,
            &state.directory.auftraggeber.sender_name,
            &framework.email,
            &job.reference,
            &labels,
        )?;
        crate::mail::store(conn, now, &message, None, None).await?;
    }
    Ok(())
}

/// Accepts a submitted job, or objects to it naming defects.
#[utoipa::path(
    post, path = "/api/v1/jobs/{id}/acceptance", operation_id = "job_acceptance", tag = "acceptance",
    params(("id" = Uuid, Path, description = "The job.")),
    request_body = api::AcceptanceInput,
    responses(
        (status = 200, description = "The job, accepted (`decision: accept`, by a person for the coordinator, by a system for a client system) or returned to its firm (`decision: object`). `wrong-state` with `accepted_on` for a job that is accepted or whose acceptance date has ended, without for one that is not submitted; `invalid-input` with faults `/defects` `missing`, `/defects/<i>` `not-a-defect` or `duplicate`, `/note` `missing` or `too-long`; an unknown field, a date among them, is refused.", body = api::Job),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_acceptance(
    State(state): State<AppState>,
    CoordinatorOrSystem(role): CoordinatorOrSystem,
    Credential(credential): Credential,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::AcceptanceInput>,
) -> ApiResult<Json<api::Job>> {
    let refused = |faults: Vec<fieldlink_core::job::Fault>| {
        Problem::invalid(explain::decision_refused()).faults(faults_of(faults))
    };
    let codes: Vec<&str> = request.defects.iter().map(String::as_str).collect();
    let (actor, how) = actor(role);
    // Checked before the job is locked: a request that cannot be right changes nothing.
    let decided = match request.decision {
        api::Decision::Accept => {
            if request.note.is_some() {
                return Err(
                    Problem::invalid(explain::decision_refused()).faults(vec![Fault {
                        field: "/note".to_owned(),
                        code: "not-allowed".to_owned(),
                        sentence: explain::acceptance_without_note(),
                    }]),
                );
            }
            accept::check_reserved(&codes).map_err(refused)?
        }
        api::Decision::Object => {
            accept::check_objection(&codes, request.note.as_deref()).map_err(refused)?
        }
    };
    let mut tx = tx::begin(&state.pool).await?;
    let job = lock_waiting(&state, &mut tx, id)
        .await?
        .ok_or_else(Problem::not_found)??;
    let now = state.clock.now();
    match request.decision {
        api::Decision::Accept => {
            let who = Acceptor {
                how,
                actor,
                credential: &credential,
                by: &by,
            };
            accept_jobs(
                &state,
                &mut tx,
                now,
                &[(job, state.today())],
                &decided,
                &who,
            )
            .await?;
        }
        api::Decision::Object => {
            let note = request
                .note
                .as_deref()
                .map(str::trim)
                .filter(|note| !note.is_empty());
            return_job(
                &state,
                &mut tx,
                now,
                &job,
                &decided,
                note,
                (actor, &credential),
                &by,
            )
            .await?;
        }
    }
    let job_view = crate::jobs::load(&state, &mut tx, id).await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, decision = ?request.decision, actor, "acceptance decided");
    crate::delivery::wake(&state);
    Ok(Json(job_view))
}

/// Accepts up to 500 submitted jobs at once: all or nothing.
#[utoipa::path(
    post, path = "/api/v1/acceptances", operation_id = "acceptances_accept", tag = "acceptance",
    request_body = api::AcceptMany,
    responses(
        (status = 200, description = "Every job is accepted. `invalid-input` with faults `/jobs` `missing`, `/jobs/<i>` `duplicate` or `wrong-state` (not submitted, unknown, or its date ended), `/reserved/<i>` `not-a-defect`; then none is accepted. `limit` above 500 jobs.", body = api::AcceptedCount),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn acceptances_accept(
    State(state): State<AppState>,
    CoordinatorOrSystem(role): CoordinatorOrSystem,
    Credential(credential): Credential,
    by: Command,
    ApiJson(request): ApiJson<api::AcceptMany>,
) -> ApiResult<Json<api::AcceptedCount>> {
    if request.jobs.len() > MAX_ACCEPT_JOBS {
        return Err(Problem::new(
            ProblemCode::Limit,
            explain::too_many_acceptances(),
        ));
    }
    let mut faults = Vec::new();
    if request.jobs.is_empty() {
        faults.push(Fault {
            field: "/jobs".to_owned(),
            code: "missing".to_owned(),
            sentence: explain::jobs_missing(),
        });
    }
    let codes: Vec<&str> = request.reserved.iter().map(String::as_str).collect();
    let reserved = match accept::check_reserved(&codes) {
        Ok(reserved) => reserved,
        Err(found) => {
            for mut fault in faults_of(found) {
                fault.field = fault.field.replace("/defects", "/reserved");
                faults.push(fault);
            }
            Vec::new()
        }
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut tx = tx::begin(&state.pool).await?;
    // Locked in id order, as every change of several jobs takes them.
    let mut order: Vec<(usize, Uuid)> = request.jobs.iter().copied().enumerate().collect();
    order.sort_by_key(|(_, id)| *id);
    let mut waiting = Vec::new();
    for (index, id) in order {
        let field = format!("/jobs/{index}");
        if !seen.insert(id) {
            faults.push(Fault {
                field,
                code: "duplicate".to_owned(),
                sentence: explain::job_twice(),
            });
            continue;
        }
        match lock_waiting(&state, &mut tx, id).await? {
            Some(Ok(job)) => waiting.push(job),
            _ => faults.push(Fault {
                field,
                code: "wrong-state".to_owned(),
                sentence: explain::not_waiting_for_acceptance(),
            }),
        }
    }
    if !faults.is_empty() {
        faults.sort_by(|a, b| a.field.cmp(&b.field));
        return Err(Problem::invalid(explain::decision_refused()).faults(faults));
    }
    let (actor, how) = actor(role);
    let who = Acceptor {
        how,
        actor,
        credential: &credential,
        by: &by,
    };
    let now = state.clock.now();
    let today = state.today();
    let waiting: Vec<(Waiting, Date)> = waiting.into_iter().map(|job| (job, today)).collect();
    accept_jobs(&state, &mut tx, now, &waiting, &reserved, &who).await?;
    tx.commit().await?;
    tracing::info!(jobs = waiting.len(), actor, "jobs accepted");
    crate::delivery::wake(&state);
    Ok(Json(api::AcceptedCount {
        accepted: u32::try_from(waiting.len()).unwrap_or(u32::MAX),
    }))
}

/// Working days from `today` to `until`, both counted.
pub fn working_days_left(state: &AppState, today: Date, until: Date) -> u32 {
    let mut count = 0;
    let mut day = today;
    while day <= until {
        if !day.is_weekend() && !state.is_holiday(day) {
            count += 1;
        }
        match day.next() {
            Some(next) => day = next,
            None => break,
        }
    }
    count
}

/// Lists the submitted jobs waiting for acceptance: marked first, then by acceptance
/// date and reference.
#[utoipa::path(
    get, path = "/api/v1/acceptances", operation_id = "acceptances_list", tag = "acceptance",
    params(api::AcceptanceQuery),
    responses(
        (status = 200, description = "A page of submitted jobs.", body = api::AcceptanceList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn acceptances_list(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiQuery(query): ApiQuery<api::AcceptanceQuery>,
) -> ApiResult<Json<api::AcceptanceList>> {
    let limit = query.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(Problem::invalid(explain::unreadable_query()));
    }
    let offset: i64 = match query.cursor.as_deref() {
        None => 0,
        Some(cursor) => cursor
            .parse()
            .ok()
            .filter(|offset| *offset >= 0)
            .ok_or_else(|| Problem::invalid(explain::unreadable_query()))?,
    };
    let rows = sqlx::query(
        "SELECT j.id, j.reference, j.job_type, j.catalog_version, j.postcode, j.street, j.house_number, j.location_label, j.firm,
                j.returns, n.submitted_at, n.accept_by, m.marked
         FROM job j
         JOIN LATERAL (SELECT submitted_at, accept_by FROM notice
                       WHERE job_id = j.id ORDER BY created_at DESC, id DESC LIMIT 1) n ON true
         CROSS JOIN LATERAL (SELECT EXISTS (SELECT 1 FROM job_flag f WHERE f.job_id = j.id
                               AND f.seen_at IS NULL AND f.kind IN ('photo-kept', 'sample'))
                             AS marked) m
         WHERE j.state = 'submitted' AND ($1::boolean IS NULL OR m.marked = $1)
         ORDER BY m.marked DESC, n.accept_by, j.reference, j.id
         OFFSET $2 LIMIT $3",
    )
    .bind(query.marked)
    .bind(offset)
    .bind(limit + 1)
    .fetch_all(&state.pool)
    .await?;
    let today = state.today();
    let mut conn = state.pool.acquire().await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows.iter().take(usize::try_from(limit).unwrap_or(0)) {
        let id: Uuid = row.try_get("id")?;
        let job_type: String = row.try_get("job_type")?;
        let firm: String = row
            .try_get::<Option<String>, _>("firm")?
            .unwrap_or_default();
        let accept_by = domain_day(row.try_get("accept_by")?);
        let marks = if row.try_get::<bool, _>("marked")? {
            marks(&mut conn, id)
                .await?
                .into_iter()
                .filter(|mark| !mark.seen)
                .collect()
        } else {
            Vec::new()
        };
        items.push(api::AcceptanceItem {
            job_id: id,
            reference: row.try_get("reference")?,
            job_type_label: state
                .job_type_name_at(row.try_get("catalog_version")?, &job_type)
                .await?,
            location_label: row.try_get("location_label")?,
            postcode: row.try_get("postcode")?,
            street: row.try_get("street")?,
            house_number: row.try_get("house_number")?,
            firm_name: state.firm_name(&firm),
            firm,
            submitted_at: rfc3339(row.try_get("submitted_at")?),
            accept_by: accept_by.iso(),
            working_days_left: working_days_left(&state, today, accept_by),
            marks,
            returns: u32::try_from(row.try_get::<i16, _>("returns")?).unwrap_or(0),
        });
    }
    let next_cursor = (rows.len() > items.len()).then(|| (offset + limit).to_string());
    let (total, marked): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(*) FILTER (WHERE EXISTS (SELECT 1 FROM job_flag f
                 WHERE f.job_id = j.id AND f.seen_at IS NULL AND f.kind IN ('photo-kept', 'sample')))
         FROM job j WHERE j.state = 'submitted'",
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(Json(api::AcceptanceList {
        items,
        next_cursor,
        total: u32::try_from(total).unwrap_or(0),
        marked: u32::try_from(marked).unwrap_or(0),
    }))
}

/// The pass that accepts what silence accepted: every submitted job whose current
/// notice's date has ended without an objection, with that date, however late the
/// pass runs. Batches of 500, each job locked and checked again, until a batch finds
/// none.
pub async fn lapse(state: &AppState) -> ApiResult<u64> {
    let mut accepted = 0;
    let today = state.today();
    loop {
        let mut tx = tx::begin(&state.pool).await?;
        // One pass at a time; a second waits and finds nothing left.
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(ACCEPT_PASS_LOCK)
            .execute(&mut *tx)
            .await?;
        // Locked in id order with the date read under the lock.
        let rows = sqlx::query(
            "SELECT j.id, j.reference, j.firm, j.returns, n.id AS notice, n.accept_by
             FROM job j
             JOIN LATERAL (SELECT id, accept_by FROM notice WHERE job_id = j.id
                           ORDER BY created_at DESC, id DESC LIMIT 1) n ON true
             WHERE j.state = 'submitted' AND n.accept_by < $1
               AND NOT EXISTS (SELECT 1 FROM objection o WHERE o.notice_id = n.id)
             ORDER BY j.id LIMIT 500 FOR UPDATE OF j",
        )
        .bind(sql_date(today))
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            tx.commit().await?;
            break;
        }
        let now = state.clock.now();
        let pass = Command::pass();
        let who = Acceptor {
            how: How::Lapsed,
            actor: "pass",
            credential: "pass",
            by: &pass,
        };
        let mut due = Vec::with_capacity(rows.len());
        for row in &rows {
            let accept_by = domain_day(row.try_get("accept_by")?);
            due.push((
                Waiting {
                    id: row.try_get("id")?,
                    reference: row.try_get("reference")?,
                    firm: row
                        .try_get::<Option<String>, _>("firm")?
                        .unwrap_or_default(),
                    returns: row.try_get("returns")?,
                    notice: row.try_get("notice")?,
                },
                accept_by,
            ));
        }
        accept_jobs(state, &mut tx, now, &due, &[], &who).await?;
        accepted += u64::try_from(due.len()).unwrap_or(0);
        tx.commit().await?;
    }
    if accepted > 0 {
        tracing::info!(accepted, "jobs accepted by lapse");
        crate::delivery::wake(state);
    }
    Ok(accepted)
}

/// The advisory lock of the accept pass.
const ACCEPT_PASS_LOCK: i64 = 0x0f1e_1d00_acce;

/// The latest notice of a job with its acceptance date.
pub async fn current_accept_by(conn: &mut PgConnection, job: Uuid) -> ApiResult<Option<Date>> {
    let day: Option<time::Date> = sqlx::query_scalar(
        "SELECT accept_by FROM notice WHERE job_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    Ok(day.map(domain_day))
}
