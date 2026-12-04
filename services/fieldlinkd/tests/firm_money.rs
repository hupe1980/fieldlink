//! What the firm sees of money: a line from the moment of submission, its statements,
//! its objections and their limit, and nothing of another firm or of a mark.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::path::PathBuf;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, bearer, ctx, ctx_with};
use serde_json::{Value, json};
use uuid::Uuid;

fn customer_failure() -> Value {
    json!({ "outcome": "no-access", "reason": "room-locked", "note": null, "photo": "sample" })
}

fn nobody_failure() -> Value {
    json!({ "outcome": "nobody-home", "reason": null, "note": null, "photo": null })
}

#[tokio::test]
async fn the_firm_sees_its_line_and_its_statement_from_the_moment_of_submission() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let firm = ctx.mailed_firm_key().await;
    let job = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    let line = &job["line"];
    assert_eq!(line["amount"]["text"], "38,50 €");
    assert_eq!(line["state"], "expected");
    assert_eq!(line["accept_by"], "2026-12-03");
    assert_eq!(line["week"]["label"], "KW 49/2026");
    assert_eq!(line["seal_on"], "2026-12-11");
    assert_eq!(line["due_on"], "2026-12-25");
    assert_eq!(
        line["sentence"],
        "38,50 € · Abnahme bis 03.12.2026 · Abrechnung KW 49/2026 · zahlbar bis 25.12.2026."
    );
    assert_eq!(job["notice"]["accept_by"], "2026-12-03");

    // Two failed visits before a submission: the customer's is paid, nobody's not.
    let other = ctx.job_of("PM-4711").await;
    ctx.fail(&road.key, other, customer_failure()).await;
    ctx.fail(&road.key, other, nobody_failure()).await;
    let job = ctx
        .with(&firm, "GET", &format!("/api/v1/firm/jobs/{other}"), None)
        .await
        .json();
    let lines = job["money"]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["state"], "owed");
    assert_eq!(
        lines[0]["sentence"],
        "12,00 € Fehlfahrt · Besuch 1 am 19.11.2026 gescheitert, verantwortlich: Kunde."
    );
    assert_eq!(lines[1]["state"], "not-paid");
    assert_eq!(lines[1]["amount"]["cents"], 0);
    assert_eq!(
        lines[1]["sentence"],
        "Nicht vergütet: Besuch 2 am 19.11.2026 gescheitert, verantwortlich: niemand."
    );

    // The open statement lists both lines with its total, its date and each trace.
    let accept = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accept.status, StatusCode::OK);
    let list = ctx
        .with(&firm, "GET", "/api/v1/firm/statements", None)
        .await
        .json();
    let id = list["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(id, "elektro-meier-2026-w47");
    let statement = ctx
        .with(&firm, "GET", &format!("/api/v1/firm/statements/{id}"), None)
        .await
        .json();
    assert_eq!(statement["state_label"], "vorläufig");
    assert_eq!(statement["total"]["text"], "50,50 €");
    assert_eq!(
        statement["sentence"],
        "Vorläufig: 2 Posten, 50,50 €. Wird am 27.11.2026 abgeschlossen."
    );
    let lines = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/statements/{id}/lines"),
            None,
        )
        .await
        .json();
    for line in lines["items"].as_array().unwrap() {
        let why = line["why"].as_str().unwrap();
        assert!(
            why.contains("Zählerwechsel Strom, Posten")
                && why.contains("nach Rahmenvertrag sha256:"),
            "{why}"
        );
        assert!(
            line["catalog_version"]
                .as_str()
                .unwrap()
                .starts_with("sha256:")
        );
    }
    // An objection to a line is kept, Eingang has its row, the line says when.
    let key = lines["items"][0]["key"].as_str().unwrap().to_owned();
    let objection = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(json!({ "line_key": key, "reason": "party-wrong", "note": null })),
        )
        .await;
    assert_eq!(
        objection.status,
        StatusCode::CREATED,
        "{}",
        objection.text()
    );
    assert_eq!(
        objection.json()["reason"]["label"],
        "Verantwortung falsch zugeordnet"
    );
    let lines = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/statements/{id}/lines"),
            None,
        )
        .await
        .json();
    assert_eq!(lines["items"][0]["objected_on"], "2026-11-19");
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "line-objected")
        .cloned()
        .unwrap();
    assert_eq!(
        row["title"],
        "Widerspruch von Elektro Meier GmbH · KW 47/2026"
    );
    assert_eq!(row["reason"], "Verantwortung falsch zugeordnet.");
    assert_eq!(row["statement_id"], id);
    // A missing line: a flag without a job.
    let missing = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(json!({ "line_key": null, "reason": "missing-line", "note": "PM-4790 fehlt" })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::CREATED);
    let jobless: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_flag WHERE kind = 'line-objected' AND job_id IS NULL",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(jobless, 1);
    // Sealed, then paid: the firm's statement says so.
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let paid = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{id}/paid"),
            &[bearer(COORDINATOR)],
            Some(json!({ "paid_on": "2026-11-27" })),
        )
        .await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.text());
    let statement = ctx
        .with(&firm, "GET", &format!("/api/v1/firm/statements/{id}"), None)
        .await
        .json();
    assert_eq!(statement["paid_on"], "2026-11-27");
    assert_eq!(statement["state_label"], "bezahlt");
    // After sealing an objection is still kept and makes a row.
    let late = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(json!({ "line_key": key, "reason": "other", "note": "Nach dem Abschluss" })),
        )
        .await;
    assert_eq!(late.status, StatusCode::CREATED);
    assert_eq!(statement["objections"].as_array().unwrap().len(), 2);
    ctx.close().await;
}

