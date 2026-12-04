//! Statements on the test clock: drafts, sealing by the pass alone, the arithmetic,
//! the paid date, carried lines, refusals, races and the database's guard.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, bearer, ctx};
use serde_json::{Value, json};
use sqlx::Executor as _;
use uuid::Uuid;

async fn accept(ctx: &common::Ctx, job: Uuid) {
    let answer = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{job}/acceptance"),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
}

fn locked_cellar() -> Value {
    json!({ "outcome": "no-access", "reason": "room-locked", "note": null, "photo": "sample" })
}

async fn get(ctx: &common::Ctx, path: &str) -> common::Answer {
    ctx.request("GET", path, &[bearer(COORDINATOR)], None).await
}

/// Three accepted jobs and a failed visit the customer caused, all on Thursday
/// 19.11.2026 (KW 47); the firm's statement of that week.
async fn week_47(ctx: &common::Ctx) -> (common::Road, Vec<Uuid>) {
    let road = ctx.road().await;
    let mut jobs = Vec::new();
    for reference in ["PM-4711", "PM-4712", "PM-4713"] {
        let job = ctx.job_of(reference).await;
        ctx.submit(&road.key, job).await;
        accept(ctx, job).await;
        jobs.push(job);
    }
    let failing = ctx.job_of("PM-4714").await;
    ctx.fail(&road.key, failing, locked_cellar()).await;
    jobs.push(failing);
    (road, jobs)
}

const W47: &str = "elektro-meier-2026-w47";

