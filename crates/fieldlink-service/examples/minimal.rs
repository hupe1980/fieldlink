//! A daemon on the kit: a public port that refuses as RFC 9457 problems, and the
//! operations listener with its probes and metrics on another port.
//!
//! `DATABASE_URL=postgres://… cargo run -p fieldlink-service --example minimal`,
//! then `curl -i 127.0.0.1:8080/nothing` and `curl 127.0.0.1:8081/readyz`;
//! `LISTEN` and `OPS_LISTEN` move the ports.

use axum::Router;
use axum::routing::get;
use fieldlink_service::ops::{self, GaugeQuery};
use fieldlink_service::{Problem, shutdown, telemetry};
use sqlx::postgres::PgPoolOptions;

/// A gauge read from the database at scrape time.
const GAUGES: &[GaugeQuery] = &[GaugeQuery {
    name: "example_connections",
    help: "Connections to the database.",
    sql: "SELECT count(*)::bigint FROM pg_stat_activity",
}];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let telemetry = telemetry::init("info");
    let url = std::env::var("DATABASE_URL")?;
    // Lazy: `/readyz` says when the database is away, the process keeps running.
    let pool = PgPoolOptions::new().max_connections(2).connect_lazy(&url)?;

    let app = Router::new()
        .route("/hello", get(|| async { "Hallo" }))
        .fallback(|| async { Problem::not_found() })
        .layer(axum::middleware::from_fn(telemetry::request_log));
    let address = |name, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let public = tokio::net::TcpListener::bind(address("LISTEN", "127.0.0.1:8080")).await?;
    let operations = tokio::net::TcpListener::bind(address("OPS_LISTEN", "127.0.0.1:8081")).await?;
    tokio::try_join!(
        axum::serve(public, app).with_graceful_shutdown(shutdown::drained()),
        axum::serve(operations, ops::router(pool, GAUGES))
            .with_graceful_shutdown(shutdown::drained()),
    )?;
    telemetry.shutdown();
    Ok(())
}
