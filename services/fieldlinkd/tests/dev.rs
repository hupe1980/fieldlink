//! Development mode, and that nothing of it exists without it.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::collections::BTreeMap;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, bearer, ctx, ctx_with, sample};
use fieldlink_service::Config;
use fieldlink_service::events::catalog;
use serde_json::json;

#[tokio::test]
async fn in_production_no_development_route_exists() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let table = fieldlinkd::route_table();
    let dev: Vec<_> = table
        .iter()
        .filter(|(_, path)| path.contains("/dev/"))
        .collect();
    assert_eq!(dev.len(), 16, "{dev:?}");
    for (method, path) in dev {
        let path = path
            .replace("{id}", "01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10")
            .replace("{name}", "alt-zaehler.jpg");
        for headers in [vec![], vec![bearer(COORDINATOR)]] {
            let body =
                (method != "GET").then(|| json!({ "days": 1, "now": "2030-01-01T00:00:00Z" }));
            let answer = ctx.request(method, &path, &headers, body).await;
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{method} {path}");
            assert_eq!(answer.json()["code"], "not-found");
            assert_eq!(
                answer.json()["detail"],
                "Unter dieser Adresse gibt es nichts."
            );
        }
    }
    // The clock is the system's and nothing can move it.
    let me = ctx.get("/api/v1/me").await;
    assert_eq!(
        (
            me["clock"]["simulated"].as_bool(),
            me["development"].as_bool()
        ),
        (Some(false), Some(false))
    );
    assert!(ctx.state.dev_tokens.is_none() && ctx.state.owner.is_none());
    // The service's own address is no receiver here: only development mode lists it.
    for url in [
        format!("http://{}/api/v1/dev/sink", ctx.state.config.listen),
        format!("https://{}/api/v1/dev/sink", ctx.state.config.listen),
        "https://localhost/api/v1/dev/sink".to_owned(),
    ] {
        let body =
            json!({ "name": "Testempfänger", "url": url, "patterns": [catalog::ALL_PATTERN] });
        let (status, refused) = ctx.call("POST", "/api/v1/subscriptions", Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{url}: {refused}");
        assert_eq!(refused["code"], "address-refused", "{url}");
    }
    // The document needs a credential here; the screens need none, and the
    // development pages are not there.
    assert_eq!(
        ctx.request("GET", "/openapi.json", &[], None).await.status,
        StatusCode::UNAUTHORIZED
    );
    for (path, status) in [
        ("/dev", StatusCode::NOT_FOUND),
        ("/dev/mail", StatusCode::NOT_FOUND),
        ("/desk", StatusCode::OK),
        ("/developer", StatusCode::OK),
    ] {
        assert_eq!(
            ctx.request("GET", path, &[], None).await.status,
            status,
            "{path}"
        );
    }
    ctx.close().await;
}

#[test]
fn development_mode_refuses_to_listen_beyond_loopback_and_production_a_simulated_clock() {
    let env = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = [
            ("ENVIRONMENT", "development"),
            ("DATABASE_URL", "postgres://x"),
            ("DATA_DIR", "d"),
            ("CATALOG_DIR", "c"),
        ]
        .iter()
        .chain(pairs)
        .map(|(key, value)| (format!("FIELDLINK_{key}"), (*value).to_owned()))
        .collect();
        env.retain(|_, value| !value.is_empty());
        env
    };
    let refused = Config::from_parts(None, &env(&[("LISTEN", "0.0.0.0:8080")])).unwrap_err();
    assert_eq!(refused.0.len(), 1);
    assert!(
        refused
            .to_string()
            .contains("development mode listens only on the loopback interface")
    );
    assert!(Config::from_parts(None, &env(&[("LISTEN", "192.168.1.5:8080")])).is_err());
    assert!(
        Config::from_parts(
            None,
            &env(&[("LISTEN", "0.0.0.0:8080"), ("DEV_PUBLIC", "true")])
        )
        .is_ok()
    );
    assert!(Config::from_parts(None, &env(&[("LISTEN", "127.0.0.1:8080")])).is_ok());

    let digest = "ab".repeat(32);
    let production = [
        ("ENVIRONMENT", "production"),
        ("PUBLIC_URL", "https://fieldlink.example"),
        ("TOKENS_COORDINATOR", digest.as_str()),
        ("TOKENS_SYSTEM", digest.as_str()),
        ("CLOCK", "simulated:2026-11-19T08:00:00+01:00"),
    ];
    let refused = Config::from_parts(None, &env(&production)).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("a simulated `clock` exists only in development mode")
    );
    // Without tokens, a mail server or a directory for photos production does not
    // start at all.
    let refused = Config::from_parts(None, &env(&production[..2])).unwrap_err();
    assert_eq!(refused.0.len(), 6, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("`akte.signing_key_file` is missing")
    );
    assert!(refused.to_string().contains("`smtp.url` is missing"));
    assert!(refused.to_string().contains("`blob_dir` is missing"));
}

