//! A job's result: the document a client's system books from, built from stored
//! rows, held to its published schema, stored once and served as the bytes that
//! were stored.

use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::result::{
    Entered, FailedVisit, Kept, ResultCapture, ResultInput, ResultJob, SubmittedVisit, build,
};
use fieldlink_core::{Id, JobType, KeepReason, Outcome, OutcomeReason, Party, Register, explain};
use fieldlink_service::auth::CoordinatorOrSystem;
use fieldlink_service::{Problem, ProblemCode, blobs};
use serde_json::Value;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId};
use crate::state::{ApiResult, AppState, rfc3339};
use crate::visits::Stored;

/// Compile the reviewed schema registry before accepting visits.
pub fn schemas() -> Result<BTreeMap<&'static str, jsonschema::Validator>, String> {
    fieldlink_core::catalog::RESULT_SHAPES
        .into_iter()
        .map(|shape| {
            let source = fieldlink_core::result::schema_for(shape)
                .ok_or_else(|| format!("missing schema for {shape}"))?;
            let schema: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
            let validator =
                jsonschema::validator_for(&schema).map_err(|error| error.to_string())?;
            Ok((shape, validator))
        })
        .collect()
}

/// Where a job's result is read: the absolute address under the public origin.
pub fn href(state: &AppState, job: Uuid) -> String {
    format!("{}/api/v1/jobs/{job}/result", state.config.public_url)
}

/// Where the result of one visit of a job is read.
pub fn visit_href(state: &AppState, job: Uuid, visit: Uuid) -> String {
    format!(
        "{}/api/v1/jobs/{job}/results/{visit}",
        state.config.public_url
    )
}

/// Every result of a job, oldest first.
pub async fn entries(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Vec<api::ResultEntry>> {
    let rows = sqlx::query(
        "SELECT visit_id, shape, digest, created_at FROM result WHERE job_id = $1
         ORDER BY created_at, visit_id",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let visit: Uuid = row.try_get("visit_id")?;
            Ok(api::ResultEntry {
                shape: row.try_get("shape")?,
                digest: row.try_get("digest")?,
                href: visit_href(state, job, visit),
                created_at: rfc3339(row.try_get("created_at")?),
                visit_id: visit,
            })
        })
        .collect()
}

/// Reads an earlier result of a job by the visit that produced it.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/results/{visit_id}", operation_id = "job_result_of_visit", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job."), ("visit_id" = Uuid, Path, description = "The visit that produced it.")),
    responses(
        (status = 200, description = "The result as it was stored, byte for byte; `ETag` is its digest.", body = Object, content_type = "application/json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_result_of_visit(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    api::ApiIdAnd(id, visit): api::ApiIdAnd,
) -> ApiResult<Response> {
    let visit = Uuid::parse_str(&visit).map_err(|_| Problem::not_found())?;
    crate::erasures::refuse_erased(&mut *state.pool.acquire().await?, id).await?;
    let row =
        sqlx::query("SELECT document, digest FROM result WHERE job_id = $1 AND visit_id = $2")
            .bind(id)
            .bind(visit)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(Problem::not_found)?;
    stored_response(&row)
}

fn stored_response(row: &sqlx::postgres::PgRow) -> ApiResult<Response> {
    let document: String = row.try_get("document")?;
    let digest: String = row.try_get("digest")?;
    if blobs::digest_of(document.as_bytes()) != digest {
        return Err(Problem::internal());
    }
    let mut response = document.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::ETAG,
        HeaderValue::from_str(&format!("\"{digest}\"")).map_err(|_| Problem::internal())?,
    );
    Ok(response)
}

/// A stored result, as an event and a job name it.
#[derive(Debug, Clone)]
pub struct Named {
    /// The document's shape.
    pub shape: String,
    /// The digest of the stored bytes.
    pub digest: String,
    /// The address it is read at.
    pub href: String,
}

impl Named {
    /// `{ shape, href, digest }`, as an event carries it.
    pub fn event(&self) -> Value {
        serde_json::json!({ "shape": self.shape, "href": self.href, "digest": self.digest })
    }
}

