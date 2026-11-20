//! The firm's workspace: its link, what it reaches, its people's links and who does
//! what on which day.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{Ctx, Options, PUBLIC_URL, ctx, document};
use fieldlinkd::passes;
use serde_json::{Value, json};
use time::Duration;
use uuid::Uuid;

const FIRM: &str = "elektro-meier";

/// Everything the link tables hold, as text.
async fn stored_links(ctx: &Ctx) -> String {
    sqlx::query_scalar(
        "SELECT COALESCE(string_agg(t.row, ' '), '') FROM (
             SELECT row_to_json(l)::text AS row FROM firm_link l
             UNION ALL SELECT row_to_json(l)::text FROM monteur_link l
             UNION ALL SELECT row_to_json(m)::text FROM monteur m) t",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap()
}

async fn assignments(ctx: &Ctx) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM assignment")
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_take_mails_the_workspace_link_and_no_stored_value_equals_a_key() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let mail = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT to_address, subject, text, html FROM mail WHERE firm_link_id IS NOT NULL",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(mail.0, "auftrag@elektro-meier.example");
    assert_eq!(mail.1, "Euer Arbeitsbereich bei Stadtwerke Musterstadt");
    let key = ctx.mailed_firm_key().await;
    assert!(key.starts_with("flf_") && key.len() == 47, "{key}");
    assert!(
        mail.2.contains(&format!("{PUBLIC_URL}/f#{key}")),
        "{}",
        mail.2
    );
    assert!(mail.2.contains("Zählerwechsel"), "{}", mail.2);
    // The link is good for 90 days from the start, 19.11.2026.
    assert!(
        mail.2.contains("Der Link gilt bis 17.02.2027"),
        "{}",
        mail.2
    );
    // Nothing of a single job: no name, no serial, no reference.
    for personal in ["Albers", "1ESY1160123456", "PM-4711"] {
        assert!(!mail.2.contains(personal) && !mail.3.contains(personal));
    }

    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text());
    let home = home.json();
    assert_eq!(
        home["firm"],
        json!({ "id": FIRM, "name": "Elektro Meier GmbH" })
    );
    let placed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job WHERE state = 'placed'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(home["counts"]["open"], json!(placed));
    let until = |value: &Value| value.as_str().unwrap()[..16].to_owned();
    assert_eq!(until(&home["link_expires_at"]), "2027-02-17T07:00");

    // A person's link, shown once.
    let path = "/api/v1/firm/people/jonas-keller/link";
    let made = ctx.with(&key, "POST", path, Some(json!({}))).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.text());
    let made = made.json();
    let url = made["url"].as_str().unwrap();
    let first = url.strip_prefix(&format!("{PUBLIC_URL}/einsatz#")).unwrap();
    assert!(first.starts_with("flm_") && first.len() == 47);
    assert_eq!(made["name"], "Jonas Keller");
    assert_eq!(until(&made["expires_at"]), "2026-12-19T07:00");
    let his = ctx.with(first, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(his.status, StatusCode::OK, "{}", his.text());
    assert_eq!(his.json()["person"]["name"], "Jonas Keller");

    // A new link ends the one before it; ending it twice changes nothing.
    let again = ctx.with(&key, "POST", path, Some(json!({}))).await.json();
    let second = again["url"].as_str().unwrap().rsplit('#').next().unwrap();
    let gone = ctx.with(first, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    let people = ctx
        .with(&key, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    let jonas = &people["items"][0];
    assert_eq!(jonas["person"], "jonas-keller");
    assert_eq!(jonas["link"]["state"], "active");
    assert_eq!(people["items"][1]["link"]["state"], "none");
    for _ in 0..2 {
        let revoked = ctx.with(&key, "DELETE", path, None).await;
        assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    }
    let gone = ctx.with(second, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    let people = ctx
        .with(&key, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    assert_eq!(people["items"][0]["link"]["state"], "revoked");

    // The tables hold digests; the coordinator's answers hold no key either.
    let stored = stored_links(&ctx).await;
    for secret in [key.as_str(), first, second] {
        assert!(!stored.contains(secret) && !stored.contains(&secret[4..]));
    }

    // A second link for the firm ends the first and travels by e-mail only.
    let sent = ctx
        .post(&format!("/api/v1/firms/{FIRM}/link"), json!({}))
        .await;
    assert_eq!(sent["firm"], FIRM);
    assert_eq!(until(&sent["expires_at"]), "2027-02-17T07:00");
    let old = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = ctx.mailed_firm_key().await;
    assert_ne!(new, key);
    let home = ctx.with(&new, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::OK);
    let (status, _) = ctx
        .call("POST", "/api/v1/firms/niemand/link", Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    ctx.close().await;
}

#[tokio::test]
async fn a_firm_without_a_placed_job_gets_no_link() {
    let Some(ctx) = ctx().await else { return };
    let (status, body) = ctx
        .call(
            "POST",
            &format!("/api/v1/firms/{FIRM}/link"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "wrong-state");
    ctx.close().await;
}

#[tokio::test]
async fn every_key_that_opens_nothing_gets_one_answer() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let (monteur, _, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let none = ctx.request("GET", "/api/v1/firm", &[], None).await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);

    let last = if key.ends_with('A') { "B" } else { "A" };
    let changed = format!("{}{last}", &key[..46]);
    let revoked = ctx.firm_key("firma-a").await;
    let expired = ctx.firm_key("firma-b").await;
    sqlx::query("UPDATE firm_link SET ended_at = created_at WHERE firm = 'firma-a'")
        .execute(&ctx.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE firm_link SET expires_at = created_at WHERE firm = 'firma-b'")
        .execute(&ctx.pool)
        .await
        .unwrap();
    let malformed = [
        "flf_".to_owned(),
        key[..46].to_owned(),
        format!("{key}A"),
        key.replacen("flf_", "flx_", 1),
        key.replacen("flf_", "", 1),
        format!("{}+{}", &key[..20], &key[21..]),
    ];
    let wrong = [changed, revoked, expired].into_iter().chain(malformed);
    for token in wrong {
        for path in ["/api/v1/firm", "/api/v1/einsatz", "/api/v1/jobs"] {
            let answer = ctx.with(&token, "GET", path, None).await;
            assert_eq!(answer.status, none.status, "{token} {path}");
            assert_eq!(answer.bytes, none.bytes, "{token} {path}");
        }
    }

    // A key is a credential in the header and nowhere else.
    for path in [
        format!("/api/v1/firm?key={key}"),
        format!("/api/v1/firm?token={key}"),
        format!("/api/v1/firm/{key}"),
        format!("/api/v1/einsatz?key={monteur}"),
    ] {
        let answer = ctx.request("GET", &path, &[], None).await;
        assert_ne!(answer.status, StatusCode::OK, "{path}");
        assert!(!answer.text().contains(&key[4..]), "{path}");
    }
    let cookie = [("cookie", format!("fieldlink.firm={key}"))];
    let answer = ctx.request("GET", "/api/v1/firm", &cookie, None).await;
    assert_eq!(answer.bytes, none.bytes);

    // A key of the other kind is known and not allowed.
    let other = ctx.with(&monteur, "GET", "/api/v1/firm", None).await;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    let other = ctx.with(&key, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    let other = ctx.with(&key, "GET", "/api/v1/jobs", None).await;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    ctx.close().await;
}

#[tokio::test]
async fn a_link_ends_two_weeks_after_the_firms_last_job() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let ended = ctx.state.clock.now();
    // Failed: nothing waits for acceptance or money, which would keep the link.
    sqlx::query("UPDATE job SET state = 'failed', ended_at = $1 WHERE state = 'placed'")
        .bind(ended)
        .execute(&ctx.pool)
        .await
        .unwrap();
    let advance = |days| ctx.state.clock.advance(&ctx.pool, Duration::days(days));
    advance(13).await.unwrap();
    passes::run(&ctx.state).await;
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text());
    assert_eq!(home.json()["counts"]["open"], 0);
    assert!(home.json()["counts"]["failed"].as_i64().unwrap() > 0);

    advance(2).await.unwrap();
    // Before the pass has run the link opens an empty workspace.
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await.json();
    assert_eq!(home["counts"]["failed"], 0);
    let jobs = ctx
        .with(&key, "GET", "/api/v1/firm/jobs", None)
        .await
        .json();
    assert_eq!(jobs["items"], json!([]));
    passes::run(&ctx.state).await;
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::UNAUTHORIZED);
    ctx.close().await;
}

#[tokio::test]
async fn a_link_past_its_ninety_days_opens_nothing() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let made = ctx
        .with(
            &key,
            "POST",
            "/api/v1/firm/people/jonas-keller/link",
            Some(json!({})),
        )
        .await
        .json();
    let his = made["url"]
        .as_str()
        .unwrap()
        .rsplit('#')
        .next()
        .unwrap()
        .to_owned();
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::days(31))
        .await
        .unwrap();
    let gone = ctx.with(&his, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    passes::run(&ctx.state).await;
    let people = ctx
        .with(&key, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    assert_eq!(people["items"][0]["link"]["state"], "expired");
    ctx.state
        .clock
        .advance(&ctx.pool, Duration::days(60))
        .await
        .unwrap();
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::UNAUTHORIZED);
    ctx.close().await;
}

/// The address of a mail server that is not there.
fn no_mail_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("smtp://{}", listener.local_addr().unwrap())
}

#[tokio::test]
async fn a_link_mail_that_cannot_be_sent_is_erased_ends_the_link_and_is_flagged() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let sender =
        fieldlinkd::mail::Sender::new(&no_mail_server(), "fieldlink", "no-reply@fieldlink.test")
            .unwrap();
    for _ in 0..9 {
        sender.send_pending(&ctx.state).await.unwrap();
    }
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(
        home.status,
        StatusCode::OK,
        "the link holds while the mail is tried"
    );
    sender.send_pending(&ctx.state).await.unwrap();

    let left: String =
        sqlx::query_scalar("SELECT string_agg(row_to_json(t)::text, ' ') FROM mail t")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert!(!left.contains(&key), "the outbox still holds the key");
    let home = ctx.with(&key, "GET", "/api/v1/firm", None).await;
    assert_eq!(home.status, StatusCode::UNAUTHORIZED);
    let flag = sqlx::query_as::<_, (String, Value, bool)>(
        "SELECT kind, detail, seen_at IS NULL FROM job_flag",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(
        flag,
        (
            "firm-link-not-sent".to_owned(),
            json!({ "firm": FIRM }),
            true
        )
    );

    let inbox = ctx.get("/api/v1/inbox").await;
    let row = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "firm-link-not-sent")
        .unwrap();
    assert_eq!(row["title"], "Link an Elektro Meier GmbH nicht zugestellt");
    assert_eq!(
        row["reason"],
        "Die E-Mail mit dem Arbeitsbereich-Link konnte nicht gesendet werden."
    );
    assert_eq!(row["firm"], FIRM);
    assert_eq!(
        row["action"],
        json!({ "label": "Erneut senden", "kind": "send-firm-link" })
    );

    // Sending a new link answers the flag.
    ctx.post(&format!("/api/v1/firms/{FIRM}/link"), json!({}))
        .await;
    let unseen: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job_flag WHERE seen_at IS NULL")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(unseen, 0);
    let inbox = ctx.get("/api/v1/inbox").await;
    assert!(
        inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] != "firm-link-not-sent")
    );
    let home = ctx
        .with(&ctx.mailed_firm_key().await, "GET", "/api/v1/firm", None)
        .await;
    assert_eq!(home.status, StatusCode::OK);
    ctx.close().await;
}