#[tokio::test]
async fn a_week_is_sealed_after_its_review_days_with_one_line_per_item() {
    let Some(ctx) = ctx().await else { return };
    let (_, jobs) = week_47(&ctx).await;
    // While the week runs the statement is open, with every line and its total.
    let open = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(open["state"], "open");
    assert_eq!(open["state_label"], "vorläufig");
    assert_eq!(open["line_count"], 4);
    assert_eq!(open["total"]["text"], "127,50 €");
    assert_eq!(open["seal_on"], "2026-11-27");
    assert_eq!(
        open["sentence"],
        "Vorläufig: 4 Posten, 127,50 €. Wird am 27.11.2026 abgeschlossen."
    );
    let lines = get(&ctx, &format!("/api/v1/statements/{W47}/lines"))
        .await
        .json();
    let amounts: Vec<&str> = lines["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["amount"]["text"].as_str().unwrap())
        .collect();
    let mut sorted = amounts.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, ["12,00 €", "38,50 €", "38,50 €", "38,50 €"]);

    // Thursday 26.11. at 23:59 the review days still run; Friday 00:01 it is sealed.
    ctx.clock_to("2026-11-26T23:59:00+01:00").await;
    let review = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(review["state"], "review");
    assert_eq!(review["sealed_at"], Value::Null);
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let sealed = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(sealed["state"], "sealed");
    assert_eq!(sealed["firm"], "elektro-meier");
    assert_eq!(sealed["week"]["label"], "KW 47/2026");
    assert_eq!(sealed["line_count"], 4);
    assert_eq!(sealed["total"]["cents"], 12_750);
    assert_eq!(sealed["due_on"], "2026-12-11");
    assert!(
        sealed["sealed_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-26T23:01")
    );
    assert!(sealed["digest"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(sealed["kid"], fieldlink_core::keys::DEVELOPMENT_KID);
    assert_eq!(
        sealed["key_fingerprint"],
        fieldlink_core::keys::grouped(fieldlink_core::keys::DEVELOPMENT_KID)
    );
    assert_eq!(
        sealed["notice"],
        "Diese Abrechnung nennt die Nettobeträge aus dem Rahmenvertrag und ist keine Rechnung \
         und keine Gutschrift; abgerechnet wird mit dem Beleg, den Stadtwerke Musterstadt \
         gesondert ausstellt."
    );
    assert_eq!(
        sealed["sentence"],
        "Abgeschlossen am 27.11.2026: 4 Posten, 127,50 €, zahlbar bis 11.12.2026."
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM statement")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    // Each accepted job is settled; the failed visit's job keeps its state.
    for job in &jobs[..3] {
        let state: String = sqlx::query_scalar("SELECT state FROM job WHERE id = $1")
            .bind(job)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
        assert_eq!(state, "settled");
    }
    let failing: String = sqlx::query_scalar("SELECT state FROM job WHERE id = $1")
        .bind(jobs[3])
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(failing, "placed");
    // The stored document hashes to its digest and its signature verifies.
    let (document, digest, signature): (String, String, String) =
        sqlx::query_as("SELECT document, digest, signature FROM statement")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(fieldlink_core::settle::digest(document.as_bytes()), digest);
    let signature: [u8; 64] = fieldlink_core::keys::base64url::decode(&signature)
        .unwrap()
        .try_into()
        .unwrap();
    let public = fieldlink_core::keys::Signing::development().public_key();
    assert!(fieldlink_core::keys::verify(
        &public,
        &fieldlink_core::settle::signed_message(&document),
        &signature
    ));
    // A week without lines has no statement.
    let empty = get(&ctx, "/api/v1/statements/elektro-meier-2026-w46").await;
    assert_eq!(empty.status, StatusCode::NOT_FOUND);
    let list = get(&ctx, "/api/v1/statements").await.json();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_paid_date_is_recorded_once_and_not_before_sealing_nor_in_the_future() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    let path = format!("/api/v1/statements/{W47}/paid");
    let headers = [bearer(COORDINATOR)];
    let paid = |day: &str| ctx.request("POST", &path, &headers, Some(json!({ "paid_on": day })));
    let early = paid("2026-11-20").await;
    assert_eq!(early.status, StatusCode::CONFLICT, "{}", early.text());
    assert_eq!(
        early.json()["detail"],
        "Die Abrechnung ist noch nicht abgeschlossen."
    );
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    ctx.clock_to("2026-12-01T10:00:00+01:00").await;
    let before = paid("2026-11-26").await;
    assert_eq!(before.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(before.json()["faults"][0]["code"], "before-sealing");
    let future = paid("2026-12-02").await;
    assert_eq!(future.json()["faults"][0]["code"], "in-the-future");
    let first = paid("2026-11-30").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!(first.json()["paid_on"], "2026-11-30");
    assert_eq!(first.json()["state"], "paid");
    let again = paid("2026-11-30").await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json(), first.json());
    let other = paid("2026-12-01").await;
    assert_eq!(other.status, StatusCode::CONFLICT);
    assert_eq!(
        other.json()["detail"],
        "Für diese Abrechnung ist schon der 30.11.2026 als Zahltag eingetragen."
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_line_of_a_sealed_week_goes_on_the_current_statement_and_says_so() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let late = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, late).await; // accept_by 03.12.2026, KW 49
    // Another job accepted by a person on 03.12. gives KW 49 a line.
    ctx.clock_to("2026-12-03T09:00:00+01:00").await;
    let other = ctx.job_of("PM-4712").await;
    let today = ctx.state.today().iso();
    ctx.assign(road.monteur, &[other], &today).await;
    ctx.submit(&road.key, other).await;
    accept(&ctx, other).await;
    // The seal pass runs before the accept pass catches up after an outage.
    let at = time::OffsetDateTime::parse(
        "2026-12-12T08:00:00+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    assert_eq!(fieldlinkd::statements::seal(&ctx.state).await.unwrap(), 1);
    assert_eq!(fieldlinkd::acceptance::lapse(&ctx.state).await.unwrap(), 1);
    // KW 49 is sealed without it; it goes on KW 50's statement with its origin.
    let lines = get(&ctx, "/api/v1/statements/elektro-meier-2026-w50/lines").await;
    assert_eq!(lines.status, StatusCode::OK, "{}", lines.text());
    let line = lines.json()["items"][0].clone();
    assert_eq!(line["reference"], "PM-4711");
    assert_eq!(line["carried_from"]["id"], "2026-w49");
    assert!(
        line["why"]
            .as_str()
            .unwrap()
            .ends_with("(nachgetragen aus KW 49/2026).")
    );
    ctx.close().await;
}

#[tokio::test]
async fn damaged_stored_terms_seal_nothing_and_make_one_eingang_row() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    // A framework file cannot compile without its prices; only the owner can do this.
    ctx.operator(
        "UPDATE framework_version SET terms = jsonb_set(terms, '{prices,zaehlerwechsel}', \
             (terms -> 'prices' -> 'zaehlerwechsel') - 'done')",
    )
    .await;
    for day in [
        "2026-11-27T00:01:00+01:00",
        "2026-11-28T00:01:00+01:00",
        "2026-11-30T00:01:00+01:00",
    ] {
        ctx.clock_to(day).await;
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM statement")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let inbox = ctx.get("/api/v1/inbox").await;
    let rows: Vec<&Value> = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "statement-refused")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0]["title"],
        "Abrechnung KW 47/2026 · Elektro Meier GmbH nicht abgeschlossen"
    );
    assert_eq!(
        rows[0]["reason"],
        "Für Zählerwechsel Strom fehlt der Preis für \u{201A}Erledigt\u{2018}. Die Auftraggeber klären das."
    );
    assert_eq!(rows[0]["statement_id"], W47);
    assert_eq!(rows[0]["firm_name"], "Elektro Meier GmbH");
    let refused = async |ctx: &common::Ctx| -> Vec<String> {
        sqlx::query_scalar(
            "SELECT detail ->> 'code' FROM job_flag
             WHERE kind = 'statement-refused' AND seen_at IS NULL ORDER BY created_at, id",
        )
        .fetch_all(&ctx.pool)
        .await
        .unwrap()
    };
    // Another reason is told once more; the same one is not.
    ctx.operator("UPDATE framework_version SET terms = '{}'::jsonb")
        .await;
    ctx.clock_to("2026-12-01T00:01:00+01:00").await;
    ctx.clock_to("2026-12-02T00:01:00+01:00").await;
    assert_eq!(refused(&ctx).await, ["price-missing", "framework-unknown"]);
    // A row that was seen is told again while the refusal lasts.
    ctx.owner
        .execute("UPDATE job_flag SET seen_at = created_at WHERE kind = 'statement-refused'")
        .await
        .unwrap();
    ctx.clock_to("2026-12-03T00:01:00+01:00").await;
    assert_eq!(refused(&ctx).await, ["framework-unknown"]);
    ctx.close().await;
}

#[tokio::test]
async fn two_seal_passes_at_once_make_one_statement_and_one_event() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    let at = time::OffsetDateTime::parse(
        "2026-11-27T00:01:00+01:00",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    ctx.state.clock.set(&ctx.pool, at).await.unwrap();
    let (a, b) = tokio::join!(
        fieldlinkd::statements::seal(&ctx.state),
        fieldlinkd::statements::seal(&ctx.state)
    );
    assert_eq!(a.unwrap() + b.unwrap(), 1);
    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event WHERE type = $1")
        .bind(fieldlink_service::events::catalog::STATEMENT_SEALED)
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(events, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_failure_after_the_lines_leaves_nothing_and_the_next_pass_seals() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    // The event is written last: refusing it fails the transaction after the lines.
    let sealed = fieldlink_service::events::catalog::STATEMENT_SEALED;
    ctx.owner
        .execute(sqlx::AssertSqlSafe(format!(
            "CREATE FUNCTION fail_sealed() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
             IF NEW.type = '{sealed}' THEN RAISE EXCEPTION 'injected'; \
             END IF; RETURN NEW; END $$; \
             CREATE TRIGGER fail_sealed BEFORE INSERT ON event FOR EACH ROW \
             EXECUTE FUNCTION fail_sealed();"
        )))
        .await
        .unwrap();
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    for table in ["statement", "statement_line"] {
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&ctx.pool)
                .await
                .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    let settled: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM job_history WHERE cause = 'settled'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(settled, 0);
    ctx.owner
        .execute("DROP TRIGGER fail_sealed ON event")
        .await
        .unwrap();
    ctx.clock_to("2026-11-27T00:05:00+01:00").await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM statement")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    ctx.close().await;
}

#[tokio::test]
async fn the_database_holds_one_line_per_item_and_a_changed_document_is_not_served() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let duplicate = sqlx::query(
        "INSERT INTO statement_line (key, statement_id, job_id, item, on_day, unit_cents,
                                     quantity, amount_cents, cause, framework_version,
                                     catalog_version)
         SELECT key, statement_id, job_id, item, on_day, unit_cents, quantity, amount_cents,
                cause, framework_version, catalog_version FROM statement_line LIMIT 1",
    )
    .execute(&ctx.pool)
    .await;
    assert!(duplicate.is_err());
    // No route seals.
    assert!(
        !fieldlinkd::route_table()
            .iter()
            .any(|(_, path)| path.contains("seal"))
    );
    // The owner changes the document: it no longer hashes, and is not served.
    let logs = common::capture_logs();
    ctx.operator("UPDATE statement SET document = replace(document, '3850', '9999')")
        .await;
    let read = get(&ctx, &format!("/api/v1/statements/{W47}")).await;
    assert_eq!(read.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(logs.text().contains(W47), "{}", logs.text());
    ctx.close().await;
}

#[tokio::test]
async fn an_objection_does_not_hold_sealing_and_its_answer_stays_outside_the_document() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    let firm = ctx.mailed_firm_key().await;
    let lines = ctx
        .with(
            &firm,
            "GET",
            &format!("/api/v1/firm/statements/{W47}/lines"),
            None,
        )
        .await
        .json();
    let key = lines["items"][0]["key"].as_str().unwrap().to_owned();
    let objected = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{W47}/objections"),
            Some(json!({ "line_key": key, "reason": "price-wrong", "note": null })),
        )
        .await;
    assert_eq!(objected.status, StatusCode::CREATED, "{}", objected.text());
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let sealed = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(sealed["state"], "sealed");
    let digest = sealed["digest"].clone();
    let objection = sealed["objections"][0]["id"].as_str().unwrap().to_owned();
    // After sealing: another objection and the answer.
    let after = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{W47}/objections"),
            Some(json!({ "line_key": null, "reason": "missing-line", "note": "PM-4799 fehlt" })),
        )
        .await;
    assert_eq!(after.status, StatusCode::CREATED);
    let answered = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{W47}/objections/{objection}/answer"),
            &[bearer(COORDINATOR)],
            Some(json!({ "text": "Der Preis steht so im Rahmenvertrag." })),
        )
        .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text());
    let twice = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{W47}/objections/{objection}/answer"),
            &[bearer(COORDINATOR)],
            Some(json!({ "text": "Nochmal." })),
        )
        .await;
    assert_eq!(twice.status, StatusCode::CONFLICT);
    let read = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(read["digest"], digest);
    assert_eq!(read["objections"].as_array().unwrap().len(), 2);
    assert_eq!(
        read["objections"][0]["answer"]["text"],
        "Der Preis steht so im Rahmenvertrag."
    );
    let document: String = sqlx::query_scalar("SELECT document FROM statement")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert!(!document.contains("Rahmenvertrag") && !document.contains("PM-4799"));
    ctx.close().await;
}

