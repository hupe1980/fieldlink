//! The firm's workspace: its jobs by street, its people, their links and who does
//! what on which day. Every query takes the firm from the credential.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fieldlink_core::appointment::{self, Policy, Precision, Unfit};
use fieldlink_core::job::{HistoryCause, JobState};
use fieldlink_core::limits::{Limit, MAX_ASSIGN_JOBS};
use fieldlink_core::{Date, FirmFile, Person, explain};
use fieldlink_service::auth::{Coordinator, FirmOffice};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::links::{self, Kind};
use fieldlink_service::{Fault, Problem, ProblemCode, tx};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson, ApiQuery};
use crate::appointment::{Appointment, Slot as AppointmentSlot, Status};
use crate::jobs::page_size;
use crate::kinds;
use crate::mail;
use crate::state::{ApiResult, AppState, berlin_day, domain_day, rfc3339, sql_date};
use crate::visits::{self, decide, eligibility_view, job_type_at, not_eligible};

/// How long a firm's link opens its workspace.
pub const FIRM_LINK_LIFE: Duration = Duration::days(90);
/// How long a Monteur's link opens the field app.
pub const MONTEUR_LINK_LIFE: Duration = Duration::days(30);
/// How long after its end a job stays in the workspace, and a workspace without
/// work stays open.
pub const SHOWN_AFTER_END: Duration = Duration::days(14);

// ── The firm's link ──────────────────────────────────────────────────────────

/// Serialises the changes of one firm's link: two takes at once make one link.
async fn lock_firm(conn: &mut PgConnection, firm: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("firm-link:{firm}"))
        .execute(conn)
        .await?;
    Ok(())
}

/// Ends the firm's link and the links of its people, makes a new one and writes its
/// e-mail to the outbox, in the caller's transaction, which holds [`lock_firm`]. The key exists in the message
/// and nowhere else. Answers when the link ends.
async fn mint_link(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    firm: &str,
) -> ApiResult<OffsetDateTime> {
    let gone = || Problem::new(ProblemCode::Conflict, explain::firm_gone(firm));
    let framework = state.framework(firm).ok_or_else(gone)?;
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE firm_link SET ended_at = $2
         WHERE firm = $1 AND ended_at IS NULL AND NOT development RETURNING id",
    )
    .bind(firm)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    // Whoever held the firm's key could make keys for its people: they end with it.
    sqlx::query(
        "UPDATE monteur_link l SET ended_at = $2 FROM monteur m
         WHERE m.id = l.monteur_id AND m.firm = $1 AND l.ended_at IS NULL AND NOT l.development",
    )
    .bind(firm)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    // A message not yet sent would hand out a key that opens nothing.
    sqlx::query(
        "UPDATE mail SET text = '', html = '', error = 'superseded'
         WHERE firm_link_id = ANY($1) AND sent_at IS NULL AND error IS NULL",
    )
    .bind(&ended)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE job_flag SET seen_at = $2
         WHERE kind = 'firm-link-not-sent' AND seen_at IS NULL AND detail ->> 'firm' = $1",
    )
    .bind(firm)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    let package = sqlx::query(
        "SELECT count, job_type, catalog_version, summary -> 'postcodes' AS postcodes FROM package
         WHERE firm = $1 AND state = 'taken' ORDER BY answered_at DESC, id DESC LIMIT 1",
    )
    .bind(firm)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| Problem::new(ProblemCode::WrongState, explain::firm_without_jobs()))?;
    let count = usize::try_from(package.try_get::<i32, _>("count")?).unwrap_or(0);
    let postcodes: Vec<String> = package
        .try_get::<Option<serde_json::Value>, _>("postcodes")?
        .and_then(|postcodes| serde_json::from_value(postcodes).ok())
        .unwrap_or_default();
    let (key, digest) = links::mint(Kind::Firm).map_err(|_| Problem::internal())?;
    let (id, expires) = (Uuid::now_v7(), now + FIRM_LINK_LIFE);
    sqlx::query(
        "INSERT INTO firm_link (id, key_digest, firm, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(digest)
    .bind(firm)
    .bind(now)
    .bind(expires)
    .execute(&mut *conn)
    .await?;
    let auftraggeber = &state.directory.auftraggeber;
    let name = state
        .job_type_name_at(
            package.try_get("catalog_version")?,
            package.try_get("job_type")?,
        )
        .await?;
    let mut description = format!("{} {name}", explain::thousands(count));
    if !postcodes.is_empty() {
        description.push_str(", ");
        description.push_str(&mail::postcode_span(&postcodes));
    }
    let message = mail::workspace(&mail::Workspace {
        auftraggeber: &auftraggeber.name,
        sender: &auftraggeber.sender_name,
        to: &framework.email,
        package: &description,
        link: &format!("{}/f#{key}", state.config.public_url),
        until: berlin_day(expires),
    })?;
    mail::store(conn, now, &message, None, Some(id)).await?;
    Ok(expires)
}

/// Gives a firm that has just taken a package its workspace, unless it has one.
pub async fn link_on_take(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    firm: &str,
) -> ApiResult<()> {
    lock_firm(conn, firm).await?;
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM firm_link
                        WHERE firm = $1 AND ended_at IS NULL AND NOT development
                          AND expires_at > $2)",
    )
    .bind(firm)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    if !live {
        mint_link(conn, state, now, firm).await?;
    }
    Ok(())
}

/// Ends the links that are past their end, and the links of firms with nothing left
/// to see: no placed or submitted job, no money not yet paid (an accepted or settled
/// job off a paid statement, a sealed statement without a paid date), and neither a
/// job that ended nor a statement paid within the last 14 days.
pub async fn end_links(state: &AppState) -> ApiResult<u64> {
    let now = state.clock.now();
    let firms = sqlx::query(
        "UPDATE firm_link l SET ended_at = $1
         WHERE l.ended_at IS NULL
           AND (l.expires_at <= $1
                OR NOT (
                    EXISTS (SELECT 1 FROM job j WHERE j.firm = l.firm
                              AND (j.state IN ('placed', 'submitted')
                                   OR (j.state IN ('accepted', 'settled')
                                       AND NOT EXISTS (
                                           SELECT 1 FROM statement_line sl
                                           JOIN statement_payment p
                                             ON p.statement_id = sl.statement_id
                                           WHERE sl.job_id = j.id))
                                   OR j.ended_at > $2))
                    OR EXISTS (SELECT 1 FROM statement s
                               LEFT JOIN statement_payment p ON p.statement_id = s.id
                               WHERE s.firm = l.firm
                                 AND (p.statement_id IS NULL OR p.recorded_at > $2))))",
    )
    .bind(now)
    .bind(now - SHOWN_AFTER_END)
    .execute(&state.pool)
    .await?
    .rows_affected();
    let people = sqlx::query(
        "UPDATE monteur_link SET ended_at = $1 WHERE ended_at IS NULL AND expires_at <= $1",
    )
    .bind(now)
    .execute(&state.pool)
    .await?
    .rows_affected();
    Ok(firms + people)
}

