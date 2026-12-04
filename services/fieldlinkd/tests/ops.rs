//! The operations listener: probes and metrics there and never on the public port,
//! labels from route templates only.
//!
//! One test: the log is captured through the thread's subscriber, and no other test
//! may register the log's call sites first.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{COORDINATOR, bearer, capture_logs, ctx};
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

async fn ops_get(app: &axum::Router, path: &str) -> (StatusCode, String, String) {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, kind, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn probes_and_metrics_are_on_the_operations_listener_only() {
    let Some(ctx) = ctx().await else {
        return;
    };
    let logs = capture_logs();
    let ops = fieldlinkd::ops_router(&ctx.state);

    for path in [
        "/livez",
        "/readyz",
        "/metrics",
        "/health/live",
        "/health/ready",
    ] {
        let answer = ctx.request("GET", path, &[], None).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "public {path}");
    }

    let (status, _, body) = ops_get(&ops, "/livez").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, body) = ops_get(&ops, "/readyz").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, _) = ops_get(&ops, "/health/ready").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Random paths, a key in an offer's path, a token in a query.
    for index in 0..200 {
        let path = format!("/api/v1/nothing-{index}/{}", uuid::Uuid::now_v7());
        let answer = ctx.request("GET", &path, &[], None).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }
    let (_, key) = ctx.called_off_sample().await;
    let offer = ctx
        .request("GET", &format!("/api/v1/offers/{key}"), &[], None)
        .await;
    assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
    ctx.request(
        "GET",
        &format!("/api/v1/me?token={COORDINATOR}"),
        &[bearer(COORDINATOR)],
        None,
    )
    .await;

    let (status, kind, metrics) = ops_get(&ops, "/metrics").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kind, "text/plain; version=0.0.4; charset=utf-8");
    let unmatched: Vec<&str> = metrics
        .lines()
        .filter(|line| {
            line.starts_with("fieldlink_http_server_requests_total{")
                && line.contains("route=\"unmatched\"")
        })
        .collect();
    // The probes asked on the public port, and the random paths: GET, 404, one series.
    assert_eq!(
        unmatched,
        [
            "fieldlink_http_server_requests_total{method=\"GET\",route=\"unmatched\",status=\"404\"} 205"
        ],
        "{metrics}"
    );
    assert!(
        metrics.contains(
            "fieldlink_http_server_requests_total{method=\"GET\",route=\"/api/v1/offers/{key}\",status=\"200\"} 1\n"
        ),
        "{metrics}"
    );
    assert!(metrics.contains("# TYPE fieldlink_http_server_request_duration_seconds histogram\n"));
    assert!(
        metrics.contains("\nfieldlink_delivery_backlog 0\n"),
        "{metrics}"
    );
    let log = logs.text();
    for (what, secret) in [("offer key", key.as_str()), ("token", COORDINATOR)] {
        assert!(!metrics.contains(secret), "the {what} is in the metrics");
        assert!(!log.contains(secret), "the {what} is in the log");
    }
    assert!(
        !metrics.contains("nothing-"),
        "a raw path is in the metrics"
    );
    ctx.close().await;
}
