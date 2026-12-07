//! Acceptance on the test clock: the notice, silence, a person's acceptance, the
//! objection and rework, the marks, the races.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, SYSTEM, bearer, ctx};
use serde_json::{Value, json};
use uuid::Uuid;

async fn decide(ctx: &common::Ctx, job: Uuid, body: Value) -> common::Answer {
    ctx.request(
        "POST",
        &format!("/api/v1/jobs/{job}/acceptance"),
        &[bearer(COORDINATOR)],
        Some(body),
    )
    .await
}

async fn job_state(ctx: &common::Ctx, job: Uuid) -> String {
    sqlx::query_scalar("SELECT state FROM job WHERE id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_submission_carries_its_notice_and_silence_accepts_at_its_date() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    let notice = &job["notice"];
    assert_eq!(notice["firm"], "elektro-meier");
    assert_eq!(notice["firm_name"], "Elektro Meier GmbH");
    // Thursday 19.11.2026 and ten working days in NW.
    assert_eq!(notice["accept_by"], "2026-12-03");
    assert!(
        notice["submitted_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-19T07:00")
    );
    assert_eq!(
        notice["sentence"],
        "Elektro Meier GmbH meldet den Auftrag PM-4712 als fertiggestellt und bittet um Abnahme \
         bis zum 03.12.2026. Wird die Abnahme bis dahin nicht unter Angabe mindestens eines \
         Mangels verweigert, gilt die Leistung als abgenommen (§ 640 Abs. 2 BGB)."
    );
    assert_eq!(job["accept_by"], "2026-12-03");
    // Thursday 19.11. to Thursday 03.12., both counted.
    assert_eq!(job["working_days_left"], 11);

    // The last minute of the date: still submitted. A minute, not a second: the
    // simulated clock runs on with the wall while the test waits on the database.
    ctx.clock_to("2026-12-03T23:59:00+01:00").await;
    assert_eq!(job_state(&ctx, road.job).await, "submitted");
    // The next day's first pass accepts it with the date.
    ctx.clock_to("2026-12-04T00:01:00+01:00").await;
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["state"], "accepted");
    assert_eq!(job["acceptance"]["accepted_on"], "2026-12-03");
    assert_eq!(job["acceptance"]["how"]["code"], "lapsed");
    assert_eq!(job["acceptance"]["how"]["label"], "Frist abgelaufen");
    assert_eq!(job["acceptance"]["by"], "pass");
    assert_eq!(job["working_days_left"], Value::Null);
    let history = job["history"].as_array().unwrap();
    assert_eq!(history.last().unwrap()["cause"], "accepted");
    ctx.close().await;
}

#[tokio::test]
async fn a_service_down_over_the_date_accepts_with_the_date_not_the_day_it_runs() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // Nothing ran from before the date until a week after it.
    ctx.clock_to("2026-12-11T09:00:00+01:00").await;
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["acceptance"]["accepted_on"], "2026-12-03");
    assert_eq!(job["acceptance"]["by"], "pass");
    ctx.close().await;
}

