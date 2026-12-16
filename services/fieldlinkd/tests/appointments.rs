//! Appointment policies on the road: a job type without appointment, and the gMSB's
//! written announcement with an Ersatztermin that households take, one place at a time.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

use axum::http::StatusCode;
use common::{COORDINATOR, Options, PUBLIC_URL, bearer, catalog, ctx};
use fieldlink_core::Date;
use serde_json::{Value, json};
use uuid::Uuid;

const ASSIGN: &str = "/api/v1/firm/assignments";
const PERSON: &str = "jonas-keller";

/// Runs every future at once and returns their answers in order.
async fn join_all<T>(futures: Vec<Pin<Box<dyn Future<Output = T> + '_>>>) -> Vec<T> {
    let mut futures: Vec<_> = futures.into_iter().map(Some).collect();
    let mut answers: Vec<Option<T>> = futures.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (slot, answer) in futures.iter_mut().zip(answers.iter_mut()) {
            if let Some(future) = slot
                && let Poll::Ready(value) = future.as_mut().poll(cx)
            {
                *answer = Some(value);
                *slot = None;
            }
        }
        if futures.iter().all(Option::is_none) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    answers.into_iter().map(Option::unwrap).collect()
}

fn days_after(ctx: &common::Ctx, days: u16) -> String {
    ctx.state.today().plus_days(days).unwrap().iso()
}

fn announcement(day: &str, jobs: &[Uuid], alternative: &str, places: u16) -> Value {
    json!({
        "person": PERSON, "day": day, "jobs": jobs,
        "announced": { "half_day": "morning",
                       "alternative": { "day": alternative, "half_day": "afternoon", "places": places } }
    })
}

async fn link(ctx: &common::Ctx, job: Uuid) -> String {
    let made = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/household-link"),
            &[bearer(COORDINATOR)],
            Some(json!({})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text());
    let url = made.json()["url"].as_str().unwrap().to_owned();
    url.strip_prefix(&format!("{PUBLIC_URL}/t/"))
        .unwrap()
        .to_owned()
}

async fn take(ctx: &common::Ctx, key: &str) -> common::Answer {
    ctx.request(
        "POST",
        &format!("/api/v1/household/{key}/alternative"),
        &[("sec-fetch-site", "same-origin".to_owned())],
        Some(json!({})),
    )
    .await
}

async fn page(ctx: &common::Ctx, key: &str) -> Value {
    ctx.request("GET", &format!("/api/v1/household/{key}"), &[], None)
        .await
        .json()
}