/// What a result needs of its job.
#[derive(Debug, Clone)]
pub struct JobFacts {
    /// The job.
    pub id: Uuid,
    /// The client's reference.
    pub reference: String,
    /// The catalogue version the job is decided under.
    pub catalog_version: String,
    /// The document as stored.
    pub document: Value,
}

impl JobFacts {
    /// The job's registers: its own, or those of its job type.
    pub fn registers(&self, job_type: &JobType) -> Vec<Register> {
        let own: Vec<Register> = self
            .document
            .get("registers")
            .and_then(|registers| serde_json::from_value(registers.clone()).ok())
            .unwrap_or_default();
        if own.is_empty() {
            job_type.registers.clone()
        } else {
            own
        }
    }

    fn assets(&self) -> Vec<String> {
        self.document
            .get("assets")
            .and_then(|assets| serde_json::from_value(assets.clone()).ok())
            .unwrap_or_default()
    }
}

/// The submitted visit a result is built from.
#[derive(Debug, Clone)]
pub struct Submission<'a> {
    /// The visit.
    pub visit: Uuid,
    /// Which visit of the job it is.
    pub attempt: i16,
    /// When it began.
    pub started_at: OffsetDateTime,
    /// When the phone says it finished.
    pub finished_at: Option<OffsetDateTime>,
    /// The firm's id.
    pub firm: &'a str,
    /// The firm's name.
    pub firm_name: &'a str,
    /// The person's id.
    pub person: &'a str,
    /// What was recorded, with what the service measured.
    pub captures: &'a BTreeMap<String, Stored>,
}

fn capture(stored: &Stored) -> ResultCapture {
    match stored {
        Stored::Opaque { value } => ResultCapture::Opaque(value.clone()),
        Stored::Text { value } => ResultCapture::Text(value.clone()),
        Stored::Scan { value, entered } => ResultCapture::Scan {
            raw: value.clone(),
            entered: match entered {
                api::Entered::Scanned => Entered::Scanned,
                api::Entered::Typed => Entered::Typed,
            },
        },
        Stored::Reading { values } => ResultCapture::Reading(values.clone()),
        Stored::Photo {
            digest,
            sharpness,
            threshold,
            kept,
            ..
        } => ResultCapture::Photo {
            digest: digest.clone(),
            sharpness: *sharpness,
            threshold: *threshold,
            kept: kept.as_ref().map(|kept| Kept {
                reason: keep_reason(kept.reason),
                note: kept.note.clone(),
            }),
        },
        Stored::Choice { option } => ResultCapture::Choice(option.clone()),
    }
}

/// The domain's reason of the interface's code.
pub fn keep_reason(code: api::KeepCode) -> KeepReason {
    match code {
        api::KeepCode::TooDark => KeepReason::TooDark,
        api::KeepCode::NoSpace => KeepReason::NoSpace,
        api::KeepCode::Glare => KeepReason::Glare,
        api::KeepCode::Other => KeepReason::Other,
    }
}

/// Every failed visit of a job, oldest first.
async fn failed_visits(conn: &mut PgConnection, job: Uuid) -> ApiResult<Vec<FailedVisit>> {
    let rows = sqlx::query(
        "SELECT attempt, ended_at, finished_at, outcome, reason, party, outcome_photo, note
         FROM visit WHERE job_id = $1 AND state = 'failed' ORDER BY attempt",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let text = |column: &str| row.try_get::<Option<String>, _>(column);
            let outcome = text("outcome")?.as_deref().and_then(Outcome::parse);
            let party = text("party")?.as_deref().and_then(Party::parse);
            let (Some(outcome), Some(party)) = (outcome, party) else {
                return Err(Problem::internal());
            };
            let ended: Option<OffsetDateTime> = row.try_get("ended_at")?;
            Ok(FailedVisit {
                attempt: u8::try_from(row.try_get::<i16, _>("attempt")?).unwrap_or(u8::MAX),
                ended_at: ended.map(rfc3339).unwrap_or_default(),
                finished_at: row
                    .try_get::<Option<OffsetDateTime>, _>("finished_at")?
                    .map(rfc3339),
                outcome,
                reason: text("reason")?.as_deref().and_then(OutcomeReason::parse),
                party,
                photo: text("outcome_photo")?,
                note: text("note")?,
            })
        })
        .collect()
}