/// Ends a firm's workspace link, makes a new one and writes its e-mail.
#[utoipa::path(
    post, path = "/api/v1/firms/{firm}/link", operation_id = "firm_link_send", tag = "firms",
    params(("firm" = String, Path, description = "The firm's id."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The link is made and its e-mail is in the outbox. `wrong-state` when the firm has no placed job.", body = api::FirmLinkSent),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_link_send(
    State(state): State<AppState>,
    _: Coordinator,
    Path(firm): Path<String>,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::FirmLinkSent>> {
    if state.firm(&firm).is_none() {
        return Err(Problem::not_found());
    }
    let mut tx = tx::begin(&state.pool).await?;
    lock_firm(&mut tx, &firm).await?;
    let placed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM job WHERE firm = $1 AND state = 'placed')",
    )
    .bind(&firm)
    .fetch_one(&mut *tx)
    .await?;
    if !placed {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::firm_without_jobs(),
        ));
    }
    let expires = mint_link(&mut tx, &state, state.clock.now(), &firm).await?;
    tx.commit().await?;
    tracing::info!(firm, "firm link sent");
    Ok(Json(api::FirmLinkSent {
        firm,
        expires_at: rfc3339(expires),
    }))
}

// ── The firm's jobs ──────────────────────────────────────────────────────────

/// The firm's jobs within its reach: the placed ones, and those that ended within
/// the last 14 days. `$3` to `$8` narrow, `$9` to `$12` are where the page before
/// ended.
const JOBS: &str = "
    SELECT j.id, j.reference, j.job_type, j.catalog_version, j.street, j.house_number, j.addition,
           j.postcode, j.town, j.location_label, j.customer_name, j.serial, j.document ->> 'install' AS install, j.not_before, j.due, j.state,
           j.failed_visits, j.returns, j.agreed_on, j.agreed_from, j.agreed_until, j.agreed_half, j.agreed_basis, j.agreed_revision,
           j.took_alternative, alt.day AS alt_day, alt.from_time AS alt_from, alt.until_time AS alt_until,
           alt.half AS alt_half, alt.places AS alt_places,
           (SELECT count(*) FROM job t WHERE t.alternative_id = alt.id AND t.took_alternative
                AND t.state <> 'cancelled' AND t.erased_at IS NULL) AS alt_taken,
           a.day AS assigned_day, m.person AS assigned_person,
           m.name AS assigned_name, (v.id IS NOT NULL) AS started, v.started_at AS visit_started,
           GREATEST(v.started_at, (SELECT MAX(p.created_at) FROM photo p WHERE p.visit_id = v.id))
               AS visit_contact,
           ob.rework_defects, ob.rework_note, ob.rework_at,
           dr.days AS request_days, dr.half_day AS request_half, dr.created_at AS request_at
    FROM job j
    LEFT JOIN alternative alt ON alt.id = j.alternative_id
    LEFT JOIN day_request dr ON dr.job_id = j.id AND j.state = 'placed'
    LEFT JOIN assignment a ON a.job_id = j.id
    LEFT JOIN monteur m ON m.id = a.monteur_id
    LEFT JOIN visit v ON v.job_id = j.id AND v.state = 'open'
    LEFT JOIN LATERAL (SELECT o.defects AS rework_defects, o.note AS rework_note,
                              o.created_at AS rework_at
                       FROM objection o WHERE o.job_id = j.id
                       ORDER BY o.created_at DESC, o.id DESC LIMIT 1) ob ON true
    WHERE j.firm = $1
      AND (j.state = 'placed'
           OR (j.state IN ('submitted', 'failed', 'accepted', 'settled') AND j.ended_at > $2))
      AND ($3::uuid IS NULL OR j.id = $3)
      AND ($4::text IS NULL OR j.postcode = $4)
      AND ($5::text IS NULL OR j.street = $5)
      AND ($6::text IS NULL OR $6 = CASE
              WHEN j.state IN ('submitted', 'accepted', 'settled') THEN 'done'
              WHEN j.state = 'failed' THEN 'failed'
              WHEN v.id IS NOT NULL THEN 'started'
              WHEN a.job_id IS NOT NULL THEN 'assigned'
              ELSE 'open' END)
      AND ($7::text IS NULL OR m.person = $7)
      AND ($8::date IS NULL OR a.day = $8)
      AND (NOT $14::boolean OR j.document ? 'site_ref')
      AND ($9::text IS NULL
           OR (COALESCE(j.postcode,''), COALESCE(j.street,''), lpad(substring(COALESCE(j.house_number,'') from '^[0-9]*'), 20, '0'),
               COALESCE(j.house_number,''), j.id)
            > ($9, $10, lpad(substring($11 from '^[0-9]*'), 20, '0'), $11, $12::uuid))
    ORDER BY COALESCE(j.postcode,''), COALESCE(j.street,''), lpad(substring(COALESCE(j.house_number,'') from '^[0-9]*'), 20, '0'),
             COALESCE(j.house_number,''), j.id
    LIMIT $13";

/// Which of the firm's jobs to read.
#[derive(Debug, Default)]
struct Narrow {
    site_only: bool,
    id: Option<Uuid>,
    postcode: Option<String>,
    street: Option<String>,
    state: Option<String>,
    person: Option<String>,
    day: Option<Date>,
    after: Option<(String, String, String, Uuid)>,
}

async fn jobs(
    state: &AppState,
    conn: &mut PgConnection,
    who: &FirmOffice,
    narrow: Narrow,
    limit: i64,
) -> ApiResult<Vec<api::FirmJob>> {
    let mut after = narrow.after;
    let mut snapshot = None;
    let mut out = Vec::new();
    let size = usize::try_from(limit).map_err(|_| Problem::internal())?;
    let firm = state.firm(&who.firm);
    while out.len() < size {
        let (postcode, street, house_number, id) = match after.take() {
            Some((postcode, street, house_number, id)) => {
                (Some(postcode), Some(street), Some(house_number), Some(id))
            }
            None => (None, None, None, None),
        };
        let rows = sqlx::query(JOBS)
            .bind(&who.firm)
            .bind(state.clock.now() - SHOWN_AFTER_END)
            .bind(narrow.id)
            .bind(&narrow.postcode)
            .bind(&narrow.street)
            .bind(&narrow.state)
            .bind(&narrow.person)
            .bind(narrow.day.map(sql_date))
            .bind(postcode)
            .bind(street)
            .bind(house_number)
            .bind(id)
            .bind(limit)
            .bind(narrow.site_only)
            .fetch_all(&mut *conn)
            .await?;

        let mut site_jobs = Vec::new();
        for row in &rows {
            if row
                .try_get::<Option<String>, _>("location_label")?
                .is_some()
            {
                site_jobs.push(row.try_get("id")?);
            }
        }
        let withheld =
            crate::site_authority::withheld(state, conn, &mut snapshot, &site_jobs, &who.firm)
                .await?;
        if narrow.id.is_some_and(|id| withheld.contains(&id)) {
            return Err(crate::site_authority::denied());
        }
        for row in &rows {
            let id: Uuid = row.try_get("id")?;
            if !withheld.contains(&id) {
                out.push(job(state, conn, firm, row).await?);
                if out.len() == size {
                    break;
                }
            }
        }
        if rows.len() < size || out.len() == size {
            break;
        }
        if let Some(last) = rows.last() {
            after = Some((
                last.try_get::<Option<String>, _>("postcode")?
                    .unwrap_or_default(),
                last.try_get::<Option<String>, _>("street")?
                    .unwrap_or_default(),
                last.try_get::<Option<String>, _>("house_number")?
                    .unwrap_or_default(),
                last.try_get("id")?,
            ));
        }
    }
    Ok(out)
}

