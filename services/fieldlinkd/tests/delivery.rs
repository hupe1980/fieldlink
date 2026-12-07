//! Deliveries: signed, in order per job, retried by the schedule, and never to an
//! address that does not pass the guard at that moment.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::io::{Read as _, Write as _};
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{Ctx, Names, Options, Receiver, catalog, ctx_with, document, filter, subscribe};
use fieldlink_service::webhooks;
use fieldlinkd::delivery;
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

async fn service(receivers: &[&Receiver], lookup: Option<Arc<Names>>) -> Option<Ctx> {
    ctx_with(Options {
        allow_hosts: receivers.iter().map(|receiver| receiver.host()).collect(),
        lookup: lookup.map(|names| names as Arc<dyn fieldlink_service::outbound::Lookup>),
        ..Options::default()
    })
    .await
}

/// Creates a job; its `job.created` event is the newest in the log.
async fn job(ctx: &Ctx, reference: &str) -> Uuid {
    ctx.post(
        "/api/v1/jobs",
        json!({ "documents": [document(reference)] }),
    )
    .await;
    sqlx::query_scalar("SELECT id FROM job WHERE reference = $1")
        .bind(reference)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

async fn cancel(ctx: &Ctx, job: Uuid) {
    ctx.post(
        &format!("/api/v1/jobs/{job}/cancel"),
        json!({ "reason": "Doppelt" }),
    )
    .await;
}

async fn advance(ctx: &Ctx, by: Duration) {
    ctx.state.clock.advance(&ctx.pool, by).await.unwrap();
}

async fn log(ctx: &Ctx, subscription: &str) -> Vec<Value> {
    let path = format!("/api/v1/subscriptions/{subscription}/deliveries?limit=200");
    let mut items = ctx.get(&path).await["items"].as_array().unwrap().clone();
    items.reverse();
    items
}

fn types(got: &[common::Got]) -> Vec<(String, String)> {
    got.iter()
        .map(|got| {
            let envelope = got.json();
            let text = |key: &str| envelope[key].as_str().unwrap_or_default().to_owned();
            (text("subject"), text("type"))
        })
        .collect()
}

/// The Python block of the webhooks page, in a file of its own.
struct Example(std::path::PathBuf);

impl Example {
    /// Whether the example exits with 0 for these arguments and this body.
    fn accepts(&self, args: &[&str], body: &[u8]) -> bool {
        let mut child = std::process::Command::new("python3")
            .arg(&self.0)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(body).unwrap();
        child.wait().unwrap().success()
    }
}

/// The verification example as the docs page shows it; `None` without `python3`.
fn docs_example() -> Option<Example> {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .ok()?;
    let page = common::repo().join("site/content/docs/webhooks.md");
    let page = std::fs::read_to_string(page).unwrap();
    let (_, rest) = page
        .split_once("```python\n")
        .expect("the page has a Python block");
    let (code, _) = rest.split_once("\n```").unwrap();
    let file =
        std::env::temp_dir().join(format!("fieldlink-verify-{}.py", Uuid::now_v7().simple()));
    std::fs::write(&file, code).unwrap();
    Some(Example(file))
}

#[tokio::test]
async fn an_event_arrives_signed_with_the_bytes_of_the_log_and_verifies() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    // What happened before a subscription existed is not sent to it.
    job(&ctx, "PM-0001").await;
    let (id, secret) = subscribe(
        &ctx,
        "Abrechnung",
        &receiver.url("/in?token=abc"),
        &[filter::JOB],
    )
    .await;
    delivery::run(&ctx.state).await;
    assert!(receiver.got().is_empty());

    job(&ctx, "PM-0002").await;
    // Held still, so that the timestamp the delivery carries is the clock's now.
    ctx.state.clock.hold();
    delivery::run(&ctx.state).await;
    delivery::run(&ctx.state).await;
    let got = receiver.got();
    // The job is created; its package's events are of another aggregate.
    assert_eq!(
        types(&got),
        [("PM-0002".to_owned(), catalog::JOB_CREATED.to_owned())]
    );
    let got = &got[0];
    assert_eq!(got.path, "/in?token=abc");
    assert_eq!(
        got.header("content-type"),
        "application/cloudevents+json; charset=utf-8"
    );
    let events = ctx.get("/api/v1/events?limit=100").await;
    let stored = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["subject"] == "PM-0002" && event["type"] == catalog::JOB_CREATED)
        .unwrap();
    assert_eq!(&got.json(), stored);
    assert_eq!(
        got.body,
        stored.to_string().into_bytes(),
        "the bytes of the event read"
    );
    assert_eq!(got.header("webhook-id"), stored["id"].as_str().unwrap());
    assert_eq!(got.json()["sequence"], "0000000001");

    // The published check accepts it, and nothing that was changed.
    let now = ctx.state.clock.now();
    let (wid, stamp, signature) = (
        got.header("webhook-id"),
        got.header("webhook-timestamp"),
        got.header("webhook-signature"),
    );
    assert_eq!(stamp, now.unix_timestamp().to_string().as_str());
    ctx.state.clock.run();
    let five = Duration::minutes(5);
    let check = |secret: &str, stamp: &str, body: &[u8], at| {
        webhooks::verify(&[secret], wid, stamp, body, signature, at, five)
    };
    assert_eq!(check(&secret, stamp, &got.body, now), Ok(()));
    let mut changed = got.body.clone();
    changed[20] ^= 1;
    assert!(check(&secret, stamp, &changed, now).is_err());
    let later = (now.unix_timestamp() + 1).to_string();
    assert!(check(&secret, &later, &got.body, now).is_err());
    let other = webhooks::new_secret().unwrap();
    assert!(check(&other, stamp, &got.body, now).is_err());
    assert!(check(&secret, stamp, &got.body, now + Duration::minutes(6)).is_err());

    // The example of the docs page, run as it is written there, decides the same.
    if let Some(example) = docs_example() {
        let now_secs = now.unix_timestamp();
        let run = |secret: &str, stamp: &str, body: &[u8], at: i64| {
            let args = [secret, wid, stamp, signature, &at.to_string()];
            example.accepts(&args, body)
        };
        assert!(
            run(&secret, stamp, &got.body, now_secs),
            "the example refuses a delivery"
        );
        assert!(!run(&secret, stamp, &changed, now_secs));
        assert!(!run(&secret, &later, &got.body, now_secs));
        assert!(!run(&other, stamp, &got.body, now_secs));
        assert!(!run(&secret, stamp, &got.body, now_secs + 360));
        assert!(!run(&secret, stamp, &got.body, now_secs - 360));
    } else {
        eprintln!("skipped: python3 is needed to run the docs example");
    }

    // The log: one delivery, one try, and no body of an answer.
    let entries = log(&ctx, &id).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry["kind"], "event");
    assert_eq!(entry["state"], "delivered");
    assert_eq!(entry["attempts"], 1);
    assert_eq!(entry["last_status"], 204);
    assert_eq!(entry["subject"], "PM-0002");
    assert_eq!(entry["event_id"], stored["id"]);
    let detail = ctx
        .get(&format!(
            "/api/v1/subscriptions/{id}/deliveries/{}",
            entry["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(detail["tries"].as_array().unwrap().len(), 1);
    assert_eq!(detail["tries"][0]["error"], Value::Null);
    let kept: String =
        sqlx::query_scalar("SELECT string_agg(row_to_json(a)::text, ' ') FROM delivery_attempt a")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert!(!kept.contains("not kept"), "an answer's body was stored");
    let subscription = ctx.get(&format!("/api/v1/subscriptions/{id}")).await;
    assert_eq!(
        (&subscription["pending"], &subscription["failed"]),
        (&json!(0), &json!(0))
    );
    assert!(subscription["last_delivered_at"].is_string());

    // Sending it again is a delivery of its own with the same id and bytes.
    let again = ctx
        .post(
            &format!(
                "/api/v1/subscriptions/{id}/deliveries/{}/redeliver",
                entry["id"].as_str().unwrap()
            ),
            json!({}),
        )
        .await;
    assert_eq!(again["kind"], "replay");
    delivery::run(&ctx.state).await;
    let got = receiver.got();
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].header("webhook-id"), got[0].header("webhook-id"));
    assert_eq!(got[1].body, got[0].body);
    ctx.close().await;
}

