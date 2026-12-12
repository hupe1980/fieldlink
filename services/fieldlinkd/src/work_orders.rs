//! Work requested by an asset register as `work-request@1` (TMF697): one request per
//! visit, one line per device, one job per line. The register learns what became of
//! it from an event for every change of a line's state, and can read the same
//! document at any time.

mod mapping;
mod outcome;

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use fieldlink_core::job::validate;
use fieldlink_core::{Id, JobDocument, JobState, Outcome, OutcomeReason};
use fieldlink_service::auth::CoordinatorOrSystem;
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, idempotency, tx};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId};
use crate::jobs::{self, Candidate};
use crate::kinds;
use crate::state::{ApiResult, AppState, berlin_day, rfc3339};

pub use mapping::{FILE, Mapping, compile, read_sites, sites};
use mapping::{Kind, Medium, SiteAddress};

/// The largest request a caller may send.
pub const BODY_LIMIT: usize = 64 * 1024;

/// The route that receives work requests.
pub const PATH: &str = "/api/v1/workOrder";

/// The vendored profile's definition of a request.
pub fn schema() -> Result<jsonschema::Validator, String> {
    let parse = |text: &str| serde_json::from_str::<Value>(text).map_err(|e| e.to_string());
    let mut registry = jsonschema::Registry::new();
    for text in [
        include_str!("../../../schemas/contracts/common/time.schema.json"),
        include_str!("../../../schemas/contracts/common/reference.schema.json"),
        include_str!("../../../schemas/contracts/profiles/work-request@1.schema.json"),
    ] {
        let schema = parse(text)?;
        let id = schema["$id"].as_str().unwrap_or_default().to_owned();
        registry = registry.add(id, schema).map_err(|e| e.to_string())?;
    }
    let registry = Box::leak(Box::new(registry.prepare().map_err(|e| e.to_string())?));
    jsonschema::options()
        .should_validate_formats(true)
        .with_registry(registry)
        .build(&json!({ "$ref": kinds::WORK_REQUEST_REQUEST }))
        .map_err(|e| e.to_string())
}

// ── Receiving ────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct Request {
    client_reference: String,
    site: Site,
    cause: Option<Cause>,
    earliest_date: Option<String>,
    due_date: String,
    market_precondition: Option<String>,
    lines: Vec<RequestLine>,
}

#[derive(Debug, Deserialize)]
struct Site {
    id: String,
    metering_point: Option<String>,
    address: Option<Address>,
}