async fn job(
    state: &AppState,
    conn: &mut PgConnection,
    firm: Option<&FirmFile>,
    row: &PgRow,
) -> ApiResult<api::FirmJob> {
    let job_type: String = row.try_get("job_type")?;
    let version: String = row.try_get("catalog_version")?;
    let (_, found) = job_type_at(state, &version, &job_type).await?;
    let job_state: String = row.try_get("state")?;
    let person: Option<String> = row.try_get("assigned_person")?;
    let day: Option<time::Date> = row.try_get("assigned_day")?;
    let assignment = match (person, day) {
        (Some(person), Some(day)) => Some(api::FirmAssignment {
            name: match firm.and_then(|firm| firm.person(&person)) {
                Some(known) => known.holder.name.clone(),
                None => row.try_get("assigned_name")?,
            },
            person,
            day: domain_day(day).iso(),
        }),
        _ => None,
    };
    let (code, word) = match job_state.as_str() {
        "submitted" | "accepted" | "settled" => (api::FirmJobState::Done, "done"),
        "failed" => (api::FirmJobState::Failed, "failed"),
        _ if row.try_get("started")? => (api::FirmJobState::Started, "started"),
        _ if assignment.is_some() => (api::FirmJobState::Assigned, "assigned"),
        _ => (api::FirmJobState::Open, "open"),
    };
    Ok(api::FirmJob {
        reference: row.try_get("reference")?,
        id: row.try_get("id")?,
        job_type_name: found.name.clone(),
        job_type,
        street: row.try_get("street")?,
        house_number: row.try_get("house_number")?,
        addition: row.try_get("addition")?,
        postcode: row.try_get("postcode")?,
        town: row.try_get("town")?,
        customer_name: row.try_get("customer_name")?,
        location_label: row.try_get("location_label")?,
        serial: row.try_get("serial")?,
        install: row.try_get("install")?,
        not_before: row.try_get("not_before")?,
        due: row.try_get("due")?,
        state: code,
        state_label: explain::firm_job_state(word).to_owned(),
        failed_visits: u32::try_from(row.try_get::<i16, _>("failed_visits")?).unwrap_or(0),
        attempts_allowed: u32::from(found.attempts),
        assignment,
        policy: policy_view(state, found.appointment.policy),
        agreed: agreed_of(row)?,
        alternative_places: places_of(row)?,
        day_request: crate::household::request_of(row)?,
        visit: open_visit(row)?,
        line: crate::statements::accepted_line(state, conn, row.try_get("id")?).await?,
        rework: crate::acceptance::rework_of_row(row)?,
    })
}

/// The open visit of a row with `visit_started` and `visit_contact`.
fn open_visit(row: &PgRow) -> ApiResult<Option<api::VisitUnderWay>> {
    let started: Option<OffsetDateTime> = row.try_get("visit_started")?;
    let contact: Option<OffsetDateTime> = row.try_get("visit_contact")?;
    Ok(started.map(|started| api::VisitUnderWay {
        started_at: rfc3339(started),
        last_contact: rfc3339(contact.unwrap_or(started)),
    }))
}

/// The appointment agreed with the customer or announced, from a row with `agreed_*`,
/// `took_alternative` and the Ersatztermin as `alt_*`.
pub fn agreed_of(row: &PgRow) -> ApiResult<Option<api::AgreedAppointment>> {
    let on: Option<time::Date> = row.try_get("agreed_on")?;
    let from: Option<time::Time> = row.try_get("agreed_from")?;
    let until: Option<time::Time> = row.try_get("agreed_until")?;
    let half: Option<String> = row.try_get("agreed_half")?;
    let basis: Option<String> = row.try_get("agreed_basis")?;
    let took: bool = row.try_get("took_alternative")?;
    let revision: Option<i32> = row.try_get("agreed_revision")?;
    // A taken Ersatztermin is the agreed day itself; none is offered any more.
    let alternative = if took { None } else { alternative_of(row)? };
    Ok(on.map(|on| api::AgreedAppointment {
        on: domain_day(on).iso(),
        from: from.map(clock_time),
        until: until.map(clock_time),
        half_day: half.as_deref().and_then(api::HalfDay::parse),
        basis: match basis.as_deref() {
            Some("notice") => api::AppointmentBasis::Notice,
            Some("client") => api::AppointmentBasis::Client,
            _ => api::AppointmentBasis::Agreed,
        },
        revision: revision.and_then(|revision| u32::try_from(revision).ok()),
        alternative,
    }))
}

/// The Ersatztermin of a row with `alt_day`, `alt_from`, `alt_until` and `alt_half`.
pub fn alternative_of(row: &PgRow) -> ApiResult<Option<api::AlternativeSlot>> {
    let day: Option<time::Date> = row.try_get("alt_day")?;
    let from: Option<time::Time> = row.try_get("alt_from")?;
    let until: Option<time::Time> = row.try_get("alt_until")?;
    let half: Option<String> = row.try_get("alt_half")?;
    Ok(day.map(|day| api::AlternativeSlot {
        on: domain_day(day).iso(),
        from: from.map(clock_time),
        until: until.map(clock_time),
        half_day: half.as_deref().and_then(api::HalfDay::parse),
    }))
}

/// The places of the Ersatztermin of a row with `alt_places` and `alt_taken`.
fn places_of(row: &PgRow) -> ApiResult<Option<api::AlternativePlaces>> {
    let places: Option<i16> = row.try_get("alt_places")?;
    let taken: Option<i64> = row.try_get("alt_taken")?;
    Ok(places.map(|places| api::AlternativePlaces {
        places: u32::try_from(places).unwrap_or(0),
        taken: u32::try_from(taken.unwrap_or(0)).unwrap_or(0),
    }))
}

/// A job type's policy as the API states it, with the first day an announcement made
/// today may name.
pub fn policy_view(state: &AppState, policy: Policy) -> api::AppointmentPolicy {
    api::AppointmentPolicy {
        policy: match policy {
            Policy::None => api::PolicyKind::None,
            Policy::Agreed { .. } => api::PolicyKind::Agreed,
            Policy::Notice { .. } => api::PolicyKind::Notice,
            Policy::Client { .. } => api::PolicyKind::Client,
        },
        window: policy.window(),
        lead_days: policy.lead_days(),
        earliest_announced: policy
            .lead_days()
            .and_then(|lead| appointment::earliest_announced(state.today(), lead))
            .map(Date::iso),
    }
}

/// A job's stored agreement: day, from, until, half day and basis.
type AgreedColumns = (
    Option<time::Date>,
    Option<time::Time>,
    Option<time::Time>,
    Option<String>,
    Option<String>,
);

/// `HH:MM`.
pub(crate) fn clock_time(time: time::Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

/// A wall-clock time `HH:MM`, 00:00 to 23:59.
fn parse_clock(text: &str) -> Option<time::Time> {
    let (hour, minute) = text.split_once(':')?;
    if hour.len() != 2 || minute.len() != 2 {
        return None;
    }
    time::Time::from_hms(hour.parse().ok()?, minute.parse().ok()?, 0).ok()
}

/// The part of the day agreed: a window in local wall-clock times, or a half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Window(time::Time, time::Time),
    Half(api::HalfDay),
}

