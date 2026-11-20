//! Logging: started once, and one line per request that names the route's template.

use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use tracing_subscriber::EnvFilter;

/// Starts logging to stdout: JSON, or short lines when `FIELDLINK_LOG=pretty`.
/// `RUST_LOG` filters where it parses; a malformed filter falls back to `default`
/// instead of silencing the service.
pub fn init(default: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    let fmt = tracing_subscriber::fmt().with_env_filter(filter);
    let installed = if std::env::var("FIELDLINK_LOG").is_ok_and(|v| v == "pretty") {
        fmt.compact().with_target(false).try_init()
    } else {
        fmt.json().try_init()
    };
    if installed.is_err() {
        tracing::debug!("a tracing subscriber was already installed");
    }
}

/// Logs method, route template, status and duration. The raw path, the query, the
/// headers and the body are never logged: an offer's path holds its key, and a
/// search holds a name.
pub async fn request_log(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "(unmatched)".to_owned(), |path| path.as_str().to_owned());
    let response = next.run(request).await;
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(
        %method,
        route,
        status = response.status().as_u16(),
        ms,
        "request"
    );
    response
}
