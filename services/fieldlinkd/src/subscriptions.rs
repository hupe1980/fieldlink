//! Subscriptions: where events are sent, their secrets and their delivery log. The
//! coordinator's alone; no answer but the two that hand out a secret holds one.

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use fieldlink_core::limits::{
    Limit, MAX_FILTER_BYTES, MAX_FILTERS, MAX_NAME_CHARS, MAX_REPLAY_EVENTS, MAX_SUBSCRIPTIONS,
};
use fieldlink_core::subscription::PauseReason;
use fieldlink_core::{AddressFault, DeliveryError, explain};
use fieldlink_service::auth::Coordinator;
use fieldlink_service::events::{self, Command, StoredEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, outbound, tx, webhooks};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson, ApiQuery};
use crate::delivery;
use crate::filters;
use crate::jobs::page_size;
use crate::kinds;
use crate::state::{ApiResult, AppState, rfc3339};

/// How long the secret before a renewal still signs.
const PREVIOUS_SIGNS: Duration = Duration::hours(24);

/// The routes whose answer holds a secret, shown once: no answer of theirs is kept
/// under an `Idempotency-Key`.
pub const SECRET_ROUTES: [&str; 2] = ["/api/v1/subscriptions", "/api/v1/subscriptions/{id}/secret"];

/// A subscription as it is read. No query of this module but the renewal's names a
/// secret column.
const SUBSCRIPTIONS: &str = "
    SELECT s.id, s.name, s.url, s.filters, s.state, s.paused_reason, s.paused_at, s.created_at,
           s.secret_renewed_at, s.previous_secret_until,
           (SELECT COUNT(*) FROM delivery d
            WHERE d.subscription_id = s.id AND d.state = 'pending') AS pending,
           (SELECT COUNT(*) FROM delivery d
            WHERE d.subscription_id = s.id AND d.state = 'failed') AS failed,
           (SELECT MAX(d.delivered_at) FROM delivery d
            WHERE d.subscription_id = s.id) AS last_delivered_at
    FROM subscription s WHERE ($1::uuid IS NULL OR s.id = $1) ORDER BY s.created_at, s.id";

const DELIVERY: &str = "
    SELECT id, kind, event_id, position, type, subject, state, attempts, next_attempt_at,
           last_status, last_error, created_at, delivered_at
    FROM delivery
    WHERE subscription_id = $1 AND ($2::uuid IS NULL OR id = $2)
      AND ($3::text IS NULL OR state = $3) AND ($4::uuid IS NULL OR id < $4)
    ORDER BY id DESC LIMIT $5";

fn label(code: &str, label: impl Into<String>) -> api::Label {
    api::Label {
        code: code.to_owned(),
        label: label.into(),
    }
}

fn count(row: &PgRow, column: &str) -> ApiResult<u32> {
    Ok(u32::try_from(row.try_get::<i64, _>(column)?).unwrap_or(u32::MAX))
}

fn view(row: &PgRow, now: OffsetDateTime) -> ApiResult<api::Subscription> {
    let instant = |column: &str| row.try_get::<Option<OffsetDateTime>, _>(column);
    let reason: Option<String> = row.try_get("paused_reason")?;
    let reason = reason.as_deref().and_then(PauseReason::parse);
    let paused = reason
        .zip(instant("paused_at")?)
        .map(|(reason, at)| api::Paused {
            reason: label(reason.as_str(), reason.label()),
            at: rfc3339(at),
        });
    Ok(api::Subscription {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        url: row.try_get("url")?,
        filters: row.try_get("filters")?,
        state: if paused.is_some() {
            api::SubscriptionState::Paused
        } else {
            api::SubscriptionState::Active
        },
        paused,
        created_at: rfc3339(row.try_get("created_at")?),
        secret_renewed_at: instant("secret_renewed_at")?.map(rfc3339),
        previous_secret_until: instant("previous_secret_until")?
            .filter(|until| now < *until)
            .map(rfc3339),
        pending: count(row, "pending")?,
        failed: count(row, "failed")?,
        last_delivered_at: instant("last_delivered_at")?.map(rfc3339),
    })
}

