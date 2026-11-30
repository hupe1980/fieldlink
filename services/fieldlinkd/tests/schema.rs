//! What the database itself holds to: a closed visit, a result and a stored
//! catalogue version are final, links end and are not removed, and a job is decided
//! under the catalogue version it was created with.

mod common;

use std::os::unix::fs::PermissionsExt as _;

use axum::http::StatusCode;
use common::{Ctx, Options, ctx, ctx_with, document};
use fieldlinkd::load;
use serde_json::json;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

/// Whether the database refused: by a trigger (`restrict_violation`) or because the
/// role has no such right (`insufficient_privilege`).
fn refused(result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Option<String> {
    let error = result.err()?;
    error
        .as_database_error()
        .and_then(|db| db.code().map(std::borrow::Cow::into_owned))
}

const TRIGGER: &str = "23001";
const NO_RIGHT: &str = "42501";

async fn new_job(ctx: &Ctx, reference: &str) -> Uuid {
    let (status, body) = ctx
        .call(
            "POST",
            "/api/v1/jobs",
            Some(json!({ "documents": [document(reference)] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query_scalar("SELECT id FROM job WHERE reference = $1")
        .bind(reference)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

/// An open visit of `job` by a Monteur with a link; the visit's id.
async fn open_visit(ctx: &Ctx, job: Uuid, attempt: i16) -> Uuid {
    let (_, monteur, link) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link, state,
                            started_at, catalog_version)
         VALUES ($1, $2, $3, $4, 'elektro-meier', 'jonas-keller', $5, 'open', $6, $7)",
    )
    .bind(id)
    .bind(job)
    .bind(attempt)
    .bind(monteur)
    .bind(link)
    .bind(ctx.state.clock.now())
    .bind(ctx.state.catalog.version().as_str())
    .execute(&ctx.pool)
    .await
    .unwrap();
    id
}

async fn photo(pool: &PgPool, visit: Uuid, capture: &str, upload: i16, digest: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO photo (id, visit_id, capture, digest, bytes, width, height, sharpness,
                            brightness, threshold, upload, created_at)
         VALUES ($1, $2, $3, $4, 1000, 1600, 1200, 412, 130, 100, $5, $6)",
    )
    .bind(id)
    .bind(visit)
    .bind(capture)
    .bind(digest)
    .bind(upload)
    .bind(time::OffsetDateTime::UNIX_EPOCH)
    .execute(pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one visit walked from open to closed, so that each refusal has its cause before it"
)]
async fn a_closed_visit_its_photos_and_a_result_are_final_for_every_role() {
    let Some(ctx) = ctx().await else { return };
    let job = new_job(&ctx, "PM-1").await;
    let visit = open_visit(&ctx, job, 1).await;
    let (kept, retake) = (
        format!("sha256:{}", "a".repeat(64)),
        format!("sha256:{}", "b".repeat(64)),
    );
    let evidence = photo(&ctx.pool, visit, "old-photo", 2, &kept).await;
    let first_try = photo(&ctx.pool, visit, "old-photo", 1, &retake).await;
    let dropped = photo(&ctx.pool, visit, "new-photo", 1, &retake).await;

    // While the visit is open a photo can go, and none can change.
    let delete = "DELETE FROM photo WHERE id = $1";
    assert!(
        sqlx::query(delete)
            .bind(dropped)
            .execute(&ctx.pool)
            .await
            .is_ok()
    );
    let update = sqlx::query("UPDATE photo SET sharpness = 9999 WHERE id = $1")
        .bind(evidence)
        .execute(&ctx.pool)
        .await;
    assert_eq!(refused(update).as_deref(), Some(NO_RIGHT));
    let update = sqlx::query("UPDATE photo SET sharpness = 9999 WHERE id = $1")
        .bind(evidence)
        .execute(&ctx.owner)
        .await;
    assert_eq!(refused(update).as_deref(), Some(TRIGGER));

    // A second open visit of the job cannot exist.
    let (_, monteur, link) = ctx.monteur_key("elektro-meier", "kemal-aydin").await;
    let second = sqlx::query(
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link, state,
                            started_at, catalog_version)
         VALUES ($1, $2, 2, $3, 'elektro-meier', 'kemal-aydin', $4, 'open', $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(job)
    .bind(monteur)
    .bind(link)
    .bind(ctx.state.clock.now())
    .bind(ctx.state.catalog.version().as_str())
    .execute(&ctx.pool)
    .await;
    assert_eq!(refused(second).as_deref(), Some("23505"));

    // The visit closes by an update, once.
    let captures = json!({ "old-photo": { "kind": "photo", "digest": kept } });
    // A closed visit holds what it closed with: a submitted one its captures and
    // the digest of its request, a failed one its outcome and who is responsible.
    for incomplete in [
        "UPDATE visit SET state = 'submitted', ended_at = $2, captures = '{}' WHERE id = $1",
        "UPDATE visit SET state = 'submitted', ended_at = $2, end_digest = 'sha256:00' WHERE id = $1",
        "UPDATE visit SET state = 'failed', ended_at = $2, outcome = 'no-access' WHERE id = $1",
        "UPDATE visit SET state = 'failed', ended_at = $2, party = 'customer' WHERE id = $1",
    ] {
        let half = sqlx::query(incomplete)
            .bind(visit)
            .bind(ctx.state.clock.now())
            .execute(&ctx.pool)
            .await;
        assert_eq!(refused(half).as_deref(), Some("23514"), "{incomplete}");
    }
    let close = "UPDATE visit SET state = 'submitted', ended_at = $2, captures = $3,
                                  end_digest = 'sha256:00', eligibility = '{}' WHERE id = $1";
    let closed = sqlx::query(close)
        .bind(visit)
        .bind(ctx.state.clock.now())
        .bind(&captures)
        .execute(&ctx.pool)
        .await;
    assert!(closed.is_ok(), "{closed:?}");
    for pool in [&ctx.pool, &ctx.owner] {
        let again = sqlx::query("UPDATE visit SET note = 'changed' WHERE id = $1")
            .bind(visit)
            .execute(pool)
            .await;
        assert_eq!(refused(again).as_deref(), Some(TRIGGER));
    }
    let gone = sqlx::query("DELETE FROM visit WHERE id = $1")
        .bind(visit)
        .execute(&ctx.pool)
        .await;
    assert_eq!(refused(gone).as_deref(), Some(NO_RIGHT));
    let gone = sqlx::query("DELETE FROM visit WHERE id = $1")
        .bind(visit)
        .execute(&ctx.owner)
        .await;
    assert_eq!(refused(gone).as_deref(), Some(TRIGGER));

    // Of a closed visit the retake goes and the evidence stays.
    assert!(
        sqlx::query(delete)
            .bind(first_try)
            .execute(&ctx.pool)
            .await
            .is_ok()
    );
    for pool in [&ctx.pool, &ctx.owner] {
        let gone = sqlx::query(delete).bind(evidence).execute(pool).await;
        assert_eq!(refused(gone).as_deref(), Some(TRIGGER));
    }

    // A result is written once.
    let insert = sqlx::query(
        "INSERT INTO result (job_id, visit_id, shape, document, digest, created_at)
         VALUES ($1, $2, 'device-change.v1', '{}', 'sha256:00', $3)",
    )
    .bind(job)
    .bind(visit)
    .bind(ctx.state.clock.now())
    .execute(&ctx.pool)
    .await;
    assert!(insert.is_ok(), "{insert:?}");
    for (statement, pool, code) in [
        (
            "UPDATE result SET document = '{\"x\":1}'",
            &ctx.pool,
            NO_RIGHT,
        ),
        ("DELETE FROM result", &ctx.pool, NO_RIGHT),
        (
            "UPDATE result SET document = '{\"x\":1}'",
            &ctx.owner,
            TRIGGER,
        ),
        ("DELETE FROM result", &ctx.owner, TRIGGER),
        ("UPDATE job_history SET cause = 'x'", &ctx.pool, NO_RIGHT),
        ("DELETE FROM job_history", &ctx.pool, NO_RIGHT),
        ("DELETE FROM job_history", &ctx.owner, TRIGGER),
        (
            "UPDATE catalog_version SET files = '[]'",
            &ctx.pool,
            NO_RIGHT,
        ),
        ("DELETE FROM catalog_version", &ctx.owner, TRIGGER),
        ("DELETE FROM monteur_link", &ctx.pool, NO_RIGHT),
        ("DELETE FROM firm_link", &ctx.pool, NO_RIGHT),
        ("DELETE FROM monteur", &ctx.pool, NO_RIGHT),
        ("DELETE FROM job_flag", &ctx.pool, NO_RIGHT),
        ("DELETE FROM delivery", &ctx.pool, NO_RIGHT),
    ] {
        let result = sqlx::query(statement).execute(pool).await;
        assert_eq!(refused(result).as_deref(), Some(code), "{statement}");
    }

    // An abandoned visit counts no attempt: the next one takes its number.
    let other = new_job(&ctx, "PM-2").await;
    let abandoned = open_visit(&ctx, other, 1).await;
    sqlx::query("UPDATE visit SET state = 'abandoned', ended_at = $2 WHERE id = $1")
        .bind(abandoned)
        .bind(ctx.state.clock.now())
        .execute(&ctx.pool)
        .await
        .unwrap();
    open_visit(&ctx, other, 1).await;
    ctx.close().await;
}

#[tokio::test]
async fn a_firm_and_a_monteur_have_one_live_link_and_a_flag_is_seen_once() {
    let Some(ctx) = ctx().await else { return };
    ctx.firm_key("elektro-meier").await;
    let now = ctx.state.clock.now();
    let second = sqlx::query(
        "INSERT INTO firm_link (id, key_digest, firm, created_at, expires_at)
         VALUES ($1, 'other', 'elektro-meier', $2, $2)",
    )
    .bind(Uuid::now_v7())
    .bind(now)
    .execute(&ctx.pool)
    .await;
    assert_eq!(refused(second).as_deref(), Some("23505"));
    // Once the first has ended there is room for the next.
    sqlx::query("UPDATE firm_link SET ended_at = $1")
        .bind(now)
        .execute(&ctx.pool)
        .await
        .unwrap();
    ctx.firm_key("elektro-meier").await;

    let (_, monteur, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let second = sqlx::query(
        "INSERT INTO monteur_link (id, key_digest, monteur_id, created_at, expires_at)
         VALUES ($1, 'another', $2, $3, $3)",
    )
    .bind(Uuid::now_v7())
    .bind(monteur)
    .bind(now)
    .execute(&ctx.pool)
    .await;
    assert_eq!(refused(second).as_deref(), Some("23505"));

    let flag = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO job_flag (id, kind, detail, created_at)
         VALUES ($1, 'firm-link-not-sent', '{\"firm\":\"elektro-meier\"}', $2)",
    )
    .bind(flag)
    .bind(now)
    .execute(&ctx.pool)
    .await
    .unwrap();
    // Nothing of a flag changes but its acknowledgement, which is set and not taken back.
    for change in [
        "UPDATE job_flag SET detail = '{\"firm\":\"another\"}' WHERE id = $1",
        "UPDATE job_flag SET kind = 'job-failed' WHERE id = $1",
        "UPDATE job_flag SET detail = '{}', seen_at = created_at WHERE id = $1",
        "UPDATE job_flag SET created_at = created_at WHERE id = $1",
    ] {
        let changed = sqlx::query(change).bind(flag).execute(&ctx.pool).await;
        assert_eq!(refused(changed).as_deref(), Some(TRIGGER), "{change}");
    }
    let seen = "UPDATE job_flag SET seen_at = $2 WHERE id = $1";
    let first = sqlx::query(seen)
        .bind(flag)
        .bind(now)
        .execute(&ctx.pool)
        .await;
    assert!(first.is_ok());
    let again = sqlx::query(seen)
        .bind(flag)
        .bind(now + Duration::hours(1))
        .execute(&ctx.pool)
        .await;
    assert_eq!(refused(again).as_deref(), Some(TRIGGER));
    let unknown = sqlx::query(
        "INSERT INTO job_flag (id, kind, detail, created_at) VALUES ($1, 'other', '{}', $2)",
    )
    .bind(Uuid::now_v7())
    .bind(now)
    .execute(&ctx.pool)
    .await;
    assert_eq!(refused(unknown).as_deref(), Some("23514"));
    ctx.close().await;
}

async fn delivery(ctx: &Ctx, subscription: Uuid, state: &str, at: time::OffsetDateTime) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO delivery (id, subscription_id, kind, event_id, position, type, subject,
                               body, state, attempts, created_at)
         VALUES ($1, $2, 'replay', $3, 1, 'x', 'PM-1', '{}', $4, 1, $5)",
    )
    .bind(id)
    .bind(subscription)
    .bind(Uuid::now_v7())
    .bind(state)
    .bind(at)
    .execute(&ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO delivery_attempt (id, delivery_id, number, at, status, duration_ms)
         VALUES ($1, $2, 1, $3, 500, 12)",
    )
    .bind(Uuid::now_v7())
    .bind(id)
    .bind(at)
    .execute(&ctx.pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn the_delivery_log_is_append_only_and_purged_only_of_what_is_old_and_finished() {
    let Some(ctx) = ctx().await else { return };
    let now = ctx.state.clock.now();
    let subscription = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO subscription (id, name, url, patterns, secret, state, cursor, created_at)
         VALUES ($1, 'Test', 'https://example.org/hook', '{}', 'whsec_x', 'active', 0, $2)",
    )
    .bind(subscription)
    .bind(now)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let old_done = delivery(&ctx, subscription, "delivered", now - Duration::days(40)).await;
    let old_failed = delivery(&ctx, subscription, "failed", now - Duration::days(31)).await;
    let old_pending = delivery(&ctx, subscription, "pending", now - Duration::days(40)).await;
    let young = delivery(&ctx, subscription, "delivered", now - Duration::days(29)).await;
    let newest = delivery(&ctx, subscription, "delivered", now).await;

    for (statement, pool, code) in [
        (
            "UPDATE delivery_attempt SET status = 200",
            &ctx.pool,
            NO_RIGHT,
        ),
        ("DELETE FROM delivery_attempt", &ctx.pool, NO_RIGHT),
        (
            "UPDATE delivery_attempt SET status = 200",
            &ctx.owner,
            TRIGGER,
        ),
        ("DELETE FROM delivery_attempt", &ctx.owner, TRIGGER),
    ] {
        let result = sqlx::query(statement).execute(pool).await;
        assert_eq!(refused(result).as_deref(), Some(code), "{statement}");
    }

    let left = |ctx: &Ctx| {
        let pool = ctx.pool.clone();
        async move {
            let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM delivery ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
            ids
        }
    };
    // A bound in the future removes nothing younger than 30 days before the newest.
    let removed: i64 = sqlx::query_scalar("SELECT purge_deliveries($1)")
        .bind(now + Duration::days(1000))
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(removed, 2);
    let mut expected = vec![old_pending, young, newest];
    expected.sort();
    assert_eq!(left(&ctx).await, expected);
    assert!(!expected.contains(&old_done) && !expected.contains(&old_failed));
    let tries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM delivery_attempt")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(tries, 3);
    // A bound in the past removes nothing more.
    let removed: i64 = sqlx::query_scalar("SELECT purge_deliveries($1)")
        .bind(now - Duration::days(1000))
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(removed, 0);

    // A subscription goes with its deliveries and their tries.
    sqlx::query("DELETE FROM subscription WHERE id = $1")
        .bind(subscription)
        .execute(&ctx.pool)
        .await
        .unwrap();
    assert!(left(&ctx).await.is_empty());
    let tries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM delivery_attempt")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(tries, 0);
    ctx.close().await;
}

#[tokio::test]
async fn a_job_keeps_the_catalogue_version_it_was_created_under() {
    let Some(ctx) = ctx().await else { return };
    let first = ctx.state.catalog.version().as_str().to_owned();
    let stored: Vec<String> = sqlx::query_scalar("SELECT version FROM catalog_version")
        .fetch_all(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(stored, std::slice::from_ref(&first));
    let files: serde_json::Value = sqlx::query_scalar("SELECT files FROM catalog_version")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let paths: Vec<&str> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["catalog.toml", "jobs/zaehlerwechsel.toml"]);
    let job = new_job(&ctx, "PM-1").await;

    // The service starts again over the same database with a stricter catalogue.
    let dir = common::catalog_with_threshold(50);
    let options = Options {
        catalog_dir: dir.clone(),
        ..Options::default()
    };
    let config = common::config(&options, "postgres://unused");
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    let second = restarted.catalog.version().as_str().to_owned();
    assert_ne!(second, first);
    assert_eq!(restarted.catalog.sharp_threshold(), 50);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM catalog_version")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(count, 2);

    // The job is still held against the threshold it was created under.
    let version: String = sqlx::query_scalar("SELECT catalog_version FROM job WHERE id = $1")
        .bind(job)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(version, first);
    let old = restarted.catalog_at(&version).await.unwrap();
    assert_eq!(old.sharp_threshold(), 100);
    assert_eq!(old.version().as_str(), first);
    assert_eq!(
        restarted
            .catalog_at(&second)
            .await
            .unwrap()
            .sharp_threshold(),
        50
    );
    // Asked twice, the stored version is compiled once and the same.
    let again = restarted.catalog_at(&version).await.unwrap();
    assert!(std::sync::Arc::ptr_eq(&old, &again));
    let unknown = format!("sha256:{}", "0".repeat(64));
    let refusal = restarted.catalog_at(&unknown).await.unwrap_err();
    assert_eq!(refusal.code().as_str(), "not-found");

    // Starting once more stores nothing again.
    let config = common::config(&options, "postgres://unused");
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM catalog_version")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(count, 2);

    // A job cannot name a version the service never ran with.
    let foreign = sqlx::query("UPDATE job SET catalog_version = $1")
        .bind(&unknown)
        .execute(&ctx.pool)
        .await;
    assert_eq!(refused(foreign).as_deref(), Some("23503"));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(&options.blob_dir);
    ctx.close().await;
}

#[tokio::test]
async fn the_blob_directory_is_private_and_a_reset_empties_what_the_visit_added() {
    let Some(ctx) = ctx_with(Options::default()).await else {
        return;
    };
    let dir = ctx.state.config.blob_dir.clone();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let digest = ctx.state.blobs.put(b"photo").unwrap();
    let job = new_job(&ctx, "PM-1").await;
    let visit = open_visit(&ctx, job, 1).await;
    photo(&ctx.pool, visit, "old-photo", 1, &digest).await;
    ctx.firm_key("elektro-meier").await;

    let reset = ctx.request("POST", "/api/v1/dev/reset", &[], None).await;
    assert_eq!(reset.status, StatusCode::NO_CONTENT, "{}", reset.text());
    assert!(ctx.state.blobs.get(&digest).is_none());
    for table in [
        "visit",
        "photo",
        "monteur",
        "monteur_link",
        "firm_link",
        "job",
    ] {
        let count: i64 = match table {
            "visit" => sqlx::query_scalar("SELECT COUNT(*) FROM visit"),
            "photo" => sqlx::query_scalar("SELECT COUNT(*) FROM photo"),
            "monteur" => sqlx::query_scalar("SELECT COUNT(*) FROM monteur"),
            "monteur_link" => sqlx::query_scalar("SELECT COUNT(*) FROM monteur_link"),
            "firm_link" => sqlx::query_scalar("SELECT COUNT(*) FROM firm_link"),
            _ => sqlx::query_scalar("SELECT COUNT(*) FROM job"),
        }
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    // The catalogue version stays: new jobs are created under it.
    new_job(&ctx, "PM-2").await;
    ctx.close().await;
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "the road to every kind of row, then each table"
)]
async fn money_and_acceptance_rows_are_insert_only_for_every_role() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let decide = |job: Uuid, body: serde_json::Value| {
        let ctx = &ctx;
        async move {
            ctx.request(
                "POST",
                &format!("/api/v1/jobs/{job}/acceptance"),
                &[common::bearer(common::COORDINATOR)],
                Some(body),
            )
            .await
        }
    };
    let returned = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, returned).await;
    decide(
        returned,
        json!({ "decision": "object", "defects": ["other"], "note": "x" }),
    )
    .await;
    decide(
        road.job,
        json!({ "decision": "accept", "defects": [], "note": null }),
    )
    .await;
    let firm = ctx.mailed_firm_key().await;
    let id = "elektro-meier-2026-w47";
    let objection = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{id}/objections"),
            Some(json!({ "line_key": null, "reason": "missing-line", "note": "fehlt" })),
        )
        .await
        .json();
    ctx.request(
        "POST",
        &format!(
            "/api/v1/statements/{id}/objections/{}/answer",
            objection["id"].as_str().unwrap()
        ),
        &[common::bearer(common::COORDINATOR)],
        Some(json!({ "text": "ok" })),
    )
    .await;
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    ctx.request(
        "POST",
        &format!("/api/v1/statements/{id}/paid"),
        &[common::bearer(common::COORDINATOR)],
        Some(json!({ "paid_on": "2026-11-27" })),
    )
    .await;
    // Each table with a column it really has.
    for (table, column) in [
        ("notice", "sentence"),
        ("acceptance", "credential"),
        ("objection", "note"),
        ("statement", "total_cents"),
        ("statement_line", "amount_cents"),
        ("statement_payment", "paid_on"),
        ("line_objection", "note"),
        ("objection_answer", "text"),
        ("framework_version", "terms"),
    ] {
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&ctx.pool)
                .await
                .unwrap();
        assert!(count > 0, "{table} is empty");
        let update = format!("UPDATE {table} SET {column} = {column}");
        let delete = format!("DELETE FROM {table}");
        for sql in [&update, &delete] {
            // The runtime role holds no right to it.
            let app = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&ctx.pool)
                .await;
            assert_eq!(refused(app).as_deref(), Some(NO_RIGHT), "{sql}");
            // The owner holds the right, and the trigger refuses.
            let owner = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&ctx.owner)
                .await;
            assert_eq!(
                refused(owner).as_deref(),
                Some(TRIGGER),
                "{sql} as the owner"
            );
        }
    }
    // Who wrote each row, and when: people and passes.
    let (actor, credential): (String, String) =
        sqlx::query_as("SELECT actor, credential FROM notice LIMIT 1")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(actor, "monteur");
    assert!(Uuid::parse_str(&credential).is_ok(), "{credential}");
    let (actor, credential): (String, Option<String>) =
        sqlx::query_as("SELECT actor, credential FROM statement LIMIT 1")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!((actor.as_str(), credential), ("pass", None));
    let (actor, credential, recorded): (String, Option<String>, Option<time::OffsetDateTime>) =
        sqlx::query_as("SELECT actor, credential, recorded_at FROM statement_line LIMIT 1")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!((actor.as_str(), credential), ("pass", None));
    assert!(recorded.is_some());
    // An operator who disables the trigger can, and a changed statement then no
    // longer hashes to its digest.
    ctx.operator("UPDATE statement SET document = replace(document, '3850', '3851')")
        .await;
    let (document, digest): (String, String) =
        sqlx::query_as("SELECT document, digest FROM statement")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_ne!(fieldlink_core::settle::digest(document.as_bytes()), digest);
    ctx.close().await;
}
