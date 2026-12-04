//! What time does on its own: deadlines lapse, old uploads and keys go, links end, mail and
//! deliveries leave.

use std::time::Duration;

use fieldlink_service::idempotency;

use crate::state::AppState;
use crate::{acceptance, arrivals, delivery, firm, packages, statements};

/// What time does besides the deliveries. Each pass is safe to run again at any time.
async fn timed(state: &AppState) {
    if state.clock.refresh(&state.pool).await.is_err() {
        tracing::error!(pass = "clock", "pass failed");
    }
    if packages::lapse(state).await.is_err() {
        tracing::error!(pass = "deadline", "pass failed");
    }
    if acceptance::lapse(state).await.is_err() {
        tracing::error!(pass = "acceptance", "pass failed");
    }
    if statements::seal(state).await.is_err() {
        tracing::error!(pass = "seal", "pass failed");
    }
    if arrivals::purge(state).await.is_err() {
        tracing::error!(pass = "arrivals", "pass failed");
    }
    if idempotency::purge(&state.pool, &state.clock).await.is_err() {
        tracing::error!(pass = "idempotency", "pass failed");
    }
    if firm::end_links(state).await.is_err() {
        tracing::error!(pass = "links", "pass failed");
    }
    if let Some(sender) = &state.sender
        && sender.send_pending(state).await.is_err()
    {
        tracing::error!(pass = "mail", "pass failed");
    }
}

/// Runs every pass once, to the end of the deliveries it started.
pub async fn run(state: &AppState) {
    timed(state).await;
    delivery::run(state).await;
}

/// Runs the passes every half minute until the process stops. A receiver that
/// does not answer holds no pass up: the deliveries are started, not awaited.
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            timed(&state).await;
            delivery::start(&state).await;
        }
    })
}
