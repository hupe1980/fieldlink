//! A coordinator named by the operator's sign-in proxy: refused without the name,
//! recorded by it, and named in events by the id alone.

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, SYSTEM, bearer, ctx_with};
use fieldlink_service::events::catalog;
use serde_json::json;

const USER: &str = "x-forwarded-user";
const NAME: &str = "x-forwarded-preferred-username";

#[tokio::test]
async fn the_proxy_names_the_coordinator_in_the_history_and_by_id_in_the_event() {
    let Some(ctx) = ctx_with(Options {
        operator: true,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let named = [
        bearer(COORDINATOR),
        (USER, "u-4711".to_owned()),
        (NAME, "Petra Sommer".to_owned()),
    ];

    // Without the proxy's name, or with one too long, nothing passes.
    let bare = ctx
        .request("GET", "/api/v1/me", &[bearer(COORDINATOR)], None)
        .await;
    assert_eq!(bare.status, StatusCode::UNAUTHORIZED, "{}", bare.text());
    let forged = ctx
        .request(
            "GET",
            "/api/v1/me",
            &[bearer(COORDINATOR), (USER, "u".repeat(201))],
            None,
        )
        .await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);
    // A machine needs no proxy.
    let system = ctx
        .request("GET", "/api/v1/me", &[bearer(SYSTEM)], None)
        .await;
    assert_eq!(system.status, StatusCode::OK, "{}", system.text());
    assert_eq!(system.json()["operator"], serde_json::Value::Null);

    let me = ctx.request("GET", "/api/v1/me", &named, None).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.text());
    assert_eq!(
        me.json()["operator"],
        json!({ "id": "u-4711", "name": "Petra Sommer" })
    );

    ctx.taken_sample().await;
    let job = ctx.job_of("PM-4711").await;
    let cancelled = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/cancel"),
            &named,
            Some(json!({ "reason": "Doppelt angelegt" })),
        )
        .await;
    assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.text());
    let history = cancelled.json()["history"].clone();
    let entry = history.as_array().unwrap().last().unwrap();
    assert_eq!(entry["cause"], "cancelled");
    assert_eq!(
        entry["by"],
        json!({ "kind": "coordinator", "name": "Petra Sommer" })
    );

    let events = ctx
        .request(
            "GET",
            "/api/v1/events?subject=PM-4711&limit=100",
            &named,
            None,
        )
        .await
        .json();
    let event = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == catalog::JOB_CANCELLED)
        .unwrap();
    assert_eq!(event["authtype"], "user");
    assert_eq!(event["authid"], "operator:u-4711");
    assert!(!event.to_string().contains("Petra Sommer"));
}
