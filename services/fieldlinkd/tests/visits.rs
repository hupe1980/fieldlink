//! The end of a visit: submitted with complete evidence, ended with an outcome, and
//! what a cancel does meanwhile.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{
    COORDINATOR, Ctx, Names, Options, catalog, ctx, ctx_with, document, filter, submission,
};
use fieldlink_service::blobs;
use fieldlinkd::load;
use serde_json::{Value, json};
use uuid::Uuid;

const FIRM: &str = "elektro-meier";
const TODAY: &str = "2026-11-19";
const SERIAL: &str = "1ZZZ9990000771";
/// What occurs in the jobs of [`road`] and in nothing the service says about them.
const PERSONAL: [&str; 6] = [
    "Quastenflosserweg",
    "Zebulon",
    SERIAL,
    "98765.432",
    "1ZZZ9990000999",
    "Kellerschlüssel beim Nachbarn Zacharias",
];

/// Jonas with `count` placed jobs of his own, in one building of a street that
/// occurs nowhere else.
struct Road {
    key: String,
    monteur: Uuid,
    link: Uuid,
    jobs: Vec<Uuid>,
}

async fn road(ctx: &Ctx, count: usize) -> Road {
    let documents: Vec<Value> = (0..count)
        .map(|n| {
            let mut job = document(&format!("REF-QX-{n}"));
            // The work may begin today: a visit before the job's earliest day is refused.
            job["not_before"] = json!(TODAY);
            job["site"]["street"] = json!("Quastenflosserweg");
            job["customer"]["name"] = json!(format!("Zebulon Quastenflosser-{n}"));
            job["device"]["serial"] = json!(SERIAL);
            job["assets"] = json!([format!("DE0005620000000000000000000077{n:03}")]);
            job
        })
        .collect();
    let made = ctx
        .post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    ctx.take(made["packages"][0]["id"].as_str().unwrap()).await;
    let (key, monteur, link) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let jobs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM job ORDER BY reference")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    ctx.assign(monteur, &jobs, TODAY).await;
    Road {
        key,
        monteur,
        link,
        jobs,
    }
}

/// A complete submission of a job of [`road`].
fn evidence(old: &str, new: &str) -> Value {
    let mut body = submission(SERIAL, old, new);
    body["captures"]["old-reading"]["values"]["1.8.1"] = json!("98765.432");
    body["captures"]["new-serial"]["value"] = json!("{V1\r\nAA1ZZZ9990000999\r\n}");
    body
}

async fn sharp_photos(ctx: &Ctx, key: &str, visit: Uuid) -> (String, String) {
    (
        ctx.stored_photo(key, visit, "old-photo", "alt-zaehler.jpg")
            .await,
        ctx.stored_photo(key, visit, "new-photo", "neu-zaehler.jpg")
            .await,
    )
}

async fn submit(ctx: &Ctx, key: &str, visit: Uuid, body: &Value) -> common::Answer {
    let path = format!("/api/v1/field/visits/{visit}/submit");
    ctx.with(key, "POST", &path, Some(body.clone())).await
}

async fn outcome(ctx: &Ctx, key: &str, visit: Uuid, body: Value) -> common::Answer {
    let path = format!("/api/v1/field/visits/{visit}/outcome");
    ctx.with(key, "POST", &path, Some(body)).await
}

async fn events(ctx: &Ctx) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT type, data FROM event ORDER BY seq")
        .fetch_all(&ctx.pool)
        .await
        .unwrap()
}

/// The events of a type as fieldlink reads them: a visit fact's profile fields with
/// its `de.fieldlink` extension laid over them, any other type's data as it is.
async fn of_type(ctx: &Ctx, kind: &str) -> Vec<Value> {
    let all = events(ctx).await.into_iter();
    all.filter(|(found, _)| found == kind)
        .map(|(_, mut data)| {
            let own = data
                .as_object_mut()
                .and_then(|members| members.remove("extensions"))
                .and_then(|mut extensions| extensions.get_mut("de.fieldlink").map(Value::take));
            if let (Some(members), Some(Value::Object(own))) = (data.as_object_mut(), own) {
                members.extend(own);
            }
            data
        })
        .collect()
}