#[tokio::test]
async fn a_person_accepts_at_once_and_with_a_reserved_defect() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let answer = decide(
        &ctx,
        road.job,
        json!({ "decision": "accept", "defects": [], "note": null }),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.json();
    assert_eq!(job["state"], "accepted");
    assert_eq!(job["acceptance"]["accepted_on"], "2026-11-19");
    assert_eq!(job["acceptance"]["how"]["code"], "person");
    assert_eq!(job["acceptance"]["by"], "coordinator");
    let last = job["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["cause"], "accepted");
    assert_eq!(last["label"], "Abgenommen");
    let actor: String = sqlx::query_scalar(
        "SELECT detail ->> 'actor' FROM job_history WHERE job_id = $1 AND cause = 'accepted'",
    )
    .bind(road.job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(actor, "coordinator");

    // Reserved by the client's system, which names role, credential and instant.
    let other = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, other).await;
    let answer = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{other}/acceptance"),
            &[bearer(SYSTEM)],
            Some(json!({ "decision": "accept", "defects": ["seals-damaged"], "note": null })),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.json();
    assert_eq!(job["acceptance"]["how"]["code"], "system");
    assert_eq!(job["acceptance"]["reserved"][0]["code"], "seals-damaged");
    assert_eq!(
        job["acceptance"]["reserved"][0]["label"],
        "Eichmarken oder Plomben beschädigt"
    );
    // Owed like any accepted job.
    let line = &job["money"]["lines"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(line["state"], "owed");
    assert_eq!(line["amount"]["text"], "38,50 €");
    let row = sqlx::query_as::<_, (String, String, time::OffsetDateTime)>(
        "SELECT actor, credential, recorded_at FROM acceptance WHERE job_id = $1",
    )
    .bind(other)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    // A machine is named by its issuer's `sub`.
    assert_eq!(row.0, "system");
    assert_eq!(row.1, "client-system");
    assert!(row.2 <= ctx.state.clock.now());
    ctx.close().await;
}

#[tokio::test]
async fn an_objection_returns_the_job_for_rework_and_its_resubmission_has_a_new_date() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let answer = decide(
        &ctx,
        road.job,
        json!({ "decision": "object", "defects": ["serial-mismatch", "photo-unusable"],
                "note": "Auf dem Foto steht die alte Nummer." }),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.json();
    assert_eq!(job["state"], "placed");
    assert_eq!(job["returns"], 1);
    assert_eq!(
        job["objections"][0]["defects"][0]["label"],
        "Zählernummer stimmt nicht"
    );
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assignment WHERE job_id = $1")
        .bind(road.job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(assigned, 0);
    // The firm sees the defects and the note.
    let firm = ctx.mailed_firm_key().await;
    let detail = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    assert_eq!(detail["rework"]["returns"], 1);
    assert_eq!(
        detail["rework"]["note"],
        "Auf dem Foto steht die alte Nummer."
    );
    assert_eq!(
        detail["objections"][0]["defects"][1]["code"],
        "photo-unusable"
    );
    // The e-mail says rework is needed and nothing else.
    let (subject, text): (String, String) = sqlx::query_as(
        "SELECT subject, text FROM mail WHERE subject LIKE 'Nacharbeit%' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(subject, "Nacharbeit für Stadtwerke Musterstadt: PM-4712");
    assert!(text.contains("Mängel: Zählernummer stimmt nicht, Foto nicht verwertbar."));
    for absent in ["alte Nummer", "Hauptstraße", "Brinkmann", "http", "flf_"] {
        assert!(!text.contains(absent), "{absent}");
    }

    // Rework: a new visit, a new result beside the first, a new notice and date.
    let today = ctx.state.today().iso();
    ctx.assign(road.monteur, &[road.job], &today).await;
    let field = ctx
        .with(
            &road.key,
            "GET",
            &format!("/api/v1/field/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    assert_eq!(field["rework"]["returns"], 1);
    assert_eq!(field["rework"]["defects"][0]["code"], "serial-mismatch");
    assert_eq!(
        field["rework"]["note"],
        "Auf dem Foto steht die alte Nummer."
    );
    ctx.clock_to("2026-11-20T09:00:00+01:00").await;
    let today = ctx.state.today().iso();
    ctx.assign(road.monteur, &[road.job], &today).await;
    ctx.submit(&road.key, road.job).await;
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["results"].as_array().unwrap().len(), 2);
    assert_eq!(job["notices"].as_array().unwrap().len(), 2);
    assert_eq!(job["notice"]["accept_by"], "2026-12-04");
    assert_eq!(job["result"]["digest"], job["results"][1]["digest"]);
    // An earlier result stays readable by its visit.
    let first = job["results"][0]["visit_id"].as_str().unwrap();
    let earlier = ctx
        .request(
            "GET",
            &format!("/api/v1/jobs/{}/results/{first}", road.job),
            &[bearer(COORDINATOR)],
            None,
        )
        .await;
    assert_eq!(earlier.status, StatusCode::OK);

    // A second return puts a row into Eingang.
    let answer = decide(
        &ctx,
        road.job,
        json!({ "decision": "object", "defects": ["installation-faulty"], "note": null }),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "job-returned-again")
        .cloned()
        .expect("a row for the second return");
    assert_eq!(
        row["reason"],
        "Zum 2. Mal zurückgegeben: Einbau fehlerhaft."
    );
    assert!(row["title"].as_str().unwrap().starts_with("PM-4712 · "));
    ctx.close().await;
}

#[tokio::test]
async fn an_objection_without_what_it_needs_is_refused_and_changes_nothing() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    for (body, field, code) in [
        (
            json!({ "decision": "object", "defects": [], "note": null }),
            "/defects",
            "missing",
        ),
        (
            json!({ "decision": "object", "defects": ["other"], "note": null }),
            "/note",
            "missing",
        ),
        (
            json!({ "decision": "object", "defects": ["dented"], "note": null }),
            "/defects/0",
            "not-a-defect",
        ),
        (
            json!({ "decision": "object", "defects": ["other"], "note": "x".repeat(501) }),
            "/note",
            "too-long",
        ),
    ] {
        let answer = decide(&ctx, road.job, body).await;
        assert_eq!(
            answer.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            answer.text()
        );
        let fault = &answer.json()["faults"][0];
        assert_eq!(
            (fault["field"].as_str(), fault["code"].as_str()),
            (Some(field), Some(code))
        );
    }
    let answer = decide(
        &ctx,
        road.job,
        json!({ "decision": "object", "defects": [], "note": null }),
    )
    .await;
    assert_eq!(
        answer.json()["faults"][0]["sentence"],
        "Bitte mindestens einen Mangel nennen."
    );
    let answer = decide(
        &ctx,
        road.job,
        json!({ "decision": "object", "defects": ["other"], "note": null }),
    )
    .await;
    assert_eq!(
        answer.json()["faults"][0]["sentence"],
        "Bitte den Mangel kurz beschreiben."
    );
    // No date or instant is taken: an unknown field.
    for extra in ["accepted_on", "at", "date"] {
        let mut body = json!({ "decision": "accept", "defects": [], "note": null });
        body[extra] = json!("2026-11-01");
        let answer = decide(&ctx, road.job, body).await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{extra}");
    }
    assert_eq!(job_state(&ctx, road.job).await, "submitted");
    let objections: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM objection")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(objections, 0);
    ctx.close().await;
}

#[tokio::test]
async fn too_late_and_after_acceptance_the_objection_names_the_acceptance_date() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // One second after the date ended, before any pass ran.
    let at = time::OffsetDateTime::parse(
        "2026-12-04T00:00:01+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    let object = json!({ "decision": "object", "defects": ["serial-mismatch"], "note": null });
    let answer = decide(&ctx, road.job, object.clone()).await;
    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.text());
    assert_eq!(answer.json()["code"], "wrong-state");
    assert_eq!(answer.json()["accepted_on"], "2026-12-03");
    assert_eq!(
        answer.json()["detail"],
        "Der Auftrag ist seit dem 03.12.2026 abgenommen."
    );
    // After the pass: the same.
    fieldlinkd::passes::run(&ctx.state).await;
    let answer = decide(&ctx, road.job, object).await;
    assert_eq!(answer.json()["accepted_on"], "2026-12-03");
    // A job that is not submitted at all.
    let placed = ctx.job_of("PM-4711").await;
    let answer = decide(
        &ctx,
        placed,
        json!({ "decision": "accept", "defects": [], "note": null }),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(
        answer.json()["detail"],
        "Der Auftrag wartet nicht auf eine Abnahme."
    );
    assert!(answer.json().get("accepted_on").is_none());
    ctx.close().await;
}

#[tokio::test]
async fn a_kept_photo_comes_first_and_still_lapses_at_its_date() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    // An ordinary submission and one with a kept photo.
    let plain = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, plain).await;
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

    let list = ctx.get("/api/v1/acceptances?limit=1").await;
    // Counted over every page, not the one shown.
    assert_eq!(list["total"], 2);
    assert!(list["marked"].as_u64().unwrap() >= 1);
    assert_eq!(list["next_cursor"], "1");
    let list = ctx.get("/api/v1/acceptances").await;
    let items = list["items"].as_array().unwrap();
    // Marked first: the kept photo always, the other job only if the sample picked it.
    let marked_flags: Vec<bool> = items
        .iter()
        .map(|item| !item["marks"].as_array().unwrap().is_empty())
        .collect();
    assert!(
        marked_flags.windows(2).all(|w| w[0] >= w[1]),
        "{marked_flags:?}"
    );
    let kept = items
        .iter()
        .find(|item| item["job_id"] == road.job.to_string())
        .unwrap();
    assert!(
        kept["marks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["kind"] == "photo-kept")
    );
    assert_eq!(kept["accept_by"], "2026-12-03");
    assert_eq!(kept["working_days_left"], 11);
    if !marked_flags[1] {
        assert_eq!(items[0]["job_id"], road.job.to_string());
    }
    let marked = ctx.get("/api/v1/acceptances?marked=true").await;
    assert!(
        marked["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| !item["marks"].as_array().unwrap().is_empty())
    );
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "photo-kept")
        .cloned()
        .unwrap();
    assert!(
        row["reason"]
            .as_str()
            .unwrap()
            .ends_with("Ohne Einwand gilt der Auftrag am 03.12.2026 als abgenommen."),
        "{row}"
    );
    // A mark does not hold the job.
    ctx.clock_to("2026-12-04T00:05:00+01:00").await;
    assert_eq!(job_state(&ctx, road.job).await, "accepted");
    // Once accepted, the row leaves Eingang.
    let inbox = ctx.get("/api/v1/inbox").await;
    assert!(
        !inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["kind"] == "photo-kept")
    );
    ctx.close().await;
}

#[tokio::test]
async fn bulk_acceptance_is_all_or_nothing() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let other = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, road.job).await;
    let placed = ctx.job_of("PM-4713").await;
    let answer = ctx
        .request(
            "POST",
            "/api/v1/acceptances",
            &[bearer(COORDINATOR)],
            Some(json!({ "jobs": [road.job, placed, road.job], "reserved": ["nope"] })),
        )
        .await;
    assert_eq!(
        answer.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        answer.text()
    );
    let fields: Vec<String> = answer.json()["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            format!(
                "{} {}",
                f["field"].as_str().unwrap(),
                f["code"].as_str().unwrap()
            )
        })
        .collect();
    assert!(
        fields.contains(&"/jobs/1 wrong-state".to_owned()),
        "{fields:?}"
    );
    assert!(
        fields.contains(&"/jobs/2 duplicate".to_owned()),
        "{fields:?}"
    );
    assert!(
        fields.contains(&"/reserved/0 not-a-defect".to_owned()),
        "{fields:?}"
    );
    assert_eq!(job_state(&ctx, road.job).await, "submitted");
    let none = ctx
        .request(
            "POST",
            "/api/v1/acceptances",
            &[bearer(COORDINATOR)],
            Some(json!({ "jobs": [], "reserved": [] })),
        )
        .await;
    assert_eq!(
        none.json()["faults"][0]["sentence"],
        "Bitte mindestens einen Auftrag wählen."
    );
    let many: Vec<Uuid> = (0..501).map(|_| Uuid::now_v7()).collect();
    let too_many = ctx
        .request(
            "POST",
            "/api/v1/acceptances",
            &[bearer(COORDINATOR)],
            Some(json!({ "jobs": many, "reserved": [] })),
        )
        .await;
    assert_eq!(too_many.status, StatusCode::PAYLOAD_TOO_LARGE);
    ctx.submit(&road.key, other).await;
    let answer = ctx
        .request(
            "POST",
            "/api/v1/acceptances",
            &[bearer(COORDINATOR)],
            Some(json!({ "jobs": [road.job, other], "reserved": [] })),
        )
        .await;
    assert_eq!(answer.json()["accepted"], 2);
    ctx.close().await;
}