async fn read(state: &AppState, conn: &mut PgConnection, id: Uuid) -> ApiResult<api::Subscription> {
    let row = sqlx::query(SUBSCRIPTIONS)
        .bind(Some(id))
        .fetch_optional(conn)
        .await?
        .ok_or_else(Problem::not_found)?;
    view(&row, state.clock.now())
}

fn error_label(error: Option<&str>, status: Option<u16>) -> Option<api::Label> {
    let error = error.and_then(DeliveryError::parse)?;
    Some(label(error.as_str(), error.label(status)))
}

fn delivery_view(row: &PgRow) -> ApiResult<api::Delivery> {
    let instant = |column: &str| row.try_get::<Option<OffsetDateTime>, _>(column);
    let status: Option<i16> = row.try_get("last_status")?;
    let status = status.and_then(|status| u16::try_from(status).ok());
    let error: Option<String> = row.try_get("last_error")?;
    Ok(api::Delivery {
        id: row.try_get("id")?,
        kind: match row.try_get::<String, _>("kind")?.as_str() {
            "replay" => api::DeliveryKind::Replay,
            "ping" => api::DeliveryKind::Ping,
            _ => api::DeliveryKind::Event,
        },
        event_id: row.try_get("event_id")?,
        position: row.try_get("position")?,
        event_type: row.try_get("type")?,
        subject: row.try_get("subject")?,
        state: match row.try_get::<String, _>("state")?.as_str() {
            "delivered" => api::DeliveryState::Delivered,
            "failed" => api::DeliveryState::Failed,
            _ => api::DeliveryState::Pending,
        },
        attempts: u32::try_from(row.try_get::<i16, _>("attempts")?).unwrap_or(0),
        next_attempt_at: instant("next_attempt_at")?.map(rfc3339),
        last_status: status,
        last_error: error_label(error.as_deref(), status),
        created_at: rfc3339(row.try_get("created_at")?),
        delivered_at: instant("delivered_at")?.map(rfc3339),
    })
}

async fn one_delivery(conn: &mut PgConnection, subscription: Uuid, id: Uuid) -> ApiResult<PgRow> {
    sqlx::query(DELIVERY)
        .bind(subscription)
        .bind(Some(id))
        .bind(None::<String>)
        .bind(None::<Uuid>)
        .bind(1_i64)
        .fetch_optional(conn)
        .await?
        .ok_or_else(Problem::not_found)
}

fn domain_fault(fault: outbound::AddressFault) -> AddressFault {
    match fault {
        outbound::AddressFault::NotHttps => AddressFault::NotHttps,
        outbound::AddressFault::Credentials => AddressFault::Credentials,
        outbound::AddressFault::NoHost => AddressFault::NoHost,
        outbound::AddressFault::NotPublic => AddressFault::NotPublic,
        outbound::AddressFault::TooLong => AddressFault::TooLong,
    }
}

/// What a subscription may be: a name, an address that passes the guard now, and
/// filters the service can evaluate, in the form they are stored.
async fn checked(
    state: &AppState,
    input: &api::SubscriptionInput,
) -> ApiResult<(String, serde_json::Value)> {
    let mut faults = Vec::new();
    let mut fault = |field: &str, code: &str, sentence: String| {
        faults.push(Fault {
            field: field.to_owned(),
            code: code.to_owned(),
            sentence,
        });
    };
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        fault("/name", "missing", explain::subscription_name_needed());
    } else if name.chars().count() > MAX_NAME_CHARS {
        fault("/name", "too-long", explain::limit(Limit::Name));
    } else if name.chars().any(char::is_control) {
        fault("/name", "invalid-text", explain::invalid_text("name"));
    }
    let mut parsed = Vec::new();
    if input.filters.is_empty() {
        fault(
            "/filters",
            "missing",
            explain::filters_needed(fieldlink_events::PREFIX),
        );
    } else if input.filters.len() > MAX_FILTERS {
        fault("/filters", "too-many", explain::limit(Limit::Filters));
    } else if serde_json::to_string(&input.filters).map_or(usize::MAX, |text| text.len())
        > MAX_FILTER_BYTES
    {
        fault("/filters", "too-large", explain::limit(Limit::FilterBytes));
    } else {
        for (index, filter) in input.filters.iter().enumerate() {
            match filters::parse(filter) {
                Ok(filter) => parsed.extend(filter),
                Err(refused) => fault(
                    &format!("/filters/{index}"),
                    "invalid-filter",
                    explain::filter_refused(refused),
                ),
            }
        }
    }
    if !faults.is_empty() {
        return Err(Problem::invalid(explain::subscription_invalid()).faults(faults));
    }
    if let Err(refused) = state.outbound.check_resolved(&input.url).await {
        let refused = domain_fault(refused);
        let detail = explain::subscription_address_refused();
        return Err(
            Problem::new(ProblemCode::AddressRefused, detail).faults(vec![Fault {
                field: "/url".to_owned(),
                code: refused.as_str().to_owned(),
                sentence: refused.sentence(),
            }]),
        );
    }
    Ok((name, filters::normalised(parsed)))
}

