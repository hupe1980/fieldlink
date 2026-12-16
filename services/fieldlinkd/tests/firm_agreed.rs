//! A firm office states the day it agreed with the customer when it assigns: the
//! Auftraggeber learns it as `appointment@1` `confirmed`, and the day holds until a
//! new agreement replaces it.

mod common;

use common::catalog;

use common::ctx;
use serde_json::{Value, json};

const ASSIGN: &str = "/api/v1/firm/assignments";

fn assignment(day: &str, job: uuid::Uuid, agreed: Option<Value>) -> Value {
    let mut body = json!({ "person": "jonas-keller", "day": day, "jobs": [job] });
    if let Some(agreed) = agreed {
        body["agreed"] = agreed;
    }
    body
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

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one agreement from first statement to its history"
)]
async fn an_agreed_day_is_confirmed_once_and_holds_until_a_new_agreement() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let today = ctx.state.today();
    let (day, next) = (today.iso(), today.next().unwrap().iso());
    let window = json!({ "from": "08:00", "until": "10:00" });

    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, road.job, Some(window.clone()))),
        )
        .await;
    assert_eq!(agreed.status, 200, "{}", agreed.text());
    let events = scheduled(&ctx, "PM-4712").await;
    assert_eq!(events.len(), 1);
    let data = &events[0]["data"];
    assert_eq!(data["status"], "confirmed");
    assert_eq!(data["on"]["date"], day.as_str());
    assert_eq!(
        (&data["from"], &data["until"]),
        (&json!("08:00"), &json!("10:00"))
    );
    assert_eq!(data["client_reference"], "PM-4712");

    // The same agreement again tells nobody anything new.
    let again = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, road.job, Some(window))),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.text());
    assert_eq!(scheduled(&ctx, "PM-4712").await.len(), 1);

    // Another day needs a new agreement; the refusal names the agreed one.
    let moved = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&next, road.job, None)),
        )
        .await;
    assert_eq!(moved.status, 422, "{}", moved.text());
    let fault = &moved.json()["faults"][0];
    assert_eq!(fault["code"], "agreed-elsewhere");
    assert!(
        fault["sentence"]
            .as_str()
            .unwrap()
            .contains(&today.german()),
        "{fault}"
    );
    let whole_day = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&next, road.job, Some(json!({})))),
        )
        .await;
    assert_eq!(whole_day.status, 200, "{}", whole_day.text());
    let events = scheduled(&ctx, "PM-4712").await;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["data"]["on"]["date"], next.as_str());
    assert!(
        events[1]["data"].get("from").is_none(),
        "no invented window"
    );

    // Taking the assignment back keeps the agreement.
    let removed = ctx
        .with(
            &office,
            "POST",
            "/api/v1/firm/assignments/remove",
            Some(json!({ "jobs": [road.job] })),
        )
        .await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(
        job["agreed"],
        json!({ "on": next, "from": null, "until": null, "half_day": null, "basis": "agreed", "alternative": null, "revision": null })
    );

    // Each agreement is in the history, with the firm link that stated it.
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT detail FROM job_history WHERE job_id = $1 AND cause = 'agreed' ORDER BY seq",
    )
    .bind(road.job)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["credential"].is_string()));
    let labels: Vec<Value> = job["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["cause"] == "agreed")
        .map(|entry| entry["label"].clone())
        .collect();
    assert_eq!(labels, vec![json!("Termin mit dem Kunden vereinbart"); 2]);
    ctx.close().await;
}

