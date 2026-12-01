//! Pakete: proposed from an arrival, called off to their firm, and unplaced when the
//! firm cannot or does not answer.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use fieldlink_core::job::validate;
use fieldlink_core::paket::{MAIL_NOT_SENT, NO_ANSWER, summarise};
use fieldlink_core::{
    Date, HistoryCause, JobDocument, JobState, PaketState, PaketSummary, ValidJob, eligible,
    explain, workdays,
};
use fieldlink_service::auth::Coordinator;
use fieldlink_service::events::{self, NewEvent, catalog};
use fieldlink_service::tx;
use fieldlink_service::{Fault, Problem, ProblemCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiQuery};
use crate::jobs::{self, Change, Created, Moving, decline_label, lock_jobs, move_jobs};
use crate::state::{ApiResult, AppState, end_of_day, rfc3339, sql_date};
use crate::{mail, offers};

/// The stored summary, as [`PaketSummary`] serialises.
#[derive(Debug, Deserialize)]
struct Stored {
    postcodes: Vec<String>,
    streets: Vec<api::Street>,
    not_before: Option<String>,
    last_due: String,
    prices: Vec<api::PriceLine>,
    payment_term: String,
}

/// What a firm may know before it takes a Paket, from the stored summary and from
/// nothing else.
pub fn public(job_type_name: String, count: usize, summary: Value) -> ApiResult<api::PaketPublic> {
    let stored: Stored = serde_json::from_value(summary).map_err(|_| Problem::internal())?;
    Ok(api::PaketPublic {
        job_type_name,
        count,
        postcodes: stored.postcodes,
        streets: stored.streets,
        not_before: stored.not_before,
        last_due: stored.last_due,
        prices: stored.prices,
        payment_term: stored.payment_term,
    })
}

async fn from_row(state: &AppState, row: &PgRow) -> ApiResult<api::Paket> {
    let firm: String = row.try_get("firm")?;
    let job_type: String = row.try_get("job_type")?;
    let paket_state: String = row.try_get("state")?;
    let count = usize::try_from(row.try_get::<i32, _>("count")?).unwrap_or(0);
    let name = state
        .job_type_name_at(row.try_get("catalog_version")?, &job_type)
        .await?;
    let public = public(name, count, row.try_get("summary")?)?;
    let answer_due: Option<OffsetDateTime> = row.try_get("answer_due")?;
    let reason: Option<String> = row.try_get("reason")?;
    Ok(api::Paket {
        id: row.try_get("id")?,
        state_label: PaketState::parse(&paket_state)
            .map_or("", PaketState::label)
            .to_owned(),
        state: paket_state,
        firm_name: state.firm_name(&firm),
        firm,
        job_type,
        job_type_name: public.job_type_name,
        count,
        postcodes: public.postcodes,
        streets: public.streets,
        not_before: public.not_before,
        last_due: public.last_due,
        prices: public.prices,
        payment_term: public.payment_term,
        offered_at: row
            .try_get::<Option<OffsetDateTime>, _>("offered_at")?
            .map(rfc3339),
        answer_due: answer_due.map(rfc3339),
        answered_at: row
            .try_get::<Option<OffsetDateTime>, _>("answered_at")?
            .map(rfc3339),
        reason: reason.map(|code| api::Reason {
            label: decline_label(&code, answer_due),
            code,
        }),
        note: row.try_get("note")?,
        history: None,
        eligibility: None,
        catalog_version: row.try_get("catalog_version")?,
        framework_version: row.try_get("framework_version")?,
    })
}

/// The Pakete of one arrival, or all in a state, newest first. A Paket whose jobs
/// are all cancelled has nothing to call off or to show and is left out.
pub async fn select(
    conn: &mut PgConnection,
    state: &AppState,
    arrival: Option<Uuid>,
    in_state: Option<&str>,
) -> ApiResult<Vec<api::Paket>> {
    let rows = sqlx::query(
        "SELECT id, firm, job_type, count, summary, state, offered_at, answer_due, answered_at,
                reason, note, catalog_version, framework_version
         FROM paket
         WHERE ($1::uuid IS NULL OR arrival_id = $1) AND ($2::text IS NULL OR state = $2)
           AND count > 0
         ORDER BY id DESC",
    )
    .bind(arrival)
    .bind(in_state)
    .fetch_all(conn)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        items.push(from_row(state, row).await?);
    }
    Ok(items)
}