#[tokio::test]
async fn the_events_of_a_job_wait_for_one_another_and_no_other_job_waits() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let (id, _) = subscribe(&ctx, "Abrechnung", &receiver.url("/in"), &[filter::JOB]).await;
    // Held still, so that only `advance` moves time toward the retry, however slow
    // the machine.
    ctx.state.clock.hold();
    // The first delivery fails; the same job's next event may not overtake it.
    receiver.next(500, Vec::new());
    let first = job(&ctx, "PM-0001").await;
    delivery::run(&ctx.state).await;
    cancel(&ctx, first).await;
    job(&ctx, "PM-0002").await;
    delivery::run(&ctx.state).await;
    let created = catalog::JOB_CREATED.to_owned();
    let cancelled = catalog::JOB_CANCELLED.to_owned();
    assert_eq!(
        types(&receiver.got()),
        [
            ("PM-0001".to_owned(), created.clone()),
            ("PM-0002".to_owned(), created.clone())
        ]
    );
    let entries = log(&ctx, &id).await;
    let states: Vec<&str> = entries
        .iter()
        .map(|e| e["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["pending", "pending", "delivered"]);
    assert_eq!(entries[0]["attempts"], 1);
    assert_eq!(
        entries[0]["last_error"],
        json!({ "code": "status", "label": "Antwort 500" })
    );
    assert_eq!(entries[1]["attempts"], 0);

    // Five seconds and at most a tenth more: then both, in the job's order.
    advance(&ctx, Duration::seconds(4)).await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), 2);
    advance(&ctx, Duration::seconds(2)).await;
    delivery::run(&ctx.state).await;
    let got = receiver.got();
    assert_eq!(
        types(&got[2..]),
        [
            ("PM-0001".to_owned(), created),
            ("PM-0001".to_owned(), cancelled)
        ]
    );
    assert_eq!(got[2].json()["sequence"], "0000000001");
    assert_eq!(got[3].json()["sequence"], "0000000002");
    // The retry is the same message: same id, same bytes, a new timestamp and signature.
    assert_eq!(got[2].header("webhook-id"), got[0].header("webhook-id"));
    assert_eq!(got[2].body, got[0].body);
    assert_ne!(
        got[2].header("webhook-timestamp"),
        got[0].header("webhook-timestamp")
    );
    assert_ne!(
        got[2].header("webhook-signature"),
        got[0].header("webhook-signature")
    );
    assert!(
        log(&ctx, &id)
            .await
            .iter()
            .all(|entry| entry["state"] == "delivered")
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_receiver_that_asks_for_time_gets_it_and_one_that_is_gone_is_left_alone() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let (id, _) = subscribe(&ctx, "Abrechnung", &receiver.url("/in"), &[filter::JOB]).await;
    let path = format!("/api/v1/subscriptions/{id}");

    // 429 with ten minutes: nothing before they have passed.
    receiver.next(429, vec![("retry-after", "600".to_owned())]);
    job(&ctx, "PM-0001").await;
    delivery::run(&ctx.state).await;
    advance(&ctx, Duration::minutes(9)).await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), 1);
    advance(&ctx, Duration::minutes(2)).await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), 2);
    assert_eq!(log(&ctx, &id).await[0]["attempts"], 2);

    // A redirect is an answer that failed, not a place to go.
    let elsewhere = Receiver::start().await;
    receiver.next(302, vec![("location", elsewhere.url("/in"))]);
    job(&ctx, "PM-0002").await;
    delivery::run(&ctx.state).await;
    assert!(elsewhere.got().is_empty(), "a redirect was followed");
    let entry = &log(&ctx, &id).await[1];
    assert_eq!(entry["state"], "pending");
    assert_eq!(
        entry["last_error"],
        json!({ "code": "redirect", "label": "Weiterleitung" })
    );
    advance(&ctx, Duration::seconds(6)).await;
    delivery::run(&ctx.state).await;
    assert!(
        log(&ctx, &id)
            .await
            .iter()
            .all(|entry| entry["state"] == "delivered")
    );

    // 410: the delivery fails at once and the subscription stands still.
    receiver.next(410, Vec::new());
    let third = job(&ctx, "PM-0003").await;
    delivery::run(&ctx.state).await;
    let entry = &log(&ctx, &id).await[2];
    assert_eq!(entry["state"], "failed");
    assert_eq!(entry["attempts"], 1);
    assert_eq!(entry["last_error"]["code"], "gone");
    let subscription = ctx.get(&path).await;
    assert_eq!(subscription["state"], "paused");
    assert_eq!(subscription["paused"]["reason"]["code"], "gone");
    assert_eq!(subscription["failed"], 1);
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "subscription-paused")
        .unwrap();
    assert_eq!(row["title"], "Abo ‚Abrechnung‘ angehalten");
    assert_eq!(
        row["reason"],
        "Der Empfänger meldet: Adresse gibt es nicht mehr."
    );
    assert_eq!(row["subscription_id"], json!(id));
    assert_eq!(
        row["action"],
        json!({ "label": "Zustellprotokoll zeigen", "kind": "show-subscription" })
    );
    let asked = receiver.got().len();

    // Paused: it receives nothing and collects nothing.
    let position: i64 = sqlx::query_scalar("SELECT MAX(seq) FROM event")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    cancel(&ctx, third).await;
    job(&ctx, "PM-0004").await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), asked);
    assert_eq!(log(&ctx, &id).await.len(), 3);

    // „Fortsetzen": new events flow; what was missed is sent on request.
    ctx.post(&format!("{path}/resume"), json!({})).await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), asked);
    job(&ctx, "PM-0005").await;
    delivery::run(&ctx.state).await;
    assert_eq!(types(&receiver.got()[asked..]).len(), 1);
    let replayed = ctx
        .post(&format!("{path}/replay"), json!({ "after": position }))
        .await;
    // PM-0003 cancelled, PM-0004 created, PM-0005 created.
    assert_eq!(replayed["enqueued"], 3);
    delivery::run(&ctx.state).await;
    // Three jobs: none of them waits for another, so they arrive in any order.
    let mut subjects: Vec<String> = types(&receiver.got()[asked + 1..])
        .into_iter()
        .map(|(subject, _)| subject)
        .collect();
    subjects.sort();
    assert_eq!(subjects, ["PM-0003", "PM-0004", "PM-0005"]);
    let (status, refused) = ctx
        .call(
            "POST",
            &format!("{path}/replay"),
            Some(json!({ "after": -1 })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    ctx.close().await;
}

#[tokio::test]
async fn ten_failed_attempts_over_three_days_pause_the_subscription() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let (id, _) = subscribe(&ctx, "Abrechnung", &receiver.url("/in"), &[filter::JOB]).await;
    receiver.always(503);
    job(&ctx, "PM-0001").await;
    let started = ctx.state.clock.now();
    let mut waits = Vec::new();
    for attempt in 1..=10 {
        delivery::run(&ctx.state).await;
        assert_eq!(receiver.got().len(), attempt);
        let entry = log(&ctx, &id).await.remove(0);
        assert_eq!(entry["attempts"], attempt);
        if attempt < 10 {
            assert_eq!(entry["state"], "pending");
            let next: String = entry["next_attempt_at"].as_str().unwrap().to_owned();
            let next =
                time::OffsetDateTime::parse(&next, &time::format_description::well_known::Rfc3339)
                    .unwrap();
            let wait = next - ctx.state.clock.now();
            waits.push(wait.whole_seconds());
            // Just before the time nothing is sent.
            advance(&ctx, wait - Duration::seconds(2)).await;
            delivery::run(&ctx.state).await;
            assert_eq!(receiver.got().len(), attempt);
            advance(&ctx, Duration::seconds(4)).await;
        }
    }
    let schedule = [5, 300, 1800, 7200, 18000, 36000, 50400, 72000, 86400];
    for (wait, step) in waits.iter().zip(schedule) {
        assert!(
            (step - 1..=step + step / 10 + 1).contains(wait),
            "{wait} for {step}"
        );
    }
    let took = ctx.state.clock.now() - started;
    assert!(
        took >= Duration::hours(75) && took <= Duration::hours(84),
        "{took}"
    );

    let entry = log(&ctx, &id).await.remove(0);
    assert_eq!(entry["state"], "failed");
    assert_eq!(entry["next_attempt_at"], Value::Null);
    let detail = ctx
        .get(&format!(
            "/api/v1/subscriptions/{id}/deliveries/{}",
            entry["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(detail["tries"].as_array().unwrap().len(), 10);
    assert_eq!(detail["tries"][9]["number"], 10);
    assert_eq!(detail["tries"][9]["status"], 503);
    let subscription = ctx.get(&format!("/api/v1/subscriptions/{id}")).await;
    assert_eq!(subscription["state"], "paused");
    assert_eq!(
        subscription["paused"]["reason"],
        json!({ "code": "exhausted", "label": "Zustellung fehlgeschlagen" })
    );
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "subscription-paused")
        .unwrap();
    assert_eq!(row["reason"], "Zustellung seit 19.11.2026 fehlgeschlagen.");
    // One a person paused is not in Eingang.
    ctx.post(&format!("/api/v1/subscriptions/{id}/resume"), json!({}))
        .await;
    ctx.post(&format!("/api/v1/subscriptions/{id}/pause"), json!({}))
        .await;
    let inbox = ctx.get("/api/v1/inbox").await;
    assert!(
        inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] != "subscription-paused")
    );
    // An eleventh attempt does not happen.
    advance(&ctx, Duration::days(2)).await;
    delivery::run(&ctx.state).await;
    assert_eq!(receiver.got().len(), 10);
    ctx.close().await;
}