#[tokio::test]
async fn twenty_objections_per_firm_and_statement_and_one_of_two_at_the_limit() {
    let Some(ctx) = ctx_with(Options {
        data_dir: two_firms(),
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let firm = ctx.mailed_firm_key().await;
    let other = ctx.job_of("PM-4711").await;
    ctx.fail(&road.key, other, customer_failure()).await;
    let id = "elektro-meier-2026-w47";
    let lines = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/statements/{id}/lines"),
            None,
        )
        .await
        .json();
    let key = lines["items"][0]["key"].as_str().unwrap().to_owned();
    let send = |note: String| {
        let firm = firm.clone();
        let key = key.clone();
        let ctx = &ctx;
        async move {
            ctx.with(
                &firm,
                "POST",
                &format!("/api/v1/firm/statements/{id}/objections"),
                Some(json!({ "line_key": key, "reason": "other", "note": note })),
            )
            .await
        }
    };
    for n in 0..19 {
        assert_eq!(send(format!("Nr. {n}")).await.status, StatusCode::CREATED);
    }
    let (a, b) = tokio::join!(send("Nr. 19".to_owned()), send("Nr. 20".to_owned()));
    let created = [a.status, b.status]
        .iter()
        .filter(|s| **s == StatusCode::CREATED)
        .count();
    assert_eq!(created, 1);
    let refused = if a.status == StatusCode::CREATED {
        b
    } else {
        a
    };
    assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        refused.json()["detail"],
        "Zu dieser Abrechnung habt ihr schon 20 Widersprüche geschickt."
    );
    // Another firm, on its own statement of the same week, is not locked out.
    let theirs: Uuid = sqlx::query_scalar(
        "UPDATE job SET state = 'placed' WHERE firm = 'blitz-elektro' RETURNING id",
    )
    .fetch_one(&ctx.owner)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE package SET state = 'taken' WHERE id = (SELECT package_id FROM job WHERE id = $1)",
    )
    .bind(theirs)
    .execute(&ctx.owner)
    .await
    .unwrap();
    let (blitz_monteur_key, blitz_monteur, _) =
        ctx.monteur_key("blitz-elektro", "jonas-keller").await;
    let today = ctx.state.today().iso();
    ctx.assign(blitz_monteur, &[theirs], &today).await;
    ctx.fail(&blitz_monteur_key, theirs, customer_failure())
        .await;
    let blitz = ctx.firm_key("blitz-elektro").await;
    let blitz_week = "blitz-elektro-2026-w47";
    let blitz_lines = ctx
        .with(
            &blitz,
            "GET",
            &format!("/api/v1/firm/statements/{blitz_week}/lines"),
            None,
        )
        .await
        .json();
    let blitz_key = blitz_lines["items"][0]["key"].as_str().unwrap().to_owned();
    let other_firm = ctx
        .with(
            &blitz,
            "POST",
            &format!("/api/v1/firm/statements/{blitz_week}/objections"),
            Some(json!({ "line_key": blitz_key, "reason": "price-wrong", "note": null })),
        )
        .await;
    assert_eq!(
        other_firm.status,
        StatusCode::CREATED,
        "{}",
        other_firm.text()
    );
    // The first firm's 21st on this statement stays refused.
    assert_eq!(
        send("Nr. 21".to_owned()).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    // Another statement of the same firm is not locked out.
    ctx.clock_to("2026-11-23T09:00:00+01:00").await;
    let next = ctx.job_of("PM-4713").await;
    let today = ctx.state.today().iso();
    ctx.assign(road.monteur, &[next], &today).await;
    ctx.fail(&road.key, next, customer_failure()).await;
    let lines = ctx
        .with(
            &firm,
            "GET",
            "/api/v1/firm/statements/elektro-meier-2026-w48/lines",
            None,
        )
        .await
        .json();
    let key = lines["items"][0]["key"].as_str().unwrap();
    let elsewhere = ctx
        .with(
            &firm,
            "POST",
            "/api/v1/firm/statements/elektro-meier-2026-w48/objections",
            Some(json!({ "line_key": key, "reason": "price-wrong", "note": null })),
        )
        .await;
    assert_eq!(
        elsewhere.status,
        StatusCode::CREATED,
        "{}",
        elsewhere.text()
    );
    ctx.close().await;
}