#[tokio::test]
async fn of_an_acceptance_and_an_objection_at_once_exactly_one_takes_effect() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let mut jobs: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM job WHERE state = 'placed' ORDER BY reference")
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    let mut job = jobs.remove(0);
    let (mut accepted, mut objected) = (0, 0);
    for round in 0..50 {
        let today = ctx.state.today().iso();
        ctx.assign(road.monteur, &[job], &today).await;
        ctx.submit(&road.key, job).await;
        let accept = decide(
            &ctx,
            job,
            json!({ "decision": "accept", "defects": [], "note": null }),
        );
        let object = decide(
            &ctx,
            job,
            json!({ "decision": "object", "defects": ["other"], "note": "Runde" }),
        );
        let (a, o) = tokio::join!(accept, object);
        let won = [a.status, o.status]
            .iter()
            .filter(|s| **s == StatusCode::OK)
            .count();
        assert_eq!(won, 1, "round {round}: {} {}", a.text(), o.text());
        let lost = if a.status == StatusCode::OK { &o } else { &a };
        assert_eq!(lost.status, StatusCode::CONFLICT, "{}", lost.text());
        if a.status == StatusCode::OK {
            accepted += 1;
            assert_eq!(lost.json()["accepted_on"], ctx.state.today().iso());
            // An accepted job is done with: the next round takes a fresh one, while
            // the sample has any left.
            if jobs.is_empty() {
                break;
            }
            job = jobs.remove(0);
        } else {
            objected += 1;
            // The objection won: the acceptance that lost says so.
            assert_eq!(
                lost.json()["detail"],
                "Der Auftrag wurde inzwischen beanstandet; eine Abnahme ist nicht mehr möglich.",
                "round {round}"
            );
        }
    }
    // Both orders must really have happened, or one branch above went untested.
    assert!(
        accepted > 0 && objected > 0,
        "accepted {accepted}, objected {objected}"
    );
    ctx.close().await;
}

