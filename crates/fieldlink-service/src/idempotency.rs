//! `Idempotency-Key`: the same key and request within 24 hours get the stored
//! answer; the same key with another request is refused.

use axum::body::{Body, to_bytes};
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row as _};
use time::{Duration, OffsetDateTime};

use crate::auth::{Principal, hex};
use crate::clock::Clock;
use crate::problem::{self, Problem, ProblemCode};

/// The header a client names a request by.
pub const HEADER: &str = "idempotency-key";
/// Set on an answer that was stored earlier.
pub const REPLAYED: HeaderName = HeaderName::from_static("idempotent-replayed");

/// How long an answer is kept.
const KEPT: Duration = Duration::hours(24);
/// After this long a request that never finished no longer holds its key.
const ABANDONED: Duration = Duration::minutes(5);
/// The largest request the layer reads; the routes state their own smaller limits.
const BODY_MAX: usize = 21 * 1024 * 1024;
/// The status of a key whose request still runs.
const RUNNING: i16 = 0;

/// What the layer needs.
#[derive(Debug, Clone)]
pub struct IdempotencyState {
    /// The runtime role's pool.
    pub pool: PgPool,
    /// The clock.
    pub clock: Clock,
    /// The route templates the layer leaves alone, because an answer holds a secret
    /// shown once or the route keys repeats by a reference of its own.
    pub exempt: &'static [&'static str],
}

/// The layer on every authenticated `POST`: the key is reserved before the handler
/// runs, so two requests with one key never both act; an answer below 500 is stored
/// and replayed with `Idempotent-Replayed: true`; a failure releases the key. Keys
/// are kept per role; a request with a link key passes through, and so does an
/// exempt route. The handler runs to its end even when the client has
/// gone, so the retry of a request that timed out finds its answer and not a key
/// still held.
pub async fn layer(
    State(state): State<IdempotencyState>,
    request: Request,
    next: Next,
) -> Response {
    let key = request.headers().get(HEADER).cloned();
    let (Some(key), true) = (key, request.method() == Method::POST) else {
        return next.run(request).await;
    };
    let route = request.extensions().get::<MatchedPath>();
    if route.is_some_and(|route| state.exempt.contains(&route.as_str())) {
        return next.run(request).await;
    }
    let role = match request.extensions().get::<Principal>() {
        Some(Principal::Static(role)) => Some(role.as_str()),
        // A link's routes answer a repeated request by themselves and keep no key.
        Some(Principal::Firm { .. } | Principal::Monteur { .. }) => {
            return next.run(request).await;
        }
        None => None,
    };
    let (Some(role), Some(key)) = (role, valid_key(&key)) else {
        return Problem::invalid(
            "Der Idempotency-Key besteht aus 1 bis 200 druckbaren ASCII-Zeichen, ohne Leerzeichen am Rand.",
        )
        .into_response();
    };
    match run(&state, role, &key, request, next).await {
        Ok(response) => response,
        Err(problem) => problem.into_response(),
    }
}

fn valid_key(value: &HeaderValue) -> Option<String> {
    let key = value.to_str().ok()?;
    let printable = |b: u8| b.is_ascii_graphic() || b == b' ';
    let plain = (1..=200).contains(&key.len()) && key.trim() == key && key.bytes().all(printable);
    plain.then(|| key.to_owned())
}

