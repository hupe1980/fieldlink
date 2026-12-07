//! The household's appointment page on the road: the link, what the page shows and
//! never shows, the wish for another day, and when a link leads nowhere.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, PUBLIC_URL, SYSTEM, bearer, ctx};
use serde_json::{Value, json};
use uuid::Uuid;

const ASSIGN: &str = "/api/v1/firm/assignments";

/// Makes a link as the coordinator and returns its key.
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
    let key = url.strip_prefix(&format!("{PUBLIC_URL}/t/")).unwrap();
    key.to_owned()
}

async fn read(ctx: &common::Ctx, key: &str) -> common::Answer {
    ctx.request("GET", &format!("/api/v1/household/{key}"), &[], None)
        .await
}

async fn wish(ctx: &common::Ctx, key: &str, body: Value) -> common::Answer {
    let own = [("sec-fetch-site", "same-origin".to_owned())];
    ctx.request(
        "POST",
        &format!("/api/v1/household/{key}/day-request"),
        &own,
        Some(body),
    )
    .await
}

fn choosable(page: &Value) -> Vec<String> {
    page["choosable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|day| day.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_page_shows_the_agreed_day_and_nothing_personal() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let office = ctx.mailed_firm_key().await;
    let today = ctx.state.today().iso();
    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(
                json!({ "person": "jonas-keller", "day": today, "jobs": [road.job],
                         "agreed": { "half_day": "morning" } }),
            ),
        )
        .await;
    assert_eq!(agreed.status, 200, "{}", agreed.text());
    let key = link(&ctx, road.job).await;

    let page = read(&ctx, &key).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.text());
    assert_eq!(page.headers["cache-control"], "no-store");
    let body = page.json();
    assert_eq!(body["anrede"], "sie");
    assert_eq!(body["state"], "open");
    assert_eq!(body["firm_name"], "Elektro Meier GmbH");
    assert_eq!(body["agreed"]["on"], today.as_str());
    assert_eq!(body["agreed"]["half_day"], "morning");
    assert!(body["agreed"]["from"].is_null(), "no invented window");
    assert_eq!(body["auftraggeber"]["name"], "Stadtwerke Musterstadt");
    assert_eq!(body["requestable"], true);

    // Nothing that names the household or the job reaches the page.
    let row = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT reference, customer_name, street, serial, postcode FROM job WHERE id = $1",
    )
    .bind(road.job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let text = page.text();
    for secret in [&row.0, &row.1, &row.2, &row.3, &row.4] {
        assert!(!text.contains(secret.as_str()), "{secret} in {text}");
    }
    assert!(!text.contains(&road.job.to_string()), "the job's id");

    // Only the key's digest is kept.
    let stored: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM household_link WHERE key_digest = $1 OR key_digest LIKE '%' || $1 || '%'",
    )
    .bind(&key)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(stored, 0);

    // The page's own document is served under `/t/`, with no referrer.
    let document = ctx.request("GET", &format!("/t/{key}"), &[], None).await;
    assert_eq!(document.headers["referrer-policy"], "no-referrer");
}