async fn scheduled(ctx: &common::Ctx, reference: &str) -> Vec<Value> {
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

async fn reference(ctx: &common::Ctx, job: Uuid) -> String {
    sqlx::query_scalar("SELECT reference FROM job WHERE id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_announcement_runs_two_weeks_ahead_and_offers_another_day() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let jobs = [road.job];
    let today = ctx.state.today();

    // Thirteen days ahead: refused, naming the first permitted day once.
    let early = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(
                &days_after(&ctx, 13),
                &jobs,
                &days_after(&ctx, 20),
                1,
            )),
        )
        .await;
    assert_eq!(early.status, 422, "{}", early.text());
    let faults = early.json()["faults"].clone();
    assert_eq!(faults.as_array().unwrap().len(), 1, "{faults}");
    assert_eq!(
        (&faults[0]["field"], &faults[0]["code"]),
        (&json!("/day"), &json!("too-early"))
    );
    let earliest = today.plus_days(14).unwrap().german();
    assert!(
        faults[0]["sentence"].as_str().unwrap().contains(&earliest),
        "{faults}"
    );

    // The Ersatztermin needs the lead and another day; places at least one.
    let same = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(
                &days_after(&ctx, 14),
                &jobs,
                &days_after(&ctx, 14),
                0,
            )),
        )
        .await;
    assert_eq!(same.status, 422, "{}", same.text());
    let codes: Vec<(String, String)> = same.json()["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fault| {
            (
                fault["field"].as_str().unwrap().to_owned(),
                fault["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(
        codes.contains(&(
            "/announced/alternative/day".to_owned(),
            "same-day".to_owned()
        )),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(
            "/announced/alternative/places".to_owned(),
            "range".to_owned()
        )),
        "{codes:?}"
    );

    // Both an agreement and an announcement: refused.
    let mut both = announcement(&days_after(&ctx, 14), &jobs, &days_after(&ctx, 16), 1);
    both["agreed"] = json!({});
    let both = ctx.with(&office, "POST", ASSIGN, Some(both)).await;
    assert_eq!(
        both.json()["faults"][0]["code"],
        "one-of",
        "{}",
        both.text()
    );

    // Fourteen days: announced; the Desk and the event name basis and Ersatztermin.
    let (day, other) = (days_after(&ctx, 14), days_after(&ctx, 16));
    let done = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(&day, &jobs, &other, 1)),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["policy"]["policy"], "notice");
    assert_eq!(
        job["policy"]["earliest_announced"],
        json!(days_after(&ctx, 14))
    );
    assert_eq!(
        job["agreed"],
        json!({ "on": day, "from": null, "until": null, "half_day": "morning", "basis": "notice", "revision": null,
                "alternative": { "on": other, "from": null, "until": null, "half_day": "afternoon" } })
    );
    let events = scheduled(&ctx, "PM-4712").await;
    let extension = &events.last().unwrap()["data"]["extensions"]["de.fieldlink"];
    assert_eq!(extension["basis"], "notice");
    assert_eq!(
        extension["alternative"],
        json!({ "date": other, "half_day": "afternoon" })
    );
    assert!(extension.get("places").is_none(), "{extension}");
    let history = job["history"].as_array().unwrap();
    assert_eq!(history.last().unwrap()["cause"], "announced");

    // Consent needs no lead: agreeing tomorrow with the household is fine and ends the offer.
    let tomorrow = days_after(&ctx, 1);
    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": tomorrow, "jobs": jobs, "agreed": { "half_day": "morning" } })),
        )
        .await;
    assert_eq!(agreed.status, 200, "{}", agreed.text());
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["agreed"]["basis"], "agreed");
    assert_eq!(job["agreed"]["alternative"], Value::Null);
    let events = scheduled(&ctx, "PM-4712").await;
    let extension = &events.last().unwrap()["data"]["extensions"]["de.fieldlink"];
    assert_eq!(extension["basis"], "agreed");
    assert!(extension.get("alternative").is_none());
}