#[tokio::test]
async fn an_agreement_is_refused_for_a_foreign_job_and_a_broken_window() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let day = ctx.state.today().iso();
    let foreign = ctx.job_of("PM-4713").await;
    ctx.operator(&format!(
        "UPDATE job SET firm = 'andere-firma' WHERE id = '{foreign}'"
    ))
    .await;
    let window = json!({ "from": "08:00", "until": "10:00" });
    let answer = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, foreign, Some(window))),
        )
        .await;
    assert_eq!(answer.status, 404, "{}", answer.text());

    for broken in [
        json!({ "from": "10:00", "until": "08:00" }),
        json!({ "from": "08:00" }),
        json!({ "from": "8:00", "until": "10:00" }),
    ] {
        let answer = ctx
            .with(
                &office,
                "POST",
                ASSIGN,
                Some(assignment(&day, road.job, Some(broken))),
            )
            .await;
        assert_eq!(answer.status, 422, "{}", answer.text());
        assert_eq!(answer.json()["faults"][0]["field"], "/agreed");
    }
    // A cancelled job of the firm is no longer open: nothing is agreed for it.
    let cancelled = ctx.job_of("PM-4714").await;
    ctx.post(
        &format!("/api/v1/jobs/{cancelled}/cancel"),
        json!({ "reason": "doppelt" }),
    )
    .await;
    let window = json!({ "from": "08:00", "until": "10:00" });
    let answer = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, cancelled, Some(window))),
        )
        .await;
    assert_eq!(answer.status, 422, "{}", answer.text());
    assert_eq!(answer.json()["faults"][0]["code"], "not-open");
    assert!(scheduled(&ctx, "PM-4714").await.is_empty());
    let agreed: Option<time::Date> = sqlx::query_scalar("SELECT agreed_on FROM job WHERE id = $1")
        .bind(road.job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(agreed.is_none());
    assert!(scheduled(&ctx, "PM-4712").await.is_empty());
    ctx.close().await;
}

#[tokio::test]
async fn a_visit_that_fails_after_midnight_in_berlin_is_on_the_berlin_day() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let today = ctx.state.today();
    // 23:30 UTC in winter is 00:30 the next day in Berlin.
    ctx.clock_to(&format!("{}T23:30:00Z", today.iso())).await;
    let note = "Hund-Marker im Flur";
    ctx.fail(
        &road.key,
        road.job,
        json!({ "outcome": "nobody-home", "reason": null, "note": note, "photo": null }),
    )
    .await;
    let page = ctx.get("/api/v1/events?subject=PM-4712&limit=500").await;
    let failed = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["type"] == catalog::VISIT_FAILED)
        .unwrap()
        .clone();
    assert_eq!(failed["data"]["on"]["date"], today.next().unwrap().iso());
    assert_eq!(failed["data"]["responsible"], "nobody");
    assert!(!failed.to_string().contains("Hund-Marker"));
    ctx.close().await;
}

#[tokio::test]
async fn a_half_day_is_agreed_instead_of_a_window_never_beside_one() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let day = ctx.state.today().iso();

    let both = json!({ "from": "08:00", "until": "10:00", "half_day": "morning" });
    let refused = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, road.job, Some(both))),
        )
        .await;
    assert_eq!(refused.status, 422, "{}", refused.text());
    assert_eq!(refused.json()["faults"][0]["field"], "/agreed");

    let half = json!({ "half_day": "afternoon" });
    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, road.job, Some(half))),
        )
        .await;
    assert_eq!(agreed.status, 200, "{}", agreed.text());
    let events = scheduled(&ctx, "PM-4712").await;
    assert_eq!(events.len(), 1);
    let data = &events[0]["data"];
    assert_eq!(data["half_day"], "afternoon");
    assert!(data.get("from").is_none() && data.get("until").is_none());

    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["agreed"]["half_day"], "afternoon");
    assert_eq!(job["agreed"]["from"], Value::Null);

    // A window replaces the half day.
    let window = json!({ "from": "13:00", "until": "15:00" });
    let moved = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(assignment(&day, road.job, Some(window))),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.text());
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["agreed"]["half_day"], Value::Null);
    assert_eq!(job["agreed"]["from"], "13:00");
    assert_eq!(scheduled(&ctx, "PM-4712").await.len(), 2);
}