#[tokio::test]
async fn an_objection_while_the_pass_runs_on_the_lapse_day_lets_exactly_one_take_effect() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let at = time::OffsetDateTime::parse(
        "2026-12-03T23:59:59+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    let object = decide(
        &ctx,
        road.job,
        json!({ "decision": "object", "defects": ["serial-mismatch"], "note": null }),
    );
    let pass = fieldlinkd::acceptance::lapse(&ctx.state);
    let (answer, _) = tokio::join!(object, pass);
    // A pass that looked before midnight took nothing; the next one does.
    fieldlinkd::acceptance::lapse(&ctx.state).await.unwrap();
    let objections: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM objection")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let acceptances: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM acceptance")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    // The simulated clock runs on: whether the date has ended when each looks, never
    // both take effect, and once the pass has run again exactly one has.
    assert_eq!(objections + acceptances, 1, "{}", answer.text());
    ctx.close().await;
}

#[tokio::test]
async fn a_submission_late_on_a_friday_before_christmas_is_accepted_on_the_fifth_of_january() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.clock_to("2026-12-18T23:59:00+01:00").await;
    let today = ctx.state.today().iso();
    assert_eq!(today, "2026-12-18");
    ctx.assign(road.monteur, &[road.job], &today).await;
    ctx.submit(&road.key, road.job).await;
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["notice"]["accept_by"], "2027-01-05");
    ctx.close().await;
}

