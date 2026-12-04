//! The service's performance budgets with 50,000 jobs stored, in release mode
//! (`just perf`).
#![allow(
    clippy::too_many_lines,
    reason = "one store of 50,000 jobs, then each budget in turn"
)]

mod common;

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use common::{COORDINATOR, bearer, ctx};
use uuid::Uuid;

/// Clones the submitted PM-4712, with its visit, result and notice, `count` times under
/// `prefix`; `state` is `submitted` or `accepted`, `accept_by` the notice's date and
/// `accepted_on` the acceptance date of accepted ones.
async fn clone_jobs(
    ctx: &common::Ctx,
    prefix: &str,
    count: i32,
    state: &str,
    accept_by: &str,
    accepted_on: &str,
) {
    let now = ctx.state.clock.now();
    sqlx::query(
        "WITH template AS (
             SELECT j.*, v.id AS visit_id FROM job j
             JOIN visit v ON v.job_id = j.id AND v.state = 'submitted'
             WHERE j.reference = 'PM-4712' LIMIT 1
         ), jobs AS (
             INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                              postcode, street, house_number, addition, town, customer_name,
                              serial, not_before, due, due_day, firm, lot, package_id, state,
                              failed_visits, ended_at, arrival_id, created_at)
             SELECT gen_random_uuid(), $1 || n, t.job_type, t.catalog_version, t.document,
                    t.document_digest, t.postcode, t.street, t.house_number, t.addition, t.town,
                    t.customer_name, t.serial, t.not_before, t.due, t.due_day, t.firm, t.lot,
                    t.package_id, $3, 0, $4, t.arrival_id, $4
             FROM template t, generate_series(1, $2) n
             RETURNING id
         ), visits AS (
             INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link,
                                ended_link, state, started_at, ended_at, catalog_version,
                                captures, completeness, end_digest, eligibility)
             SELECT gen_random_uuid(), jobs.id, 1, v.monteur_id, v.firm, v.person,
                    v.started_link, v.ended_link, 'submitted', $4, $4, v.catalog_version,
                    v.captures, v.completeness, v.end_digest, v.eligibility
             FROM jobs, template t JOIN visit v ON v.id = t.visit_id
             RETURNING id, job_id
         ), results AS (
             INSERT INTO result (visit_id, job_id, shape, document, digest, created_at)
             SELECT visits.id, visits.job_id, r.shape, r.document, r.digest, $4
             FROM visits, template t JOIN result r ON r.visit_id = t.visit_id
         ), notices AS (
             INSERT INTO notice (id, job_id, visit_id, firm, submitted_at, accept_by, sentence,
                                 actor, credential, created_at)
             SELECT gen_random_uuid(), visits.job_id, visits.id, 'elektro-meier', $4,
                    $5::date, 'Notiz', 'monteur', 'perf', $4
             FROM visits
             RETURNING id, job_id
         )
         INSERT INTO acceptance (job_id, notice_id, accepted_on, how, reserved, actor,
                                 credential, recorded_at)
         SELECT notices.job_id, notices.id, $6::date, 'person', '{}', 'coordinator', 'perf', $4
         FROM notices WHERE $3 = 'accepted'",
    )
    .bind(prefix)
    .bind(count)
    .bind(state)
    .bind(now)
    .bind(accept_by)
    .bind(accepted_on)
    .execute(&ctx.owner)
    .await
    .unwrap();
}

fn timed(name: &str, took: Duration, budget: Duration) {
    println!("{name}: {took:?} (budget {budget:?})");
    assert!(took <= budget, "{name}: {took:?}");
}

