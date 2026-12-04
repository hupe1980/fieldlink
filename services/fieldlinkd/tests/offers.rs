//! The offer: the e-mail, the link, and what a firm may see before it takes a package.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{PUBLIC_URL, bearer, ctx, sample};
use fieldlink_service::Config;
use fieldlink_service::events::catalog;
use serde_json::{Value, json};
use sqlx::Row as _;

fn origin() -> [(&'static str, String); 1] {
    [("origin", PUBLIC_URL.to_owned())]
}

/// Jobs whose house numbers, names, serials, references and assets occur nowhere else.
fn distinctive() -> (Vec<Value>, Vec<String>) {
    let mut documents = Vec::new();
    let mut secrets = Vec::new();
    for n in 0..4 {
        let mut document = common::document(&format!("REF-QX-5550{n}"));
        document["site"]["street"] = json!(if n < 2 { "Hauptstraße" } else { "Am Markt" });
        document["site"]["house_number"] = json!(format!("987{n}"));
        document["site"]["addition"] = json!(format!("Hinterhaus-Z{n}"));
        document["customer"]["name"] = json!(format!("Zebulon Quastenflosser-{n}"));
        document["device"]["serial"] = json!(format!("1ZZZ999000077{n}"));
        document["assets"] = json!([format!("DE00056200000000000000000007777{n}")]);
        secrets.extend([
            format!("REF-QX-5550{n}"),
            format!("987{n}"),
            format!("Hinterhaus-Z{n}"),
            "Quastenflosser".to_owned(),
            format!("1ZZZ999000077{n}"),
            format!("DE00056200000000000000000007777{n}"),
        ]);
        documents.push(document);
    }
    (documents, secrets)
}

#[tokio::test]
async fn nothing_personal_reaches_the_firm_before_it_takes_the_package() {
    let Some(ctx) = ctx().await else { return };
    let (documents, secrets) = distinctive();
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
    ctx.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
        .await;
    let key = ctx.offer_key().await;

    let mail = sqlx::query("SELECT to_address, subject, text, html FROM mail")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let (to, subject, text, html): (String, String, String, String) = (
        mail.get("to_address"),
        mail.get("subject"),
        mail.get("text"),
        mail.get("html"),
    );
    assert_eq!(to, "auftrag@elektro-meier.example");
    assert_eq!(
        subject,
        "4 Zählerwechsel Strom in 48143 – Antwort bis 26.11.2026"
    );
    assert_eq!(
        text,
        format!(
            "Stadtwerke Musterstadt\n\n4 Zählerwechsel Strom\n48143 · bis 31.01.2027 · frühestens ab 01.12.2026\n\n\
             38,50 €  je erledigtem Auftrag\n12,00 €  je Fehlfahrt\nZahlung 14 Tage nach der Wochenabrechnung\n\n\
             Wo\n  48143  Am Markt: 2 Aufträge\n  48143  Hauptstraße: 2 Aufträge\n\n\
             Antwort bis Do, 26.11.2026\n\nPaket ansehen und antworten:\n{PUBLIC_URL}/a/{key}\n\n\
             Über den Link könnt ihr das Paket annehmen oder absagen. Adressen und Namen zeigt die Seite, \
             sobald ihr angenommen habt.\n"
        )
    );
    // One link, built from the configured public address; no image, no script.
    assert_eq!(text.matches("http").count(), 1);
    assert_eq!(html.matches("href=").count(), 1);
    assert!(html.contains(&format!("href=\"{PUBLIC_URL}/a/{key}\"")));
    assert!(
        !html.contains("<img") && !html.contains("<script") && html.contains("max-width:600px")
    );

    let page = ctx
        .request("GET", &format!("/api/v1/offers/{key}"), &[], None)
        .await;
    assert_eq!(page.status, StatusCode::OK);
    let offer = page.json();
    assert_eq!(offer["state"], "offered");
    assert_eq!(
        offer["auftraggeber"],
        json!({ "name": "Stadtwerke Musterstadt" })
    );
    assert_eq!(offer["answer_due"], "2026-11-26T23:00:00Z");
    assert_eq!(offer["package"]["count"], 4);
    assert_eq!(
        offer["package"]["streets"][1],
        json!({ "postcode": "48143", "street": "Hauptstraße", "count": 2 })
    );
    assert!(offer.get("jobs").is_none());

    // The same check for everything the link can obtain before the take: the page,
    // refused answers, and a decline of another kind of request.
    let no_note = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/decline"),
            &origin(),
            Some(json!({ "reason": "other" })),
        )
        .await;
    assert_eq!(no_note.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(no_note.json()["faults"][0]["field"], "/note");
    let foreign = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &[],
            Some(json!({})),
        )
        .await;
    for seen in [
        &subject,
        &text,
        &html,
        &page.text(),
        &no_note.text(),
        &foreign.text(),
    ] {
        for secret in &secrets {
            assert!(!seen.contains(secret.as_str()), "{secret:?} in {seen}");
        }
    }
    // Neither do the events, for whoever reads them.
    let events = ctx
        .request("GET", "/api/v1/events", &[bearer(common::SYSTEM)], None)
        .await
        .text();
    for secret in secrets.iter().filter(|secret| !secret.starts_with("REF-")) {
        assert!(
            !events.contains(secret.as_str()),
            "{secret:?} in the events"
        );
    }

    let taken = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin(),
            Some(json!({})),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.text());
    let offer = ctx.get(&format!("/api/v1/offers/{key}")).await;
    assert_eq!(offer, taken.json());
    assert_eq!(offer["state"], "taken");
    assert!(offer["answered_at"].is_string());
    let jobs = offer["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 4);
    assert_eq!(
        jobs[0],
        json!({ "reference": "REF-QX-55502", "location_label": null, "street": "Am Markt", "house_number": "9872", "addition": "Hinterhaus-Z2", "postcode": "48143",
                "town": "Musterstadt", "customer_name": "Zebulon Quastenflosser-2", "serial": "1ZZZ9990000772",
                "due": "2027-01-31" })
    );
    // Afterwards: placed, with events in order and the order numbers as subjects.
    let package = ctx.get(&format!("/api/v1/packages/{package}")).await;
    assert_eq!(
        (package["state"].as_str(), package["state_label"].as_str()),
        (Some("taken"), Some("Angenommen"))
    );
    let events = ctx.get("/api/v1/events?after=5").await;
    let seen: Vec<(&str, &str, Option<&str>)> = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["type"].as_str().unwrap(),
                e["subject"].as_str().unwrap(),
                e["sequence"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        seen[0],
        (catalog::JOB_PLACED, "REF-QX-55500", Some("0000000002"))
    );
    assert_eq!(
        seen[3],
        (catalog::JOB_PLACED, "REF-QX-55503", Some("0000000002"))
    );
    assert_eq!((seen[4].0, seen[4].2), (catalog::PACKAGE_TAKEN, None));
    assert_eq!(
        events["items"][0]["data"]["firm_name"],
        "Elektro Meier GmbH"
    );
    let job = ctx.get("/api/v1/jobs?q=REF-QX-55500").await["items"][0].clone();
    assert_eq!(
        (job["state"].as_str(), job["state_label"].as_str()),
        (Some("placed"), Some("Vergeben"))
    );

    let again = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin(),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (again.status, again.json()["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_key_is_stored_only_as_its_digest_and_every_wrong_key_gets_one_answer() {
    let Some(ctx) = ctx().await else { return };
    let (package, key) = ctx.called_off_sample().await;
    assert_eq!(key.len(), 43);
    // No value of any column equals the key; the link's table holds a digest.
    let digest: String = sqlx::query_scalar("SELECT key_digest FROM offer_link")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(digest.len(), 64);
    assert_ne!(digest, key);
    for (table, dump) in [
        (
            "offer_link",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM offer_link t",
        ),
        (
            "package",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM package t",
        ),
        (
            "job",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM job t",
        ),
        (
            "event",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM event t",
        ),
        (
            "job_history",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM job_history t",
        ),
        (
            "arrival",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM arrival t",
        ),
        (
            "idempotency_key",
            "SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM idempotency_key t",
        ),
    ] {
        let text: String = sqlx::query_scalar(dump).fetch_one(&ctx.pool).await.unwrap();
        assert!(!text.contains(&key), "{table} holds the key");
    }
    // The outbox holds the e-mail as it is sent, and with it the link.
    assert_eq!(ctx.count("mail").await, 1);

    // The key of a package that was called off again, as a foreign key.
    let other = ctx
        .post(
            "/api/v1/jobs",
            json!({ "documents": [common::document("PM-OTHER")] }),
        )
        .await;
    let other_id = other["packages"][0]["id"].as_str().unwrap().to_owned();
    ctx.post(&format!("/api/v1/packages/{other_id}/call-off"), json!({}))
        .await;
    let other_key = ctx.offer_key().await;
    sqlx::query("DELETE FROM offer_link WHERE key_digest <> $1")
        .bind(&digest)
        .execute(&ctx.pool)
        .await
        .unwrap();

    let mut changed = key.clone().into_bytes();
    changed[20] = if changed[20] == b'A' { b'B' } else { b'A' };
    let wrong = [
        String::from_utf8(changed).unwrap(),
        "A".repeat(43),
        other_key,
        "short".to_owned(),
        format!("{key}x"),
        "..%2F..%2Fetc".to_owned(),
        package.clone(),
        "%00".to_owned(),
    ];
    let mut answers = Vec::new();
    for key in &wrong {
        let answer = ctx
            .request("GET", &format!("/api/v1/offers/{key}"), &[], None)
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{key}");
        let mut headers: Vec<(String, String)> = answer
            .headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()))
            .collect();
        headers.sort();
        answers.push((answer.bytes, headers));
    }
    assert!(
        answers.windows(2).all(|pair| pair[0] == pair[1]),
        "the answers differ"
    );
    let body: Value = serde_json::from_slice(&answers[0].0).unwrap();
    assert_eq!(body["detail"], "Diesen Link gibt es nicht (mehr).");
    // The same for an answer to a wrong key.
    let take = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{}/take", wrong[0]),
            &origin(),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (take.status, take.bytes),
        (StatusCode::NOT_FOUND, answers[0].0.clone())
    );
    assert_eq!(
        ctx.get(&format!("/api/v1/offers/{key}")).await["state"],
        "offered"
    );
    ctx.close().await;
}