/// One Paket with its eligibility answer and its history.
async fn read_full(conn: &mut PgConnection, state: &AppState, id: Uuid) -> ApiResult<api::Paket> {
    let row = sqlx::query(
        "SELECT id, firm, job_type, count, summary, state, offered_at, answer_due, answered_at,
                reason, note, catalog_version, framework_version, created_at
         FROM paket WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(Problem::not_found)?;
    let mut paket = from_row(state, &row).await?;
    if let Ok(last_due) = Date::parse(&paket.last_due) {
        let pinned = state.catalog_at(&paket.catalog_version).await?;
        paket.eligibility =
            jobs::eligibility(state, &pinned, &paket.job_type, &paket.firm, last_due);
    }
    let mut history = vec![api::PaketHistoryEntry {
        at: rfc3339(row.try_get("created_at")?),
        state: PaketState::Proposed.as_str().to_owned(),
        cause: "proposed".to_owned(),
        label: PaketState::Proposed.label().to_owned(),
    }];
    let recorded = sqlx::query(
        "SELECT type, at, data FROM event WHERE subject = $1 AND job_id IS NULL ORDER BY seq",
    )
    .bind(id.to_string())
    .fetch_all(&mut *conn)
    .await?;
    for event in recorded {
        let kind: String = event.try_get("type")?;
        let data: Value = event.try_get("data")?;
        let (to, cause) = match kind.as_str() {
            catalog::PAKET_OFFERED => (PaketState::Offered, HistoryCause::CalledOff),
            catalog::PAKET_TAKEN => (PaketState::Taken, HistoryCause::Taken),
            catalog::PAKET_UNPLACED if data["reason"]["code"] == NO_ANSWER => {
                (PaketState::Unplaced, HistoryCause::NoAnswer)
            }
            catalog::PAKET_UNPLACED if data["reason"]["code"] == MAIL_NOT_SENT => {
                (PaketState::Unplaced, HistoryCause::MailNotSent)
            }
            catalog::PAKET_UNPLACED => (PaketState::Unplaced, HistoryCause::Declined),
            _ => continue,
        };
        history.push(api::PaketHistoryEntry {
            at: rfc3339(event.try_get("at")?),
            state: to.as_str().to_owned(),
            cause: cause.as_str().to_owned(),
            label: cause.label().to_owned(),
        });
    }
    paket.history = Some(history);
    Ok(paket)
}

/// Forms one proposed Paket for each firm and job type among the jobs an arrival
/// created; jobs no framework covers stay without one.
pub async fn propose(
    conn: &mut PgConnection,
    state: &AppState,
    arrival_id: Uuid,
    created: &[Created],
) -> ApiResult<Vec<api::Paket>> {
    let mut groups: BTreeMap<(String, String), (Vec<Uuid>, Vec<ValidJob>)> = BTreeMap::new();
    for item in created {
        let Some((firm, _)) = &item.firm else {
            continue;
        };
        let key = (firm.clone(), item.job.job_type.as_str().to_owned());
        let group = groups.entry(key).or_default();
        group.0.push(item.id);
        group.1.push(item.job.clone());
    }
    let now = state.clock.now();
    let (mut job_ids, mut paket_ids) = (Vec::new(), Vec::new());
    for ((firm, job_type), (ids, jobs)) in groups {
        let framework = state.framework(&firm).ok_or_else(Problem::internal)?;
        let summary = summarise(&jobs, framework).ok_or_else(Problem::internal)?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO paket (id, arrival_id, firm, job_type, count, summary, last_due,
                                catalog_version, framework_version, state, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'proposed', $10)",
        )
        .bind(id)
        .bind(arrival_id)
        .bind(&firm)
        .bind(&job_type)
        .bind(i32::try_from(summary.count).unwrap_or(i32::MAX))
        .bind(json!(summary))
        .bind(sql_date(summary.last_due))
        .bind(state.catalog.version().as_str())
        .bind(framework.version.as_str())
        .bind(now)
        .execute(&mut *conn)
        .await?;
        paket_ids.extend(std::iter::repeat_n(id, ids.len()));
        job_ids.extend(ids);
    }
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query(
        "UPDATE job SET paket_id = u.paket_id
         FROM UNNEST($1::uuid[], $2::uuid[]) AS u(id, paket_id) WHERE job.id = u.id",
    )
    .bind(&job_ids)
    .bind(&paket_ids)
    .execute(&mut *conn)
    .await?;
    select(conn, state, Some(arrival_id), None).await
}

