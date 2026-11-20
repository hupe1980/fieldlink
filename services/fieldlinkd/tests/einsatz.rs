//! Einsatz: what a Monteur reaches with his link, and how a visit begins.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{Ctx, ctx};
use serde_json::{Value, json};
use uuid::Uuid;

const FIRM: &str = "elektro-meier";
const TODAY: &str = "2026-11-19";
const TOMORROW: &str = "2026-11-20";

async fn job_of(ctx: &Ctx, reference: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM job WHERE reference = $1")
        .bind(reference)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_monteur_sees_his_assigned_jobs_and_nothing_else() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let (jonas, jonas_id, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let (kemal, kemal_id, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    // Hauptstraße 12 holds PM-4711 and PM-4712, 12 a holds PM-4713.
    let (a, b, c) = (
        job_of(&ctx, "PM-4711").await,
        job_of(&ctx, "PM-4712").await,
        job_of(&ctx, "PM-4713").await,
    );
    let markt = ctx.street_jobs("Am Markt").await;
    ctx.assign(jonas_id, &[a, b, c], TODAY).await;
    ctx.assign(jonas_id, &markt[..1], TOMORROW).await;
    ctx.assign(kemal_id, &markt[1..2], TODAY).await;
    let get = |key: &str, path: String| {
        let (ctx, key) = (&ctx, key.to_owned());
        async move { ctx.with(&key, "GET", &path, None).await }
    };

    let home = get(&jonas, "/api/v1/einsatz".to_owned()).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text());
    let home = home.json();
    assert_eq!(home["person"]["name"], "Jonas Keller");
    assert_eq!(home["firm"]["name"], "Elektro Meier GmbH");
    assert_eq!(home["today"], TODAY);
    assert_eq!(
        home["days"],
        json!([{ "day": TODAY, "open": 3 }, { "day": TOMORROW, "open": 1 }])
    );
    let outcomes: Vec<&str> = home["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|outcome| outcome["code"].as_str().unwrap())
        .collect();
    assert_eq!(outcomes, ["no-access", "nobody-home", "finding", "aborted"]);
    assert_eq!(home["outcomes"][2]["ends_job"], true);
    assert_eq!(home["keep_reasons"].as_array().unwrap().len(), 4);
    assert_eq!(
        home["limits"],
        json!({ "photo_bytes": 6 * 1024 * 1024, "photo_max_side": 4096,
                "photo_min_long_side": 256, "retakes_before_keep": 2, "dark_below": 40 })
    );

    // The day, by building.
    let day = get(&jonas, "/api/v1/einsatz/jobs".to_owned()).await.json();
    assert_eq!(day["day"], TODAY);
    let buildings = day["buildings"].as_array().unwrap();
    assert_eq!(buildings.len(), 2);
    assert_eq!(buildings[0]["house_number"], "12");
    assert_eq!(buildings[0]["addition"], Value::Null);
    let ids = |building: &Value| -> Vec<String> {
        let jobs = building["jobs"].as_array().unwrap().iter();
        jobs.map(|job| job["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let mut first = ids(&buildings[0]);
    first.sort();
    let mut expected = vec![a.to_string(), b.to_string()];
    expected.sort();
    assert_eq!(first, expected);
    assert_eq!(ids(&buildings[1]), [c.to_string()]);
    let job = &buildings[0]["jobs"][0];
    assert_eq!(job["state"], "open");
    assert_eq!(job["state_label"], "offen");
    assert_eq!(job["attempts_allowed"], 2);
    assert_eq!(job["visit"], Value::Null);
    let other = get(&jonas, format!("/api/v1/einsatz/jobs?day={TOMORROW}")).await;
    assert_eq!(ids(&other.json()["buildings"][0]), [markt[0].to_string()]);
    let bad = get(&jonas, "/api/v1/einsatz/jobs?day=morgen".to_owned()).await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);

    let serials = get(&jonas, "/api/v1/einsatz/serials".to_owned())
        .await
        .json();
    assert_eq!(serials["items"].as_array().unwrap().len(), 4);
    assert!(serials["items"].as_array().unwrap().iter().any(|item| {
        item["job_id"] == json!(a) && item["serial"] == "1ESY1160123456" && item["day"] == TODAY
    }));

    // One job with its steps.
    let detail = get(&jonas, format!("/api/v1/einsatz/jobs/{b}"))
        .await
        .json();
    assert_eq!(detail["job_type_name"], "Zählerwechsel Strom");
    assert_eq!(detail["street"], "Hauptstraße");
    assert_eq!(
        detail["registers"],
        json!([{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" }])
    );
    assert_eq!(detail["sharp_threshold"], 100);
    assert_eq!(detail["steps"].as_array().unwrap().len(), 2);
    assert_eq!(detail["steps"][0]["captures"][0]["expect"], "device.serial");
    assert_eq!(
        detail["steps"][0]["captures"][2]["checks"],
        json!(["sharp"])
    );
    assert_eq!(detail["photos"], json!([]));

    // Another's job, an unassigned job and an unknown one answer alike.
    let unknown = get(&jonas, format!("/api/v1/einsatz/jobs/{}", Uuid::now_v7())).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    for theirs in [markt[1], markt[2]] {
        let read = get(&jonas, format!("/api/v1/einsatz/jobs/{theirs}")).await;
        assert_eq!(read.status, StatusCode::NOT_FOUND);
        assert_eq!(read.bytes, unknown.bytes);
        let path = format!("/api/v1/einsatz/jobs/{theirs}/visit");
        let start = ctx.with(&jonas, "POST", &path, Some(json!({}))).await;
        assert_eq!(start.status, StatusCode::NOT_FOUND);
    }
    let visits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM visit")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(visits, 0);

    // The catalogue of his jobs, and no other.
    let version = detail["catalog_version"].as_str().unwrap();
    let files = get(&kemal, format!("/api/v1/einsatz/catalogs/{version}")).await;
    assert_eq!(files.status, StatusCode::OK, "{}", files.text());
    assert_eq!(
        files.headers["cache-control"],
        "private, max-age=31536000, immutable"
    );
    let files = files.json();
    assert_eq!(files["version"], version);
    assert_eq!(files["files"][0]["path"], "catalog.toml");
    let other = format!("sha256:{}", "0".repeat(64));
    let none = get(&jonas, format!("/api/v1/einsatz/catalogs/{other}")).await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
    let (idle, _, _) = ctx.monteur_key(FIRM, "lea-brandt").await;
    let none = get(&idle, format!("/api/v1/einsatz/catalogs/{version}")).await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
    ctx.close().await;
}

#[tokio::test]
async fn a_visit_begins_once_and_can_be_taken_back() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let (jonas, jonas_id, link) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let (kemal, kemal_id, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    let (lea, lea_id, _) = ctx.monteur_key(FIRM, "lea-brandt").await;
    let job = job_of(&ctx, "PM-4712").await;
    let other = job_of(&ctx, "PM-4711").await;
    ctx.assign(jonas_id, &[job], TODAY).await;
    ctx.assign(lea_id, &[other], TODAY).await;
    let path = format!("/api/v1/einsatz/jobs/{job}/visit");

    // Lea's Nachweis has ended: she begins nothing, and is told why.
    let refused = ctx
        .with(
            &lea,
            "POST",
            &format!("/api/v1/einsatz/jobs/{other}/visit"),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text());
    let refused = refused.json();
    assert_eq!(refused["code"], "not-eligible");
    assert_eq!(refused["faults"][0]["field"], "/person");
    assert!(
        refused["faults"][0]["sentence"]
            .as_str()
            .unwrap()
            .contains("31.10.2026")
    );

    let visit = ctx.start(&jonas, job).await;
    let again = ctx.with(&jonas, "POST", &path, Some(json!({}))).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["id"], json!(visit));
    assert_eq!(again.json()["attempt"], 1);
    let row = sqlx::query_as::<_, (Uuid, String, String, Uuid, String)>(
        "SELECT monteur_id, firm, person, started_link, state FROM visit WHERE id = $1",
    )
    .bind(visit)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            jonas_id,
            FIRM.to_owned(),
            "jonas-keller".to_owned(),
            link,
            "open".to_owned()
        )
    );
    let day = ctx
        .with(&jonas, "GET", "/api/v1/einsatz/jobs", None)
        .await
        .json();
    let shown = &day["buildings"][0]["jobs"][0];
    assert_eq!(shown["state"], "started");
    assert_eq!(shown["visit"]["id"], json!(visit));

    // Somebody else, given the job meanwhile, cannot begin it too.
    ctx.assign(kemal_id, &[job], TODAY).await;
    let conflict = ctx.with(&kemal, "POST", &path, Some(json!({}))).await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json()["code"], "conflict");
    assert_eq!(
        conflict.json()["detail"],
        "Diesen Auftrag hat gerade jemand anderes begonnen."
    );
    // A visit of somebody else is unknown.
    let abandon = format!("/api/v1/einsatz/visits/{visit}/abandon");
    let theirs = ctx.with(&kemal, "POST", &abandon, Some(json!({}))).await;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND);
    ctx.assign(jonas_id, &[job], TODAY).await;

    // „Doch nicht begonnen" counts nothing.
    let back = ctx.with(&jonas, "POST", &abandon, Some(json!({}))).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.text());
    assert_eq!(back.json()["job"]["state"], "open");
    assert_eq!(back.json()["job"]["failed_visits"], 0);
    let twice = ctx.with(&jonas, "POST", &abandon, Some(json!({}))).await;
    assert_eq!(twice.status, StatusCode::CONFLICT);
    assert_eq!(twice.json()["code"], "wrong-state");
    let causes: Vec<String> =
        sqlx::query_scalar("SELECT cause FROM job_history WHERE job_id = $1 ORDER BY seq")
            .bind(job)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(causes.last().map(String::as_str), Some("visit-abandoned"));
    let second = ctx.start(&jonas, job).await;
    assert_ne!(second, visit);
    let attempt: i16 = sqlx::query_scalar("SELECT attempt FROM visit WHERE id = $1")
        .bind(second)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(attempt, 1);
    ctx.close().await;
}
