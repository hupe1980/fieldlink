//! `play` and the performance seed of development mode.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, bearer, ctx, ctx_with};
use serde_json::json;

#[tokio::test]
async fn play_until_sealed_reports_each_step_and_a_second_run_changes_nothing() {
    let Some(ctx) = ctx().await else { return };
    let answer = ctx
        .request(
            "POST",
            "/api/v1/dev/play",
            &[],
            Some(json!({ "until": "sealed" })),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let report = answer.json();
    let steps: Vec<&str> = report["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["step"].as_str().unwrap())
        .collect();
    assert_eq!(
        steps,
        ["imported", "taken", "submitted", "accepted", "sealed"]
    );
    let sentences = |name: &str| -> Vec<String> {
        report["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["step"] == name)
            .unwrap()["sentences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        sentences("taken")[1],
        "Elektro Meier GmbH darf Zählerwechsel Strom am 19.11.2026 ausführen."
    );
    let submitted = sentences("submitted");
    assert_eq!(
        submitted[0],
        "Jonas Keller hat PM-4712 am 19.11.2026 um 08:00 eingereicht. Alle Nachweise sind da."
    );
    assert_eq!(
        submitted[1],
        "Abnahme bis 03.12.2026: 10 Arbeitstage in Nordrhein-Westfalen."
    );
    assert_eq!(
        submitted[2],
        "Erwartet: 38,50 € in der Abrechnung KW 49/2026, zahlbar bis 25.12.2026."
    );
    assert_eq!(
        sentences("accepted"),
        [
            "Uhr auf 04.12.2026, 00:05 gestellt.",
            "PM-4712 gilt seit dem 03.12.2026 als abgenommen: Die Frist lief ohne Mangel ab."
        ]
    );
    let sealed = sentences("sealed");
    assert_eq!(sealed[0], "Uhr auf 11.12.2026, 00:05 gestellt.");
    assert_eq!(
        sealed[1],
        "Abrechnung KW 49/2026 für Elektro Meier GmbH abgeschlossen: 1 Posten, 38,50 €, zahlbar bis 25.12.2026."
    );
    assert!(sealed[2].ends_with("signiert mit dem Entwicklungsschlüssel."));
    assert_eq!(report["statement_id"], "elektro-meier-2026-w49");
    assert_eq!(report["reference"], "PM-4712");
    assert!(report["record_href"].as_str().unwrap().ends_with("/akte"));
    for step in report["steps"].as_array().unwrap() {
        assert!(step["clock"].as_str().unwrap().starts_with("2026-"));
    }

    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let again = ctx
        .request(
            "POST",
            "/api/v1/dev/play",
            &[],
            Some(json!({ "until": "sealed" })),
        )
        .await
        .json();
    assert_eq!(again["steps"][0]["step"], "already");
    assert_eq!(
        again["steps"][0]["sentences"][0],
        "Schon erreicht: Abrechnung abgeschlossen."
    );
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(events, after);
    // From another site it is refused.
    let foreign = ctx
        .request(
            "POST",
            "/api/v1/dev/play",
            &[("sec-fetch-site", "cross-site".to_owned())],
            Some(json!({ "until": "taken" })),
        )
        .await;
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    ctx.close().await;
}

#[tokio::test]
async fn outside_development_mode_play_does_not_exist_and_nothing_moves() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let before = ctx.state.clock.now();
    for headers in [vec![], vec![bearer(COORDINATOR)]] {
        let answer = ctx
            .request(
                "POST",
                "/api/v1/dev/play",
                &headers,
                Some(json!({ "until": "sealed" })),
            )
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0);
    assert!(ctx.state.clock.now() - before < time::Duration::minutes(1));
    ctx.close().await;
}

#[tokio::test]
async fn the_performance_seed_fills_the_budgets_data_once() {
    let Some(ctx) = ctx().await else { return };
    let answer = ctx
        .request("POST", "/api/v1/dev/seed-performance", &[], Some(json!({})))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let report = answer.json();
    let list = ctx.get("/api/v1/acceptances").await;
    assert!(list["total"].as_u64().unwrap() >= 60);
    let statement = report["statement_id"].as_str().unwrap();
    let read = ctx.get(&format!("/api/v1/statements/{statement}")).await;
    assert_eq!(read["line_count"], 500);
    let job = report["photo_job_id"].as_str().unwrap();
    let record = ctx.get(&format!("/api/v1/jobs/{job}/record")).await;
    let photos: usize = record["done"]["visits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|visit| {
            usize::from(visit["outcome_photo"].is_object())
                + visit["captures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|c| c["photo"].is_object())
                    .count()
        })
        .sum();
    assert_eq!(photos, 10);
    let again = ctx
        .request("POST", "/api/v1/dev/seed-performance", &[], Some(json!({})))
        .await;
    assert_eq!(again.json()["waiting"], 0);
    ctx.close().await;
}
