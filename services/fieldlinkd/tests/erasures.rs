//! `erasure@1` on the road: what goes, what stays, the Confirmation and its event,
//! repetitions, conflicts and refusals.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, SYSTEM, bearer, catalog, ctx};
use serde_json::{Value, json};

fn erasure(id: &str, subject: &Value, also: &[Value]) -> Value {
    json!({
        "specversion": "1.0",
        "id": id,
        "source": "urn:esales:customerd:tenant:stadtwerke-musterstadt",
        "type": "de.esales.party.erased",
        "dataschema": "urn:open-utility-stack:erasure:1",
        "datacontenttype": "application/json",
        "data": {
            "profile": "erasure@1",
            "client_reference": "dsar-2026-11-0173",
            "subject": subject,
            "also_known_as": also,
            "basis": "request",
            "erased_at": "2026-11-19T07:30:00Z",
            "confirm_to": "http://127.0.0.1:9/confirmations"
        }
    })
}

async fn send(ctx: &common::Ctx, token: &str, body: Value) -> common::Answer {
    ctx.request("POST", "/api/v1/erasures", &[bearer(token)], Some(body))
        .await
}

/// The Confirmation's schema: the vendored profile's `$defs/Confirmation`.
fn confirmation_schema() -> jsonschema::Validator {
    let contracts = common::repo().join("schemas/contracts");
    let read = |path: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(contracts.join(path)).unwrap()).unwrap()
    };
    let mut registry = jsonschema::Registry::new();
    for path in [
        "common/time.schema.json",
        "common/reference.schema.json",
        "profiles/erasure@1.schema.json",
    ] {
        let schema = read(path);
        let id = schema["$id"].as_str().unwrap().to_owned();
        registry = registry.add(id, schema).unwrap();
    }
    let registry: &'static _ = Box::leak(Box::new(registry.prepare().unwrap()));
    jsonschema::options()
        .should_validate_formats(true)
        .with_registry(registry)
        .build(&json!({ "$ref": catalog::ERASURE_CONFIRMATION }))
        .unwrap()
}

