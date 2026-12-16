//! The Auftraggeber's own appointment: stated with a revision of its own, restated,
//! repeated and raced; the firm staffs the day and cannot move it.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, Ctx, Options, PUBLIC_URL, SYSTEM, bearer, catalog};
use serde_json::{Value, json};
use uuid::Uuid;

const ASSIGN: &str = "/api/v1/firm/assignments";
const FIRM: &str = "elektro-meier";
const PERSON: &str = "jonas-keller";

async fn field_work() -> Option<Ctx> {
    common::ctx_with(Options {
        catalog_dir: common::repo().join("catalog/example-field-work"),
        data_dir: common::repo().join("examples/field-work"),
        ..Options::default()
    })
    .await
}

fn fixture(name: &str) -> Value {
    serde_json::from_slice(
        &std::fs::read(common::repo().join("examples/field-work").join(name)).unwrap(),
    )
    .unwrap()
}

/// Brings the documents in and, when `take`, lets the firm take their packages.
async fn intake(ctx: &Ctx, documents: Vec<Value>, take: bool) {
    let answer = ctx
        .post("/api/v1/jobs", json!({ "documents": documents }))
        .await;
    if take {
        for package in answer["packages"].as_array().unwrap() {
            ctx.take(package["id"].as_str().unwrap()).await;
        }
    }
}

fn days_after(ctx: &Ctx, days: u16) -> String {
    ctx.state.today().plus_days(days).unwrap().iso()
}

async fn state(ctx: &Ctx, token: &str, job: Uuid, body: Value) -> common::Answer {
    ctx.request(
        "PUT",
        &format!("/api/v1/jobs/{job}/appointment"),
        &[bearer(token)],
        Some(body),
    )
    .await
}

async fn scheduled(ctx: &Ctx, reference: &str) -> Vec<Value> {
    let page = ctx
        .get(&format!("/api/v1/events?subject={reference}&limit=500"))
        .await;
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["type"] == catalog::VISIT_SCHEDULED)
        .cloned()
        .collect()
}