#[tokio::test]
async fn a_name_that_turns_private_gets_no_connection() {
    let inside = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = inside.local_addr().unwrap().port();
    // Public when the subscription is made, the service's own host afterwards.
    let names = Names::with(&[("hooks.example.test", &[&["93.184.215.14"], &["127.0.0.1"]])]);
    let Some(ctx) = service(&[], Some(names)).await else {
        return;
    };
    let url = format!("https://hooks.example.test:{port}/in");
    let (id, _) = subscribe(&ctx, "Abrechnung", &url, &[filter::JOB]).await;
    job(&ctx, "PM-0001").await;
    delivery::run(&ctx.state).await;
    let entry = log(&ctx, &id).await.remove(0);
    assert_eq!(entry["state"], "pending");
    assert_eq!(entry["attempts"], 1);
    assert_eq!(entry["last_status"], Value::Null);
    assert_eq!(
        entry["last_error"],
        json!({ "code": "address-refused", "label": "Adresse nicht erlaubt" })
    );
    let reached =
        tokio::time::timeout(std::time::Duration::from_millis(300), inside.accept()).await;
    assert!(
        reached.is_err(),
        "a connection was made to the private address"
    );

    // An address stored by other means is held to the guard at every send as well.
    sqlx::query("UPDATE subscription SET url = $1")
        .bind(format!("http://127.0.0.1:{port}/in"))
        .execute(&ctx.pool)
        .await
        .unwrap();
    advance(&ctx, Duration::seconds(10)).await;
    delivery::run(&ctx.state).await;
    let entry = log(&ctx, &id).await.remove(0);
    assert_eq!(entry["attempts"], 2);
    assert_eq!(entry["last_error"]["code"], "address-refused");
    let reached =
        tokio::time::timeout(std::time::Duration::from_millis(300), inside.accept()).await;
    assert!(
        reached.is_err(),
        "a connection was made to an unlisted address"
    );
    ctx.close().await;
}