/// The sample's data directory with a second firm whose lot is the sample's
/// uncovered postcode 48231.
fn two_firms() -> PathBuf {
    let dir = common::data_dir_with("firms/elektro-meier.toml", str::to_owned);
    let firm = std::fs::read_to_string(dir.join("firms/elektro-meier.toml"))
        .unwrap()
        .replace("Elektro Meier GmbH", "Blitz Elektro KG");
    std::fs::write(dir.join("firms/blitz-elektro.toml"), firm).unwrap();
    let framework = std::fs::read_to_string(dir.join("frameworks/elektro-meier.toml"))
        .unwrap()
        .replace("auftrag@elektro-meier.example", "auftrag@blitz.example")
        .replace("\"48143-48149\", \"48151\"", "\"48231\"")
        .replace("innenstadt", "warendorf");
    std::fs::write(dir.join("frameworks/blitz-elektro.toml"), framework).unwrap();
    dir
}

#[tokio::test]
async fn another_firm_s_money_answers_as_unknown_and_changes_nothing() {
    let Some(ctx) = ctx_with(Options {
        data_dir: two_firms(),
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let accept = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accept.status, StatusCode::OK);
    let first = ctx.mailed_firm_key().await;
    let second = ctx.firm_key("blitz-elektro").await;
    // The second firm's own job, placed with it.
    let theirs: Uuid = sqlx::query_scalar(
        "UPDATE job SET state = 'placed' WHERE firm = 'blitz-elektro' RETURNING id",
    )
    .fetch_one(&ctx.owner)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE package SET state = 'taken' WHERE id = (SELECT package_id FROM job WHERE id = $1)",
    )
    .bind(theirs)
    .execute(&ctx.owner)
    .await
    .unwrap();
    let own_job = ctx
        .with(&second, "GET", &format!("/api/v1/firm/jobs/{theirs}"), None)
        .await;
    assert_eq!(own_job.status, StatusCode::OK, "{}", own_job.text());
    let list_before = ctx
        .with(&second, "GET", "/api/v1/firm/statements", None)
        .await;
    assert_eq!(list_before.status, StatusCode::OK);
    let id = "elektro-meier-2026-w47";
    let key = format!("job:{}:accepted", road.job);
    let unknown_job = Uuid::now_v7();
    let pairs = [
        (
            format!("/api/v1/firm/statements/{id}"),
            "/api/v1/firm/statements/elektro-meier-2030-w01".to_owned(),
        ),
        (
            format!("/api/v1/firm/statements/{id}/lines"),
            "/api/v1/firm/statements/elektro-meier-2030-w01/lines".to_owned(),
        ),
        (
            format!("/api/v1/firm/jobs/{}/record", road.job),
            format!("/api/v1/firm/jobs/{unknown_job}/record"),
        ),
        (
            format!("/api/v1/firm/jobs/{}", road.job),
            format!("/api/v1/firm/jobs/{unknown_job}"),
        ),
    ];
    for (theirs, nothing) in pairs {
        let a = ctx.with(&second, "GET", &theirs, None).await;
        let b = ctx.with(&second, "GET", &nothing, None).await;
        assert_eq!((a.status, a.json()), (b.status, b.json()), "{theirs}");
        assert_eq!(a.status, StatusCode::NOT_FOUND);
    }
    let body = json!({ "line_key": key, "reason": "price-wrong", "note": null });
    let a = ctx
        .with(
            &second,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(body.clone()),
        )
        .await;
    let b = ctx
        .with(
            &second,
            "POST",
            "/api/v1/firm/statements/elektro-meier-2030-w01/objections",
            Some(body.clone()),
        )
        .await;
    assert_eq!((a.status, a.json()), (b.status, b.json()));
    let objections: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM line_objection")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(objections, 0);
    // The first firm's own: and its objection, while the other firm's is not counted.
    let own = ctx
        .with(
            &first,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(body),
        )
        .await;
    assert_eq!(own.status, StatusCode::CREATED);
    // Sealed, the first firm's statement is still nothing to the second.
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let sealed = ctx
        .with(
            &first,
            "GET",
            &format!("/api/v1/firm/statements/{id}"),
            None,
        )
        .await
        .json();
    assert_eq!(sealed["state"], "sealed");
    for (theirs, nothing) in [
        (
            format!("/api/v1/firm/statements/{id}"),
            "/api/v1/firm/statements/elektro-meier-2030-w01".to_owned(),
        ),
        (
            format!("/api/v1/firm/statements/{id}/lines"),
            "/api/v1/firm/statements/elektro-meier-2030-w01/lines".to_owned(),
        ),
    ] {
        let a = ctx.with(&second, "GET", &theirs, None).await;
        let b = ctx.with(&second, "GET", &nothing, None).await;
        assert_eq!(
            (a.status, a.json()),
            (b.status, b.json()),
            "sealed: {theirs}"
        );
    }
    let list_after = ctx
        .with(&second, "GET", "/api/v1/firm/statements", None)
        .await;
    assert_eq!(list_after.json(), list_before.json());
    assert!(
        !list_after.text().contains("elektro-meier"),
        "{}",
        list_after.text()
    );
    let first_list = ctx
        .with(&first, "GET", "/api/v1/firm/statements", None)
        .await;
    assert!(first_list.text().contains(id));
    assert!(!first_list.text().contains("blitz-elektro"));
    // The second firm's job is not in the first firm's reach either.
    let a = ctx
        .with(&first, "GET", &format!("/api/v1/firm/jobs/{theirs}"), None)
        .await;
    let b = ctx
        .with(
            &first,
            "GET",
            &format!("/api/v1/firm/jobs/{unknown_job}"),
            None,
        )
        .await;
    assert_eq!((a.status, a.json()), (b.status, b.json()));
    ctx.close().await;
}