/// The part of a day: a window with both times, the end after the start, or a half
/// day, or neither.
pub(crate) fn slot_of(
    from: Option<&str>,
    until: Option<&str>,
    half_day: Option<api::HalfDay>,
) -> Result<Option<Slot>, ()> {
    match (from, until, half_day) {
        (None, None, None) => Ok(None),
        (None, None, Some(half)) => Ok(Some(Slot::Half(half))),
        (Some(from), Some(until), None) => match (parse_clock(from), parse_clock(until)) {
            (Some(from), Some(until)) if from < until => Ok(Some(Slot::Window(from, until))),
            _ => Err(()),
        },
        _ => Err(()),
    }
}

fn count(row: &PgRow, column: &str) -> ApiResult<u32> {
    Ok(u32::try_from(row.try_get::<i64, _>(column)?).unwrap_or(u32::MAX))
}

fn unreadable() -> Problem {
    Problem::invalid(explain::unreadable_query())
}

/// Says whose workspace this is and how its jobs stand.
#[utoipa::path(
    get, path = "/api/v1/firm", operation_id = "firm_home", tag = "firm",
    responses(
        (status = 200, description = "The firm, the Auftraggeber, the link's end, the clock and the counts.", body = api::FirmHome),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_home(
    State(state): State<AppState>,
    who: FirmOffice,
) -> ApiResult<Json<api::FirmHome>> {
    let now = state.clock.now();
    let expires: OffsetDateTime =
        sqlx::query_scalar("SELECT expires_at FROM firm_link WHERE id = $1")
            .bind(who.link_id)
            .fetch_one(&state.pool)
            .await?;
    let counts = sqlx::query(
        "SELECT COUNT(*) FILTER (WHERE j.state = 'placed' AND a.job_id IS NULL) AS open,
                COUNT(*) FILTER (WHERE j.state = 'placed' AND a.job_id IS NOT NULL) AS assigned,
                COUNT(*) FILTER (WHERE j.state IN ('submitted', 'accepted', 'settled')) AS done,
                COUNT(*) FILTER (WHERE j.state = 'failed') AS failed
         FROM job j LEFT JOIN assignment a ON a.job_id = j.id
         WHERE j.firm = $1
           AND (j.state = 'placed' OR (j.state IN ('submitted', 'failed', 'accepted', 'settled') AND j.ended_at > $2))",
    )
    .bind(&who.firm)
    .bind(now - SHOWN_AFTER_END)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(api::FirmHome {
        firm: api::Named {
            name: state.firm_name(&who.firm),
            id: who.firm,
        },
        auftraggeber: api::NameOnly {
            name: state.directory.auftraggeber.name.clone(),
        },
        link_expires_at: rfc3339(expires),
        clock: api::Clock {
            now: rfc3339(now),
            simulated: state.clock.is_simulated(),
        },
        development: state.config.is_development(),
        counts: api::FirmCounts {
            open: count(&counts, "open")?,
            assigned: count(&counts, "assigned")?,
            done: count(&counts, "done")?,
            failed: count(&counts, "failed")?,
        },
    }))
}