#[derive(Debug, Deserialize)]
struct Address {
    street: String,
    house_number: Option<String>,
    postal_code: String,
    city: String,
    country: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Cause {
    code: String,
    plan: Option<String>,
    lot: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RequestLine {
    id: String,
    kind: String,
    medium: Medium,
    metering_point: Option<String>,
    device: Option<Value>,
    install: Option<Install>,
}

#[derive(Debug, Deserialize)]
struct Install {
    class: Option<String>,
    model: Option<String>,
}

impl Request {
    /// The site of every line's job, or the field that says why there is none.
    fn address(&self, sites: &BTreeMap<String, SiteAddress>) -> Result<Value, Fault> {
        let Some(address) = &self.site.address else {
            return sites
                .get(&self.site.id)
                .map(|site| json!(site))
                .ok_or_else(|| fault("/site/address", "missing", message::unknown_site()));
        };
        if address.country.as_deref().is_some_and(|code| code != "DE") {
            return Err(fault("/site/address/country", "abroad", message::abroad()));
        }
        Ok(json!({
            "street": address.street,
            "house_number": address.house_number,
            "postcode": address.postal_code,
            "town": address.city,
        }))
    }

    /// The job document of a line. Its reference is unique in this request and tells a
    /// person which line of which request it is.
    fn job(&self, line: &RequestLine, job_type: &Id, site: &Value) -> Value {
        let device = line.device.as_ref();
        let text = |key: &str| device.and_then(|device| device[key].as_str());
        let metering_point = line.metering_point.as_deref();
        let assets: Vec<&str> = [
            metering_point.or(self.site.metering_point.as_deref()),
            text("number"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let install = line.install.as_ref().map(|install| {
            let parts = [install.model.as_deref(), install.class.as_deref()];
            parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
        });
        json!({
            "type": job_type,
            "reference": format!("{}#{}", self.client_reference, line.id),
            "assets": assets,
            "not_before": self.earliest_date,
            "due": self.due_date,
            "site": site,
            "device": { "serial": text("identification").or(text("serial")) },
            "install": install,
        })
    }

    /// The job of every line, or every field that keeps one from being a job.
    fn jobs(
        &self,
        state: &AppState,
        mapping: &Mapping,
        sites: &BTreeMap<String, SiteAddress>,
    ) -> Result<Vec<Candidate>, Vec<Fault>> {
        let mut faults = Vec::new();
        if self.market_precondition.as_deref() == Some("pending") {
            let pointer = "/market_precondition";
            faults.push(fault(pointer, "market-pending", message::market_pending()));
        }
        let site = match self.address(sites) {
            Ok(site) => Some(site),
            Err(missing) => {
                faults.push(missing);
                None
            }
        };
        let today = state.today();
        let (mut jobs, mut ids) = (Vec::new(), BTreeSet::new());
        for (index, line) in self.lines.iter().enumerate() {
            let at = format!("/lines/{index}");
            if !ids.insert(line.id.as_str()) {
                faults.push(fault(
                    &format!("{at}/id"),
                    "duplicate",
                    message::line_twice(),
                ));
            }
            let kind: Option<Kind> = serde_json::from_value(json!(line.kind)).ok();
            let Some(mapped) = kind.and_then(|kind| mapping.line(kind, line.medium)) else {
                faults.push(fault(
                    &format!("{at}/kind"),
                    "no-job-type",
                    message::no_job_type(),
                ));
                continue;
            };
            // Without an address the rest of the line is still worth checking.
            let placeholder =
                json!({ "street": "-", "house_number": "1", "postcode": "00000", "town": "-" });
            let document = self.job(
                line,
                &mapped.job_type,
                site.as_ref().unwrap_or(&placeholder),
            );
            match validate(&state.catalog, &JobDocument::from_value(document), today) {
                Ok(job) => jobs.push(Candidate {
                    row: None,
                    index: Some(index),
                    reference: None,
                    reference_cell: None,
                    checked: Ok(job),
                }),
                Err(found) => faults.extend(found.iter().map(|found| Fault {
                    field: self.pointer(index, &found.field),
                    code: found.code.as_str().to_owned(),
                    sentence: found.sentence.clone(),
                })),
            }
        }
        if faults.is_empty() {
            return Ok(jobs);
        }
        // What every line shares is said once.
        let mut said = BTreeSet::new();
        faults.retain(|fault| said.insert((fault.field.clone(), fault.code.clone())));
        Err(faults)
    }

    /// The request's field a job document's field was made from.
    fn pointer(&self, line: usize, field: &str) -> String {
        let site = |key: &str| {
            if self.site.address.is_some() {
                format!("/site/address/{key}")
            } else {
                "/site/id".to_owned()
            }
        };
        match field {
            "/site/street" => site("street"),
            "/site/house_number" => site("house_number"),
            "/site/postcode" => site("postal_code"),
            "/site/town" => site("city"),
            "/due" => "/due_date".to_owned(),
            "/not_before" => "/earliest_date".to_owned(),
            "/reference" => format!("/lines/{line}/id"),
            "/device/serial" => format!("/lines/{line}/device/serial"),
            "/install" => format!("/lines/{line}/install"),
            _ => format!("/lines/{line}"),
        }
    }
}

fn fault(field: &str, code: &str, sentence: String) -> Fault {
    Fault {
        field: field.to_owned(),
        code: code.to_owned(),
        sentence,
    }
}

/// Receives a visit's work from an asset register and makes a job of every line.
#[utoipa::path(
    post, path = "/api/v1/workOrder", operation_id = "work_order_create", tag = "work-orders",
    params(("Idempotency-Key" = Option<String>, Header, description = "The request's `client_reference`, or nothing: the reference is the key either way, kept as long as the work order.")),
    request_body(content = api::WorkRequest, description = "A `work-request@1` Request, at most 64 KiB."),
    responses(
        (status = 201, description = "The work order, with a job for every line.", body = api::WorkOrder),
        (status = 200, description = "The same request came before, at any time: the work order as it is now. Content is compared, not bytes: key order and whitespace do not matter.", body = api::WorkOrder),
        (status = 400, description = "`reference-mismatch`: the `Idempotency-Key` names another reference than `client_reference`. Nothing was stored.", body = api::Problem, content_type = "application/problem+json"),
        (status = 422, description = "`invalid-input`: the request cannot become work, and nothing was stored; `faults` names each field of the request. `idempotency-mismatch`: the reference names another request. Both are final.", body = api::Problem, content_type = "application/problem+json"),
        (status = 503, description = "`unavailable`: this deployment has no `work-requests.toml` yet.", body = api::Problem, content_type = "application/problem+json"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn create(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let Some(mapping) = &state.work_requests else {
        let detail = message::not_configured();
        return Err(Problem::new(ProblemCode::Unavailable, detail));
    };
    if body.len() > BODY_LIMIT {
        return Err(Problem::new(ProblemCode::Limit, message::too_large()));
    }
    let (request, digest) = read_request(&state, &body)?;
    if let Some(key) = headers.get(idempotency::HEADER)
        && key.as_bytes() != request.client_reference.as_bytes()
    {
        return Err(Problem::new(
            ProblemCode::ReferenceMismatch,
            message::key_mismatch(),
        ));
    }
    let mut tx = tx::begin(&state.pool).await?;
    // Answered before anything is checked: work that was taken stays taken, also once
    // its due day has passed.
    if let Some(known) = known(&mut tx, &request, &digest).await? {
        return Ok(Json(known).into_response());
    }
    let directory = state.config.data_dir.clone();
    let sites = if request.site.address.is_none() {
        tokio::task::spawn_blocking(move || sites(&directory))
            .await
            .map_err(|_| Problem::internal())?
            .map_err(|reasons| {
                let reasons = reasons.join("; ");
                tracing::error!(reasons, "the site addresses cannot be read");
                Problem::new(ProblemCode::Unavailable, message::sites_unreadable())
            })?
    } else {
        BTreeMap::new()
    };
    let jobs = request
        .jobs(&state, mapping, &sites)
        .map_err(|faults| Problem::invalid(message::refused()).faults(faults))?;

    let id = Uuid::now_v7();
    let now = state.clock.now();
    let cause = request.cause.as_ref();
    // Waits for another transaction with this reference and then finds its work order.
    let stored = sqlx::query(
        "INSERT INTO work_order (id, reference, request_digest, site, cause, plan, lot, document, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, '{}'::jsonb, $8) ON CONFLICT (reference) DO NOTHING",
    )
    .bind(id)
    .bind(&request.client_reference)
    .bind(&digest)
    .bind(&request.site.id)
    .bind(cause.map(|cause| &cause.code))
    .bind(cause.and_then(|cause| cause.plan.as_deref()))
    .bind(cause.and_then(|cause| cause.lot.as_deref()))
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if stored.rows_affected() == 0 {
        let known = known(&mut tx, &request, &digest).await?;
        return Ok(Json(known.ok_or_else(Problem::internal)?).into_response());
    }
    arrive(&mut tx, &state, &request, jobs, id, &by).await?;
    refresh(&mut tx, &state, now, &[id], &by).await?;
    let document: Value = sqlx::query_scalar("SELECT document FROM work_order WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(work_order = %id, lines = request.lines.len(), "work requested");
    Ok((StatusCode::CREATED, Json(document)).into_response())
}

/// The request the body states with its digest, or the refusal naming what does not
/// fit the profile.
fn read_request(state: &AppState, body: &[u8]) -> ApiResult<(Request, String)> {
    let not_profile = || Problem::invalid(message::not_profile());
    let value: Value = serde_json::from_slice(body).map_err(|_| not_profile())?;
    let faults: Vec<Fault> = state
        .work_request_schema
        .iter_errors(&value)
        .take(10)
        .map(|error| {
            let pointer = error.instance_path().to_string();
            fault(&pointer, "profile", message::field(&pointer))
        })
        .collect();
    if !faults.is_empty() {
        return Err(not_profile().faults(faults));
    }
    let request: Request = serde_json::from_value(value.clone()).map_err(|_| not_profile())?;
    let cause = request.cause.as_ref();
    let shown = [
        Some(("/site/id", request.site.id.as_str())),
        cause.and_then(|c| Some(("/cause/plan", c.plan.as_deref()?))),
        cause.and_then(|c| Some(("/cause/lot", c.lot.as_deref()?))),
    ];
    let unprintable: Vec<Fault> = shown
        .into_iter()
        .flatten()
        .filter(|(_, text)| !fieldlink_core::text::is_plain(text))
        .map(|(field, _)| fault(field, "invalid-text", message::field(field)))
        .collect();
    if !unprintable.is_empty() {
        return Err(not_profile().faults(unprintable));
    }
    Ok((request, JobDocument::from_value(value).digest()))
}

/// The work order this reference already has; `idempotency-mismatch` when it asks for
/// something else.
async fn known(
    conn: &mut PgConnection,
    request: &Request,
    digest: &str,
) -> ApiResult<Option<Value>> {
    let row = sqlx::query("SELECT request_digest, document FROM work_order WHERE reference = $1")
        .bind(&request.client_reference)
        .fetch_optional(conn)
        .await?;
    match row {
        None => Ok(None),
        Some(row) if row.try_get::<String, _>("request_digest")? == digest => {
            Ok(Some(row.try_get("document")?))
        }
        Some(_) => Err(Problem::new(
            ProblemCode::IdempotencyMismatch,
            message::reused(),
        )),
    }
}

/// Stores the jobs the way every job arrives, all of them or none, with their lines.
async fn arrive(
    tx: &mut tx::Tx,
    state: &AppState,
    request: &Request,
    jobs: Vec<Candidate>,
    id: Uuid,
    by: &Command,
) -> ApiResult<()> {
    let arrival = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO arrival (id, source, row_count, state, created_at)
         VALUES ($1, 'work-request', $2, 'committed', $3)",
    )
    .bind(arrival)
    .bind(i32::try_from(jobs.len()).unwrap_or(i32::MAX))
    .bind(state.clock.now())
    .execute(&mut **tx)
    .await?;
    let plan = request.cause.as_ref().and_then(|c| c.plan.as_deref());
    let into = jobs::Store { tx, arrival, plan };
    let result = jobs::arrive(state, Some(into), jobs, 0, by).await?;
    if result.summary.created != request.lines.len() {
        // A job of another arrival has one of the references: used for other content.
        return Err(Problem::new(
            ProblemCode::IdempotencyMismatch,
            message::reused(),
        ));
    }
    sqlx::query("UPDATE arrival SET summary = $2 WHERE id = $1")
        .bind(arrival)
        .bind(crate::arrivals::kept(&result))
        .execute(&mut **tx)
        .await?;
    for (position, line) in (1_i16..).zip(&request.lines) {
        sqlx::query(
            "INSERT INTO work_line (work_order_id, position, line_id, kind, medium, device, job_id)
             SELECT $1, $2, $3, $4, $5, $6, id FROM job WHERE reference = $7",
        )
        .bind(id)
        .bind(position)
        .bind(&line.id)
        .bind(&line.kind)
        .bind(json!(line.medium).as_str())
        .bind(&line.device)
        .bind(format!("{}#{}", request.client_reference, line.id))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Reads a work order.
#[utoipa::path(
    get, path = "/api/v1/workOrder/{id}", operation_id = "work_order_read", tag = "work-orders",
    params(("id" = Uuid, Path, description = "The work order.")),
    responses(
        (status = 200, description = "The work order as its newest event carries it.", body = api::WorkOrder),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn read(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
) -> ApiResult<Json<Value>> {
    let document = sqlx::query_scalar("SELECT document FROM work_order WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    document.map(Json).ok_or_else(Problem::not_found)
}

// ── Following the jobs ───────────────────────────────────────────────────────

/// Follows `jobs` that changed their state: the work orders they belong to say so, in
/// the transaction of the change.
pub async fn moved(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    jobs: &[Uuid],
    by: &Command,
) -> ApiResult<()> {
    let orders: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT work_order_id FROM work_line WHERE job_id = ANY($1)")
            .bind(jobs)
            .fetch_all(&mut *conn)
            .await?;
    refresh(conn, state, now, &orders, by).await
}

/// Writes the document of each work order of which a line has another state than the
/// document says, with one event for each.
async fn refresh(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    orders: &[Uuid],
    by: &Command,
) -> ApiResult<()> {
    if orders.is_empty() {
        return Ok(());
    }
    // Two lines of one visit may end at the same moment: the second sees the first.
    events::lock(conn).await?;
    let rows = sqlx::query(
        "SELECT id, reference, document FROM work_order WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(orders)
    .fetch_all(&mut *conn)
    .await?;
    let lines = sqlx::query(
        "SELECT l.work_order_id, l.line_id, l.kind, l.medium, l.device, l.job_id,
                j.state, j.firm, j.job_type, j.catalog_version
         FROM work_line l JOIN job j ON j.id = l.job_id
         WHERE l.work_order_id = ANY($1) ORDER BY l.work_order_id, l.position",
    )
    .bind(orders)
    .fetch_all(&mut *conn)
    .await?;
    let mut changed = Vec::new();
    for row in &rows {
        let id: Uuid = row.try_get("id")?;
        let reference: String = row.try_get("reference")?;
        let before: Value = row.try_get("document")?;
        let mut firms = BTreeSet::new();
        let (mut now_lines, mut detail, mut same) = (Vec::new(), Vec::new(), true);
        let mut index = 0;
        for line in &lines {
            if line.try_get::<Uuid, _>("work_order_id")? != id {
                continue;
            }
            let job: Uuid = line.try_get("job_id")?;
            let job_state = JobState::parse(&line.try_get::<String, _>("state")?)
                .ok_or_else(Problem::internal)?;
            let line_state = outcome::state_of(job_state);
            let (said, named) = (
                &before["lines"][index],
                &before["extensions"][outcome::NAMESPACE]["lines"][index],
            );
            index += 1;
            if matches!(line_state, "inProgress" | "completed" | "failed") {
                firms.extend(line.try_get::<Option<String>, _>("firm")?);
            }
            if said["state"] == line_state {
                // What was said of a line that ended is never said differently.
                now_lines.push(said.clone());
                detail.push(named.clone());
                continue;
            }
            same = false;
            let (said, named) = changed_line(conn, state, line, job, job_state).await?;
            now_lines.push(said);
            detail.push(named);
        }
        if same {
            continue;
        }
        let at = rfc3339(now);
        let document = outcome::document(&reference, id, &now_lines, &detail, &firms, &at);
        sqlx::query("UPDATE work_order SET document = $2 WHERE id = $1")
            .bind(id)
            .bind(&document)
            .execute(&mut *conn)
            .await?;
        changed.push(NewEvent {
            job_id: None,
            kind: kinds::WORK_ORDER_CHANGED,
            subject: reference,
            data: document,
        });
    }
    events::append(conn, &state.source(), now, by, &changed).await?;
    Ok(())
}

/// A line in its new state, and fieldlink's detail of it.
async fn changed_line(
    conn: &mut PgConnection,
    state: &AppState,
    line: &sqlx::postgres::PgRow,
    job: Uuid,
    job_state: JobState,
) -> ApiResult<(Value, Value)> {
    let line_id: String = line.try_get("line_id")?;
    let ended = match outcome::state_of(job_state) {
        "completed" | "failed" => ended(conn, state, job).await?,
        _ => outcome::Ended::default(),
    };
    let job_type =
        Id::parse(&line.try_get::<String, _>("job_type")?).map_err(|_| Problem::internal())?;
    let catalog = state
        .catalog_at(&line.try_get::<String, _>("catalog_version")?)
        .await?;
    let key = |column: &str| line.try_get::<String, _>(column).map(Value::String);
    let kind = serde_json::from_value(key("kind")?).map_err(|_| Problem::internal())?;
    let medium = serde_json::from_value(key("medium")?).map_err(|_| Problem::internal())?;
    // The mapping may name another job type by now; what it says then is not of this job.
    let mapped = state
        .work_requests
        .as_ref()
        .and_then(|mapping| mapping.line(kind, medium))
        .filter(|mapped| mapped.job_type == job_type);
    let device: Option<Value> = line.try_get("device")?;
    let photo = |digest: &str| {
        format!(
            "{}/api/v1/jobs/{job}/photos/{digest}",
            state.config.public_url
        )
    };
    let said = outcome::line(
        &line_id,
        job_state,
        device.as_ref(),
        mapped.zip(catalog.job(&job_type)),
        &ended,
        &photo,
    );
    let mut named = json!({ "id": line_id, "job_id": job });
    if let Some(result) = ended.named {
        named["result"] = result;
    }
    Ok((said, named))
}

/// What the visit that ended a job left.
async fn ended(conn: &mut PgConnection, state: &AppState, job: Uuid) -> ApiResult<outcome::Ended> {
    let Some(visit) = sqlx::query(
        "SELECT id, state, captures, outcome, reason, COALESCE(finished_at, ended_at) AS done_at
         FROM visit WHERE job_id = $1 AND state IN ('submitted', 'failed')
         ORDER BY ended_at DESC, id DESC LIMIT 1",
    )
    .bind(job)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(outcome::Ended::default());
    };
    let id: Uuid = visit.try_get("id")?;
    let result = sqlx::query("SELECT shape, document, digest FROM result WHERE visit_id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let text = |column: &str| visit.try_get::<Option<String>, _>(column);
    let done_at: Option<OffsetDateTime> = visit.try_get("done_at")?;
    let captures: Option<Value> = visit.try_get("captures")?;
    let choice = |(capture, stored): (&String, &Value)| {
        let option = stored["option"].as_str()?;
        Some((capture.clone(), option.to_owned()))
    };
    let mut ended = outcome::Ended {
        done_on: done_at.map(|at| berlin_day(at).iso()),
        at: done_at.map(rfc3339),
        choices: captures
            .as_ref()
            .and_then(Value::as_object)
            .map(|captures| captures.iter().filter_map(choice).collect())
            .unwrap_or_default(),
        failure: text("outcome")?
            .as_deref()
            .and_then(Outcome::parse)
            .zip(Some(
                text("reason")?.as_deref().and_then(OutcomeReason::parse),
            )),
        ..outcome::Ended::default()
    };
    if let Some(row) = result {
        ended.result = serde_json::from_str(&row.try_get::<String, _>("document")?).ok();
        ended.named = Some(json!({
            "shape": row.try_get::<String, _>("shape")?,
            "href": crate::results::visit_href(state, job, id),
            "digest": row.try_get::<String, _>("digest")?,
        }));
    }
    Ok(ended)
}

/// The work order of a job, as the job's page shows it.
pub async fn of_job(conn: &mut PgConnection, job: Uuid) -> ApiResult<Option<api::JobWorkOrder>> {
    let Some(row) = sqlx::query(
        "SELECT o.id, o.reference, o.site, o.cause, o.plan, o.lot, o.document, l.line_id
         FROM work_line l JOIN work_order o ON o.id = l.work_order_id WHERE l.job_id = $1",
    )
    .bind(job)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let id: Uuid = row.try_get("id")?;
    let document: Value = row.try_get("document")?;
    let lines = sqlx::query(
        "SELECT line_id, kind, device, job_id FROM work_line WHERE work_order_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let lines = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let state = document["lines"][index]["state"].as_str();
            let device: Option<Value> = line.try_get("device")?;
            Ok(api::JobWorkLine {
                id: line.try_get("line_id")?,
                job_id: line.try_get("job_id")?,
                kind_label: message::kind(&line.try_get::<String, _>("kind")?).to_owned(),
                serial: device.and_then(|device| device["serial"].as_str().map(str::to_owned)),
                state_label: outcome::label(state.unwrap_or_default()).to_owned(),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let cause: Option<String> = row.try_get("cause")?;
    Ok(Some(api::JobWorkOrder {
        id,
        reference: row.try_get("reference")?,
        line: row.try_get("line_id")?,
        site: row.try_get("site")?,
        cause_label: cause.map(|cause| message::cause(&cause).to_owned()),
        plan: row.try_get("plan")?,
        lot: row.try_get("lot")?,
        state_label: outcome::label(document["state"].as_str().unwrap_or_default()).to_owned(),
        lines,
    }))
}

/// What a caller and the Desk read; the texts name the profile, so they live here.
mod message {
    pub fn not_configured() -> String {
        "Diese Installation nimmt noch keine Arbeitsaufträge an: `work-requests.toml` fehlt im \
         Datenverzeichnis."
            .to_owned()
    }

    pub fn sites_unreadable() -> String {
        "Die Standortadressen sind gerade nicht lesbar. Bitte später erneut senden.".to_owned()
    }

    pub fn too_large() -> String {
        format!(
            "Ein Arbeitsauftrag hat höchstens {} KiB.",
            super::BODY_LIMIT / 1024
        )
    }

    pub fn not_profile() -> String {
        "Die Anfrage ist kein Arbeitsauftrag nach work-request@1.".to_owned()
    }

    pub fn field(pointer: &str) -> String {
        let at = if pointer.is_empty() { "/" } else { pointer };
        format!("`{at}` passt nicht zum Profil work-request@1.")
    }

    pub fn refused() -> String {
        "Der Arbeitsauftrag kann so nicht ausgeführt werden. Es wurde nichts angelegt.".to_owned()
    }

    pub fn reused() -> String {
        "Unter dieser Referenz liegt schon ein anderer Auftrag vor. Bitte eine neue \
         `client_reference` verwenden."
            .to_owned()
    }

    pub fn key_mismatch() -> String {
        "Der Idempotency-Key muss der `client_reference` der Anfrage gleichen. Bitte den \
         Header weglassen oder auf die Referenz setzen."
            .to_owned()
    }

    pub fn unknown_site() -> String {
        "Die Adresse fehlt, und `sites.csv` kennt den Standort nicht.".to_owned()
    }

    pub fn abroad() -> String {
        "Es werden nur Adressen in Deutschland angefahren.".to_owned()
    }

    pub fn market_pending() -> String {
        "Die Marktkommunikation ist noch offen. Bitte erst danach senden.".to_owned()
    }

    pub fn line_twice() -> String {
        "Diese Position kommt im Arbeitsauftrag schon vor.".to_owned()
    }

    pub fn no_job_type() -> String {
        "Für diese Art der Arbeit an diesem Medium gibt es keinen Auftragstyp.".to_owned()
    }

    /// The kind of a line.
    pub fn kind(kind: &str) -> &str {
        match kind {
            "exchange" => "Wechsel",
            "inspect" => "Prüfung",
            other => other,
        }
    }

    /// Why the work is due.
    pub fn cause(code: &str) -> &str {
        match code {
            "eichfrist" => "Eichfrist endet",
            "lot-failed" => "Los nicht bestanden",
            "lot-sample" => "Stichprobe eines Loses",
            "rollout" => "Rollout",
            "remote-readability" => "Fernauslesbarkeit",
            "fault" => "Störung",
            "maintenance" => "Wartung",
            "customer" => "Kundenwunsch",
            other => other,
        }
    }
}
