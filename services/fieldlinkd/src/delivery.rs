//! Deliveries to subscribers: the events a subscription matches are queued in the
//! order of the log and sent, signed, until the receiver takes them or the schedule
//! ends. Nothing of a receiver's answer is kept but its status.

use std::sync::Arc;
use std::time::Instant;

use crate::filters;
use fieldlink_core::DeliveryError;
use fieldlink_core::subscription::PauseReason;
use fieldlink_service::events::{self, StoredEvent};
use fieldlink_service::{outbound, tx, webhooks};
use sqlx::{PgConnection, Row as _};
use time::format_description::well_known::Rfc2822;
use time::{Duration, OffsetDateTime};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::state::{ApiResult, AppState};

/// One process queues at a time.
const ENQUEUE_LOCK: i64 = 0x6669_656c_6465_0002;
/// The events one step reads for a subscription.
const PAGE: i64 = 500;
/// The waits after a failed attempt, in seconds: the tenth attempt is the last.
const SCHEDULE: [i64; 9] = [
    5,
    5 * 60,
    30 * 60,
    2 * 3600,
    5 * 3600,
    10 * 3600,
    14 * 3600,
    20 * 3600,
    24 * 3600,
];
/// The attempts a delivery gets.
const MAX_ATTEMPTS: i16 = 10;
/// How long an attempt holds its delivery: longer than a request may take, so that
/// a delivery whose process stopped is tried again and no other is sent twice.
const LEASE: Duration = Duration::seconds(60);
/// The longest wait a receiver may ask for.
const MAX_RETRY_AFTER: Duration = Duration::hours(24);
/// The requests at a time to one subscription, and in all.
const PER_SUBSCRIPTION: usize = 2;
pub const OVERALL: usize = 16;
/// What is read of an answer, at most, before it is dropped.
const ANSWER_BYTES: u64 = 1024;
/// The deliveries one look at a subscription takes.
const BATCH: i64 = 64;
/// How long a finished delivery stays in the log.
const KEPT: Duration = Duration::days(30);

/// The backlog on `/metrics`: deliveries queued for an active subscription and not
/// yet taken. The pending rows are few and indexed by `delivery_due`.
pub const BACKLOG: fieldlink_service::ops::GaugeQuery = fieldlink_service::ops::GaugeQuery {
    name: "fieldlink_delivery_backlog",
    help: "Deliveries queued for an active subscription and not yet taken.",
    sql: "SELECT count(*) FROM delivery d JOIN subscription s ON s.id = d.subscription_id \
          WHERE d.state = 'pending' AND s.state = 'active'",
};

/// Has the deliveries looked at now instead of at the next tick.
pub fn wake(state: &AppState) {
    state.deliveries.notify_one();
}

/// The envelope of an event as it is sent: the bytes `GET /api/v1/events` gives.
pub fn body(event: &StoredEvent) -> String {
    event.envelope().to_string()
}