#[tokio::test]
async fn two_firms_cannot_read_or_change_each_others_jobs_people_or_photos() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let other = ctx.firm_key("andere-firma").await;
    let job = ctx.street_jobs("Hauptstraße").await[0];
    let unknown = Uuid::now_v7();
    let photo = format!("sha256:{}", "0".repeat(64));

    let own = ctx
        .with(&key, "GET", &format!("/api/v1/firm/jobs/{job}"), None)
        .await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.text());
    assert_eq!(own.json()["visits"], json!([]));

    let home = ctx.with(&other, "GET", "/api/v1/firm", None).await.json();
    assert_eq!(
        home["counts"],
        json!({ "open": 0, "assigned": 0, "done": 0, "failed": 0 })
    );
    for path in ["/api/v1/firm/jobs", "/api/v1/firm/streets"] {
        let list = ctx.with(&other, "GET", path, None).await;
        assert_eq!(list.status, StatusCode::OK);
        assert_eq!(list.json()["items"], json!([]), "{path}");
    }

    // Another firm's job answers exactly as one that does not exist.
    let reads = |id: Uuid| {
        [
            format!("/api/v1/firm/jobs/{id}"),
            format!("/api/v1/firm/jobs/{id}/photos/{photo}"),
        ]
    };
    for (theirs, nobodys) in reads(job).iter().zip(reads(unknown)) {
        let a = ctx.with(&other, "GET", theirs, None).await;
        let b = ctx.with(&other, "GET", &nobodys, None).await;
        assert_eq!(a.status, StatusCode::NOT_FOUND, "{theirs}");
        assert_eq!(a.bytes, b.bytes, "{theirs}");
    }
    let assign = |id: Uuid| json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": [id], "street": null });
    // A write names what it was given no more than a read does.
    for (path, theirs, nobodys) in [
        ("/api/v1/firm/assignments", assign(job), assign(unknown)),
        (
            "/api/v1/firm/assignments/remove",
            json!({ "jobs": [job] }),
            json!({ "jobs": [unknown] }),
        ),
    ] {
        let a = ctx.with(&other, "POST", path, Some(theirs)).await;
        let b = ctx.with(&other, "POST", path, Some(nobodys)).await;
        assert_eq!(a.status, StatusCode::NOT_FOUND, "{path}: {}", a.text());
        assert_eq!(a.bytes, b.bytes, "{path}");
    }
    let link = |person: &str| format!("/api/v1/firm/people/{person}/link");
    let a = ctx
        .with(&other, "POST", &link("jonas-keller"), Some(json!({})))
        .await;
    let b = ctx
        .with(&other, "POST", &link("niemand"), Some(json!({})))
        .await;
    assert_eq!(a.status, StatusCode::NOT_FOUND, "{}", a.text());
    assert_eq!(a.bytes, b.bytes);
    // Within a firm too: a job id of somebody else among one's own changes nothing.
    let mixed = json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": [job, unknown], "street": null });
    let answer = ctx
        .with(&key, "POST", "/api/v1/firm/assignments", Some(mixed))
        .await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(assignments(&ctx).await, 0);

    // Only a person of the firm's entry gets a link.
    let nobody = ctx
        .with(
            &key,
            "POST",
            "/api/v1/firm/people/max-fremd/link",
            Some(json!({})),
        )
        .await;
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
    let nobody = ctx
        .with(&key, "DELETE", "/api/v1/firm/people/max-fremd/link", None)
        .await;
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
    let monteure: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM monteur")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(monteure, 0);
    ctx.close().await;
}