/// Lists the streets of the firm's jobs.
#[utoipa::path(
    get, path = "/api/v1/firm/streets", operation_id = "firm_streets", tag = "firm",
    responses(
        (status = 200, description = "The streets with their counts, by postcode and street.", body = api::FirmStreetList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_streets(
    State(state): State<AppState>,
    who: FirmOffice,
) -> ApiResult<Json<api::FirmStreetList>> {
    let rows = sqlx::query(
        "SELECT j.postcode, j.street, MIN(j.town) AS town,
                COUNT(*) FILTER (WHERE j.state = 'placed' AND a.job_id IS NULL) AS open,
                COUNT(*) FILTER (WHERE j.state = 'placed' AND a.job_id IS NOT NULL) AS assigned,
                COUNT(*) FILTER (WHERE j.state IN ('submitted', 'accepted', 'settled')) AS done,
                COUNT(*) FILTER (WHERE j.state = 'failed') AS failed,
                COUNT(dr.job_id) FILTER (WHERE j.state = 'placed') AS wishes,
                MIN(j.due_day) FILTER (WHERE j.state = 'placed') AS earliest_due
         FROM job j LEFT JOIN assignment a ON a.job_id = j.id
              LEFT JOIN day_request dr ON dr.job_id = j.id
         WHERE j.firm = $1 AND j.street IS NOT NULL
           AND (j.state = 'placed' OR (j.state IN ('submitted', 'failed', 'accepted', 'settled') AND j.ended_at > $2))
         GROUP BY j.postcode, j.street ORDER BY j.postcode, j.street",
    )
    .bind(&who.firm)
    .bind(state.clock.now() - SHOWN_AFTER_END)
    .fetch_all(&state.pool)
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            Ok(api::FirmStreet {
                postcode: row.try_get("postcode")?,
                street: row.try_get("street")?,
                town: row.try_get("town")?,
                open: count(row, "open")?,
                assigned: count(row, "assigned")?,
                done: count(row, "done")?,
                failed: count(row, "failed")?,
                wishes: count(row, "wishes")?,
                earliest_due: row
                    .try_get::<Option<time::Date>, _>("earliest_due")?
                    .map(|day| domain_day(day).iso()),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(api::FirmStreetList { items }))
}

/// Lists the firm's jobs.
#[utoipa::path(
    get, path = "/api/v1/firm/jobs", operation_id = "firm_jobs", tag = "firm",
    params(api::FirmJobQuery),
    responses(
        (status = 200, description = "A page of jobs, by postcode, street and house number.", body = api::FirmJobList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_jobs(
    State(state): State<AppState>,
    who: FirmOffice,
    ApiQuery(query): ApiQuery<api::FirmJobQuery>,
) -> ApiResult<Json<api::FirmJobList>> {
    let limit = page_size(query.limit)?;
    let known = ["open", "assigned", "started", "done", "failed"];
    if query
        .state
        .as_deref()
        .is_some_and(|state| !known.contains(&state))
    {
        return Err(unreadable());
    }
    let day = match query.day.as_deref() {
        None => None,
        Some(day) => Some(Date::parse(day).map_err(|_| Problem::invalid(explain::not_a_day()))?),
    };
    let after = match query.cursor.as_deref() {
        None => None,
        Some(cursor) => {
            let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| unreadable())?;
            Some(serde_json::from_slice(&bytes).map_err(|_| unreadable())?)
        }
    };
    let narrow = Narrow {
        id: None,
        site_only: query.site_only.unwrap_or(false),
        postcode: query.postcode,
        street: query.street,
        state: query.state,
        person: query.person,
        day,
        after,
    };
    let mut conn = state.pool.acquire().await?;
    let mut items = jobs(&state, &mut conn, &who, narrow, limit + 1).await?;
    let size = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = items.len() > size;
    items.truncate(size);
    let next_cursor = match items.last().filter(|_| more) {
        Some(last) => {
            let place = (
                last.postcode.as_deref().unwrap_or_default(),
                last.street.as_deref().unwrap_or_default(),
                last.house_number.as_deref().unwrap_or_default(),
                last.id,
            );
            let bytes = serde_json::to_vec(&place).map_err(|_| Problem::internal())?;
            Some(URL_SAFE_NO_PAD.encode(bytes))
        }
        None => None,
    };
    Ok(Json(api::FirmJobList { items, next_cursor }))
}

/// Reads one of the firm's jobs with its visits.
#[utoipa::path(
    get, path = "/api/v1/firm/jobs/{id}", operation_id = "firm_job", tag = "firm",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The job. A job of another firm is `not-found`, as an unknown one is.", body = api::FirmJobDetail),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_job(
    State(state): State<AppState>,
    who: FirmOffice,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::FirmJobDetail>> {
    let narrow = Narrow {
        id: Some(id),
        ..Narrow::default()
    };
    let mut conn = state.pool.acquire().await?;
    let job = jobs(&state, &mut conn, &who, narrow, 1)
        .await?
        .pop()
        .ok_or_else(Problem::not_found)?;
    let mut visits = visits::views(&state, &mut conn, id).await?;
    // The customer's words in a dispute are the Auftraggeber's to read.
    for dispute in visits.iter_mut().filter_map(|visit| visit.dispute.as_mut()) {
        dispute.note = None;
    }
    let notices = crate::acceptance::notices(&state, &mut conn, id).await?;
    Ok(Json(api::FirmJobDetail {
        job,
        visits,
        notice: notices.last().cloned(),
        acceptance: crate::acceptance::acceptance(&mut conn, id).await?,
        objections: crate::acceptance::objections(&mut conn, id).await?,
        money: crate::statements::job_money_view(&state, &mut conn, id).await?,
    }))
}

// ── The firm's people ────────────────────────────────────────────────────────

/// The firm of a workspace and one of its people. A person outside the firm's entry
/// is as unknown as one that does not exist.
fn person_of<'a>(
    state: &'a AppState,
    who: &FirmOffice,
    person: &str,
) -> ApiResult<(&'a FirmFile, &'a Person)> {
    let firm = state.firm(&who.firm).ok_or_else(Problem::not_found)?;
    let person = firm.person(person).ok_or_else(Problem::not_found)?;
    Ok((firm, person))
}

/// The Monteur a person is, made if this is the first time the firm names them.
pub async fn monteur(
    conn: &mut PgConnection,
    firm: &str,
    person: &Person,
    now: OffsetDateTime,
) -> ApiResult<Uuid> {
    let id = sqlx::query_scalar(
        "INSERT INTO monteur (id, firm, person, name, created_at) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (firm, person) DO UPDATE SET name = EXCLUDED.name RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(firm)
    .bind(person.id.as_str())
    .bind(&person.holder.name)
    .bind(now)
    .fetch_one(conn)
    .await?;
    Ok(id)
}

/// Lists the firm's people with „Darf er?" and the state of their links.
#[utoipa::path(
    get, path = "/api/v1/firm/people", operation_id = "firm_people", tag = "firm",
    responses(
        (status = 200, description = "The people of the firm's data-directory entry, by name.", body = api::FirmPersonList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_people(
    State(state): State<AppState>,
    who: FirmOffice,
) -> ApiResult<Json<api::FirmPersonList>> {
    let firm = state.firm(&who.firm).ok_or_else(Problem::not_found)?;
    let (now, today) = (state.clock.now(), state.today());
    // A job type is decided under the catalogue version most of its placed jobs have.
    let types = sqlx::query(
        "SELECT DISTINCT ON (job_type) job_type, catalog_version FROM (
             SELECT job_type, catalog_version, COUNT(*) AS jobs FROM job
             WHERE firm = $1 AND state = 'placed' GROUP BY job_type, catalog_version) t
         ORDER BY job_type, jobs DESC, catalog_version",
    )
    .bind(&who.firm)
    .fetch_all(&state.pool)
    .await?;
    let mut job_types = Vec::with_capacity(types.len());
    for row in &types {
        let id: String = row.try_get("job_type")?;
        let version: String = row.try_get("catalog_version")?;
        let (catalog, found) = job_type_at(&state, &version, &id).await?;
        job_types.push((id, found.name, catalog));
    }
    let links = sqlx::query(
        "SELECT DISTINCT ON (m.person) m.person, l.created_at, l.expires_at, l.ended_at
         FROM monteur m JOIN monteur_link l ON l.monteur_id = m.id
         WHERE m.firm = $1 AND NOT l.development
         ORDER BY m.person, l.created_at DESC, l.id DESC",
    )
    .bind(&who.firm)
    .fetch_all(&state.pool)
    .await?;
    let mut items = Vec::with_capacity(firm.people.len());
    for person in &firm.people {
        let mut eligibility = Vec::with_capacity(job_types.len());
        for (id, name, catalog) in &job_types {
            let answer = eligibility_view(&decide(catalog, id, firm, Some(person), today)?)?;
            eligibility.push(api::PersonEligibility {
                job_type: id.clone(),
                job_type_name: name.clone(),
                eligible: answer.eligible,
                reasons: answer.reasons,
                from: answer.from,
            });
        }
        let mut link = api::PersonLink {
            state: api::PersonLinkState::None,
            expires_at: None,
            created_at: None,
        };
        for row in &links {
            if row.try_get::<String, _>("person")? != person.id.as_str() {
                continue;
            }
            let expires: OffsetDateTime = row.try_get("expires_at")?;
            let ended: Option<OffsetDateTime> = row.try_get("ended_at")?;
            link = api::PersonLink {
                state: match ended {
                    Some(ended) if ended < expires => api::PersonLinkState::Revoked,
                    None if now < expires => api::PersonLinkState::Active,
                    _ => api::PersonLinkState::Expired,
                },
                expires_at: Some(rfc3339(expires)),
                created_at: Some(rfc3339(row.try_get("created_at")?)),
            };
        }
        items.push(api::FirmPerson {
            person: person.id.as_str().to_owned(),
            name: person.holder.name.clone(),
            eligibility,
            link,
        });
    }
    items.sort_by(|a, b| (&a.name, &a.person).cmp(&(&b.name, &b.person)));
    Ok(Json(api::FirmPersonList { items }))
}

/// Makes a person's link to the field app and ends the one before it.
#[utoipa::path(
    post, path = "/api/v1/firm/people/{person}/link", operation_id = "firm_person_link_create", tag = "firm",
    params(("person" = String, Path, description = "The id of a person of the firm's data-directory entry.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The link with its key, shown this once. A person outside the firm's entry is `not-found`.", body = api::MonteurLink),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_person_link_create(
    State(state): State<AppState>,
    who: FirmOffice,
    Path(person): Path<String>,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::MonteurLink>> {
    let (_, person) = person_of(&state, &who, &person)?;
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    let monteur = monteur(&mut tx, &who.firm, person, now).await?;
    // The row of the Monteur is held from here on: two requests make one live link.
    sqlx::query(
        "UPDATE monteur_link SET ended_at = $2
         WHERE monteur_id = $1 AND ended_at IS NULL AND NOT development",
    )
    .bind(monteur)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let (key, digest) = links::mint(Kind::Monteur).map_err(|_| Problem::internal())?;
    let expires = now + MONTEUR_LINK_LIFE;
    sqlx::query(
        "INSERT INTO monteur_link (id, key_digest, monteur_id, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(digest)
    .bind(monteur)
    .bind(now)
    .bind(expires)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(firm = who.firm, monteur_id = %monteur, "monteur link made");
    Ok(Json(api::MonteurLink {
        person: person.id.as_str().to_owned(),
        name: person.holder.name.clone(),
        url: format!("{}/einsatz#{key}", state.config.public_url),
        expires_at: rfc3339(expires),
    }))
}

/// Ends a person's link and the visits he has begun.
#[utoipa::path(
    delete, path = "/api/v1/firm/people/{person}/link", operation_id = "firm_person_link_revoke", tag = "firm",
    params(("person" = String, Path, description = "The id of a person the firm's data-directory entry holds or once held.")),
    responses(
        (status = 204, description = "The link no longer opens Einsatz, and a visit the person had begun is ended as not begun: its job is open again. Ending it again changes nothing. A person the firm never named is `not-found`."),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_person_link_revoke(
    State(state): State<AppState>,
    who: FirmOffice,
    by: Command,
    Path(person): Path<String>,
) -> ApiResult<StatusCode> {
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    // The stored row, not the directory: a person the entry no longer holds is
    // exactly whose link must end.
    let monteur: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM monteur WHERE firm = $1 AND person = $2")
            .bind(&who.firm)
            .bind(&person)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(monteur) = monteur else {
        // In the entry and never given a link: there is nothing to end.
        person_of(&state, &who, &person)?;
        return Ok(StatusCode::NO_CONTENT);
    };
    sqlx::query(
        "UPDATE monteur_link SET ended_at = $2
         WHERE monteur_id = $1 AND ended_at IS NULL AND NOT development",
    )
    .bind(monteur)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // Nobody else could end what he began: the jobs, locked as every change of a
    // job locks them, then his open visits.
    let jobs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT j.id FROM job j
         WHERE j.id IN (SELECT v.job_id FROM visit v WHERE v.monteur_id = $1 AND v.state = 'open')
         ORDER BY j.id FOR UPDATE OF j",
    )
    .bind(monteur)
    .fetch_all(&mut *tx)
    .await?;
    let ended = visits::abandon_for_firm(&mut tx, now, &jobs, Some(monteur), "firm", &by).await?;
    tx.commit().await?;
    for visit in &ended {
        visits::drop_photos(&state, *visit, &[]).await;
    }
    tracing::info!(firm = who.firm, visits = ended.len(), "monteur link ended");
    Ok(StatusCode::NO_CONTENT)
}

// ── Who does what ────────────────────────────────────────────────────────────

/// The day a job's earliest moment falls on: the job states a day or an instant.
pub fn day_of(moment: &str) -> Option<Date> {
    let instant = || OffsetDateTime::parse(moment, &Rfc3339).ok().map(berlin_day);
    Date::parse(moment).ok().or_else(instant)
}

fn too_many() -> Problem {
    Problem::new(ProblemCode::Limit, explain::limit(Limit::AssignJobs))
}

/// Gives jobs to a person for a day: all of them or none.
#[utoipa::path(
    post, path = "/api/v1/firm/assignments", operation_id = "firm_assign", tag = "firm",
    request_body = api::AssignmentInput,
    responses(
        (status = 200, description = "The jobs are assigned. `not-eligible` when the person may not do one of the job types on that day or on the Ersatztermin; `invalid-input` with a fault per job (`/jobs/<index>`: `not-open`, `before-not-before`, `agreed-elsewhere`, `no-appointment`, `no-notice`, `window-required`), for the day (`/day`: `in-the-past`, `too-early` naming the first day an announcement made today may name), for the appointment (`/agreed`, `/announced`: `window`, `one-of`) or for the Ersatztermin (`/announced/alternative/day`: `invalid-date`, `too-early`, `same-day`; `/announced/alternative/places`: `range`); `limit` beyond 500 jobs.", body = api::AssignmentResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "one transaction: every job is judged before any is assigned"
)]
pub async fn firm_assign(
    State(state): State<AppState>,
    who: FirmOffice,
    by: Command,
    ApiJson(request): ApiJson<api::AssignmentInput>,
) -> ApiResult<Json<api::AssignmentResult>> {
    let (firm, person) = person_of(&state, &who, &request.person)?;
    let day = Date::parse(&request.day).map_err(|_| Problem::invalid(explain::not_a_day()))?;
    let (ids, street) = match (request.jobs, request.street) {
        (Some(jobs), None) => (Some(jobs), None),
        (None, Some(street)) => (None, Some(street)),
        _ => return Err(Problem::invalid(explain::assignment_one_of())),
    };
    if ids.as_ref().is_some_and(|ids| ids.len() > MAX_ASSIGN_JOBS) {
        return Err(too_many());
    }
    let today = state.today();
    let mut faults = Vec::new();
    if day < today {
        faults.push(Fault {
            field: "/day".to_owned(),
            code: "in-the-past".to_owned(),
            sentence: explain::assignment_in_the_past(),
        });
    }
    let stated = match stated_appointment(request.agreed.as_ref(), request.announced.as_ref()) {
        Ok(stated) => stated,
        Err(fault) => {
            faults.push(fault);
            None
        }
    };
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    // A street means its placed jobs that nobody has begun.
    let rows = sqlx::query(
        "SELECT j.id, j.reference, j.state, j.job_type, j.catalog_version, j.not_before, j.location_label,
                j.agreed_on, j.agreed_from, j.agreed_until, j.agreed_half, j.agreed_basis, j.alternative_id,
                EXISTS (SELECT 1 FROM visit v WHERE v.job_id = j.id AND v.state = 'open') AS started
         FROM job j
         WHERE j.firm = $1
           AND (($2::uuid[] IS NOT NULL AND j.id = ANY($2))
             OR ($2::uuid[] IS NULL AND j.postcode = $3 AND j.street = $4 AND j.state = 'placed'
                 AND NOT EXISTS (SELECT 1 FROM visit v WHERE v.job_id = j.id AND v.state = 'open')))
         ORDER BY j.id FOR UPDATE OF j",
    )
    .bind(&who.firm)
    .bind(&ids)
    .bind(street.as_ref().map(|street| &street.postcode))
    .bind(street.as_ref().map(|street| &street.street))
    .fetch_all(&mut *tx)
    .await?;
    let mut found: Vec<Uuid> = Vec::with_capacity(rows.len());
    for row in &rows {
        found.push(row.try_get("id")?);
    }
    // The faults name a job by its place in the request; a street has no places.
    let order = ids.unwrap_or_else(|| found.clone());
    let mut decided: Vec<(String, String)> = Vec::new();
    let mut policies: Vec<((String, String), Policy)> = Vec::new();
    let mut assigned: Vec<Uuid> = Vec::with_capacity(order.len());
    for (index, id) in order.iter().enumerate() {
        // A job of another firm is as unknown as one that does not exist.
        let at = found.iter().position(|found| found == id);
        let row = at
            .and_then(|at| rows.get(at))
            .ok_or_else(Problem::not_found)?;
        if assigned.contains(id) {
            continue;
        }
        if row
            .try_get::<Option<String>, _>("location_label")?
            .is_some()
        {
            crate::site_authority::check(&state, &mut tx, *id, &who.firm).await?;
        }
        assigned.push(*id);
        let mut fault = |field: String, code: &str, sentence: String| {
            faults.push(Fault {
                field,
                code: code.to_owned(),
                sentence,
            });
        };
        let place = format!("/jobs/{index}");
        if row.try_get::<String, _>("state")? != "placed" || row.try_get("started")? {
            fault(place, "not-open", explain::assignment_not_open());
            continue;
        }
        let agreed_on: Option<time::Date> = row.try_get("agreed_on")?;
        if let Some(agreed_on) = agreed_on
            .map(domain_day)
            .filter(|agreed_on| stated.is_none() && *agreed_on != day)
        {
            fault(
                place.clone(),
                "agreed-elsewhere",
                explain::assignment_agreed_elsewhere(
                    agreed_on,
                    row.try_get::<Option<String>, _>("agreed_basis")?.as_deref() == Some("client"),
                ),
            );
        }
        let not_before: Option<String> = row.try_get("not_before")?;
        if let Some(first) = not_before
            .as_deref()
            .and_then(day_of)
            .filter(|first| day < *first)
        {
            fault(
                place.clone(),
                "before-not-before",
                explain::assignment_before(first),
            );
        }
        let kind: (String, String) = (row.try_get("job_type")?, row.try_get("catalog_version")?);
        let policy = if let Some((_, policy)) = policies.iter().find(|(known, _)| *known == kind) {
            *policy
        } else {
            let (_, job_type) = job_type_at(&state, &kind.1, &kind.0).await?;
            policies.push((kind.clone(), job_type.appointment.policy));
            job_type.appointment.policy
        };
        for unfit in stated
            .as_ref()
            .map_or_else(Vec::new, |stated| stated.unfit(policy, today, day))
        {
            // A policy's refusal is the job's; a refusal of the day is the request's.
            let field = match unfit {
                Unfit::TooEarly { .. } => "/day".to_owned(),
                Unfit::AlternativeTooEarly { .. } | Unfit::AlternativeSameDay => {
                    "/announced/alternative/day".to_owned()
                }
                Unfit::NoAppointment
                | Unfit::NoNotice
                | Unfit::WindowRequired
                | Unfit::ClientOwned
                | Unfit::NotClientOwned
                | Unfit::Past => place.clone(),
            };
            fault(field, unfit.code(), unfit.sentence());
        }
        if decided.contains(&kind) {
            continue;
        }
        let (catalog, job_type) = job_type_at(&state, &kind.1, &kind.0).await?;
        // The person serves the Ersatztermin too: both days must be theirs.
        let days = std::iter::once(day).chain(stated.as_ref().and_then(Stated::alternative_day));
        for on in days {
            let answer = decide(&catalog, &kind.0, firm, Some(person), on)?;
            if !answer.eligible {
                let detail = explain::person_not_eligible(&person.holder.name, &job_type.name, on);
                return Err(not_eligible(detail, &answer));
            }
        }
        decided.push(kind);
    }
    if let Some(Stated::Announced { places, .. }) = &stated
        && (*places == 0 || usize::from(*places) > assigned.len().max(1))
    {
        faults.push(Fault {
            field: "/announced/alternative/places".to_owned(),
            code: "range".to_owned(),
            sentence: explain::alternative_places(assigned.len()),
        });
    }
    if !faults.is_empty() {
        // The same refusal of the day comes once, however many jobs share it.
        let mut seen: Vec<(String, String)> = Vec::new();
        faults.retain(|fault| {
            let key = (fault.field.clone(), fault.code.clone());
            let fresh = !seen.contains(&key);
            seen.push(key);
            fresh
        });
        return Err(Problem::invalid(explain::assignment_refused()).faults(faults));
    }
    let monteur = monteur(&mut tx, &who.firm, person, now).await?;
    sqlx::query(
        "INSERT INTO assignment (job_id, monteur_id, day, assigned_at)
         SELECT job_id, $2, $3, $4 FROM unnest($1::uuid[]) AS job_id
         ON CONFLICT (job_id) DO UPDATE
         SET monteur_id = EXCLUDED.monteur_id, day = EXCLUDED.day, assigned_at = EXCLUDED.assigned_at",
    )
    .bind(&assigned)
    .bind(monteur)
    .bind(sql_date(day))
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if let Some(stated) = stated {
        agree(
            &state, &mut tx, &who, &by, &rows, &assigned, day, stated, now,
        )
        .await?;
    }
    tx.commit().await?;
    tracing::info!(firm = who.firm, jobs = assigned.len(), "jobs assigned");
    Ok(Json(api::AssignmentResult {
        person: person.id.as_str().to_owned(),
        name: person.holder.name.clone(),
        day: day.iso(),
        assigned: u32::try_from(assigned.len()).unwrap_or(u32::MAX),
    }))
}

/// What an assignment states about the appointment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    /// Agreed with the household: the part of the day, or none for the whole day.
    Agreed(Option<Slot>),
    /// Announced in writing, with an Ersatztermin and its places.
    Announced {
        slot: Option<Slot>,
        alternative: Date,
        alternative_slot: Option<Slot>,
        places: u16,
    },
}

impl Stated {
    fn alternative_day(&self) -> Option<Date> {
        match self {
            Self::Agreed(_) => None,
            Self::Announced { alternative, .. } => Some(*alternative),
        }
    }

    fn unfit(&self, policy: Policy, today: Date, day: Date) -> Vec<Unfit> {
        match self {
            Self::Agreed(slot) => appointment::check_agreement(policy, precision(*slot))
                .err()
                .into_iter()
                .collect(),
            Self::Announced {
                slot, alternative, ..
            } => {
                appointment::check_announcement(policy, precision(*slot), today, day, *alternative)
            }
        }
    }

    const fn basis(&self) -> &'static str {
        match self {
            Self::Agreed(_) => "agreed",
            Self::Announced { .. } => "notice",
        }
    }
}

pub(crate) fn precision(slot: Option<Slot>) -> Precision {
    match slot {
        None => Precision::Day,
        Some(Slot::Half(_)) => Precision::Half,
        Some(Slot::Window(..)) => Precision::Window,
    }
}

/// The appointment an assignment states, if any; a fault for a slot that cannot be
/// read or for both an agreement and an announcement.
fn stated_appointment(
    agreed: Option<&api::AgreedInput>,
    announced: Option<&api::AnnouncedInput>,
) -> Result<Option<Stated>, Fault> {
    let window_fault = |field: &str| Fault {
        field: field.to_owned(),
        code: "window".to_owned(),
        sentence: explain::agreed_window(),
    };
    match (agreed, announced) {
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(Fault {
            field: "/announced".to_owned(),
            code: "one-of".to_owned(),
            sentence: explain::agreed_or_announced(),
        }),
        (Some(input), None) => {
            let slot = slot_of(
                input.from.as_deref(),
                input.until.as_deref(),
                input.half_day,
            )
            .map_err(|()| window_fault("/agreed"))?;
            Ok(Some(Stated::Agreed(slot)))
        }
        (None, Some(input)) => {
            let slot = slot_of(
                input.from.as_deref(),
                input.until.as_deref(),
                input.half_day,
            )
            .map_err(|()| window_fault("/announced"))?;
            let other = &input.alternative;
            let alternative = Date::parse(&other.day).map_err(|_| Fault {
                field: "/announced/alternative/day".to_owned(),
                code: "invalid-date".to_owned(),
                sentence: explain::not_a_day(),
            })?;
            let alternative_slot = slot_of(
                other.from.as_deref(),
                other.until.as_deref(),
                other.half_day,
            )
            .map_err(|()| window_fault("/announced/alternative"))?;
            Ok(Some(Stated::Announced {
                slot,
                alternative,
                alternative_slot,
                places: other.places,
            }))
        }
    }
}

/// Records the day, its part and its basis for each assigned job whose appointment
/// changes, and tells the Auftraggeber: one `visit.scheduled` each. An announcement
/// writes one Ersatztermin for all its jobs. The household's open wish is closed.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the parts of the one transaction of an assignment"
)]
async fn agree(
    state: &AppState,
    tx: &mut PgConnection,
    who: &FirmOffice,
    by: &Command,
    rows: &[PgRow],
    assigned: &[Uuid],
    day: Date,
    stated: Stated,
    now: OffsetDateTime,
) -> ApiResult<()> {
    // The firm stated what it agreed with the household: any wish it answered is closed.
    sqlx::query("DELETE FROM day_request WHERE job_id = ANY($1)")
        .bind(assigned)
        .execute(&mut *tx)
        .await?;
    let firm_name = state.firm_name(&who.firm);
    let (window, alternative) = match stated {
        Stated::Agreed(slot) => (slot, None),
        Stated::Announced {
            slot,
            alternative,
            alternative_slot,
            places,
        } => {
            let id = Uuid::now_v7();
            let (from, until, half) = slot_columns(alternative_slot);
            sqlx::query(
                "INSERT INTO alternative (id, firm, day, from_time, until_time, half, places, created_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(id)
            .bind(&who.firm)
            .bind(sql_date(alternative))
            .bind(from)
            .bind(until)
            .bind(half)
            .bind(i16::try_from(places).unwrap_or(i16::MAX))
            .bind(now)
            .execute(&mut *tx)
            .await?;
            (slot, Some((id, alternative, alternative_slot)))
        }
    };
    let (from, until, half) = slot_columns(window);
    let basis = stated.basis();
    let mut events = Vec::new();
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let before: AgreedColumns = (
            row.try_get("agreed_on")?,
            row.try_get("agreed_from")?,
            row.try_get("agreed_until")?,
            row.try_get("agreed_half")?,
            row.try_get("agreed_basis")?,
        );
        let after = (
            Some(sql_date(day)),
            from,
            until,
            half.map(str::to_owned),
            Some(basis.to_owned()),
        );
        // An announcement is a new notice each time; an unchanged agreement is none.
        if !assigned.contains(&id) || (alternative.is_none() && before == after) {
            continue;
        }
        sqlx::query(
            "UPDATE job SET agreed_on = $2, agreed_from = $3, agreed_until = $4, agreed_half = $7,
                            agreed_at = $5, agreed_by = $6, agreed_basis = $8, alternative_id = $9,
                            took_alternative = false
             WHERE id = $1",
        )
        .bind(id)
        .bind(sql_date(day))
        .bind(from)
        .bind(until)
        .bind(now)
        .bind(who.link_id.to_string())
        .bind(half)
        .bind(basis)
        .bind(alternative.map(|(id, ..)| id))
        .execute(&mut *tx)
        .await?;
        let offered = alternative.map(|(_, on, slot)| slot_view(on, slot));
        let detail = json!({
            "on": day.iso(),
            "from": from.map(clock_time),
            "until": until.map(clock_time),
            "half_day": half,
            "basis": basis,
            "alternative": offered,
            "credential": who.link_id,
        });
        crate::visits::history(
            tx,
            id,
            now,
            JobState::Placed,
            if alternative.is_some() {
                HistoryCause::Announced
            } else {
                HistoryCause::Agreed
            },
            &detail,
            by,
        )
        .await?;
        let reference: String = row.try_get("reference")?;
        let data = Appointment {
            reference: &reference,
            id: id.to_string(),
            status: Status::Confirmed,
            on: day,
            slot: window.map(appointment_slot),
            performer: Some(&firm_name),
            reason: None,
            responsible: None,
            extension: crate::appointment::scheduled_extension(
                id,
                Some(&who.firm),
                basis,
                offered.as_ref(),
                None,
            ),
        }
        .document();
        events.push(NewEvent {
            job_id: Some(id),
            kind: kinds::VISIT_SCHEDULED,
            subject: reference,
            data,
        });
    }
    events::append(tx, &state.source(), now, by, &events).await?;
    Ok(())
}

/// A slot as the `from_time`, `until_time` and `half` columns store it.
pub(crate) fn slot_columns(
    slot: Option<Slot>,
) -> (Option<time::Time>, Option<time::Time>, Option<&'static str>) {
    match slot {
        Some(Slot::Window(from, until)) => (Some(from), Some(until), None),
        Some(Slot::Half(half)) => (None, None, Some(half.as_str())),
        None => (None, None, None),
    }
}

/// A day and its part as the API and the event's extension state them.
fn slot_view(on: Date, slot: Option<Slot>) -> api::AlternativeSlot {
    let (from, until, half) = slot_columns(slot);
    api::AlternativeSlot {
        on: on.iso(),
        from: from.map(clock_time),
        until: until.map(clock_time),
        half_day: half.and_then(api::HalfDay::parse),
    }
}

/// A slot as `appointment@1` states it.
pub(crate) fn appointment_slot(slot: Slot) -> AppointmentSlot {
    match slot {
        Slot::Window(from, until) => AppointmentSlot::Window(clock_time(from), clock_time(until)),
        Slot::Half(half) => AppointmentSlot::Half(half.as_str()),
    }
}

/// Takes jobs back from whoever they are assigned to, and ends a visit begun for one.
#[utoipa::path(
    post, path = "/api/v1/firm/assignments/remove", operation_id = "firm_unassign", tag = "firm",
    request_body = api::UnassignRequest,
    responses(
        (status = 200, description = "The assignments are removed. A visit that was begun for one of the jobs is ended as not begun and counts as no attempt; `abandoned` says how many.", body = api::UnassignResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_unassign(
    State(state): State<AppState>,
    who: FirmOffice,
    by: Command,
    ApiJson(request): ApiJson<api::UnassignRequest>,
) -> ApiResult<Json<api::UnassignResult>> {
    if request.jobs.len() > MAX_ASSIGN_JOBS {
        return Err(too_many());
    }
    let mut tx = tx::begin(&state.pool).await?;
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT j.id FROM job j WHERE j.firm = $1 AND j.id = ANY($2) ORDER BY j.id FOR UPDATE OF j",
    )
    .bind(&who.firm)
    .bind(&request.jobs)
    .fetch_all(&mut *tx)
    .await?;
    if request.jobs.iter().any(|id| !found.contains(id)) {
        return Err(Problem::not_found());
    }
    // The office can always free a job: a visit whose Monteur cannot end it would
    // hold the job for good.
    let ended =
        visits::abandon_for_firm(&mut tx, state.clock.now(), &found, None, "firm", &by).await?;
    let removed = sqlx::query("DELETE FROM assignment WHERE job_id = ANY($1)")
        .bind(&found)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    for visit in &ended {
        visits::drop_photos(&state, *visit, &[]).await;
    }
    Ok(Json(api::UnassignResult {
        removed: u32::try_from(removed).unwrap_or(u32::MAX),
        abandoned: u32::try_from(ended.len()).unwrap_or(u32::MAX),
    }))
}