/// The position of the newest event: where a subscription begins, and begins again.
async fn newest(conn: &mut PgConnection) -> ApiResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM event")
            .fetch_one(conn)
            .await?,
    )
}

fn pair(path: Result<Path<(Uuid, Uuid)>, PathRejection>) -> ApiResult<(Uuid, Uuid)> {
    path.map(|Path(pair)| pair)
        .map_err(|_| Problem::not_found())
}

/// Lists the subscriptions.
#[utoipa::path(
    get, path = "/api/v1/subscriptions", operation_id = "subscription_list", tag = "subscriptions",
    responses(
        (status = 200, description = "The subscriptions, oldest first.", body = api::SubscriptionList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_list(
    State(state): State<AppState>,
    _: Coordinator,
) -> ApiResult<Json<api::SubscriptionList>> {
    let rows = sqlx::query(SUBSCRIPTIONS)
        .bind(None::<Uuid>)
        .fetch_all(&state.pool)
        .await?;
    let now = state.clock.now();
    let items = rows
        .iter()
        .map(|row| view(row, now))
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(api::SubscriptionList { items }))
}

/// Makes a subscription. It gets the events from now on.
#[utoipa::path(
    post, path = "/api/v1/subscriptions", operation_id = "subscription_create", tag = "subscriptions",
    request_body = api::SubscriptionInput,
    responses(
        (status = 201, description = "The subscription with its secret, shown this once: the answer is never stored, so an `Idempotency-Key` is ignored here and a repetition makes another subscription. `address-refused` for an address that is not allowed; `invalid-input` for a name or a pattern; `limit` beyond 20 subscriptions.", body = api::SubscriptionSecret),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_create(
    State(state): State<AppState>,
    _: Coordinator,
    ApiJson(request): ApiJson<api::SubscriptionInput>,
) -> ApiResult<(StatusCode, Json<api::SubscriptionSecret>)> {
    let (name, filters) = checked(&state, &request).await?;
    let secret = webhooks::new_secret().map_err(|_| Problem::internal())?;
    let mut tx = tx::begin(&state.pool).await?;
    // The table is held: two requests at once do not both find room.
    sqlx::query("LOCK TABLE subscription IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subscription")
        .fetch_one(&mut *tx)
        .await?;
    if usize::try_from(existing).unwrap_or(usize::MAX) >= MAX_SUBSCRIPTIONS {
        return Err(Problem::new(
            ProblemCode::Limit,
            explain::limit(Limit::Subscriptions),
        ));
    }
    let id = Uuid::now_v7();
    let cursor = newest(&mut tx).await?;
    sqlx::query(
        "INSERT INTO subscription (id, name, url, filters, secret, state, cursor, created_at)
         VALUES ($1, $2, $3, $4, $5, 'active', $6, $7)",
    )
    .bind(id)
    .bind(&name)
    .bind(&request.url)
    .bind(&filters)
    .bind(&secret)
    .bind(cursor)
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    let subscription = read(&state, &mut tx, id).await?;
    tx.commit().await?;
    tracing::info!(subscription_id = %id, "subscription made");
    let answer = api::SubscriptionSecret {
        subscription,
        secret,
    };
    Ok((StatusCode::CREATED, Json(answer)))
}

/// Reads a subscription.
#[utoipa::path(
    get, path = "/api/v1/subscriptions/{id}", operation_id = "subscription_read", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription.")),
    responses(
        (status = 200, description = "The subscription.", body = api::Subscription),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_read(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Subscription>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(read(&state, &mut conn, id).await?))
}

/// Changes a subscription's name, address and filters; its secret stays.
#[utoipa::path(
    put, path = "/api/v1/subscriptions/{id}", operation_id = "subscription_update", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription.")),
    request_body = api::SubscriptionInput,
    responses(
        (status = 200, description = "The changed subscription. Refusals as for making one.", body = api::Subscription),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_update(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::SubscriptionInput>,
) -> ApiResult<Json<api::Subscription>> {
    let mut conn = state.pool.acquire().await?;
    read(&state, &mut conn, id).await?;
    // No connection is held while a name is looked up.
    drop(conn);
    let (name, filters) = checked(&state, &request).await?;
    let mut conn = state.pool.acquire().await?;
    sqlx::query("UPDATE subscription SET name = $2, url = $3, filters = $4 WHERE id = $1")
        .bind(id)
        .bind(&name)
        .bind(&request.url)
        .bind(&filters)
        .execute(&mut *conn)
        .await?;
    Ok(Json(read(&state, &mut conn, id).await?))
}

/// Removes a subscription with its pending deliveries and its log.
#[utoipa::path(
    delete, path = "/api/v1/subscriptions/{id}", operation_id = "subscription_delete", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription.")),
    responses(
        (status = 204, description = "Removed."),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_delete(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
) -> ApiResult<StatusCode> {
    let removed = sqlx::query("DELETE FROM subscription WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if removed == 0 {
        return Err(Problem::not_found());
    }
    tracing::info!(subscription_id = %id, "subscription deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// Pauses a subscription: nothing is delivered and nothing collected.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/pause", operation_id = "subscription_pause", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The paused subscription. Pausing again changes nothing.", body = api::Subscription),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_pause(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::Subscription>> {
    let mut conn = state.pool.acquire().await?;
    sqlx::query(
        "UPDATE subscription SET state = 'paused', paused_reason = 'manual', paused_at = $2
         WHERE id = $1 AND state = 'active'",
    )
    .bind(id)
    .bind(state.clock.now())
    .execute(&mut *conn)
    .await?;
    Ok(Json(read(&state, &mut conn, id).await?))
}

/// Resumes a subscription: events flow from now on.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/resume", operation_id = "subscription_resume", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The active subscription. What was missed is sent with a replay. Resuming again changes nothing.", body = api::Subscription),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_resume(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::Subscription>> {
    let mut tx = tx::begin(&state.pool).await?;
    // It collected nothing while it stood: it begins again with the next event.
    let cursor = newest(&mut tx).await?;
    sqlx::query(
        "UPDATE subscription SET state = 'active', paused_reason = NULL, paused_at = NULL,
                                 cursor = $2
         WHERE id = $1 AND state = 'paused'",
    )
    .bind(id)
    .bind(cursor)
    .execute(&mut *tx)
    .await?;
    let subscription = read(&state, &mut tx, id).await?;
    tx.commit().await?;
    delivery::wake(&state);
    Ok(Json(subscription))
}

/// Renews a subscription's secret; the one before it signs for 24 hours more.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/secret", operation_id = "subscription_secret", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The subscription with its new secret, shown this once: the answer is never stored, so an `Idempotency-Key` is ignored here and a repetition renews again.", body = api::SubscriptionSecret),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_secret(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::SubscriptionSecret>> {
    let secret = webhooks::new_secret().map_err(|_| Problem::internal())?;
    let now = state.clock.now();
    let mut tx = tx::begin(&state.pool).await?;
    let renewed = sqlx::query(
        "UPDATE subscription SET previous_secret = secret, previous_secret_until = $3,
                                 secret = $2, secret_renewed_at = $4
         WHERE id = $1",
    )
    .bind(id)
    .bind(&secret)
    .bind(now + PREVIOUS_SIGNS)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if renewed == 0 {
        return Err(Problem::not_found());
    }
    let subscription = read(&state, &mut tx, id).await?;
    tx.commit().await?;
    tracing::info!(subscription_id = %id, "subscription secret renewed");
    Ok(Json(api::SubscriptionSecret {
        subscription,
        secret,
    }))
}

/// Sends one signed test event now, also to a paused subscription.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/ping", operation_id = "subscription_ping", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "What the receiver answered. The test event is in the delivery log and never in the event log.", body = api::PingResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_ping(
    State(state): State<AppState>,
    _: Coordinator,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::PingResult>> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let to = delivery::receiver(&mut conn, id, now)
        .await?
        .ok_or_else(Problem::not_found)?;
    // A test event is in the delivery log and never in the event log.
    let event = StoredEvent {
        id: Uuid::now_v7(),
        seq: 0,
        source: state.source(),
        kind: kinds::TEST_PING.as_str().to_owned(),
        dataschema: kinds::TEST_PING.dataschema().to_owned(),
        classification: kinds::TEST_PING.classification(),
        personal: kinds::TEST_PING.personal_data(),
        // The subscription is the aggregate a ping is about.
        subject: id.to_string(),
        time: now,
        job_id: None,
        job_seq: None,
        data: serde_json::json!({}),
        correlation: by.correlation,
        causation: None,
        authtype: by.actor.authtype().to_owned(),
        authid: by.actor.authid(),
    };
    let body = event.envelope().to_string();
    drop(conn);
    // Sent first and written down finished: a row that waited would wait for good.
    let tried = delivery::send(&state, &to, event.id, &body).await;
    let delivery_id = delivery::record_ping(&state, id, &event, &body, tried).await?;
    Ok(Json(api::PingResult {
        delivered: tried.error.is_none(),
        status: tried.status,
        duration_ms: u32::try_from(tried.duration_ms).unwrap_or(0),
        error: tried
            .error
            .map(|error| label(error.as_str(), error.label(tried.status))),
        delivery_id,
    }))
}

/// Lists a subscription's deliveries, newest first.
#[utoipa::path(
    get, path = "/api/v1/subscriptions/{id}/deliveries", operation_id = "delivery_list", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), api::DeliveryQuery),
    responses(
        (status = 200, description = "A page of deliveries. The log reaches back 30 days.", body = api::DeliveryList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn delivery_list(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiQuery(query): ApiQuery<api::DeliveryQuery>,
) -> ApiResult<Json<api::DeliveryList>> {
    let unreadable = || Problem::invalid(explain::unreadable_query());
    let limit = page_size(query.limit)?;
    let known = ["pending", "delivered", "failed"];
    if query
        .state
        .as_deref()
        .is_some_and(|state| !known.contains(&state))
    {
        return Err(unreadable());
    }
    let before = match query.cursor.as_deref() {
        None => None,
        Some(cursor) => Some(Uuid::parse_str(cursor).map_err(|_| unreadable())?),
    };
    let mut conn = state.pool.acquire().await?;
    read(&state, &mut conn, id).await?;
    let rows = sqlx::query(DELIVERY)
        .bind(id)
        .bind(None::<Uuid>)
        .bind(query.state)
        .bind(before)
        .bind(limit + 1)
        .fetch_all(&mut *conn)
        .await?;
    let mut items = rows
        .iter()
        .map(delivery_view)
        .collect::<ApiResult<Vec<_>>>()?;
    let size = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = items.len() > size;
    items.truncate(size);
    let next_cursor = items
        .last()
        .filter(|_| more)
        .map(|last| last.id.to_string());
    Ok(Json(api::DeliveryList { items, next_cursor }))
}

/// Reads a delivery with its attempts.
#[utoipa::path(
    get, path = "/api/v1/subscriptions/{id}/deliveries/{delivery_id}", operation_id = "delivery_read", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), ("delivery_id" = Uuid, Path, description = "The delivery.")),
    responses(
        (status = 200, description = "The delivery and every attempt: time, status, duration and error.", body = api::DeliveryDetail),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn delivery_read(
    State(state): State<AppState>,
    _: Coordinator,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<api::DeliveryDetail>> {
    let (id, delivery_id) = pair(path)?;
    let mut conn = state.pool.acquire().await?;
    let row = one_delivery(&mut conn, id, delivery_id).await?;
    let tries = sqlx::query(
        "SELECT number, at, status, duration_ms, error FROM delivery_attempt
         WHERE delivery_id = $1 ORDER BY number",
    )
    .bind(delivery_id)
    .fetch_all(&mut *conn)
    .await?;
    let tries = tries
        .iter()
        .map(|row| {
            let status: Option<i16> = row.try_get("status")?;
            let status = status.and_then(|status| u16::try_from(status).ok());
            let error: Option<String> = row.try_get("error")?;
            Ok(api::DeliveryTry {
                number: u32::try_from(row.try_get::<i16, _>("number")?).unwrap_or(0),
                at: rfc3339(row.try_get("at")?),
                status,
                duration_ms: u32::try_from(row.try_get::<i32, _>("duration_ms")?).unwrap_or(0),
                error: error_label(error.as_deref(), status),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(api::DeliveryDetail {
        delivery: delivery_view(&row)?,
        tries,
    }))
}

/// Sends a delivery's event again, as a new delivery.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/deliveries/{delivery_id}/redeliver", operation_id = "delivery_redeliver", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), ("delivery_id" = Uuid, Path, description = "The delivery."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The new delivery, of kind `replay`, with the same `webhook-id`. `wrong-state` for a test event, which is sent anew with a ping.", body = api::Delivery),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn delivery_redeliver(
    State(state): State<AppState>,
    _: Coordinator,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::Delivery>> {
    let (id, delivery_id) = pair(path)?;
    let mut conn = state.pool.acquire().await?;
    let row = one_delivery(&mut conn, id, delivery_id).await?;
    // A test event has no place in the order of events and must never count
    // against the subscription.
    if row.try_get::<String, _>("kind")? == "ping" {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::ping_not_redelivered(),
        ));
    }
    let again = Uuid::now_v7();
    // The same event with the same bytes: a receiver knows it by its id.
    sqlx::query(
        "INSERT INTO delivery (id, subscription_id, kind, event_id, position, type, subject, body,
                               state, next_attempt_at, created_at)
         SELECT $3, subscription_id, 'replay', event_id, position, type, subject, body,
                'pending', $4, $4
         FROM delivery WHERE subscription_id = $1 AND id = $2",
    )
    .bind(id)
    .bind(delivery_id)
    .bind(again)
    .bind(state.clock.now())
    .execute(&mut *conn)
    .await?;
    let row = one_delivery(&mut conn, id, again).await?;
    delivery::wake(&state);
    Ok(Json(delivery_view(&row)?))
}

/// Sends again every stored event after a position that the subscription matches.
#[utoipa::path(
    post, path = "/api/v1/subscriptions/{id}/replay", operation_id = "subscription_replay", tag = "subscriptions",
    params(("id" = Uuid, Path, description = "The subscription."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::ReplayRequest,
    responses(
        (status = 200, description = "How many deliveries were made. `limit` beyond 10,000 events.", body = api::ReplayResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn subscription_replay(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::ReplayRequest>,
) -> ApiResult<Json<api::ReplayResult>> {
    if request.after < 0 {
        return Err(Problem::invalid(explain::not_a_position()));
    }
    let mut tx = tx::begin(&state.pool).await?;
    let subscription = read(&state, &mut tx, id).await?;
    let wanted = filters::stored(&subscription.filters);
    let mut matching: Vec<StoredEvent> = Vec::new();
    let mut after = request.after;
    loop {
        let page = events::page(&state.pool, after, 1000).await?;
        let Some(last) = page.last() else { break };
        after = last.seq;
        matching.extend(
            page.into_iter()
                .filter(|event| filters::matches(wanted.as_ref(), event)),
        );
        if matching.len() > MAX_REPLAY_EVENTS {
            return Err(Problem::new(
                ProblemCode::Limit,
                explain::limit(Limit::ReplayEvents),
            ));
        }
    }
    let now = state.clock.now();
    let mut enqueued = 0;
    for chunk in matching.chunks(500) {
        let events: Vec<&StoredEvent> = chunk.iter().collect();
        enqueued += delivery::insert(&mut tx, id, "replay", &events, now).await?;
    }
    tx.commit().await?;
    delivery::wake(&state);
    Ok(Json(api::ReplayResult {
        enqueued: u32::try_from(enqueued).unwrap_or(u32::MAX),
    }))
}