#[tokio::test]
async fn nothing_a_firm_reads_shows_a_mark() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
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
    body["captures"]["new-photo"]["kept"] = json!({ "reason": "glare", "note": null });
    let path = format!("/api/v1/field/visits/{visit}/submit");
    assert_eq!(
        ctx.with(&road.key, "POST", &path, Some(body)).await.status,
        StatusCode::OK
    );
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
    for path in [
        "/api/v1/firm/jobs".to_owned(),
        format!("/api/v1/firm/jobs/{}", road.job),
        format!("/api/v1/firm/jobs/{}/record", road.job),
        "/api/v1/firm/statements".to_owned(),
    ] {
        let text = ctx.with(&firm, "GET", &path, None).await.text();
        for mark in [
            "Stichprobe",
            "\"sample\"",
            "Foto mit Begründung behalten",
            "marks\":[{",
        ] {
            assert!(!text.contains(mark), "{mark} in {path}");
        }
    }
    ctx.close().await;
}

#[tokio::test]
async fn the_firm_link_lives_while_money_is_owed_and_14_days_after_it_is_paid() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // PM-4712 is the firm's only job: the others ended long ago.
    sqlx::query(
        "UPDATE job SET state = 'cancelled', ended_at = '2026-10-01T00:00:00Z'
         WHERE id <> $1 AND firm = 'elektro-meier'",
    )
    .bind(road.job)
    .execute(&ctx.owner)
    .await
    .unwrap();
    let firm = ctx.mailed_firm_key().await;
    let accepted = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    ctx.clock_to("2026-11-19T12:00:00+01:00").await;
    // Accepted, the job is still the firm's to read, and done.
    let job = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await;
    assert_eq!(job.status, StatusCode::OK, "{}", job.text());
    let cancel = |when: &'static str| {
        let path = format!("/api/v1/jobs/{}/cancel", road.job);
        let ctx = &ctx;
        async move {
            let answer = ctx
                .request(
                    "POST",
                    &path,
                    &[bearer(COORDINATOR)],
                    Some(json!({ "reason": "doppelt" })),
                )
                .await;
            assert_eq!(
                answer.status,
                StatusCode::CONFLICT,
                "{when}: {}",
                answer.text()
            );
            assert_eq!(answer.json()["code"], "wrong-state", "{when}");
            assert_eq!(
                answer.json()["detail"],
                "Die Arbeit ist abgenommen und wird abgerechnet; der Auftrag lässt sich nicht mehr stornieren."
            );
        }
    };
    cancel("accepted").await;
    // Sealed on 27.11. and unpaid three weeks after the job ended: the link opens.
    ctx.clock_to("2026-12-10T09:00:00+01:00").await;
    let statements = ctx
        .with(&firm, "GET", "/api/v1/firm/statements", None)
        .await;
    assert_eq!(statements.status, StatusCode::OK, "{}", statements.text());
    let state: String = sqlx::query_scalar("SELECT state FROM job WHERE id = $1")
        .bind(road.job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(state, "settled");
    cancel("settled").await;
    let paid = ctx
        .request(
            "POST",
            "/api/v1/statements/elektro-meier-2026-w47/paid",
            &[bearer(COORDINATOR)],
            Some(json!({ "paid_on": "2026-12-10" })),
        )
        .await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.text());
    // Paid: 14 more days, then the link ends.
    ctx.clock_to("2026-12-23T09:00:00+01:00").await;
    let still = ctx
        .with(&firm, "GET", "/api/v1/firm/statements", None)
        .await;
    assert_eq!(still.status, StatusCode::OK, "{}", still.text());
    ctx.clock_to("2026-12-25T09:00:00+01:00").await;
    let ended = ctx
        .with(&firm, "GET", "/api/v1/firm/statements", None)
        .await;
    assert_eq!(ended.status, StatusCode::UNAUTHORIZED, "{}", ended.text());
    ctx.close().await;
}