async fn states(ctx: &Ctx, job: Uuid) -> (String, Vec<String>) {
    let state: String = sqlx::query_scalar("SELECT state FROM job WHERE id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let visits: Vec<String> =
        sqlx::query_scalar("SELECT state FROM visit WHERE job_id = $1 ORDER BY started_at, id")
            .bind(job)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    (state, visits)
}

fn placed_with(visits: &[&str]) -> (String, Vec<String>) {
    let visits = visits.iter().map(|state| (*state).to_owned()).collect();
    ("placed".to_owned(), visits)
}

#[tokio::test]
async fn the_service_decides_whether_a_visit_is_complete() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let visit = ctx.start(key, job).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    let blurred = ctx
        .stored_photo(key, visit, "new-photo", "neu-zaehler-unscharf.jpg")
        .await;
    let faults = |answer: &common::Answer| -> Vec<(String, String)> {
        assert_eq!(
            answer.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            answer.text()
        );
        let body = answer.json();
        assert_eq!(body["code"], "not-complete", "{body}");
        let faults = body["faults"].as_array().unwrap().iter();
        faults
            .map(|fault| {
                assert!(!fault["sentence"].as_str().unwrap().is_empty());
                let text = |key: &str| fault[key].as_str().unwrap().to_owned();
                (text("field"), text("code"))
            })
            .collect()
    };
    let unmet = |field: &str, code: &str| vec![(field.to_owned(), code.to_owned())];

    // Nothing recorded: every capture is named, in the order of the steps.
    // A submission states no facts: the job's own are the ones that decide.
    let stated = json!({ "captures": {}, "facts": ["customer-absent"] });
    let refused = submit(&ctx, key, visit, &stated).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "invalid-input");
    let empty = submit(&ctx, key, visit, &json!({ "captures": {} })).await;
    let fields: Vec<String> = faults(&empty).into_iter().map(|(field, _)| field).collect();
    assert_eq!(
        fields,
        [
            "/captures/old-serial",
            "/captures/old-reading",
            "/captures/old-photo",
            "/captures/new-serial",
            "/captures/new-reading",
            "/captures/new-photo",
            "/captures/marks",
        ]
    );

    // The photo's finding is the service's: a body cannot state one.
    let mut claims = evidence(&old, &blurred);
    claims["captures"]["new-photo"]["findings"] = json!({ "sharp": true });
    let refused = submit(&ctx, key, visit, &claims).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "invalid-input");
    let refused = submit(&ctx, key, visit, &evidence(&old, &blurred)).await;
    assert_eq!(
        faults(&refused),
        unmet("/captures/new-photo", "check-failed")
    );

    // Keeping it needs two retakes first; a reason sent earlier is not taken.
    let mut kept = evidence(&old, &blurred);
    kept["captures"]["new-photo"]["kept"] = json!({ "reason": "too-dark", "note": null });
    let refused = submit(&ctx, key, visit, &kept).await;
    assert_eq!(
        faults(&refused),
        unmet("/captures/new-photo", "check-failed")
    );

    // A register without a reading is named; so is a reading that is no number.
    let mut partial = evidence(&old, &new);
    partial["captures"]["old-reading"]["values"] = json!({ "1.8.1": "98765.432" });
    let refused = submit(&ctx, key, visit, &partial).await;
    assert_eq!(
        faults(&refused),
        unmet("/captures/old-reading/values/1.8.2", "missing")
    );
    let mut comma = evidence(&old, &new);
    comma["captures"]["new-reading"]["values"]["1.8.2"] = json!("12,5");
    let refused = submit(&ctx, key, visit, &comma).await;
    assert_eq!(
        faults(&refused),
        unmet("/captures/new-reading/values/1.8.2", "not-a-number")
    );

    // Another meter than the job's, a photo of another capture, of no upload at all.
    let mut wrong = evidence(&old, &new);
    wrong["captures"]["old-serial"]["value"] = json!("1ESY0000000000");
    let refused = submit(&ctx, key, visit, &wrong).await;
    assert_eq!(faults(&refused), unmet("/captures/old-serial", "mismatch"));
    let refused = submit(&ctx, key, visit, &evidence(&new, &new)).await;
    assert_eq!(faults(&refused), unmet("/captures/old-photo", "missing"));
    let nowhere = format!("sha256:{}", "ab".repeat(32));
    let refused = submit(&ctx, key, visit, &evidence(&old, &nowhere)).await;
    assert_eq!(faults(&refused), unmet("/captures/new-photo", "missing"));
    let mut option = evidence(&old, &new);
    option["captures"]["marks"]["option"] = json!("perfect");
    let refused = submit(&ctx, key, visit, &option).await;
    assert_eq!(faults(&refused), unmet("/captures/marks", "not-an-option"));

    // Nothing of all that closed the visit or left the service.
    assert_eq!(states(&ctx, job).await, placed_with(&["open"]));
    assert!(of_type(&ctx, catalog::JOB_SUBMITTED).await.is_empty());

    // The same picture sent again is no retake.
    for _ in 0..2 {
        let again = ctx
            .put_photo(
                key,
                visit,
                "new-photo",
                common::photo("neu-zaehler-unscharf.jpg"),
            )
            .await;
        assert_eq!(again.status, StatusCode::OK, "{}", again.text());
        assert_eq!(again.json()["digest"], json!(blurred));
    }
    let refused = submit(&ctx, key, visit, &kept).await;
    assert_eq!(
        faults(&refused),
        unmet("/captures/new-photo", "check-failed")
    );

    // After two retakes the photo may stay, with a reason; „Anderes" needs a sentence.
    // The capture has had two pictures, the sharp one and the blurred one; a third
    // that is not sharp may stay.
    let answer = ctx
        .put_photo(key, visit, "new-photo", common::blurred(110))
        .await;
    assert_eq!(answer.json()["may_keep"], true, "{}", answer.text());
    let third = answer.json()["digest"].as_str().unwrap().to_owned();
    kept["captures"]["new-photo"]["digest"] = json!(third);
    let mut other = kept.clone();
    other["captures"]["new-photo"]["kept"] = json!({ "reason": "other", "note": " " });
    let refused = submit(&ctx, key, visit, &other).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "invalid-input");
    assert_eq!(
        refused.json()["faults"][0]["field"],
        "/captures/new-photo/kept/note"
    );
    let done = submit(&ctx, key, visit, &kept).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    assert_eq!(done.json()["summary"]["held"], true);

    let flag = sqlx::query_as::<_, (String, Value)>("SELECT kind, detail FROM job_flag")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(flag.0, "photo-kept");
    assert_eq!(flag.1["capture"], "new-photo");
    assert_eq!(flag.1["reason"], "Zu dunkel im Raum");
    let event = &of_type(&ctx, catalog::JOB_SUBMITTED).await[0];
    assert_eq!(event["held"], true);
    assert_eq!(event["marks"][0]["code"], "photo-kept");
    let page = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    assert_eq!(page["flags"][0]["kind"], "photo-kept");
    assert_eq!(
        page["flags"][0]["sentence"],
        "Ein Foto wurde mit Begründung behalten: Zu dunkel im Raum."
    );
    let photo = &page["visits"][0]["captures"][5]["photo"];
    assert_eq!(photo["sharp"], false);
    assert_eq!(photo["kept"]["reason"]["code"], "too-dark");
    let result = ctx.get(&format!("/api/v1/jobs/{job}/result")).await;
    assert_eq!(
        result["new_device"]["photo"]["kept"]["label"],
        "Zu dunkel im Raum"
    );
    assert_eq!(result["marks"][0]["capture"], "new-photo");

    // Eingang asks for a look, until somebody has had one.
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = &inbox["items"][0];
    assert_eq!(row["kind"], "photo-kept");
    assert_eq!(row["title"], "REF-QX-0 · Quastenflosserweg 12");
    // While the job waits, the row says what silence does.
    assert_eq!(
        row["reason"],
        "Foto mit Begründung behalten: Zu dunkel im Raum. Ohne Einwand gilt der Auftrag am \
         03.12.2026 als abgenommen."
    );
    assert_eq!(
        row["action"],
        json!({ "label": "Ansehen", "kind": "show-job" })
    );
    assert_eq!(row["job_id"], json!(job));
    assert_eq!(row["flag_id"], page["flags"][0]["id"]);

    // „Gesehen", once.
    let flag_id = page["flags"][0]["id"].as_str().unwrap();
    let path = format!("/api/v1/jobs/{job}/flags/{flag_id}/seen");
    let seen = ctx.post(&path, json!({})).await;
    let at = seen["flags"][0]["seen_at"].clone();
    assert!(at.is_string());
    assert_eq!(ctx.post(&path, json!({})).await["flags"][0]["seen_at"], at);
    let causes: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM job_history WHERE cause = 'flag-seen'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(causes, 1);
    let by: Value = sqlx::query_scalar("SELECT detail FROM job_history WHERE cause = 'flag-seen'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(by["role"], "coordinator");
    // The seen photo leaves the Eingang; a sample may still mark the job, by chance
    // of its id.
    let inbox = ctx.get("/api/v1/inbox").await;
    let items = inbox["items"].as_array().unwrap();
    assert!(
        items.iter().all(|item| item["kind"] != "photo-kept"),
        "{inbox}"
    );
    let unknown = format!("/api/v1/jobs/{job}/flags/{}/seen", Uuid::now_v7());
    let (status, _) = ctx.call("POST", &unknown, Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    ctx.close().await;
}

#[tokio::test]
async fn a_submission_closes_the_visit_stores_the_result_and_tells_it_once() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 2).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let no_result = ctx
        .with(
            COORDINATOR,
            "GET",
            &format!("/api/v1/jobs/{job}/result"),
            None,
        )
        .await;
    assert_eq!(no_result.status, StatusCode::NOT_FOUND);
    assert_eq!(
        no_result.json()["detail"],
        "Für diesen Auftrag gibt es noch kein Ergebnis."
    );
    let visit = ctx.start(key, job).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    let retake = ctx
        .stored_photo(key, visit, "old-photo", "schrank.jpg")
        .await;
    let body = evidence(&old, &new);

    let done = submit(&ctx, key, visit, &body).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    let answer = done.json();
    assert_eq!(answer["visit"]["state"], "submitted");
    assert_eq!(answer["job"]["state"], "done");
    assert_eq!(answer["job"]["state_label"], "erledigt");
    let summary = &answer["summary"];
    assert_eq!(summary["title"], "Erledigt.");
    assert_eq!(summary["recipient"], "Stadtwerke Musterstadt");
    assert_eq!(summary["held"], false);
    assert_eq!(summary["next_job_id"], json!(road.jobs[1]));
    let lines: Vec<String> = summary["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            format!(
                "{}: {}",
                line["label"].as_str().unwrap(),
                line["value"].as_str().unwrap()
            )
        })
        .collect();
    assert!(
        lines.contains(&format!("Alter Zähler: {SERIAL}")),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"1.8.1: 98.765,432 kWh".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"Neuer Zähler: 1ZZZ9990000999".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"Plomben: unversehrt".to_owned()),
        "{lines:?}"
    );

    // The same body again is the same answer; another comes too late.
    let again = submit(&ctx, key, visit, &body).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json(), answer);
    let mut other = body.clone();
    other["captures"]["marks"]["option"] = json!("damaged");
    let late = submit(&ctx, key, visit, &other).await;
    assert_eq!(late.status, StatusCode::CONFLICT);
    assert_eq!(late.json()["code"], "wrong-state");
    let late = outcome(
        &ctx,
        key,
        visit,
        json!({ "outcome": "nobody-home", "reason": null, "note": null, "photo": null }),
    )
    .await;
    assert_eq!(late.json()["code"], "wrong-state");

    // One transaction: the visit, the job, the assignment, the result, the event.
    assert_eq!(
        states(&ctx, job).await,
        ("submitted".to_owned(), vec!["submitted".to_owned()])
    );
    let row = sqlx::query_as::<_, (Uuid, String, Uuid, Option<Uuid>)>(
        "SELECT monteur_id, person, started_link, ended_link FROM visit WHERE id = $1",
    )
    .bind(visit)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            road.monteur,
            "jonas-keller".to_owned(),
            road.link,
            Some(road.link)
        )
    );
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assignment WHERE job_id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(assigned, 0);
    let left: Vec<String> =
        sqlx::query_scalar("SELECT digest FROM photo WHERE visit_id = $1 ORDER BY capture")
            .bind(visit)
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(
        left,
        [new.clone(), old.clone()],
        "the retake {retake} is gone"
    );

    // The result: the stored bytes, their digest, the published shape.
    let fetched = ctx
        .with(
            COORDINATOR,
            "GET",
            &format!("/api/v1/jobs/{job}/result"),
            None,
        )
        .await;
    assert_eq!(fetched.status, StatusCode::OK);
    let stored: (String, String) =
        sqlx::query_as("SELECT document, digest FROM result WHERE job_id = $1")
            .bind(job)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(fetched.bytes, stored.0.as_bytes());
    assert_eq!(blobs::digest_of(&fetched.bytes), stored.1);
    assert_eq!(fetched.headers["etag"], format!("\"{}\"", stored.1));
    assert_eq!(fetched.headers["content-type"], "application/json");
    let document = fetched.json();
    assert!(
        ctx.state.result_schemas["device-change.v1"].is_valid(&document),
        "{document}"
    );
    assert_eq!(document["shape"], "device-change.v1");
    assert_eq!(document["outcome"], "done");
    assert_eq!(document["job"]["reference"], "REF-QX-0");
    assert_eq!(document["visit"]["id"], json!(visit));
    assert_eq!(document["visit"]["person"], json!({ "id": "jonas-keller" }));
    assert_eq!(document["old_device"]["serial"], SERIAL);
    assert_eq!(
        document["old_device"]["readings"][0],
        json!({ "register": "1.8.1", "unit": "kWh", "value": "98765.432" })
    );
    assert_eq!(document["new_device"]["serial"], "1ZZZ9990000999");
    assert_eq!(
        document["new_device"]["scan"]["raw"],
        "{V1\r\nAA1ZZZ9990000999\r\n}"
    );
    assert_eq!(document["old_device"]["photo"]["digest"], old);
    assert_eq!(
        document["seals"],
        json!({ "option": "intact", "label": "unversehrt" })
    );
    assert_eq!(document["failed_visits"], json!([]));

    let told = of_type(&ctx, catalog::JOB_SUBMITTED).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["result"]["digest"], stored.1);
    assert_eq!(
        told[0]["result"]["href"],
        format!("{}/api/v1/jobs/{job}/results/{visit}", common::PUBLIC_URL)
    );
    assert_eq!(told[0]["firm"], FIRM);
    // The events tell that it happened, and nothing of the place or the meter.
    for (kind, data) in events(&ctx).await {
        let text = data.to_string();
        for personal in PERSONAL {
            assert!(!text.contains(personal), "{kind} holds {personal}");
        }
        assert!(!text.contains("jonas"), "{kind} names the person");
    }

    // The job's page names who did the visit, now that it is closed.
    let page = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    assert_eq!(page["state"], "submitted");
    assert_eq!(page["result"]["digest"], stored.1);
    let shown = &page["visits"][0];
    assert_eq!(
        shown["person"],
        json!({ "id": "jonas-keller", "name": "Jonas Keller" })
    );
    assert_eq!(shown["captures"].as_array().unwrap().len(), 7);
    assert_eq!(shown["captures"][0]["scan"]["serial"], SERIAL);
    assert_eq!(shown["eligibility"]["person"]["eligible"], true);
    let listed = ctx.get("/api/v1/jobs?state=submitted").await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);

    // A cancel comes too late.
    let (status, refused) = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{job}/cancel"),
            Some(json!({ "reason": "Doppelt" })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "wrong-state");
    ctx.close().await;
}