#[tokio::test]
async fn another_port_of_a_listed_name_is_held_to_the_guard() {
    let inside = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = inside.local_addr().unwrap().port();
    // The deployment lists its adapter on one port; the name resolves inside.
    let names = Names::with(&[
        ("adapter.internal", &[&["127.0.0.1"]]),
        ("hooks.example.test", &[&["93.184.215.14"]]),
    ]);
    let options = Options {
        allow_hosts: vec!["adapter.internal:8443".to_owned()],
        lookup: Some(names),
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    let url = format!("https://adapter.internal:{port}/in");
    let body = json!({ "name": "Adapter", "url": url, "filters": filter::list(&[filter::JOB]) });
    let (status, refused) = ctx.call("POST", "/api/v1/subscriptions", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "address-refused");
    assert_eq!(refused["faults"][0]["code"], "not-public");

    // A subscription that holds such an address all the same gets no connection.
    let public = "https://hooks.example.test/in";
    let (id, _) = subscribe(&ctx, "Adapter", public, &[filter::JOB]).await;
    sqlx::query("UPDATE subscription SET url = $1")
        .bind(&url)
        .execute(&ctx.pool)
        .await
        .unwrap();
    job(&ctx, "PM-0001").await;
    delivery::run(&ctx.state).await;
    let entry = log(&ctx, &id).await.remove(0);
    assert_eq!(entry["attempts"], 1);
    assert_eq!(entry["last_error"]["code"], "address-refused");
    let reached =
        tokio::time::timeout(std::time::Duration::from_millis(300), inside.accept()).await;
    assert!(
        reached.is_err(),
        "a connection was made to another port of a listed name"
    );
    ctx.close().await;
}

/// A TLS server with a certificate nobody vouches for. What its connections
/// carried after the handshake is kept. `None` where `openssl` is not installed.
fn self_signed_server() -> Option<(std::net::SocketAddr, Arc<Mutex<Vec<u8>>>)> {
    use rustls::pki_types::pem::PemObject as _;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let dir = std::env::temp_dir().join(format!("fieldlink-test-tls-{}", Uuid::now_v7().simple()));
    std::fs::create_dir_all(&dir).ok()?;
    let (key, cert) = (dir.join("key.pem"), dir.join("cert.pem"));
    let made = std::process::Command::new("openssl")
        .args([
            "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        ])
        .args([
            "-subj",
            "/CN=127.0.0.1",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
        ])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .output()
        .ok()?;
    if !made.status.success() {
        return None;
    }
    let certs = vec![CertificateDer::from_pem_file(&cert).ok()?];
    let key = PrivateKeyDer::from_pem_file(&key).ok()?;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .ok()?;
    let config = Arc::new(config);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let addr = listener.local_addr().ok()?;
    let carried = Arc::new(Mutex::new(Vec::new()));
    let kept = carried.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let Ok(connection) = rustls::ServerConnection::new(config.clone()) else {
                continue;
            };
            let mut tls = rustls::StreamOwned::new(connection, stream);
            let mut request = [0_u8; 4096];
            // Whatever a client sends inside the session is kept; a client that
            // does not trust the certificate never gets that far.
            if let Ok(read) = tls.read(&mut request) {
                kept.lock().unwrap().extend_from_slice(&request[..read]);
                let _ = tls.write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n");
            }
        }
    });
    Some((addr, carried))
}