#[tokio::test]
async fn opening_the_link_a_hundred_times_changes_nothing() {
    let Some(ctx) = ctx().await else { return };
    let (package, key) = ctx.called_off_sample().await;
    let snapshot = |ctx: &common::Ctx| {
        let pool = ctx.pool.clone();
        async move {
            let text: String = sqlx::query_scalar(
                "SELECT (SELECT string_agg(row_to_json(p)::text, '' ORDER BY id) FROM package p)
                     || (SELECT string_agg(j.state, '' ORDER BY id) FROM job j)
                     || (SELECT COUNT(*) FROM event)::text || (SELECT COUNT(*) FROM job_history)::text
                     || (SELECT COUNT(*) FROM mail)::text || (SELECT COUNT(*) FROM offer_link)::text",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            text
        }
    };
    let before = snapshot(&ctx).await;
    let first = ctx
        .request("GET", &format!("/api/v1/offers/{key}"), &[], None)
        .await;
    for n in 0..100 {
        // A mail scanner sends what it likes: no origin, any agent, GET and HEAD.
        let method = if n % 2 == 0 { "GET" } else { "HEAD" };
        let headers = [
            ("user-agent", "LinkScanner/1.0".to_owned()),
            ("sec-fetch-site", "none".to_owned()),
        ];
        let answer = ctx
            .request(method, &format!("/api/v1/offers/{key}"), &headers, None)
            .await;
        assert_eq!(answer.status, StatusCode::OK);
        if method == "GET" {
            assert_eq!(answer.bytes, first.bytes);
        }
        assert_eq!(answer.headers["cache-control"], "no-store");
        assert_eq!(answer.headers["referrer-policy"], "no-referrer");
    }
    // Neither does a scanner that follows forms with GET.
    for path in ["take", "decline"] {
        let answer = ctx
            .request("GET", &format!("/api/v1/offers/{key}/{path}"), &[], None)
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(snapshot(&ctx).await, before);
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["state"],
        "offered"
    );
    assert_eq!(ctx.count("event").await, 38);
    ctx.close().await;
}

#[tokio::test]
async fn an_answer_from_another_origin_is_refused() {
    let Some(ctx) = ctx().await else { return };
    let (package, key) = ctx.called_off_sample().await;
    let foreign: Vec<Vec<(&str, String)>> = vec![
        vec![],
        vec![("origin", "https://evil.example".to_owned())],
        vec![("origin", "null".to_owned())],
        vec![("origin", format!("{PUBLIC_URL}.evil.example"))],
        vec![("origin", PUBLIC_URL.replace("https", "http"))],
        vec![
            ("sec-fetch-site", "cross-site".to_owned()),
            ("origin", PUBLIC_URL.to_owned()),
        ],
        vec![("sec-fetch-site", "same-site".to_owned())],
        vec![("sec-fetch-site", "none".to_owned())],
        vec![("referer", format!("{PUBLIC_URL}/a/{key}"))],
    ];
    for headers in &foreign {
        for (path, body) in [
            ("take", json!({})),
            ("decline", json!({ "reason": "price" })),
        ] {
            let answer = ctx
                .request(
                    "POST",
                    &format!("/api/v1/offers/{key}/{path}"),
                    headers,
                    Some(body),
                )
                .await;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path} {headers:?}");
            assert_eq!(answer.json()["code"], "forbidden");
            assert_eq!(
                answer.json()["detail"],
                "Annehmen und Absagen geht nur von der Seite des Angebots aus."
            );
        }
    }
    // The refusal is the same for a key that leads nowhere: it says nothing about keys.
    let unknown = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{}/take", "A".repeat(43)),
            &[],
            Some(json!({})),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::FORBIDDEN);
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["state"],
        "offered"
    );
    assert_eq!(ctx.count("event").await, 38);

    // The page itself may: the browser says same-origin.
    let own = [("sec-fetch-site", "same-origin".to_owned())];
    let taken = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &own,
            Some(json!({})),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK);
    // And an answer needs a JSON body, which a plain form cannot send.
    ctx.close().await;
}