#[tokio::test]
async fn a_returned_job_can_be_cancelled_and_a_failed_rework_round_fails_the_job() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let object = json!({ "decision": "object", "defects": ["installation-faulty"], "note": null });
    // Returned, then cancelled before any rework visit.
    let other = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, other).await;
    assert_eq!(
        decide(&ctx, other, object.clone()).await.status,
        StatusCode::OK
    );
    let cancelled = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{other}/cancel"),
            &[bearer(COORDINATOR)],
            Some(json!({ "reason": "Kunde verzogen" })),
        )
        .await;
    assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.text());
    assert_eq!(job_state(&ctx, other).await, "cancelled");

    // Returned, then its rework visits fail as often as the job type allows.
    ctx.submit(&road.key, road.job).await;
    assert_eq!(decide(&ctx, road.job, object).await.status, StatusCode::OK);
    let today = ctx.state.today().iso();
    let nobody = json!({ "outcome": "nobody-home", "reason": null, "note": null, "photo": null });
    for _ in 0..2 {
        ctx.assign(road.monteur, &[road.job], &today).await;
        ctx.fail(&road.key, road.job, nobody.clone()).await;
    }
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["state"], "failed");
    // The submission's result stays beside the failed round's.
    assert_eq!(job["results"].as_array().unwrap().len(), 2);
    // Rework is unpaid: neither failed visit earns anything.
    let lines = job["money"]["lines"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .filter(|line| line["kind"] == "failed-visit")
            .all(|line| line["state"] == "not-paid")
    );
    ctx.close().await;
}