#[tokio::test]
async fn the_csv_is_an_attachment_with_formulas_made_inert() {
    let Some(ctx) = ctx().await else { return };
    week_47(&ctx).await;
    let answer = get(&ctx, &format!("/api/v1/statements/{W47}/csv")).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        answer.headers["content-disposition"],
        format!("attachment; filename=\"abrechnung-{W47}.csv\"")
    );
    let text = answer.text();
    assert!(text.starts_with("\u{feff}Referenz;Auftragsart;Posten;Grund;Datum;Einzelpreis"));
    assert!(text.contains("\"PM-4711\";\"Zählerwechsel Strom\";\"Erledigt\""));
    assert!(text.contains(";38,50;1;38,50;"));
    ctx.close().await;
}

#[tokio::test]
async fn quotes_and_statement_separators_are_stored_and_read_back_as_text() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    let hostile = "PM-'4711\"; DROP TABLE statement_line; --";
    sqlx::query("UPDATE job SET reference = $1 WHERE reference = 'PM-4711'")
        .bind(hostile)
        .execute(&ctx.owner)
        .await
        .unwrap();
    let quoted = ctx.job_of(hostile).await;
    ctx.submit(&road.key, quoted).await;
    accept(&ctx, quoted).await;
    // An objection whose note holds quotes and separators.
    let objected_note = "Zähler 'falsch\"; DELETE FROM objection; --";
    let returned = ctx.job_of("PM-4712").await;
    ctx.submit(&road.key, returned).await;
    let objected = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{returned}/acceptance"),
            &[bearer(COORDINATOR)],
            Some(json!({ "decision": "object", "defects": ["other"], "note": objected_note })),
        )
        .await;
    assert_eq!(objected.status, StatusCode::OK, "{}", objected.text());
    let stored: String = sqlx::query_scalar("SELECT note FROM objection")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(stored, objected_note);
    // A line objection and its answer.
    let firm = ctx.mailed_firm_key().await;
    let line_note = "Preis '38,50\"; UPDATE statement SET total_cents = 0; --";
    let posted = ctx
        .with(
            &firm,
            "POST",
            &format!("/api/v1/firm/statements/{W47}/objections"),
            Some(json!({ "line_key": null, "reason": "missing-line", "note": line_note })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.text());
    let objection = posted.json()["id"].as_str().unwrap().to_owned();
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let answer_text = "Antwort 'ok\"; TRUNCATE objection_answer; --";
    let answered = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{W47}/objections/{objection}/answer"),
            &[bearer(COORDINATOR)],
            Some(json!({ "text": answer_text })),
        )
        .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text());
    let sealed = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(sealed["state"], "sealed");
    assert_eq!(sealed["line_count"], 1, "{sealed}");
    assert_eq!(sealed["objections"][0]["note"], line_note);
    assert_eq!(sealed["objections"][0]["answer"]["text"], answer_text);
    let lines = get(&ctx, &format!("/api/v1/statements/{W47}/lines"))
        .await
        .json();
    assert_eq!(lines["items"][0]["reference"], hostile);
    // A statement id with quotes and separators is an unknown statement, not an error.
    let segment = "elektro-meier-2026-w47'%3B%20DROP%20TABLE%20statement%3B%20--";
    let unknown = get(&ctx, &format!("/api/v1/statements/{segment}")).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.text());
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM statement), (SELECT COUNT(*) FROM statement_line),
                (SELECT COUNT(*) FROM objection), (SELECT COUNT(*) FROM objection_answer)",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(counts, (1, 1, 1, 1));
    ctx.close().await;
}

