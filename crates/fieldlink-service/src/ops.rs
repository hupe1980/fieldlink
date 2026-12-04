//! The operations listener: `/livez`, `/readyz` and `/metrics`, never on the public port.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use sqlx::PgPool;

use crate::health;
use crate::metrics::{self, Gauge};

/// A gauge whose value one SQL query returns as a `bigint` at scrape time.
#[derive(Debug, Clone, Copy)]
pub struct GaugeQuery {
    /// The metric name.
    pub name: &'static str,
    /// The `# HELP` text.
    pub help: &'static str,
    /// The query.
    pub sql: &'static str,
}

#[derive(Clone)]
struct Ops {
    pool: PgPool,
    gauges: Arc<[GaugeQuery]>,
}

/// The router of the operations listener.
pub fn router(pool: PgPool, gauges: &[GaugeQuery]) -> Router {
    Router::new()
        .route("/livez", get(|| async { health::live() }))
        .route("/readyz", get(ready))
        .route("/metrics", get(scrape))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .with_state(Ops {
            pool,
            gauges: gauges.into(),
        })
}

async fn ready(State(ops): State<Ops>) -> Response {
    health::ready(State(ops.pool)).await
}

async fn scrape(State(ops): State<Ops>) -> Response {
    let mut gauges = Vec::with_capacity(ops.gauges.len());
    for gauge in ops.gauges.iter() {
        // A gauge the database cannot answer is left out; `/readyz` says why.
        match sqlx::query_scalar::<_, i64>(gauge.sql)
            .fetch_one(&ops.pool)
            .await
        {
            Ok(value) => gauges.push(Gauge {
                name: gauge.name,
                help: gauge.help,
                value,
            }),
            // Logged by kind and SQLSTATE, as every database error is.
            Err(error) => drop(crate::Problem::from(error)),
        }
    }
    (
        [(header::CONTENT_TYPE, metrics::CONTENT_TYPE)],
        metrics::global().render(&gauges),
    )
        .into_response()
}
