//! The offer link: a key that is the capability to read one package's offer and to
//! answer it. Reading never changes anything.

use axum::Json;
use axum::extract::{Path, State};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fieldlink_core::package::DeclineReason;
use fieldlink_core::{HistoryCause, JobState, explain};
use fieldlink_service::auth::{Actor, digest, hex};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::tx;
use fieldlink_service::{Problem, ProblemCode};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::api::{self, ApiJson};
use crate::jobs::{Change, Moving, decline_label, lock_jobs, move_jobs};
use crate::kinds;
use crate::packages;
use crate::state::{ApiResult, AppState, rfc3339, sql_date};

/// The bytes of a key: 256 bits from the operating system.
const KEY_BYTES: usize = 32;
/// The characters of a key: its bytes as base64url without padding.
const KEY_CHARS: usize = 43;

/// A new key. Only its digest is ever stored.
pub fn new_key() -> ApiResult<String> {
    let mut bytes = [0_u8; KEY_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| Problem::internal())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The digest a key is stored and found by.
pub fn key_digest(key: &str) -> String {
    hex(&digest(key))
}

fn well_formed(key: &str) -> bool {
    key.len() == KEY_CHARS
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// How long after a package's last due day its link still shows the jobs. The work is
/// done by then, and a link in an old e-mail should not open names and addresses.
const JOBS_SHOWN: Duration = Duration::days(14);

fn unknown() -> Problem {
    Problem::new(ProblemCode::NotFound, explain::offer_unknown())
}

/// The package a key leads to. A key that is malformed, was never issued or belongs
/// to a package that was called off again all lead nowhere.
async fn find(conn: &mut PgConnection, key: &str, lock: bool) -> ApiResult<PgRow> {
    let row = if !well_formed(key) {
        None
    } else if lock {
        sqlx::query(
            "SELECT p.id, p.firm, p.job_type, p.catalog_version, p.count, p.summary, p.state, p.answer_due,
                    p.answered_at, p.reason, p.note, p.last_due
             FROM offer_link l JOIN package p ON p.id = l.package_id
             WHERE l.key_digest = $1 FOR UPDATE OF p",
        )
        .bind(key_digest(key))
        .fetch_optional(conn)
        .await?
    } else {
        sqlx::query(
            "SELECT p.id, p.firm, p.job_type, p.catalog_version, p.count, p.summary, p.state, p.answer_due,
                    p.answered_at, p.reason, p.note, p.last_due
             FROM offer_link l JOIN package p ON p.id = l.package_id
             WHERE l.key_digest = $1",
        )
        .bind(key_digest(key))
        .fetch_optional(conn)
        .await?
    };
    row.ok_or_else(unknown)
}

/// The offer as its link shows it: the summary before the package is taken, and the
/// jobs with addresses and names only afterwards, for as long as [`JOBS_SHOWN`].
async fn offer(state: &AppState, conn: &mut PgConnection, row: &PgRow) -> ApiResult<api::Offer> {
    let id: Uuid = row.try_get("id")?;
    let package_state: String = row.try_get("state")?;
    let job_type: String = row.try_get("job_type")?;
    let count = usize::try_from(row.try_get::<i32, _>("count")?).unwrap_or(0);
    let answer_due: Option<OffsetDateTime> = row.try_get("answer_due")?;
    let reason: Option<String> = row.try_get("reason")?;
    let last_due: time::Date = row.try_get("last_due")?;
    let shown = sql_date(state.today()) <= last_due.saturating_add(JOBS_SHOWN);
    let jobs = if package_state == "taken" && shown {
        let rows = sqlx::query(
            "SELECT id, reference, street, house_number, addition, postcode, town, location_label, customer_name, serial, due
             FROM job WHERE package_id = $1 AND state = 'placed'
             ORDER BY postcode, street, house_number, id",
        )
        .bind(id)
        .fetch_all(&mut *conn)
        .await?;
        let mut site_jobs = Vec::new();
        for job in &rows {
            if job
                .try_get::<Option<String>, _>("location_label")?
                .is_some()
            {
                site_jobs.push(job.try_get("id")?);
            }
        }
        let withheld = crate::site_authority::withheld(
            state,
            conn,
            &mut None,
            &site_jobs,
            row.try_get("firm")?,
        )
        .await?;
        let mut visible = Vec::new();
        for job in &rows {
            if withheld.contains(&job.try_get::<Uuid, _>("id")?) {
                continue;
            }
            visible.push(api::OfferJob {
                reference: job.try_get("reference")?,
                street: job.try_get("street")?,
                house_number: job.try_get("house_number")?,
                addition: job.try_get("addition")?,
                postcode: job.try_get("postcode")?,
                town: job.try_get("town")?,
                customer_name: job.try_get("customer_name")?,
                location_label: job.try_get("location_label")?,
                serial: job.try_get("serial")?,
                due: job.try_get("due")?,
            });
        }
        Some(visible)
    } else {
        None
    };
    Ok(api::Offer {
        state: package_state,
        auftraggeber: api::OfferAuftraggeber {
            name: state.directory.auftraggeber.name.clone(),
        },
        package: packages::public(
            state
                .job_type_name_at(row.try_get("catalog_version")?, &job_type)
                .await?,
            count,
            row.try_get("summary")?,
        )?,
        answer_due: answer_due.map(rfc3339).unwrap_or_default(),
        answered_at: row
            .try_get::<Option<OffsetDateTime>, _>("answered_at")?
            .map(rfc3339),
        reason: reason.map(|code| api::Reason {
            label: decline_label(&code, answer_due),
            code,
        }),
        note: row.try_get("note")?,
        jobs,
    })
}

/// An answer must come from the offer's own page: the browser says so, or the
/// origin is the service's public address. A link in a mail or on another site
/// cannot make it. Checked before the body is read and before the key is looked at.
#[derive(Debug, Clone, Copy)]
pub struct SameOrigin;

impl axum::extract::FromRequestParts<AppState> for SameOrigin {
    type Rejection = Problem;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> ApiResult<Self> {
        let value = |name: &str| {
            parts
                .headers
                .get(name)
                .and_then(|value| value.to_str().ok())
        };
        let allowed = match (value("sec-fetch-site"), value("origin")) {
            (Some(site), _) => site == "same-origin",
            (None, Some(origin)) => origin == state.config.public_url,
            (None, None) => false,
        };
        if allowed {
            Ok(Self)
        } else {
            Err(Problem::new(
                ProblemCode::Forbidden,
                explain::offer_foreign_origin(),
            ))
        }
    }
}

/// The package behind a key, locked, if it can still be answered.
async fn answerable(
    state: &AppState,
    conn: &mut PgConnection,
    key: &str,
) -> ApiResult<(Uuid, String, i32)> {
    let row = find(conn, key, true).await?;
    let offered = row.try_get::<String, _>("state")? == "offered";
    let answer_due: Option<OffsetDateTime> = row.try_get("answer_due")?;
    // The deadline holds even before the pass has run.
    if !offered || answer_due.is_none_or(|due| state.clock.now() >= due) {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::offer_answered(),
        ));
    }
    Ok((
        row.try_get("id")?,
        row.try_get("firm")?,
        row.try_get("count")?,
    ))
}

