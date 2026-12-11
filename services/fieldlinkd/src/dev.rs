//! Development mode: a token for a role or a link key, the mail outbox, the clock,
//! a reset, the sample list, sample photos and scans, and a receiver for
//! deliveries. These routes are mounted only when the configuration says
//! `environment = "development"`; otherwise their addresses lead nowhere.

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::explain;
use fieldlink_service::links::{self, Kind};
use fieldlink_service::{ClockSetting, Problem, ProblemCode, tx, webhooks};
use sqlx::Row as _;
use sqlx::postgres::PgRow;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson, ApiQuery};
use crate::state::{ApiResult, AppState, rfc3339};
use crate::{firm, passes};

/// Hands out a token for a role, a firm's office or a Monteur.
#[utoipa::path(
    get, path = "/api/v1/dev/session", operation_id = "dev_session", tag = "development",
    params(api::DevSessionQuery),
    responses(
        (status = 200, description = "A bearer token. For `firm` and `monteur` it is a link key made for this answer.", body = api::DevSession),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn session(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<api::DevSessionQuery>,
) -> ApiResult<Json<api::DevSession>> {
    let role = match query.role.as_deref() {
        None | Some("coordinator") => api::DevRole::Coordinator,
        Some("system") => api::DevRole::System,
        Some("subscriber") => api::DevRole::Subscriber,
        Some("firm") => api::DevRole::Firm,
        Some("monteur") => api::DevRole::Monteur,
        Some(_) => return Err(Problem::invalid(explain::dev_role())),
    };
    let tokens = state.dev_tokens.as_ref().ok_or_else(Problem::not_found)?;
    let firm = query.firm.as_deref().unwrap_or("elektro-meier");
    let token = match role {
        api::DevRole::Coordinator => tokens.coordinator.clone(),
        api::DevRole::System => tokens.system.clone(),
        api::DevRole::Subscriber => tokens.subscriber.clone(),
        api::DevRole::Firm => firm_key(&state, firm).await?,
        api::DevRole::Monteur => {
            let person = query.person.as_deref().unwrap_or("jonas-keller");
            monteur_key(&state, firm, person).await?
        }
    };
    Ok(Json(api::DevSession { token, role }))
}

/// A fresh workspace key of development mode for a firm of the data directory. It
/// ends the development key before it and leaves the mailed link alone.
pub(crate) async fn firm_key(state: &AppState, firm: &str) -> ApiResult<String> {
    let firm = state.firm(firm).ok_or_else(Problem::not_found)?.id.as_str();
    let (key, digest) = links::mint(Kind::Firm).map_err(|_| Problem::internal())?;
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("dev-firm-link:{firm}"))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE firm_link SET ended_at = $2 WHERE firm = $1 AND ended_at IS NULL AND development",
    )
    .bind(firm)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO firm_link (id, key_digest, firm, created_at, expires_at, development)
         VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(Uuid::now_v7())
    .bind(digest)
    .bind(firm)
    .bind(now)
    .bind(now + firm::FIRM_LINK_LIFE)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(key)
}

/// A fresh the field app key of development mode for a person of a firm's entry.
pub(crate) async fn monteur_key(state: &AppState, firm: &str, person: &str) -> ApiResult<String> {
    let entry = state.firm(firm).ok_or_else(Problem::not_found)?;
    let person = entry.person(person).ok_or_else(Problem::not_found)?;
    let (key, digest) = links::mint(Kind::Monteur).map_err(|_| Problem::internal())?;
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    // The Monteur's row is held from here on: two requests make one live key.
    let monteur = firm::monteur(&mut tx, entry.id.as_str(), person, now).await?;
    sqlx::query(
        "UPDATE monteur_link SET ended_at = $2
         WHERE monteur_id = $1 AND ended_at IS NULL AND development",
    )
    .bind(monteur)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO monteur_link (id, key_digest, monteur_id, created_at, expires_at, development)
         VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(Uuid::now_v7())
    .bind(digest)
    .bind(monteur)
    .bind(now)
    .bind(now + firm::MONTEUR_LINK_LIFE)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(key)
}

/// A change in development mode must not come from another site: these routes ask
/// for no credential, and a page in the same browser could otherwise empty the
/// database. A client that is no browser sends no `Sec-Fetch-Site` and passes.
#[derive(Debug, Clone, Copy)]
pub struct NotCrossSite;

impl<S: Send + Sync> FromRequestParts<S> for NotCrossSite {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> ApiResult<Self> {
        match parts.headers.get("sec-fetch-site") {
            Some(site) if site.as_bytes() != b"same-origin" => Err(Problem::new(
                ProblemCode::Forbidden,
                explain::dev_foreign_origin(),
            )),
            _ => Ok(Self),
        }
    }
}