#[tokio::test]
async fn a_certificate_that_does_not_verify_gets_no_body() {
    let Some((addr, carried)) = self_signed_server() else {
        eprintln!("skipped: openssl is needed to make a certificate");
        return;
    };
    let options = Options {
        allow_hosts: vec![addr.to_string()],
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    let url = format!("https://{addr}/in");
    let (id, _) = subscribe(&ctx, "Abrechnung", &url, &[filter::JOB]).await;
    job(&ctx, "PM-0001").await;
    delivery::run(&ctx.state).await;
    let entry = log(&ctx, &id).await.remove(0);
    assert_eq!(entry["state"], "pending");
    assert_eq!(entry["last_status"], Value::Null);
    assert_eq!(
        entry["last_error"],
        json!({ "code": "tls", "label": "Zertifikat ungültig" })
    );
    let ping = ctx
        .post(&format!("/api/v1/subscriptions/{id}/ping"), json!({}))
        .await;
    assert_eq!(ping["delivered"], false);
    assert_eq!(ping["error"]["code"], "tls");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        carried.lock().unwrap().is_empty(),
        "a request was sent over an unverified session"
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_silent_receiver_costs_its_own_time_and_nobody_elses() {
    // It takes the connection and never answers.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_addr = silent.local_addr().unwrap();
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let opened = connections.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = silent.accept().await {
            opened.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            held.push(stream);
        }
    });
    let open = || connections.load(std::sync::atomic::Ordering::SeqCst);
    let healthy = Receiver::start().await;
    let options = Options {
        allow_hosts: vec![silent_addr.to_string(), healthy.host()],
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    let (slow, _) = subscribe(
        &ctx,
        "Still",
        &format!("http://{silent_addr}/in"),
        &[filter::JOB],
    )
    .await;
    let (fast, _) = subscribe(&ctx, "Gesund", &healthy.url("/in"), &[filter::JOB]).await;
    // Ten jobs' events are due for both.
    for n in 1..=10 {
        job(&ctx, &format!("PM-{n:04}")).await;
    }
    let started = std::time::Instant::now();
    // The service's own loop: it starts a pass after every write.
    let pass = delivery::spawn(ctx.state.clone());
    delivery::wake(&ctx.state);
    // The healthy receiver has `count` events, and the log says so, long before
    // the silent one's time is up.
    let healthy_has = async |count: usize, since: std::time::Instant| {
        loop {
            let entries = log(&ctx, &fast).await;
            let delivered = healthy.got().len() == count
                && entries.len() == count
                && entries.iter().all(|entry| entry["state"] == "delivered");
            if delivered {
                break;
            }
            assert!(
                since.elapsed() < std::time::Duration::from_secs(5),
                "the healthy receiver waits"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    healthy_has(10, started).await;
    // An event written while the silent receiver holds its requests is on its way
    // at once: nobody's delivery waits for another subscription's.
    let written = std::time::Instant::now();
    job(&ctx, "PM-0011").await;
    healthy_has(11, written).await;
    // Of eleven deliveries that are due, the silent receiver has two requests
    // at a time and no more.
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(open(), 2);
    // The silent one's try ends after 15 seconds, as a failed one.
    let entry = loop {
        let entry = log(&ctx, &slow).await.remove(0);
        if entry["attempts"] != 0 {
            break entry;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(25),
            "the try does not end"
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    };
    pass.abort();
    let took = started.elapsed();
    assert!(took >= std::time::Duration::from_secs(14), "{took:?}");
    // The next two follow the first two; never more than two wait for an answer.
    assert!(open() <= 4, "{} connections", open());
    assert_eq!(entry["state"], "pending");
    assert_eq!(
        entry["last_error"],
        json!({ "code": "timeout", "label": "Zeitüberschreitung" })
    );
    let detail = ctx
        .get(&format!(
            "/api/v1/subscriptions/{slow}/deliveries/{}",
            entry["id"].as_str().unwrap()
        ))
        .await;
    let ms = detail["tries"][0]["duration_ms"].as_u64().unwrap();
    assert!((14_500..17_000).contains(&ms), "{ms} ms");
    ctx.close().await;
}

#[tokio::test]
async fn an_event_is_on_its_way_within_seconds_of_its_commit_and_old_deliveries_go() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let (id, _) = subscribe(&ctx, "Abrechnung", &receiver.url("/in"), &[filter::ALL]).await;
    let running = delivery::spawn(ctx.state.clone());
    let started = std::time::Instant::now();
    job(&ctx, "PM-0001").await;
    while receiver.got().is_empty() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "nothing arrived"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    while log(&ctx, &id)
        .await
        .iter()
        .any(|entry| entry["state"] != "delivered")
    {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "not written down"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    running.abort();
    let _ = running.await;

    // 30 days on, with a newer delivery in the log, the old ones are removed.
    sqlx::query("UPDATE delivery SET created_at = created_at - INTERVAL '31 days'")
        .execute(&ctx.pool)
        .await
        .unwrap();
    advance(&ctx, Duration::seconds(1)).await;
    job(&ctx, "PM-0002").await;
    delivery::run(&ctx.state).await;
    let entries = log(&ctx, &id).await;
    assert!(
        entries.iter().all(|entry| entry["subject"] != "PM-0001"),
        "{entries:?}"
    );
    assert!(entries.iter().any(|entry| entry["subject"] == "PM-0002"));
    let orphans: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM delivery_attempt a
         WHERE NOT EXISTS (SELECT 1 FROM delivery d WHERE d.id = a.delivery_id)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(orphans, 0);
    // The runtime role cannot remove a delivery itself.
    let direct = sqlx::query("DELETE FROM delivery").execute(&ctx.pool).await;
    assert!(direct.is_err());
    ctx.close().await;
}

#[tokio::test]
async fn twenty_slow_receivers_hold_at_most_sixteen_connections_and_two_each() {
    // Twenty receivers that take a connection and never answer, each counting its own.
    let mut addresses = Vec::new();
    let mut counters = Vec::new();
    for _ in 0..20 {
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        addresses.push(silent.local_addr().unwrap());
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        counters.push(count.clone());
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = silent.accept().await {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                held.push(stream);
            }
        });
    }
    let options = Options {
        allow_hosts: addresses.iter().map(ToString::to_string).collect(),
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    for (n, address) in addresses.iter().enumerate() {
        let name = format!("Langsam {n}");
        subscribe(&ctx, &name, &format!("http://{address}/in"), &[filter::JOB]).await;
    }
    // Three jobs' events are due for every one of them: sixty deliveries.
    for n in 1..=3 {
        job(&ctx, &format!("PM-{n:04}")).await;
    }
    let pass = delivery::spawn(ctx.state.clone());
    delivery::wake(&ctx.state);
    // Well before the first try's 15 seconds end, every free request is taken.
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let each: Vec<usize> = counters
        .iter()
        .map(|count| count.load(std::sync::atomic::Ordering::SeqCst))
        .collect();
    pass.abort();
    assert_eq!(each.iter().sum::<usize>(), delivery::OVERALL, "{each:?}");
    assert!(each.iter().all(|open| *open <= 2), "{each:?}");
    ctx.close().await;
}

#[tokio::test]
async fn a_replay_of_10000_events_is_enqueued_and_one_of_10001_refused() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let (id, _) = subscribe(&ctx, "Nachholen", &receiver.url("/in"), &[filter::JOB]).await;
    let after: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM event")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let store = async |count: i32| {
        sqlx::query(
            "INSERT INTO event (id, source, type, subject, at, data, correlation_id, authtype,
                                dataschema, classification)
             SELECT gen_random_uuid(), 'test', $1, 'PM-R' || n, $2, '{}', gen_random_uuid(), 'system',
                    $4, 'confidential'
             FROM generate_series(1, $3) n",
        )
        .bind(catalog::JOB_CREATED)
        .bind(ctx.state.clock.now())
        .bind(count)
        .bind(fieldlinkd::kinds::JOB_CREATED.dataschema())
        .execute(&ctx.owner)
        .await
        .unwrap();
    };
    store(10_000).await;
    let path = format!("/api/v1/subscriptions/{id}/replay");
    let (status, made) = ctx
        .call("POST", &path, Some(json!({ "after": after })))
        .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    assert_eq!(made["enqueued"], 10_000);
    store(1).await;
    let (status, refused) = ctx
        .call("POST", &path, Some(json!({ "after": after })))
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(refused["code"], "limit");
    assert!(
        refused["detail"].as_str().unwrap().contains("10.000"),
        "{refused}"
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_filter_sees_the_attributes_and_never_the_data() {
    let receiver = Receiver::start().await;
    let Some(ctx) = service(&[&receiver], None).await else {
        return;
    };
    let subscribe_with = |name: &str, filters: Value| {
        let body =
            json!({ "name": name, "url": receiver.url(&format!("/{name}")), "filters": filters });
        ctx.call("POST", "/api/v1/subscriptions", Some(body))
    };
    for (name, filters) in [
        // Appointment facts only: a job cancelled before a day was agreed has none.
        (
            "termine",
            json!([{ "exact": { "dataschema": catalog::APPOINTMENT } }]),
        ),
        ("pm2", json!([{ "sql": "subject = 'PM-0002'" }])),
        // `reason` is in the data, which no filter sees.
        (
            "daten",
            json!([{ "exact": { "reason": "Vom Auftraggeber storniert" } }]),
        ),
    ] {
        let (status, made) = subscribe_with(name, filters).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }
    job(&ctx, "PM-0001").await;
    let second = job(&ctx, "PM-0002").await;
    cancel(&ctx, second).await;
    delivery::run(&ctx.state).await;

    let got = receiver.got();
    let to = |path: &str| -> Vec<(String, String)> {
        types(
            &got.iter()
                .filter(|got| got.path == path)
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(to("/termine"), []);
    assert_eq!(to("/daten"), []);
    let mut pm2 = to("/pm2");
    pm2.sort();
    assert_eq!(
        pm2,
        [
            ("PM-0002".to_owned(), catalog::JOB_CANCELLED.to_owned()),
            ("PM-0002".to_owned(), catalog::JOB_CREATED.to_owned()),
        ]
    );
    ctx.close().await;
}
