//! Jobs over the interface: arrival, repetition, reading, credentials, the store's guards.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{COORDINATOR, Options, SYSTEM, bearer, catalog, ctx, ctx_with, document};
use serde_json::{Value, json};
use sqlx::Executor;
use tower::ServiceExt;

fn faults(row: &Value) -> Vec<(String, String)> {
    row["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["field"].as_str().unwrap().to_owned(),
                f["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_fault_of_a_document_is_reported_and_nothing_is_stored() {
    let Some(ctx) = ctx().await else { return };
    let mut bad = document("PM-1");
    bad["type"] = json!("zaehlertausch");
    bad["not_before"] = json!("2027-02-01");
    bad["registers"] = json!([{ "code": "1.8.1" }]);
    for dry_run in ["true", "false"] {
        let result = ctx
            .post(
                &format!("/api/v1/jobs?dry_run={dry_run}"),
                json!({ "documents": [bad] }),
            )
            .await;
        assert_eq!(result["summary"]["refused"], 1);
        let row = &result["rows"][0];
        assert_eq!(
            (row["index"].as_u64(), row["reference"].as_str()),
            (Some(0), Some("PM-1"))
        );
        assert_eq!(row["outcome"], "refused");
        assert_eq!(
            faults(row),
            [
                ("/type".to_owned(), "unknown-job-type".to_owned()),
                ("/not_before".to_owned(), "window-inverted".to_owned()),
                ("/registers/0/unit".to_owned(), "missing-unit".to_owned()),
            ]
        );
        assert!(
            row["faults"][2]["sentence"]
                .as_str()
                .unwrap()
                .contains("fehlt die Einheit")
        );
    }
    assert_eq!(ctx.count("job").await, 0);
    assert_eq!(ctx.count("event").await, 0);
    ctx.close().await;
}

#[tokio::test]
async fn three_documents_one_invalid_as_a_dry_run_and_for_real() {
    let Some(ctx) = ctx().await else { return };
    let mut invalid = document("PM-2");
    invalid["site"]["postcode"] = json!("4814");
    let body = json!({ "documents": [document("PM-1"), invalid, document("PM-3")] });

    let dry = ctx.post("/api/v1/jobs?dry_run=true", body.clone()).await;
    assert_eq!(dry["dry_run"], true);
    assert_eq!(
        dry["summary"],
        json!({ "ready": 2, "created": 0, "existing": 0, "conflict": 0, "refused": 1, "uncovered": 0 })
    );
    assert_eq!(dry["rows"].as_array().unwrap().len(), 1);
    assert_eq!(dry["rows"][0]["faults"][0]["field"], "/site/postcode");
    assert!(dry.get("arrival_id").is_none() && dry.get("packages").is_none());
    assert_eq!(ctx.count("job").await, 0);
    assert_eq!(ctx.count("arrival").await, 0);

    // For real, by the client system, twice under one key: one answer, two jobs.
    let headers = [bearer(SYSTEM), ("idempotency-key", "batch-1".to_owned())];
    let first = ctx
        .request("POST", "/api/v1/jobs", &headers, Some(body.clone()))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert!(first.headers.get("idempotent-replayed").is_none());
    assert_eq!(first.json()["summary"]["created"], 2);
    assert_eq!(first.json()["packages"][0]["count"], 2);
    let second = ctx
        .request("POST", "/api/v1/jobs", &headers, Some(body.clone()))
        .await;
    assert_eq!(second.headers["idempotent-replayed"], "true");
    assert_eq!(second.json(), first.json());
    assert_eq!(ctx.count("job").await, 2);
    assert_eq!(ctx.count("package").await, 1);

    // The key with another request is refused; another role has its own keys.
    let other = json!({ "documents": [document("PM-9")] });
    let mismatch = ctx
        .request("POST", "/api/v1/jobs", &headers, Some(other.clone()))
        .await;
    assert_eq!(mismatch.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(mismatch.json()["code"], "idempotency-mismatch");
    assert_eq!(mismatch.headers["content-type"], "application/problem+json");
    let as_coordinator = [
        bearer(COORDINATOR),
        ("idempotency-key", "batch-1".to_owned()),
    ];
    let own = ctx
        .request("POST", "/api/v1/jobs", &as_coordinator, Some(other))
        .await;
    assert_eq!(own.json()["summary"]["created"], 1);

    // Without a key the repetition acts again and finds everything there.
    let again = ctx.post("/api/v1/jobs", body).await;
    assert_eq!(again["summary"]["existing"], 2);
    assert_eq!(again["summary"]["created"], 0);
    assert_eq!(ctx.count("job").await, 3);
    ctx.close().await;
}

#[tokio::test]
async fn a_known_reference_is_existing_or_a_conflict_and_never_overwritten() {
    let Some(ctx) = ctx().await else { return };
    ctx.post("/api/v1/jobs", json!({ "documents": [document("PM-1")] }))
        .await;
    // The same job, its keys in another order and an empty list left out.
    let mut same = document("PM-1");
    same.as_object_mut().unwrap().remove("facts");
    let mut moved = document("PM-1");
    moved["site"]["house_number"] = json!("14");
    for dry_run in ["true", "false"] {
        let result = ctx
            .post(
                &format!("/api/v1/jobs?dry_run={dry_run}"),
                json!({ "documents": [same, moved, document("PM-1")] }),
            )
            .await;
        let outcomes: Vec<&str> = result["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["outcome"].as_str().unwrap())
            .collect();
        // The second and third name a reference the request already has.
        assert_eq!(outcomes, ["existing", "refused", "refused"]);
        assert_eq!(
            result["rows"][1]["faults"][0]["code"],
            "duplicate-reference-in-file"
        );
    }
    let conflict = ctx
        .post("/api/v1/jobs", json!({ "documents": [moved] }))
        .await;
    assert_eq!(conflict["summary"]["conflict"], 1);
    assert_eq!(conflict["rows"][0]["outcome"], "conflict");
    assert!(
        conflict["rows"][0]["faults"][0]["sentence"]
            .as_str()
            .unwrap()
            .contains("bleibt unverändert")
    );
    let stored: String =
        sqlx::query_scalar("SELECT house_number FROM job WHERE reference = 'PM-1'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(stored, "12");
    assert_eq!(ctx.count("job").await, 1);
    assert_eq!(ctx.count("event").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn two_arrivals_at_once_create_one_job() {
    let Some(ctx) = ctx().await else { return };
    let documents: Vec<Value> = (0..50).map(|n| document(&format!("PM-{n}"))).collect();
    let body = json!({ "documents": documents });
    let (a, b) = tokio::join!(
        ctx.post("/api/v1/jobs", body.clone()),
        ctx.post("/api/v1/jobs", body.clone())
    );
    let created = |r: &Value| r["summary"]["created"].as_u64().unwrap();
    let existing = |r: &Value| r["summary"]["existing"].as_u64().unwrap();
    assert_eq!(created(&a) + created(&b), 50);
    assert_eq!(existing(&a) + existing(&b), 50);
    assert_eq!(ctx.count("job").await, 50);
    assert_eq!(ctx.count("event").await, 50);
    assert_eq!(ctx.count("job_history").await, 50);
    let packages: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(count), 0)::bigint FROM package")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(packages, 50);
    ctx.close().await;
}

#[tokio::test]
async fn history_and_events_are_append_only() {
    let Some(ctx) = ctx().await else { return };
    ctx.post("/api/v1/jobs", json!({ "documents": [document("PM-1")] }))
        .await;
    for statement in [
        "UPDATE event SET subject = 'x'",
        "DELETE FROM event",
        "UPDATE job_history SET cause = 'x'",
        "DELETE FROM job_history",
        "TRUNCATE event",
        "TRUNCATE job_history",
        "ALTER TABLE event DISABLE TRIGGER event_append_only",
        "DROP TRIGGER job_history_append_only ON job_history",
    ] {
        // The runtime role has no such right.
        let refused = ctx.pool.execute(statement).await.unwrap_err();
        let code = refused
            .as_database_error()
            .and_then(|e| e.code().map(std::borrow::Cow::into_owned));
        assert_eq!(code.as_deref(), Some("42501"), "{statement}");
    }
    for statement in ["UPDATE event SET subject = 'x'", "DELETE FROM job_history"] {
        // And the trigger refuses even the owner.
        let refused = ctx.owner.execute(statement).await.unwrap_err();
        assert!(
            refused.to_string().contains("append-only"),
            "{statement}: {refused}"
        );
    }
    assert_eq!(ctx.count("event").await, 1);
    assert_eq!(ctx.count("job_history").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn quotes_and_separators_are_text_in_a_reference_and_in_a_search() {
    let Some(ctx) = ctx().await else { return };
    let hostile = "PM'; DROP TABLE job; --";
    let mut odd = document(hostile);
    odd["customer"]["name"] = json!("O'Brien \"Bobby\"; --");
    odd["site"]["street"] = json!("100%_Weg");
    let mut plain = document("PM-2");
    plain["site"]["street"] = json!("100 Meter Weg");
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": [odd, plain] }))
        .await;
    assert_eq!(result["summary"]["created"], 2);

    let search = |q: &str| {
        let path = format!(
            "/api/v1/jobs?q={}",
            q.replace('%', "%25")
                .replace(' ', "%20")
                .replace('\'', "%27")
                .replace(';', "%3B")
                .replace('"', "%22")
        );
        let ctx = &ctx;
        async move {
            let found = ctx.get(&path).await;
            found["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|j| j["reference"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(search("PM'; DROP").await, [hostile]);
    assert_eq!(search("pm'").await, [hostile]);
    assert_eq!(search("o'brien \"").await, [hostile]);
    assert_eq!(search("' OR '1'='1").await, Vec::<String>::new());
    // The wildcards of the database are characters here.
    assert_eq!(search("100%").await, [hostile]);
    assert_eq!(search("100%_w").await, [hostile]);
    assert_eq!(search("%").await, Vec::<String>::new());
    assert_eq!(search("_").await, Vec::<String>::new());
    assert_eq!(search("100").await.len(), 2);
    assert_eq!(search("1ESY1160").await.len(), 2);
    assert_eq!(search("4814").await.len(), 2);
    assert_eq!(ctx.count("job").await, 2);

    let id = ctx.get("/api/v1/jobs?q=PM%27").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        ctx.get(&format!("/api/v1/jobs/{id}")).await["reference"],
        hostile
    );
    let events = ctx.get("/api/v1/events").await;
    assert_eq!(events["items"][0]["subject"], hostile);
    ctx.close().await;
}

/// A request for each route of the document, with something in each place of the path.
fn request_for(method: &str, path: &str) -> (String, String) {
    let path = path
        .replace("{id}", "01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10")
        .replace("{key}", &"k".repeat(43));
    (method.to_owned(), path)
}

#[tokio::test]
async fn every_route_but_health_needs_a_credential_outside_development_mode() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let table = fieldlinkd::route_table();
    assert!(table.len() >= 29, "{table:?}");
    let mut closed = 0;
    for (method, path) in &table {
        let (method, uri) = request_for(method, path);
        let body = (method != "GET").then(|| json!({}));
        let none = ctx.request(&method, &uri, &[], body.clone()).await;
        let in_query = ctx
            .request(
                &method,
                &format!("{uri}?token={COORDINATOR}&access_token={COORDINATOR}"),
                &[],
                body.clone(),
            )
            .await;
        if path.starts_with("/.well-known/") {
            assert_eq!(none.status, StatusCode::OK, "{method} {path}");
        } else if path.starts_with("/api/v1/dev/") {
            // Not there at all, with or without a credential.
            let with = ctx
                .request(&method, &uri, &[bearer(COORDINATOR)], body)
                .await;
            for answer in [&none, &with] {
                assert_eq!(answer.status, StatusCode::NOT_FOUND, "{method} {path}");
                assert_eq!(answer.json()["code"], "not-found");
            }
        } else if path.starts_with("/api/v1/offers/") || path.starts_with("/api/v1/household/") {
            // The key is the credential, and this one opens nothing.
            assert!(
                matches!(none.status, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN),
                "{method} {path}: {}",
                none.status
            );
        } else {
            for answer in [&none, &in_query] {
                assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{method} {path}");
                assert_eq!(answer.json()["code"], "unauthorised");
                assert_eq!(answer.headers["content-type"], "application/problem+json");
                assert!(!answer.text().contains(COORDINATOR));
            }
            closed += 1;
        }
    }
    assert!(closed >= 17, "{closed}");
    // An address that is no route of the interface is no screen either.
    let unknown = ctx
        .request("GET", "/api/v1/frameworks", &[bearer(COORDINATOR)], None)
        .await;
    assert_eq!(
        (unknown.status, unknown.json()["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not-found"))
    );

    // A credential that arrived over plain HTTP is not accepted.
    let plain = [
        bearer(COORDINATOR),
        ("x-forwarded-proto", "http".to_owned()),
    ];
    assert_eq!(
        ctx.request("GET", "/api/v1/me", &plain, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    let me = ctx
        .request("GET", "/api/v1/me", &[bearer(COORDINATOR)], None)
        .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(
        (
            me.json()["role"].as_str(),
            me.json()["development"].as_bool()
        ),
        (Some("coordinator"), Some(false))
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_client_system_sends_and_reads_jobs_and_nothing_more() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let system = [bearer(SYSTEM)];
    for (method, path) in fieldlinkd::route_table() {
        let coordinator_only = ["/api/v1/packages", "/api/v1/inbox", "/api/v1/arrivals"]
            .iter()
            .any(|prefix| path.starts_with(prefix));
        if !coordinator_only {
            continue;
        }
        let (method, uri) = request_for(&method, &path);
        let body = (method != "GET").then(|| json!({}));
        let answer = ctx.request(&method, &uri, &system, body).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(answer.json()["code"], "forbidden");
        assert!(
            answer.json()["detail"]
                .as_str()
                .unwrap()
                .contains("Koordination")
        );
    }
    for path in [
        "/api/v1/me",
        "/api/v1/jobs",
        "/api/v1/events",
        "/openapi.json",
    ] {
        assert_eq!(
            ctx.request("GET", path, &system, None).await.status,
            StatusCode::OK,
            "{path}"
        );
    }
    ctx.close().await;
}

#[tokio::test]
async fn a_job_is_read_as_it_was_sent_with_its_history_and_why() {
    let Some(ctx) = ctx().await else { return };
    let mut sent = document(" PM 4711/ä ");
    sent["assets"] = json!(["DE 000562 / x", "00042"]);
    let mut outside = document("PM-2");
    outside["site"]["postcode"] = json!("48231");
    outside.as_object_mut().unwrap().remove("registers");
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": [sent, outside] }))
        .await;
    assert_eq!(result["summary"]["uncovered"], 1);
    assert_eq!(result["uncovered"][0]["postcode"], "48231");

    let list = ctx.get("/api/v1/jobs").await;
    let (first, second) = (&list["items"][0], &list["items"][1]);
    assert_eq!(first["reference"], " PM 4711/ä ");
    assert_eq!(
        (first["covered"].as_bool(), first["firm_name"].as_str()),
        (Some(true), Some("Elektro Meier GmbH"))
    );
    assert_eq!(
        (first["state"].as_str(), first["state_label"].as_str()),
        (Some("created"), Some("Angelegt"))
    );
    assert_eq!(first["job_type_name"], "Zählerwechsel Strom");
    assert_eq!(
        (
            second["covered"].as_bool(),
            second["firm"].is_null(),
            second["package_id"].is_null()
        ),
        (Some(false), true, true)
    );
    assert_eq!(
        ctx.get("/api/v1/jobs?covered=false").await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ctx.get("/api/v1/jobs?state=created&limit=1").await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let id = first["id"].as_str().unwrap();
    let job = ctx.get(&format!("/api/v1/jobs/{id}")).await;
    assert_eq!(job["document"]["reference"], " PM 4711/ä ");
    assert_eq!(job["document"]["assets"], json!(["DE 000562 / x", "00042"]));
    assert_eq!(job["not_before"], "2026-12-01");
    assert_eq!(job["catalog_version"], ctx.state.catalog.version().as_str());
    assert_eq!(job["history"].as_array().unwrap().len(), 1);
    assert_eq!(
        (
            job["history"][0]["from"].is_null(),
            job["history"][0]["to"].as_str(),
            job["history"][0]["label"].as_str()
        ),
        (true, Some("created"), Some("Auftrag angelegt"))
    );
    // A job that names no register has those of its job type.
    let other = ctx
        .get(&format!("/api/v1/jobs/{}", second["id"].as_str().unwrap()))
        .await;
    assert_eq!(
        other["document"]["registers"],
        json!([{ "code": "1.8.0", "unit": "kWh" }])
    );

    let why = ctx.get(&format!("/api/v1/jobs/{id}/why")).await;
    assert_eq!(why["assignment"]["lot"], "innenstadt");
    assert_eq!(
        why["assignment"]["sentence"],
        "Der Rahmenvertrag mit Elektro Meier GmbH deckt 48143 im Los ‚innenstadt‘ ab."
    );
    assert_eq!(
        (
            why["eligibility"]["eligible"].as_bool(),
            why["eligibility"]["on"].as_str()
        ),
        (Some(true), Some("2027-01-31"))
    );
    let why = ctx
        .get(&format!(
            "/api/v1/jobs/{}/why",
            second["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(
        why["assignment"],
        json!({ "covered": false, "sentence": "Kein Rahmenvertrag deckt 48231 ab." })
    );
    assert!(why["eligibility"].is_null());

    let (status, missing) = ctx
        .call(
            "GET",
            "/api/v1/jobs/01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10",
            None,
        )
        .await;
    assert_eq!(
        (status, missing["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not-found"))
    );
    assert_eq!(
        ctx.call("GET", "/api/v1/jobs/not-an-id", None).await.0,
        StatusCode::NOT_FOUND
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_cancelled_job_leaves_its_package_and_events_come_in_order() {
    let Some(ctx) = ctx().await else { return };
    let documents: Vec<Value> = ["PM-1", "PM-2", "PM-3"]
        .iter()
        .map(|r| document(r))
        .collect();
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
    let id = ctx.get("/api/v1/jobs?q=PM-2").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (status, refused) = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{id}/cancel"),
            Some(json!({ "reason": " " })),
        )
        .await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid-input"))
    );
    let job = ctx
        .post(
            &format!("/api/v1/jobs/{id}/cancel"),
            json!({ "reason": "Zähler schon getauscht" }),
        )
        .await;
    assert_eq!(
        (job["state"].as_str(), job["state_label"].as_str()),
        (Some("cancelled"), Some("Storniert"))
    );
    assert_eq!(job["history"][1]["cause"], "cancelled");
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["count"],
        2
    );
    let (status, again) = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{id}/cancel"),
            Some(json!({ "reason": "x" })),
        )
        .await;
    assert_eq!(
        (status, again["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );

    let events = ctx.get("/api/v1/events").await;
    let seen: Vec<(&str, &str, &str)> = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["type"].as_str().unwrap(),
                e["subject"].as_str().unwrap(),
                e["sequence"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (catalog::JOB_CREATED, "PM-1", "0000000001"),
            (catalog::JOB_CREATED, "PM-2", "0000000001"),
            (catalog::JOB_CREATED, "PM-3", "0000000001"),
            (catalog::JOB_CANCELLED, "PM-2", "0000000002"),
        ]
    );
    // Each is a CloudEvents envelope in structured mode, and nothing more.
    let last = &events["items"][3];
    let mut attributes: Vec<&str> = last
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    attributes.sort_unstable();
    assert_eq!(
        attributes,
        [
            "authid",
            "authtype",
            "correlationid",
            "data",
            "datacategory",
            "dataclassification",
            "datacontenttype",
            "dataregulation",
            "dataschema",
            "id",
            "partitionkey",
            "sequence",
            "source",
            "specversion",
            "subject",
            "time",
            "type"
        ]
    );
    assert_eq!(last["specversion"], "1.0");
    assert_eq!(last["datacontenttype"], "application/json");
    assert_eq!(
        last["source"],
        "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt"
    );
    // No event carries a person's words: the reason is a fixed label, and the
    // coordinator's own is read from the job's history.
    assert_eq!(last["data"]["reason"], "Vom Auftraggeber storniert");
    assert_eq!(last["data"]["cancelled_by"], "client");
    // No day was agreed, so no appointment was called off.
    assert_eq!(last["data"]["appointment_called_off"], false);
    assert!(!last.to_string().contains("Zähler schon getauscht"));
    let job = last["data"]["job_id"].as_str().unwrap();
    let page = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    let cancelled = page["history"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&cancelled["cause"], &cancelled["reason"]),
        (&json!("cancelled"), &json!("Zähler schon getauscht"))
    );
    assert_eq!(page["history"][0]["reason"], Value::Null);
    let time = last["time"].as_str().unwrap();
    assert!(
        time.starts_with("2026-11-19T07:00:") && time.ends_with('Z'),
        "{time}"
    );
    assert_eq!(events["next"], 4);
    // Paged by `after`; a page with nothing on it gives the same position back.
    let page = ctx.get("/api/v1/events?after=1&limit=2").await;
    assert_eq!(
        (
            page["items"].as_array().unwrap().len(),
            page["next"].as_i64()
        ),
        (2, Some(3))
    );
    let empty = ctx.get("/api/v1/events?after=4").await;
    assert_eq!(
        (
            empty["items"].as_array().unwrap().len(),
            empty["next"].as_i64()
        ),
        (0, Some(4))
    );
    ctx.close().await;
}

#[tokio::test]
async fn limits_on_requests_and_pages_are_named() {
    let Some(ctx) = ctx().await else { return };
    let many: Vec<Value> = (0..1001).map(|_| json!({})).collect();
    let (status, problem) = ctx
        .call("POST", "/api/v1/jobs", Some(json!({ "documents": many })))
        .await;
    assert_eq!(
        (status, problem["code"].as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, Some("limit"))
    );
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("1.000 Aufträge")
    );
    assert_eq!(problem["type"], "https://fieldlink.dev/problems/limit");

    let mut big = document("PM-1");
    big["customer"]["name"] = json!("x".repeat(5 * 1024 * 1024));
    let (status, problem) = ctx
        .call("POST", "/api/v1/jobs", Some(json!({ "documents": [big] })))
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(problem["detail"].as_str().unwrap().contains("5 MB"));

    for path in [
        "/api/v1/jobs?limit=501",
        "/api/v1/events?limit=501",
        "/api/v1/jobs?limit=0",
    ] {
        let (status, problem) = ctx.call("GET", path, None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
        assert!(
            problem["detail"]
                .as_str()
                .unwrap()
                .contains("höchstens 500")
        );
    }
    assert_eq!(
        ctx.call("GET", "/api/v1/jobs?limit=500", None).await.0,
        StatusCode::OK
    );
    for path in [
        "/api/v1/jobs?state=done",
        "/api/v1/jobs?cursor=x",
        "/api/v1/jobs?colour=red",
    ] {
        assert_eq!(
            ctx.call("GET", path, None).await.0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{path}"
        );
    }
    let unreadable = ctx
        .send(
            axum::http::Request::builder()
                .method("POST")
                .uri("/api/v1/jobs")
                .header("authorization", format!("Bearer {COORDINATOR}"))
                .body(axum::body::Body::from("{ not json"))
                .unwrap(),
        )
        .await;
    assert_eq!(unreadable.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        unreadable.json()["detail"],
        "Der Inhalt der Anfrage ist kein lesbares JSON in der erwarteten Form."
    );
    assert_eq!(ctx.count("job").await, 0);

    // Paging returns every job once.
    let documents: Vec<Value> = (0..7).map(|n| document(&format!("PM-{n}"))).collect();
    ctx.post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    let (mut seen, mut cursor) = (Vec::new(), String::new());
    loop {
        let page = ctx.get(&format!("/api/v1/jobs?limit=3{cursor}")).await;
        seen.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|j| j["reference"].as_str().unwrap().to_owned()),
        );
        match page["next_cursor"].as_str() {
            Some(next) => cursor = format!("&cursor={next}"),
            None => break,
        }
    }
    assert_eq!(
        seen,
        ["PM-0", "PM-1", "PM-2", "PM-3", "PM-4", "PM-5", "PM-6"]
    );
    ctx.close().await;
}

#[tokio::test]
async fn two_arrivals_with_the_same_references_in_another_order_both_end() {
    let Some(ctx) = ctx().await else { return };
    for round in 0..4 {
        let documents: Vec<Value> = (0..300)
            .map(|n| document(&format!("R{round}-{n:03}")))
            .collect();
        let reversed: Vec<Value> = documents.iter().rev().cloned().collect();
        let (a, b) = tokio::join!(
            ctx.call(
                "POST",
                "/api/v1/jobs",
                Some(json!({ "documents": documents }))
            ),
            ctx.call(
                "POST",
                "/api/v1/jobs",
                Some(json!({ "documents": reversed }))
            )
        );
        assert_eq!(
            (a.0, b.0),
            (StatusCode::OK, StatusCode::OK),
            "{} {}",
            a.1,
            b.1
        );
        let created = |r: &Value| r["summary"]["created"].as_u64().unwrap();
        assert_eq!(created(&a.1) + created(&b.1), 300);
    }
    assert_eq!(ctx.count("job").await, 1200);
    ctx.close().await;
}

#[tokio::test]
async fn a_request_whose_client_has_gone_runs_to_its_end_and_keeps_its_answer() {
    let Some(ctx) = ctx().await else { return };
    let request = || {
        Request::builder()
            .method("POST")
            .uri("/api/v1/jobs")
            .header("authorization", format!("Bearer {COORDINATOR}"))
            .header("idempotency-key", "gone-1")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "documents": [document("PM-1")] }).to_string(),
            ))
            .unwrap()
    };
    let status = || async {
        sqlx::query_scalar::<_, i16>("SELECT status FROM idempotency_key")
            .fetch_optional(&ctx.pool)
            .await
            .unwrap()
    };
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(1));
    {
        // The client hangs up as soon as the key is reserved.
        let call = ctx.app.clone().oneshot(request());
        tokio::pin!(call);
        let reserved = async {
            while status().await.is_none() {
                pause().await;
            }
        };
        tokio::select! {
            biased;
            _ = &mut call => {}
            () = reserved => {}
        }
    }
    let mut waited = 0;
    while status().await != Some(200) {
        waited += 1;
        assert!(
            waited < 5_000,
            "the key is still held by a request that is gone"
        );
        pause().await;
    }
    assert_eq!(ctx.count("job").await, 1);
    // The retry gets the first answer.
    let retry = ctx.send(request()).await;
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(retry.headers["idempotent-replayed"], "true");
    assert_eq!(retry.json()["summary"]["created"], 1);
    assert_eq!(ctx.count("job").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_cancellation_never_fails_for_what_else_is_in_the_package() {
    let Some(ctx) = ctx().await else { return };
    let documents: Vec<Value> = ["PM-1", "PM-2", "PM-3"]
        .iter()
        .map(|r| document(r))
        .collect();
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
    // Another job of the package no longer fits the catalogue.
    sqlx::query("UPDATE job SET document = document - 'site' WHERE reference = 'PM-3'")
        .execute(&ctx.pool)
        .await
        .unwrap();
    let (status, refused) = ctx
        .call(
            "POST",
            &format!("/api/v1/packages/{package}/call-off"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict"))
    );
    let id = ctx.get("/api/v1/jobs?q=PM-1").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let job = ctx
        .post(
            &format!("/api/v1/jobs/{id}/cancel"),
            json!({ "reason": "Zähler schon getauscht" }),
        )
        .await;
    assert_eq!(job["state"], "cancelled");
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["count"],
        2
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_package_whose_jobs_are_all_cancelled_is_gone_from_every_list_and_its_link_is_dead() {
    let Some(ctx) = ctx().await else { return };
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": [document("PM-1")] }))
        .await;
    let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
    ctx.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
        .await;
    let key = ctx.offer_key().await;
    assert_eq!(
        ctx.get(&format!("/api/v1/offers/{key}")).await["state"],
        "offered"
    );
    let id = ctx.get("/api/v1/jobs").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ctx.post(
        &format!("/api/v1/jobs/{id}/cancel"),
        json!({ "reason": "Zähler schon getauscht" }),
    )
    .await;

    // Nothing is left to answer: the link is like one that never was.
    assert_eq!(ctx.count("offer_link").await, 0);
    let read = ctx
        .request("GET", &format!("/api/v1/offers/{key}"), &[], None)
        .await;
    assert_eq!(read.status, StatusCode::NOT_FOUND);
    assert_eq!(read.json()["detail"], "Diesen Link gibt es nicht (mehr).");
    let take = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &[("origin", common::PUBLIC_URL.to_owned())],
            Some(json!({})),
        )
        .await;
    assert_eq!(take.status, StatusCode::NOT_FOUND);
    assert_eq!(ctx.get("/api/v1/packages").await["items"], json!([]));
    assert_eq!(ctx.get("/api/v1/inbox").await["items"], json!([]));
    let jobs = ctx.get(&format!("/api/v1/jobs?package={package}")).await;
    assert_eq!(jobs["items"][0]["state"], "cancelled");
    ctx.close().await;
}

/// The budget of a search over a year's jobs of a large Auftraggeber: a prefix of a
/// reference, a street or a serial among 50,000 jobs answers in under 300 ms. Run
/// in release mode: `just test-release`.
#[tokio::test]
#[ignore = "a performance budget; run in release mode"]
async fn a_prefix_search_among_50000_jobs_answers_within_its_budget() {
    let Some(ctx) = ctx().await else { return };
    // Filled as the owner in one statement: the budget is the search's.
    let version = ctx.state.catalog.version().as_str().to_owned();
    sqlx::query(
        "WITH a AS (
             INSERT INTO arrival (id, source, row_count, state, created_at)
             VALUES ('01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10', 'rest', 50000, 'committed',
                     '2026-11-19T07:00:00Z')
             RETURNING id)
         INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                          postcode, street, house_number, town, customer_name, serial, due,
                          due_day, state, arrival_id, created_at)
         SELECT ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid,
                'PM-' || lpad(n::text, 6, '0'), 'zaehlerwechsel', $1, '{}'::jsonb, 'sha256:00',
                (48143 + n % 9)::text, 'Straße ' || lpad((n % 700)::text, 3, '0'),
                (n % 120 + 1)::text, 'Musterstadt', 'Kunde ' || n,
                '1ESY' || lpad(n::text, 10, '0'), '2027-01-31', '2027-01-31', 'created', a.id,
                '2026-11-19T07:00:00Z'
         FROM generate_series(0, 49999) AS n, a",
    )
    .bind(&version)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE job")
        .execute(&ctx.owner)
        .await
        .unwrap();
    assert_eq!(ctx.count("job").await, 50_000);

    for (what, query, found) in [
        ("reference", "q=pm-0499", 100),
        ("reference", "q=PM-049999", 1),
        ("street", "q=stra%C3%9Fe%20699", 71),
        ("serial", "q=1esy00000499", 100),
        ("serial", "q=1ESY0000049999", 1),
        ("nothing", "q=zzz", 0),
    ] {
        // The first answer of a kind may plan; the budget holds for the worst of five.
        let mut worst = std::time::Duration::ZERO;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let page = ctx.get(&format!("/api/v1/jobs?{query}&limit=100")).await;
            worst = worst.max(started.elapsed());
            assert_eq!(page["items"].as_array().unwrap().len(), found, "{query}");
        }
        println!("50,000 jobs: {what} {query}: {worst:?}");
        assert!(worst.as_millis() < 300, "{query} took {worst:?}");
    }
    ctx.close().await;
}

/// The budget of a Monteur's day beside a year's jobs of a large Auftraggeber: his
/// day answers in under 20 ms however many jobs are not his. A plan that reads every
/// job takes about 40 ms here and fails it. Run in release mode: `just test-release`.
#[tokio::test]
#[ignore = "a performance budget; run in release mode"]
async fn a_monteurs_day_among_50000_jobs_answers_within_its_budget() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let (key, monteur, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let his: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM job WHERE state = 'placed'")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    assert!(!his.is_empty());
    ctx.assign(monteur, &his, "2026-11-19").await;
    // Filled as the owner in one statement: the budget is the day's.
    let version = ctx.state.catalog.version().as_str().to_owned();
    sqlx::query(
        "WITH a AS (
             INSERT INTO arrival (id, source, row_count, state, created_at)
             VALUES ('01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a11', 'rest', 50000, 'committed',
                     '2026-11-19T07:00:00Z')
             RETURNING id)
         INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                          postcode, street, house_number, town, customer_name, serial, due,
                          due_day, state, arrival_id, created_at)
         SELECT ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid,
                'BULK-' || lpad(n::text, 6, '0'), 'zaehlerwechsel', $1, '{}'::jsonb, 'sha256:00',
                (48143 + n % 9)::text, 'Straße ' || lpad((n % 700)::text, 3, '0'),
                (n % 120 + 1)::text, 'Musterstadt', 'Kunde ' || n,
                '2ESY' || lpad(n::text, 10, '0'), '2027-01-31', '2027-01-31', 'created', a.id,
                '2026-11-19T07:00:00Z'
         FROM generate_series(0, 49999) AS n, a",
    )
    .bind(&version)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE").execute(&ctx.owner).await.unwrap();

    // The first answers may plan; the budget holds for the worst of the next five,
    // past the point where a prepared statement may turn generic.
    let mut worst = std::time::Duration::ZERO;
    for round in 0..10 {
        let started = std::time::Instant::now();
        let day = ctx.with(&key, "GET", "/api/v1/field/jobs", None).await;
        let took = started.elapsed();
        assert_eq!(day.status, StatusCode::OK, "{}", day.text());
        let jobs: usize = day.json()["buildings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|building| building["jobs"].as_array().unwrap().len())
            .sum();
        assert_eq!(jobs, his.len());
        if round >= 5 {
            worst = worst.max(took);
        }
    }
    println!("50,000 jobs: a Monteur's day of {}: {worst:?}", his.len());
    assert!(worst.as_millis() < 20, "his day took {worst:?}");
    ctx.close().await;
}
