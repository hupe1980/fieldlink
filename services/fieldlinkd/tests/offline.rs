//! The offline round on the road: a visit begun online and sent later arrives once,
//! is judged on the day it began, keeps the phone's finish time beside the
//! receipt, and a phone whose job the firm gave away is refused.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{Ctx, Options, blurred, catalog, ctx, photo, submission};
use fieldlinkd::load;
use serde_json::{Value, json};
use uuid::Uuid;

/// A complete submission for `job` with its two photos already stored.
async fn evidence(ctx: &Ctx, key: &str, job: Uuid, visit: Uuid) -> Value {
    let put = |capture: &'static str, name: &'static str| async move {
        let answer = ctx.put_photo(key, visit, capture, photo(name)).await;
        assert!(answer.status.is_success(), "{}", answer.text());
        answer.json()["digest"].as_str().unwrap().to_owned()
    };
    let old = put("old-photo", "alt-zaehler.jpg").await;
    let new = put("new-photo", "neu-zaehler.jpg").await;
    let (serial, document): (Option<String>, Value) =
        sqlx::query_as("SELECT serial, document FROM job WHERE id = $1")
            .bind(job)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    let registers: Vec<String> = document["registers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|register| register["code"].as_str().map(str::to_owned))
        .collect();
    let registers = if registers.is_empty() {
        vec!["1.8.0".to_owned()]
    } else {
        registers
    };
    let mut body = submission(&serial.unwrap_or_default(), &old, &new);
    for (capture, value) in [("old-reading", "45210.5"), ("new-reading", "0")] {
        body["captures"][capture]["values"] = registers
            .iter()
            .map(|code| (code.clone(), json!(value)))
            .collect::<serde_json::Map<_, _>>()
            .into();
    }
    body
}

async fn send(ctx: &Ctx, key: &str, visit: Uuid, body: &Value) -> common::Answer {
    let path = format!("/api/v1/field/visits/{visit}/submit");
    ctx.with(key, "POST", &path, Some(body.clone())).await
}

#[tokio::test]
async fn a_visit_sent_twice_arrives_once_with_both_times() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let visit = ctx.start(&road.key, road.job).await;

    // A photo sent again after a lost answer is the photo already held.
    let first = ctx
        .put_photo(&road.key, visit, "old-photo", photo("alt-zaehler.jpg"))
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.text());
    let again = ctx
        .put_photo(&road.key, visit, "old-photo", photo("alt-zaehler.jpg"))
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json(), first.json());
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM photo WHERE visit_id = $1 AND capture = 'old-photo'",
    )
    .bind(visit)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);

    // The finish time is checked against the start and the service's clock.
    let mut body = evidence(&ctx, &road.key, road.job, visit).await;
    let started: time::OffsetDateTime =
        sqlx::query_scalar("SELECT started_at FROM visit WHERE id = $1")
            .bind(visit)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    // Whole seconds: the views show times at that precision.
    let started = started.replace_nanosecond(0).unwrap();
    let at = |offset: time::Duration| {
        (started + offset)
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    };
    for (claim, code) in [
        (at(time::Duration::minutes(-1)), "before-start"),
        (at(time::Duration::hours(2)), "in-future"),
        ("gestern".to_owned(), "not-a-time"),
    ] {
        body["finished_at"] = json!(claim);
        let refused = send(&ctx, &road.key, visit, &body).await;
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text()
        );
        assert_eq!(refused.json()["faults"][0]["field"], "/finished_at");
        assert_eq!(refused.json()["faults"][0]["code"], code);
    }

    // The phone finished a minute after the start and sends an hour later, twice.
    let finished = at(time::Duration::minutes(1));
    body["finished_at"] = json!(finished);
    ctx.clock_to("2026-11-19T10:00:00+01:00").await;
    let sent = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.text());
    let repeated = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(repeated.status, StatusCode::OK, "{}", repeated.text());
    assert_eq!(repeated.json(), sent.json());
    assert_eq!(ctx.count("result").await, 1);
    let submitted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event WHERE type = $1")
        .bind(catalog::JOB_SUBMITTED)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(submitted, 1);

    // The Desk, the result and the record carry both times.
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    let shown = &job["visits"][0];
    assert_eq!(shown["finished_at"], json!(finished));
    assert_ne!(shown["ended_at"], shown["finished_at"]);
    let result: String = sqlx::query_scalar("SELECT document FROM result WHERE visit_id = $1")
        .bind(visit)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(result["visit"]["finished_at"], json!(finished));
}

