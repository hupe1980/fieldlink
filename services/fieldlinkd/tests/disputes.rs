//! A customer's dispute of a failed visit: who may record it, what it holds back in
//! settlement, its resolution, its events and its note under an erasure.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, SYSTEM, bearer, ctx};
use fieldlink_service::events::catalog;
use serde_json::{Value, json};
use uuid::Uuid;

const W47: &str = "elektro-meier-2026-w47";

/// An accepted job and a visit the customer failed (no access) on Thursday 19.11.2026;
/// the failed visit's id and its job.
async fn failed(ctx: &common::Ctx) -> (common::Road, Uuid, Uuid) {
    let road = ctx.road().await;
    let job = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, job).await;
    let answer = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/acceptance"),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let failing = ctx.job_of("PM-4714").await;
    let visit = ctx
        .fail(
            &road.key,
            failing,
            json!({ "outcome": "no-access", "reason": "room-locked", "note": null, "photo": "sample" }),
        )
        .await;
    (road, visit, failing)
}

async fn post(ctx: &common::Ctx, token: &str, path: &str, body: Value) -> common::Answer {
    ctx.request("POST", path, &[bearer(token)], Some(body))
        .await
}

async fn lines(ctx: &common::Ctx) -> i64 {
    let statement = ctx
        .request(
            "GET",
            &format!("/api/v1/statements/{W47}"),
            &[bearer(COORDINATOR)],
            None,
        )
        .await
        .json();
    statement["line_count"].as_i64().unwrap()
}