#[tokio::test]
async fn an_open_visit_shows_no_person_to_the_auftraggeber() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    ctx.start(&road.key, road.jobs[0]).await;
    let page = ctx.get(&format!("/api/v1/jobs/{}", road.jobs[0])).await;
    assert_eq!(page["visits"][0]["state"], "open");
    assert_eq!(page["visits"][0]["person"], Value::Null);
    assert_eq!(page["visits"][0]["eligibility"], Value::Null);
    assert_eq!(page["visit_open"], true);
    let text = page.to_string();
    assert!(!text.contains("jonas") && !text.contains("Jonas"), "{text}");
    ctx.close().await;
}

#[tokio::test]
async fn a_lapsed_nachweis_refuses_the_submission_and_leaves_the_visit_open() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.clone(), road.jobs[0]);
    let visit = ctx.start(&key, job).await;
    let (old, new) = sharp_photos(&ctx, &key, visit).await;

    // The service starts again with a directory in which Jonas' Nachweis has ended.
    let options = Options {
        data_dir: common::data_dir_with("firms/elektro-meier.toml", |text| {
            text.replace(
                "valid_from = 2024-02-01",
                "valid_from = 2024-02-01\n  valid_until = 2026-11-18",
            )
        }),
        ..Options::default()
    };
    let mut config = common::config(&options, "postgres://unused");
    config.blob_dir.clone_from(&ctx.state.config.blob_dir);
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    let ctx = Ctx {
        app: fieldlinkd::router(restarted.clone()),
        state: restarted,
        ..ctx
    };
    let refused = submit(&ctx, &key, visit, &evidence(&old, &new)).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text());
    let refused = refused.json();
    assert_eq!(refused["code"], "not-eligible");
    assert_eq!(refused["faults"][0]["field"], "/person");
    assert_eq!(refused["faults"][0]["code"], "nachweis-expired");
    assert_eq!(states(&ctx, job).await, placed_with(&["open"]));
    assert!(of_type(&ctx, catalog::JOB_SUBMITTED).await.is_empty());
    // He can still say that it did not work out.
    let ended = outcome(
        &ctx,
        &key,
        visit,
        json!({ "outcome": "aborted", "reason": "material-missing", "note": null, "photo": null }),
    )
    .await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
    ctx.close().await;
}