#[tokio::test]
async fn a_firm_that_cannot_says_why_from_the_fixed_list() {
    let Some(ctx) = ctx().await else { return };
    let (package, key) = ctx.called_off_sample().await;
    let decline = |body: Value| {
        let (ctx, key) = (&ctx, key.clone());
        async move {
            ctx.request(
                "POST",
                &format!("/api/v1/offers/{key}/decline"),
                &origin(),
                Some(body),
            )
            .await
        }
    };
    for (body, field) in [
        (json!({ "reason": "too-far" }), "/reason"),
        (json!({ "reason": "other" }), "/note"),
        (json!({ "reason": "other", "note": "  " }), "/note"),
        (json!({ "reason": "price", "note": "a\nb" }), "/note"),
        (
            json!({ "reason": "price", "note": "x".repeat(501) }),
            "/note",
        ),
    ] {
        let answer = decline(body).await;
        assert_eq!(
            answer.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            answer.text()
        );
        assert_eq!(answer.json()["faults"][0]["field"], field);
    }
    assert_eq!(
        decline(json!({})).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["state"],
        "offered"
    );

    let answer = decline(json!({ "reason": "other", "note": " Betriebsferien bis Januar " })).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let offer = answer.json();
    assert_eq!(offer["state"], "unplaced");
    assert_eq!(
        offer["reason"],
        json!({ "code": "other", "label": "Anderes" })
    );
    assert_eq!(offer["note"], "Betriebsferien bis Januar");
    assert!(offer.get("jobs").is_none());

    let package = ctx.get(&format!("/api/v1/packages/{package}")).await;
    assert_eq!(
        (package["state"].as_str(), package["note"].as_str()),
        (Some("unplaced"), Some("Betriebsferien bis Januar"))
    );
    assert_eq!(package["history"][2]["cause"], "declined");
    let inbox = ctx.get("/api/v1/inbox").await;
    assert_eq!(
        inbox["items"][0]["reason"],
        "Die Firma schafft es nicht: Anderes."
    );
    let unplaced: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job WHERE state = 'unplaced'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(unplaced, 36);
    let last = ctx.get("/api/v1/events?after=74").await["items"][0].clone();
    assert_eq!(last["type"], catalog::PACKAGE_UNPLACED);
    // No event carries a person's words: the firm's note stays with the package.
    assert!(last["data"].get("note").is_none(), "{last}");
    assert!(!last.to_string().contains("Betriebsferien"));
    assert_eq!(last["data"]["reason"]["label"], "Anderes");

    let again = decline(json!({ "reason": "no-capacity" })).await;
    assert_eq!(
        (again.status, again.json()["code"].as_str()),
        (StatusCode::CONFLICT, Some("wrong-state"))
    );
    // Nothing about the firm changed: the package can be called off to it again.
    let id = package["id"].as_str().unwrap();
    assert_eq!(
        ctx.post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
            .await["state"],
        "offered"
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_line_break_reaches_no_mail() {
    let Some(ctx) = ctx().await else { return };
    let mut broken = common::document("PM-1");
    broken["site"]["street"] = json!("Hauptstraße\r\nBcc: someone@evil.example");
    let mut town = common::document("PM-2");
    town["site"]["town"] = json!("Musterstadt\nSubject: x");
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": [broken, town] }))
        .await;
    assert_eq!(result["summary"]["refused"], 2);
    assert_eq!(result["rows"][0]["faults"][0]["code"], "invalid-text");
    assert_eq!(
        result["rows"][0]["faults"][0]["sentence"],
        "Die Straße enthält ein Steuerzeichen, etwa einen Zeilenumbruch."
    );
    assert_eq!(ctx.count("job").await, 0);

    // Markup in a street is text: stored as sent, escaped in the HTML part.
    let mut markup = common::document("PM-3");
    markup["site"]["street"] = json!("<script>alert(1)</script> & Söhne");
    let result = ctx
        .post("/api/v1/jobs", json!({ "documents": [markup] }))
        .await;
    let id = result["packages"][0]["id"].as_str().unwrap();
    ctx.post(&format!("/api/v1/packages/{id}/call-off"), json!({}))
        .await;
    let (text, html): (String, String) = sqlx::query_as("SELECT text, html FROM mail")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(text.contains("48143  <script>alert(1)</script> & Söhne: 1 Auftrag\n"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; Söhne: 1 Auftrag"));
    assert!(!html.contains("<script"));
    let job = ctx.get("/api/v1/jobs?q=%3Cscript").await["items"][0].clone();
    assert_eq!(job["street"], "<script>alert(1)</script> & Söhne");
    ctx.close().await;
}

#[test]
fn production_refuses_a_plain_public_address() {
    let env = |url: &str| {
        let digest = "ab".repeat(32);
        [
            ("FIELDLINK_PUBLIC_URL", url),
            ("FIELDLINK_DATABASE_URL", "postgres://x"),
            ("FIELDLINK_DATA_DIR", "d"),
            ("FIELDLINK_CATALOG_DIR", "c"),
            ("FIELDLINK_TOKENS_COORDINATOR", digest.as_str()),
            ("FIELDLINK_SMTP_URL", "smtps://mail.example"),
            ("FIELDLINK_BLOB_DIR", "b"),
            ("FIELDLINK_RECORD_SIGNING_KEY_FILE", "signing.key"),
            ("FIELDLINK_RECORD_SIGNING_KEY_VALID_FROM", "2027-01-01"),
        ]
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
    };
    let refused = Config::from_parts(None, &env("http://fieldlink.example")).unwrap_err();
    assert_eq!(refused.0.len(), 1);
    assert!(
        refused
            .to_string()
            .contains("`public_url` must begin with https://")
    );
    assert!(Config::from_parts(None, &env("https://fieldlink.example")).is_ok());
    let _ = sample;
}

/// A mail server that accepts one message and hands back what it was given.
fn mail_server() -> (String, std::thread::JoinHandle<String>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("smtp://{}", listener.local_addr().unwrap());
    let received = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut answer = stream.try_clone().unwrap();
        let mut lines = BufReader::new(stream).lines();
        answer.write_all(b"220 test\r\n").unwrap();
        let (mut data, mut message) = (false, String::new());
        while let Some(Ok(line)) = lines.next() {
            let reply: &[u8] = if data && line == "." {
                data = false;
                b"250 ok\r\n"
            } else if data {
                message.push_str(&line);
                message.push('\n');
                continue;
            } else if line.starts_with("DATA") {
                data = true;
                b"354 go\r\n"
            } else if line.starts_with("QUIT") {
                answer.write_all(b"221 bye\r\n").unwrap();
                break;
            } else {
                b"250 ok\r\n"
            };
            answer.write_all(reply).unwrap();
        }
        message
    });
    (url, received)
}

#[tokio::test]
async fn a_mail_that_was_sent_leaves_no_link_in_the_database() {
    let Some(ctx) = ctx().await else { return };
    let (_, key) = ctx.called_off_sample().await;
    let (url, received) = mail_server();
    let sender =
        fieldlinkd::mail::Sender::new(&url, "fieldlink", "no-reply@fieldlink.test").unwrap();
    assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(1));

    let message = received.join().unwrap().replace("=\n", "");
    assert!(
        message.contains("To: auftrag@elektro-meier.example"),
        "{message}"
    );
    assert!(
        message.contains(&format!("{PUBLIC_URL}/a/{key}")),
        "{message}"
    );

    let left: String = sqlx::query_scalar(
        "SELECT string_agg(row_to_json(t)::text, ' ') FROM mail t WHERE sent_at IS NOT NULL",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert!(!left.contains(&key), "the outbox still holds the link");
    assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(0));
    ctx.close().await;
}

/// The address of a mail server that is not there.
fn no_mail_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("smtp://{}", listener.local_addr().unwrap())
}