#[tokio::test]
async fn a_visit_is_judged_on_the_day_it_began() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let visit = ctx.start(&road.key, road.job).await;
    let body = evidence(&ctx, &road.key, road.job, visit).await;

    // Jonas' Nachweis ends on the day he began; the phone sends the next morning.
    let options = Options {
        data_dir: common::data_dir_with("firms/elektro-meier.toml", |text| {
            text.replace(
                "valid_from = 2024-02-01",
                "valid_from = 2024-02-01\n  valid_until = 2026-11-19",
            )
        }),
        ..Options::default()
    };
    let mut config = common::config(&options, "postgres://unused");
    config.blob_dir.clone_from(&ctx.state.config.blob_dir);
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    let ctx = Ctx {
        app: fieldlinkd::router(restarted.clone()),
        state: restarted,
        ..ctx
    };
    // He finished late on the evening he began.
    let mut body = body;
    body["finished_at"] = json!("2026-11-19T22:50:00Z");
    ctx.clock_to("2026-11-20T07:30:00+01:00").await;
    let sent = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.text());
    // The appointment was kept on the day of the work, not the day it arrived.
    let data: Value = sqlx::query_scalar("SELECT data FROM event WHERE type = $1 AND job_id = $2")
        .bind(catalog::JOB_SUBMITTED)
        .bind(road.job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(data["on"]["date"], "2026-11-19", "{data}");

    // A visit begun today is judged today: the Nachweis has ended.
    let other = ctx.job_of("PM-4713").await;
    let refused = ctx
        .with(
            &road.key,
            "POST",
            &format!("/api/v1/field/jobs/{other}/visit"),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.json()["code"], "not-eligible", "{}", refused.text());
}

#[tokio::test]
async fn a_job_given_away_refuses_the_lost_phone() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let visit = ctx.start(&road.key, road.job).await;
    let body = evidence(&ctx, &road.key, road.job, visit).await;

    // The firm sees when the visit began and when the phone was last in touch.
    let office = ctx.mailed_firm_key().await;
    let seen = ctx
        .with(
            &office,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    let started = seen["visit"]["started_at"].as_str().unwrap().to_owned();
    assert!(seen["visit"]["last_contact"].as_str().unwrap() >= started.as_str());

    let removed = ctx
        .with(
            &office,
            "POST",
            "/api/v1/firm/assignments/remove",
            Some(json!({ "jobs": [road.job] })),
        )
        .await;
    assert_eq!(removed.json()["abandoned"], 1, "{}", removed.text());
    let late = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.text());
    assert_eq!(late.json()["code"], "wrong-state");
    let photo_late = ctx
        .put_photo(&road.key, visit, "old-photo", photo("alt-zaehler.jpg"))
        .await;
    assert_eq!(photo_late.status, StatusCode::CONFLICT);
    assert_eq!(ctx.count("result").await, 0);
    let gone = ctx
        .with(
            &office,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    assert!(gone["visit"].is_null(), "{gone}");
}

#[tokio::test]
async fn the_service_judges_a_photo_itself() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let visit = ctx.start(&road.key, road.job).await;
    let mut body = evidence(&ctx, &road.key, road.job, visit).await;
    // The phone said sharp; the service measures what it received.
    let soft = ctx
        .put_photo(&road.key, visit, "new-photo", blurred(120))
        .await;
    assert_eq!(soft.status, StatusCode::CREATED, "{}", soft.text());
    assert_eq!(soft.json()["sharp"], false);
    body["captures"]["new-photo"]["digest"] = soft.json()["digest"].clone();
    let refused = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text()
    );
    assert_eq!(refused.json()["code"], "not-complete");
    // A verdict of the phone is no part of a submission.
    body["captures"]["new-photo"]["sharp"] = json!(true);
    let foreign = send(&ctx, &road.key, visit, &body).await;
    assert_eq!(
        foreign.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        foreign.text()
    );
    assert_eq!(ctx.count("result").await, 0);
}
