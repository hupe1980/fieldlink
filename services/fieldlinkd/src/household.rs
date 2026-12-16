//! The household's appointment page: a link the Auftraggeber hands the household,
//! whose key is the capability to read one job's appointment and to wish for another
//! day. The page shows no name, no address, no serial and no reference; a wish never
//! moves the agreed day, the firm does.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use fieldlink_core::appointment::{self, Policy};
use fieldlink_core::limits::{Limit, MAX_DAY_REQUESTS, MAX_REQUESTED_DAYS};
use fieldlink_core::{Date, HistoryCause, JobState, explain};
use fieldlink_service::auth::{Actor, CoordinatorOrSystem};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, tx};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson};
use crate::appointment::{Appointment, Slot, Status};
use crate::kinds;
use crate::offers::{SameOrigin, key_digest, new_key};
use crate::state::{ApiResult, AppState, domain_day, rfc3339, sql_date};

/// How long after its job ended a link still shows the outcome.
const SHOWN_AFTER_END: Duration = Duration::days(14);
/// Most days the page offers to choose from.
const CHOOSABLE: usize = 20;
/// The characters of a key: 256 bits as base64url without padding.
const KEY_CHARS: usize = 43;

fn well_formed(key: &str) -> bool {
    key.len() == KEY_CHARS
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn unknown() -> Problem {
    Problem::new(ProblemCode::NotFound, explain::household_unknown())
}

/// The job states a household link can be made for and a wish recorded on.
const OPEN: [JobState; 4] = [
    JobState::Created,
    JobState::Offered,
    JobState::Placed,
    JobState::Unplaced,
];

/// Makes the job's household link and ends the one before.
#[utoipa::path(
    post, path = "/api/v1/jobs/{id}/household-link", operation_id = "job_household_link", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job.")),
    request_body = api::Empty,
    responses(
        (status = 201, description = "The link, shown this once: only a digest of its key is kept. The job's previous link leads nowhere from now on.", body = api::HouseholdLink),
        (status = "default", description = "A refusal: `wrong-state` for a job that is cancelled, submitted, failed, accepted, settled or erased.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn household_link(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
    _body: ApiJson<api::Empty>,
) -> ApiResult<(StatusCode, Json<api::HouseholdLink>)> {
    let mut tx = tx::begin(&state.pool).await?;
    let row = sqlx::query(
        "SELECT state, erased_at, job_type, catalog_version FROM job WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::not_found)?;
    let open =
        JobState::parse(&row.try_get::<String, _>("state")?).is_some_and(|job| OPEN.contains(&job));
    if !open
        || row
            .try_get::<Option<OffsetDateTime>, _>("erased_at")?
            .is_some()
    {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::household_link_ended(),
        ));
    }
    let (_, job_type) = crate::visits::job_type_at(
        &state,
        row.try_get("catalog_version")?,
        row.try_get("job_type")?,
    )
    .await?;
    if job_type.appointment.policy == Policy::None {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::household_link_none(),
        ));
    }
    let now = state.clock.now();
    sqlx::query("UPDATE household_link SET ended_at = $2 WHERE job_id = $1 AND ended_at IS NULL")
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let key = new_key()?;
    sqlx::query(
        "INSERT INTO household_link (id, key_digest, job_id, created_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(key_digest(&key))
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, "household link made");
    Ok((
        StatusCode::CREATED,
        Json(api::HouseholdLink {
            url: format!("{}/t/{key}", state.config.public_url.trim_end_matches('/')),
            created_at: rfc3339(now),
        }),
    ))
}