/// Sums the Paket up again from the jobs it still has and stores that; `None` when
/// every job is cancelled. The summary is the domain's, so it cannot carry a house
/// number or a name.
pub async fn resummarise(
    conn: &mut PgConnection,
    state: &AppState,
    paket_id: Uuid,
) -> ApiResult<Option<PaketSummary>> {
    let (firm, version): (String, String) =
        sqlx::query_as("SELECT firm, catalog_version FROM paket WHERE id = $1")
            .bind(paket_id)
            .fetch_one(&mut *conn)
            .await?;
    let documents: Vec<Value> = sqlx::query_scalar(
        "SELECT document FROM job WHERE paket_id = $1 AND state <> 'cancelled' ORDER BY id",
    )
    .bind(paket_id)
    .fetch_all(&mut *conn)
    .await?;
    // A stored job was valid on the day it arrived; its due day may have passed since.
    let long_ago = Date::from_ymd(1, 1, 1).ok_or_else(Problem::internal)?;
    let outdated = || Problem::new(ProblemCode::Conflict, explain::jobs_no_longer_valid());
    let catalog = state.catalog_at(&version).await?;
    let jobs = documents
        .into_iter()
        .map(|document| validate(&catalog, &JobDocument::from_value(document), long_ago))
        .collect::<Result<Vec<ValidJob>, _>>()
        .map_err(|_| outdated())?;
    let framework = state
        .framework(&firm)
        .ok_or_else(|| Problem::new(ProblemCode::Conflict, explain::firm_gone(&firm)))?;
    let Some(summary) = summarise(&jobs, framework) else {
        sqlx::query("UPDATE paket SET count = 0 WHERE id = $1")
            .bind(paket_id)
            .execute(&mut *conn)
            .await?;
        return Ok(None);
    };
    sqlx::query("UPDATE paket SET count = $2, summary = $3, last_due = $4 WHERE id = $1")
        .bind(paket_id)
        .bind(i32::try_from(summary.count).unwrap_or(i32::MAX))
        .bind(json!(summary))
        .bind(sql_date(summary.last_due))
        .execute(&mut *conn)
        .await?;
    Ok(Some(summary))
}