#[tokio::test]
async fn a_new_link_ends_the_old_and_every_dead_key_looks_the_same() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let first = link(&ctx, road.job).await;
    let second = link(&ctx, road.job).await;
    let gone = read(&ctx, &first).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert_eq!(read(&ctx, &second).await.status, StatusCode::OK);
    let unknown = "A".repeat(43);
    let odd = format!("{}!", "A".repeat(42));
    for key in [
        unknown.as_str(),
        "short",
        odd.as_str(),
        &format!("{second}x"),
    ] {
        let answer = read(&ctx, key).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{key}");
        assert_eq!(answer.json(), gone.json(), "{key}");
    }

    // The client's system may make one; a firm may not.
    let system = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/household-link", road.job),
            &[bearer(SYSTEM)],
            Some(json!({})),
        )
        .await;
    assert_eq!(system.status, StatusCode::CREATED, "{}", system.text());
    let office = ctx.mailed_firm_key().await;
    let firm = ctx
        .with(
            &office,
            "POST",
            &format!("/api/v1/jobs/{}/household-link", road.job),
            Some(json!({})),
        )
        .await;
    assert_eq!(firm.status, StatusCode::FORBIDDEN, "{}", firm.text());

    // A cancelled job gets no new link; its last one tells the household, for 14 days.
    let other = ctx.job_of("PM-4713").await;
    let kept = link(&ctx, other).await;
    let cancelled = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{other}/cancel"),
            Some(json!({ "reason": "Kunde verzogen" })),
        )
        .await;
    assert_eq!(cancelled.0, StatusCode::OK, "{}", cancelled.1);
    let refused = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{other}/household-link"),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.0, StatusCode::CONFLICT, "{}", refused.1);
    assert_eq!(refused.1["code"], "wrong-state");
    let page = read(&ctx, &kept).await.json();
    assert_eq!(page["state"], "cancelled");
    assert!(page["agreed"].is_null() && page["firm_name"].is_string());
    assert_eq!(page["requestable"], false);
    assert!(page["choosable"].as_array().unwrap().is_empty());
    ctx.clock_to("2026-12-04T08:00:00+01:00").await;
    assert_eq!(read(&ctx, &kept).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_wish_is_checked_bounded_recorded_and_closed_by_the_firm() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let key = link(&ctx, road.job).await;
    let page = read(&ctx, &key).await.json();
    let days = choosable(&page);
    assert!(days.len() >= 4, "{days:?}");
    let first = page["period"]["first"].as_str().map(str::to_owned);
    for day in &days {
        let date = fieldlink_core::Date::parse(day).unwrap();
        assert!(!date.is_weekend(), "{day}");
        assert!(day.as_str() > ctx.state.today().iso().as_str(), "{day}");
        assert!(
            day.as_str() <= page["period"]["last"].as_str().unwrap(),
            "{day}"
        );
        assert!(first.as_deref().is_none_or(|first| day.as_str() >= first));
    }

    // From another site, or with no sign of its origin: refused before anything is read.
    let path = format!("/api/v1/household/{key}/day-request");
    let body = json!({ "days": [days[0]] });
    for headers in [
        vec![("sec-fetch-site", "cross-site".to_owned())],
        vec![("origin", "https://elsewhere.example".to_owned())],
        vec![],
    ] {
        let answer = ctx
            .request("POST", &path, &headers, Some(body.clone()))
            .await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{headers:?}");
    }
    assert_eq!(ctx.count("day_request").await, 0);

    // Every fault at once, by field; nothing is stored.
    let today = ctx.state.today().iso();
    let refused = wish(
        &ctx,
        &key,
        json!({ "days": [today, days[0], days[0]], "half_day": "evening" }),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        refused.text()
    );
    let faults: Vec<(String, String)> = refused.json()["faults"]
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
    assert_eq!(
        faults,
        [
            ("/days/0".to_owned(), "not-choosable".to_owned()),
            ("/days".to_owned(), "twice".to_owned()),
            ("/half_day".to_owned(), "unknown".to_owned()),
        ]
    );
    // A weekend day and the day after the period are not on offer either.
    let mut weekend = ctx.state.today();
    while !weekend.is_weekend() {
        weekend = weekend.next().unwrap();
    }
    let after = fieldlink_core::Date::parse(page["period"]["last"].as_str().unwrap())
        .unwrap()
        .next()
        .unwrap();
    let outside = wish(&ctx, &key, json!({ "days": [weekend.iso(), after.iso()] })).await;
    assert_eq!(
        outside.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        outside.text()
    );
    let faults = outside.json()["faults"].clone();
    assert_eq!(faults[0]["field"], "/days/0");
    assert_eq!(faults[1]["field"], "/days/1");
    assert_eq!(faults.as_array().unwrap().len(), 2);
    let four = wish(&ctx, &key, json!({ "days": &days[..4] })).await;
    assert_eq!(four.json()["faults"][0]["code"], "count");
    let unknown_field = wish(&ctx, &key, json!({ "days": [days[0]], "note": "Hund" })).await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(ctx.count("day_request").await, 0);

    // A wish is recorded and shown; it moves nothing.
    let events_before = ctx.count("event").await;
    let assigned_before: Option<time::Date> =
        sqlx::query_scalar("SELECT day FROM assignment WHERE job_id = $1")
            .bind(road.job)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    let made = wish(
        &ctx,
        &key,
        json!({ "days": [days[2], days[1]], "half_day": "afternoon" }),
    )
    .await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.text());
    let request = &made.json()["request"];
    assert_eq!(request["days"], json!([days[1], days[2]]));
    assert_eq!(request["half_day"], "afternoon");
    assert_eq!(
        ctx.count("event").await,
        events_before,
        "a wish is no event"
    );
    let assigned_after: Option<time::Date> =
        sqlx::query_scalar("SELECT day FROM assignment WHERE job_id = $1")
            .bind(road.job)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(assigned_before, assigned_after);

    // The Desk and the firm see it; the history names the household.
    let job = ctx.get(&format!("/api/v1/jobs/{}", road.job)).await;
    assert_eq!(job["day_request"]["days"], json!([days[1], days[2]]));
    assert!(job["household_link_at"].is_string());
    let entry = job["history"]
        .as_array()
        .unwrap()
        .iter()
        .rfind(|entry| entry["cause"] == "day-requested")
        .cloned()
        .unwrap();
    assert_eq!(entry["by"]["kind"], "household");
    let office = ctx.mailed_firm_key().await;
    let firm_job = ctx
        .with(
            &office,
            "GET",
            &format!("/api/v1/firm/jobs/{}", road.job),
            None,
        )
        .await
        .json();
    assert_eq!(firm_job["day_request"]["half_day"], "afternoon");
    let streets = ctx
        .with(&office, "GET", "/api/v1/firm/streets", None)
        .await
        .json();
    let wishes: u64 = streets["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|street| street["wishes"].as_u64())
        .sum();
    assert_eq!(wishes, 1, "the overview counts the wish on its street");

    // A newer wish replaces it; five a day, then tomorrow. Another job is not affected.
    for day in &days[..4] {
        let again = wish(&ctx, &key, json!({ "days": [day] })).await;
        assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    }
    let sixth = wish(&ctx, &key, json!({ "days": [days[0]] })).await;
    assert_eq!(
        sixth.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        sixth.text()
    );
    assert_eq!(sixth.json()["code"], "rate-limited");
    assert_eq!(ctx.count("day_request").await, 1);
    let neighbour = link(&ctx, ctx.job_of("PM-4713").await).await;
    let theirs = wish(&ctx, &neighbour, json!({ "days": [days[0]] })).await;
    assert_eq!(theirs.status, StatusCode::OK, "{}", theirs.text());
    let history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_history WHERE job_id = $1 AND cause = 'day-requested'",
    )
    .bind(road.job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(history, 5);
    let kept: Value = sqlx::query_scalar(
        "SELECT detail FROM job_history WHERE job_id = $1 AND cause = 'day-requested' ORDER BY seq LIMIT 1",
    )
    .bind(road.job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        kept,
        json!({ "days": [days[1], days[2]], "half_day": "afternoon" })
    );

    // The firm agrees a day: the wish is answered and closed, the page shows the day.
    let agreed = ctx
        .with(
            &office,
            "POST",
            ASSIGN,
            Some(
                json!({ "person": "jonas-keller", "day": days[3], "jobs": [road.job],
                         "agreed": { "from": "13:00", "until": "15:00" } }),
            ),
        )
        .await;
    assert_eq!(agreed.status, 200, "{}", agreed.text());
    let page = read(&ctx, &key).await.json();
    assert!(page["request"].is_null(), "{page}");
    assert_eq!(page["agreed"]["on"], days[3].as_str());
    assert_eq!(page["agreed"]["from"], "13:00");

    // Under way: the visit has begun, no wish is taken.
    ctx.start(&road.key, road.job).await;
    let started = read(&ctx, &key).await.json();
    assert_eq!(started["requestable"], false);
    let late = wish(&ctx, &key, json!({ "days": [days[0]] })).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.text());
}