#[tokio::test]
async fn a_sealed_statement_shows_its_signed_document_and_its_lines_keep_their_amount() {
    let Some(ctx) = ctx().await else { return };
    let (_, jobs) = week_47(&ctx).await;
    ctx.clock_to("2026-11-27T00:01:00+01:00").await;
    let before = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    assert_eq!(before["state"], "sealed");
    // Only the owner can do this: the columns change, the signed document does not,
    // and the price of the framework version changes afterwards.
    ctx.operator(
        "UPDATE statement SET total_cents = 1, due_on = '2030-01-01',
                                  sealed_at = '2026-11-20T00:00:00Z', kid = 'aaaa';
             UPDATE framework_version SET terms = jsonb_set(terms,
                 '{prices,zaehlerwechsel,done}', '\"99.00\"')",
    )
    .await;
    let read = get(&ctx, &format!("/api/v1/statements/{W47}")).await.json();
    for key in [
        "total",
        "due_on",
        "sealed_at",
        "seal_on",
        "kid",
        "key_fingerprint",
        "digest",
    ] {
        assert_eq!(read[key], before[key], "{key}");
    }
    // The seal time that counts is the document's: 26.11. is before it.
    let paid = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{W47}/paid"),
            &[bearer(COORDINATOR)],
            Some(json!({ "paid_on": "2026-11-26" })),
        )
        .await;
    assert_eq!(
        paid.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        paid.text()
    );
    assert_eq!(paid.json()["faults"][0]["code"], "before-sealing");
    // A sealed line keeps the amount it was sealed with, on the job, the record and in
    // the bundle's statement-line.json.
    let job = get(&ctx, &format!("/api/v1/jobs/{}", jobs[0])).await.json();
    let money = &job["money"]["lines"];
    let line = money
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["kind"] == "accepted")
        .unwrap();
    assert_eq!(line["amount"]["cents"], 3850, "{job}");
    let record = get(&ctx, &format!("/api/v1/jobs/{}/record", jobs[0]))
        .await
        .json();
    assert!(record.to_string().contains("38,50"), "{record}");
    assert!(!record.to_string().contains("99,00"), "{record}");
    let bundle = get(&ctx, &format!("/api/v1/jobs/{}/record/bundle", jobs[0])).await;
    assert_eq!(bundle.status, StatusCode::OK, "{}", bundle.text());
    let entries = fieldlink_core::bundle::unzip(&bundle.bytes).unwrap();
    let file = &entries
        .iter()
        .find(|(name, _)| name == "statement-line.json")
        .unwrap()
        .1;
    let file: Value = serde_json::from_slice(file).unwrap();
    assert_eq!(file["lines"][0]["amount"]["cents"], 3850, "{file}");
    ctx.close().await;
}

