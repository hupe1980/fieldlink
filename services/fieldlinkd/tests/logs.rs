//! What the service logs and what its refusals say: ids, codes and counts.
//!
//! Alone in its file: the log is captured through the thread's subscriber, and no
//! other test may register the log's call sites first.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{
    COORDINATOR, Options, Receiver, SYSTEM, bearer, capture_logs, ctx_with, document, sample,
};
use fieldlink_service::events::catalog;
use serde_json::json;
use sqlx::Executor;

#[tokio::test]
async fn logs_and_error_bodies_carry_no_name_address_serial_key_or_token() {
    let receiver = Receiver::start().await;
    receiver.always(500);
    let options = Options {
        allow_hosts: vec![receiver.host()],
        ..Options::default()
    };
    let blob_dir = options.blob_dir.clone();
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    let logs = capture_logs();
    let mut bodies = String::new();
    let (paket, key) = ctx.called_off_sample().await;
    // Refusals of several kinds, with personal values in the requests.
    let mut bad = document("PM-X");
    bad["site"]["postcode"] = json!("4814");
    bad["customer"]["name"] = json!("Zebulon Quastenflosser");
    let refusals = [
        ctx.request(
            "GET",
            "/api/v1/jobs?q=Kleine-Bley&limit=9999",
            &[bearer(COORDINATOR)],
            None,
        )
        .await,
        ctx.request(
            "GET",
            "/api/v1/jobs?q=Hauptstra%C3%9Fe",
            &[bearer("wrong-token-0123456789abcdefghijklmnop")],
            None,
        )
        .await,
        ctx.request("GET", &format!("/api/v1/me?token={COORDINATOR}"), &[], None)
            .await,
        ctx.request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &[("origin", "https://evil.example".to_owned())],
            Some(json!({})),
        )
        .await,
        ctx.request(
            "GET",
            &format!(
                "/api/v1/offers/{}",
                key.replace(|c: char| c.is_ascii_digit(), "x")
            ),
            &[],
            None,
        )
        .await,
        ctx.request(
            "POST",
            &format!("/api/v1/pakete/{paket}/call-off"),
            &[bearer(COORDINATOR)],
            Some(json!({})),
        )
        .await,
        ctx.request(
            "POST",
            "/api/v1/jobs",
            &[bearer(SYSTEM)],
            Some(json!({ "documents": [bad, { "reference": 7 }] })),
        )
        .await,
    ];
    for refusal in &refusals[..6] {
        assert!(refusal.status.is_client_error(), "{}", refusal.text());
        bodies.push_str(&refusal.text());
    }
    ctx.get("/api/v1/jobs?q=1ESY1160202646").await;
    ctx.get(&format!("/api/v1/offers/{key}")).await;
    let origin = [("origin", common::PUBLIC_URL.to_owned())];
    let taken = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin,
            Some(json!({})),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK);

    // A visit: a refused upload, a refused submission with a reading and a serial
    // of its own, an accepted one, an outcome with a note, and keys that open nothing.
    let firm = ctx.mailed_firm_key().await;
    let (monteur, monteur_id, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let street = ctx.street_jobs("Hauptstraße").await;
    let job: uuid::Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4712'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let other = *street.iter().find(|id| **id != job).unwrap();
    let today = ctx.state.today().iso();
    ctx.assign(monteur_id, &[job, other], &today).await;
    let visit = ctx.start(&monteur, job).await;
    let png = [
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..],
        &[0; 64],
    ]
    .concat();
    let refused_upload = ctx.put_photo(&monteur, visit, "old-photo", png).await;
    let old = ctx
        .stored_photo(&monteur, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let new = ctx
        .stored_photo(&monteur, visit, "new-photo", "neu-zaehler.jpg")
        .await;
    let mut wrong = common::submission("1ZZZ9990000771", &old, &new);
    wrong["captures"]["old-reading"]["values"]["1.8.1"] = json!("98765.432x");
    let submit = format!("/api/v1/einsatz/visits/{visit}/submit");
    let refused_submission = ctx.with(&monteur, "POST", &submit, Some(wrong)).await;
    assert_eq!(refused_submission.json()["code"], "not-complete");
    let mut right = common::submission("1ESY1160131375", &old, &new);
    right["captures"]["old-reading"]["values"]["1.8.1"] = json!("98765.432");
    let done = ctx.with(&monteur, "POST", &submit, Some(right)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    let second = ctx.start(&monteur, other).await;
    let ended = json!({ "outcome": "aborted", "reason": "other",
                        "note": "Kellerschlüssel beim Nachbarn Zacharias", "photo": null });
    let outcome = format!("/api/v1/einsatz/visits/{second}/outcome");
    let ended = ctx.with(&monteur, "POST", &outcome, Some(ended)).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
    let no_note = json!({ "outcome": "aborted", "reason": "other", "note": null, "photo": null });
    let third = ctx.start(&monteur, other).await;
    let outcome = format!("/api/v1/einsatz/visits/{third}/outcome");
    let refused_outcome = ctx.with(&monteur, "POST", &outcome, Some(no_note)).await;
    // The key's last character changed: never the key itself.
    let last = if firm.as_bytes()[46] == b'A' {
        'B'
    } else {
        'A'
    };
    let changed = format!("{}{last}", &firm[..46]);
    let invalid = [
        ctx.with(&changed, "GET", "/api/v1/firm", None).await,
        ctx.request("GET", &format!("/api/v1/firm?key={firm}"), &[], None)
            .await,
        ctx.request(
            "GET",
            &format!("/api/v1/einsatz?token={monteur}"),
            &[],
            None,
        )
        .await,
        ctx.request(
            "GET",
            &format!("/api/v1/firm/{firm}"),
            &[bearer(&firm)],
            None,
        )
        .await,
        ctx.with(&monteur, "GET", "/api/v1/firm", None).await,
    ];

    // A delivery that fails, to an address with a token in its query.
    let url = receiver.url("/hook?token=GEHEIM-ZQ-4711&kunde=Quittenbaum");
    let (subscription, secret) =
        common::subscribe(&ctx, "Abrechnung", &url, &[catalog::ALL_PATTERN]).await;
    let path = format!("/api/v1/subscriptions/{subscription}");
    let test_event = ctx.post(&format!("{path}/ping"), json!({})).await;
    assert_eq!(test_event["delivered"], false);
    ctx.post(
        &format!("/api/v1/jobs/{}/cancel", street.last().unwrap()),
        json!({ "reason": "doppelt" }),
    )
    .await;
    fieldlinkd::delivery::run(&ctx.state).await;
    assert!(receiver.got().len() >= 2, "nothing was sent");
    let log = ctx.get(&format!("{path}/deliveries")).await;
    let first = log["items"][0]["id"].as_str().unwrap();
    let detail = ctx.get(&format!("{path}/deliveries/{first}")).await;
    assert_eq!(detail["tries"][0]["status"], 500);
    let delivery_log = format!("{log} {detail} {test_event}");
    for refusal in [&refused_upload, &refused_submission, &refused_outcome] {
        assert!(refusal.status.is_client_error(), "{}", refusal.text());
        bodies.push_str(&refusal.text());
    }
    for refusal in &invalid {
        assert!(refusal.status.is_client_error(), "{}", refusal.text());
        bodies.push_str(&refusal.text());
    }
    bodies.push_str(&delivery_log);

    // The Akte's road: a refused objection, an objection, the rework accepted, a line
    // objection and its answer, a refused statement computation and a failed export.
    let decide = format!("/api/v1/jobs/{job}/acceptance");
    let refused_objection = ctx
        .request(
            "POST",
            &decide,
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "object", "defects": ["nope"],
                         "note": "Mangelnotiz Xanthippe" })),
        )
        .await;
    assert_eq!(refused_objection.status, StatusCode::UNPROCESSABLE_ENTITY);
    bodies.push_str(&refused_objection.text());
    let objected = ctx
        .request(
            "POST",
            &decide,
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "object", "defects": ["other"],
                         "note": "Kratzer am Gehäuse Ypsilanti" })),
        )
        .await;
    assert_eq!(objected.status, StatusCode::OK, "{}", objected.text());
    // A return lifts the assignment: the rework is assigned again.
    ctx.assign(monteur_id, &[job], &today).await;
    ctx.submit(&monteur, job).await;
    let accepted = ctx
        .request(
            "POST",
            &decide,
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    let week = "elektro-meier-2026-w47";
    let line_objection = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{week}/objections"),
            Some(json!({ "line_key": null, "reason": "missing-line",
                         "note": "Fehlposten Wolkenkuckucksheim" })),
        )
        .await;
    assert_eq!(
        line_objection.status,
        StatusCode::CREATED,
        "{}",
        line_objection.text()
    );
    let objection_id = line_objection.json()["id"].as_str().unwrap().to_owned();
    let answered = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{week}/objections/{objection_id}/answer"),
            &[bearer(COORDINATOR)],
            Some(json!({ "text": "Antwort Quarkspeise" })),
        )
        .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text());
    let digests: Vec<String> = sqlx::query_scalar(
        "SELECT p.digest FROM photo p JOIN visit v ON v.id = p.visit_id WHERE v.job_id = $1",
    )
    .bind(job)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    for digest in &digests {
        let hex = digest.trim_start_matches("sha256:");
        let _ = std::fs::remove_file(blob_dir.join(&hex[..2]).join(hex));
    }
    let export = ctx
        .request(
            "GET",
            &format!("/api/v1/jobs/{job}/akte/bundle"),
            &[bearer(COORDINATOR)],
            None,
        )
        .await;
    assert_eq!(export.status, StatusCode::INTERNAL_SERVER_ERROR);
    bodies.push_str(&export.text());
    ctx.operator(
        "UPDATE framework_version SET terms = jsonb_set(terms, '{prices,zaehlerwechsel}', \
             (terms -> 'prices' -> 'zaehlerwechsel') - 'done')",
    )
    .await;
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let refused: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM statement")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(refused, 0);
    let akte_text = ctx
        .get(&format!("/api/v1/jobs/{job}/akte"))
        .await
        .to_string();
    assert!(
        akte_text.contains("Ypsilanti"),
        "the Akte names the objection's note"
    );

    // A failure inside the database is logged by its kind, not by its message.
    ctx.owner
        .execute("ALTER TABLE mail ADD CONSTRAINT stop CHECK (false) NOT VALID")
        .await
        .unwrap();
    let import = ctx
        .post("/api/v1/jobs", json!({ "documents": [document("PM-NEW")] }))
        .await;
    let other = import["pakete"][0]["id"].as_str().unwrap();
    let failed = ctx
        .request(
            "POST",
            &format!("/api/v1/pakete/{other}/call-off"),
            &[bearer(COORDINATOR)],
            Some(json!({})),
        )
        .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    bodies.push_str(&failed.text());

    let text = logs.text();
    assert!(
        text.contains("/api/v1/offers/{key}") && text.contains("spreadsheet committed"),
        "{text}"
    );
    assert!(
        text.contains("database error") && text.contains("23514"),
        "{text}"
    );
    for told in [
        "visit submitted",
        "photo stored",
        "delivery tried",
        "visit ended with an outcome",
    ] {
        assert!(text.contains(told), "the log lacks {told:?}");
    }
    let csv = encoding_free(&sample("liste.csv"));
    let mut secrets: Vec<String> = vec![
        key.clone(),
        COORDINATOR.to_owned(),
        SYSTEM.to_owned(),
        "wrong-token".to_owned(),
        "Quastenflosser".to_owned(),
        "evil.example".to_owned(),
        "q=".to_owned(),
        firm[4..].to_owned(),
        monteur[4..].to_owned(),
        secret[6..].to_owned(),
        "whsec_".to_owned(),
        "GEHEIM-ZQ-4711".to_owned(),
        "Quittenbaum".to_owned(),
        "token=".to_owned(),
        "key=".to_owned(),
        "/hook".to_owned(),
        "98765.432".to_owned(),
        "1ZZZ9990000771".to_owned(),
        "1ESY1160777001".to_owned(),
        "Zacharias".to_owned(),
        "jonas".to_owned(),
        "Jonas".to_owned(),
        "Xanthippe".to_owned(),
        "Ypsilanti".to_owned(),
        "Wolkenkuckucksheim".to_owned(),
        "Quarkspeise".to_owned(),
    ];
    // The development seed and sample key in hex and in base64.
    {
        use base64::Engine as _;
        use sha2::Digest as _;
        let seed = fieldlink_core::keys::development_seed();
        let sample_key: [u8; 32] = sha2::Sha256::digest(b"fieldlink-development-sample-1").into();
        for bytes in [seed, sample_key] {
            secrets.push(fieldlink_core::keys::hex(&bytes));
            secrets.push(base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes));
            secrets.push(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes));
        }
    }
    // Every name, street and serial of the sample list.
    for line in csv.lines().skip(1) {
        let cells: Vec<&str> = line.split(';').collect();
        secrets.extend(
            [cells[1], cells[5], cells[6]]
                .iter()
                .map(|cell| (*cell).to_owned()),
        );
    }
    for secret in &secrets {
        assert!(!text.contains(secret.as_str()), "the log holds {secret:?}");
        assert!(
            !bodies.contains(secret.as_str()),
            "an error body holds {secret:?}"
        );
    }
    ctx.close().await;
}

/// The sample list as text; it is Windows-1252 and its names are in the Latin-1 range.
fn encoding_free(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}