#[tokio::test]
async fn an_erasure_takes_the_household_data_and_confirms_what_stays() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let submitted = road.job;
    ctx.submit(&road.key, submitted).await;
    let failing = ctx.job_of("PM-4714").await;
    let outcome = json!({ "outcome": "no-access", "reason": "room-locked",
                          "note": "Hund im Garten, Frau Beispiel ruft zurück", "photo": "sample" });
    ctx.fail(&road.key, failing, outcome).await;
    let untouched = ctx.job_of("PM-4713").await;
    let digests: Vec<String> = sqlx::query_scalar(
        "SELECT p.digest FROM photo p JOIN visit v ON v.id = p.visit_id WHERE v.job_id = ANY($1)",
    )
    .bind([submitted, failing])
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert!(digests.len() >= 3);
    let serial: String = sqlx::query_scalar("SELECT serial FROM job WHERE id = $1")
        .bind(failing)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();

    // The client's system names one job by its reference and another by its meter.
    let body = erasure(
        "0193a1b2-7c3d-7e4f-8a9b-0c1d2e3f4a5b",
        &json!({ "kind": "job", "id": "PM-4712", "scheme": "esales" }),
        &[json!({ "kind": "device", "id": serial, "scheme": "imsys" })],
    );
    let answer = send(&ctx, SYSTEM, body.clone()).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let confirmation = answer.json();
    // PM-4712 waits for its acceptance, so its Gutschrift line is still to come.
    assert_eq!(confirmation["outcome"], "retained");
    assert_eq!(
        confirmation["retained"],
        json!([{ "category": "invoices",
                 "basis": "Art. 17(3)(b) GDPR with § 147 Abs. 1 Nr. 4 AO, § 14b UStG",
                 "until": "2035-12-31" }])
    );
    assert_eq!(
        confirmation["erasure"],
        "0193a1b2-7c3d-7e4f-8a9b-0c1d2e3f4a5b"
    );
    assert_eq!(confirmation["consumer"], "fieldlink");
    let faults: Vec<String> = confirmation_schema()
        .iter_errors(&confirmation)
        .map(|error| error.to_string())
        .collect();
    assert!(faults.is_empty(), "{faults:?}");
    let sample = common::repo().join("tests/contracts/erasure@1.confirmation.json");
    // The test clock moves on during the road: the sample pins the instant.
    let mut pinned = confirmation.clone();
    pinned["done_at"] = json!("2026-11-19T07:00:00Z");
    let pretty = format!("{}\n", serde_json::to_string_pretty(&pinned).unwrap());
    if std::env::var_os("FIELDLINK_BLESS").is_some() {
        std::fs::write(&sample, &pretty).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&sample).unwrap(), pretty);

    // Name, address, notes, captures, photos and result documents are gone.
    for job in [submitted, failing] {
        let row: (Option<String>, Option<String>, Value, bool) = sqlx::query_as(
            "SELECT customer_name, street, document, erased_at IS NOT NULL FROM job WHERE id = $1",
        )
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        assert_eq!((row.0, row.1), (None, None));
        assert!(row.2.get("site").is_none() && row.2.get("customer").is_none());
        assert!(row.3);
        let kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM visit WHERE job_id = $1
               AND (note IS NOT NULL OR outcome_photo IS NOT NULL OR captures <> '{}'::jsonb)",
        )
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        assert_eq!(kept, 0);
        let shown = ctx.get(&format!("/api/v1/jobs/{job}")).await;
        assert!(shown["erased_at"].is_string());
        assert_eq!(shown["customer_name"], Value::Null);
        let text = shown.to_string();
        for gone in ["Hauptstraße", "Hund im Garten", "45210.5", "Beispiel"] {
            assert!(!text.contains(gone), "{gone} in {text}");
        }
    }
    let photos: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM photo p JOIN visit v ON v.id = p.visit_id WHERE v.job_id = ANY($1)",
    )
    .bind([submitted, failing])
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(photos, 0);
    for digest in &digests {
        assert!(ctx.state.blobs.get(digest).is_none(), "{digest}");
    }
    let documents: Vec<String> =
        sqlx::query_scalar("SELECT document FROM result WHERE job_id = $1")
            .bind(submitted)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(documents, [""]);
    for path in [
        format!("/api/v1/jobs/{submitted}/record"),
        format!("/api/v1/jobs/{submitted}/result"),
    ] {
        let (status, problem) = ctx.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::GONE, "{path}");
        assert_eq!(problem["code"], "erased");
        assert_eq!(
            problem["detail"],
            "Die Daten des Haushalts wurden am 19.11.2026 auf Verlangen des Auftraggebers gelöscht."
        );
    }

    // The open job was cancelled first; the third job of the house is untouched.
    let failed = ctx.get(&format!("/api/v1/jobs/{failing}")).await;
    assert_eq!(failed["state"], "cancelled");
    let street: Option<String> = sqlx::query_scalar("SELECT street FROM job WHERE id = $1")
        .bind(untouched)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(street.is_some());

    // The Confirmation travels as an event under the profile; a dataschema has no fragment.
    let events = ctx.get("/api/v1/events?limit=200").await;
    let items = events["items"].as_array().unwrap();
    let confirmed: Vec<&Value> = items
        .iter()
        .filter(|event| event["type"] == catalog::ERASURE_CONFIRMED)
        .collect();
    assert_eq!(confirmed.len(), 1);
    assert_eq!(
        confirmed[0]["dataschema"],
        "urn:open-utility-stack:erasure:1"
    );
    assert_eq!(confirmed[0]["data"], confirmation);
    assert_eq!(confirmed[0]["dataregulation"], "GDPR");
    let cancelled = items
        .iter()
        .find(|event| event["type"] == catalog::JOB_CANCELLED && event["subject"] == "PM-4714")
        .unwrap();
    assert_eq!(
        cancelled["data"]["reason"],
        "Daten des Haushalts auf Verlangen des Auftraggebers gelöscht"
    );

    // The same erasure again answers the same; another body or caller is a conflict.
    let again = send(&ctx, SYSTEM, body.clone()).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json(), confirmation);
    let mut other = body.clone();
    other["data"]["basis"] = json!("order");
    assert_eq!(send(&ctx, SYSTEM, other).await.status, StatusCode::CONFLICT);
    assert_eq!(
        send(&ctx, COORDINATOR, body).await.status,
        StatusCode::CONFLICT
    );
    assert_eq!(ctx.count("erasure").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_settled_job_keeps_its_gutschrift_and_says_until_when() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let job = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, job).await;
    let accepted = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/acceptance"),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let path = "/api/v1/statements/elektro-meier-2026-w47";
    let before = ctx.get(path).await;
    assert_eq!(before["state"], "sealed");

    let body = erasure("erasure-2", &json!({ "kind": "job", "id": "PM-4711" }), &[]);
    let confirmation = send(&ctx, SYSTEM, body).await.json();
    assert_eq!(confirmation["outcome"], "retained");
    assert_eq!(confirmation["retained"][0]["until"], "2034-12-31");
    let after = ctx.get(path).await;
    assert_eq!(after["digest"], before["digest"]);
    assert_eq!(after["line_count"], before["line_count"]);
    ctx.close().await;
}