/// The live link's job behind a key, perhaps locked; every key that leads nowhere
/// gets the same answer.
async fn find(
    state: &AppState,
    conn: &mut PgConnection,
    key: &str,
    lock: bool,
) -> ApiResult<PgRow> {
    if !well_formed(key) {
        return Err(unknown());
    }
    // The same query twice: the queries guard reads only literal text.
    let query = if lock {
        sqlx::query(
            "SELECT l.id AS link_id, j.id, j.state, j.job_type, j.catalog_version, j.firm, j.not_before,
                    j.due_day, j.ended_at, j.agreed_on, j.agreed_from, j.agreed_until, j.agreed_half,
                    j.agreed_basis, j.agreed_revision, j.alternative_id, j.took_alternative, alt.day AS alt_day,
                    alt.from_time AS alt_from, alt.until_time AS alt_until, alt.half AS alt_half,
                    EXISTS (SELECT 1 FROM visit v WHERE v.job_id = j.id AND v.state = 'open') AS under_way
             FROM household_link l JOIN job j ON j.id = l.job_id
             LEFT JOIN alternative alt ON alt.id = j.alternative_id
             WHERE l.key_digest = $1 AND l.ended_at IS NULL AND j.erased_at IS NULL
               AND (j.ended_at IS NULL OR j.ended_at > $2)
             FOR UPDATE OF j",
        )
    } else {
        sqlx::query(
            "SELECT l.id AS link_id, j.id, j.state, j.job_type, j.catalog_version, j.firm, j.not_before,
                    j.due_day, j.ended_at, j.agreed_on, j.agreed_from, j.agreed_until, j.agreed_half,
                    j.agreed_basis, j.agreed_revision, j.alternative_id, j.took_alternative, alt.day AS alt_day,
                    alt.from_time AS alt_from, alt.until_time AS alt_until, alt.half AS alt_half,
                    EXISTS (SELECT 1 FROM visit v WHERE v.job_id = j.id AND v.state = 'open') AS under_way
             FROM household_link l JOIN job j ON j.id = l.job_id
             LEFT JOIN alternative alt ON alt.id = j.alternative_id
             WHERE l.key_digest = $1 AND l.ended_at IS NULL AND j.erased_at IS NULL
               AND (j.ended_at IS NULL OR j.ended_at > $2)",
        )
    };
    let row = query
        .bind(key_digest(key))
        .bind(state.clock.now() - SHOWN_AFTER_END)
        .fetch_optional(conn)
        .await?;
    row.ok_or_else(unknown)
}

/// The job's period: its first day, if it names one, and its due day.
fn period(row: &PgRow) -> ApiResult<(Option<Date>, Date)> {
    let first = row
        .try_get::<Option<String>, _>("not_before")?
        .as_deref()
        .and_then(crate::firm::day_of);
    Ok((first, domain_day(row.try_get("due_day")?)))
}

/// The working days a wish may name: after today, within the period, at most [`CHOOSABLE`].
fn choosable(state: &AppState, first: Option<Date>, last: Date) -> Vec<Date> {
    let mut days = Vec::new();
    let mut day = state.today();
    while days.len() < CHOOSABLE {
        let Some(next) = day.next() else { break };
        day = next;
        if day > last {
            break;
        }
        if first.is_some_and(|first| day < first) || day.is_weekend() || state.is_holiday(day) {
            continue;
        }
        days.push(day);
    }
    days
}

/// A day request from a row with `request_days`, `request_half` and `request_at`.
pub fn request_of(row: &PgRow) -> ApiResult<Option<api::DayRequest>> {
    let days: Option<Vec<time::Date>> = row.try_get("request_days")?;
    let half: Option<String> = row.try_get("request_half")?;
    let at: Option<OffsetDateTime> = row.try_get("request_at")?;
    Ok(days.zip(at).map(|(days, at)| api::DayRequest {
        days: days.into_iter().map(|day| domain_day(day).iso()).collect(),
        half_day: half.as_deref().and_then(api::HalfDay::parse),
        created_at: rfc3339(at),
    }))
}

