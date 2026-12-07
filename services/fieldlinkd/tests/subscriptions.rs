//! Subscriptions: which address may become one, who sees its secret, and what the
//! coordinator does with one.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{Ctx, Names, Options, Receiver, catalog, ctx_with, filter, subscribe};
use fieldlink_service::webhooks;
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

/// A service that may send to `receiver`, and resolves two names: one public, one
/// inside.
async fn service(receiver: &Receiver) -> Option<Ctx> {
    ctx_with(Options {
        allow_hosts: vec![receiver.host()],
        lookup: Some(Names::with(&[
            ("hooks.example.test", &[&["93.184.215.14"]]),
            ("intern.example.test", &[&["192.168.1.10"]]),
            ("both.example.test", &[&["93.184.215.14", "10.0.0.5"]]),
        ])),
        ..Options::default()
    })
    .await
}

async fn subscriptions(ctx: &Ctx) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM subscription")
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn only_an_address_that_may_be_asked_becomes_a_subscription() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&receiver).await else {
        return;
    };
    let create = |url: String| {
        let ctx = &ctx;
        async move {
            let body = json!({ "name": "Abrechnung", "url": url, "filters": filter::list(&[filter::JOB]) });
            ctx.call("POST", "/api/v1/subscriptions", Some(body)).await
        }
    };
    let port = receiver.addr.port();
    let refused = [
        (
            "http://hooks.example.test/in".to_owned(),
            "not-https",
            "https beginnen",
        ),
        (
            "https://user:geheim@hooks.example.test/in".to_owned(),
            "credentials",
            "Zugangsdaten",
        ),
        (
            format!("https://127.0.0.1:{}/in", port + 1),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://10.0.0.5/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://169.254.169.254/latest/meta-data".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://[::1]/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://[::ffff:10.0.0.5]/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://[fd00::1]/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://intern.example.test/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://both.example.test/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            "https://unbekannt.example.test/in".to_owned(),
            "not-public",
            "nicht öffentlich",
        ),
        (
            format!("http://127.0.0.1:{}/in", port + 1),
            "not-https",
            "https beginnen",
        ),
        ("https://".to_owned(), "no-host", "keinen Rechner"),
        (
            format!("https://hooks.example.test/{}", "a".repeat(2000)),
            "too-long",
            "2.000 Zeichen",
        ),
    ];
    for (url, code, words) in refused {
        let (status, body) = create(url.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{url}: {body}");
        assert_eq!(body["code"], "address-refused", "{url}");
        assert_eq!(body["faults"][0]["field"], "/url", "{url}");
        assert_eq!(body["faults"][0]["code"], code, "{url}");
        let sentence = body["faults"][0]["sentence"].as_str().unwrap();
        assert!(sentence.contains(words), "{url}: {sentence}");
    }
    assert_eq!(subscriptions(&ctx).await, 0);
    assert!(receiver.got().is_empty(), "a refused address was asked");

    // What the deployment lists passes, over http too; so does a public name.
    let (status, listed) = create(receiver.url("/in")).await;
    assert_eq!(status, StatusCode::CREATED, "{listed}");
    let (status, public) = create("https://hooks.example.test/in?token=abc".to_owned()).await;
    assert_eq!(status, StatusCode::CREATED, "{public}");
    assert!(
        receiver.got().is_empty(),
        "making a subscription sends nothing"
    );

    // A name, and filters the kit can evaluate; a refusal names the filter and why.
    let mut deep = filter::of(filter::JOB);
    for _ in 0..40 {
        deep = json!({ "not": deep });
    }
    for (body, field, code) in [
        (
            json!({ "name": " ", "url": receiver.url("/in"), "filters": filter::list(&[filter::JOB]) }),
            "/name",
            "missing",
        ),
        (
            json!({ "name": "a".repeat(101), "url": receiver.url("/in"), "filters": filter::list(&[filter::JOB]) }),
            "/name",
            "too-long",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [] }),
            "/filters",
            "missing",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [filter::of(filter::JOB), { "any": [] }] }),
            "/filters/1",
            "invalid-filter",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [{ "glob": { "type": "de.*" } }] }),
            "/filters/0",
            "invalid-filter",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [{ "sql": "type = " }] }),
            "/filters/0",
            "invalid-filter",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [deep] }),
            "/filters/0",
            "invalid-filter",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": vec![filter::of(filter::JOB); 11] }),
            "/filters",
            "too-many",
        ),
        (
            json!({ "name": "A", "url": receiver.url("/in"), "filters": [{ "sql": format!("subject = '{}'", "x".repeat(5000)) }] }),
            "/filters",
            "too-large",
        ),
    ] {
        let (status, refused) = ctx.call("POST", "/api/v1/subscriptions", Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["code"], "invalid-input");
        assert_eq!(refused["faults"][0]["field"], field, "{refused}");
        assert_eq!(refused["faults"][0]["code"], code, "{refused}");
        assert!(
            refused["faults"][0]["sentence"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
    }

    // Changing a subscription holds its address to the same rule.
    let id = listed["subscription"]["id"].as_str().unwrap();
    let path = format!("/api/v1/subscriptions/{id}");
    let inside = json!({ "name": "Abrechnung", "url": "https://10.0.0.5/in", "filters": filter::list(&[filter::ALL]) });
    let (status, refused) = ctx.call("PUT", &path, Some(inside)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["code"], "address-refused");
    assert_eq!(ctx.get(&path).await["url"], receiver.url("/in"));
    // A filter is kept as the kit writes it: `cesql` reads `sql`.
    let renamed = json!({ "name": "Abrechnung 2", "url": receiver.url("/neu"), "filters": [{ "cesql": "subject LIKE 'PM-%'" }] });
    let (status, changed) = ctx.call("PUT", &path, Some(renamed)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["name"], "Abrechnung 2");
    assert_eq!(
        changed["filters"],
        json!([{ "sql": "subject LIKE 'PM-%'" }])
    );

    // Twenty at most.
    for n in 2..20 {
        subscribe(
            &ctx,
            &format!("Abo {n}"),
            &receiver.url("/in"),
            &[filter::ALL],
        )
        .await;
    }
    let (status, over) = create(receiver.url("/in")).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{over}");
    assert_eq!(over["code"], "limit");
    assert_eq!(subscriptions(&ctx).await, 20);
    ctx.close().await;
}

#[tokio::test]
async fn the_secret_is_shown_when_made_and_when_renewed_and_nowhere_else() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&receiver).await else {
        return;
    };
    let (id, secret) = subscribe(&ctx, "Abrechnung", &receiver.url("/in"), &[filter::JOB]).await;
    assert!(
        secret.starts_with("whsec_") && secret.len() == 6 + 44,
        "{secret}"
    );
    let path = format!("/api/v1/subscriptions/{id}");
    let ping = || async {
        let (status, result) = ctx
            .call("POST", &format!("{path}/ping"), Some(json!({})))
            .await;
        assert_eq!(status, StatusCode::OK, "{result}");
        result
    };

    // A test event: signed like any other, in the delivery log, not in the event log.
    let result = ping().await;
    assert_eq!(result["delivered"], true);
    assert_eq!(result["status"], 204);
    assert_eq!(result["error"], Value::Null);
    let got = receiver.got().pop().unwrap();
    assert_eq!(
        got.header("content-type"),
        "application/cloudevents+json; charset=utf-8"
    );
    assert_eq!(got.header("user-agent"), "fieldlink-webhooks/1");
    let envelope = got.json();
    assert_eq!(envelope["type"], catalog::TEST_PING);
    assert_eq!(envelope["data"], json!({}));
    // The test event is about its subscription and counts in no sequence.
    assert_eq!(envelope["subject"], envelope["partitionkey"]);
    assert!(envelope.get("sequence").is_none());
    assert_eq!(got.header("webhook-id"), envelope["id"].as_str().unwrap());
    let verify = |got: &common::Got, secret: &str| {
        webhooks::verify(
            &[secret],
            got.header("webhook-id"),
            got.header("webhook-timestamp"),
            &got.body,
            got.header("webhook-signature"),
            ctx.state.clock.now(),
            Duration::minutes(5),
        )
    };
    assert_eq!(verify(&got, &secret), Ok(()));
    assert_eq!(got.header("webhook-signature").split(' ').count(), 1);
    let log = ctx.get(&format!("{path}/deliveries")).await;
    assert_eq!(log["items"][0]["kind"], "ping");
    assert_eq!(log["items"][0]["state"], "delivered");
    assert_eq!(log["items"][0]["position"], Value::Null);
    assert_eq!(log["items"][0]["id"], result["delivery_id"]);
    assert_eq!(ctx.get("/api/v1/events").await["items"], json!([]));

    // A renewal: both secrets sign for 24 hours, the new one first.
    let renewed = ctx.post(&format!("{path}/secret"), json!({})).await;
    let new = renewed["secret"].as_str().unwrap().to_owned();
    assert_ne!(new, secret);
    assert!(renewed["subscription"]["previous_secret_until"].is_string());
    ping().await;
    let got = receiver.got().pop().unwrap();
    let signatures: Vec<&str> = got.header("webhook-signature").split(' ').collect();
    assert_eq!(signatures.len(), 2);
    let timestamp: i64 = got.header("webhook-timestamp").parse().unwrap();
    let first = webhooks::sign(&new, got.header("webhook-id"), timestamp, &got.body);
    assert_eq!(first.as_deref(), Some(signatures[0]));
    assert_eq!(verify(&got, &secret), Ok(()));
    assert_eq!(verify(&got, &new), Ok(()));
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::hours(25))
        .await
        .unwrap();
    ping().await;
    let got = receiver.got().pop().unwrap();
    assert_eq!(got.header("webhook-signature").split(' ').count(), 1);
    assert_eq!(verify(&got, &new), Ok(()));
    assert!(verify(&got, &secret).is_err(), "the old secret still signs");
    assert_eq!(ctx.get(&path).await["previous_secret_until"], Value::Null);

    // A paused subscription still takes a test event; a receiver that fails is told.
    let paused = ctx.post(&format!("{path}/pause"), json!({})).await;
    assert_eq!(paused["state"], "paused");
    assert_eq!(
        paused["paused"]["reason"],
        json!({ "code": "manual", "label": "Von Hand angehalten" })
    );
    assert_eq!(
        ctx.post(&format!("{path}/pause"), json!({})).await["paused"],
        paused["paused"]
    );
    receiver.next(500, Vec::new());
    let failed = ping().await;
    assert_eq!(failed["delivered"], false);
    assert_eq!(failed["status"], 500);
    assert_eq!(
        failed["error"],
        json!({ "code": "status", "label": "Antwort 500" })
    );
    let detail = ctx
        .get(&format!(
            "{path}/deliveries/{}",
            failed["delivery_id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(detail["state"], "failed");
    assert_eq!(detail["tries"].as_array().unwrap().len(), 1);
    // A test event is written down finished: nothing of it waits, and it is not
    // sent again, so it can never count against the subscription.
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM delivery WHERE kind = 'ping' AND (state = 'pending' OR attempts <> 1)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(waiting, 0);
    let again = format!(
        "{path}/deliveries/{}/redeliver",
        failed["delivery_id"].as_str().unwrap()
    );
    let (status, refused) = ctx.call("POST", &again, Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "wrong-state");
    assert_eq!(
        refused["detail"],
        "Ein Testereignis wird nicht erneut gesendet. Bitte ein neues Testereignis senden."
    );
    assert_eq!(detail["tries"][0]["status"], 500);
    let resumed = ctx.post(&format!("{path}/resume"), json!({})).await;
    assert_eq!(
        (&resumed["state"], &resumed["paused"]),
        (&json!("active"), &Value::Null)
    );

    // No read answer holds a secret, old or new.
    let mut answers = String::new();
    for read in [
        "/api/v1/subscriptions".to_owned(),
        path.clone(),
        format!("{path}/deliveries"),
        format!("{path}/deliveries?state=failed"),
        format!(
            "{path}/deliveries/{}",
            failed["delivery_id"].as_str().unwrap()
        ),
        "/api/v1/inbox".to_owned(),
        "/api/v1/events".to_owned(),
    ] {
        answers.push_str(&ctx.get(&read).await.to_string());
    }
    let change = json!({ "name": "Abrechnung", "url": receiver.url("/in"), "filters": filter::list(&[filter::ALL]) });
    answers.push_str(&ctx.call("PUT", &path, Some(change)).await.1.to_string());
    answers.push_str(&paused.to_string());
    answers.push_str(&resumed.to_string());
    for hidden in [&secret, &new] {
        assert!(
            !answers.contains(&hidden[6..]),
            "a read answer holds a secret"
        );
    }
    assert!(!answers.contains("whsec_"));

    // Gone with its log.
    let (status, _) = ctx.call("DELETE", &path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM delivery) + (SELECT COUNT(*) FROM delivery_attempt)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    for (method, address) in [
        ("GET", path.clone()),
        ("DELETE", path.clone()),
        ("POST", format!("{path}/ping")),
        ("POST", format!("{path}/pause")),
        ("POST", format!("{path}/secret")),
        ("GET", format!("{path}/deliveries")),
        ("GET", format!("{path}/deliveries/{}", Uuid::now_v7())),
        (
            "POST",
            format!("{path}/deliveries/{}/redeliver", Uuid::now_v7()),
        ),
        ("GET", "/api/v1/subscriptions/keine".to_owned()),
    ] {
        let body = (method == "POST").then(|| json!({}));
        let (status, answer) = ctx.call(method, &address, body).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{method} {address}: {answer}"
        );
    }
    ctx.close().await;
}

#[tokio::test]
async fn no_secret_is_kept_under_an_idempotency_key() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&receiver).await else {
        return;
    };
    let named = |key: &str| {
        [
            common::bearer(common::COORDINATOR),
            ("idempotency-key", key.to_owned()),
        ]
    };
    let body = json!({ "name": "Abrechnung", "url": receiver.url("/in"), "filters": filter::list(&[filter::JOB]) });
    let post = |path: String, key: &'static str, body: Value| {
        let (ctx, headers) = (&ctx, named(key));
        async move { ctx.request("POST", &path, &headers, Some(body)).await }
    };
    // Made twice under one key: the answer is not stored, so each is a subscription
    // of its own with a secret of its own, and none is "replayed".
    let first = post("/api/v1/subscriptions".to_owned(), "abo-1", body.clone()).await;
    let second = post("/api/v1/subscriptions".to_owned(), "abo-1", body).await;
    for answer in [&first, &second] {
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text());
        assert!(answer.headers.get("idempotent-replayed").is_none());
    }
    let secret = |answer: &common::Answer| answer.json()["secret"].as_str().unwrap().to_owned();
    assert_ne!(secret(&first), secret(&second));
    let id = first.json()["subscription"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let renew = format!("/api/v1/subscriptions/{id}/secret");
    let third = post(renew.clone(), "abo-2", json!({})).await;
    let fourth = post(renew, "abo-2", json!({})).await;
    assert_ne!(secret(&third), secret(&fourth));
    assert!(fourth.headers.get("idempotent-replayed").is_none());

    // Another route keeps its answer as before.
    let pause = format!("/api/v1/subscriptions/{id}/pause");
    post(pause.clone(), "abo-3", json!({})).await;
    let replayed = post(pause, "abo-3", json!({})).await;
    assert_eq!(replayed.headers["idempotent-replayed"], "true");
    let kept: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(*) FILTER (WHERE response::text LIKE '%whsec_%'
                                              OR key IN ('abo-1', 'abo-2'))
         FROM idempotency_key",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(kept, (1, 0));
    ctx.close().await;
}