#[tokio::test]
async fn a_sampled_job_is_marked_for_the_coordinator_and_never_for_the_firm() {
    let dir = common::data_dir_with("frameworks/elektro-meier.toml", |text| {
        text.replace("sample_percent = 5", "sample_percent = 20")
    });
    let Some(ctx) = ctx_with(Options {
        data_dir: dir,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let road = ctx.road().await;
    // Submitted one after another until the sample, drawn as always, picks one.
    let jobs: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM job WHERE state = 'placed' ORDER BY reference")
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    let mut sampled = None;
    for job in jobs {
        ctx.submit(&road.key, job).await;
        let picked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM job_flag WHERE job_id = $1 AND kind = 'sample')",
        )
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        if picked {
            sampled = Some(job);
            break;
        }
    }
    let sampled = sampled.expect("a sample of 20 % picks one of 36 jobs");
    // The coordinator sees the mark.
    let desk = ctx
        .get(&format!("/api/v1/jobs/{sampled}/record"))
        .await
        .to_string();
    assert!(desk.contains("Stichprobe"), "{desk}");
    let accepted = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{sampled}/acceptance"),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text());
    let firm = ctx.mailed_firm_key().await;
    let id = "elektro-meier-2026-w47";
    let mut seen = Vec::new();
    let check = |path: String, text: String| {
        for word in ["Stichprobe", "stichprobe", "sample", "Bitte ansehen"] {
            assert!(!text.contains(word), "{word} in {path}: {text}");
        }
    };
    let streets = ctx.with(&firm, "GET", "/api/v1/firm/streets", None).await;
    seen.push(("streets".to_owned(), streets.text()));
    for path in [
        "/api/v1/firm".to_owned(),
        "/api/v1/firm/jobs?limit=500".to_owned(),
        format!("/api/v1/firm/jobs/{sampled}"),
        format!("/api/v1/firm/jobs/{sampled}/record"),
        "/api/v1/firm/statements".to_owned(),
        format!("/api/v1/firm/statements/{id}"),
        format!("/api/v1/firm/statements/{id}/lines"),
    ] {
        let answer = ctx.with(&firm, "GET", &path, None).await;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text());
        seen.push((path, answer.text()));
    }
    // Sealed, the statement and its lines once more.
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    for path in [
        format!("/api/v1/firm/statements/{id}"),
        format!("/api/v1/firm/statements/{id}/lines"),
        format!("/api/v1/firm/jobs/{sampled}/record"),
    ] {
        let answer = ctx.with(&firm, "GET", &path, None).await;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text());
        seen.push((path, answer.text()));
    }
    let events: Vec<String> = sqlx::query_scalar("SELECT type || ' ' || data::text FROM event")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    for event in events {
        seen.push(("an event".to_owned(), event));
    }
    for (path, text) in seen {
        check(path, text);
    }
    ctx.close().await;
}