/// The job's open request, while the job is open.
pub async fn open_request(
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Option<api::DayRequest>> {
    let row = sqlx::query(
        "SELECT r.days AS request_days, r.half_day AS request_half, r.created_at AS request_at
         FROM day_request r JOIN job j ON j.id = r.job_id
         WHERE r.job_id = $1 AND j.state IN ('created', 'offered', 'placed', 'unplaced')",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    row.as_ref()
        .map(request_of)
        .transpose()
        .map(Option::flatten)
}

/// When the job's live household link was made.
pub async fn live_link_at(conn: &mut PgConnection, job: Uuid) -> ApiResult<Option<String>> {
    let at: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT created_at FROM household_link WHERE job_id = $1 AND ended_at IS NULL",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    Ok(at.map(rfc3339))
}

/// The page's view: an allowlist, built field by field.
async fn view(state: &AppState, conn: &mut PgConnection, row: &PgRow) -> ApiResult<api::Household> {
    let id: Uuid = row.try_get("id")?;
    let job = JobState::parse(&row.try_get::<String, _>("state")?).ok_or_else(Problem::internal)?;
    let household_state = match job {
        JobState::Created | JobState::Offered | JobState::Placed | JobState::Unplaced => {
            api::HouseholdState::Open
        }
        JobState::Submitted | JobState::Accepted | JobState::Settled => api::HouseholdState::Done,
        JobState::Cancelled => api::HouseholdState::Cancelled,
        JobState::Failed => api::HouseholdState::Failed,
    };
    let open = matches!(household_state, api::HouseholdState::Open);
    let (first, last) = period(row)?;
    let days = if open {
        choosable(state, first, last)
    } else {
        Vec::new()
    };
    let firm: Option<String> = row.try_get("firm")?;
    let auftraggeber = &state.directory.auftraggeber;
    let (_, job_type) = crate::visits::job_type_at(
        state,
        &row.try_get::<String, _>("catalog_version")?,
        &row.try_get::<String, _>("job_type")?,
    )
    .await?;
    Ok(api::Household {
        anrede: auftraggeber.anrede.as_str().to_owned(),
        auftraggeber: api::HouseholdContact {
            name: auftraggeber.name.clone(),
            phone: auftraggeber.phone.clone(),
            email: auftraggeber.sender_email.clone(),
        },
        job_type_name: job_type.name.clone(),
        client_owned: matches!(job_type.appointment.policy, Policy::Client { .. }),
        firm_name: firm
            .filter(|_| {
                job != JobState::Created && job != JobState::Offered && job != JobState::Unplaced
            })
            .map(|firm| state.firm_name(&firm)),
        state: household_state,
        agreed: if open {
            crate::firm::agreed_of(row)?
        } else {
            None
        },
        alternative: if open {
            alternative(state, conn, row).await?
        } else {
            None
        },
        period: api::HouseholdPeriod {
            first: first.map(Date::iso),
            last: last.iso(),
        },
        request: if open {
            open_request(conn, id).await?
        } else {
            None
        },
        requestable: open && !row.try_get::<bool, _>("under_way")? && !days.is_empty(),
        choosable: days.iter().map(|day| day.iso()).collect(),
    })
}

/// The Ersatztermin of an announced job, and whether its household can take it.
async fn alternative(
    state: &AppState,
    conn: &mut PgConnection,
    row: &PgRow,
) -> ApiResult<Option<api::HouseholdAlternative>> {
    let (Some(id), Some(slot), Some(day)) = (
        row.try_get::<Option<Uuid>, _>("alternative_id")?,
        crate::firm::alternative_of(row)?,
        row.try_get::<Option<time::Date>, _>("agreed_on")?,
    ) else {
        return Ok(None);
    };
    let took: bool = row.try_get("took_alternative")?;
    let announced = domain_day(day);
    let state_now = if took {
        api::AlternativeState::Taken
    } else if !appointment::takeable(state.today(), announced)
        || row.try_get::<bool, _>("under_way")?
        || !has_place(conn, id).await?
    {
        api::AlternativeState::Gone
    } else {
        api::AlternativeState::Free
    };
    Ok(Some(api::HouseholdAlternative {
        slot,
        // Once taken, the agreed day is the Ersatztermin and nothing is left to take.
        take_until: (!took)
            .then(|| appointment::take_until(announced))
            .flatten()
            .map(Date::iso),
        state: state_now,
    }))
}

/// Whether the Ersatztermin has a place left: its live takers are fewer than its places.
async fn has_place(conn: &mut PgConnection, alternative: Uuid) -> ApiResult<bool> {
    let free: bool = sqlx::query_scalar(
        "SELECT a.places > (SELECT count(*) FROM job t WHERE t.alternative_id = a.id
                              AND t.took_alternative AND t.state <> 'cancelled'
                              AND t.erased_at IS NULL)
         FROM alternative a WHERE a.id = $1",
    )
    .bind(alternative)
    .fetch_one(conn)
    .await?;
    Ok(free)
}

/// Shows one job's appointment. Reading it any number of times, by any program,
/// changes nothing.
#[utoipa::path(
    get, path = "/api/v1/household/{key}", operation_id = "household_read", tag = "household",
    params(("key" = String, Path, description = "The key of the household link.")),
    responses(
        (status = 200, description = "The appointment as the household sees it: no name, address, serial or reference. `Cache-Control: no-store`.", body = api::Household),
        (status = 404, description = "The same answer for every key that leads nowhere: unknown, replaced, of an erased job, or 14 days after the job ended.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn read(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<api::Household>> {
    let mut conn = state.pool.acquire().await?;
    let row = find(&state, &mut conn, &key, false).await?;
    Ok(Json(view(&state, &mut conn, &row).await?))
}

/// Records the household's wish for other days. The agreed day stands until the firm
/// agrees a new one.
#[utoipa::path(
    post, path = "/api/v1/household/{key}/day-request", operation_id = "household_day_request", tag = "household",
    params(("key" = String, Path, description = "The key of the household link.")),
    request_body = api::DayRequestInput,
    responses(
        (status = 200, description = "The page's view with the wish. A newer wish replaces the open one.", body = api::Household),
        (status = 403, description = "The request did not come from the page: it needs `Sec-Fetch-Site: same-origin` or an `Origin` equal to the service's public address.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal: `invalid-input` with faults at `/days` (`count`, `twice`), `/days/<i>` (`not-choosable`) and `/half_day` (`unknown`); `wrong-state` for a job that takes no wish or whose visit is under way; `rate-limited` after five wishes today.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn day_request(
    State(state): State<AppState>,
    Path(key): Path<String>,
    _origin: SameOrigin,
    ApiJson(request): ApiJson<api::DayRequestInput>,
) -> ApiResult<Json<api::Household>> {
    let mut tx = tx::begin(&state.pool).await?;
    let row = find(&state, &mut tx, &key, true).await?;
    let id: Uuid = row.try_get("id")?;
    let open =
        JobState::parse(&row.try_get::<String, _>("state")?).is_some_and(|job| OPEN.contains(&job));
    if !open {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::day_request_closed(),
        ));
    }
    if row.try_get::<bool, _>("under_way")? {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::day_request_under_way(),
        ));
    }
    let (first, last) = period(&row)?;
    let (days, half) = checked(&request, &choosable(&state, first, last))?;
    let now = state.clock.now();
    let today: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_history
         WHERE job_id = $1 AND cause = $2 AND (at AT TIME ZONE 'Europe/Berlin')::date = $3",
    )
    .bind(id)
    .bind(HistoryCause::DayRequested.as_str())
    .bind(sql_date(state.today()))
    .fetch_one(&mut *tx)
    .await?;
    if usize::try_from(today).unwrap_or(usize::MAX) >= MAX_DAY_REQUESTS {
        return Err(Problem::new(
            ProblemCode::RateLimited,
            explain::limit(Limit::DayRequests),
        ));
    }
    let sql_days: Vec<time::Date> = days.iter().copied().map(sql_date).collect();
    sqlx::query(
        "INSERT INTO day_request (job_id, days, half_day, created_at) VALUES ($1, $2, $3, $4)
         ON CONFLICT (job_id) DO UPDATE
         SET days = EXCLUDED.days, half_day = EXCLUDED.half_day, created_at = EXCLUDED.created_at",
    )
    .bind(id)
    .bind(&sql_days)
    .bind(half.map(api::HalfDay::as_str))
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let link: Uuid = row.try_get("link_id")?;
    let by = Command::new(Actor::Household {
        link: link.to_string(),
    });
    let detail = json!({
        "days": days.iter().map(|day| day.iso()).collect::<Vec<_>>(),
        "half_day": half.map(api::HalfDay::as_str),
    });
    let job = JobState::parse(&row.try_get::<String, _>("state")?).ok_or_else(Problem::internal)?;
    crate::visits::history(
        &mut tx,
        id,
        now,
        job,
        HistoryCause::DayRequested,
        &detail,
        &by,
    )
    .await?;
    let row = find(&state, &mut tx, &key, false).await?;
    let answer = view(&state, &mut tx, &row).await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, days = days.len(), "day requested");
    Ok(Json(answer))
}

