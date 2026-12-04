//! Logging, traces and the request log: started once, and one line, one span and
//! one metric sample per request, each naming the route's template only.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing::Instrument as _;
use tracing_subscriber::filter::{FilterExt as _, filter_fn};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

use crate::metrics;

/// The variable that turns trace export on.
pub const OTLP_ENDPOINT: &str = "OTEL_EXPORTER_OTLP_ENDPOINT";
/// The name of the span of a request.
const REQUEST_SPAN: &str = "request";

static TRACING: AtomicBool = AtomicBool::new(false);

/// What is flushed at the end; [`Telemetry::shutdown`] sends the spans still held.
#[derive(Debug)]
#[must_use = "shut it down at exit, or the last spans are lost"]
pub struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

impl Telemetry {
    /// Exports the spans still held and stops the exporter.
    pub fn shutdown(self) {
        if let Some(provider) = self.provider
            && let Err(error) = provider.shutdown()
        {
            tracing::warn!(%error, "the trace exporter did not shut down cleanly");
        }
    }
}

fn request_span(meta: &tracing::Metadata<'_>) -> bool {
    meta.is_span() && meta.name() == REQUEST_SPAN && meta.target() == module_path!()
}

/// Starts logging to stdout: JSON, or short lines when `LOG_FORMAT=text`. `RUST_LOG`
/// filters where it parses; a malformed filter falls back to `default` instead of
/// silencing the service. With `OTEL_EXPORTER_OTLP_ENDPOINT` set, the request spans
/// go there over OTLP/HTTP; the TLS provider must be installed before.
pub fn init(default: &str) -> Telemetry {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    // The request span is for the exporter; a log line names its own fields.
    let logged = filter.and(filter_fn(|meta| !request_span(meta)));
    let format = std::env::var("LOG_FORMAT").unwrap_or_default();
    let text = format == "text";
    let fmt = if text {
        tracing_subscriber::fmt::layer()
            .compact()
            .with_target(false)
            .with_filter(logged)
            .boxed()
    } else {
        tracing_subscriber::fmt::layer()
            .json()
            .with_current_span(false)
            .with_span_list(false)
            .with_filter(logged)
            .boxed()
    };

    let endpoint = std::env::var(OTLP_ENDPOINT).is_ok_and(|value| !value.is_empty());
    let (provider, exporter_error) = if endpoint {
        match tracer_provider() {
            Ok(provider) => (Some(provider), None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (None, None)
    };
    let traces = provider.as_ref().map(|provider| {
        tracing_opentelemetry::layer()
            .with_tracer(provider.tracer("fieldlinkd"))
            .with_location(false)
            .with_threads(false)
            .with_tracked_inactivity(false)
            .with_level(false)
            .with_target(false)
            // Only the request span: no event or inner span carries its fields there.
            .with_filter(filter_fn(request_span))
    });

    let installed = tracing_subscriber::registry()
        .with(fmt)
        .with(traces)
        .try_init();
    if installed.is_err() {
        tracing::debug!("a tracing subscriber was already installed");
        return Telemetry { provider: None };
    }
    TRACING.store(provider.is_some(), Ordering::Relaxed);
    if !text && !format.is_empty() && format != "json" {
        tracing::warn!("LOG_FORMAT is `json` or `text`; logging JSON");
    }
    if let Some(error) = exporter_error {
        tracing::warn!(%error, "trace export is off: the OTLP exporter cannot be built");
    }
    Telemetry { provider }
}

/// The exporter reads the endpoint, headers and timeout from the `OTEL_EXPORTER_OTLP_*`
/// variables.
fn tracer_provider() -> Result<SdkTracerProvider, opentelemetry_otlp::ExporterBuildError> {
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .build()?;
    let resource = Resource::builder()
        .with_service_name("fieldlinkd")
        .with_attribute(KeyValue::new("service.namespace", "fieldlink"))
        .build();
    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build())
}

/// Logs, traces and counts method, route template, status and duration. The raw
/// path, the query, the headers and the body are never recorded: an offer's path
/// holds its key, and a search holds a name.
pub async fn request_log(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let route = request.extensions().get::<MatchedPath>().map_or_else(
        || metrics::UNMATCHED.to_owned(),
        |path| path.as_str().to_owned(),
    );
    let response = if TRACING.load(Ordering::Relaxed) {
        let span = tracing::info_span!(
            REQUEST_SPAN,
            otel.name = format!("{method} {route}"),
            otel.kind = "server",
            http.request.method = %method,
            http.route = route,
            http.response.status_code = tracing::field::Empty,
        );
        let response = next.run(request).instrument(span.clone()).await;
        span.record("http.response.status_code", response.status().as_u16());
        response
    } else {
        next.run(request).await
    };
    let elapsed = started.elapsed();
    let status = response.status().as_u16();
    metrics::global().record(&method, &route, status, elapsed);
    let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    tracing::info!(%method, route, status, ms, "request");
    response
}
