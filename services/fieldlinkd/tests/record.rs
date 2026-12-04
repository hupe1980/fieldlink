//! The record of a job and its bundle: the three answers, what the firm sees, what a
//! bundle holds and leaves out, the export slots and the keys document.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::collections::BTreeMap;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, SYSTEM, bearer, ctx, ctx_with};
use fieldlink_core::bundle;
use fieldlink_core::keys::Keys;
use serde_json::json;
use uuid::Uuid;

async fn get(ctx: &common::Ctx, path: &str) -> common::Answer {
    ctx.request("GET", path, &[bearer(COORDINATOR)], None).await
}

/// PM-4712 submitted on 19.11.2026, accepted by lapse on 03.12. and sealed on 11.12.
async fn sealed_road(ctx: &common::Ctx) -> common::Road {
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    ctx.clock_to("2026-12-04T00:05:00+01:00").await;
    ctx.clock_to("2026-12-11T00:05:00+01:00").await;
    road
}

#[tokio::test]
async fn a_sealed_job_answers_yes_three_times_with_its_evidence() {
    let Some(ctx) = ctx().await else { return };
    let road = sealed_road(&ctx).await;
    let answer = get(&ctx, &format!("/api/v1/jobs/{}/record", road.job)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let record = answer.json();
    // The answer has the interface's shape.
    let typed: fieldlinkd::api::JobRecord = serde_json::from_value(record.clone()).unwrap();
    assert_eq!(typed.job.reference, "PM-4712");
    let answers = &record["answers"];
    assert_eq!(answers["allowed"]["state"], "yes");
    assert_eq!(
        answers["allowed"]["sentence"],
        "Ja: Elektro Meier GmbH und Jonas Keller durften am 19.11.2026 Zählerwechsel Strom ausführen."
    );
    assert_eq!(answers["done"]["state"], "yes");
    assert_eq!(
        answers["done"]["sentence"],
        "Ja: eingereicht am 19.11.2026, abgenommen am 03.12.2026 (Frist abgelaufen)."
    );
    assert_eq!(answers["owed"]["state"], "yes");
    assert_eq!(
        answers["owed"]["sentence"],
        "38,50 €, Abrechnung KW 49/2026, abgeschlossen am 11.12.2026, zahlbar bis 25.12.2026."
    );
    // The evidence of each.
    let visit = &record["allowed"]["visits"][0];
    assert_eq!(visit["eligibility"]["firm"]["eligible"], true);
    let kinds: Vec<&str> = visit["nachweise"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"installateurverzeichnis") && kinds.contains(&"elektrofachkraft"));
    assert!(
        visit["nachweise"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["rule"] == "DE-NAV-13-2")
    );
    let done = &record["done"];
    assert!(
        done["visits"][0]["captures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["photo"]["digest"].is_string())
    );
    assert_eq!(done["notices"].as_array().unwrap().len(), 1);
    assert_eq!(done["acceptance"]["how"]["code"], "lapsed");
    assert_eq!(done["results"].as_array().unwrap().len(), 1);
    let owed = &record["owed"];
    assert_eq!(owed["lines"][0]["state"], "sealed");
    assert!(
        owed["statement"]["digest"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(owed["statement"]["due_on"], "2026-12-25");
    assert_eq!(record["key"]["development"], true);
    ctx.close().await;
}

#[tokio::test]
async fn a_waiting_job_is_open_until_its_dates_and_a_job_never_submitted_has_no_record() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let none = get(&ctx, &format!("/api/v1/jobs/{}/record", road.job)).await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
    assert_eq!(
        none.json()["detail"],
        "Für diesen Auftrag gibt es noch keine Akte."
    );
    let unknown = get(&ctx, &format!("/api/v1/jobs/{}/record", Uuid::now_v7())).await;
    assert_eq!(
        unknown.json()["detail"],
        "Unter dieser Adresse gibt es nichts."
    );
    ctx.submit(&road.key, road.job).await;
    let record = get(&ctx, &format!("/api/v1/jobs/{}/record", road.job))
        .await
        .json();
    assert_eq!(record["answers"]["done"]["state"], "open");
    assert_eq!(record["answers"]["done"]["until"], "2026-12-03");
    assert_eq!(
        record["answers"]["done"]["sentence"],
        "Noch offen: eingereicht am 19.11.2026; ohne Einwand gilt er am 03.12.2026 als abgenommen."
    );
    assert_eq!(record["answers"]["owed"]["state"], "open");
    assert_eq!(
        record["answers"]["owed"]["sentence"],
        "Noch offen: 38,50 € nach Abnahme, voraussichtlich Abrechnung KW 49/2026, zahlbar bis 25.12.2026."
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_firm_sees_the_same_answers_without_marks_and_never_another_firm_s() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    sqlx::query(
        "INSERT INTO job_flag (id, job_id, kind, detail, created_at) VALUES ($1, $2, 'sample', '{}', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(road.job)
    .bind(ctx.state.clock.now())
    .execute(&ctx.pool)
    .await
    .unwrap();
    let firm = ctx.mailed_firm_key().await;
    let client = get(&ctx, &format!("/api/v1/jobs/{}/record", road.job))
        .await
        .json();
    let theirs = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/jobs/{}/record", road.job),
            None,
        )
        .await
        .json();
    assert_eq!(client["answers"], theirs["answers"]);
    assert!(!client["done"]["marks"].as_array().unwrap().is_empty());
    assert!(theirs["done"]["marks"].as_array().unwrap().is_empty());
    assert!(!theirs.to_string().contains("Stichprobe"));
    // Another firm's link: the answer for an unknown id.
    let stranger = ctx.firm_key("blitz-elektro").await;
    let foreign = ctx
        .with(
            &stranger,
            "GET",
            &format!("/api/v1/firm/jobs/{}/record", road.job),
            None,
        )
        .await;
    let unknown = ctx
        .with(
            &stranger,
            "GET",
            &format!("/api/v1/firm/jobs/{}/record", Uuid::now_v7()),
            None,
        )
        .await;
    assert_eq!(
        (foreign.status, foreign.json()),
        (unknown.status, unknown.json())
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_bundle_lists_every_entry_verifies_and_is_the_same_bytes_twice() {
    let Some(ctx) = ctx().await else { return };
    let road = sealed_road(&ctx).await;
    let blobs_before = std::fs::read_dir(&ctx.state.config.blob_dir)
        .unwrap()
        .count();
    let path = format!("/api/v1/jobs/{}/record/bundle", road.job);
    // Held still: the bundle names the instant it was made.
    ctx.state.clock.hold();
    let first = get(&ctx, &path).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!(first.headers["content-type"], "application/zip");
    assert_eq!(first.headers["cache-control"], "no-store");
    assert_eq!(
        first.headers["content-disposition"],
        "attachment; filename=\"akte-PM-4712-2026-12-11.zip\""
    );
    let second = get(&ctx, &path).await;
    ctx.state.clock.run();
    assert!(
        first.bytes == second.bytes,
        "two exports at one instant differ"
    );
    assert_eq!(
        std::fs::read_dir(&ctx.state.config.blob_dir)
            .unwrap()
            .count(),
        blobs_before
    );
    let verdict = bundle::verify(&first.bytes, &Keys::none());
    assert!(verdict.valid, "{}", verdict.to_json());
    assert_eq!(verdict.trust, Some("development"));
    let entries: BTreeMap<String, Vec<u8>> =
        bundle::unzip(&first.bytes).unwrap().into_iter().collect();
    let manifest: serde_json::Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    assert_eq!(manifest["development"], true);
    assert_eq!(
        manifest["key"]["kid"],
        fieldlink_core::keys::DEVELOPMENT_KID
    );
    let listed: Vec<&str> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    for name in entries
        .keys()
        .filter(|n| *n != "manifest.json" && *n != "signature.json")
    {
        assert!(listed.contains(&name.as_str()), "{name}");
    }
    assert!(entries.contains_key("record.html"));
    assert_eq!(
        entries.keys().filter(|n| n.starts_with("photos/")).count(),
        2
    );
    let page = String::from_utf8(entries["record.html"].clone()).unwrap();
    assert!(page.contains("script-src 'none'") && !page.contains("<script"));
    let keys = ctx
        .request("GET", "/.well-known/fieldlink-keys.json", &[], None)
        .await;
    assert_eq!(keys.status, StatusCode::OK);
    assert_eq!(keys.headers["cache-control"], "public, max-age=300");
    assert_eq!(keys.json()["keys"][0]["development"], true);
    assert_eq!(keys.json()["keys"][0]["valid_from"], "2026-01-01");
    let trusted = bundle::verify(&first.bytes, &Keys::parse(&keys.text()));
    assert_eq!(trusted.trust, Some("development"));
    ctx.close().await;
}

#[tokio::test]
async fn the_bundle_holds_no_customer_data_no_note_it_adds_and_the_result_documents_as_sent() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    // A distinctive customer and site of PM-4712.
    sqlx::query(
        "UPDATE job SET customer_name = 'Zacharias Quengelmeier', street = 'Xylophonweg',
                        document = jsonb_set(document, '{customer,name}', '\"Zacharias Quengelmeier\"')
         WHERE id = $1",
    )
    .bind(road.job)
    .execute(&ctx.owner)
    .await
    .unwrap();
    let visit = ctx.start(&road.key, road.job).await;
    let old = ctx
        .stored_photo(&road.key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let mut blurred = String::new();
    for shade in [110, 120, 130] {
        let answer = ctx
            .put_photo(&road.key, visit, "new-photo", common::blurred(shade))
            .await;
        blurred = answer.json()["digest"].as_str().unwrap().to_owned();
    }
    let mut body = common::submission("1ESY1160131375", &old, &blurred);
    body["captures"]["new-photo"]["kept"] =
        json!({ "reason": "other", "note": "Notiz-Wombat-Keller" });
    let path = format!("/api/v1/field/visits/{visit}/submit");
    assert_eq!(
        ctx.with(&road.key, "POST", &path, Some(body)).await.status,
        StatusCode::OK
    );
    let object = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "object", "defects": ["other"], "note": "Einwand-Okapi" })),
        )
        .await;
    assert_eq!(object.status, StatusCode::OK);
    // The rework is accepted; the firm objects to its line with a note, and the
    // coordinator answers.
    let today = ctx.state.today().iso();
    ctx.assign(road.monteur, &[road.job], &today).await;
    ctx.submit(&road.key, road.job).await;
    let accepted = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    let firm = ctx.mailed_firm_key().await;
    let week = "elektro-meier-2026-w47";
    let lines = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/statements/{week}/lines"),
            None,
        )
        .await
        .json();
    let key = lines["items"][0]["key"].as_str().unwrap().to_owned();
    let line_objection = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{week}/objections"),
            Some(json!({ "line_key": key, "reason": "price-wrong", "note": "Zeile-Tapir" })),
        )
        .await;
    assert_eq!(
        line_objection.status,
        StatusCode::CREATED,
        "{}",
        line_objection.text()
    );
    let objection = line_objection.json()["id"].as_str().unwrap().to_owned();
    let answered = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{week}/objections/{objection}/answer"),
            &[bearer(COORDINATOR)],
            Some(json!({ "text": "Antwort-Gnu" })),
        )
        .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text());
    let record = get(&ctx, &format!("/api/v1/jobs/{}/record", road.job))
        .await
        .text();
    let bundle = get(&ctx, &format!("/api/v1/jobs/{}/record/bundle", road.job)).await;
    assert_eq!(bundle.status, StatusCode::OK, "{}", bundle.text());
    let entries = bundle::unzip(&bundle.bytes).unwrap();
    for customer in ["Quengelmeier", "Xylophonweg", "Brinkmann"] {
        assert!(!record.contains(customer), "{customer}");
        for (name, data) in &entries {
            assert!(
                !String::from_utf8_lossy(data).contains(customer),
                "{customer} in {name}"
            );
        }
    }
    // What the bundle adds carries codes and labels only: no note of an objection,
    // of a line objection or of an answer, in any entry.
    assert!(record.contains("Einwand-Okapi"));
    for typed in ["Einwand-Okapi", "Zeile-Tapir", "Antwort-Gnu"] {
        for (name, data) in &entries {
            assert!(
                !String::from_utf8_lossy(data).contains(typed),
                "{typed} in {name}"
            );
        }
    }
    // A result document is the client's, byte for byte, with the Monteur's note on
    // the kept photo; no other entry carries that note.
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT document FROM result WHERE job_id = $1 ORDER BY created_at")
            .bind(road.job)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    let results: Vec<&Vec<u8>> = entries
        .iter()
        .filter(|(name, _)| name.starts_with("results/"))
        .map(|(_, data)| data)
        .collect();
    assert_eq!(results.len(), stored.len());
    for document in &stored {
        assert!(
            results
                .iter()
                .any(|data| data.as_slice() == document.as_bytes()),
            "a result document is not carried byte for byte"
        );
    }
    assert!(
        stored
            .iter()
            .any(|document| document.contains("Notiz-Wombat-Keller"))
    );
    for (name, data) in entries
        .iter()
        .filter(|(name, _)| !name.starts_with("results/"))
    {
        assert!(
            !String::from_utf8_lossy(data).contains("Notiz-Wombat-Keller"),
            "the kept photo's note in {name}"
        );
    }
    ctx.close().await;
}