fn summary(row: &PgRow) -> ApiResult<api::MailSummary> {
    Ok(api::MailSummary {
        id: row.try_get("id")?,
        to: row.try_get("to_address")?,
        subject: row.try_get("subject")?,
        created_at: rfc3339(row.try_get("created_at")?),
    })
}

/// Lists the outbox, newest first.
#[utoipa::path(
    get, path = "/api/v1/dev/mail", operation_id = "dev_mail_list", tag = "development",
    responses(
        (status = 200, description = "The messages the service wrote.", body = api::MailList),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn mail_list(State(state): State<AppState>) -> ApiResult<Json<api::MailList>> {
    let rows = sqlx::query(
        "SELECT id, to_address, subject, created_at FROM mail ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(&state.pool)
    .await?;
    let items = rows.iter().map(summary).collect::<ApiResult<_>>()?;
    Ok(Json(api::MailList { items }))
}

/// Reads one message as its recipient sees it.
#[utoipa::path(
    get, path = "/api/v1/dev/mail/{id}", operation_id = "dev_mail_read", tag = "development",
    params(("id" = Uuid, Path, description = "The message.")),
    responses(
        (status = 200, description = "The message with both parts and the links of its text.", body = api::Mail),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn mail_read(
    State(state): State<AppState>,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Mail>> {
    let row = sqlx::query(
        "SELECT id, to_address, subject, created_at, text, html FROM mail WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(Problem::not_found)?;
    let text: String = row.try_get("text")?;
    let links = text
        .split_whitespace()
        .filter(|word| word.starts_with("http://") || word.starts_with("https://"))
        .map(str::to_owned)
        .collect();
    Ok(Json(api::Mail {
        summary: summary(&row)?,
        html: row.try_get("html")?,
        links,
        text,
    }))
}

fn clock(state: &AppState) -> Json<api::Clock> {
    Json(api::Clock {
        now: rfc3339(state.clock.now()),
        simulated: state.clock.is_simulated(),
    })
}

fn simulated(state: &AppState) -> ApiResult<()> {
    if state.clock.is_simulated() {
        Ok(())
    } else {
        Err(Problem::new(
            ProblemCode::WrongState,
            explain::clock_is_real(),
        ))
    }
}

/// Reads the clock.
#[utoipa::path(
    get, path = "/api/v1/dev/clock", operation_id = "dev_clock", tag = "development",
    responses(
        (status = 200, description = "The service's time.", body = api::Clock),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn clock_read(State(state): State<AppState>) -> Json<api::Clock> {
    clock(&state)
}

/// Sets a simulated clock, then runs what time does on its own.
#[utoipa::path(
    put, path = "/api/v1/dev/clock", operation_id = "dev_clock_set", tag = "development",
    request_body = api::ClockSet,
    responses(
        (status = 200, description = "The service's time.", body = api::Clock),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn clock_set(
    State(state): State<AppState>,
    _: NotCrossSite,
    ApiJson(request): ApiJson<api::ClockSet>,
) -> ApiResult<Json<api::Clock>> {
    simulated(&state)?;
    let now = OffsetDateTime::parse(&request.now, &Rfc3339)
        .map_err(|_| Problem::invalid(explain::dev_clock()))?;
    state.clock.set(&state.pool, now).await?;
    passes::run(&state).await;
    Ok(clock(&state))
}

/// Advances a simulated clock, then runs what time does on its own: an offer whose
/// answer deadline has passed becomes unplaced.
#[utoipa::path(
    post, path = "/api/v1/dev/clock/advance", operation_id = "dev_clock_advance", tag = "development",
    request_body = api::ClockAdvance,
    responses(
        (status = 200, description = "The service's time.", body = api::Clock),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn clock_advance(
    State(state): State<AppState>,
    _: NotCrossSite,
    ApiJson(request): ApiJson<api::ClockAdvance>,
) -> ApiResult<Json<api::Clock>> {
    simulated(&state)?;
    let (days, hours) = (request.days.unwrap_or(0), request.hours.unwrap_or(0));
    if days > 3650 || hours > 3650 {
        return Err(Problem::invalid(explain::dev_clock()));
    }
    let by = Duration::days(i64::from(days)) + Duration::hours(i64::from(hours));
    state.clock.advance(&state.pool, by).await?;
    passes::run(&state).await;
    Ok(clock(&state))
}

/// Empties jobs, packages, arrivals, remembered mappings, events and mail, visits with
/// their photos, results and flags, assignments, Monteure, links, subscriptions,
/// deliveries and the test receiver, and puts a simulated clock back to its
/// configured start.
#[utoipa::path(
    post, path = "/api/v1/dev/reset", operation_id = "dev_reset", tag = "development",
    responses(
        (status = 204, description = "Done."),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn reset(State(state): State<AppState>, _: NotCrossSite) -> ApiResult<StatusCode> {
    // History and events are append-only for the runtime role; only the owner,
    // whom development mode keeps at hand for this, can empty them.
    let owner = state.owner.as_ref().ok_or_else(Problem::not_found)?;
    sqlx::query(
        "TRUNCATE job_history, event, offer_link, mail, idempotency_key, job, package, arrival,
         mapping, delivery_attempt, delivery, subscription, job_flag, result, photo, visit,
         assignment, monteur_link, monteur, firm_link, notice, acceptance, objection,
         statement, statement_line, statement_payment, line_objection, objection_answer,
         visit_dispute, household_link, day_request, work_order, work_line
         RESTART IDENTITY",
    )
    .execute(owner)
    .await?;
    let blobs = state.blobs.clone();
    tokio::task::spawn_blocking(move || blobs.clear())
        .await
        .map_err(|_| Problem::internal())?
        .map_err(|_| Problem::internal())?;
    if let Ok(mut sink) = state.sink.lock() {
        sink.clear();
    }
    if let ClockSetting::Simulated(start) = state.config.clock {
        state.clock.set(&state.pool, start).await?;
    }
    tracing::info!("development reset");
    Ok(StatusCode::NO_CONTENT)
}

/// Where a data directory keeps the sample photos.
const SAMPLE_PHOTO_DIR: &str = "fotos";

/// The sample photos: file name, label, what it stands for, whether it is blurred.
const SAMPLE_PHOTOS: [(&str, &str, api::SamplePhotoFor, bool); 6] = [
    (
        "alt-zaehler.jpg",
        "Alter Zähler",
        api::SamplePhotoFor::Old,
        false,
    ),
    (
        "neu-zaehler.jpg",
        "Neuer Zähler",
        api::SamplePhotoFor::New,
        false,
    ),
    (
        "neu-zaehler-unscharf.jpg",
        "Neuer Zähler, verwackelt",
        api::SamplePhotoFor::New,
        true,
    ),
    (
        "neu-zaehler-dunkel.jpg",
        "Neuer Zähler, zu dunkel",
        api::SamplePhotoFor::New,
        false,
    ),
    (
        "tuer.jpg",
        "Verschlossene Tür",
        api::SamplePhotoFor::Door,
        false,
    ),
    (
        "schrank.jpg",
        "Zählerschrank",
        api::SamplePhotoFor::Any,
        false,
    ),
];

/// The messages the test receiver keeps.
const SINK_KEPT: usize = 100;

/// What a subscription's address to the test receiver may ask for.
#[derive(Debug, serde::Deserialize)]
pub struct SinkQuery {
    /// Present: the receiver answers `500` and keeps nothing.
    fail: Option<String>,
}

/// Lists the sample photos.
#[utoipa::path(
    get, path = "/api/v1/dev/sample-photos", operation_id = "dev_sample_photos", tag = "development",
    responses(
        (status = 200, description = "Drawn pictures that stand in for a camera: two meters, one of them blurred and one dark, a door and a cabinet.", body = api::SamplePhotoList),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sample_photos(
    State(state): State<AppState>,
) -> ApiResult<Json<api::SamplePhotoList>> {
    let dir = state.config.data_dir.join(SAMPLE_PHOTO_DIR);
    let mut items = Vec::with_capacity(SAMPLE_PHOTOS.len());
    for (name, label, stands_for, blurred) in SAMPLE_PHOTOS {
        // A data directory without the pictures offers none.
        let Ok(found) = tokio::fs::metadata(dir.join(name)).await else {
            continue;
        };
        items.push(api::SamplePhoto {
            name: name.to_owned(),
            label: label.to_owned(),
            stands_for,
            blurred,
            bytes: found.len(),
        });
    }
    Ok(Json(api::SamplePhotoList { items }))
}

/// Reads a sample photo.
#[utoipa::path(
    get, path = "/api/v1/dev/sample-photos/{name}", operation_id = "dev_sample_photo", tag = "development",
    params(("name" = String, Path, description = "The file name of the list.")),
    responses(
        (status = 200, description = "The picture.", body = api::Jpeg, content_type = "image/jpeg"),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sample_photo(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    // Only a name of the list is a file name: nothing else reaches the directory.
    let known = SAMPLE_PHOTOS.iter().find(|(known, ..)| *known == name);
    let (name, ..) = known.ok_or_else(Problem::not_found)?;
    let path = state.config.data_dir.join(SAMPLE_PHOTO_DIR).join(name);
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| Problem::not_found())?;
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

/// Gives a job's serial as it is typed and as a meter's label holds it.
#[utoipa::path(
    get, path = "/api/v1/dev/sample-scan", operation_id = "dev_sample_scan", tag = "development",
    params(api::SampleScanQuery),
    responses(
        (status = 200, description = "Both forms of the serial.", body = api::SampleScan),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sample_scan(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<api::SampleScanQuery>,
) -> ApiResult<Json<api::SampleScan>> {
    let serial: Option<Option<String>> = sqlx::query_scalar("SELECT serial FROM job WHERE id = $1")
        .bind(query.job)
        .fetch_optional(&state.pool)
        .await?;
    let serial = serial.flatten().ok_or_else(Problem::not_found)?;
    Ok(Json(api::SampleScan {
        // A meter's label: a frame with one field per line, the serial in `AA`.
        label: format!("{{V1\r\nAA{serial}\r\n}}"),
        typed: serial,
    }))
}

/// The test receiver: takes a delivery, checks its signature and keeps it.
///
/// With `?fail=1` in the subscription's address it answers `500` instead.
#[utoipa::path(
    post, path = "/api/v1/dev/sink", operation_id = "dev_sink_receive", tag = "development",
    request_body(content = Object, content_type = "application/cloudevents+json", description = "A delivery as a subscriber gets it."),
    responses(
        (status = 204, description = "Taken."),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sink_receive(
    State(state): State<AppState>,
    _: NotCrossSite,
    ApiQuery(query): ApiQuery<SinkQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<StatusCode> {
    if query.fail.is_some() {
        return Err(Problem::internal());
    }
    let header = |name: &str| {
        let value = headers.get(name).and_then(|value| value.to_str().ok());
        value.unwrap_or_default().to_owned()
    };
    let (id, timestamp) = (header("webhook-id"), header("webhook-timestamp"));
    // The secrets of the subscriptions that send here, the renewed one's before it
    // while that still signs.
    let rows = sqlx::query(
        "SELECT secret, previous_secret, previous_secret_until FROM subscription
         WHERE url LIKE '%/api/v1/dev/sink%'",
    )
    .fetch_all(&state.pool)
    .await?;
    let now = state.clock.now();
    let mut secrets: Vec<String> = Vec::new();
    for row in &rows {
        secrets.push(row.try_get("secret")?);
        let until: Option<OffsetDateTime> = row.try_get("previous_secret_until")?;
        let previous: Option<String> = row.try_get("previous_secret")?;
        secrets.extend(previous.filter(|_| until.is_some_and(|until| now < until)));
    }
    let known: Vec<&str> = secrets.iter().map(String::as_str).collect();
    let signature = header("webhook-signature");
    let tolerance = Duration::minutes(5);
    let verified = webhooks::verify(&known, &id, &timestamp, &body, &signature, now, tolerance);
    let envelope: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let message = api::SinkMessage {
        received_at: rfc3339(now),
        webhook_id: id,
        webhook_timestamp: timestamp,
        kind: envelope["type"].as_str().unwrap_or_default().to_owned(),
        subject: envelope["subject"].as_str().map(str::to_owned),
        signature_valid: verified.is_ok(),
        body: envelope,
    };
    if let Ok(mut sink) = state.sink.lock() {
        if sink.len() >= SINK_KEPT {
            sink.pop_front();
        }
        sink.push_back(message);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Lists what the test receiver got, newest first.
#[utoipa::path(
    get, path = "/api/v1/dev/sink", operation_id = "dev_sink_list", tag = "development",
    responses(
        (status = 200, description = "The last 100 messages.", body = api::SinkList),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sink_list(State(state): State<AppState>) -> ApiResult<Json<api::SinkList>> {
    let sink = state.sink.lock().map_err(|_| Problem::internal())?;
    let items = sink.iter().rev().cloned().collect();
    Ok(Json(api::SinkList { items }))
}

/// Empties the test receiver.
#[utoipa::path(
    delete, path = "/api/v1/dev/sink", operation_id = "dev_sink_clear", tag = "development",
    responses(
        (status = 204, description = "Emptied."),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn dev_sink_clear(
    State(state): State<AppState>,
    _: NotCrossSite,
) -> ApiResult<StatusCode> {
    state.sink.lock().map_err(|_| Problem::internal())?.clear();
    Ok(StatusCode::NO_CONTENT)
}

/// Downloads the sample spreadsheet of the data directory.
#[utoipa::path(
    get, path = "/api/v1/dev/sample-list", operation_id = "dev_sample_list", tag = "development",
    responses(
        (status = 200, description = "`liste.csv`: semicolons, Windows-1252, 40 rows of which three have a fault.", body = String, content_type = "text/csv"),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
pub async fn sample_list(State(state): State<AppState>) -> ApiResult<Response> {
    let path = state.config.data_dir.join("liste.csv");
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| Problem::not_found())?;
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=windows-1252"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"liste.csv\""),
    );
    Ok(response)
}
