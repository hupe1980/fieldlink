//! packages: the eligibility decision on the server, the call-off, the deadline.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{Options, ctx, ctx_with, data_dir_with, sample};
use fieldlink_service::events::catalog;
use fieldlinkd::{load, packages};
use serde_json::{Value, json};
use sqlx::Executor;
use time::Duration;

async fn states(ctx: &common::Ctx) -> Vec<(String, i64)> {
    sqlx::query_as("SELECT state, COUNT(*) FROM job GROUP BY state ORDER BY state")
        .fetch_all(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_call_off_offers_the_jobs_with_a_deadline_five_working_days_on() {
    let Some(ctx) = ctx().await else { return };
    let result = ctx.import("liste.csv", &sample("liste.csv")).await;
    let id = result["packages"][0]["id"].as_str().unwrap().to_owned();
    let before = ctx.get(&format!("/api/v1/packages/{id}")).await;
    assert_eq!(before["eligibility"]["eligible"], true);
    assert_eq!(before["eligibility"]["on"], "2027-01-31");
    assert_eq!(before["history"].as_array().unwrap().len(), 1);
    assert!(before.get("answer_due").is_none());

    let package = ctx
        .post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
        .await;
    assert_eq!(
        (package["state"].as_str(), package["state_label"].as_str()),
        (Some("offered"), Some("Abgerufen"))
    );
    // Thursday 19 November: the fifth working day on is Thursday 26, to its end in Berlin.
    assert_eq!(package["answer_due"], "2026-11-26T23:00:00Z");
    assert!(
        package["offered_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-19T07:00:")
    );
    assert_eq!(package["history"][1]["cause"], "called-off");
    assert_eq!(package["history"][1]["label"], "Paket abgerufen");
    // It names the versions it was called off under.
    assert_eq!(
        package["catalog_version"],
        ctx.state.catalog.version().as_str()
    );
    assert_eq!(
        package["framework_version"],
        ctx.state.directory.frameworks[0].version.as_str()
    );
    assert!(
        package["framework_version"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );

    assert_eq!(
        states(&ctx).await,
        [("created".to_owned(), 1), ("offered".to_owned(), 36)]
    );
    assert_eq!(ctx.count("mail").await, 1);
    assert_eq!(ctx.count("offer_link").await, 1);
    // One event for the package, none per job; one history row per job.
    assert_eq!(ctx.count("event").await, 38);
    assert_eq!(ctx.count("job_history").await, 37 + 36);
    let event = ctx.get("/api/v1/events?after=37").await["items"][0].clone();
    assert_eq!(
        (event["type"].as_str(), event["subject"].as_str()),
        (Some(catalog::PACKAGE_OFFERED), Some(id.as_str()))
    );
    assert_eq!(
        event["data"],
        json!({ "package_id": id, "firm": "elektro-meier", "count": 36, "answer_due": "2026-11-26T23:00:00Z" })
    );

    let (status, again) = ctx
        .call("POST", &format!("/api/v1/packages/{id}/call-off"), None)
        .await;
    assert_eq!(
        (status, again["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );
    assert!(again["detail"].as_str().unwrap().contains("„Abgerufen“"));
    assert_eq!(
        ctx.get("/api/v1/packages?state=offered").await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ctx.get("/api/v1/packages?state=proposed").await["items"],
        json!([])
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_deadline_skips_the_weekend_and_a_holiday_of_the_bundesland() {
    let Some(ctx) = ctx().await else { return };
    // Monday 1 June 2026. Thursday 4 June is Fronleichnam, a holiday in NW and not everywhere.
    ctx.state
        .clock
        .set(&ctx.pool, time::macros::datetime!(2026-06-01 09:00 +2))
        .await
        .unwrap();
    let result = ctx.import("liste.csv", &sample("liste.csv")).await;
    let id = result["packages"][0]["id"].as_str().unwrap();
    let package = ctx
        .post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
        .await;
    // 2, 3, 5, 8 and 9 June; in summer the day ends at 21:59:59 UTC.
    assert_eq!(package["answer_due"], "2026-06-09T22:00:00Z");
    ctx.close().await;
}

#[tokio::test]
async fn a_firm_that_may_not_is_refused_by_the_route_and_no_mail_is_written() {
    // The entry in the Installateurverzeichnis ends before the package's last due day.
    let dir = data_dir_with("firms/elektro-meier.toml", |text| {
        text.replace("2027-12-31", "2026-12-31")
    });
    let Some(ctx) = ctx_with(Options {
        data_dir: dir,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let result = ctx.import("liste.csv", &sample("liste.csv")).await;
    let id = result["packages"][0]["id"].as_str().unwrap().to_owned();
    let package = ctx.get(&format!("/api/v1/packages/{id}")).await;
    assert_eq!(package["eligibility"]["eligible"], false);
    let reason = &package["eligibility"]["reasons"][0];
    assert_eq!(
        (reason["code"].as_str(), reason["until"].as_str()),
        (Some("nachweis-expired"), Some("2026-12-31"))
    );

    let (status, problem) = ctx
        .call("POST", &format!("/api/v1/packages/{id}/call-off"), None)
        .await;
    assert_eq!(
        (status, problem["code"].as_str()),
        (StatusCode::CONFLICT, Some("not-eligible"))
    );
    assert_eq!(
        problem["detail"],
        "Elektro Meier GmbH darf diese Arbeit am 31.01.2027, dem letzten Fälligkeitstag, nicht ausführen."
    );
    assert_eq!(
        problem["faults"],
        json!([{
            "field": "firm/installateurverzeichnis",
            "code": "nachweis-expired",
            "sentence": "Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2026 abgelaufen."
        }])
    );
    assert_eq!(ctx.count("mail").await, 0);
    assert_eq!(ctx.count("offer_link").await, 0);
    assert_eq!(ctx.count("event").await, 37);
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{id}")).await["state"],
        "proposed"
    );
    assert_eq!(states(&ctx).await, [("created".to_owned(), 37)]);
    ctx.close().await;
}

#[tokio::test]
async fn a_call_off_that_fails_after_the_state_change_leaves_nothing() {
    let Some(ctx) = ctx().await else { return };
    let result = ctx.import("liste.csv", &sample("liste.csv")).await;
    let id = result["packages"][0]["id"].as_str().unwrap().to_owned();
    // The e-mail is the last thing written; from now on it cannot be.
    ctx.owner
        .execute("ALTER TABLE mail ADD CONSTRAINT stop CHECK (false) NOT VALID")
        .await
        .unwrap();
    let (status, problem) = ctx
        .call("POST", &format!("/api/v1/packages/{id}/call-off"), None)
        .await;
    assert_eq!(
        (status, problem["code"].as_str()),
        (StatusCode::INTERNAL_SERVER_ERROR, Some("internal"))
    );
    let package = ctx.get(&format!("/api/v1/packages/{id}")).await;
    assert_eq!(package["state"], "proposed");
    assert!(package.get("answer_due").is_none() && package.get("offered_at").is_none());
    assert_eq!(states(&ctx).await, [("created".to_owned(), 37)]);
    assert_eq!(ctx.count("event").await, 37);
    assert_eq!(ctx.count("job_history").await, 37);
    assert_eq!(ctx.count("offer_link").await, 0);
    assert_eq!(ctx.count("mail").await, 0);

    ctx.owner
        .execute("ALTER TABLE mail DROP CONSTRAINT stop")
        .await
        .unwrap();
    assert_eq!(
        ctx.post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
            .await["state"],
        "offered"
    );
    ctx.close().await;
}

#[tokio::test]
async fn an_unanswered_package_is_unplaced_at_its_deadline_and_can_be_called_off_again() {
    let Some(ctx) = ctx().await else { return };
    let (id, first_key) = ctx.called_off_sample().await;
    // Wednesday 25 November: the deadline has not passed.
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::days(6))
        .await
        .unwrap();
    assert_eq!(packages::lapse(&ctx.state).await.unwrap(), 0);
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{id}")).await["state"],
        "offered"
    );
    // Thursday 26 November, 23:00 in Berlin: still the firm's day.
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::hours(39))
        .await
        .unwrap();
    assert_eq!(packages::lapse(&ctx.state).await.unwrap(), 0);
    let inbox = ctx.get("/api/v1/inbox").await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["kind"], "jobs-uncovered");

    // Friday, 08:00.
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::hours(9))
        .await
        .unwrap();
    assert_eq!(packages::lapse(&ctx.state).await.unwrap(), 1);
    assert_eq!(packages::lapse(&ctx.state).await.unwrap(), 0);
    let package = ctx.get(&format!("/api/v1/packages/{id}")).await;
    assert_eq!(
        (package["state"].as_str(), package["state_label"].as_str()),
        (Some("unplaced"), Some("Offen"))
    );
    assert_eq!(
        package["reason"],
        json!({ "code": "no-answer", "label": "Keine Antwort bis 26.11.2026" })
    );
    assert_eq!(package["history"][2]["cause"], "no-answer");
    assert_eq!(
        states(&ctx).await,
        [("created".to_owned(), 1), ("unplaced".to_owned(), 36)]
    );
    // Offered, then per job unplaced, then the package.
    assert_eq!(ctx.count("event").await, 37 + 1 + 36 + 1);
    let events = ctx.get("/api/v1/events?after=38&limit=500").await;
    let first = &events["items"][0];
    assert_eq!(
        (first["type"].as_str(), first["sequence"].as_str()),
        (Some(catalog::JOB_UNPLACED), Some("0000000002"))
    );
    assert_eq!(
        first["data"]["reason"],
        json!({ "code": "no-answer", "label": "Keine Antwort bis 26.11.2026" })
    );
    assert_eq!(events["items"][36]["type"], catalog::PACKAGE_UNPLACED);
    // The package's own events, read by subject past the 36 of its jobs, in pages.
    let first = ctx
        .get(&format!("/api/v1/events?subject={id}&limit=1"))
        .await;
    assert_eq!(first["items"][0]["type"], catalog::PACKAGE_OFFERED);
    let rest = ctx
        .get(&format!(
            "/api/v1/events?subject={id}&after={}&limit=500",
            first["next"]
        ))
        .await;
    let kinds: Vec<_> = rest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["type"].clone())
        .collect();
    assert_eq!(kinds, [json!(catalog::PACKAGE_UNPLACED)]);
    let after = rest["next"].as_i64().unwrap();
    let none = ctx
        .get(&format!("/api/v1/events?subject={id}&after={after}"))
        .await;
    assert_eq!(
        (
            none["items"].as_array().unwrap().len(),
            none["next"].as_i64()
        ),
        (0, Some(after))
    );
    let other = ctx.get("/api/v1/events?subject=nobody").await;
    assert_eq!(other["items"], json!([]));

    let inbox = ctx.get("/api/v1/inbox").await;
    assert_eq!(
        inbox["items"][0],
        json!({
            "kind": "package-unplaced",
            "title": "36 Zählerwechsel Strom · Elektro Meier GmbH",
            "reason": "Keine Antwort bis 26.11.2026.",
            "since": package["answered_at"],
            "package_id": id,
            "count": 36,
            "job_id": null,
            "flag_id": null,
            "subscription_id": null,
            "firm": null,
            "firm_name": null,
            "statement_id": null,
            "action": { "label": "Erneut abrufen", "kind": "call-off" }
        })
    );
    assert_eq!(
        (
            inbox["items"][1]["title"].as_str(),
            inbox["items"][1]["reason"].as_str(),
            &inbox["items"][1]["postcodes"]
        ),
        (
            Some("1 Auftrag ohne Rahmenvertrag"),
            Some("Kein Rahmenvertrag deckt 48231 ab."),
            &json!(["48231"])
        )
    );
    assert_eq!(inbox["items"][1]["action"]["kind"], "show-jobs");

    // The old link shows what happened and offers nothing.
    let old = ctx.get(&format!("/api/v1/offers/{first_key}")).await;
    assert_eq!(
        (old["state"].as_str(), old["reason"]["code"].as_str()),
        (Some("unplaced"), Some("no-answer"))
    );
    let origin = [("origin", common::PUBLIC_URL.to_owned())];
    let late = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{first_key}/take"),
            &origin,
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (late.status, late.json()["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );

    // Called off again: a new deadline, a new link, and the old one leads nowhere.
    let again = ctx
        .post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
        .await;
    assert_eq!(again["state"], "offered");
    assert_eq!(again["answer_due"], "2026-12-04T23:00:00Z");
    assert!(again.get("reason").is_none() && again.get("answered_at").is_none());
    assert_eq!(again["history"].as_array().unwrap().len(), 4);
    let second_key = ctx.offer_key().await;
    assert_ne!(first_key, second_key);
    assert_eq!(
        ctx.call("GET", &format!("/api/v1/offers/{first_key}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.get(&format!("/api/v1/offers/{second_key}")).await["state"],
        "offered"
    );
    assert_eq!(ctx.count("offer_link").await, 1);
    assert_eq!(ctx.count("mail").await, 2);
    assert_eq!(
        states(&ctx).await,
        [("created".to_owned(), 1), ("offered".to_owned(), 36)]
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_take_at_the_last_second_counts_and_one_after_does_not() {
    let Some(ctx) = ctx().await else { return };
    let (id, key) = ctx.called_off_sample().await;
    // One second past the deadline, before any pass has run.
    ctx.state
        .clock
        .set(&ctx.pool, time::macros::datetime!(2026-11-26 23:00:01 UTC))
        .await
        .unwrap();
    let origin = [("origin", common::PUBLIC_URL.to_owned())];
    let late = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin,
            Some(json!({})),
        )
        .await;
    assert_eq!(late.status, StatusCode::CONFLICT);
    assert_eq!(
        late.json()["detail"],
        "Dieses Paket ist schon beantwortet oder die Antwortfrist ist abgelaufen."
    );
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{id}")).await["state"],
        "offered"
    );
    // The last second of the day is still in time, to its end.
    ctx.state
        .clock
        .set(&ctx.pool, time::macros::datetime!(2026-11-26 22:59:59 UTC))
        .await
        .unwrap();
    let in_time = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin,
            Some(json!({})),
        )
        .await;
    assert_eq!(in_time.status, StatusCode::OK, "{}", in_time.text());
    assert_eq!(in_time.json()["state"], "taken");
    ctx.close().await;
}

#[test]
fn a_data_directory_with_faults_stops_the_start_and_names_each() {
    let dir = data_dir_with("frameworks/elektro-meier.toml", |text| {
        text.replace("done        = \"38.50\"", "done        = \"viel\"")
            .replace(
                "answer_within_working_days",
                "colour = \"red\"\nanswer_within_working_days",
            )
    });
    let catalog = common::repo().join("catalog/example-msb");
    let error = load::load(&catalog, &dir).unwrap_err();
    let lines: Vec<&str> = error.0.iter().map(String::as_str).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with("frameworks/elektro-meier.toml:4:1: Der Schlüssel ‚colour‘ ist nicht vorgesehen. [unknown-key]"), "{lines:?}");
    assert!(
        lines[1].contains("frameworks/elektro-meier.toml:24:15: ‚viel‘ ist kein Preis")
            && lines[1].ends_with("[invalid-price]"),
        "{lines:?}"
    );

    // An address that could add a mail header is no address.
    let dir = data_dir_with("frameworks/elektro-meier.toml", |text| {
        text.replace(
            "auftrag@elektro-meier.example",
            "a@b.example\\nBcc: c@d.example",
        )
    });
    let error = load::load(&catalog, &dir).unwrap_err();
    assert!(error.0[0].ends_with("[invalid-email]"), "{error}");
    // And a directory that is not there says so.
    assert!(load::load(&catalog, &dir.join("nowhere")).is_err());
    assert!(load::load(&catalog, &common::sample_dir()).is_ok());
}

#[tokio::test]
async fn jobs_of_one_arrival_and_firm_form_one_package_and_a_new_arrival_another() {
    let Some(ctx) = ctx().await else { return };
    let first = ctx
        .post(
            "/api/v1/jobs",
            json!({ "documents": [common::document("PM-1"), common::document("PM-2")] }),
        )
        .await;
    let second = ctx
        .post(
            "/api/v1/jobs",
            json!({ "documents": [common::document("PM-3")] }),
        )
        .await;
    assert_eq!(first["packages"][0]["count"], 2);
    assert_eq!(second["packages"][0]["count"], 1);
    let list = ctx.get("/api/v1/packages").await;
    let counts: Vec<u64> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["count"].as_u64().unwrap())
        .collect();
    assert_eq!(counts, [1, 2]);
    assert_eq!(list["items"][0]["not_before"], "2026-12-01");
    assert!(list["items"][0].get("eligibility").is_none());

    // A package all of whose jobs are cancelled cannot be called off.
    let id = second["packages"][0]["id"].as_str().unwrap();
    let job = ctx.get("/api/v1/jobs?q=PM-3").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ctx.post(
        &format!("/api/v1/jobs/{job}/cancel"),
        json!({ "reason": "doppelt" }),
    )
    .await;
    let (status, problem) = ctx
        .call("POST", &format!("/api/v1/packages/{id}/call-off"), None)
        .await;
    assert_eq!(
        (status, problem["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("keine Aufträge mehr")
    );
    let _: Value = ctx.get(&format!("/api/v1/packages/{id}")).await;
    ctx.close().await;
}