#[tokio::test]
async fn jobs_are_assigned_all_or_none_to_a_person_who_may_do_them() {
    let Some(ctx) = ctx().await else { return };
    let paket = ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    // A second Paket of the same firm brings a job that may not be done before 1.12.
    let later = ctx
        .post(
            "/api/v1/jobs",
            json!({ "documents": [document("PM-9001")] }),
        )
        .await;
    let second = later["pakete"][0]["id"].as_str().unwrap().to_owned();
    assert_ne!(second, paket);
    ctx.take(&second).await;
    let links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM firm_link")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(links, 1, "a firm with a live link gets no second one");
    let later: Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-9001'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let street = ctx.street_jobs("Bahnhofstraße").await;
    assert_eq!(street.len(), 4);
    let assign = |body: Value| ctx.with(&key, "POST", "/api/v1/firm/assignments", Some(body));

    // „Darf er?" for each person, today.
    let people = ctx
        .with(&key, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    let names: Vec<&str> = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|person| person["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Jonas Keller", "Kemal Aydın", "Lea Brandt"]);
    let allowed = |n: usize| &people["items"][n]["eligibility"][0];
    assert_eq!(allowed(0)["job_type"], "zaehlerwechsel");
    assert_eq!(allowed(0)["eligible"], true);
    assert_eq!(allowed(2)["eligible"], false);

    // Lea's Nachweis ended on 31.10.2026: reason and date, and nothing is assigned.
    let lea =
        json!({ "person": "lea-brandt", "day": "2026-11-24", "jobs": street, "street": null });
    let refused = assign(lea).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text());
    let refused = refused.json();
    assert_eq!(refused["code"], "not-eligible");
    assert_eq!(refused["title"], "Nicht berechtigt");
    assert!(
        refused["detail"]
            .as_str()
            .unwrap()
            .starts_with("Lea Brandt darf ")
    );
    assert_eq!(refused["faults"][0]["field"], "/person");
    assert_eq!(refused["faults"][0]["code"], "nachweis-expired");
    let sentence = refused["faults"][0]["sentence"].as_str().unwrap();
    assert!(sentence.contains("31.10.2026"), "{sentence}");
    assert!(refused.as_object().unwrap().contains_key("from"));
    assert_eq!(assignments(&ctx).await, 0);

    // Jonas may: a whole street.
    let whole = json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": null,
                        "street": { "postcode": "48145", "street": "Bahnhofstraße" } });
    let done = assign(whole).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.text());
    assert_eq!(
        done.json(),
        json!({ "person": "jonas-keller", "name": "Jonas Keller", "day": "2026-11-24", "assigned": 4 })
    );
    let listed = ctx
        .with(
            &key,
            "GET",
            "/api/v1/firm/jobs?state=assigned&person=jonas-keller&day=2026-11-24",
            None,
        )
        .await
        .json();
    assert_eq!(listed["items"].as_array().unwrap().len(), 4);
    assert_eq!(listed["items"][0]["state_label"], "zugeteilt");
    assert_eq!(
        listed["items"][0]["assignment"],
        json!({ "person": "jonas-keller", "name": "Jonas Keller", "day": "2026-11-24" })
    );
    let streets = ctx
        .with(&key, "GET", "/api/v1/firm/streets", None)
        .await
        .json();
    let bahnhof = streets["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|street| street["street"] == "Bahnhofstraße")
        .unwrap();
    assert_eq!(
        (&bahnhof["open"], &bahnhof["assigned"]),
        (&json!(0), &json!(4))
    );
    assert_eq!(bahnhof["postcode"], "48145");

    // Faults: a day that has passed, a day before the job's earliest, both, neither.
    let past = json!({ "person": "jonas-keller", "day": "2026-11-18", "jobs": [street[0]], "street": null });
    let refused = assign(past).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused.json()["faults"],
        json!([{ "field": "/day", "code": "in-the-past", "sentence": "Der Tag liegt in der Vergangenheit." }])
    );
    let early = json!({ "person": "jonas-keller", "day": "2026-11-30", "jobs": [street[1], later], "street": null });
    let refused = assign(early).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused.json()["faults"],
        json!([{ "field": "/jobs/1", "code": "before-not-before",
                 "sentence": "Der Auftrag darf erst ab 01.12.2026 ausgeführt werden." }])
    );
    let unchanged: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM assignment WHERE day = '2026-11-24'")
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    assert_eq!(
        unchanged, 4,
        "a refused assignment changes none of its jobs"
    );
    let on_time =
        json!({ "person": "jonas-keller", "day": "2026-12-01", "jobs": [later], "street": null });
    assert_eq!(assign(on_time).await.status, StatusCode::OK);
    for body in [
        json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": null, "street": null }),
        json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": [later],
                "street": { "postcode": "48145", "street": "Bahnhofstraße" } }),
        json!({ "person": "jonas-keller", "day": "24.11.2026", "jobs": [later], "street": null }),
    ] {
        assert_eq!(assign(body).await.status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    // 500 jobs at most.
    let many: Vec<Uuid> = (0..501).map(|_| Uuid::now_v7()).collect();
    let refused = assign(
        json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": many, "street": null }),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        refused.text()
    );
    assert_eq!(refused.json()["code"], "limit");

    // A job that is begun is neither given to another nor taken back.
    let (_, monteur, link) = ctx.monteur_key(FIRM, "jonas-keller").await;
    sqlx::query(
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link, state,
                            started_at, catalog_version)
         SELECT $1, id, 1, $2, firm, 'jonas-keller', $3, 'open', $4, catalog_version
         FROM job WHERE id = $5",
    )
    .bind(Uuid::now_v7())
    .bind(monteur)
    .bind(link)
    .bind(ctx.state.clock.now())
    .bind(street[0])
    .execute(&ctx.pool)
    .await
    .unwrap();
    let kemal = json!({ "person": "kemal-aydin", "day": "2026-11-25", "jobs": [street[1], street[0]], "street": null });
    let refused = assign(kemal).await.json();
    assert_eq!(refused["faults"][0]["field"], "/jobs/1");
    assert_eq!(refused["faults"][0]["code"], "not-open");
    let remove = |jobs: &[Uuid]| {
        ctx.with(
            &key,
            "POST",
            "/api/v1/firm/assignments/remove",
            Some(json!({ "jobs": jobs })),
        )
    };
    let started = ctx
        .with(&key, "GET", "/api/v1/firm/jobs?state=started", None)
        .await
        .json();
    assert_eq!(started["items"].as_array().unwrap().len(), 1);
    assert_eq!(started["items"][0]["state_label"], "begonnen");
    // A street means its jobs that nobody has begun.
    let rest = json!({ "person": "kemal-aydin", "day": "2026-11-25", "jobs": null,
                       "street": { "postcode": "48145", "street": "Bahnhofstraße" } });
    assert_eq!(assign(rest).await.json()["assigned"], 3);
    let removed = remove(&street[1..]).await;
    assert_eq!(removed.json(), json!({ "removed": 3, "abandoned": 0 }));
    assert_eq!(
        remove(&street[1..]).await.json(),
        json!({ "removed": 0, "abandoned": 0 })
    );

    // The office can always free a job: a visit begun for it is ended as not begun,
    // by the firm, and counts as no attempt.
    let freed = remove(&street[..1]).await;
    assert_eq!(freed.status, StatusCode::OK, "{}", freed.text());
    assert_eq!(freed.json()["abandoned"], 1);
    let visit: (String, Option<Uuid>, bool) = sqlx::query_as(
        "SELECT state, ended_link, ended_at IS NOT NULL FROM visit WHERE job_id = $1",
    )
    .bind(street[0])
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(visit, ("abandoned".to_owned(), None, true));
    let job: (String, i16) = sqlx::query_as("SELECT state, failed_visits FROM job WHERE id = $1")
        .bind(street[0])
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(job, ("placed".to_owned(), 0));
    let last: (String, serde_json::Value) = sqlx::query_as(
        "SELECT cause, detail FROM job_history WHERE job_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(street[0])
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(last.0, "visit-abandoned");
    assert_eq!(last.1["by"], "firm");
    let started = ctx
        .with(&key, "GET", "/api/v1/firm/jobs?state=started", None)
        .await
        .json();
    assert_eq!(started["items"], json!([]));
    // The job is open again: it can go to somebody else.
    let kemal = json!({ "person": "kemal-aydin", "day": "2026-11-25", "jobs": [street[0]], "street": null });
    assert_eq!(assign(kemal).await.json()["assigned"], 1);

    // The firm's matter: no event and no history tell who does what.
    let told: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM event WHERE data::text LIKE '%jonas%')
              + (SELECT COUNT(*) FROM job_history WHERE detail::text LIKE '%jonas%')",
    )
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(told, 0);
    ctx.close().await;
}