#[tokio::test]
async fn the_accept_pass_runs_batch_after_batch_until_none_is_due() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // 1,200 more submitted jobs whose date ended, each with its own visit, result
    // and notice: three batches of 500.
    let now = ctx.state.clock.now();
    sqlx::query(
        "WITH template AS (
             SELECT j.*, v.id AS visit_id FROM job j
             JOIN visit v ON v.job_id = j.id AND v.state = 'submitted' WHERE j.id = $1
         ), jobs AS (
             INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                              postcode, street, house_number, addition, town, customer_name,
                              serial, not_before, due, due_day, firm, lot, package_id, state,
                              ended_at, arrival_id, created_at)
             SELECT gen_random_uuid(), 'PM-B' || n, t.job_type, t.catalog_version, t.document,
                    t.document_digest, t.postcode, t.street, t.house_number, t.addition, t.town,
                    t.customer_name, t.serial, t.not_before, t.due, t.due_day, t.firm, t.lot,
                    t.package_id, 'submitted', $2, t.arrival_id, $2
             FROM template t, generate_series(1, 1200) n RETURNING id
         ), visits AS (
             INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link,
                                ended_link, state, started_at, ended_at, catalog_version,
                                captures, completeness, end_digest, eligibility)
             SELECT gen_random_uuid(), jobs.id, 1, v.monteur_id, v.firm, v.person,
                    v.started_link, v.ended_link, 'submitted', $2, $2, v.catalog_version,
                    v.captures, v.completeness, v.end_digest, v.eligibility
             FROM jobs, template t JOIN visit v ON v.id = t.visit_id RETURNING id, job_id
         ), results AS (
             INSERT INTO result (visit_id, job_id, shape, document, digest, created_at)
             SELECT visits.id, visits.job_id, r.shape, r.document, r.digest, $2
             FROM visits, template t JOIN result r ON r.visit_id = t.visit_id
         )
         INSERT INTO notice (id, job_id, visit_id, firm, submitted_at, accept_by, sentence,
                             actor, credential, created_at)
         SELECT gen_random_uuid(), job_id, id, 'elektro-meier', $2, '2026-11-18', 'Notiz',
                'monteur', 'test', $2
         FROM visits",
    )
    .bind(road.job)
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    let accepted = fieldlinkd::acceptance::lapse(&ctx.state).await.unwrap();
    assert_eq!(accepted, 1200);
    let left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job WHERE state = 'submitted' AND reference LIKE 'PM-B%'",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    assert_eq!(fieldlinkd::acceptance::lapse(&ctx.state).await.unwrap(), 0);
    ctx.close().await;
}
