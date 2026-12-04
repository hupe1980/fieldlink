//! The request counter and duration histogram, rendered as Prometheus text 0.0.4.
//!
//! Labels are the method, the route's template and the status: never a raw path, a
//! query or an id, so the series are bounded by the routes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use axum::http::Method;

/// The route label of a request no route matched.
pub const UNMATCHED: &str = "unmatched";

/// The upper bounds of the duration buckets, in seconds.
const BUCKETS: [f64; 11] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

/// The media type of the text.
pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    method: &'static str,
    route: String,
    status: u16,
}

#[derive(Debug, Default, Clone)]
struct Series {
    /// Per bucket, not cumulative; the last slot is `+Inf`.
    buckets: [u64; BUCKETS.len() + 1],
    count: u64,
    sum: f64,
}

/// The requests seen since start.
#[derive(Debug, Default)]
pub struct Metrics {
    series: Mutex<BTreeMap<Key, Series>>,
}

/// A gauge read at scrape time.
#[derive(Debug, Clone)]
pub struct Gauge {
    /// The metric name.
    pub name: &'static str,
    /// The `# HELP` text.
    pub help: &'static str,
    /// The value.
    pub value: i64,
}

static GLOBAL: LazyLock<Metrics> = LazyLock::new(Metrics::default);

/// The process's registry, which the request log records into.
pub fn global() -> &'static Metrics {
    &GLOBAL
}

/// The method as a label; an extension method is `other`, so a client cannot add series.
fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        Method::TRACE => "TRACE",
        Method::CONNECT => "CONNECT",
        _ => "other",
    }
}

impl Metrics {
    /// Records one request; `route` is a route template or [`UNMATCHED`].
    pub fn record(&self, method: &Method, route: &str, status: u16, elapsed: Duration) {
        let key = Key {
            method: method_label(method),
            route: route.to_owned(),
            status,
        };
        let seconds = elapsed.as_secs_f64();
        let slot = BUCKETS
            .iter()
            .position(|bound| seconds <= *bound)
            .unwrap_or(BUCKETS.len());
        let mut series = self
            .series
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = series.entry(key).or_default();
        entry.buckets[slot] += 1;
        entry.count += 1;
        entry.sum += seconds;
    }

    /// The text of every series and of `gauges`.
    pub fn render(&self, gauges: &[Gauge]) -> String {
        let series = self
            .series
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut out = String::new();
        out.push_str(
            "# HELP fieldlink_http_server_requests_total Requests answered, by method, route template and status.\n\
             # TYPE fieldlink_http_server_requests_total counter\n",
        );
        for (key, value) in &series {
            let _ = writeln!(
                out,
                "fieldlink_http_server_requests_total{{{}}} {}",
                labels(key),
                value.count
            );
        }
        out.push_str(
            "# HELP fieldlink_http_server_request_duration_seconds Time to answer, by method, route template and status.\n\
             # TYPE fieldlink_http_server_request_duration_seconds histogram\n",
        );
        for (key, value) in &series {
            let labels = labels(key);
            let mut cumulative = 0;
            for (bound, count) in BUCKETS.iter().zip(value.buckets) {
                cumulative += count;
                let _ = writeln!(
                    out,
                    "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"{bound}\"}} {cumulative}"
                );
            }
            let _ = writeln!(
                out,
                "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"+Inf\"}} {}\n\
                 fieldlink_http_server_request_duration_seconds_sum{{{labels}}} {}\n\
                 fieldlink_http_server_request_duration_seconds_count{{{labels}}} {}",
                value.count, value.sum, value.count
            );
        }
        for gauge in gauges {
            let _ = writeln!(
                out,
                "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}",
                name = gauge.name,
                help = gauge.help,
                value = gauge.value
            );
        }
        out
    }
}

fn labels(key: &Key) -> String {
    format!(
        "method=\"{}\",route=\"{}\",status=\"{}\"",
        key.method,
        escape(&key.route),
        key.status
    )
}

/// Escapes a label value as the text format asks.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_counts_its_requests_into_cumulative_buckets() {
        let metrics = Metrics::default();
        let route = "/api/v1/jobs/{id}";
        metrics.record(&Method::GET, route, 200, Duration::from_millis(3));
        metrics.record(&Method::GET, route, 200, Duration::from_millis(30));
        metrics.record(&Method::GET, route, 200, Duration::from_secs(60));
        let text = metrics.render(&[]);
        let labels = r#"method="GET",route="/api/v1/jobs/{id}",status="200""#;
        assert!(text.contains(&format!(
            "fieldlink_http_server_requests_total{{{labels}}} 3\n"
        )));
        assert!(text.contains(&format!(
            "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"0.005\"}} 1\n"
        )));
        assert!(text.contains(&format!(
            "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"0.05\"}} 2\n"
        )));
        assert!(text.contains(&format!(
            "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"10\"}} 2\n"
        )));
        assert!(text.contains(&format!(
            "fieldlink_http_server_request_duration_seconds_bucket{{{labels},le=\"+Inf\"}} 3\n"
        )));
    }

    #[test]
    fn an_extension_method_is_one_label() {
        let metrics = Metrics::default();
        for name in ["FOO", "BAR"] {
            let method = Method::from_bytes(name.as_bytes()).unwrap();
            metrics.record(&method, UNMATCHED, 404, Duration::ZERO);
        }
        let text = metrics.render(&[]);
        assert!(text.contains(
            "fieldlink_http_server_requests_total{method=\"other\",route=\"unmatched\",status=\"404\"} 2\n"
        ));
    }

    #[test]
    fn a_gauge_is_rendered_with_its_type() {
        let text = Metrics::default().render(&[Gauge {
            name: "fieldlink_delivery_backlog",
            help: "Deliveries waiting.",
            value: 7,
        }]);
        assert!(text.ends_with(
            "# HELP fieldlink_delivery_backlog Deliveries waiting.\n# TYPE fieldlink_delivery_backlog gauge\nfieldlink_delivery_backlog 7\n"
        ));
    }
}