/// Shows an offer. Reading it any number of times, by any program, changes nothing.
#[utoipa::path(
    get, path = "/api/v1/offers/{key}", operation_id = "offer_read", tag = "offers",
    params(("key" = String, Path, description = "The key of the link in the offer e-mail.")),
    responses(
        (status = 200, description = "The offer. `jobs` is present only once the Paket is taken, and no longer than 14 days after its last due day.", body = api::Offer),
        (status = 404, description = "The same answer for every key that leads nowhere.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn read(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<api::Offer>> {
    let mut conn = state.pool.acquire().await?;
    let row = find(&mut conn, &key, false).await?;
    Ok(Json(offer(&state, &mut conn, &row).await?))
}

/// Takes the package: its jobs are placed with the firm.
#[utoipa::path(
    post, path = "/api/v1/offers/{key}/take", operation_id = "offer_take", tag = "offers",
    params(("key" = String, Path, description = "The key of the link in the offer e-mail.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The offer, now taken, with its jobs.", body = api::Offer),
        (status = 403, description = "The request did not come from the offer's page: it needs `Sec-Fetch-Site: same-origin` or an `Origin` equal to the service's public address.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn take(
    State(state): State<AppState>,
    Path(key): Path<String>,
    _origin: SameOrigin,
    _body: ApiJson<api::Empty>,
) -> ApiResult<Json<api::Offer>> {
    let mut tx = tx::begin(&state.pool).await?;
    let (id, firm, count) = answerable(&state, &mut tx, &key).await?;
    let by = offer_command(&firm);
    crate::site_authority::check_package(&state, &mut tx, id, &firm).await?;
    let now = state.clock.now();
    sqlx::query("UPDATE package SET state = 'taken', answered_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let moved = lock_jobs(&mut tx, id, &[JobState::Offered]).await?;
    let firm_name = state.firm_name(&firm);
    let event = |job: &Moving| NewEvent {
        job_id: Some(job.id),
        kind: kinds::JOB_PLACED,
        subject: job.reference.clone(),
        data: json!({ "job_id": job.id, "firm": firm, "firm_name": firm_name, "package_id": id }),
    };
    let detail = json!({ "package_id": id });
    move_jobs(
        &mut tx,
        &state,
        now,
        &moved,
        &Change {
            to: JobState::Placed,
            cause: HistoryCause::Taken,
            detail: &detail,
            by: &by,
        },
        Some(&event),
    )
    .await?;
    let taken = NewEvent {
        job_id: None,
        kind: kinds::PACKAGE_TAKEN,
        subject: id.to_string(),
        data: json!({ "package_id": id, "firm": firm, "count": count }),
    };
    events::append(&mut tx, &state.source(), now, &by, &[taken]).await?;
    crate::firm::link_on_take(&mut tx, &state, now, &firm).await?;
    let row = find(&mut tx, &key, false).await?;
    let answer = offer(&state, &mut tx, &row).await?;
    tx.commit().await?;
    tracing::info!(package_id = %id, "package taken");
    Ok(Json(answer))
}

/// Says that the firm cannot take the package, with a reason from the fixed list.
#[utoipa::path(
    post, path = "/api/v1/offers/{key}/decline", operation_id = "offer_decline", tag = "offers",
    params(("key" = String, Path, description = "The key of the link in the offer e-mail.")),
    request_body = api::DeclineRequest,
    responses(
        (status = 200, description = "The offer, now unplaced, with the reason.", body = api::Offer),
        (status = 403, description = "The request did not come from the offer's page.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn decline(
    State(state): State<AppState>,
    Path(key): Path<String>,
    _origin: SameOrigin,
    ApiJson(request): ApiJson<api::DeclineRequest>,
) -> ApiResult<Json<api::Offer>> {
    let fault = |field: &str, code: &str, sentence: String| {
        Problem::invalid(sentence.clone()).faults(vec![fieldlink_service::Fault {
            field: field.to_owned(),
            code: code.to_owned(),
            sentence,
        }])
    };
    let reason = DeclineReason::parse(&request.reason).ok_or_else(|| {
        fault(
            "/reason",
            "unknown-reason",
            explain::decline_reason_unknown(),
        )
    })?;
    let note = request
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    if reason.needs_note() && note.is_none() {
        return Err(fault("/note", "missing", explain::decline_note_needed()));
    }
    if note.is_some_and(|note| note.chars().count() > 500 || note.chars().any(char::is_control)) {
        return Err(fault(
            "/note",
            "invalid-text",
            explain::decline_note_invalid(),
        ));
    }
    let mut tx = tx::begin(&state.pool).await?;
    let (id, firm, _) = answerable(&state, &mut tx, &key).await?;
    let reason = api::Reason {
        code: reason.as_str().to_owned(),
        label: reason.label().to_owned(),
    };
    let now = state.clock.now();
    packages::unplace(
        &mut tx,
        &state,
        now,
        id,
        &reason,
        note,
        HistoryCause::Declined,
        &offer_command(&firm),
    )
    .await?;
    let row = find(&mut tx, &key, false).await?;
    let answer = offer(&state, &mut tx, &row).await?;
    tx.commit().await?;
    tracing::info!(package_id = %id, reason = reason.code, "package declined");
    Ok(Json(answer))
}

/// The firm answering on its offer page: the key stands for the firm.
fn offer_command(firm: &str) -> Command {
    Command::new(Actor::Firm {
        firm: firm.to_owned(),
        credential: "offer".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_256_random_bits_in_43_characters() {
        let (a, b) = (new_key().unwrap(), new_key().unwrap());
        assert_ne!(a, b);
        assert!(well_formed(&a) && well_formed(&b));
        assert_eq!(URL_SAFE_NO_PAD.decode(&a).unwrap().len(), 32);
        assert_eq!(key_digest(&a).len(), 64);
        assert_ne!(key_digest(&a), a);
        for bad in [
            "",
            "abc",
            &a[..42],
            &format!("{a}x"),
            &a.replace(|_: char| true, "/"),
        ] {
            assert!(!well_formed(bad), "{bad}");
        }
    }
}