#[tokio::test]
async fn the_list_pages_in_order_and_takes_a_filter_as_text() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let all = ctx
        .with(&key, "GET", "/api/v1/firm/jobs?limit=200", None)
        .await
        .json();
    let all = all["items"].as_array().unwrap().clone();
    let place = |job: &Value| {
        let number = job["house_number"].as_str().unwrap();
        let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
        (
            job["postcode"].as_str().unwrap().to_owned(),
            job["street"].as_str().unwrap().to_owned(),
            digits.parse::<u32>().unwrap_or(0),
        )
    };
    assert!(all.len() > 30);
    assert!(
        all.windows(2)
            .all(|pair| place(&pair[0]) <= place(&pair[1]))
    );

    let mut paged = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let path = match &cursor {
            Some(cursor) => format!("/api/v1/firm/jobs?limit=7&cursor={cursor}"),
            None => "/api/v1/firm/jobs?limit=7".to_owned(),
        };
        let page = ctx.with(&key, "GET", &path, None).await.json();
        paged.extend(page["items"].as_array().unwrap().iter().cloned());
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(paged, all);

    let street = ctx
        .with(
            &key,
            "GET",
            "/api/v1/firm/jobs?postcode=48143&street=Hauptstra%C3%9Fe",
            None,
        )
        .await
        .json();
    assert_eq!(street["items"].as_array().unwrap().len(), 5);
    // Quotes and semicolons in a filter are text: they match no street and run nothing.
    for filter in [
        "street=%27%3B%20DROP%20TABLE%20job%3B%20--",
        "street=Hauptstra%C3%9Fe%27%20OR%20%271%27%3D%271",
        "postcode=48143%22%3B%20DELETE%20FROM%20job%3B",
        "person=%27%20OR%20true%20--",
    ] {
        let answer = ctx
            .with(&key, "GET", &format!("/api/v1/firm/jobs?{filter}"), None)
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{filter}: {}", answer.text());
        assert_eq!(answer.json()["items"], json!([]), "{filter}");
    }
    let body = json!({ "person": "jonas-keller", "day": "2026-11-24", "jobs": null,
                       "street": { "postcode": "48143", "street": "'; DROP TABLE job; --" } });
    let none = ctx
        .with(&key, "POST", "/api/v1/firm/assignments", Some(body))
        .await;
    assert_eq!(none.json()["assigned"], 0);
    assert_eq!(
        ctx.count("job").await,
        i64::try_from(all.len()).unwrap() + 1
    );
    for bad in ["state=cancelled", "cursor=%25", "day=morgen", "limit=0"] {
        let answer = ctx
            .with(&key, "GET", &format!("/api/v1/firm/jobs?{bad}"), None)
            .await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    ctx.close().await;
}