#[tokio::test]
async fn a_mail_that_cannot_be_sent_is_tried_again_and_then_the_package_is_open_again() {
    let Some(ctx) = ctx().await else { return };
    let (package, key) = ctx.called_off_sample().await;
    let sender =
        fieldlinkd::mail::Sender::new(&no_mail_server(), "fieldlink", "no-reply@fieldlink.test")
            .unwrap();
    let mail = || async {
        let row = sqlx::query("SELECT attempts, error, sent_at IS NULL AS unsent, text FROM mail")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
        (
            row.get::<i32, _>("attempts"),
            row.get::<Option<String>, _>("error"),
            row.get::<bool, _>("unsent"),
            row.get::<String, _>("text"),
        )
    };

    // A server that is away for a moment costs nothing: the next pass tries again.
    for attempt in 1..=2 {
        assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(1));
        let (attempts, error, unsent, text) = mail().await;
        assert_eq!((attempts, error, unsent), (attempt, None, true));
        assert!(text.contains(&key), "the body is kept for the next try");
    }
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["state"],
        "offered"
    );

    // The tenth failure is the last: the firm never heard of the package, so it is open.
    sqlx::query("UPDATE mail SET attempts = 9")
        .execute(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(1));
    let (attempts, error, unsent, text) = mail().await;
    assert_eq!(
        (attempts, error.as_deref(), unsent, text.as_str()),
        (10, Some("smtp"), true, "")
    );
    assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(0));
    let read = ctx.get(&format!("/api/v1/packages/{package}")).await;
    assert_eq!(read["state"], "unplaced");
    assert_eq!(
        read["reason"],
        json!({ "code": "mail-not-sent", "label": "E-Mail nicht zustellbar" })
    );
    let last = read["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (last["cause"].as_str(), last["label"].as_str()),
        (Some("mail-not-sent"), Some("E-Mail nicht zustellbar"))
    );
    let inbox = ctx.get("/api/v1/inbox").await;
    assert_eq!(
        inbox["items"][0]["reason"],
        "Die E-Mail an die Firma konnte nicht zugestellt werden."
    );
    assert_eq!(inbox["items"][0]["action"]["kind"], "call-off");
    let states: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT state FROM job WHERE package_id IS NOT NULL")
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(states, ["unplaced"]);
    let causes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_history WHERE cause = 'mail-not-sent' AND to_state = 'unplaced'",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(causes, 36);
    let unplaced: Value = sqlx::query_scalar("SELECT data FROM event WHERE type = $1")
        .bind(catalog::PACKAGE_UNPLACED)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(unplaced["reason"]["code"], "mail-not-sent");
    // The link reached nobody and leads nowhere; „Erneut abrufen" writes a new one.
    assert_eq!(ctx.count("offer_link").await, 0);
    assert_eq!(
        ctx.call("GET", &format!("/api/v1/offers/{key}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
            .await["state"],
        "offered"
    );
    assert_eq!(ctx.count("offer_link").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_mail_for_a_package_past_its_deadline_is_given_up() {
    let Some(ctx) = ctx().await else { return };
    let (package, _) = ctx.called_off_sample().await;
    let sender =
        fieldlinkd::mail::Sender::new(&no_mail_server(), "fieldlink", "no-reply@fieldlink.test")
            .unwrap();
    ctx.state
        .clock
        .set(&ctx.pool, time::macros::datetime!(2026-11-26 23:00:00 UTC))
        .await
        .unwrap();
    assert_eq!(sender.send_pending(&ctx.state).await.ok(), Some(1));
    let (error, text): (Option<String>, String) = sqlx::query_as("SELECT error, text FROM mail")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!((error.as_deref(), text.as_str()), (Some("smtp"), ""));
    assert_eq!(
        ctx.get(&format!("/api/v1/packages/{package}")).await["reason"]["code"],
        "mail-not-sent"
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_link_stops_showing_the_jobs_two_weeks_after_the_last_due_day() {
    let Some(ctx) = ctx().await else { return };
    let (_, key) = ctx.called_off_sample().await;
    let taken = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin(),
            Some(json!({})),
        )
        .await;
    let last_due = taken.json()["package"]["last_due"]
        .as_str()
        .unwrap()
        .to_owned();
    let last_due = time::Date::parse(
        &last_due,
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .unwrap();
    // Noon in Berlin on the fourteenth day after, and on the fifteenth.
    let noon = |days: i64| {
        (last_due + time::Duration::days(days))
            .with_hms(11, 0, 0)
            .unwrap()
    };
    ctx.state
        .clock
        .set(&ctx.pool, noon(14).assume_utc())
        .await
        .unwrap();
    let shown = ctx.get(&format!("/api/v1/offers/{key}")).await;
    assert_eq!(shown["jobs"].as_array().map(Vec::len), Some(36));
    ctx.state
        .clock
        .set(&ctx.pool, noon(15).assume_utc())
        .await
        .unwrap();
    let later = ctx.get(&format!("/api/v1/offers/{key}")).await;
    assert_eq!(later["state"], "taken");
    assert!(later.get("jobs").is_none(), "{later}");
    assert!(later["answered_at"].is_string());
    ctx.close().await;
}