#[tokio::test]
async fn of_a_hundred_takes_at_once_one_gets_the_last_place() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let jobs: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM job WHERE state = 'placed' ORDER BY reference LIMIT 10")
            .fetch_all(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(jobs.len(), 10);
    let (day, other) = (days_after(&ctx, 15), days_after(&ctx, 17));
    let done = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(&day, &jobs, &other, 1)),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let mut keys = Vec::new();
    for job in &jobs {
        keys.push(link(&ctx, *job).await);
    }
    let page_before = page(&ctx, &keys[0]).await;
    assert_eq!(page_before["alternative"]["state"], "free");
    assert_eq!(
        page_before["alternative"]["take_until"],
        json!(days_after(&ctx, 14))
    );
    assert!(
        page_before["alternative"].get("places").is_none(),
        "{page_before}"
    );
    let events_before = ctx.count("event").await;

    // Every household ten times, all at once.
    let takes: Vec<Pin<Box<dyn Future<Output = common::Answer> + '_>>> = (0..100)
        .map(|n| Box::pin(take(&ctx, &keys[n % keys.len()])) as Pin<Box<dyn Future<Output = _>>>)
        .collect();
    let answers = join_all(takes).await;
    let winners: Vec<usize> = answers
        .iter()
        .enumerate()
        .filter(|(_, answer)| answer.status == StatusCode::OK)
        .map(|(n, _)| n % keys.len())
        .collect();
    let losers = answers
        .iter()
        .filter(|answer| answer.status == StatusCode::CONFLICT)
        .count();
    assert_eq!(
        winners.len() + losers,
        100,
        "only 200 and 409: {:?}",
        answers
            .iter()
            .map(|answer| (answer.status, answer.text()))
            .find(|(status, _)| *status != StatusCode::OK && *status != StatusCode::CONFLICT)
    );
    let winner = winners[0];
    assert!(
        winners.iter().all(|w| *w == winner),
        "one household: {winners:?}"
    );
    assert_eq!(ctx.count("event").await - events_before, 1, "one event");
    let winners_stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job WHERE took_alternative")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(winners_stored, 1);

    // The winner's day moved, with the Monteur's plan; the history names the household.
    let won = page(&ctx, &keys[winner]).await;
    assert_eq!(won["agreed"]["on"], json!(other));
    assert_eq!(won["agreed"]["basis"], "agreed");
    assert_eq!(won["alternative"]["state"], "taken");
    let assigned: time::Date = sqlx::query_scalar("SELECT day FROM assignment WHERE job_id = $1")
        .bind(jobs[winner])
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(fieldlinkd::state::domain_day(assigned).iso(), other);
    let history = ctx.get(&format!("/api/v1/jobs/{}", jobs[winner])).await["history"].clone();
    let entry = history.as_array().unwrap().last().unwrap().clone();
    assert_eq!(entry["cause"], "alternative-taken");
    assert_eq!(entry["by"]["kind"], "household", "{entry}");
    let event = scheduled(&ctx, &reference(&ctx, jobs[winner]).await).await;
    let data = &event.last().unwrap()["data"];
    assert_eq!(
        (&data["on"]["date"], &data["half_day"]),
        (&json!(other), &json!("afternoon"))
    );
    assert_eq!(data["extensions"]["de.fieldlink"]["basis"], "agreed");

    // A repeat writes nothing; a loser keeps the announced day and is told it is gone.
    let events = ctx.count("event").await;
    let entries = history.as_array().unwrap().len();
    let again = take(&ctx, &keys[winner]).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["agreed"]["on"], json!(other));
    assert_eq!(ctx.count("event").await, events);
    let after = ctx.get(&format!("/api/v1/jobs/{}", jobs[winner])).await["history"].clone();
    assert_eq!(after.as_array().unwrap().len(), entries);
    let loser = (winner + 1) % keys.len();
    let lost = page(&ctx, &keys[loser]).await;
    assert_eq!(lost["agreed"]["on"], json!(day));
    assert_eq!(lost["alternative"]["state"], "gone");
    assert!(lost["requestable"].as_bool().unwrap());
    let refused = take(&ctx, &keys[loser]).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(
        refused.json()["detail"]
            .as_str()
            .unwrap()
            .contains("vergeben")
    );

    // The firm sees its places; a cancel of the winner gives the place back.
    let listed = ctx
        .with(
            &office,
            "GET",
            &format!("/api/v1/firm/jobs/{}", jobs[loser]),
            None,
        )
        .await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(
        listed.json()["alternative_places"],
        json!({ "places": 1, "taken": 1 })
    );
    let cancelled = ctx
        .post(
            &format!("/api/v1/jobs/{}/cancel", jobs[winner]),
            json!({ "reason": "Kunde verzogen" }),
        )
        .await;
    assert_eq!(cancelled["state"], "cancelled", "{cancelled}");
    assert_eq!(
        page(&ctx, &keys[loser]).await["alternative"]["state"],
        "free"
    );
    let _ = road;
}

