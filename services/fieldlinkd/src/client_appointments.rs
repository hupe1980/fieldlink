//! The Auftraggeber's own appointment: it agrees the day with its customer and states it
//! with a revision of its own; the firm staffs the day and never moves it.

use axum::Json;
use axum::extract::State;
use fieldlink_core::appointment::{self, RevisionStep, Unfit};
use fieldlink_core::job::{HistoryCause, JobState};
use fieldlink_core::{Date, explain};
use fieldlink_service::auth::CoordinatorOrSystem;
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, tx};
use serde_json::json;
use sqlx::Row as _;

use crate::api::{self, ApiId, ApiJson};
use crate::appointment::{Appointment, Status};
use crate::firm::{appointment_slot, clock_time, precision, slot_columns, slot_of};
use crate::kinds;
use crate::state::{ApiResult, AppState, sql_date};
use crate::visits::job_type_at;

/// The states a job can still be given a day in.
const OPEN: [JobState; 4] = [
    JobState::Created,
    JobState::Offered,
    JobState::Placed,
    JobState::Unplaced,
];

/// States the Auftraggeber's own appointment under its revision.
#[utoipa::path(
    put, path = "/api/v1/jobs/{id}/appointment", operation_id = "job_appointment_state", tag = "jobs",
    params(("id" = uuid::Uuid, Path, description = "The job.")),
    request_body = api::ClientAppointmentInput,
    responses(
        (status = 200, description = "The job with the stated appointment. A higher revision replaces the appointment, moves an assigned Monteur to its day, closes the household's open wish and publishes one `confirmed` appointment event; the stored revision again, unchanged, answers the same and writes nothing.", body = api::Job),
        (status = 409, description = "`conflict`: a lower revision, or the stored one with another day or slot; the detail names the revision that stands. `wrong-state`: the visit is under way, or the job ended or was cancelled.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal: `invalid-input` with faults `not-client-owned` (the job type's appointment is not the Auftraggeber's), `window-required`, `window`, `invalid-date` and `past` at `/day`, `range` at `/revision`.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction: lock, decide, move, tell"
)]
pub async fn state_appointment(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(input): ApiJson<api::ClientAppointmentInput>,
) -> ApiResult<Json<api::Job>> {
    let fault = |field: &str, code: &str, sentence: String| Fault {
        field: field.to_owned(),
        code: code.to_owned(),
        sentence,
    };
    let mut faults = Vec::new();
    let revision = i32::try_from(input.revision)
        .ok()
        .filter(|revision| *revision >= 1);
    if revision.is_none() {
        faults.push(fault("/revision", "range", explain::revision_range()));
    }
    let day = Date::parse(&input.day).ok();
    if day.is_none() {
        faults.push(fault("/day", "invalid-date", explain::not_a_day()));
    }
    let slot = slot_of(
        input.from.as_deref(),
        input.until.as_deref(),
        input.half_day,
    );
    if slot.is_err() {
        faults.push(fault("/from", "window", explain::agreed_window()));
    }
    let (Some(revision), Some(day), Ok(slot)) = (revision, day, slot) else {
        return Err(Problem::invalid(explain::statement_refused()).faults(faults));
    };

    let mut tx = tx::begin(&state.pool).await?;
    let row = sqlx::query(
        "SELECT id, reference, state, firm, job_type, catalog_version, agreed_on, agreed_from,
                agreed_until, agreed_half, agreed_basis, agreed_revision,
                EXISTS (SELECT 1 FROM visit v WHERE v.job_id = job.id AND v.state = 'open')
                    AS under_way
         FROM job WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::not_found)?;
    let (_, job_type) = job_type_at(
        &state,
        &row.try_get::<String, _>("catalog_version")?,
        &row.try_get::<String, _>("job_type")?,
    )
    .await?;
    let unfit = appointment::check_statement(
        job_type.appointment.policy,
        precision(slot),
        state.today(),
        day,
    );
    if !unfit.is_empty() {
        let faults = unfit
            .into_iter()
            .map(|unfit| {
                let field = match unfit {
                    Unfit::Past => "/day",
                    Unfit::WindowRequired => "/from",
                    _ => "",
                };
                fault(field, unfit.code(), unfit.sentence())
            })
            .collect();
        return Err(Problem::invalid(explain::statement_refused()).faults(faults));
    }
    let job = JobState::parse(&row.try_get::<String, _>("state")?).ok_or_else(Problem::internal)?;
    if !OPEN.contains(&job) {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::statement_closed(),
        ));
    }
    if row.try_get::<bool, _>("under_way")? {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::statement_under_way(),
        ));
    }

    let (from, until, half) = slot_columns(slot);
    let stored: Option<i32> = row.try_get("agreed_revision")?;
    let same = row.try_get::<Option<time::Date>, _>("agreed_on")? == Some(sql_date(day))
        && row.try_get::<Option<time::Time>, _>("agreed_from")? == from
        && row.try_get::<Option<time::Time>, _>("agreed_until")? == until
        && row.try_get::<Option<String>, _>("agreed_half")?.as_deref() == half;
    let step = appointment::revision_step(
        stored.and_then(|stored| u32::try_from(stored).ok()),
        input.revision,
        same,
    );
    match step {
        RevisionStep::Repeat => {
            drop(tx);
            return view(&state, id).await;
        }
        RevisionStep::Stale { current } => {
            return Err(Problem::new(
                ProblemCode::Conflict,
                explain::revision_stale(current),
            ));
        }
        RevisionStep::Apply => {}
    }

    let now = state.clock.now();
    sqlx::query(
        "UPDATE job SET agreed_on = $2, agreed_from = $3, agreed_until = $4, agreed_half = $5,
                        agreed_at = $6, agreed_by = $7, agreed_basis = 'client',
                        agreed_revision = $8, alternative_id = NULL, took_alternative = false
         WHERE id = $1",
    )
    .bind(id)
    .bind(sql_date(day))
    .bind(from)
    .bind(until)
    .bind(half)
    .bind(now)
    .bind(by.actor.authid().unwrap_or_default())
    .bind(revision)
    .execute(&mut *tx)
    .await?;
    // The Monteur planned for the old day serves the new one; the firm sees it moved.
    sqlx::query("UPDATE assignment SET day = $2 WHERE job_id = $1")
        .bind(id)
        .bind(sql_date(day))
        .execute(&mut *tx)
        .await?;
    // The household's wish is answered by the statement, whichever day it names.
    sqlx::query("DELETE FROM day_request WHERE job_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let detail = json!({
        "on": day.iso(),
        "from": from.map(clock_time),
        "until": until.map(clock_time),
        "half_day": half,
        "revision": input.revision,
    });
    crate::visits::history(
        &mut tx,
        id,
        now,
        job,
        HistoryCause::ClientStated,
        &detail,
        &by,
    )
    .await?;
    // An offered job's firm has not taken it yet: nobody comes so far.
    let firm: Option<String> = row
        .try_get::<Option<String>, _>("firm")?
        .filter(|_| job == JobState::Placed);
    let firm_name = firm.as_deref().map(|firm| state.firm_name(firm));
    let reference: String = row.try_get("reference")?;
    let data = Appointment {
        reference: &reference,
        id: id.to_string(),
        status: Status::Confirmed,
        on: day,
        slot: slot.map(appointment_slot),
        performer: firm_name.as_deref(),
        reason: None,
        responsible: None,
        extension: crate::appointment::scheduled_extension(
            id,
            firm.as_deref(),
            "client",
            None,
            Some(input.revision),
        ),
    }
    .document();
    let event = NewEvent {
        job_id: Some(id),
        kind: kinds::VISIT_SCHEDULED,
        subject: reference,
        data,
    };
    events::append(&mut tx, &state.source(), now, &by, &[event]).await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, revision = input.revision, "client appointment stated");
    view(&state, id).await
}

/// The job's page, read after the lock is released: its parts take connections of
/// their own, which a locked statement must not wait for.
async fn view(state: &AppState, id: uuid::Uuid) -> ApiResult<Json<api::Job>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(crate::jobs::load(state, &mut conn, id).await?))
}