/// Takes the Ersatztermin of the announced day for this household: its day becomes the
/// agreed one and the firm's plan moves with it.
#[utoipa::path(
    post, path = "/api/v1/household/{key}/alternative", operation_id = "household_take_alternative", tag = "household",
    params(("key" = String, Path, description = "The key of the household link.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The page's view with the Ersatztermin as the agreed day. A repeat after a take answers the same and changes nothing.", body = api::Household),
        (status = 403, description = "The request did not come from the page: it needs `Sec-Fetch-Site: same-origin` or an `Origin` equal to the service's public address.", body = api::Problem, content_type = "application/problem+json"),
        (status = 409, description = "`conflict`: every place is taken. The announced day stands.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal: `wrong-state` for a job without an Ersatztermin, whose visit is under way, that is no longer open, or once the announced day has begun.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction: lock, count, move, tell"
)]
pub async fn take_alternative(
    State(state): State<AppState>,
    Path(key): Path<String>,
    _origin: SameOrigin,
    _body: ApiJson<api::Empty>,
) -> ApiResult<Json<api::Household>> {
    let mut tx = tx::begin(&state.pool).await?;
    let row = find(&state, &mut tx, &key, true).await?;
    let id: Uuid = row.try_get("id")?;
    let job = JobState::parse(&row.try_get::<String, _>("state")?).ok_or_else(Problem::internal)?;
    if !OPEN.contains(&job) {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::day_request_closed(),
        ));
    }
    let wrong = |sentence: String| Problem::new(ProblemCode::WrongState, sentence);
    let alternative: Uuid = row
        .try_get::<Option<Uuid>, _>("alternative_id")?
        .ok_or_else(|| wrong(explain::alternative_none()))?;
    if row.try_get::<bool, _>("took_alternative")? {
        let answer = view(&state, &mut tx, &row).await?;
        tx.commit().await?;
        return Ok(Json(answer));
    }
    if row.try_get::<bool, _>("under_way")? {
        return Err(wrong(explain::day_request_under_way()));
    }
    let announced = domain_day(
        row.try_get::<Option<time::Date>, _>("agreed_on")?
            .ok_or_else(Problem::internal)?,
    );
    if !appointment::takeable(state.today(), announced) {
        let until = appointment::take_until(announced).unwrap_or(announced);
        return Err(wrong(explain::alternative_too_late(until)));
    }
    // The Ersatztermin's row serialises its takers: the count below sees every commit
    // before this lock.
    let offered = sqlx::query(
        "SELECT day, from_time, until_time, half FROM alternative WHERE id = $1 FOR UPDATE",
    )
    .bind(alternative)
    .fetch_one(&mut *tx)
    .await?;
    if !has_place(&mut tx, alternative).await? {
        return Err(Problem::new(
            ProblemCode::Conflict,
            explain::alternative_gone(),
        ));
    }
    let now = state.clock.now();
    let day: time::Date = offered.try_get("day")?;
    let from: Option<time::Time> = offered.try_get("from_time")?;
    let until: Option<time::Time> = offered.try_get("until_time")?;
    let half: Option<String> = offered.try_get("half")?;
    let link: Uuid = row.try_get("link_id")?;
    sqlx::query(
        "UPDATE job SET agreed_on = $2, agreed_from = $3, agreed_until = $4, agreed_half = $5,
                        agreed_at = $6, agreed_by = $7, agreed_basis = 'agreed', took_alternative = true
         WHERE id = $1",
    )
    .bind(id)
    .bind(day)
    .bind(from)
    .bind(until)
    .bind(half.as_deref())
    .bind(now)
    .bind(link.to_string())
    .execute(&mut *tx)
    .await?;
    // The person announced for the day serves the Ersatztermin: the firm checked both.
    sqlx::query("UPDATE assignment SET day = $2 WHERE job_id = $1")
        .bind(id)
        .bind(day)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM day_request WHERE job_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let slot = crate::firm::alternative_of(&row)?.ok_or_else(Problem::internal)?;
    let by = Command::new(Actor::Household {
        link: link.to_string(),
    });
    let detail = json!({
        "on": slot.on,
        "from": slot.from,
        "until": slot.until,
        "half_day": slot.half_day.map(api::HalfDay::as_str),
    });
    crate::visits::history(
        &mut tx,
        id,
        now,
        job,
        HistoryCause::AlternativeTaken,
        &detail,
        &by,
    )
    .await?;
    let firm: Option<String> = row.try_get("firm")?;
    let firm = firm.ok_or_else(Problem::internal)?;
    let firm_name = state.firm_name(&firm);
    let reference: String = sqlx::query_scalar("SELECT reference FROM job WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let data = Appointment {
        reference: &reference,
        id: id.to_string(),
        status: Status::Confirmed,
        on: domain_day(day),
        slot: match (&slot.from, &slot.until, slot.half_day) {
            (Some(from), Some(until), _) => Some(Slot::Window(from.clone(), until.clone())),
            (_, _, Some(half)) => Some(Slot::Half(half.as_str())),
            _ => None,
        },
        performer: Some(&firm_name),
        reason: None,
        responsible: None,
        extension: crate::appointment::scheduled_extension(id, Some(&firm), "agreed", None, None),
    }
    .document();
    let event = NewEvent {
        job_id: Some(id),
        kind: kinds::VISIT_SCHEDULED,
        subject: reference,
        data,
    };
    events::append(&mut tx, &state.source(), now, &by, &[event]).await?;
    let row = find(&state, &mut tx, &key, false).await?;
    let answer = view(&state, &mut tx, &row).await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, "ersatztermin taken");
    Ok(Json(answer))
}