#[tokio::test]
async fn an_erasure_ends_the_link_and_takes_the_wish() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let job = ctx.job_of("PM-4713").await;
    let key = link(&ctx, job).await;
    let days = choosable(&read(&ctx, &key).await.json());
    assert_eq!(
        wish(&ctx, &key, json!({ "days": [days[0]] })).await.status,
        StatusCode::OK
    );
    let erasure = json!({
        "specversion": "1.0",
        "id": "erasure-household",
        "source": "urn:esales:customerd:tenant:stadtwerke-musterstadt",
        "type": "de.esales.party.erased",
        "dataschema": "urn:open-utility-stack:erasure:1",
        "datacontenttype": "application/json",
        "data": {
            "profile": "erasure@1",
            "client_reference": "dsar-household",
            "subject": { "kind": "job", "id": "PM-4713" },
            "also_known_as": [],
            "basis": "request",
            "erased_at": "2026-11-19T07:30:00Z",
            "confirm_to": "http://127.0.0.1:9/confirmations"
        }
    });
    let erased = ctx
        .request("POST", "/api/v1/erasures", &[bearer(SYSTEM)], Some(erasure))
        .await;
    assert_eq!(erased.status, StatusCode::OK, "{}", erased.text());
    assert_eq!(read(&ctx, &key).await.status, StatusCode::NOT_FOUND);
    assert_eq!(ctx.count("day_request").await, 0);
    let days_kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_history WHERE job_id = $1 AND detail ? 'days'",
    )
    .bind(job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(days_kept, 0);
    let refused = ctx
        .call(
            "POST",
            &format!("/api/v1/jobs/{job}/household-link"),
            Some(json!({})),
        )
        .await;
    assert_eq!(refused.0, StatusCode::CONFLICT);
}