#[tokio::test]
async fn nothing_held_and_what_is_refused() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let before: Option<String> =
        sqlx::query_scalar("SELECT street FROM job WHERE reference = 'PM-4711'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();

    // `confirm_to` is never called: the answer leaves over the subscriptions only.
    let receiver = common::Receiver::start().await;
    let mut pointed = erasure("e-0", &json!({ "kind": "job", "id": "PM-0000" }), &[]);
    pointed["data"]["confirm_to"] = json!(receiver.url("/confirmations"));
    assert_eq!(send(&ctx, SYSTEM, pointed).await.status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(receiver.got().is_empty());

    // A prefix of a reference names nothing.
    let none = send(
        &ctx,
        SYSTEM,
        erasure("e-1", &json!({ "kind": "job", "id": "PM-471" }), &[]),
    )
    .await;
    assert_eq!(none.status, StatusCode::OK, "{}", none.text());
    assert_eq!(none.json()["outcome"], "none-held");
    assert!(none.json().get("retained").is_none());

    let mut wrong = erasure("e-2", &json!({ "kind": "job", "id": "PM-4711" }), &[]);
    wrong["dataschema"] = json!("urn:open-utility-stack:appointment:1");
    let refused = send(&ctx, SYSTEM, wrong).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "invalid-input");

    // The subject's id becomes an event's subject, and the envelope is read strictly.
    let odd = erasure("e-6", &json!({ "kind": "job", "id": "PM-\u{FDD0}" }), &[]);
    assert_eq!(
        send(&ctx, SYSTEM, odd).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut bad_id = erasure("e-7", &json!({ "kind": "job", "id": "PM-4711" }), &[]);
    bad_id["id"] = json!("e-\u{7}");
    assert_eq!(
        send(&ctx, SYSTEM, bad_id).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let mut unknown = erasure("e-3", &json!({ "kind": "job", "id": "PM-4711" }), &[]);
    unknown["data"]["basis"] = json!("whim");
    let refused = send(&ctx, SYSTEM, unknown).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["faults"][0]["field"], "/data/basis");

    let many: Vec<Value> = (0..100)
        .map(|n| json!({ "kind": "account", "id": format!("VK-{n}") }))
        .collect();
    let refused = send(
        &ctx,
        SYSTEM,
        erasure("e-4", &json!({ "kind": "job", "id": "PM-4711" }), &many),
    )
    .await;
    assert_eq!(refused.json()["code"], "limit");

    let subscriber = send(
        &ctx,
        common::SUBSCRIBER,
        erasure("e-5", &json!({ "kind": "job", "id": "PM-4711" }), &[]),
    )
    .await;
    assert_eq!(subscriber.status, StatusCode::FORBIDDEN);

    let after: Option<String> =
        sqlx::query_scalar("SELECT street FROM job WHERE reference = 'PM-4711'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(after, before);
    assert_eq!(ctx.count("erasure").await, 2);
    ctx.close().await;
}

#[tokio::test]
async fn a_device_names_only_the_jobs_that_arrived_before_the_erasure() {
    let Some(ctx) = ctx().await else { return };
    ctx.road().await;
    let later = ctx.job_of("PM-4713").await;
    let serial: String = sqlx::query_scalar("SELECT serial FROM job WHERE id = $1")
        .bind(later)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    // The meter stays in the building: the household erased the day before is not
    // the one this job was sent for.
    let mut body = erasure(
        "0193a1b2-7c3d-7e4f-8a9b-0c1d2e3f4a60",
        &json!({ "kind": "device", "id": serial, "scheme": "imsys" }),
        &[],
    );
    body["data"]["erased_at"] = json!("2026-11-18T12:00:00Z");
    let answer = send(&ctx, SYSTEM, body).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.json()["outcome"], "none-held");
    let name: Option<String> = sqlx::query_scalar("SELECT customer_name FROM job WHERE id = $1")
        .bind(later)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(name.is_some());
}