#[tokio::test]
async fn two_identical_submissions_at_once_give_one_result_and_one_event() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let visit = ctx.start(key, job).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    let body = evidence(&old, &new);
    let (a, b, c) = tokio::join!(
        submit(&ctx, key, visit, &body),
        submit(&ctx, key, visit, &body),
        submit(&ctx, key, visit, &body)
    );
    for answer in [&a, &b, &c] {
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        assert_eq!(answer.json(), a.json());
    }
    let results: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM result")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(results, 1);
    assert_eq!(of_type(&ctx, catalog::JOB_SUBMITTED).await.len(), 1);
    let history: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM job_history WHERE cause = 'submitted'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(history, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_failure_after_the_state_change_leaves_nothing() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let visit = ctx.start(key, job).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    // A result is stored once: one that is already there makes the storing fail,
    // after the visit and the job were changed in the same transaction.
    sqlx::query(
        "INSERT INTO result (job_id, visit_id, shape, document, digest, created_at)
         VALUES ($1, $2, 'device-change.v1', '{}', 'sha256:00', $3)",
    )
    .bind(job)
    .bind(visit)
    .bind(ctx.state.clock.now())
    .execute(&ctx.pool)
    .await
    .unwrap();
    let before = (events(&ctx).await.len(), ctx.count("job_history").await);

    let failed = submit(&ctx, key, visit, &evidence(&old, &new)).await;
    assert_eq!(
        failed.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        failed.text()
    );
    assert_eq!(failed.json()["code"], "internal");
    assert_eq!(states(&ctx, job).await, placed_with(&["open"]));
    assert_eq!(
        (events(&ctx).await.len(), ctx.count("job_history").await),
        before
    );
    let kept: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM assignment), (SELECT COUNT(*) FROM photo),
                (SELECT COUNT(*) FROM job_flag)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(kept, (1, 2, 0));
    let outcome_fails = outcome(
        &ctx,
        key,
        visit,
        json!({ "outcome": "finding", "reason": "unsafe", "note": null, "photo": null }),
    )
    .await;
    assert_eq!(outcome_fails.status, StatusCode::UNPROCESSABLE_ENTITY);
    ctx.close().await;
}