#[tokio::test]
async fn exports_take_two_slots_per_credential_and_kind_and_never_block_the_desk() {
    let Some(ctx) = ctx().await else { return };
    let road = sealed_road(&ctx).await;
    let path = format!("/api/v1/jobs/{}/record/bundle", road.job);
    // The system holds both of its slots.
    let system_key_1 = format!(
        "credential:{}",
        &fieldlink_service::auth::hex(&fieldlink_service::auth::digest(SYSTEM))[..16]
    );
    {
        let mut running = ctx.state.exports.lock().unwrap();
        running.insert(system_key_1, 2);
        running.insert("kind:system".to_owned(), 2);
    }
    let refused = ctx.request("GET", &path, &[bearer(SYSTEM)], None).await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.headers["retry-after"], "5");
    assert_eq!(
        refused.json()["detail"],
        "Gerade werden schon Akten erstellt. Bitte gleich noch einmal."
    );
    let desk = get(&ctx, &path).await;
    assert_eq!(desk.status, StatusCode::OK);
    // Three at once of each kind: the first two are held inside their slots, so the
    // third meets them running and is refused; then the two finish.
    ctx.state.exports.lock().unwrap().clear();
    for token in [COORDINATOR, SYSTEM] {
        let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
        *ctx.state.export_gate.lock().unwrap() = Some(gate.clone());
        let headers = [bearer(token)];
        let kind = if token == SYSTEM {
            "kind:system"
        } else {
            "kind:coordinator"
        };
        let third = async {
            loop {
                let running = ctx.state.exports.lock().unwrap().get(kind).copied();
                if running == Some(2) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            let answer = ctx.request("GET", &path, &headers, None).await;
            gate.add_permits(2);
            answer
        };
        let (first, second, third) = tokio::join!(
            ctx.request("GET", &path, &headers, None),
            ctx.request("GET", &path, &headers, None),
            third,
        );
        assert_eq!(first.status, StatusCode::OK, "{token}");
        assert_eq!(second.status, StatusCode::OK, "{token}");
        assert_eq!(third.status, StatusCode::SERVICE_UNAVAILABLE, "{token}");
        assert_eq!(third.headers["retry-after"], "5");
        *ctx.state.export_gate.lock().unwrap() = None;
        assert_eq!(
            ctx.state.exports.lock().unwrap().get(kind).copied(),
            Some(0)
        );
    }
    ctx.close().await;
}