#[tokio::test]
async fn a_job_keeps_the_framework_version_of_its_call_off_across_a_restart() {
    let Some(ctx) = ctx().await else { return };
    let (road, jobs) = week_47(&ctx).await;
    let first_version: String = sqlx::query_scalar(
        "SELECT p.framework_version FROM job j JOIN package p ON p.id = j.package_id WHERE j.id = $1",
    )
    .bind(jobs[0])
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    // The framework's price changes, and the service starts again over its database.
    let options = common::Options {
        data_dir: common::data_dir_with("frameworks/elektro-meier.toml", |text| {
            text.replace("done        = \"38.50\"", "done        = \"40.00\"")
        }),
        ..common::Options::default()
    };
    let mut config = common::config(&options, "postgres://unused");
    config.blob_dir.clone_from(&ctx.state.config.blob_dir);
    let loaded = fieldlinkd::load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    let later = common::Ctx {
        app: fieldlinkd::router(restarted.clone()),
        state: restarted,
        ..ctx
    };
    // A later package, called off under the new version.
    let mut document = common::document("PM-NEU");
    document["not_before"] = Value::Null;
    let import = later
        .post("/api/v1/jobs", json!({ "documents": [document] }))
        .await;
    let package = import["packages"][0]["id"].as_str().unwrap().to_owned();
    later.take(&package).await;
    let new = later.job_of("PM-NEU").await;
    let today = later.state.today().iso();
    later.assign(road.monteur, &[new], &today).await;
    later.submit(&road.key, new).await;
    accept(&later, new).await;
    let second_version: String = sqlx::query_scalar(
        "SELECT p.framework_version FROM job j JOIN package p ON p.id = j.package_id WHERE j.id = $1",
    )
    .bind(new)
    .fetch_one(&later.pool)
    .await
    .unwrap();
    assert_ne!(first_version, second_version);
    later.clock_to("2026-11-27T00:01:00+01:00").await;
    let lines = get(&later, &format!("/api/v1/statements/{W47}/lines"))
        .await
        .json();
    let line_of = |job: Uuid| {
        lines["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|line| line["job_id"] == job.to_string() && line["cause"]["kind"] == "accepted")
            .cloned()
            .unwrap()
    };
    let earlier = line_of(jobs[0]);
    assert_eq!(earlier["amount"]["text"], "38,50 €", "{earlier}");
    assert_eq!(earlier["framework_version"], first_version);
    let newer = line_of(new);
    assert_eq!(newer["amount"]["text"], "40,00 €", "{newer}");
    assert_eq!(newer["framework_version"], second_version);
    let statement = get(&later, &format!("/api/v1/statements/{W47}"))
        .await
        .json();
    assert_eq!(statement["state"], "sealed");
    assert_eq!(statement["total"]["text"], "167,50 €", "{statement}");
    later.close().await;
}