#[tokio::test]
async fn every_outcome_names_who_is_responsible_and_asks_for_what_it_needs() {
    let Some(ctx) = ctx().await else { return };
    let table = [
        ("no-access", Some("room-locked"), "customer", "Kunde"),
        ("no-access", Some("meter-blocked"), "customer", "Kunde"),
        ("no-access", Some("access-refused"), "customer", "Kunde"),
        ("nobody-home", None, "nobody", "niemand"),
        (
            "finding",
            Some("cabinet-not-compliant"),
            "customer",
            "Kunde",
        ),
        ("finding", Some("installation-damaged"), "nobody", "niemand"),
        ("finding", Some("wrong-device"), "client", "Auftraggeber"),
        ("finding", Some("unsafe"), "nobody", "niemand"),
        ("aborted", Some("material-missing"), "firm", "Firma"),
        ("aborted", Some("other"), "firm", "Firma"),
    ];
    let road = road(&ctx, table.len()).await;
    let key = road.key.as_str();
    for ((code, reason, party, label), job) in table.into_iter().zip(&road.jobs) {
        let visit = ctx.start(key, *job).await;
        let needs_photo = matches!(code, "no-access" | "finding");
        let needs_note = reason == Some("other");
        let fields = |answer: &common::Answer| -> Vec<String> {
            assert_eq!(
                answer.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{}",
                answer.text()
            );
            assert_eq!(answer.json()["code"], "invalid-input");
            let faults = answer.json()["faults"].as_array().unwrap().clone();
            faults
                .iter()
                .map(|fault| fault["field"].as_str().unwrap().to_owned())
                .collect()
        };
        // Bare: what is required is demanded, each by its field.
        let bare = json!({ "outcome": code, "reason": reason, "note": null, "photo": null });
        let mut expected = Vec::new();
        if needs_note {
            expected.push("/note".to_owned());
        }
        if needs_photo {
            expected.push("/photo".to_owned());
        }
        if !expected.is_empty() {
            let refused = outcome(&ctx, key, visit, bare.clone()).await;
            assert_eq!(fields(&refused), expected, "{code} {reason:?}");
        }
        // A photo of another capture, or of no upload, is none.
        let elsewhere = ctx.stored_photo(key, visit, "old-photo", "tuer.jpg").await;
        if needs_photo {
            let mut body = bare.clone();
            body["photo"] = json!(elsewhere);
            assert_eq!(fields(&outcome(&ctx, key, visit, body).await), ["/photo"]);
        }
        let photo = ctx.stored_photo(key, visit, "outcome", "tuer.jpg").await;
        let mut body = bare;
        body["photo"] = json!(photo);
        body["note"] = json!("Kellerschlüssel beim Nachbarn Zacharias");
        let ended = outcome(&ctx, key, visit, body.clone()).await;
        assert_eq!(
            ended.status,
            StatusCode::OK,
            "{code} {reason:?}: {}",
            ended.text()
        );
        let ended = ended.json();
        assert_eq!(ended["visit"]["state"], "failed");
        assert_eq!(ended["summary"]["title"], "Besuch beendet.");
        let lines = ended["summary"]["lines"].to_string();
        assert!(lines.contains(label), "{lines}");
        let stored: (
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT outcome, reason, party, note, outcome_photo FROM visit WHERE id = $1",
        )
        .bind(visit)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        assert_eq!(stored.0, code);
        assert_eq!(stored.1.as_deref(), reason);
        assert_eq!(stored.2, party, "{code} {reason:?}");
        assert_eq!(stored.4.as_deref(), Some(photo.as_str()));
        // „Befund vor Ort" ends the job at once; anything else leaves the second try.
        let (job_state, _) = states(&ctx, *job).await;
        assert_eq!(
            job_state,
            if code == "finding" {
                "failed"
            } else {
                "placed"
            }
        );
        assert_eq!(
            ended["job"]["state"],
            if code == "finding" { "failed" } else { "open" }
        );
        assert_eq!(ended["job"]["failed_visits"], 1);
        // The same body again is the same answer.
        let again = outcome(&ctx, key, visit, body).await;
        assert_eq!(again.json(), ended);
    }

    // What cannot be an ending at all.
    let spare = road.jobs[0];
    let visit = ctx.start(key, spare).await;
    for (body, field) in [
        (
            json!({ "outcome": "no-access", "reason": "unsafe", "note": null, "photo": null }),
            "/reason",
        ),
        (
            json!({ "outcome": "no-access", "reason": null, "note": null, "photo": null }),
            "/reason",
        ),
        (
            json!({ "outcome": "nobody-home", "reason": "other", "note": "x", "photo": null }),
            "/reason",
        ),
        (
            json!({ "outcome": "aborted", "reason": "material-missing", "note": "x".repeat(501), "photo": null }),
            "/note",
        ),
    ] {
        let refused = outcome(&ctx, key, visit, body).await;
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text()
        );
        assert_eq!(
            refused.json()["faults"][0]["field"],
            field,
            "{}",
            refused.text()
        );
    }
    let unreadable = outcome(
        &ctx,
        key,
        visit,
        json!({ "outcome": "done", "reason": null, "note": null, "photo": null }),
    )
    .await;
    assert_eq!(unreadable.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(states(&ctx, spare).await, placed_with(&["failed", "open"]));

    // The events say what happened and to whom it falls; the note stays inside.
    let failed = of_type(&ctx, catalog::VISIT_FAILED).await;
    assert_eq!(failed.len(), table.len());
    assert_eq!(
        failed[0]["outcome"],
        json!({ "code": "no-access", "label": "Kein Zugang" })
    );
    // The profile names the party by its code, the reason by the outcome's label.
    assert_eq!(failed[0]["responsible"], "customer");
    assert_eq!(failed[0]["status"], "failed");
    assert_eq!(failed[0]["final"], false);
    assert_eq!(failed[4]["final"], true);
    for (kind, data) in events(&ctx).await {
        let text = data.to_string();
        for personal in PERSONAL {
            assert!(!text.contains(personal), "{kind} holds {personal}");
        }
    }
    ctx.close().await;
}

