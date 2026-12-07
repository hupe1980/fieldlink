//! A customer's dispute of a failed visit, and its resolution. Both are insert-only
//! rows of `visit_dispute`; the latest decides. Settlement owes nothing for a visit
//! while its dispute is open and then follows the resolved party (`settled_party`).

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use fieldlink_core::{HistoryCause, JobState, Party};
use fieldlink_service::auth::CoordinatorOrSystem;
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, tx};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson};
use crate::kinds;
use crate::state::{ApiResult, AppState, rfc3339};

/// The longest note to a dispute, in characters.
pub const MAX_NOTE_CHARS: usize = 500;

const NOT_FAILED: &str = "Widersprechen geht nur gegen einen erfolglosen Besuch.";
const ON_STATEMENT: &str = "Der Besuch steht schon auf einer Abrechnung. \
                            Bitte der Zeile der Abrechnung widersprechen.";
const NONE_OPEN: &str = "Zu diesem Besuch ist kein Widerspruch offen.";
const NOTE_INVALID: &str = "Die Notiz hat 1 bis 500 Zeichen und keine Steuerzeichen.";
const NOTE_ERASED: &str = "Die Daten des Haushalts sind gelöscht: \
                           Ein Widerspruch geht nur noch ohne Notiz.";

/// Records that the customer disputes a failed visit; an open dispute is answered as it is.
#[utoipa::path(
    post, path = "/api/v1/visits/{id}/dispute", operation_id = "visit_dispute", tag = "visits",
    params(("id" = Uuid, Path, description = "The failed visit.")),
    request_body = api::DisputeInput,
    responses(
        (status = 201, description = "The dispute, opened. `visit.failed` goes out again with `disputed: true`; the visit owes nothing until it is resolved.", body = api::VisitDispute),
        (status = 200, description = "The dispute that was open already.", body = api::VisitDispute),
        (status = "default", description = "A refusal: `wrong-state` for a visit that did not fail or is on a statement (fault `on-statement`); `invalid-input` for a note too long or on an erased job.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn dispute(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::DisputeInput>,
) -> ApiResult<(StatusCode, Json<api::VisitDispute>)> {
    let note = match request.note.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(note)
            if note.chars().count() <= MAX_NOTE_CHARS && !note.chars().any(char::is_control) =>
        {
            Some(note.to_owned())
        }
        Some(_) => return Err(note_fault("note-invalid", NOTE_INVALID)),
    };
    let mut tx = tx::begin(&state.pool).await?;
    let visit = lock(&mut tx, id).await?;
    if let Some(open) = view(&mut tx, id).await?.filter(VisitDispute::is_open) {
        return Ok((StatusCode::OK, Json(open.into())));
    }
    if note.is_some() && visit.erased {
        return Err(note_fault("erased", NOTE_ERASED));
    }
    let on_statement: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM statement_line WHERE visit_id = $1)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if on_statement {
        return Err(
            Problem::new(ProblemCode::WrongState, ON_STATEMENT).faults(vec![Fault {
                field: "/visit".to_owned(),
                code: "on-statement".to_owned(),
                sentence: ON_STATEMENT.to_owned(),
            }]),
        );
    }
    let now = state.clock.now();
    record(&mut tx, &visit, now, Step::Opened(note.as_deref()), &by).await?;
    let mut data = visit.failed_event(&mut tx).await?;
    data["disputed"] = json!(true);
    emit(&state, &mut tx, &visit, now, data, &by).await?;
    let opened = view(&mut tx, id).await?.ok_or_else(Problem::internal)?;
    tx.commit().await?;
    tracing::info!(visit_id = %id, "a failed visit was disputed");
    Ok((StatusCode::CREATED, Json(opened.into())))
}