/// Jonas with a key and an open visit of a job of the taken sample; his key, the
/// job and the visit.
async fn visiting(ctx: &Ctx) -> (String, Uuid, Uuid) {
    let (jonas, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let job = ctx.street_jobs("Hauptstraße").await[0];
    ctx.assign(monteur, &[job], "2026-11-19").await;
    let visit = ctx.start(&jonas, job).await;
    (jonas, job, visit)
}

async fn visit_state(ctx: &Ctx, visit: Uuid) -> (String, Option<Uuid>) {
    sqlx::query_as("SELECT state, ended_link FROM visit WHERE id = $1")
        .bind(visit)
        .fetch_one(&ctx.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_person_the_entry_no_longer_holds_reads_nothing_and_his_link_can_be_ended() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let (jonas, job, visit) = visiting(&ctx).await;
    let day = ctx.with(&jonas, "GET", "/api/v1/einsatz/jobs", None).await;
    assert_eq!(day.status, StatusCode::OK, "{}", day.text());

    // The service starts again over the same database; the firm's entry has lost Jonas.
    let options = Options {
        data_dir: common::data_dir_with("firms/elektro-meier.toml", |text| {
            let from = text.find("[[person]]\nid   = \"jonas-keller\"").unwrap();
            let to = from + 1 + text[from + 1..].find("[[person]]").unwrap();
            format!("{}{}", &text[..from], &text[to..])
        }),
        ..Options::default()
    };
    let mut config = common::config(&options, "postgres://unused");
    config.blob_dir.clone_from(&ctx.state.config.blob_dir);
    let loaded = fieldlinkd::load::load(&config.catalog_dir, &config.data_dir).unwrap();
    let restarted =
        fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), Some(ctx.owner.clone()))
            .await
            .unwrap();
    let later = Ctx {
        app: fieldlinkd::router(restarted.clone()),
        state: restarted,
        ..ctx
    };

    // His key is a key that opens nothing, on every route.
    let unknown = later
        .with(
            "flm_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "GET",
            "/api/v1/einsatz",
            None,
        )
        .await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    for path in [
        "/api/v1/einsatz".to_owned(),
        "/api/v1/einsatz/jobs".to_owned(),
        "/api/v1/einsatz/serials".to_owned(),
        format!("/api/v1/einsatz/jobs/{job}"),
    ] {
        let his = later.with(&jonas, "GET", &path, None).await;
        assert_eq!(his.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(his.bytes, unknown.bytes, "{path}");
    }
    let abandon = format!("/api/v1/einsatz/visits/{visit}/abandon");
    let his = later.with(&jonas, "POST", &abandon, Some(json!({}))).await;
    assert_eq!(his.status, StatusCode::UNAUTHORIZED);

    // The office no longer sees him, and still ends his link: the stored row is
    // what counts. The visit he had begun is ended with it.
    let people = later
        .with(&key, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    assert!(!people.to_string().contains("jonas-keller"), "{people}");
    let path = "/api/v1/firm/people/jonas-keller/link";
    for _ in 0..2 {
        let ended = later.with(&key, "DELETE", path, None).await;
        assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text());
    }
    let live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM monteur_link WHERE ended_at IS NULL")
        .fetch_one(&later.pool)
        .await
        .unwrap();
    assert_eq!(live, 0);
    assert_eq!(
        visit_state(&later, visit).await,
        ("abandoned".to_owned(), None)
    );
    // A person the firm never named is unknown, as before.
    let nobody = later
        .with(&key, "DELETE", "/api/v1/firm/people/max-fremd/link", None)
        .await;
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
    later.close().await;
}

#[tokio::test]
async fn ending_a_persons_link_ends_the_visit_he_began_and_frees_the_job() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let (jonas, job, visit) = visiting(&ctx).await;
    let stored = ctx
        .put_photo(&jonas, visit, "old-photo", common::photo("alt-zaehler.jpg"))
        .await;
    assert_eq!(stored.status, StatusCode::CREATED);
    // While the visit is open the client cannot cancel.
    let cancel = format!("/api/v1/jobs/{job}/cancel");
    let (status, refused) = ctx
        .call("POST", &cancel, Some(json!({ "reason": "Doppelt" })))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "already-started");

    let path = "/api/v1/firm/people/jonas-keller/link";
    let ended = ctx.with(&key, "DELETE", path, None).await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    assert_eq!(
        visit_state(&ctx, visit).await,
        ("abandoned".to_owned(), None)
    );
    let left: (i64, i16, String) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM photo), j.failed_visits, j.state FROM job j WHERE j.id = $1",
    )
    .bind(job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(left, (0, 0, "placed".to_owned()));
    let history: (String, Value) = sqlx::query_as(
        "SELECT cause, detail FROM job_history WHERE job_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(job)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(history.0, "visit-abandoned");
    assert_eq!(history.1["by"], "firm");
    // An abandoned visit is the firm's matter: no event tells of it.
    let told: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event WHERE type LIKE '%visit%'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(told, 0);

    // The job is open again: for somebody else, and for the client's cancel.
    let kemal =
        json!({ "person": "kemal-aydin", "day": "2026-11-25", "jobs": [job], "street": null });
    let assigned = ctx
        .with(&key, "POST", "/api/v1/firm/assignments", Some(kemal))
        .await;
    assert_eq!(assigned.status, StatusCode::OK, "{}", assigned.text());
    let (status, _) = ctx
        .call("POST", &cancel, Some(json!({ "reason": "Doppelt" })))
        .await;
    assert_eq!(status, StatusCode::OK);
    ctx.close().await;
}

#[tokio::test]
async fn another_firm_cannot_end_a_persons_link() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let (jonas, _, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let other = ctx.firm_key("andere-firma").await;
    let end = |person: &'static str| {
        let path = format!("/api/v1/firm/people/{person}/link");
        let other = other.clone();
        let ctx = &ctx;
        async move { ctx.with(&other, "DELETE", &path, None).await }
    };
    let (his, nobodys) = (end("jonas-keller").await, end("max-fremd").await);
    assert_eq!(his.status, StatusCode::NOT_FOUND);
    assert_eq!((his.status, his.json()), (nobodys.status, nobodys.json()));
    let home = ctx.with(&jonas, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text());
    ctx.close().await;
}

#[tokio::test]
async fn a_new_link_for_the_firm_ends_the_links_of_its_people() {
    let Some(ctx) = ctx().await else { return };
    ctx.taken_sample().await;
    let key = ctx.mailed_firm_key().await;
    let path = "/api/v1/firm/people/jonas-keller/link";
    let made = ctx.with(&key, "POST", path, Some(json!({}))).await.json();
    let jonas = made["url"].as_str().unwrap().rsplit('#').next().unwrap();
    let home = ctx.with(jonas, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text());

    // Whoever held the firm's key could have made this one: it ends with it.
    ctx.post(&format!("/api/v1/firms/{FIRM}/link"), json!({}))
        .await;
    let home = ctx.with(jonas, "GET", "/api/v1/einsatz", None).await;
    assert_eq!(home.status, StatusCode::UNAUTHORIZED);
    let new = ctx.mailed_firm_key().await;
    let people = ctx
        .with(&new, "GET", "/api/v1/firm/people", None)
        .await
        .json();
    assert_eq!(people["items"][0]["person"], "jonas-keller");
    assert_eq!(people["items"][0]["link"]["state"], "revoked");
    ctx.close().await;
}