#[tokio::test]
async fn the_last_attempt_fails_the_job_with_a_result_two_events_and_a_flag() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let no_access = |photo: &str| {
        json!({ "outcome": "no-access", "reason": "room-locked",
                "note": "Kellerschlüssel beim Nachbarn Zacharias", "photo": photo })
    };

    // The first „Kein Zugang": the job stays placed and his, with one failed visit.
    let first = ctx.start(key, job).await;
    let photo = ctx.stored_photo(key, first, "outcome", "tuer.jpg").await;
    let ended = outcome(&ctx, key, first, no_access(&photo)).await.json();
    assert_eq!(ended["job"]["state"], "open");
    let lines = ended["summary"]["lines"].as_array().unwrap();
    assert_eq!(
        lines.last(),
        Some(&json!({ "label": "Besuch", "value": "1 von 2" }))
    );
    assert_eq!(ended["summary"]["held"], false);
    assert_eq!(states(&ctx, job).await, placed_with(&["failed"]));
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assignment")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(assigned, 1);
    assert_eq!(
        ctx.get(&format!("/api/v1/jobs/{job}")).await["failed_visits"],
        1
    );
    assert!(of_type(&ctx, catalog::JOB_FAILED).await.is_empty());
    let none = ctx
        .with(
            COORDINATOR,
            "GET",
            &format!("/api/v1/jobs/{job}/result"),
            None,
        )
        .await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);

    // A visit taken back in between counts nothing.
    let back = ctx.start(key, job).await;
    ctx.with(
        key,
        "POST",
        &format!("/api/v1/field/visits/{back}/abandon"),
        Some(json!({})),
    )
    .await;

    // The second: the job has failed and goes back.
    let second = ctx.start(key, job).await;
    let attempt: i16 = sqlx::query_scalar("SELECT attempt FROM visit WHERE id = $1")
        .bind(second)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(attempt, 2);
    let photo = ctx.stored_photo(key, second, "outcome", "tuer.jpg").await;
    let ended = outcome(&ctx, key, second, no_access(&photo)).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());
    let ended = ended.json();
    assert_eq!(ended["job"]["state"], "failed");
    assert_eq!(ended["job"]["state_label"], "Kein Zugang");
    assert_eq!(ended["summary"]["held"], true);
    let (job_state, visits) = states(&ctx, job).await;
    assert_eq!(job_state, "failed");
    assert_eq!(visits, ["failed", "abandoned", "failed"]);
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assignment")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(assigned, 0);

    // Both events, the visit's before the job's.
    let kinds: Vec<String> = events(&ctx)
        .await
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    let tail: Vec<&str> = kinds
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(String::as_str)
        .collect();
    assert_eq!(
        tail,
        [
            catalog::VISIT_FAILED,
            catalog::VISIT_FAILED,
            catalog::JOB_FAILED
        ]
    );
    let job_failed = &of_type(&ctx, catalog::JOB_FAILED).await[0];
    assert_eq!(job_failed["failed_visits"], 2);
    assert_eq!(job_failed["responsible"]["code"], "customer");
    let visit_failed = of_type(&ctx, catalog::VISIT_FAILED).await;
    assert_eq!(
        (&visit_failed[0]["final"], &visit_failed[1]["final"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(visit_failed[1]["attempt"], 2);
    for (kind, data) in events(&ctx).await {
        assert!(
            !data.to_string().contains("Zacharias"),
            "{kind} holds the note"
        );
    }

    // The result says how it failed, and the flag asks for a look.
    let result = ctx.get(&format!("/api/v1/jobs/{job}/result")).await;
    assert!(
        ctx.state.result_schemas["device-change.v1"].is_valid(&result),
        "{result}"
    );
    assert_eq!(result["outcome"], "failed");
    assert_eq!(result["visit"], Value::Null);
    assert_eq!(result["old_device"], Value::Null);
    let failed = result["failed_visits"].as_array().unwrap();
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[1]["attempt"], 2);
    assert_eq!(failed[1]["reason"]["code"], "room-locked");
    assert_eq!(failed[1]["photo"], photo);
    assert_eq!(
        job_failed["result"]["digest"],
        blobs::digest_of(result_bytes(&ctx, job).await.as_bytes())
    );
    let page = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    assert_eq!(page["state"], "failed");
    assert_eq!(page["flags"][0]["kind"], "job-failed");
    assert_eq!(
        page["flags"][0]["sentence"],
        "Der Auftrag ist gescheitert: Kein Zugang."
    );
    let inbox = ctx.get("/api/v1/inbox").await;
    let row = &inbox["items"][0];
    assert_eq!(row["kind"], "job-failed");
    assert_eq!(row["title"], "REF-QX-0 · Quastenflosserweg 12");
    assert_eq!(
        row["reason"],
        "Gescheitert nach 2 Besuchen: Kein Zugang. Verantwortlich: Kunde."
    );
    assert_eq!(row["action"]["kind"], "show-job");
    assert_eq!(page["visits"].as_array().unwrap().len(), 3);
    assert_eq!(page["visits"][0]["responsible"]["label"], "Kunde");
    assert_eq!(
        page["visits"][0]["note"],
        "Kellerschlüssel beim Nachbarn Zacharias"
    );
    assert!(page["visits"][0]["outcome_photo"]["digest"].is_string());

    // He sees it as done for today; he cannot begin it again.
    let again = ctx
        .with(
            key,
            "POST",
            &format!("/api/v1/field/jobs/{job}/visit"),
            Some(json!({})),
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    let day = ctx
        .with(key, "GET", "/api/v1/field/jobs", None)
        .await
        .json();
    assert_eq!(day["buildings"][0]["jobs"][0]["state"], "failed");
    ctx.close().await;
}

async fn result_bytes(ctx: &Ctx, job: Uuid) -> String {
    sqlx::query_scalar("SELECT document FROM result WHERE job_id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_cancel_and_a_start_at_the_same_moment_have_exactly_one_winner() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 12).await;
    let key = road.key.as_str();
    let (mut cancelled, mut started) = (0, 0);
    for job in &road.jobs {
        let address = format!("/api/v1/jobs/{job}/cancel");
        let cancel = ctx.call(
            "POST",
            &address,
            Some(json!({ "reason": "Kunde zieht um" })),
        );
        let path = format!("/api/v1/field/jobs/{job}/visit");
        let start = ctx.with(key, "POST", &path, Some(json!({})));
        let ((cancel, refusal), start) = tokio::join!(cancel, start);
        let (job_state, visits) = states(&ctx, *job).await;
        if cancel == StatusCode::OK {
            cancelled += 1;
            assert!(!start.status.is_success(), "both won: {}", start.text());
            assert_eq!((job_state.as_str(), visits.len()), ("cancelled", 0));
        } else {
            started += 1;
            assert_eq!(
                start.status,
                StatusCode::CREATED,
                "nobody won: {}",
                start.text()
            );
            assert_eq!(cancel, StatusCode::CONFLICT);
            assert_eq!(refusal["code"], "already-started");
            assert_eq!(job_state, "placed");
            assert_eq!(visits, ["open"]);
        }
    }
    assert_eq!(cancelled + started, road.jobs.len());
    ctx.close().await;
}

#[tokio::test]
async fn a_cancel_during_a_visit_names_the_instant_and_a_cancelled_job_leaves_field() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 2).await;
    let key = road.key.as_str();
    let visit = ctx.start(key, road.jobs[0]).await;
    let started: String = ctx
        .with(
            key,
            "GET",
            &format!("/api/v1/field/jobs/{}", road.jobs[0]),
            None,
        )
        .await
        .json()["visit"]["started_at"]
        .as_str()
        .unwrap()
        .to_owned();
    let cancel = |job: Uuid| {
        let ctx = &ctx;
        async move {
            let address = format!("/api/v1/jobs/{job}/cancel");
            let body = json!({ "reason": "Kunde zieht um" });
            ctx.call("POST", &address, Some(body)).await
        }
    };
    let (status, refused) = cancel(road.jobs[0]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "already-started");
    assert_eq!(refused["started_at"], started);
    assert!(
        refused["detail"]
            .as_str()
            .unwrap()
            .contains("19.11.2026, 08:0"),
        "{refused}"
    );
    assert_eq!(states(&ctx, road.jobs[0]).await, placed_with(&["open"]));

    // Once the visit is taken back the cancel goes through.
    ctx.with(
        key,
        "POST",
        &format!("/api/v1/field/visits/{visit}/abandon"),
        Some(json!({})),
    )
    .await;
    for job in &road.jobs {
        let (status, body) = cancel(*job).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let assigned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assignment")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(assigned, 0);
    let day = ctx
        .with(key, "GET", "/api/v1/field/jobs", None)
        .await
        .json();
    assert_eq!(day["buildings"], json!([]));
    let gone = ctx
        .with(
            key,
            "GET",
            &format!("/api/v1/field/jobs/{}", road.jobs[1]),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    ctx.close().await;
}

#[tokio::test]
async fn a_visit_does_not_begin_before_the_jobs_earliest_day() {
    let Some(ctx) = ctx().await else { return };
    // The contract's document: not before 1 December, and today is 19 November.
    let made = ctx
        .post(
            "/api/v1/jobs",
            json!({ "documents": [document("REF-EARLY")] }),
        )
        .await;
    ctx.take(made["packages"][0]["id"].as_str().unwrap()).await;
    let (key, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let job: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'REF-EARLY'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    // Whatever day it is assigned for: the job's own day holds on site.
    for day in [TODAY, "2026-12-01"] {
        ctx.assign(monteur, &[job], day).await;
        let path = format!("/api/v1/field/jobs/{job}/visit");
        let early = ctx.with(&key, "POST", &path, Some(json!({}))).await;
        assert_eq!(
            early.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            early.text()
        );
        assert_eq!(early.json()["code"], "invalid-input");
        assert_eq!(
            early.json()["detail"],
            "Dieser Auftrag darf erst ab dem 01.12.2026 ausgeführt werden."
        );
        assert_eq!(early.json()["faults"][0]["field"], "/day");
        assert_eq!(early.json()["faults"][0]["code"], "before-not-before");
        let shown = ctx
            .with(&key, "GET", &format!("/api/v1/field/jobs/{job}"), None)
            .await
            .json();
        assert_eq!(shown["not_before"], "2026-12-01");
        assert_eq!(shown["rework"], serde_json::Value::Null);
    }
    assert_eq!(states(&ctx, job).await, placed_with(&[]));
    let until = time::Duration::days(12);
    ctx.state.clock.advance(&ctx.pool, until).await.unwrap();
    ctx.start(&key, job).await;
    ctx.close().await;
}

#[tokio::test]
async fn a_request_sent_again_gets_its_answer_on_another_day_and_after_the_job_moved() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 2).await;
    let key = road.key.as_str();

    // A submission, sent again after midnight.
    let visit = ctx.start(key, road.jobs[0]).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    let body = evidence(&old, &new);
    let first = submit(&ctx, key, visit, &body).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    let hours = time::Duration::hours(17);
    ctx.state.clock.advance(&ctx.pool, hours).await.unwrap();
    let again = submit(&ctx, key, visit, &body).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json()["visit"], first.json()["visit"]);
    assert_eq!(again.json()["job"]["state"], "done");
    assert_eq!(of_type(&ctx, catalog::JOB_SUBMITTED).await.len(), 1);

    // An outcome that leaves the job with the firm, sent again after the office
    // gave the job to somebody else.
    let visit = ctx.start(key, road.jobs[1]).await;
    let nobody = json!({ "outcome": "nobody-home", "reason": null, "note": null, "photo": null });
    let first = outcome(&ctx, key, visit, nobody.clone()).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    let (_, kemal, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    ctx.assign(kemal, &road.jobs[1..], TODAY).await;
    let again = outcome(&ctx, key, visit, nobody).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(again.json()["visit"], first.json()["visit"]);
    assert_eq!(
        again.json()["summary"]["lines"],
        first.json()["summary"]["lines"]
    );
    assert_eq!(of_type(&ctx, catalog::VISIT_FAILED).await.len(), 1);
    ctx.close().await;
}

#[tokio::test]
async fn another_monteurs_visit_is_as_unknown_as_one_that_does_not_exist() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let visit = ctx.start(&road.key, road.jobs[0]).await;
    let (kemal, _, _) = ctx.monteur_key(FIRM, "kemal-aydin").await;
    let unknown = Uuid::now_v7();
    let nobody = json!({ "outcome": "nobody-home", "reason": null, "note": null, "photo": null });
    let evidence = evidence("sha256:00", "sha256:00");
    for (method, action, body) in [
        ("POST", "submit", Some(evidence)),
        ("POST", "outcome", Some(nobody)),
        ("POST", "abandon", Some(json!({}))),
    ] {
        let at = |id: Uuid| format!("/api/v1/field/visits/{id}/{action}");
        let his = ctx.with(&kemal, method, &at(visit), body.clone()).await;
        let none = ctx.with(&kemal, method, &at(unknown), body).await;
        assert_eq!(his.status, StatusCode::NOT_FOUND, "{action}");
        assert_eq!(
            (his.status, his.json()),
            (none.status, none.json()),
            "{action}"
        );
    }
    let picture = || common::photo("alt-zaehler.jpg");
    let his = ctx.put_photo(&kemal, visit, "old-photo", picture()).await;
    let none = ctx.put_photo(&kemal, unknown, "old-photo", picture()).await;
    assert_eq!(his.status, StatusCode::NOT_FOUND);
    assert_eq!((his.status, his.json()), (none.status, none.json()));
    assert_eq!(states(&ctx, road.jobs[0]).await, placed_with(&["open"]));
    let photos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM photo")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(photos, 0);
    ctx.close().await;
}

#[tokio::test]
async fn a_photo_of_another_visit_is_no_evidence() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 2).await;
    let key = road.key.as_str();
    let one = ctx.start(key, road.jobs[0]).await;
    let (old_of_one, _) = sharp_photos(&ctx, key, one).await;
    let two = ctx.start(key, road.jobs[1]).await;
    let new = ctx
        .stored_photo(key, two, "new-photo", "neu-zaehler.jpg")
        .await;
    // The digest names a photo of his, of the same capture, of another visit.
    let refused = submit(&ctx, key, two, &evidence(&old_of_one, &new)).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.json()["code"], "not-complete");
    let faults = refused.json()["faults"].clone();
    assert_eq!(faults.as_array().unwrap().len(), 1, "{faults}");
    assert_eq!(
        (&faults[0]["field"], &faults[0]["code"]),
        (&json!("/captures/old-photo"), &json!("missing"))
    );
    assert_eq!(states(&ctx, road.jobs[1]).await, placed_with(&["open"]));
    assert!(of_type(&ctx, catalog::JOB_SUBMITTED).await.is_empty());
    ctx.close().await;
}