/// Queues, for every active subscription, the events after its cursor that it
/// matches. Skipped when another process is at it.
async fn enqueue(state: &AppState) -> ApiResult<()> {
    let mut tx = tx::begin(&state.pool).await?;
    let alone: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
        .bind(ENQUEUE_LOCK)
        .fetch_one(&mut *tx)
        .await?;
    if !alone {
        return Ok(());
    }
    let subscriptions = sqlx::query(
        "SELECT id, filters, cursor FROM subscription WHERE state = 'active' ORDER BY id FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    let now = state.clock.now();
    for subscription in &subscriptions {
        let id: Uuid = subscription.try_get("id")?;
        let wanted = filters::stored(&subscription.try_get("filters")?);
        if wanted.is_none() {
            // Fail closed: a filter the kit no longer reads matches nothing.
            tracing::error!(subscription_id = %id, "the subscription's filters do not parse");
        }
        let mut cursor: i64 = subscription.try_get("cursor")?;
        loop {
            let page = events::page(&state.pool, cursor, PAGE).await?;
            let Some(last) = page.last() else { break };
            cursor = last.seq;
            let matching: Vec<&StoredEvent> = page
                .iter()
                .filter(|event| filters::matches(wanted.as_ref(), event))
                .collect();
            insert(&mut tx, id, "event", &matching, now).await?;
            if i64::try_from(page.len()).unwrap_or(0) < PAGE {
                break;
            }
        }
        sqlx::query("UPDATE subscription SET cursor = $2 WHERE id = $1")
            .bind(id)
            .bind(cursor)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Writes one pending delivery per event, due now. An event is queued once as
/// `event`; a `replay` is a delivery of its own.
pub async fn insert(
    conn: &mut PgConnection,
    subscription: Uuid,
    kind: &str,
    events: &[&StoredEvent],
    now: OffsetDateTime,
) -> ApiResult<u64> {
    if events.is_empty() {
        return Ok(0);
    }
    let ids: Vec<Uuid> = events.iter().map(|_| Uuid::now_v7()).collect();
    let event_ids: Vec<Uuid> = events.iter().map(|event| event.id).collect();
    let positions: Vec<i64> = events.iter().map(|event| event.seq).collect();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    let subjects: Vec<&str> = events.iter().map(|event| event.subject.as_str()).collect();
    let bodies: Vec<String> = events.iter().map(|event| body(event)).collect();
    let made = sqlx::query(
        "INSERT INTO delivery (id, subscription_id, kind, event_id, position, type, subject, body,
                               state, next_attempt_at, created_at)
         SELECT u.id, $1, $2, u.event_id, u.position, u.type, u.subject, u.body, 'pending', $3, $3
         FROM UNNEST($4::uuid[], $5::uuid[], $6::bigint[], $7::text[], $8::text[], $9::text[])
              WITH ORDINALITY AS u(id, event_id, position, type, subject, body, ord)
         ORDER BY u.ord
         ON CONFLICT (subscription_id, event_id) WHERE kind = 'event' DO NOTHING",
    )
    .bind(subscription)
    .bind(kind)
    .bind(now)
    .bind(&ids)
    .bind(&event_ids)
    .bind(&positions)
    .bind(&kinds)
    .bind(&subjects)
    .bind(&bodies)
    .execute(conn)
    .await?;
    Ok(made.rows_affected())
}

/// What became of one request.
#[derive(Debug, Clone, Copy)]
pub struct Tried {
    /// The receiver's status, if it answered.
    pub status: Option<u16>,
    /// Why the attempt failed; `None` for a delivery.
    pub error: Option<DeliveryError>,
    /// How long it took.
    pub duration_ms: i32,
    /// The wait the receiver asked for.
    retry_after: Option<Duration>,
}

/// What an attempt needs of its subscription.
#[derive(Debug, Clone)]
pub struct Receiver {
    /// The address.
    pub url: String,
    /// The secret, and the one before it while it still signs.
    pub secrets: Vec<String>,
}

/// The receiver a subscription is now. Besides the answers that show a secret once
/// and the receiver of development mode, which verifies with it, this is the one
/// read of a secret.
pub async fn receiver(
    conn: &mut PgConnection,
    subscription: Uuid,
    now: OffsetDateTime,
) -> ApiResult<Option<Receiver>> {
    let row = sqlx::query(
        "SELECT url, secret, previous_secret, previous_secret_until FROM subscription WHERE id = $1",
    )
    .bind(subscription)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let mut secrets: Vec<String> = vec![row.try_get("secret")?];
    let until: Option<OffsetDateTime> = row.try_get("previous_secret_until")?;
    let previous: Option<String> = row.try_get("previous_secret")?;
    if let Some(previous) = previous.filter(|_| until.is_some_and(|until| now < until)) {
        secrets.push(previous);
    }
    Ok(Some(Receiver {
        url: row.try_get("url")?,
        secrets,
    }))
}

fn retry_after(value: &str, now: OffsetDateTime) -> Option<Duration> {
    let value = value.trim();
    let wait = match value.parse::<i64>() {
        Ok(seconds) => Duration::seconds(seconds),
        Err(_) => OffsetDateTime::parse(value, &Rfc2822).ok()? - now,
    };
    Some(wait.clamp(Duration::ZERO, MAX_RETRY_AFTER))
}

/// Sends one envelope, signed, to an address that passes the guard now. No request
/// leaves for an address that does not.
pub async fn send(state: &AppState, to: &Receiver, event_id: Uuid, body: &str) -> Tried {
    let started = Instant::now();
    let tried = |status: Option<u16>, error: Option<DeliveryError>, wait: Option<Duration>| Tried {
        status,
        error,
        duration_ms: i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX),
        retry_after: wait,
    };
    let now = state.clock.now();
    let id = event_id.to_string();
    let secrets: Vec<&str> = to.secrets.iter().map(String::as_str).collect();
    let signature = webhooks::header(&secrets, &id, now.unix_timestamp(), body.as_bytes());
    let (Ok(target), Some(signature)) = (state.outbound.check(&to.url), signature) else {
        return tried(None, Some(DeliveryError::AddressRefused), None);
    };
    let request = state
        .outbound
        .client(&target)
        .post(target.url.clone())
        .header(
            "content-type",
            "application/cloudevents+json; charset=utf-8",
        )
        .header("webhook-id", id)
        .header("webhook-timestamp", now.unix_timestamp().to_string())
        .header("webhook-signature", signature)
        .body(body.to_owned());
    match request.send().await {
        Ok(mut response) => {
            let status = response.status();
            let wait = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .filter(|_| matches!(status.as_u16(), 429 | 503))
                .and_then(|value| retry_after(value, now));
            // A short answer is read, so that the connection ends well, and dropped.
            // One that is longer, or does not say how long it is, is not read at all.
            if response
                .content_length()
                .is_some_and(|length| length <= ANSWER_BYTES)
            {
                while let Ok(Some(_)) = response.chunk().await {}
            }
            let error = match status.as_u16() {
                200..=299 => None,
                410 => Some(DeliveryError::Gone),
                300..=399 => Some(DeliveryError::Redirect),
                _ => Some(DeliveryError::Status),
            };
            tried(Some(status.as_u16()), error, wait)
        }
        Err(error) => {
            let kind = if outbound::is_refused(&error) {
                DeliveryError::AddressRefused
            } else if error.is_timeout() {
                DeliveryError::Timeout
            } else if outbound::is_tls(&error) {
                DeliveryError::Tls
            } else {
                DeliveryError::Connect
            };
            tried(None, Some(kind), None)
        }
    }
}

/// The wait after the `attempt`-th failure: the schedule's step, lengthened by up
/// to a tenth that the delivery's id decides, and no shorter than the receiver
/// asked.
fn wait_after(attempt: i16, delivery: Uuid, asked: Option<Duration>) -> Duration {
    let step = usize::try_from(attempt.saturating_sub(1)).unwrap_or(0);
    let seconds = SCHEDULE[step.min(SCHEDULE.len() - 1)];
    let share = i64::try_from(delivery.as_u128() % 1001).unwrap_or(0);
    let wait = Duration::milliseconds(seconds * 1000 + seconds * share / 10);
    asked.map_or(wait, |asked| wait.max(asked))
}

/// Writes down what an attempt gave: the try, and the delivery delivered, waiting
/// for its next attempt, or failed. A `410` and the last failed attempt pause the
/// subscription.
pub async fn record(state: &AppState, delivery: Uuid, tried: Tried) -> ApiResult<()> {
    let mut tx = tx::begin(&state.pool).await?;
    // A subscription that was deleted meanwhile took its deliveries with it.
    let row =
        sqlx::query("SELECT subscription_id, attempts FROM delivery WHERE id = $1 FOR UPDATE")
            .bind(delivery)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(row) = row else { return Ok(()) };
    let subscription: Uuid = row.try_get("subscription_id")?;
    let attempt = row.try_get::<i16, _>("attempts")?.saturating_add(1);
    let now = state.clock.now();
    sqlx::query(
        "INSERT INTO delivery_attempt (id, delivery_id, number, at, status, duration_ms, error)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(delivery)
    .bind(attempt)
    .bind(now)
    .bind(tried.status.map(i16::try_from).and_then(Result::ok))
    .bind(tried.duration_ms)
    .bind(tried.error.map(DeliveryError::as_str))
    .execute(&mut *tx)
    .await?;
    let gone = tried.error == Some(DeliveryError::Gone);
    let last = gone || attempt >= MAX_ATTEMPTS;
    let (to, next) = match tried.error {
        None => ("delivered", None),
        Some(_) if last => ("failed", None),
        Some(_) => (
            "pending",
            Some(now + wait_after(attempt, delivery, tried.retry_after)),
        ),
    };
    sqlx::query(
        "UPDATE delivery SET state = $2, attempts = $3, next_attempt_at = $4, last_status = $5,
                             last_error = $6, delivered_at = $7
         WHERE id = $1",
    )
    .bind(delivery)
    .bind(to)
    .bind(attempt)
    .bind(next)
    .bind(tried.status.map(i16::try_from).and_then(Result::ok))
    .bind(tried.error.map(DeliveryError::as_str))
    .bind(tried.error.is_none().then_some(now))
    .execute(&mut *tx)
    .await?;
    if to == "failed" {
        let reason = if gone {
            PauseReason::Gone
        } else {
            PauseReason::Exhausted
        };
        sqlx::query(
            "UPDATE subscription SET state = 'paused', paused_reason = $2, paused_at = $3
             WHERE id = $1 AND state = 'active'",
        )
        .bind(subscription)
        .bind(reason.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tracing::warn!(subscription_id = %subscription, reason = reason.as_str(), "subscription paused");
    }
    tx.commit().await?;
    tracing::info!(
        delivery_id = %delivery,
        subscription_id = %subscription,
        attempt,
        status = tried.status,
        error = tried.error.map(DeliveryError::as_str),
        ms = tried.duration_ms,
        "delivery tried"
    );
    Ok(())
}

/// One attempt of a due delivery: takes it for the length of a request, sends it
/// and writes down what came of it.
async fn attempt(state: &AppState, delivery: Uuid) -> ApiResult<()> {
    let now = state.clock.now();
    let row = sqlx::query(
        "UPDATE delivery SET next_attempt_at = $2
         WHERE id = $1 AND state = 'pending' AND next_attempt_at <= $3
         RETURNING subscription_id, event_id, body",
    )
    .bind(delivery)
    .bind(now + LEASE)
    .bind(now)
    .fetch_optional(&state.pool)
    .await?;
    // Somebody else has it, or it is done.
    let Some(row) = row else { return Ok(()) };
    let mut conn = state.pool.acquire().await?;
    let to = receiver(&mut conn, row.try_get("subscription_id")?, now).await?;
    drop(conn);
    let Some(to) = to else { return Ok(()) };
    let body: String = row.try_get("body")?;
    let tried = send(state, &to, row.try_get("event_id")?, &body).await;
    record(state, delivery, tried).await
}

/// Writes a test event that was sent into the delivery log, finished: the one try
/// it gets, delivered or failed. It never waits, so it is never sent again and
/// pauses nothing.
pub async fn record_ping(
    state: &AppState,
    subscription: Uuid,
    event: &StoredEvent,
    body: &str,
    tried: Tried,
) -> ApiResult<Uuid> {
    let (id, now) = (Uuid::now_v7(), state.clock.now());
    let status = tried.status.map(i16::try_from).and_then(Result::ok);
    let error = tried.error.map(DeliveryError::as_str);
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query(
        "INSERT INTO delivery (id, subscription_id, kind, event_id, type, body, state, attempts,
                               last_status, last_error, created_at, delivered_at)
         VALUES ($1, $2, 'ping', $3, $4, $5, $6, 1, $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(subscription)
    .bind(event.id)
    .bind(&event.kind)
    .bind(body)
    .bind(if tried.error.is_none() {
        "delivered"
    } else {
        "failed"
    })
    .bind(status)
    .bind(error)
    .bind(event.time)
    .bind(tried.error.is_none().then_some(now))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO delivery_attempt (id, delivery_id, number, at, status, duration_ms, error)
         VALUES ($1, $2, 1, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(now)
    .bind(status)
    .bind(tried.duration_ms)
    .bind(error)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// The deliveries of one subscription that are due, if it is active: none while an
/// earlier delivery of the same subject still waits.
async fn due(state: &AppState, subscription: Uuid) -> ApiResult<Vec<Uuid>> {
    let rows = sqlx::query_scalar(
        "SELECT d.id FROM delivery d
         JOIN subscription s ON s.id = d.subscription_id
         WHERE d.subscription_id = $2 AND d.state = 'pending' AND d.kind <> 'ping'
           AND d.next_attempt_at <= $1 AND s.state = 'active'
           AND NOT EXISTS (
               SELECT 1 FROM delivery e
               WHERE e.subscription_id = d.subscription_id AND e.state = 'pending'
                 AND e.kind <> 'ping' AND e.subject = d.subject
                 AND (e.position < d.position OR (e.position = d.position AND e.id < d.id)))
         ORDER BY d.position, d.id LIMIT $3",
    )
    .bind(state.clock.now())
    .bind(subscription)
    .bind(BATCH)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows)
}

/// The active subscriptions that have a delivery due.
async fn waiting(state: &AppState) -> ApiResult<Vec<Uuid>> {
    let rows = sqlx::query_scalar(
        "SELECT s.id FROM subscription s
         WHERE s.state = 'active' AND EXISTS (
             SELECT 1 FROM delivery d
             WHERE d.subscription_id = s.id AND d.state = 'pending' AND d.kind <> 'ping'
               AND d.next_attempt_at <= $1)
         ORDER BY s.id",
    )
    .bind(state.clock.now())
    .fetch_all(&state.pool)
    .await?;
    Ok(rows)
}

/// Takes a subscription for sending off the list when its sending ends, however
/// it ends.
struct Sending {
    state: AppState,
    subscription: Uuid,
}

impl Drop for Sending {
    fn drop(&mut self) {
        if let Ok(mut sending) = self.state.sending.lock() {
            sending.remove(&self.subscription);
        }
    }
}

/// Sends what is due to one subscription, two requests at a time, until nothing is
/// due: a delivery that waited behind an earlier one of its subject follows it.
async fn send_to(sending: Sending) {
    let (state, subscription) = (&sending.state, sending.subscription);
    let own = Arc::new(Semaphore::new(PER_SUBSCRIPTION));
    // Bounded: it ends even if deliveries keep becoming due.
    for _ in 0..64 {
        let batch = match due(state, subscription).await {
            Ok(batch) if !batch.is_empty() => batch,
            Ok(_) => break,
            Err(_) => {
                tracing::error!(subscription_id = %subscription, "deliveries could not be read");
                break;
            }
        };
        let mut running = JoinSet::new();
        for delivery in batch {
            let (own, state) = (own.clone(), state.clone());
            running.spawn(async move {
                // Its own two first: a subscription that waits holds none of the
                // sixteen that all share.
                let Ok(_own) = own.acquire().await else {
                    return;
                };
                let Ok(_overall) = state.requests.acquire().await else {
                    return;
                };
                if attempt(&state, delivery).await.is_err() {
                    tracing::error!(delivery_id = %delivery, "delivery attempt failed");
                }
            });
        }
        while running.join_next().await.is_some() {}
    }
}

/// Starts the sending for every subscription that has something due and is not
/// being sent to already, each on a task of its own: a receiver that does not
/// answer delays nobody else's deliveries.
async fn send_due(state: &AppState) -> ApiResult<Vec<tokio::task::JoinHandle<()>>> {
    let mut started = Vec::new();
    for subscription in waiting(state).await? {
        let free = state
            .sending
            .lock()
            .is_ok_and(|mut sending| sending.insert(subscription));
        if free {
            let sending = Sending {
                state: state.clone(),
                subscription,
            };
            started.push(tokio::spawn(send_to(sending)));
        }
    }
    Ok(started)
}

/// Removes the finished deliveries that are older than 30 days, with their tries.
async fn purge(state: &AppState) -> ApiResult<()> {
    sqlx::query("SELECT purge_deliveries($1)")
        .bind(state.clock.now() - KEPT)
        .execute(&state.pool)
        .await?;
    Ok(())
}

/// One pass without waiting for an answer: queue, start the sending, purge. Safe
/// to run again at any time and from several processes. Answers what it started.
pub async fn start(state: &AppState) -> Vec<tokio::task::JoinHandle<()>> {
    if enqueue(state).await.is_err() {
        tracing::error!(pass = "delivery-queue", "pass failed");
    }
    let started = send_due(state).await.unwrap_or_else(|_| {
        tracing::error!(pass = "delivery", "pass failed");
        Vec::new()
    });
    if purge(state).await.is_err() {
        tracing::error!(pass = "delivery-purge", "pass failed");
    }
    started
}

/// One pass, and the end of the sending it started.
pub async fn run(state: &AppState) {
    for sending in start(state).await {
        let _ = sending.await;
    }
}

/// Starts a pass whenever an event was written, and every few seconds for the
/// deliveries whose next attempt has come. It never waits for a receiver, so an
/// event written meanwhile is on its way with the next pass.
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let tick = tokio::time::sleep(std::time::Duration::from_secs(5));
            tokio::select! {
                () = state.deliveries.notified() => {}
                () = tick => {}
            }
            start(&state).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn the_waits_follow_the_schedule_with_up_to_a_tenth_more() {
        let none = Uuid::from_u128(0);
        let most = Uuid::from_u128(1000);
        let expected = [5, 300, 1800, 7200, 18000, 36000, 50400, 72000, 86400];
        for (attempt, seconds) in (1..).zip(expected) {
            assert_eq!(wait_after(attempt, none, None), Duration::seconds(seconds));
            let longest = wait_after(attempt, most, None);
            assert_eq!(longest, Duration::milliseconds(seconds * 1100));
        }
        // The same delivery waits the same every time; another one differently.
        let id = Uuid::from_u128(417);
        assert_eq!(wait_after(2, id, None), wait_after(2, id, None));
        assert_ne!(wait_after(2, id, None), wait_after(2, none, None));
        // A receiver's wait holds when it is longer.
        let asked = Some(Duration::minutes(10));
        assert_eq!(wait_after(1, none, asked), Duration::minutes(10));
        assert_eq!(wait_after(3, none, asked), Duration::minutes(30));
        // Ten attempts over about three days and three hours.
        let all: i64 = expected.iter().sum();
        assert!((75 * 3600..76 * 3600).contains(&all));
    }

    #[test]
    fn a_receivers_wait_is_seconds_or_a_date_and_at_most_a_day() {
        let now = datetime!(2026-11-24 09:00:00 UTC);
        assert_eq!(retry_after("600", now), Some(Duration::minutes(10)));
        assert_eq!(retry_after(" 0 ", now), Some(Duration::ZERO));
        assert_eq!(retry_after("-5", now), Some(Duration::ZERO));
        assert_eq!(retry_after("999999999", now), Some(Duration::hours(24)));
        assert_eq!(
            retry_after("Tue, 24 Nov 2026 09:10:00 GMT", now),
            Some(Duration::minutes(10))
        );
        assert_eq!(
            retry_after("Mon, 23 Nov 2026 09:10:00 GMT", now),
            Some(Duration::ZERO)
        );
        assert_eq!(retry_after("soon", now), None);
    }
}