#[tokio::test]
async fn the_ersatztermin_ends_the_day_before_and_only_from_the_page() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let (day, other) = (days_after(&ctx, 14), days_after(&ctx, 16));
    let done = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(&day, &[road.job], &other, 1)),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let key = link(&ctx, road.job).await;

    // From another site or without a sign of origin: refused, nothing changes.
    let path = format!("/api/v1/household/{key}/alternative");
    for headers in [vec![("sec-fetch-site", "cross-site".to_owned())], vec![]] {
        let answer = ctx.request("POST", &path, &headers, Some(json!({}))).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{headers:?}");
    }

    // On the announced day the time is over.
    let at = format!("{day}T07:00:00+01:00");
    ctx.clock_to(&at).await;
    assert_eq!(page(&ctx, &key).await["alternative"]["state"], "gone");
    let late = take(&ctx, &key).await;
    assert_eq!(late.json()["code"], "wrong-state", "{}", late.text());
    let until = Date::parse(&day).unwrap().previous().unwrap().german();
    assert!(
        late.json()["detail"].as_str().unwrap().contains(&until),
        "{}",
        late.text()
    );
    let took: bool = sqlx::query_scalar("SELECT took_alternative FROM job WHERE id = $1")
        .bind(road.job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(!took);
}

#[tokio::test]
async fn a_policy_decides_every_path() {
    let options = Options {
        catalog_dir: common::repo().join("catalog/example-field-work"),
        data_dir: common::repo().join("examples/field-work"),
        ..Options::default()
    };
    let Some(ctx) = common::ctx_with(options).await else {
        return;
    };
    let fixture = |name: &str| -> Value {
        serde_json::from_slice(
            &std::fs::read(common::repo().join("examples/field-work").join(name)).unwrap(),
        )
        .unwrap()
    };
    let intake = ctx
        .post(
            "/api/v1/jobs",
            json!({"documents":[fixture("site-inspection.json")]}),
        )
        .await;
    for package in intake["packages"].as_array().unwrap() {
        ctx.take(package["id"].as_str().unwrap()).await;
    }
    let office = ctx.mailed_firm_key().await;
    let inspection = ctx.job_of("I-001").await;
    let day = days_after(&ctx, 2);
    let assign = |job: Uuid, agreed: Value| json!({ "person": PERSON, "day": day, "jobs": [job], "agreed": agreed });

    // No appointment: an agreement and an announcement are refused, a plain day is fine.
    let agreed = ctx
        .with(&office, "POST", ASSIGN, Some(assign(inspection, json!({}))))
        .await;
    assert_eq!(
        agreed.json()["faults"][0]["code"],
        "no-appointment",
        "{}",
        agreed.text()
    );
    let announced = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(announcement(
                &days_after(&ctx, 20),
                &[inspection],
                &days_after(&ctx, 21),
                1,
            )),
        )
        .await;
    assert_eq!(
        announced.json()["faults"][0]["code"],
        "no-appointment",
        "{}",
        announced.text()
    );
    let plain = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(json!({ "person": PERSON, "day": day, "jobs": [inspection] })),
        )
        .await;
    assert_eq!(plain.status, 200, "{}", plain.text());
    let link = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{inspection}/household-link"),
            &[bearer(COORDINATOR)],
            Some(json!({})),
        )
        .await;
    assert_eq!(link.status, StatusCode::CONFLICT, "{}", link.text());
    assert_eq!(link.json()["code"], "wrong-state");
    let job = ctx.get(&format!("/api/v1/jobs/{inspection}")).await;
    assert_eq!(
        job["policy"],
        json!({ "policy": "none", "window": false, "lead_days": null, "earliest_announced": null })
    );
    assert!(scheduled(&ctx, "I-001").await.is_empty());
}

#[tokio::test]
async fn an_announcement_made_again_offers_only_its_new_ersatztermin() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let day = days_after(&ctx, 14);
    let (first, second) = (days_after(&ctx, 16), days_after(&ctx, 18));
    for alternative in [&first, &second] {
        let done = ctx
            .with(
                &office,
                "POST",
                ASSIGN,
                Some(announcement(&day, &[road.job], alternative, 1)),
            )
            .await;
        assert_eq!(done.status, 200, "{}", done.text());
    }
    let key = link(&ctx, road.job).await;
    assert_eq!(page(&ctx, &key).await["alternative"]["on"], json!(second));
    let taken = take(&ctx, &key).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.text());
    assert_eq!(taken.json()["agreed"]["on"], json!(second));
}