/// Builds the result of `job`, holds it to its schema and stores it, in the caller's
/// transaction. `submission` is the accepted visit; without one the job has failed
/// and `closing` is the visit that ended it. The failed visits are read from the
/// rows as the transaction sees them, the closing one included.
///
/// A result that cannot be built or does not fit its schema is a defect of the
/// service: nothing is stored and the answer is `internal`.
pub async fn store(
    state: &AppState,
    conn: &mut PgConnection,
    now: OffsetDateTime,
    job_type: &JobType,
    job: &JobFacts,
    submission: Option<&Submission<'_>>,
    closing: Uuid,
) -> ApiResult<Named> {
    let submitted = match submission {
        Some(visit) => {
            let mut captures = BTreeMap::new();
            for (id, stored) in visit.captures {
                let id = Id::parse(id).map_err(|_| Problem::internal())?;
                captures.insert(id, capture(stored));
            }
            Some(SubmittedVisit {
                id: visit.visit.to_string(),
                attempt: u8::try_from(visit.attempt).unwrap_or(u8::MAX),
                started_at: rfc3339(visit.started_at),
                ended_at: rfc3339(now),
                finished_at: visit.finished_at.map(rfc3339),
                firm_id: visit.firm.to_owned(),
                firm_name: visit.firm_name.to_owned(),
                person_id: visit.person.to_owned(),
                captures,
            })
        }
        None => None,
    };
    let input = ResultInput {
        job: ResultJob {
            id: job.id.to_string(),
            reference: job.reference.clone(),
            assets: job.assets(),
            catalog_version: job.catalog_version.clone(),
            registers: job.registers(job_type),
        },
        submitted,
        failed_visits: failed_visits(conn, job.id).await?,
    };
    let document = build(job_type, &input, &closing.to_string()).map_err(|refusal| {
        tracing::error!(job_id = %job.id, code = refusal.code.as_str(), "no result could be built");
        Problem::internal()
    })?;
    let text = serde_json::to_string(&document).map_err(|_| Problem::internal())?;
    let value: Value = serde_json::from_str(&text).map_err(|_| Problem::internal())?;
    let schema = state
        .result_schemas
        .get(job_type.result.as_str())
        .ok_or_else(Problem::internal)?;
    if !schema.is_valid(&value) {
        tracing::error!(job_id = %job.id, shape = %job_type.result, "result rejected by pinned shape");
        return Err(Problem::internal());
    }
    let digest = blobs::digest_of(text.as_bytes());
    sqlx::query(
        "INSERT INTO result (job_id, visit_id, shape, document, digest, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(job.id)
    .bind(closing)
    .bind(&job_type.result)
    .bind(&text)
    .bind(&digest)
    .bind(now)
    .execute(conn)
    .await?;
    let named = Named {
        shape: job_type.result.clone(),
        digest,
        href: visit_href(state, job.id, closing),
    };
    Ok(named)
}

/// The stored result of a job as a job names it.
pub async fn named(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Option<api::ResultRef>> {
    let row = sqlx::query(
        "SELECT shape, digest, created_at FROM result WHERE job_id = $1
         ORDER BY created_at DESC, visit_id DESC LIMIT 1",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(api::ResultRef {
            shape: row.try_get("shape")?,
            digest: row.try_get("digest")?,
            href: href(state, job),
            created_at: rfc3339(row.try_get("created_at")?),
        })
    })
    .transpose()
}

/// Reads a job's result document.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/result", operation_id = "job_result", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The result as it was stored, byte for byte; `ETag` is its digest. Its shape is named by the job type and published under `https://fieldlink.dev/schemas/results/`. Before the job is submitted or has failed: `not-found`.", body = Object, content_type = "application/json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_result(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
) -> ApiResult<Response> {
    crate::erasures::refuse_erased(&mut *state.pool.acquire().await?, id).await?;
    let row = sqlx::query(
        "SELECT document, digest FROM result WHERE job_id = $1
         ORDER BY created_at DESC, visit_id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        let known: Option<Uuid> = sqlx::query_scalar("SELECT id FROM job WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;
        return Err(match known {
            Some(_) => Problem::new(ProblemCode::NotFound, explain::no_result_yet()),
            None => Problem::not_found(),
        });
    };
    stored_response(&row)
}