async fn history_len(ctx: &Ctx, job: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM job_history WHERE job_id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_restated_window_moves_the_plan_and_publishes_once_per_revision() {
    let Some(ctx) = field_work().await else {
        return;
    };
    intake(&ctx, vec![fixture("telco-repair.json")], true).await;
    let job = ctx.job_of("W-001").await;
    let office = ctx.mailed_firm_key().await;
    let first = days_after(&ctx, 3);
    let second = days_after(&ctx, 5);

    // Revision 1 from the Desk: the job has the window, one event names basis and revision.
    let stated = state(
        &ctx,
        COORDINATOR,
        job,
        json!({ "revision": 1, "day": first, "from": "09:00", "until": "11:00" }),
    )
    .await;
    assert_eq!(stated.status, StatusCode::OK, "{}", stated.text());
    assert_eq!(
        stated.json()["agreed"],
        json!({ "on": first, "from": "09:00", "until": "11:00", "half_day": null,
                "basis": "client", "revision": 1, "alternative": null })
    );
    assert_eq!(
        stated.json()["policy"]["policy"],
        "client",
        "the Desk knows whose appointment it is"
    );

    // The firm staffs that day; it cannot agree, announce or plan another.
    let staffed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": first, "jobs": [job] })),
        )
        .await;
    assert_eq!(staffed.status, StatusCode::OK, "{}", staffed.text());
    let elsewhere = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": second, "jobs": [job] })),
        )
        .await;
    assert_eq!(elsewhere.json()["faults"][0]["code"], "agreed-elsewhere");
    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": first, "jobs": [job],
                         "agreed": { "from": "08:00", "until": "10:00" } })),
        )
        .await;
    assert_eq!(
        agreed.json()["faults"][0]["code"],
        "client-owned",
        "{}",
        agreed.text()
    );
    let announced = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": days_after(&ctx, 20), "jobs": [job],
                         "announced": { "from": "09:00", "until": "11:00",
                                        "alternative": { "day": days_after(&ctx, 21), "from": "09:00", "until": "11:00", "places": 1 } } })),
        )
        .await;
    assert!(
        announced.json()["faults"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fault| fault["code"] == "client-owned"),
        "{}",
        announced.text()
    );
    assert_eq!(scheduled(&ctx, "W-001").await.len(), 1);

    // The household asks for another day: it lies with the Auftraggeber.
    let made = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/household-link"),
            &[bearer(COORDINATOR)],
            Some(json!({})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text());
    let key = made.json()["url"]
        .as_str()
        .unwrap()
        .strip_prefix(&format!("{PUBLIC_URL}/t/"))
        .unwrap()
        .to_owned();
    let page = ctx
        .request("GET", &format!("/api/v1/household/{key}"), &[], None)
        .await
        .json();
    assert_eq!(page["client_owned"], true);
    let choosable = page["choosable"][1].as_str().unwrap().to_owned();
    let wished = ctx
        .request(
            "POST",
            &format!("/api/v1/household/{key}/day-request"),
            &[("sec-fetch-site", "same-origin".to_owned())],
            Some(json!({ "days": [choosable] })),
        )
        .await;
    assert_eq!(wished.status, StatusCode::OK, "{}", wished.text());
    assert_eq!(
        wished.json()["agreed"]["on"],
        first,
        "the current appointment stands"
    );

    // Revision 2 from the client's system: replaces, moves the Monteur, closes the wish.
    let restated = state(
        &ctx,
        SYSTEM,
        job,
        json!({ "revision": 2, "day": second, "from": "13:00", "until": "15:00" }),
    )
    .await;
    assert_eq!(restated.status, StatusCode::OK, "{}", restated.text());
    assert_eq!(restated.json()["agreed"]["revision"], 2);
    assert!(restated.json()["day_request"].is_null());
    let planned: time::Date = sqlx::query_scalar("SELECT day FROM assignment WHERE job_id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(planned.to_string(), second);
    let events = scheduled(&ctx, "W-001").await;
    assert_eq!(events.len(), 2);
    let latest = &events[1]["data"];
    assert_eq!(
        (&latest["on"]["date"], &latest["from"], &latest["until"]),
        (&json!(second), &json!("13:00"), &json!("15:00"))
    );
    assert_eq!(latest["performer"], "Elektro Meier GmbH");
    assert_eq!(
        latest["extensions"]["de.fieldlink"],
        json!({ "job_id": job, "firm": FIRM, "basis": "client", "revision": 2 }),
        "no wish, no person: job, firm, basis and revision only"
    );
    assert!(!events[1].to_string().contains(&choosable));
    assert_eq!(events[1]["authtype"], "service_account");

    // The same revision again changes nothing; an older or a different one is stale.
    let written = history_len(&ctx, job).await;
    let again = state(
        &ctx,
        SYSTEM,
        job,
        json!({ "revision": 2, "day": second, "from": "13:00", "until": "15:00" }),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert_eq!(history_len(&ctx, job).await, written);
    assert_eq!(scheduled(&ctx, "W-001").await.len(), 2);
    for stale in [
        json!({ "revision": 2, "day": second, "from": "14:00", "until": "16:00" }),
        json!({ "revision": 1, "day": first, "from": "09:00", "until": "11:00" }),
    ] {
        let refused = state(&ctx, SYSTEM, job, stale).await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text());
        assert_eq!(refused.json()["code"], "conflict");
        assert!(
            refused.json()["detail"]
                .as_str()
                .unwrap()
                .contains("Stand 2")
        );
    }
    assert_eq!(history_len(&ctx, job).await, written);

    // The type takes only a window; a past day is no appointment.
    let half = state(
        &ctx,
        SYSTEM,
        job,
        json!({ "revision": 3, "day": second, "half_day": "morning" }),
    )
    .await;
    assert_eq!(half.json()["faults"][0]["code"], "window-required");
    let past = state(
        &ctx,
        SYSTEM,
        job,
        json!({ "revision": 3, "day": "2026-11-18", "from": "09:00", "until": "11:00" }),
    )
    .await;
    assert_eq!(past.json()["faults"][0]["code"], "past");

    // Only the Auftraggeber states it.
    let firm = ctx
        .request(
            "PUT",
            &format!("/api/v1/jobs/{job}/appointment"),
            &[bearer(&office)],
            Some(json!({ "revision": 3, "day": second })),
        )
        .await;
    assert_eq!(firm.status, StatusCode::FORBIDDEN, "{}", firm.text());
    let nobody = ctx
        .request(
            "PUT",
            &format!("/api/v1/jobs/{job}/appointment"),
            &[],
            Some(json!({ "revision": 3, "day": second })),
        )
        .await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);

    // Who stated what stays in the history.
    let page = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    let stated: Vec<&Value> = page["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["cause"] == "client-stated")
        .collect();
    assert_eq!(stated.len(), 2);
    assert_eq!(stated[0]["by"]["kind"], "coordinator");
    assert_eq!(stated[1]["by"]["kind"], "system");
    let revisions: Vec<Value> = sqlx::query_scalar(
        "SELECT detail -> 'revision' FROM job_history WHERE job_id = $1 AND cause = 'client-stated'
         ORDER BY seq",
    )
    .bind(job)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(revisions, vec![json!(1), json!(2)]);

    // A receiver replays the events in sequence, with a duplicate and in reverse
    // arrival, and arrives where the Desk is.
    let mut arrived = scheduled(&ctx, "W-001").await;
    arrived.push(arrived[0].clone());
    arrived.reverse();
    arrived.sort_by_key(|event| event["sequence"].as_str().unwrap().to_owned());
    let effective = &arrived.last().unwrap()["data"];
    assert_eq!(effective["on"]["date"], page["agreed"]["on"]);
    assert_eq!(effective["from"], page["agreed"]["from"]);
    assert_eq!(
        effective["extensions"]["de.fieldlink"]["revision"],
        page["agreed"]["revision"]
    );

    // A visit under way keeps its day.
    ctx.clock_to(&format!("{second}T08:00:00+01:00")).await;
    let (key, _, _) = ctx.monteur_key(FIRM, PERSON).await;
    ctx.start(&key, job).await;
    let under_way = state(
        &ctx,
        SYSTEM,
        job,
        json!({ "revision": 3, "day": days_after(&ctx, 2), "from": "09:00", "until": "11:00" }),
    )
    .await;
    assert_eq!(
        under_way.status,
        StatusCode::CONFLICT,
        "{}",
        under_way.text()
    );
    assert_eq!(under_way.json()["code"], "wrong-state");
    ctx.close().await;
}