#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "the budgets hold for a release build")]
async fn the_budgets_hold_with_50000_jobs_stored() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // 10,000 waiting with a date that has ended; 2,000 accepted in one week; the rest
    // placed, to 50,000 jobs.
    clone_jobs(
        &ctx,
        "PERF-W",
        10_000,
        "submitted",
        "2026-11-18",
        "2026-11-18",
    )
    .await;
    clone_jobs(
        &ctx,
        "PERF-S",
        2_000,
        "accepted",
        "2026-11-19",
        "2026-11-19",
    )
    .await;
    sqlx::query(
        "INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                          postcode, street, house_number, addition, town, customer_name, serial,
                          not_before, due, due_day, firm, lot, package_id, state, arrival_id,
                          created_at)
         SELECT gen_random_uuid(), 'PERF-P' || n, job_type, catalog_version, document,
                document_digest, postcode, street, house_number, addition, town, customer_name,
                serial, not_before, due, due_day, firm, lot, package_id, 'placed', arrival_id,
                created_at
         FROM job, generate_series(1, 38000) n WHERE reference = 'PM-4711'",
    )
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE").execute(&ctx.owner).await.unwrap();
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(jobs >= 50_000, "{jobs}");

    let started = Instant::now();
    let page = ctx.get("/api/v1/acceptances").await;
    timed(
        "first page of 10,000 waiting acceptances",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert!(page["total"].as_u64().unwrap() >= 10_000);

    let statement = "/api/v1/statements/elektro-meier-2026-w47";
    let started = Instant::now();
    let statement_read = ctx
        .request("GET", statement, &[bearer(COORDINATOR)], None)
        .await;
    timed(
        "a statement of 2,000 lines",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert_eq!(
        statement_read.status,
        StatusCode::OK,
        "{}",
        statement_read.text()
    );
    assert!(statement_read.json()["line_count"].as_u64().unwrap() >= 2_000);
    let started = Instant::now();
    let lines = ctx
        .request(
            "GET",
            &format!("{statement}/lines"),
            &[bearer(COORDINATOR)],
            None,
        )
        .await;
    timed(
        "its first page of lines",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert_eq!(lines.json()["items"].as_array().unwrap().len(), 100);

    // A job with photos of 20 MB: eight failed visits, each with a photo of 2.5 MB.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let job = ctx.job_of("PM-4713").await;
    let now = ctx.state.clock.now();
    for attempt in 1..=8_i16 {
        let bytes: Vec<u8> = (0..2_500_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state.to_le_bytes()[0]
            })
            .collect();
        let digest = ctx.state.blobs.put(&bytes).unwrap();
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
             VALUES ($1, $2, 'outcome', $3, $4, 1600, 1200, 400, 120, 100, 1, $5)",
        )
        .bind(Uuid::now_v7())
        .bind(visit)
        .bind(&digest)
        .bind(2_500_000_i32)
        .bind(now)
        .execute(&ctx.owner)
        .await
        .unwrap();
    }
    let started = Instant::now();
    let bundle = ctx
        .request(
            "GET",
            &format!("/api/v1/jobs/{job}/record/bundle"),
            &[bearer(COORDINATOR)],
            None,
        )
        .await;
    timed(
        "a bundle of 20 MB",
        started.elapsed(),
        Duration::from_secs(2),
    );
    assert_eq!(bundle.status, StatusCode::OK, "{}", bundle.text());
    assert!(bundle.bytes.len() >= 20_000_000, "{}", bundle.bytes.len());

    let started = Instant::now();
    let accepted = fieldlinkd::acceptance::lapse(&ctx.state).await.unwrap();
    timed(
        "the accept pass over 10,000 due jobs",
        started.elapsed(),
        Duration::from_secs(10),
    );
    assert!(accepted >= 10_000, "{accepted}");

    // The week of the 2,000 lines ends its review days on Thursday 26.11.
    let at = time::OffsetDateTime::parse(
        "2026-11-27T00:01:00+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    let started = Instant::now();
    let sealed = fieldlinkd::statements::seal(&ctx.state).await.unwrap();
    timed(
        "the seal pass over 2,000 lines",
        started.elapsed(),
        Duration::from_secs(5),
    );
    assert!(sealed >= 1);
    ctx.close().await;
}

#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "the budgets hold for a release build")]
async fn a_year_of_statements_lists_and_seals_within_the_budgets() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    // This week: 2,000 accepted jobs to seal.
    clone_jobs(
        &ctx,
        "PERF-S",
        2_000,
        "accepted",
        "2026-11-19",
        "2026-11-19",
    )
    .await;
    let now = ctx.state.clock.now();
    // A year of history: 52 sealed weeks, about 50,000 lines of as many settled jobs,
    // all but the last two weeks paid.
    sqlx::query(
        "INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                          postcode, street, house_number, addition, town, customer_name, serial,
                          not_before, due, due_day, firm, lot, package_id, state, ended_at,
                          arrival_id, created_at)
         SELECT gen_random_uuid(), 'PERF-Y' || n, job_type, catalog_version, document,
                document_digest, postcode, street, house_number, addition, town, customer_name,
                serial, not_before, due, due_day, firm, lot, package_id, 'settled', $1,
                arrival_id, created_at
         FROM job, generate_series(1, 49920) n WHERE reference = 'PM-4711'",
    )
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO statement (id, firm, week_from, week_to, line_count, total_cents, sealed_at,
                                due_on, document, digest, signature, kid, development, actor)
         SELECT 'elektro-meier-' || to_char(d, 'IYYY') || '-w' || to_char(d, 'IW'),
                'elektro-meier', d, d + 6, 960, 960 * 3850, $1, d + 25, '{}', 'sha256:00',
                'x', 'kid', true, 'pass'
         FROM (SELECT date '2026-11-09' - 7 * w AS d FROM generate_series(0, 51) w) weeks",
    )
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO statement_line (key, statement_id, job_id, item, on_day, unit_cents,
                                     quantity, amount_cents, cause, framework_version,
                                     catalog_version, actor, recorded_at)
         SELECT 'job:' || j.id || ':accepted', s.id, j.id, 'done', s.week_from, 3850, 1, 3850,
                jsonb_build_object('kind', 'accepted', 'on', s.week_from::text),
                'sha256:f', j.catalog_version, 'pass', $1
         FROM (SELECT id, catalog_version, row_number() OVER (ORDER BY id) % 52 AS slot
               FROM job WHERE reference LIKE 'PERF-Y%') j
         JOIN (SELECT id, week_from, row_number() OVER (ORDER BY week_from) - 1 AS slot
               FROM statement) s ON s.slot = j.slot",
    )
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO statement_payment (statement_id, paid_on, actor, credential, recorded_at)
         SELECT id, week_to + 20, 'coordinator', 'perf', $1 FROM statement
         WHERE week_from < date '2026-11-02'",
    )
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    // 5,000 failed visits nobody is paid for, on placed jobs.
    sqlx::query(
        "WITH template AS (
             SELECT v.* FROM visit v WHERE v.job_id = $1 AND v.state = 'submitted' LIMIT 1
         ), jobs AS (
             INSERT INTO job (id, reference, job_type, catalog_version, document,
                              document_digest, postcode, street, house_number, addition, town,
                              customer_name, serial, not_before, due, due_day, firm, lot,
                              package_id, state, failed_visits, arrival_id, created_at)
             SELECT gen_random_uuid(), 'PERF-F' || n, job_type, catalog_version, document,
                    document_digest, postcode, street, house_number, addition, town,
                    customer_name, serial, not_before, due, due_day, firm, lot, package_id,
                    'placed', 1, arrival_id, created_at
             FROM job, generate_series(1, 5000) n WHERE reference = 'PM-4711'
             RETURNING id
         )
         INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link,
                            ended_link, state, started_at, ended_at, catalog_version, outcome,
                            party, end_digest, eligibility)
         SELECT gen_random_uuid(), jobs.id, 1, t.monteur_id, t.firm, t.person, t.started_link,
                t.started_link, 'failed', $2, $2, t.catalog_version, 'nobody-home', 'nobody',
                'sha256:00', t.eligibility
         FROM jobs, template t",
    )
    .bind(road.job)
    .bind(now)
    .execute(&ctx.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE").execute(&ctx.owner).await.unwrap();
    let lines: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM statement_line")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(lines >= 49_000, "{lines}");

    let started = Instant::now();
    let list = ctx.get("/api/v1/statements").await;
    timed(
        "first page of a year of statements",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert_eq!(list["items"].as_array().unwrap().len(), 50, "{list}");
    assert_eq!(list["items"][0]["state"], "open", "{list}");
    let started = Instant::now();
    let page = ctx
        .get(&format!(
            "/api/v1/statements?cursor={}",
            list["next_cursor"].as_str().unwrap()
        ))
        .await;
    timed(
        "the second page",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert_eq!(page["items"].as_array().unwrap().len(), 3, "{page}");
    let firm = ctx.mailed_firm_key().await;
    let started = Instant::now();
    let own = ctx
        .with(&firm, "GET", "/api/v1/firm/statements", None)
        .await;
    timed(
        "the firm's 53 statements",
        started.elapsed(),
        Duration::from_millis(300),
    );
    assert_eq!(own.json()["items"].as_array().unwrap().len(), 53);

    let at = time::OffsetDateTime::parse(
        "2026-11-27T00:01:00+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    let started = Instant::now();
    let sealed = fieldlinkd::statements::seal(&ctx.state).await.unwrap();
    timed(
        "the seal pass beside a year of history",
        started.elapsed(),
        Duration::from_secs(5),
    );
    assert_eq!(sealed, 1);
    ctx.close().await;
}