async fn run(
    state: &IdempotencyState,
    role: &'static str,
    key: &str,
    request: Request,
    next: Next,
) -> Result<Response, Problem> {
    let (parts, body) = request.into_parts();
    let body = to_bytes(body, BODY_MAX)
        .await
        .map_err(|_| Problem::new(ProblemCode::Limit, "Die Anfrage ist größer als 20 MB."))?;
    let mut hasher = Sha256::new();
    hasher.update(parts.method.as_str().as_bytes());
    hasher.update([0]);
    hasher.update(parts.uri.to_string().as_bytes());
    hasher.update([0]);
    hasher.update(&body);
    let digest = hex(&hasher.finalize());
    let now = state.clock.now();

    // Twice at most: once more after a key that is too old was forgotten.
    for _ in 0..2 {
        let reserved = sqlx::query(
            "INSERT INTO idempotency_key (key, role, request_digest, status, created_at)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (role, key) DO NOTHING",
        )
        .bind(key)
        .bind(role)
        .bind(&digest)
        .bind(RUNNING)
        .bind(now)
        .execute(&state.pool)
        .await?;
        if reserved.rows_affected() == 1 {
            let request = Request::from_parts(parts, Body::from(body));
            let (state, key) = (state.clone(), key.to_owned());
            // A task of its own: a connection that closes drops this future, not the
            // handler and not the answer's way into the table.
            let answered = tokio::spawn(async move {
                let Ok(response) = tokio::spawn(next.run(request)).await else {
                    // The handler panicked: nothing is answered, so the key is free.
                    release(&state, role, &key, now).await?;
                    return Err(Problem::internal());
                };
                finish(&state, role, &key, now, response).await
            });
            return answered.await.map_err(|_| Problem::internal())?;
        }
        let stored = sqlx::query(
            "SELECT request_digest, status, response, created_at FROM idempotency_key
             WHERE role = $1 AND key = $2",
        )
        .bind(role)
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;
        let Some(stored) = stored else { continue };
        let status: i16 = stored.try_get("status")?;
        let created_at: OffsetDateTime = stored.try_get("created_at")?;
        let age = now - created_at;
        if age > KEPT || (status == RUNNING && age > ABANDONED) {
            release(state, role, key, created_at).await?;
            continue;
        }
        if stored.try_get::<String, _>("request_digest")? != digest {
            return Err(Problem::new(
                ProblemCode::IdempotencyMismatch,
                "Dieser Idempotency-Key wurde schon für eine andere Anfrage verwendet. Für \
                 eine neue Anfrage bitte einen neuen Schlüssel nehmen.",
            ));
        }
        if status == RUNNING {
            return Err(Problem::new(
                ProblemCode::Conflict,
                "Die erste Anfrage mit diesem Idempotency-Key läuft noch. Bitte gleich erneut \
                 versuchen.",
            ));
        }
        let response: Value = stored.try_get("response")?;
        return Ok(replay(status, &response));
    }
    Err(Problem::internal())
}

/// Forgets the reservation made at `created_at`, and no other: by now another
/// request may hold the key.
async fn release(
    state: &IdempotencyState,
    role: &str,
    key: &str,
    created_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM idempotency_key WHERE role = $1 AND key = $2 AND created_at = $3")
        .bind(role)
        .bind(key)
        .bind(created_at)
        .execute(&state.pool)
        .await?;
    Ok(())
}

/// Stores a JSON answer below 500 under the key; anything else releases the key so
/// that the retry it invites can act.
async fn finish(
    state: &IdempotencyState,
    role: &str,
    key: &str,
    reserved_at: OffsetDateTime,
    response: Response,
) -> Result<Response, Problem> {
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX)
        .await
        .map_err(|_| Problem::internal())?;
    let json = serde_json::from_slice::<Value>(&body).ok();
    match json {
        Some(json) if !parts.status.is_server_error() => {
            sqlx::query(
                "UPDATE idempotency_key SET status = $3, response = $4 WHERE role = $1 AND key = $2",
            )
            .bind(role)
            .bind(key)
            .bind(i16::try_from(parts.status.as_u16()).unwrap_or(500))
            .bind(&json)
            .execute(&state.pool)
            .await?;
        }
        _ => release(state, role, key, reserved_at).await?,
    }
    Ok(Response::from_parts(parts, Body::from(body)))
}

fn replay(status: i16, body: &Value) -> Response {
    let status = u16::try_from(status)
        .ok()
        .and_then(|status| StatusCode::from_u16(status).ok())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let kind = if status.is_success() {
        "application/json"
    } else {
        problem::CONTENT_TYPE
    };
    let mut response = (status, body.to_string()).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(REPLAYED, HeaderValue::from_static("true"));
    response
}

/// Forgets keys older than 24 hours; a pass calls it.
pub async fn purge(pool: &PgPool, clock: &Clock) -> Result<u64, sqlx::Error> {
    let gone = sqlx::query("DELETE FROM idempotency_key WHERE created_at < $1")
        .bind(clock.now() - KEPT)
        .execute(pool)
        .await?;
    Ok(gone.rows_affected())
}