#[tokio::test]
async fn the_road_by_the_development_routes_alone() {
    let Some(ctx) = ctx().await else { return };
    // No credential is needed for the development routes; they hand one out.
    let session = ctx
        .request("GET", "/api/v1/dev/session?role=system", &[], None)
        .await
        .json();
    assert_eq!(session["role"], "system");
    let me = ctx
        .request(
            "GET",
            "/api/v1/me",
            &[bearer(session["token"].as_str().unwrap())],
            None,
        )
        .await
        .json();
    assert_eq!(
        (
            me["role"].as_str(),
            me["development"].as_bool(),
            me["clock"]["simulated"].as_bool()
        ),
        (Some("system"), Some(true), Some(true))
    );
    assert_eq!(
        me["auftraggeber"],
        json!({ "id": "stadtwerke-musterstadt", "name": "Stadtwerke Musterstadt" })
    );
    let session = ctx
        .request("GET", "/api/v1/dev/session", &[], None)
        .await
        .json();
    assert_eq!(session["role"], "coordinator");
    let token = session["token"].as_str().unwrap().to_owned();
    assert!(token.len() >= 32);
    assert_eq!(
        ctx.request("GET", "/api/v1/dev/session?role=admin", &[], None)
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        ctx.request("GET", "/api/v1/me", &[], None).await.status,
        StatusCode::UNAUTHORIZED
    );

    let list = ctx
        .request("GET", "/api/v1/dev/sample-list", &[], None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.bytes, sample("liste.csv"));
    assert!(
        list.headers["content-disposition"]
            .to_str()
            .unwrap()
            .contains("liste.csv")
    );

    let clock = ctx
        .request("GET", "/api/v1/dev/clock", &[], None)
        .await
        .json();
    assert_eq!(clock["simulated"], true);
    assert!(
        clock["now"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-19T07:00:")
    );

    let (paket, key) = ctx.called_off_sample().await;
    let outbox = ctx
        .request("GET", "/api/v1/dev/mail", &[], None)
        .await
        .json();
    assert_eq!(outbox["items"].as_array().unwrap().len(), 1);
    let item = &outbox["items"][0];
    assert_eq!(item["to"], "auftrag@elektro-meier.example");
    assert_eq!(
        item["subject"],
        "36 Zählerwechsel Strom in 48143–48151 – Antwort bis 26.11.2026"
    );
    assert!(item.get("text").is_none());
    let mail = ctx
        .request(
            "GET",
            &format!("/api/v1/dev/mail/{}", item["id"].as_str().unwrap()),
            &[],
            None,
        )
        .await
        .json();
    assert_eq!(
        mail["links"],
        json!([format!("{}/a/{key}", common::PUBLIC_URL)])
    );
    assert!(
        mail["text"]
            .as_str()
            .unwrap()
            .contains("48143  Hauptstraße: 5 Aufträge")
    );
    assert!(
        mail["html"]
            .as_str()
            .unwrap()
            .starts_with("<!doctype html>")
    );

    // Advancing the clock runs the deadline pass: three days are not enough, …
    let advance = |body| {
        let ctx = &ctx;
        async move {
            ctx.request("POST", "/api/v1/dev/clock/advance", &[], Some(body))
                .await
        }
    };
    let clock = advance(json!({ "days": 3 })).await.json();
    assert!(
        clock["now"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-22T07:00:")
    );
    advance(json!({ "days": 3 })).await;
    assert_eq!(
        ctx.get(&format!("/api/v1/pakete/{paket}")).await["state"],
        "offered"
    );
    // … nine are.
    advance(json!({ "days": 3, "hours": 1 })).await;
    let lapsed = ctx.get(&format!("/api/v1/pakete/{paket}")).await;
    assert_eq!(lapsed["state"], "unplaced");
    assert_eq!(lapsed["reason"]["label"], "Keine Antwort bis 26.11.2026");
    assert_eq!(
        advance(json!({ "days": 4000 })).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let set = ctx
        .request(
            "PUT",
            "/api/v1/dev/clock",
            &[],
            Some(json!({ "now": "2026-12-24T18:00:00+01:00" })),
        )
        .await;
    assert_eq!(
        set.json()["now"].as_str().map(|now| &now[..16]),
        Some("2026-12-24T17:00")
    );
    assert_eq!(
        ctx.request(
            "PUT",
            "/api/v1/dev/clock",
            &[],
            Some(json!({ "now": "morgen" }))
        )
        .await
        .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Another site in the same browser changes nothing; the pages themselves do.
    let from = |site: &str| [("sec-fetch-site", site.to_owned())];
    for site in ["cross-site", "same-site", "none"] {
        for (method, path, body) in [
            ("POST", "/api/v1/dev/reset", None),
            (
                "POST",
                "/api/v1/dev/clock/advance",
                Some(json!({ "days": 1 })),
            ),
            (
                "PUT",
                "/api/v1/dev/clock",
                Some(json!({ "now": "2030-01-01T00:00:00Z" })),
            ),
        ] {
            let refused = ctx.request(method, path, &from(site), body).await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{site} {path}");
            assert_eq!(refused.json()["code"], "forbidden");
        }
    }
    assert!(ctx.count("job").await > 0);
    let own = ctx
        .request(
            "POST",
            "/api/v1/dev/clock/advance",
            &from("same-origin"),
            Some(json!({ "hours": 1 })),
        )
        .await;
    assert_eq!(own.status, StatusCode::OK);

    // From the start again: everything empty, the clock back, the token still good.
    let reset = ctx.request("POST", "/api/v1/dev/reset", &[], None).await;
    assert_eq!(
        (reset.status, reset.bytes.len()),
        (StatusCode::NO_CONTENT, 0)
    );
    for table in [
        "job",
        "paket",
        "arrival",
        "event",
        "job_history",
        "mail",
        "offer_link",
    ] {
        assert_eq!(ctx.count(table).await, 0, "{table}");
    }
    let clock = ctx
        .request("GET", "/api/v1/dev/clock", &[], None)
        .await
        .json();
    assert!(
        clock["now"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-19T07:00:")
    );
    assert_eq!(
        ctx.request("GET", "/api/v1/inbox", &[bearer(&token)], None)
            .await
            .json(),
        json!({ "items": [] })
    );
    let again = ctx.import("liste.csv", &sample("liste.csv")).await;
    assert_eq!(again["summary"]["created"], 37);
    // The positions start again, too.
    assert_eq!(ctx.get("/api/v1/events").await["next"], 37);
    ctx.close().await;
}

#[tokio::test]
async fn the_screens_document_carries_the_policy_and_the_interface_never_falls_through() {
    let Some(ctx) = ctx().await else { return };
    for path in [
        "/",
        "/desk/import",
        "/a/some-key",
        "/einsatz",
        "/einsatz/auftrag/0193a5c2",
        "/f/monteure",
        "/dev/mail",
        "/index.html",
        "/offer.html",
        "/einsatz.html",
    ] {
        let page = ctx.request("GET", path, &[], None).await;
        assert_eq!(page.status, StatusCode::OK, "{path}");
        assert_eq!(page.headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(
            page.headers["content-security-policy"],
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; \
             connect-src 'self'; img-src 'self' data: blob:; frame-src 'self'; base-uri 'none'; \
             form-action 'self'"
        );
        assert_eq!(
            page.headers["permissions-policy"],
            "camera=(self), geolocation=(), microphone=()"
        );
        assert_eq!(page.headers["referrer-policy"], "no-referrer");
        assert_eq!(page.headers["x-content-type-options"], "nosniff");
        assert!(page.text().to_lowercase().starts_with("<!doctype html>"));
    }
    for (method, path) in [
        ("GET", "/api/v1/nothing"),
        ("GET", "/api"),
        ("GET", "/api/v2/jobs"),
        ("DELETE", "/api/v1/jobs"),
        ("POST", "/desk"),
        ("GET", "/health/nothing"),
        ("PUT", "/api/v1/dev/reset"),
    ] {
        let answer = ctx
            .request(method, path, &[bearer(COORDINATOR)], None)
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{method} {path}");
        assert_eq!(
            answer.headers["content-type"], "application/problem+json",
            "{method} {path}"
        );
        assert_eq!(answer.json()["code"], "not-found");
    }
    // A file that is not there is not the document either.
    assert_eq!(
        ctx.request("GET", "/assets/missing-abc123.js", &[], None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.request("GET", "/../Cargo.toml", &[], None).await.status,
        StatusCode::NOT_FOUND
    );

    let live = ctx.request("GET", "/health/live", &[], None).await;
    assert_eq!(
        (live.status, live.json()),
        (StatusCode::OK, json!({ "status": "ok" }))
    );
    assert_eq!(
        ctx.request("GET", "/health/ready", &[], None).await.status,
        StatusCode::OK
    );
    // In development the document is open, and it is the one that is committed.
    let document = ctx.request("GET", "/openapi.json", &[], None).await;
    assert_eq!(document.status, StatusCode::OK);
    assert_eq!(
        document.json()["openapi"]
            .as_str()
            .map(|version| &version[..3]),
        Some("3.1")
    );
    ctx.close().await;
}

/// The service of a test, listening where its configuration says, so that its own
/// receiver can be sent to.
async fn listening() -> Option<common::Ctx> {
    listening_on("127.0.0.1:0").await
}

/// [`listening`] on an address of the test's choice; `None` too where the machine
/// has no such interface.
async fn listening_on(address: &str) -> Option<common::Ctx> {
    let listener = tokio::net::TcpListener::bind(address).await.ok()?;
    let options = Options {
        listen: Some(listener.local_addr().unwrap().to_string()),
        ..Options::default()
    };
    let ctx = ctx_with(options).await?;
    let app = ctx.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(ctx)
}

#[tokio::test]
async fn the_receiver_of_development_mode_checks_what_it_gets() {
    let Some(ctx) = listening().await else { return };
    let sink = format!("http://{}/api/v1/dev/sink", ctx.state.config.listen);
    let patterns = [catalog::JOB_PATTERN];
    let (id, _) = common::subscribe(&ctx, "Testempfänger", &sink, &patterns).await;
    let path = format!("/api/v1/subscriptions/{id}");
    let ping = ctx.post(&format!("{path}/ping"), json!({})).await;
    assert_eq!(
        (&ping["delivered"], &ping["status"]),
        (&json!(true), &json!(204))
    );
    ctx.post(
        "/api/v1/jobs",
        json!({ "documents": [common::document("PM-0001")] }),
    )
    .await;
    fieldlinkd::delivery::run(&ctx.state).await;

    let got = ctx
        .request("GET", "/api/v1/dev/sink", &[], None)
        .await
        .json();
    let items = got["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    // Newest first.
    assert_eq!(items[0]["type"], catalog::JOB_CREATED);
    assert_eq!(items[0]["subject"], "PM-0001");
    assert!(items[0]["body"]["data"]["job_id"].is_string());
    assert_eq!(items[0]["webhook_id"], items[0]["body"]["id"]);
    assert_eq!(items[1]["type"], catalog::TEST_PING);
    assert_eq!(items[1]["subject"], serde_json::Value::Null);
    assert!(
        items.iter().all(|item| item["signature_valid"] == true),
        "{got}"
    );

    // A message signed with a secret the service does not know is shown as such.
    let stranger = fieldlink_service::webhooks::new_secret().unwrap();
    let body = json!({ "type": catalog::JOB_CREATED, "subject": "PM-FAKE" }).to_string();
    let body = body.as_str();
    let now = ctx.state.clock.now().unix_timestamp();
    let forged = [
        ("webhook-id", "forged".to_owned()),
        ("webhook-timestamp", now.to_string()),
        (
            "webhook-signature",
            fieldlink_service::webhooks::sign(&stranger, "forged", now, body.as_bytes()).unwrap(),
        ),
    ];
    let request = |headers: &[(&'static str, String)]| {
        let mut request = axum::http::Request::builder()
            .method("POST")
            .uri("/api/v1/dev/sink");
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        request
            .body(axum::body::Body::from(body.to_owned()))
            .unwrap()
    };
    assert_eq!(
        ctx.send(request(&forged)).await.status,
        StatusCode::NO_CONTENT
    );
    let got = ctx
        .request("GET", "/api/v1/dev/sink", &[], None)
        .await
        .json();
    assert_eq!(got["items"][0]["subject"], "PM-FAKE");
    assert_eq!(got["items"][0]["signature_valid"], false);
    // Another site's page cannot post or empty it.
    let mut cross = forged.to_vec();
    cross.push(("sec-fetch-site", "cross-site".to_owned()));
    assert_eq!(
        ctx.send(request(&cross)).await.status,
        StatusCode::FORBIDDEN
    );
    let cross = [("sec-fetch-site", "cross-site".to_owned())];
    let refused = ctx
        .request("DELETE", "/api/v1/dev/sink", &cross, None)
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    // `?fail=1` in the address makes it a receiver that fails.
    let failing =
        json!({ "name": "Testempfänger", "url": format!("{sink}?fail=1"), "patterns": patterns });
    ctx.call("PUT", &path, Some(failing)).await;
    let ping = ctx.post(&format!("{path}/ping"), json!({})).await;
    assert_eq!(
        (&ping["delivered"], &ping["status"]),
        (&json!(false), &json!(500))
    );
    let got = ctx
        .request("GET", "/api/v1/dev/sink", &[], None)
        .await
        .json();
    assert_eq!(got["items"].as_array().unwrap().len(), 3);
    let cleared = ctx.request("DELETE", "/api/v1/dev/sink", &[], None).await;
    assert_eq!(cleared.status, StatusCode::NO_CONTENT);
    let got = ctx
        .request("GET", "/api/v1/dev/sink", &[], None)
        .await
        .json();
    assert_eq!(got["items"], json!([]));
    ctx.close().await;
}

#[tokio::test]
async fn development_keys_photos_and_scans_and_a_reset_that_leaves_nothing() {
    let Some(ctx) = listening().await else { return };
    ctx.taken_sample().await;
    let mailed = ctx.mailed_firm_key().await;
    let session = |query: &'static str| {
        let ctx = &ctx;
        async move {
            let path = format!("/api/v1/dev/session?{query}");
            let answer = ctx.request("GET", &path, &[], None).await;
            assert_eq!(answer.status, StatusCode::OK, "{query}: {}", answer.text());
            answer.json()["token"].as_str().unwrap().to_owned()
        }
    };
    let opens = |key: String, path: &'static str| {
        let ctx = &ctx;
        async move { ctx.with(&key, "GET", path, None).await.status }
    };

    // A subscriber reads events and nothing else.
    let subscriber = session("role=subscriber").await;
    assert_eq!(
        opens(subscriber.clone(), "/api/v1/events").await,
        StatusCode::OK
    );
    assert_eq!(
        opens(subscriber, "/api/v1/jobs").await,
        StatusCode::FORBIDDEN
    );

    // A development key ends the one before it, and leaves the mailed link alone.
    let first = session("role=firm").await;
    assert!(first.starts_with("flf_"));
    let second = session("role=firm&firm=elektro-meier").await;
    assert_eq!(opens(first, "/api/v1/firm").await, StatusCode::UNAUTHORIZED);
    assert_eq!(opens(second.clone(), "/api/v1/firm").await, StatusCode::OK);
    assert_eq!(opens(mailed.clone(), "/api/v1/firm").await, StatusCode::OK);
    let made = ctx
        .with(
            &mailed,
            "POST",
            "/api/v1/firm/people/jonas-keller/link",
            Some(json!({})),
        )
        .await
        .json();
    let office = made["url"]
        .as_str()
        .unwrap()
        .rsplit('#')
        .next()
        .unwrap()
        .to_owned();
    let jonas = session("role=monteur").await;
    assert!(jonas.starts_with("flm_"));
    let again = session("role=monteur&person=jonas-keller").await;
    assert_eq!(
        opens(jonas, "/api/v1/einsatz").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        opens(again.clone(), "/api/v1/einsatz").await,
        StatusCode::OK
    );
    assert_eq!(
        opens(office.clone(), "/api/v1/einsatz").await,
        StatusCode::OK
    );
    // The office sees its own link, and a new one of its own ends no development key.
    let people = ctx
        .with(&second, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    assert_eq!(people["items"][0]["link"]["state"], "active");
    ctx.with(
        &mailed,
        "DELETE",
        "/api/v1/firm/people/jonas-keller/link",
        None,
    )
    .await;
    assert_eq!(
        opens(office, "/api/v1/einsatz").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        opens(again.clone(), "/api/v1/einsatz").await,
        StatusCode::OK
    );
    for unknown in ["role=firm&firm=niemand", "role=monteur&person=niemand"] {
        let path = format!("/api/v1/dev/session?{unknown}");
        let answer = ctx.request("GET", &path, &[], None).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{unknown}");
    }
    let stored: String = sqlx::query_scalar(
        "SELECT string_agg(key_digest, ' ') FROM (
             SELECT key_digest FROM firm_link UNION ALL SELECT key_digest FROM monteur_link) l",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert!(!stored.contains(&second[4..]) && !stored.contains(&again[4..]));

    // The sample photos, by the names of the list and no other.
    let photos = ctx
        .request("GET", "/api/v1/dev/sample-photos", &[], None)
        .await
        .json();
    let names: Vec<&str> = photos["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|photo| photo["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "alt-zaehler.jpg",
            "neu-zaehler.jpg",
            "neu-zaehler-unscharf.jpg",
            "neu-zaehler-dunkel.jpg",
            "tuer.jpg",
            "schrank.jpg"
        ]
    );
    assert_eq!(
        photos["items"][2],
        json!({ "name": "neu-zaehler-unscharf.jpg", "label": "Neuer Zähler, verwackelt",
                "for": "new", "blurred": true, "bytes": sample("fotos/neu-zaehler-unscharf.jpg").len() })
    );
    let photo = ctx
        .request("GET", "/api/v1/dev/sample-photos/tuer.jpg", &[], None)
        .await;
    assert_eq!(photo.headers["content-type"], "image/jpeg");
    assert_eq!(photo.bytes, sample("fotos/tuer.jpg"));
    for other in [
        "liste.csv",
        "..%2Fliste.csv",
        "..%2F..%2FCargo.toml",
        "tuer.png",
        "TUER.JPG",
    ] {
        let path = format!("/api/v1/dev/sample-photos/{other}");
        let answer = ctx.request("GET", &path, &[], None).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{other}");
    }

    // The sample scan: the job's serial as typed and as a label holds it.
    let job = ctx.street_jobs("Hauptstraße").await[0];
    let scan = ctx
        .request(
            "GET",
            &format!("/api/v1/dev/sample-scan?job={job}"),
            &[],
            None,
        )
        .await
        .json();
    let typed = scan["typed"].as_str().unwrap();
    assert!(typed.starts_with("1ESY"));
    assert_eq!(scan["label"], format!("{{V1\r\nAA{typed}\r\n}}"));
    assert_eq!(
        fieldlink::scan::serial_of(scan["label"].as_str().unwrap()),
        typed
    );

    // The reset: nothing of a visit, a photo, a link or a subscription is left.
    let monteur: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM monteur WHERE person = 'jonas-keller'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    ctx.assign(monteur, &[job], "2026-11-19").await;
    let visit = ctx.start(&again, job).await;
    let digest = ctx
        .stored_photo(&again, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let sink = format!("http://{}/api/v1/dev/sink", ctx.state.config.listen);
    let (id, _) = common::subscribe(&ctx, "Testempfänger", &sink, &[catalog::ALL_PATTERN]).await;
    ctx.post(&format!("/api/v1/subscriptions/{id}/ping"), json!({}))
        .await;
    assert!(ctx.state.blobs.get(&digest).is_some());
    let files = |dir: &std::path::Path| -> usize {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        entries
            .flatten()
            .map(|entry| std::fs::read_dir(entry.path()).map_or(1, Iterator::count))
            .sum()
    };
    assert_eq!(files(&ctx.state.config.blob_dir), 1);

    let reset = ctx.request("POST", "/api/v1/dev/reset", &[], None).await;
    assert_eq!(reset.status, StatusCode::NO_CONTENT, "{}", reset.text());
    assert_eq!(
        files(&ctx.state.config.blob_dir),
        0,
        "the blob directory is not empty"
    );
    assert!(ctx.state.blobs.get(&digest).is_none());
    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM visit) + (SELECT COUNT(*) FROM photo)
              + (SELECT COUNT(*) FROM result) + (SELECT COUNT(*) FROM job_flag)
              + (SELECT COUNT(*) FROM assignment) + (SELECT COUNT(*) FROM monteur)
              + (SELECT COUNT(*) FROM monteur_link) + (SELECT COUNT(*) FROM firm_link)
              + (SELECT COUNT(*) FROM subscription) + (SELECT COUNT(*) FROM delivery)
              + (SELECT COUNT(*) FROM delivery_attempt) + (SELECT COUNT(*) FROM job)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    let got = ctx
        .request("GET", "/api/v1/dev/sink", &[], None)
        .await
        .json();
    assert_eq!(got["items"], json!([]));
    assert_eq!(
        opens(again, "/api/v1/einsatz").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        opens(mailed, "/api/v1/firm").await,
        StatusCode::UNAUTHORIZED
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_receiver_of_development_mode_is_reached_on_an_ipv6_address() {
    let Some(ctx) = listening_on("[::1]:0").await else {
        return;
    };
    let listen = ctx.state.config.listen.to_string();
    assert!(listen.starts_with("[::1]:"), "{listen}");
    let sink = format!("http://{listen}/api/v1/dev/sink");
    let (id, _) = common::subscribe(&ctx, "Testempfänger", &sink, &[catalog::JOB_PATTERN]).await;
    let ping = ctx
        .post(&format!("/api/v1/subscriptions/{id}/ping"), json!({}))
        .await;
    assert_eq!(
        (&ping["delivered"], &ping["status"]),
        (&json!(true), &json!(204)),
        "{ping}"
    );
    // Another port of the same address is no receiver.
    let other =
        json!({ "name": "x", "url": "http://[::1]:9/in", "patterns": [catalog::JOB_PATTERN] });
    let (status, refused) = ctx.call("POST", "/api/v1/subscriptions", Some(other)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["code"], "address-refused");
    ctx.close().await;
}

#[tokio::test]
async fn development_mode_answers_only_under_its_own_host() {
    let Some(ctx) = ctx_with(Options {
        listen: Some("127.0.0.1:8099".to_owned()),
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let under = |host: &'static str, path: &'static str| {
        let ctx = &ctx;
        async move {
            let headers = [("host", host.to_owned())];
            ctx.request("GET", path, &headers, None).await
        }
    };
    // A page whose name was pointed at this machine is same-origin to the browser
    // and would read a token here: it is refused before anything else.
    for host in [
        "evil.example",
        "evil.example:8099",
        "127.0.0.1:9000",
        "localhost",
    ] {
        for path in ["/api/v1/dev/session", "/health/live", "/dev", "/api/v1/me"] {
            let answer = under(host, path).await;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{host} {path}");
            assert_eq!(answer.json()["code"], "forbidden");
            assert_eq!(
                answer.json()["detail"],
                "Die Entwicklungsumgebung antwortet nur unter ihrer eigenen Adresse."
            );
            assert!(!answer.text().contains("token"));
        }
    }
    // The listen address, the loopback names with its port, and the public address.
    for host in [
        "127.0.0.1:8099",
        "localhost:8099",
        "LOCALHOST:8099",
        "fieldlink.test",
    ] {
        let answer = under(host, "/api/v1/dev/session").await;
        assert_eq!(answer.status, StatusCode::OK, "{host}: {}", answer.text());
    }
    ctx.close().await;

    // Outside development mode every request needs a credential, and a proxy's
    // host name is the deployment's matter.
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let headers = [("host", "anything.example".to_owned())];
    let live = ctx.request("GET", "/health/live", &headers, None).await;
    assert_eq!(live.status, StatusCode::OK);
    ctx.close().await;
}