async fn visit_view(ctx: &common::Ctx, job: Uuid, visit: Uuid) -> Value {
    let job = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    job["visits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == visit.to_string())
        .unwrap()
        .clone()
}

/// The `visit.failed` documents of the job, oldest first.
async fn failures(ctx: &common::Ctx, reference: &str) -> Vec<Value> {
    let page = ctx
        .get(&format!("/api/v1/events?subject={reference}&limit=100"))
        .await;
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["type"] == catalog::VISIT_FAILED)
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_dispute_holds_the_fehlfahrt_until_it_is_resolved() {
    let Some(ctx) = ctx().await else { return };
    let (_, visit, job) = failed(&ctx).await;
    assert_eq!(lines(&ctx).await, 2, "the accepted job and the Fehlfahrt");
    let dispute = format!("/api/v1/visits/{visit}/dispute");
    let resolution = format!("/api/v1/visits/{visit}/resolution");

    // Nothing to resolve yet.
    let early = post(
        &ctx,
        COORDINATOR,
        &resolution,
        json!({ "responsible": "firm" }),
    )
    .await;
    assert_eq!(early.status, StatusCode::CONFLICT, "{}", early.text());

    let opened = post(
        &ctx,
        COORDINATOR,
        &dispute,
        json!({ "note": "Keller war offen." }),
    )
    .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.text());
    let opened = opened.json();
    assert_eq!(opened["state"], "open");
    assert_eq!(opened["note"], "Keller war offen.");
    assert_eq!(opened["responsible"], Value::Null);
    assert_eq!(lines(&ctx).await, 1, "an open dispute owes nothing");

    // The client's system records the same dispute: the open one answers.
    let again = post(&ctx, SYSTEM, &dispute, json!({})).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json()["opened_at"], opened["opened_at"]);

    let view = visit_view(&ctx, job, visit).await;
    assert_eq!(view["dispute"]["state"], "open");
    // The firm sees the dispute, not the customer's words.
    let office = ctx.mailed_firm_key().await;
    let firm_view = ctx
        .with(&office, "GET", &format!("/api/v1/firm/jobs/{job}"), None)
        .await
        .json();
    let firm_visit = firm_view["visits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == visit.to_string())
        .unwrap();
    assert_eq!(firm_visit["dispute"]["state"], "open");
    assert_eq!(firm_visit["dispute"]["note"], Value::Null);
    assert_eq!(view["responsible"]["code"], "customer");
    assert_eq!(view["on_statement"], false);

    let resolved = post(
        &ctx,
        COORDINATOR,
        &resolution,
        json!({ "responsible": "firm" }),
    )
    .await;
    assert_eq!(resolved.status, StatusCode::CREATED, "{}", resolved.text());
    let resolved = resolved.json();
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved["responsible"]["code"], "firm");
    assert_eq!(lines(&ctx).await, 1, "the firm's side is not paid");
    let view = visit_view(&ctx, job, visit).await;
    assert_eq!(view["responsible"]["code"], "firm");

    // A second dispute after the first was resolved, resolved the other way.
    let reopened = post(&ctx, COORDINATOR, &dispute, json!({})).await;
    assert_eq!(reopened.status, StatusCode::CREATED, "{}", reopened.text());
    let back = post(
        &ctx,
        COORDINATOR,
        &resolution,
        json!({ "responsible": "customer" }),
    )
    .await;
    assert_eq!(back.status, StatusCode::CREATED, "{}", back.text());
    assert_eq!(lines(&ctx).await, 2);

    // Each step went out as `appointment@1`; the note never.
    let events = failures(&ctx, "PM-4714").await;
    let actors: Vec<&str> = events
        .iter()
        .map(|event| event["authtype"].as_str().unwrap())
        .collect();
    assert_eq!(actors, ["app_user", "user", "user", "user", "user"]);
    let documents: Vec<Value> = events.iter().map(|event| event["data"].clone()).collect();
    assert_eq!(documents.len(), 5);
    let steps: Vec<(Option<bool>, &str)> = documents
        .iter()
        .map(|data| {
            (
                data["disputed"].as_bool(),
                data["responsible"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            (None, "customer"),
            (Some(true), "customer"),
            (None, "firm"),
            (Some(true), "firm"),
            (None, "customer"),
        ]
    );
    assert!(
        !documents
            .iter()
            .any(|data| data.to_string().contains("Keller war offen"))
    );

    // The history names each step and who took it.
    let history = ctx.get(&format!("/api/v1/jobs/{job}")).await["history"].clone();
    let causes: Vec<(&str, &str)> = history
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| ["disputed", "resolved"].contains(&entry["cause"].as_str().unwrap()))
        .map(|entry| {
            (
                entry["cause"].as_str().unwrap(),
                entry["by"]["kind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        causes,
        [
            ("disputed", "coordinator"),
            ("resolved", "coordinator"),
            ("disputed", "coordinator"),
            ("resolved", "coordinator"),
        ]
    );

    // The rows are insert-only, even for the owner.
    let changed = sqlx::query("UPDATE visit_dispute SET party = 'nobody' WHERE kind = 'resolved'")
        .execute(&ctx.owner)
        .await;
    assert!(changed.is_err());
}

#[tokio::test]
async fn only_the_client_disputes_and_never_a_visit_on_a_statement() {
    let Some(ctx) = ctx().await else { return };
    let (road, visit, _) = failed(&ctx).await;
    let dispute = format!("/api/v1/visits/{visit}/dispute");

    let firm = ctx.mailed_firm_key().await;
    let by_firm = ctx.with(&firm, "POST", &dispute, Some(json!({}))).await;
    assert_eq!(by_firm.status, StatusCode::FORBIDDEN, "{}", by_firm.text());
    let by_monteur = ctx.with(&road.key, "POST", &dispute, Some(json!({}))).await;
    assert_eq!(
        by_monteur.status,
        StatusCode::FORBIDDEN,
        "{}",
        by_monteur.text()
    );

    let long = post(
        &ctx,
        COORDINATOR,
        &dispute,
        json!({ "note": "x".repeat(501) }),
    )
    .await;
    assert_eq!(
        long.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        long.text()
    );
    assert_eq!(long.json()["faults"][0]["field"], "/note");
    let none: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM visit_dispute")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(none, 0);

    // A visit that did not fail.
    let submitted: Uuid =
        sqlx::query_scalar("SELECT id FROM visit WHERE state = 'submitted' LIMIT 1")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    let wrong = post(
        &ctx,
        COORDINATOR,
        &format!("/api/v1/visits/{submitted}/dispute"),
        json!({}),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::CONFLICT, "{}", wrong.text());

    // Sealed: the line is the firm's to object to, the visit no longer disputable.
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let late = post(&ctx, COORDINATOR, &dispute, json!({})).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.text());
    assert_eq!(late.json()["faults"][0]["code"], "on-statement");
}

#[tokio::test]
async fn an_erasure_takes_the_note_and_refuses_a_new_one() {
    let Some(ctx) = ctx().await else { return };
    let (_, visit, job) = failed(&ctx).await;
    let dispute = format!("/api/v1/visits/{visit}/dispute");
    let opened = post(
        &ctx,
        COORDINATOR,
        &dispute,
        json!({ "note": "Keller war offen." }),
    )
    .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.text());
    let resolved = post(
        &ctx,
        COORDINATOR,
        &format!("/api/v1/visits/{visit}/resolution"),
        json!({ "responsible": "nobody" }),
    )
    .await;
    assert_eq!(resolved.status, StatusCode::CREATED, "{}", resolved.text());

    sqlx::query("SELECT erase_job($1, now())")
        .bind(job)
        .execute(&ctx.owner)
        .await
        .unwrap();
    let view = visit_view(&ctx, job, visit).await;
    assert_eq!(view["dispute"]["note"], Value::Null);
    assert_eq!(view["responsible"]["code"], "nobody");

    let noted = post(
        &ctx,
        COORDINATOR,
        &dispute,
        json!({ "note": "Noch etwas." }),
    )
    .await;
    assert_eq!(
        noted.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        noted.text()
    );
    assert_eq!(noted.json()["faults"][0]["code"], "erased");
    let bare = post(&ctx, COORDINATOR, &dispute, json!({})).await;
    assert_eq!(bare.status, StatusCode::CREATED, "{}", bare.text());
}