#[tokio::test]
async fn text_that_reads_like_a_statement_is_stored_and_read_as_text() {
    const TEXT: &str = "'; DROP TABLE visit; --";
    let names = Names::with(&[("hooks.example.com", &[&["93.184.215.14"]])]);
    let options = Options {
        lookup: Some(names),
        ..Options::default()
    };
    let Some(ctx) = ctx_with(options).await else {
        return;
    };
    let road = road(&ctx, 2).await;
    let key = road.key.as_str();

    // As the typed serial of the new meter and as the note to a kept photo.
    let visit = ctx.start(key, road.jobs[0]).await;
    let old = ctx
        .stored_photo(key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let mut blurred = String::new();
    for shade in [110, 120, 130] {
        let answer = ctx
            .put_photo(key, visit, "new-photo", common::blurred(shade))
            .await;
        blurred = answer.json()["digest"].as_str().unwrap().to_owned();
    }
    let mut body = evidence(&old, &blurred);
    body["captures"]["new-serial"] = json!({ "kind": "scan", "value": TEXT, "entered": "typed" });
    body["captures"]["new-photo"]["kept"] = json!({ "reason": "other", "note": TEXT });
    let done = submit(&ctx, key, visit, &body).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());

    // As the note to an outcome.
    let visit = ctx.start(key, road.jobs[1]).await;
    let aborted = json!({ "outcome": "aborted", "reason": "other", "note": TEXT, "photo": null });
    let ended = outcome(&ctx, key, visit, aborted).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.text());

    // As the name of a subscription.
    common::subscribe(&ctx, TEXT, "https://hooks.example.com/in", &[filter::ALL]).await;

    let page = ctx.get(&format!("/api/v1/jobs/{}", road.jobs[0])).await;
    let captures = page["visits"][0]["captures"].as_array().unwrap();
    let of = |id: &str| {
        captures
            .iter()
            .find(|c| c["capture"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(of("new-serial")["scan"]["raw"], TEXT);
    assert_eq!(of("new-photo")["photo"]["kept"]["note"], TEXT);
    let result = ctx
        .get(&format!("/api/v1/jobs/{}/result", road.jobs[0]))
        .await;
    assert_eq!(result["new_device"]["scan"]["raw"], TEXT);
    let failed = ctx.get(&format!("/api/v1/jobs/{}", road.jobs[1])).await;
    assert_eq!(failed["visits"][0]["note"], TEXT);
    let subscriptions = ctx.get("/api/v1/subscriptions").await;
    assert_eq!(subscriptions["items"][0]["name"], TEXT);

    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM visit), (SELECT COUNT(*) FROM job),
                (SELECT COUNT(*) FROM subscription), (SELECT COUNT(*) FROM result)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2, 1, 1));
    ctx.close().await;
}