#[tokio::test]
async fn of_twenty_statements_of_one_revision_one_is_stored() {
    let Some(ctx) = field_work().await else {
        return;
    };
    intake(&ctx, vec![fixture("telco-repair.json")], true).await;
    let job = ctx.job_of("W-001").await;
    let day = days_after(&ctx, 4);
    let answers = futures_all(&ctx, job, &day).await;
    let stored = answers
        .iter()
        .filter(|status| **status == StatusCode::OK)
        .count();
    assert_eq!(stored, 1, "{answers:?}");
    assert!(
        answers
            .iter()
            .all(|status| *status == StatusCode::OK || *status == StatusCode::CONFLICT)
    );
    assert_eq!(scheduled(&ctx, "W-001").await.len(), 1);
    ctx.close().await;
}

/// Twenty statements of revision 1, each with its own window, at the same moment.
async fn futures_all(ctx: &Ctx, job: Uuid, day: &str) -> Vec<StatusCode> {
    let calls = (0..20).map(|minute| {
        let body = json!({ "revision": 1, "day": day,
                           "from": format!("09:{minute:02}"), "until": "12:00" });
        async move { state(ctx, SYSTEM, job, body).await.status }
    });
    let mut answers = Vec::new();
    for answer in futures_join(calls.collect()).await {
        answers.push(answer);
    }
    answers
}

async fn futures_join<F: std::future::Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut futures: Vec<_> = futures.into_iter().map(Box::pin).map(Some).collect();
    let mut answers: Vec<Option<F::Output>> = futures.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (slot, answer) in futures.iter_mut().zip(answers.iter_mut()) {
            if let Some(future) = slot
                && let std::task::Poll::Ready(value) = future.as_mut().poll(cx)
            {
                *answer = Some(value);
                *slot = None;
            }
        }
        if futures.iter().all(Option::is_none) {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    answers.into_iter().map(Option::unwrap).collect()
}

#[tokio::test]
async fn a_statement_needs_a_client_type_and_an_open_job() {
    let Some(ctx) = field_work().await else {
        return;
    };
    intake(
        &ctx,
        vec![
            fixture("telco-repair.json"),
            fixture("site-inspection.json"),
        ],
        false,
    )
    .await;
    let repair = ctx.job_of("W-001").await;
    let inspection = ctx.job_of("I-001").await;
    let day = days_after(&ctx, 3);
    let window = json!({ "revision": 1, "day": day, "from": "09:00", "until": "11:00" });

    // Before any firm took it: stored, and the event names no performer.
    let stated = state(&ctx, COORDINATOR, repair, window.clone()).await;
    assert_eq!(stated.status, StatusCode::OK, "{}", stated.text());
    let events = scheduled(&ctx, "W-001").await;
    assert_eq!(events.len(), 1);
    assert!(events[0]["data"].get("performer").is_none());
    assert_eq!(
        events[0]["data"]["extensions"]["de.fieldlink"]["firm"],
        Value::Null,
        "{}",
        events[0]
    );
    assert_eq!(events[0]["authtype"], "user");

    // Work whose appointment is not the Auftraggeber's.
    let other = state(&ctx, COORDINATOR, inspection, window.clone()).await;
    assert_eq!(other.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(other.json()["faults"][0]["code"], "not-client-owned");

    // A cancelled job calls the stated day off and takes no other.
    let cancelled = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{repair}/cancel"),
            &[bearer(COORDINATOR)],
            Some(json!({ "reason": "Kunde hat abgesagt" })),
        )
        .await;
    assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.text());
    let next = state(
        &ctx,
        COORDINATOR,
        repair,
        json!({ "revision": 2, "day": day, "from": "10:00", "until": "12:00" }),
    )
    .await;
    assert_eq!(next.status, StatusCode::CONFLICT);
    assert_eq!(next.json()["code"], "wrong-state");
    ctx.close().await;
}