/// Resolves the open dispute of a failed visit, naming whose side it fell on.
#[utoipa::path(
    post, path = "/api/v1/visits/{id}/resolution", operation_id = "visit_resolution", tag = "visits",
    params(("id" = Uuid, Path, description = "The disputed visit.")),
    request_body = api::ResolutionInput,
    responses(
        (status = 201, description = "The dispute, resolved. `visit.failed` goes out again with the resolved `responsible`; settlement follows it.", body = api::VisitDispute),
        (status = "default", description = "A refusal: `wrong-state` without an open dispute.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn resolution(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::ResolutionInput>,
) -> ApiResult<(StatusCode, Json<api::VisitDispute>)> {
    let party = Party::from(request.responsible);
    let mut tx = tx::begin(&state.pool).await?;
    let visit = lock(&mut tx, id).await?;
    if !view(&mut tx, id)
        .await?
        .is_some_and(|dispute| dispute.is_open())
    {
        return Err(Problem::new(ProblemCode::WrongState, NONE_OPEN));
    }
    let now = state.clock.now();
    record(&mut tx, &visit, now, Step::Resolved(party), &by).await?;
    let mut data = visit.failed_event(&mut tx).await?;
    if let Some(fields) = data.as_object_mut() {
        fields.remove("disputed");
        fields.insert("responsible".to_owned(), json!(party.as_str()));
    }
    emit(&state, &mut tx, &visit, now, data, &by).await?;
    let resolved = view(&mut tx, id).await?.ok_or_else(Problem::internal)?;
    tx.commit().await?;
    tracing::info!(visit_id = %id, party = party.as_str(), "a dispute was resolved");
    Ok((StatusCode::CREATED, Json(resolved.into())))
}

fn note_fault(code: &str, sentence: &str) -> Problem {
    Problem::invalid(sentence).faults(vec![Fault {
        field: "/note".to_owned(),
        code: code.to_owned(),
        sentence: sentence.to_owned(),
    }])
}

/// A failed visit, its job locked.
struct Locked {
    id: Uuid,
    job: Uuid,
    reference: String,
    job_state: JobState,
    erased: bool,
}

impl Locked {
    /// The `appointment@1` document the visit's failure went out with, the latest.
    async fn failed_event(&self, conn: &mut PgConnection) -> ApiResult<Value> {
        sqlx::query_scalar(
            "SELECT data FROM event
             WHERE job_id = $1 AND type = $2 AND data -> 'appointment' ->> 'id' = $3
             ORDER BY seq DESC LIMIT 1",
        )
        .bind(self.job)
        .bind(kinds::VISIT_FAILED.as_str())
        .bind(self.id.to_string())
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(Problem::internal)
    }
}

/// The visit, refused unless it failed; its job locked, so that one dispute at a
/// time opens or closes.
async fn lock(conn: &mut PgConnection, id: Uuid) -> ApiResult<Locked> {
    let job: Uuid = sqlx::query_scalar("SELECT job_id FROM visit WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(Problem::not_found)?;
    let row = sqlx::query(
        "SELECT reference, state, erased_at IS NOT NULL AS erased FROM job WHERE id = $1 FOR UPDATE",
    )
    .bind(job)
    .fetch_one(&mut *conn)
    .await?;
    let visit_state: String = sqlx::query_scalar("SELECT state FROM visit WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    if visit_state != "failed" {
        return Err(Problem::new(ProblemCode::WrongState, NOT_FAILED));
    }
    let job_state: String = row.try_get("state")?;
    Ok(Locked {
        id,
        job,
        reference: row.try_get("reference")?,
        job_state: JobState::parse(&job_state).ok_or_else(Problem::internal)?,
        erased: row.try_get("erased")?,
    })
}

enum Step<'a> {
    Opened(Option<&'a str>),
    Resolved(Party),
}

async fn record(
    conn: &mut PgConnection,
    visit: &Locked,
    now: OffsetDateTime,
    step: Step<'_>,
    by: &Command,
) -> ApiResult<()> {
    let (kind, note, party, cause) = match step {
        Step::Opened(note) => ("opened", note, None, HistoryCause::Disputed),
        Step::Resolved(party) => ("resolved", None, Some(party), HistoryCause::Resolved),
    };
    sqlx::query(
        "INSERT INTO visit_dispute (id, visit_id, job_id, kind, at, actor, note, party)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(Uuid::now_v7())
    .bind(visit.id)
    .bind(visit.job)
    .bind(kind)
    .bind(now)
    .bind(by.actor.record())
    .bind(note)
    .bind(party.map(Party::as_str))
    .execute(&mut *conn)
    .await?;
    // The note is the customer's words: it stays here and in the dispute's row.
    let detail = json!({ "visit_id": visit.id, "responsible": party.map(Party::as_str) });
    crate::visits::history(conn, visit.job, now, visit.job_state, cause, &detail, by).await
}

async fn emit(
    state: &AppState,
    conn: &mut PgConnection,
    visit: &Locked,
    now: OffsetDateTime,
    data: Value,
    by: &Command,
) -> ApiResult<()> {
    let event = NewEvent {
        job_id: Some(visit.job),
        kind: kinds::VISIT_FAILED,
        subject: visit.reference.clone(),
        data,
    };
    events::append(conn, &state.source(), now, by, &[event]).await?;
    Ok(())
}

/// A visit's dispute as its rows say.
#[derive(Debug, Clone)]
pub struct VisitDispute {
    opened_at: OffsetDateTime,
    note: Option<String>,
    resolved: Option<(OffsetDateTime, Party)>,
}

impl VisitDispute {
    const fn is_open(&self) -> bool {
        self.resolved.is_none()
    }
}

impl From<VisitDispute> for api::VisitDispute {
    fn from(dispute: VisitDispute) -> Self {
        Self {
            state: if dispute.is_open() {
                api::DisputeState::Open
            } else {
                api::DisputeState::Resolved
            },
            opened_at: rfc3339(dispute.opened_at),
            note: dispute.note,
            resolved_at: dispute.resolved.map(|(at, _)| rfc3339(at)),
            responsible: dispute.resolved.map(|(_, party)| api::Label {
                code: party.as_str().to_owned(),
                label: party.label().to_owned(),
            }),
        }
    }
}

/// The latest dispute of each of these visits.
pub async fn of_visits(
    conn: &mut PgConnection,
    visits: &[Uuid],
) -> ApiResult<HashMap<Uuid, VisitDispute>> {
    let rows = sqlx::query(
        "SELECT visit_id, kind, at, note, party FROM visit_dispute
         WHERE visit_id = ANY($1) ORDER BY seq",
    )
    .bind(visits)
    .fetch_all(&mut *conn)
    .await?;
    let mut latest: HashMap<Uuid, VisitDispute> = HashMap::new();
    for row in &rows {
        let visit: Uuid = row.try_get("visit_id")?;
        let at: OffsetDateTime = row.try_get("at")?;
        if row.try_get::<String, _>("kind")? == "opened" {
            latest.insert(
                visit,
                VisitDispute {
                    opened_at: at,
                    note: row.try_get("note")?,
                    resolved: None,
                },
            );
        } else if let Some(dispute) = latest.get_mut(&visit) {
            let party: String = row.try_get("party")?;
            dispute.resolved = Some((at, Party::parse(&party).ok_or_else(Problem::internal)?));
        }
    }
    Ok(latest)
}

async fn view(conn: &mut PgConnection, visit: Uuid) -> ApiResult<Option<VisitDispute>> {
    Ok(of_visits(conn, &[visit]).await?.remove(&visit))
}