#[tokio::test]
async fn a_firm_reads_a_photo_as_long_as_it_reads_the_job() {
    let Some(ctx) = ctx().await else { return };
    let road = road(&ctx, 1).await;
    let (key, job) = (road.key.as_str(), road.jobs[0]);
    let firm = ctx.mailed_firm_key().await;
    let visit = ctx.start(key, job).await;
    let (old, new) = sharp_photos(&ctx, key, visit).await;
    let done = submit(&ctx, key, visit, &evidence(&old, &new)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    let page = format!("/api/v1/firm/jobs/{job}");
    let photo = |job: Uuid| format!("/api/v1/firm/jobs/{job}/photos/{old}");
    for path in [&page, &photo(job)] {
        let shown = ctx.with(&firm, "GET", path, None).await;
        assert_eq!(shown.status, StatusCode::OK, "{path}");
    }
    // Fourteen days after its end the job leaves the workspace, and its photos with it.
    let days = time::Duration::days(15);
    ctx.state.clock.advance(&ctx.pool, days).await.unwrap();
    let unknown = ctx.with(&firm, "GET", &photo(Uuid::now_v7()), None).await;
    for path in [&page, &photo(job)] {
        let gone = ctx.with(&firm, "GET", path, None).await;
        assert_eq!(gone.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(gone.bytes, unknown.bytes, "{path}");
    }
    // The Auftraggeber's evidence stays.
    let desk = format!("/api/v1/jobs/{job}/photos/{old}");
    let kept = ctx.with(COORDINATOR, "GET", &desk, None).await;
    assert_eq!(kept.status, StatusCode::OK);
    ctx.close().await;
}