/// The wish's days, sorted, and its half, or every fault at once.
fn checked(
    request: &api::DayRequestInput,
    choosable: &[Date],
) -> ApiResult<(Vec<Date>, Option<api::HalfDay>)> {
    let mut faults = Vec::new();
    let mut fault = |field: String, code: &str, sentence: String| {
        faults.push(Fault {
            field,
            code: code.to_owned(),
            sentence,
        });
    };
    let count = request.days.len();
    if count == 0 || count > MAX_REQUESTED_DAYS {
        fault(
            "/days".to_owned(),
            "count",
            explain::day_request_count(MAX_REQUESTED_DAYS),
        );
    }
    let mut days: Vec<Date> = Vec::new();
    for (index, text) in request.days.iter().enumerate().take(MAX_REQUESTED_DAYS) {
        match Date::parse(text).ok().filter(|day| choosable.contains(day)) {
            Some(day) if days.contains(&day) => {
                fault("/days".to_owned(), "twice", explain::day_request_twice());
            }
            Some(day) => days.push(day),
            None => {
                let shown = Date::parse(text)
                    .map_or_else(|_| text.chars().take(10).collect(), Date::german);
                fault(
                    format!("/days/{index}"),
                    "not-choosable",
                    explain::day_request_not_choosable(&shown),
                );
            }
        }
    }
    let half = match request.half_day.as_deref() {
        None => None,
        Some(text) => {
            let half = api::HalfDay::parse(text);
            if half.is_none() {
                fault(
                    "/half_day".to_owned(),
                    "unknown",
                    explain::day_request_half_day(),
                );
            }
            half
        }
    };
    if !faults.is_empty() {
        return Err(Problem::invalid(explain::day_request_refused()).faults(faults));
    }
    days.sort_unstable();
    Ok((days, half))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn input(days: &[&str], half: Option<&str>) -> api::DayRequestInput {
        api::DayRequestInput {
            days: days.iter().map(|day| (*day).to_owned()).collect(),
            half_day: half.map(str::to_owned),
        }
    }

    fn codes(problem: &Problem) -> Vec<(String, String)> {
        problem
            .fault_list()
            .iter()
            .map(|fault| (fault.field.clone(), fault.code.clone()))
            .collect()
    }

    #[test]
    fn a_wish_names_one_to_three_offered_days_once_and_a_known_half() {
        let offered = [
            day("2026-12-15"),
            day("2026-12-16"),
            day("2026-12-17"),
            day("2026-12-18"),
        ];
        let (days, half) = checked(
            &input(&["2026-12-17", "2026-12-15"], Some("morning")),
            &offered,
        )
        .unwrap();
        assert_eq!(days, [day("2026-12-15"), day("2026-12-17")]);
        assert_eq!(half, Some(api::HalfDay::Morning));
        let refused = |days: &[&str], half: Option<&str>| {
            codes(&checked(&input(days, half), &offered).unwrap_err())
        };
        assert_eq!(refused(&[], None), [("/days".into(), "count".into())]);
        assert_eq!(
            refused(
                &["2026-12-15", "2026-12-16", "2026-12-17", "2026-12-18"],
                None
            ),
            [("/days".into(), "count".into())]
        );
        assert_eq!(
            refused(&["2026-12-15", "2026-12-15"], None),
            [("/days".into(), "twice".into())]
        );
        assert_eq!(
            refused(&["2026-12-19", "morgen"], Some("evening")),
            [
                ("/days/0".into(), "not-choosable".into()),
                ("/days/1".into(), "not-choosable".into()),
                ("/half_day".into(), "unknown".into()),
            ]
        );
    }

    #[test]
    fn a_key_is_43_base64url_characters() {
        let key = new_key().unwrap();
        assert!(well_formed(&key));
        for bad in [
            "",
            "abc",
            &key[..42],
            &format!("{key}x"),
            &key.replace(|_: char| true, "."),
        ] {
            assert!(!well_formed(bad), "{bad}");
        }
    }
}