#[tokio::test]
async fn a_bundle_above_64_mb_is_refused_with_its_sentence() {
    let Some(ctx) = ctx().await else { return };
    let road = sealed_road(&ctx).await;
    // A job whose failed visits' photos come to 69 MB: the sizes alone decide, before
    // a byte is read.
    let job = ctx.job_of("PM-4713").await;
    let now = ctx.state.clock.now();
    for attempt in 1..=23_i16 {
        let digest = format!("sha256:{:064x}", 0xab00 + i64::from(attempt));
        let visit = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link,
                                ended_link, state, started_at, ended_at, catalog_version, outcome,
                                party, outcome_photo, end_digest, eligibility)
             SELECT $1, $2, $3, monteur_id, firm, person, started_link, started_link, 'failed',
                    $4, $4, catalog_version, 'nobody-home', 'nobody', $5, 'sha256:00', eligibility
             FROM visit WHERE job_id = $6 LIMIT 1",
        )
        .bind(visit)
        .bind(job)
        .bind(attempt)
        .bind(now)
        .bind(&digest)
        .bind(road.job)
        .execute(&ctx.owner)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO photo (id, visit_id, capture, digest, bytes, width, height, sharpness,
                                brightness, threshold, upload, created_at)
             VALUES ($1, $2, 'outcome', $3, 3000000, 1600, 1200, 400, 120, 100, 1, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(visit)
        .bind(&digest)
        .bind(now)
        .execute(&ctx.owner)
        .await
        .unwrap();
    }
    let refused = get(&ctx, &format!("/api/v1/jobs/{job}/record/bundle")).await;
    assert_eq!(
        refused.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        refused.text()
    );
    assert_eq!(refused.json()["code"], "limit");
    assert_eq!(
        refused.json()["detail"],
        fieldlink_core::explain::bundle_too_large()
    );
    // The slot is free again.
    assert_eq!(
        ctx.state
            .exports
            .lock()
            .unwrap()
            .get("kind:coordinator")
            .copied(),
        Some(0)
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_production_bundle_is_signed_by_the_deployment_s_key_and_says_so() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let keys = ctx
        .request("GET", "/.well-known/fieldlink-keys.json", &[], None)
        .await;
    let document = keys.json();
    assert_eq!(document["keys"][0]["development"], false);
    assert_eq!(document["keys"][0]["kid"], ctx.state.signer.kid());
    let seed = std::fs::read_to_string(ctx.state.config.signing_key_file.clone().unwrap()).unwrap();
    let seed = seed.trim().to_owned();
    // The road to a sealed statement and a bundle under the deployment's key: the real
    // clock stands still here, so the job's acceptance lies in a week that has ended.
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    for sql in [
        "INSERT INTO acceptance (job_id, notice_id, accepted_on, how, reserved, actor,
                                 credential, recorded_at)
         SELECT job_id, id, '2026-11-02', 'person', '{}', 'coordinator', 'test', created_at
         FROM notice WHERE job_id = $1",
        "UPDATE job SET state = 'accepted' WHERE id = $1",
    ] {
        sqlx::query(sql)
            .bind(road.job)
            .execute(&ctx.owner)
            .await
            .unwrap();
    }
    assert_eq!(fieldlinkd::statements::seal(&ctx.state).await.unwrap(), 1);
    let mut answers = vec![keys.text()];
    for path in [
        format!("/api/v1/jobs/{}", road.job),
        format!("/api/v1/jobs/{}/record", road.job),
        "/api/v1/statements".to_owned(),
        "/api/v1/statements/elektro-meier-2026-w45".to_owned(),
        "/api/v1/statements/elektro-meier-2026-w45/lines".to_owned(),
        "/api/v1/statements/elektro-meier-2026-w45/csv".to_owned(),
        "/api/v1/events?limit=500".to_owned(),
    ] {
        let answer = get(&ctx, &path).await;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text());
        answers.push(answer.text());
    }
    let bundle = get(&ctx, &format!("/api/v1/jobs/{}/record/bundle", road.job)).await;
    assert_eq!(bundle.status, StatusCode::OK, "{}", bundle.text());
    let verdict = bundle::verify(&bundle.bytes, &Keys::parse(&keys.text()));
    assert_eq!(verdict.trust, Some("trusted"), "{}", verdict.to_json());
    for (_, data) in bundle::unzip(&bundle.bytes).unwrap() {
        answers.push(String::from_utf8_lossy(&data).into_owned());
    }
    let documents: Vec<String> = sqlx::query_scalar("SELECT document FROM statement")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(documents.len(), 1);
    answers.extend(documents);
    let events: Vec<String> = sqlx::query_scalar("SELECT data::text FROM event")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    answers.extend(events);
    let bytes: [u8; 32] = fieldlink_core::keys::parse_hex(&seed).unwrap();
    let secrets = {
        use base64::Engine as _;
        let engines = [
            &base64::engine::general_purpose::STANDARD,
            &base64::engine::general_purpose::STANDARD_NO_PAD,
            &base64::engine::general_purpose::URL_SAFE,
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        ];
        let mut all = vec![seed.clone(), seed.to_uppercase()];
        all.extend(engines.iter().map(|engine| engine.encode(bytes)));
        all
    };
    for text in &answers {
        for secret in &secrets {
            assert!(
                !text.contains(secret.as_str()),
                "the seed in {}",
                &text[..text.len().min(80)]
            );
        }
    }
    ctx.close().await;
}