/// What a cancelled job leaves of its Paket: the summary without it, or, where the
/// other jobs or the data directory no longer allow one, only the count. A
/// cancellation never fails for what else is in the Paket. A Paket left without a
/// job loses its link: there is nothing to answer.
pub async fn after_cancel(
    conn: &mut PgConnection,
    state: &AppState,
    paket_id: Uuid,
) -> ApiResult<()> {
    let left = match resummarise(conn, state, paket_id).await {
        Ok(summary) => summary.map_or(0, |summary| summary.count),
        Err(problem) if problem.code() == ProblemCode::Conflict => {
            let count: i32 = sqlx::query_scalar(
                "UPDATE paket SET count = (SELECT COUNT(*) FROM job
                                           WHERE paket_id = $1 AND state <> 'cancelled')
                 WHERE id = $1 RETURNING count",
            )
            .bind(paket_id)
            .fetch_one(&mut *conn)
            .await?;
            usize::try_from(count).unwrap_or(0)
        }
        Err(problem) => return Err(problem),
    };
    if left == 0 {
        sqlx::query("DELETE FROM offer_link WHERE paket_id = $1")
            .bind(paket_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Makes an offered Paket unplaced, with its jobs, their history and the events.
pub async fn unplace(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    paket_id: Uuid,
    reason: &api::Reason,
    note: Option<&str>,
    cause: HistoryCause,
) -> ApiResult<()> {
    let row = sqlx::query(
        "UPDATE paket SET state = 'unplaced', answered_at = $2, reason = $3, note = $4
         WHERE id = $1 RETURNING firm, count",
    )
    .bind(paket_id)
    .bind(now)
    .bind(&reason.code)
    .bind(note)
    .fetch_one(&mut *conn)
    .await?;
    let firm: String = row.try_get("firm")?;
    let count: i32 = row.try_get("count")?;
    let moved = lock_jobs(conn, paket_id, &[JobState::Offered]).await?;
    let event = |job: &Moving| NewEvent {
        job_id: Some(job.id),
        kind: catalog::JOB_UNPLACED,
        subject: job.reference.clone(),
        data: json!({ "job_id": job.id, "paket_id": paket_id, "reason": reason }),
    };
    let detail = json!({ "paket_id": paket_id, "reason": reason.code });
    move_jobs(
        conn,
        state,
        now,
        &moved,
        &Change {
            to: JobState::Unplaced,
            cause,
            detail: &detail,
        },
        Some(&event),
    )
    .await?;
    // The firm's own sentence stays with the Paket: no event carries a person's words.
    let data = json!({ "paket_id": paket_id, "firm": firm, "count": count, "reason": reason });
    let unplaced = NewEvent {
        job_id: None,
        kind: catalog::PAKET_UNPLACED,
        subject: paket_id.to_string(),
        data,
    };
    events::append(conn, &state.source(), now, &[unplaced]).await?;
    Ok(())
}

/// Lists Pakete.
#[utoipa::path(
    get, path = "/api/v1/packages", operation_id = "packages_list", tag = "packages",
    params(api::PaketQuery),
    responses(
        (status = 200, description = "The Pakete, newest first.", body = api::PaketList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn list(
    State(state): State<AppState>,
    _: Coordinator,
    ApiQuery(query): ApiQuery<api::PaketQuery>,
) -> ApiResult<Json<api::PaketList>> {
    if query
        .state
        .as_deref()
        .is_some_and(|s| PaketState::parse(s).is_none())
    {
        return Err(Problem::invalid(explain::unreadable_query()));
    }
    let mut conn = state.pool.acquire().await?;
    let items = select(&mut conn, &state, None, query.state.as_deref()).await?;
    Ok(Json(api::PaketList { items }))
}

/// Reads a Paket with „Darf die Firma?" for its last due day and with its history.
#[utoipa::path(
    get, path = "/api/v1/packages/{id}", operation_id = "package_read", tag = "packages",
    params(("id" = Uuid, Path, description = "The Paket.")),
    responses(
        (status = 200, description = "The Paket with `eligibility` and `history`.", body = api::Paket),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn read(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Paket>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(read_full(&mut conn, &state, id).await?))
}

/// Calls a Paket off to its firm: decides eligibility, sets the answer deadline,
/// makes the answer link and writes the offer e-mail, all or nothing.
#[utoipa::path(
    post, path = "/api/v1/packages/{id}/call-off", operation_id = "package_call_off", tag = "packages",
    params(("id" = Uuid, Path, description = "The Paket."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer."),),
    responses(
        (status = 200, description = "The Paket, now offered, with its answer deadline.", body = api::Paket),
        (status = 409, description = "`not-eligible` with the reasons as `faults`, or `wrong-state` unless the Paket is proposed or unplaced.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction, read from top to bottom"
)]
pub async fn call_off(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Paket>> {
    let mut tx = tx::begin(&state.pool).await?;
    let row = sqlx::query(
        "SELECT firm, job_type, state, catalog_version FROM paket WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::not_found)?;
    let firm_id: String = row.try_get("firm")?;
    let current =
        PaketState::parse(&row.try_get::<String, _>("state")?).ok_or_else(Problem::internal)?;
    if !matches!(current, PaketState::Proposed | PaketState::Unplaced) {
        let detail = explain::paket_not_callable(current.label());
        return Err(Problem::new(ProblemCode::WrongState, detail));
    }
    let gone = || Problem::new(ProblemCode::Conflict, explain::firm_gone(&firm_id));
    let framework = state.framework(&firm_id).ok_or_else(gone)?;
    let firm = state.firm(&firm_id).ok_or_else(gone)?;
    let summary = resummarise(&mut tx, &state, id)
        .await?
        .ok_or_else(|| Problem::new(ProblemCode::WrongState, explain::paket_empty()))?;

    crate::site_authority::check_paket(&state, &mut tx, id, &firm_id).await?;
    let version: String = row.try_get("catalog_version")?;
    let pinned = state.catalog_at(&version).await?;
    // Decided here, whatever a screen showed.
    let answer = eligible(
        &pinned,
        &summary.job_type,
        &firm.holder(),
        None,
        summary.last_due,
    )
    .map_err(|refusal| Problem::new(ProblemCode::Conflict, refusal.sentence))?;
    if !answer.eligible {
        let faults = answer
            .reasons
            .iter()
            .map(|reason| Fault {
                field: format!("{}/{}", reason.subject.as_str(), reason.nachweis),
                code: reason.code.as_str().to_owned(),
                sentence: reason.sentence.clone(),
            })
            .collect();
        let detail = explain::not_eligible(&firm.name, &summary.last_due.german());
        return Err(Problem::new(ProblemCode::NotEligible, detail).faults(faults));
    }

    let now = state.clock.now();
    let days = framework.answer_within_working_days;
    let answer_day = workdays::add(state.today(), days, |day| state.is_holiday(day));
    let answer_due = end_of_day(answer_day);
    sqlx::query(
        "UPDATE paket SET state = 'offered', offered_at = $2, answer_due = $3, answered_at = NULL,
                          reason = NULL, note = NULL, catalog_version = $4, framework_version = $5
         WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .bind(answer_due)
    .bind(&version)
    .bind(framework.version.as_str())
    .execute(&mut *tx)
    .await?;
    let moved = lock_jobs(&mut tx, id, &[JobState::Created, JobState::Unplaced]).await?;
    let detail = json!({ "paket_id": id });
    move_jobs(
        &mut tx,
        &state,
        now,
        &moved,
        &Change {
            to: JobState::Offered,
            cause: HistoryCause::CalledOff,
            detail: &detail,
        },
        None,
    )
    .await?;
    let offered = NewEvent {
        job_id: None,
        kind: catalog::PAKET_OFFERED,
        subject: id.to_string(),
        data: json!({
            "paket_id": id, "firm": firm_id, "count": summary.count, "answer_due": rfc3339(answer_due),
        }),
    };
    events::append(&mut tx, &state.source(), now, &[offered]).await?;

    let key = offers::new_key()?;
    sqlx::query("DELETE FROM offer_link WHERE paket_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO offer_link (key_digest, paket_id, created_at) VALUES ($1, $2, $3)")
        .bind(offers::key_digest(&key))
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let link = format!("{}/a/{key}", state.config.public_url);
    let message = mail::offer(
        &summary,
        pinned
            .job(&summary.job_type)
            .ok_or_else(Problem::internal)?,
        &state.directory.auftraggeber.name,
        &framework.email,
        answer_day,
        &link,
    )?;
    mail::store(&mut tx, now, &message, Some(id), None).await?;
    let paket = read_full(&mut tx, &state, id).await?;
    tx.commit().await?;
    tracing::info!(paket_id = %id, count = summary.count, "paket called off");
    Ok(Json(paket))
}

/// Unplaces every offered Paket whose answer deadline has passed. Safe to run again
/// and from several processes: the second waits for the rows and finds them done.
pub async fn lapse(state: &AppState) -> ApiResult<usize> {
    let mut tx = tx::begin(&state.pool).await?;
    let now = state.clock.now();
    let due = sqlx::query(
        "SELECT id, answer_due FROM paket WHERE state = 'offered' AND answer_due <= $1
         ORDER BY id FOR UPDATE",
    )
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    for row in &due {
        let id: Uuid = row.try_get("id")?;
        let reason = api::Reason {
            code: NO_ANSWER.to_owned(),
            label: decline_label(NO_ANSWER, row.try_get("answer_due")?),
        };
        unplace(
            &mut tx,
            state,
            now,
            id,
            &reason,
            None,
            HistoryCause::NoAnswer,
        )
        .await?;
    }
    tx.commit().await?;
    if !due.is_empty() {
        tracing::info!(count = due.len(), "pakete unplaced: no answer");
    }
    Ok(due.len())
}
