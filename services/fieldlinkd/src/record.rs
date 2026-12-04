//! The record of a job: its three answers with their evidence, for the coordinator, a
//! client system and the firm, and as one signed bundle. Built on request from
//! stored rows only; no customer column is read, and no bundle is stored.

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::bundle::{self, BundleFiles};
use fieldlink_core::record::{self, Coded, RecordInput, RecordJob, RecordVisit, View};
use fieldlink_core::{JobState, explain};
use fieldlink_service::auth::{CoordinatorOrSystem, Credential, FirmOffice, Role};
use fieldlink_service::{Problem, ProblemCode};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;

use crate::api::{self, ApiId};
use crate::state::{ApiResult, AppState, berlin_day, domain_day, rfc3339};

fn coded(label: &api::Label) -> Coded {
    Coded::new(&label.code, &label.label)
}

/// The facts of job `id`'s record; `Ok(None)` for an unknown job, and `not-found` with
/// its sentence for a job that has neither a submission nor a failed visit. `firm`
/// limits it to that firm's job.
#[allow(
    clippy::too_many_lines,
    reason = "one read of each record the Akte holds, in its order"
)]
async fn input(
    state: &AppState,
    conn: &mut PgConnection,
    id: Uuid,
    firm: Option<&str>,
) -> ApiResult<Option<RecordInput>> {
    let row = sqlx::query(
        "SELECT id, reference, job_type, catalog_version, firm, state FROM job WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let job_firm: Option<String> = row.try_get("firm")?;
    if firm.is_some() && firm != job_firm.as_deref() {
        return Ok(None);
    }
    crate::erasures::refuse_erased(&mut *conn, id).await?;
    let has: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notice WHERE job_id = $1)
             OR EXISTS (SELECT 1 FROM visit WHERE job_id = $1 AND state = 'failed')",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    if !has {
        return Err(Problem::new(
            ProblemCode::NotFound,
            explain::no_record_yet(),
        ));
    }
    let job_firm = job_firm.unwrap_or_default();
    let job_type: String = row.try_get("job_type")?;
    let catalog_version: String = row.try_get("catalog_version")?;
    let (_, profile) = crate::visits::job_type_at(state, &catalog_version, &job_type).await?;
    let job_state: String = row.try_get("state")?;
    let state_label = JobState::parse(&job_state).map_or("", JobState::label);
    let views = crate::visits::views(state, conn, id).await?;
    let stored = sqlx::query(
        "SELECT id, eligibility, started_at FROM visit WHERE job_id = $1 ORDER BY started_at, id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut visits = Vec::with_capacity(views.len());
    for view in &views {
        let found = stored
            .iter()
            .find(|row| row.try_get::<Uuid, _>("id").ok() == Some(view.id));
        let (eligibility, nachweise) = match found {
            Some(row) => {
                let decision: Option<Value> = row.try_get("eligibility")?;
                match decision {
                    Some(decision) => (
                        Some(json!({ "firm": decision["firm"], "person": decision["person"] })),
                        decision["nachweise"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    None => (None, Vec::new()),
                }
            }
            None => (None, Vec::new()),
        };
        let started = time::OffsetDateTime::parse(
            &view.started_at,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|_| Problem::internal())?;
        let state_text = serde_json::to_value(view.state)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        visits.push(RecordVisit {
            visit_id: view.id.to_string(),
            attempt: view.attempt,
            day: berlin_day(started),
            state: state_text,
            firm_name: view.firm_name.clone(),
            person_name: view.person.as_ref().map(|person| person.name.clone()),
            eligibility,
            nachweise,
            view: serde_json::to_value(view).map_err(|_| Problem::internal())?,
            outcome_label: view.outcome.as_ref().map(|outcome| outcome.label.clone()),
        });
    }
    let notices = crate::acceptance::notices(state, conn, id)
        .await?
        .into_iter()
        .map(|notice| {
            Ok(record::Notice {
                id: notice.id.to_string(),
                visit_id: notice.visit_id.to_string(),
                submitted_at: notice.submitted_at,
                accept_by: fieldlink_core::Date::parse(&notice.accept_by)
                    .map_err(|_| Problem::internal())?,
                firm: notice.firm,
                firm_name: notice.firm_name,
                sentence: notice.sentence,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let acceptance = crate::acceptance::acceptance(conn, id)
        .await?
        .map(|acceptance| {
            Ok::<_, Problem>(record::Acceptance {
                accepted_on: fieldlink_core::Date::parse(&acceptance.accepted_on)
                    .map_err(|_| Problem::internal())?,
                how: coded(&acceptance.how),
                reserved: acceptance.reserved.iter().map(coded).collect(),
                by: serde_json::to_value(acceptance.by)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                recorded_at: acceptance.recorded_at,
            })
        })
        .transpose()?;
    let objections = crate::acceptance::objections(conn, id)
        .await?
        .into_iter()
        .map(|objection| record::Objection {
            id: objection.id.to_string(),
            notice_id: objection.notice_id.to_string(),
            created_at: objection.created_at,
            defects: objection.defects.iter().map(coded).collect(),
            note: objection.note,
            by: serde_json::to_value(objection.by)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default(),
        })
        .collect();
    let results = crate::results::entries(state, conn, id)
        .await?
        .into_iter()
        .map(|entry| record::ResultEntry {
            shape: entry.shape,
            digest: entry.digest,
            // Relative: the record's page holds no absolute address.
            href: format!("/api/v1/jobs/{id}/results/{}", entry.visit_id),
            created_at: entry.created_at,
            visit_id: entry.visit_id.to_string(),
        })
        .collect();
    let marks = crate::acceptance::marks(conn, id)
        .await?
        .into_iter()
        .map(|mark| record::Mark {
            kind: serde_json::to_value(mark.kind)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default(),
            label: mark.label,
            detail: mark.detail,
            seen: mark.seen,
        })
        .collect();
    let lines = crate::statements::job_money(state, conn, id).await?;
    let mut statement = None;
    for line in lines.iter().filter(|line| line.statement_id.is_some()) {
        // A sealed statement is re-hashed before its line enters a record.
        let found = crate::statements::record_statement(state, conn, line).await?;
        if line.kind == "accepted" || statement.is_none() {
            statement = found;
        }
    }
    let now = state.clock.now();
    Ok(Some(RecordInput {
        job: RecordJob {
            id: id.to_string(),
            reference: row.try_get("reference")?,
            job_type_label: profile.name,
            job_type,
            catalog_version,
            firm_name: state.firm_name(&job_firm),
            firm: job_firm,
            state: Coded::new(&job_state, state_label),
        },
        as_of: rfc3339(now),
        today: berlin_day(now),
        visits,
        notices,
        acceptance,
        objections,
        results,
        marks,
        lines,
        statement,
        kid: state.signer.kid().to_owned(),
        development: state.signer.is_development(),
    }))
}

fn json_response(record: &record::JobRecord) -> ApiResult<Response> {
    let value = serde_json::to_value(record).map_err(|_| Problem::internal())?;
    Ok(axum::Json(value).into_response())
}

/// Reads a job's record: the three answers with their evidence and the marks.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/record", operation_id = "job_record", tag = "record",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The Akte. A job with neither a submission nor a failed visit: `not-found` with „Für diesen Auftrag gibt es noch keine Akte.\"", body = api::JobRecord),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_record(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let facts = input(&state, &mut conn, id, None)
        .await?
        .ok_or_else(Problem::not_found)?;
    json_response(&record::build(&facts, View::Client))
}

/// Reads the record of one of the firm's jobs, without the marks.
#[utoipa::path(
    get, path = "/api/v1/firm/jobs/{id}/record", operation_id = "firm_job_record", tag = "firm",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The Akte without marks; another firm's job answers as unknown.", body = api::JobRecord),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_job_record(
    State(state): State<AppState>,
    office: FirmOffice,
    ApiId(id): ApiId,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let facts = input(&state, &mut conn, id, Some(&office.firm))
        .await?
        .ok_or_else(Problem::not_found)?;
    json_response(&record::build(&facts, View::Firm))
}

/// An export slot, released when dropped.
struct Slot {
    state: AppState,
    keys: [String; 2],
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut running) = self.state.exports.lock() {
            for key in &self.keys {
                if let Some(count) = running.get_mut(key) {
                    *count = count.saturating_sub(1);
                }
            }
        }
    }
}

/// Takes a slot for one credential and its kind: two exports at a time each, so a
/// system that loops over exports blocks only itself and never the Desk.
fn slot(state: &AppState, role: Role, credential: &str) -> Option<Slot> {
    let keys = [
        format!("credential:{credential}"),
        format!("kind:{}", role.as_str()),
    ];
    let mut running = state.exports.lock().ok()?;
    let full = keys.iter().any(|key| {
        running.get(key).copied().unwrap_or(0) >= fieldlink_core::limits::MAX_EXPORTS_PER_CREDENTIAL
    });
    if full {
        return None;
    }
    for key in &keys {
        *running.entry(key.clone()).or_insert(0) += 1;
    }
    drop(running);
    Some(Slot {
        state: state.clone(),
        keys,
    })
}

/// A reference as a file name may hold it.
fn file_part(reference: &str) -> String {
    let safe: String = reference
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(80)
        .collect();
    if safe.is_empty() {
        "auftrag".to_owned()
    } else {
        safe
    }
}

/// Downloads a job's record as one signed file.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/record/bundle", operation_id = "job_record_bundle", tag = "record",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "A ZIP of stored entries: the manifest, its Ed25519 signature, the Akte as data and as a page, the results, the photos of the latest submission and of failed visits, and the statement line. Made on request and never stored; `Cache-Control: no-store`. `limit` above 64 MB; `unavailable` with `Retry-After: 5` beyond two exports at a time of one credential or of one credential kind.", body = Vec<u8>, content_type = "application/zip"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_record_bundle(
    State(state): State<AppState>,
    CoordinatorOrSystem(role): CoordinatorOrSystem,
    Credential(credential): Credential,
    ApiId(id): ApiId,
) -> ApiResult<Response> {
    let Some(_slot) = slot(&state, role, &credential) else {
        let mut response =
            Problem::new(ProblemCode::Unavailable, explain::exports_busy()).into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
        return Ok(response);
    };
    let gate = state.export_gate.lock().ok().and_then(|gate| gate.clone());
    if let Some(gate) = gate {
        let _held = gate.acquire().await;
    }
    let mut conn = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *conn)
        .await?;
    let facts = input(&state, &mut conn, id, None)
        .await?
        .ok_or_else(Problem::not_found)?;
    let reference = facts.job.reference.clone();
    let record = record::build(&facts, View::Bundle);
    let data = serde_json::to_value(&record).map_err(|_| Problem::internal())?;
    let wanted = record::bundled_photos(&data);
    let sizes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(bytes), 0)::bigint FROM (SELECT DISTINCT digest, bytes FROM photo
         WHERE digest = ANY($1)) d",
    )
    .bind(&wanted)
    .fetch_one(&mut *conn)
    .await?;
    let too_large = || Problem::new(ProblemCode::Limit, explain::bundle_too_large());
    if usize::try_from(sizes).unwrap_or(usize::MAX) > bundle::MAX_BYTES {
        return Err(too_large());
    }
    let rows = sqlx::query(
        "SELECT digest, document FROM result WHERE job_id = $1 ORDER BY created_at, visit_id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut results = Vec::with_capacity(rows.len());
    for row in &rows {
        let document: String = row.try_get("document")?;
        let digest: String = row.try_get("digest")?;
        if fieldlink_service::blobs::digest_of(document.as_bytes()) != digest {
            return Err(Problem::internal());
        }
        results.push((digest, document.into_bytes()));
    }
    let line = crate::statements::line_file(&state, &mut conn, &facts.lines).await?;
    conn.commit().await?;
    let mut photos = Vec::with_capacity(wanted.len());
    for digest in &wanted {
        let blobs = state.blobs.clone();
        let name = digest.clone();
        let bytes = tokio::task::spawn_blocking(move || blobs.get(&name))
            .await
            .map_err(|_| Problem::internal())?;
        let Some(bytes) = bytes else {
            tracing::error!(job_id = %id, "a photo the Akte names is not stored");
            return Err(Problem::internal());
        };
        photos.push((digest.clone(), bytes));
    }

    let files = BundleFiles {
        results,
        photos,
        line,
    };
    let created_at = facts.as_of.clone();
    let source = state.source();
    let owner = state.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        bundle::write(&record, files, &owner.signer, &created_at, &source)
    })
    .await
    .map_err(|_| Problem::internal())?
    .map_err(|_| too_large())?;
    tracing::info!(job_id = %id, bytes = bytes.len(), "bundle exported");
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let name = format!(
        "attachment; filename=\"akte-{}-{}.zip\"",
        file_part(&reference),
        domain_day(crate::state::sql_date(facts.today)).iso()
    );
    if let Ok(value) = HeaderValue::from_str(&name) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}
