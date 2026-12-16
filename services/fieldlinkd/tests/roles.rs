//! Who reaches what: every route of the interface, asked with a credential of each
//! kind, answers as the table here says.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{COORDINATOR, SUBSCRIBER, SYSTEM, bearer, ctx};
use uuid::Uuid;

/// The kinds of credential: coordinator, system, subscriber, firm link, Monteur link.
const KINDS: [&str; 5] = ["C", "S", "U", "F", "M"];

/// Every protected route with the kinds that may use it.
const TABLE: [(&str, &str, &str); 79] = [
    ("GET", "/api/v1/me", "CSU"),
    ("GET", "/api/v1/events", "CSU"),
    ("POST", "/api/v1/jobs", "CS"),
    ("GET", "/api/v1/jobs", "CS"),
    ("GET", "/api/v1/jobs/{id}", "CS"),
    ("GET", "/api/v1/jobs/{id}/why", "CS"),
    ("POST", "/api/v1/jobs/{id}/cancel", "CS"),
    ("POST", "/api/v1/jobs/{id}/household-link", "CS"),
    ("PUT", "/api/v1/jobs/{id}/appointment", "CS"),
    ("POST", "/api/v1/visits/{id}/dispute", "CS"),
    ("POST", "/api/v1/visits/{id}/resolution", "CS"),
    ("POST", "/api/v1/erasures", "CS"),
    ("POST", "/api/v1/workOrder", "CS"),
    ("GET", "/api/v1/workOrder/{id}", "CS"),
    ("GET", "/api/v1/jobs/{id}/result", "CS"),
    ("GET", "/api/v1/jobs/{id}/results/{visit_id}", "CS"),
    ("POST", "/api/v1/jobs/{id}/acceptance", "CS"),
    ("GET", "/api/v1/acceptances", "CS"),
    ("POST", "/api/v1/acceptances", "CS"),
    ("GET", "/api/v1/jobs/{id}/record", "CS"),
    ("GET", "/api/v1/jobs/{id}/record/bundle", "CS"),
    ("GET", "/api/v1/statements", "CS"),
    ("GET", "/api/v1/statements/{id}", "CS"),
    ("GET", "/api/v1/statements/{id}/lines", "CS"),
    ("GET", "/api/v1/statements/{id}/csv", "CS"),
    ("POST", "/api/v1/statements/{id}/paid", "CS"),
    (
        "POST",
        "/api/v1/statements/{id}/objections/{objection_id}/answer",
        "C",
    ),
    ("GET", "/api/v1/firm/jobs/{id}/record", "F"),
    ("GET", "/api/v1/firm/statements", "F"),
    ("GET", "/api/v1/firm/statements/{id}", "F"),
    ("GET", "/api/v1/firm/statements/{id}/lines", "F"),
    ("POST", "/api/v1/firm/statements/{id}/objections", "F"),
    ("GET", "/api/v1/jobs/{id}/photos/{digest}", "CS"),
    ("POST", "/api/v1/jobs/{id}/flags/{flag_id}/seen", "C"),
    ("POST", "/api/v1/arrivals", "C"),
    ("GET", "/api/v1/arrivals/{id}", "C"),
    ("PUT", "/api/v1/arrivals/{id}/mapping", "C"),
    ("POST", "/api/v1/arrivals/{id}/check", "C"),
    ("POST", "/api/v1/arrivals/{id}/commit", "C"),
    ("GET", "/api/v1/arrivals/{id}/errors.csv", "C"),
    ("GET", "/api/v1/packages", "C"),
    ("GET", "/api/v1/packages/{id}", "C"),
    ("POST", "/api/v1/packages/{id}/call-off", "C"),
    ("GET", "/api/v1/inbox", "C"),
    ("POST", "/api/v1/firms/{firm}/link", "C"),
    ("GET", "/api/v1/subscriptions", "C"),
    ("POST", "/api/v1/subscriptions", "C"),
    ("GET", "/api/v1/subscriptions/{id}", "C"),
    ("PUT", "/api/v1/subscriptions/{id}", "C"),
    ("DELETE", "/api/v1/subscriptions/{id}", "C"),
    ("POST", "/api/v1/subscriptions/{id}/pause", "C"),
    ("POST", "/api/v1/subscriptions/{id}/resume", "C"),
    ("POST", "/api/v1/subscriptions/{id}/secret", "C"),
    ("POST", "/api/v1/subscriptions/{id}/ping", "C"),
    ("POST", "/api/v1/subscriptions/{id}/replay", "C"),
    ("GET", "/api/v1/subscriptions/{id}/deliveries", "C"),
    (
        "GET",
        "/api/v1/subscriptions/{id}/deliveries/{delivery_id}",
        "C",
    ),
    (
        "POST",
        "/api/v1/subscriptions/{id}/deliveries/{delivery_id}/redeliver",
        "C",
    ),
    ("GET", "/api/v1/firm", "F"),
    ("GET", "/api/v1/firm/streets", "F"),
    ("GET", "/api/v1/firm/jobs", "F"),
    ("GET", "/api/v1/firm/jobs/{id}", "F"),
    ("GET", "/api/v1/firm/jobs/{id}/photos/{digest}", "F"),
    ("GET", "/api/v1/firm/people", "F"),
    ("POST", "/api/v1/firm/people/{person}/link", "F"),
    ("DELETE", "/api/v1/firm/people/{person}/link", "F"),
    ("POST", "/api/v1/firm/assignments", "F"),
    ("POST", "/api/v1/firm/assignments/remove", "F"),
    ("GET", "/api/v1/field", "M"),
    ("GET", "/api/v1/field/jobs", "M"),
    ("GET", "/api/v1/field/serials", "M"),
    ("GET", "/api/v1/field/jobs/{id}", "M"),
    ("GET", "/api/v1/field/catalogs/{version}", "M"),
    ("POST", "/api/v1/field/jobs/{id}/visit", "M"),
    ("PUT", "/api/v1/field/visits/{id}/photos/{photo}", "M"),
    ("GET", "/api/v1/field/visits/{id}/photos/{photo}", "M"),
    ("POST", "/api/v1/field/visits/{id}/submit", "M"),
    ("POST", "/api/v1/field/visits/{id}/outcome", "M"),
    ("POST", "/api/v1/field/visits/{id}/abandon", "M"),
];

/// Routes that take no credential: the offers, whose key is the capability, the
/// document in development mode and the development routes.
fn is_open(path: &str) -> bool {
    path.starts_with("/api/v1/offers/")
        || path.starts_with("/api/v1/household/")
        || path.starts_with("/api/v1/dev/")
        || path == "/openapi.json"
        || path == "/.well-known/fieldlink-keys.json"
}

/// The address of a route with something in each of its places.
fn address(path: &str) -> String {
    let digest = format!("sha256:{}", "a".repeat(64));
    path.replace("{id}", &Uuid::now_v7().to_string())
        .replace("{flag_id}", &Uuid::now_v7().to_string())
        .replace("{delivery_id}", &Uuid::now_v7().to_string())
        .replace("{visit_id}", &Uuid::now_v7().to_string())
        .replace("{objection_id}", &Uuid::now_v7().to_string())
        .replace("{digest}", &digest)
        .replace("{photo}", &digest)
        .replace("{version}", &digest)
        .replace("{firm}", "elektro-meier")
        .replace("{person}", "jonas-keller")
}

#[tokio::test]
async fn every_route_answers_each_kind_of_credential_as_the_table_says() {
    let Some(ctx) = ctx().await else { return };
    let firm = ctx.firm_key("elektro-meier").await;

    // The table covers the route table, and nothing else.
    let mut protected: Vec<(String, String)> = fieldlinkd::route_table()
        .into_iter()
        .filter(|(_, path)| !is_open(path))
        .collect();
    protected.sort();
    let mut listed: Vec<(String, String)> = TABLE
        .iter()
        .map(|(method, path, _)| ((*method).to_owned(), (*path).to_owned()))
        .collect();
    listed.sort();
    assert_eq!(protected, listed);

    for (method, path, allowed) in TABLE {
        let (monteur, _, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
        let tokens = [
            COORDINATOR,
            SYSTEM,
            SUBSCRIBER,
            firm.as_str(),
            monteur.as_str(),
        ];
        let request = |token: Option<&str>| {
            let mut request = Request::builder().method(method).uri(address(path));
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap()
        };
        let nobody = ctx.send(request(None)).await;
        assert_eq!(nobody.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        // The Monteur asks before the firm, whose routes end his link.
        for (kind, token) in KINDS.into_iter().zip(tokens).rev() {
            let answer = ctx.send(request(Some(token))).await;
            if allowed.contains(kind) {
                assert!(
                    answer.status != StatusCode::UNAUTHORIZED
                        && answer.status != StatusCode::FORBIDDEN,
                    "{kind} {method} {path}: {}",
                    answer.status
                );
            } else {
                assert_eq!(
                    answer.status,
                    StatusCode::FORBIDDEN,
                    "{kind} {method} {path}: {}",
                    answer.text()
                );
                assert_eq!(answer.json()["code"], "forbidden");
                assert!(!answer.text().contains(token));
            }
        }
    }
    ctx.close().await;
}

#[tokio::test]
async fn a_link_that_ended_or_ran_out_is_answered_like_no_token_at_all() {
    let Some(ctx) = ctx().await else { return };
    let firm = ctx.firm_key("elektro-meier").await;
    let (monteur, _, link) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let get = |path: &'static str, token: String| {
        let ctx = &ctx;
        async move { ctx.request("GET", path, &[bearer(&token)], None).await }
    };
    let nobody = ctx.request("GET", "/api/v1/firm", &[], None).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);

    // Live keys are known: a route of another kind says `forbidden`, not `unauthorised`.
    assert_eq!(
        get("/api/v1/me", firm.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        get("/api/v1/firm", monteur.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    assert_ne!(
        get("/api/v1/firm", firm.clone()).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_ne!(
        get("/api/v1/field", monteur.clone()).await.status,
        StatusCode::UNAUTHORIZED
    );

    // A key in the address is no credential, and a changed key is unknown.
    let in_query = format!("/api/v1/firm?token={firm}");
    let answer = ctx.request("GET", &in_query, &[], None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.bytes, nobody.bytes);
    let mut changed = firm.clone();
    let last = if changed.ends_with('A') { 'B' } else { 'A' };
    changed.pop();
    changed.push(last);
    assert_eq!(get("/api/v1/firm", changed).await.bytes, nobody.bytes);

    // The Monteur's link is ended; the firm's runs out with the clock.
    sqlx::query("UPDATE monteur_link SET ended_at = $2 WHERE id = $1")
        .bind(link)
        .bind(ctx.state.clock.now())
        .execute(&ctx.pool)
        .await
        .unwrap();
    let ended = get("/api/v1/field", monteur.clone()).await;
    assert_eq!(ended.status, StatusCode::UNAUTHORIZED);
    assert_eq!(ended.bytes, nobody.bytes);
    assert_eq!(get("/api/v1/me", monteur).await.bytes, nobody.bytes);

    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(89))
        .await
        .unwrap();
    assert_ne!(
        get("/api/v1/firm", firm.clone()).await.status,
        StatusCode::UNAUTHORIZED
    );
    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(1))
        .await
        .unwrap();
    let expired = get("/api/v1/firm", firm.clone()).await;
    assert_eq!(expired.status, StatusCode::UNAUTHORIZED);
    assert_eq!(expired.bytes, nobody.bytes);

    // No stored value is a key.
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT key_digest FROM firm_link UNION ALL SELECT key_digest FROM monteur_link",
    )
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(stored.len(), 2);
    assert!(
        stored
            .iter()
            .all(|digest| !firm.contains(digest.as_str()) && digest.len() == 64)
    );
    ctx.close().await;
}

#[tokio::test]
async fn a_subscriber_reads_events_and_says_who_it_is() {
    let Some(ctx) = ctx().await else { return };
    let me = ctx
        .request("GET", "/api/v1/me", &[bearer(SUBSCRIBER)], None)
        .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json()["role"], "subscriber");
    let events = ctx
        .request("GET", "/api/v1/events", &[bearer(SUBSCRIBER)], None)
        .await;
    assert_eq!(events.status, StatusCode::OK);
    // Development mode hands out a token of that role too.
    let session = ctx
        .request("GET", "/api/v1/dev/session?role=subscriber", &[], None)
        .await;
    assert_eq!(session.json()["role"], "subscriber");
    let token = session.json()["token"].as_str().unwrap().to_owned();
    let jobs = ctx
        .request("GET", "/api/v1/jobs", &[bearer(&token)], None)
        .await;
    assert_eq!(jobs.status, StatusCode::FORBIDDEN);
    let unknown = ctx
        .request("GET", "/api/v1/dev/session?role=admin", &[], None)
        .await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    ctx.close().await;
}

#[tokio::test]
async fn no_answer_to_the_auftraggeber_tells_who_does_an_assigned_job() {
    let Some(ctx) = ctx().await else { return };
    let package = ctx.taken_sample().await;
    let (key, monteur, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let jobs = ctx.street_jobs("Hauptstraße").await;
    // A day that occurs in nothing else of the road.
    ctx.assign(monteur, &jobs, "2026-11-27").await;
    ctx.start(&key, jobs[0]).await;
    let subscriber_reads = [
        "/api/v1/me".to_owned(),
        "/api/v1/events?limit=500".to_owned(),
    ];
    let reads = [
        "/api/v1/jobs?limit=200".to_owned(),
        "/api/v1/jobs?q=Hauptstra%C3%9Fe".to_owned(),
        format!("/api/v1/jobs/{}", jobs[0]),
        format!("/api/v1/jobs/{}", jobs[1]),
        format!("/api/v1/jobs/{}/why", jobs[0]),
        format!("/api/v1/packages/{package}"),
        "/api/v1/packages".to_owned(),
        "/api/v1/inbox".to_owned(),
    ];
    let told = |text: &str| {
        [
            "jonas",
            "Jonas",
            "Keller",
            "monteur",
            "2026-11-27",
            &monteur.to_string(),
        ]
        .into_iter()
        .find(|word| text.contains(word))
        .map(str::to_owned)
    };
    for path in reads.iter().chain(&subscriber_reads) {
        for token in [COORDINATOR, SYSTEM, SUBSCRIBER] {
            let answer = ctx.request("GET", path, &[bearer(token)], None).await;
            if answer.status == StatusCode::FORBIDDEN {
                continue;
            }
            assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text());
            assert_eq!(told(&answer.text()), None, "{path}");
        }
    }
    // The list takes no filter by person or day of work.
    for filter in [
        "person=jonas-keller",
        "monteur=jonas-keller",
        "assignment=1",
        "day=2026-11-27",
    ] {
        let path = format!("/api/v1/jobs?{filter}");
        let answer = ctx
            .request("GET", &path, &[bearer(COORDINATOR)], None)
            .await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{filter}");
    }
    ctx.close().await;
}

#[tokio::test]
async fn money_is_read_by_the_client_system_and_by_no_subscriber_or_firm_on_its_routes() {
    let Some(ctx) = ctx().await else { return };
    let road = ctx.road().await;
    ctx.submit(&road.key, road.job).await;
    let accepted = ctx
        .request(
            "POST",
            &format!("/api/v1/jobs/{}/acceptance", road.job),
            &[bearer(SYSTEM)],
            Some(serde_json::json!({ "decision": "accept", "defects": [], "note": null })),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::OK);
    let statement = "/api/v1/statements/elektro-meier-2026-w47";
    let system = ctx.request("GET", statement, &[bearer(SYSTEM)], None).await;
    assert_eq!(system.status, StatusCode::OK, "{}", system.text());
    assert_eq!(system.json()["total"]["text"], "38,50 €");
    for path in [
        statement.to_owned(),
        format!("{statement}/lines"),
        format!("/api/v1/jobs/{}/record", road.job),
        format!("/api/v1/jobs/{}/record/bundle", road.job),
    ] {
        let answer = ctx.request("GET", &path, &[bearer(SUBSCRIBER)], None).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path}");
    }
    // The firm's own job and statement: none of the Auftraggeber's routes.
    let firm = ctx.mailed_firm_key().await;
    let other = ctx.job_of("PM-4711").await;
    ctx.submit(&road.key, other).await;
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job_history")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    for (method, path, body) in [
        (
            "POST",
            format!("/api/v1/jobs/{other}/acceptance"),
            serde_json::json!({ "decision": "accept", "defects": [], "note": null }),
        ),
        (
            "POST",
            format!("/api/v1/jobs/{other}/acceptance"),
            serde_json::json!({ "decision": "object", "defects": ["other"], "note": "x" }),
        ),
        (
            "POST",
            format!("{statement}/paid"),
            serde_json::json!({ "paid_on": "2026-11-19" }),
        ),
        ("GET", statement.to_owned(), serde_json::json!({})),
        ("GET", format!("{statement}/csv"), serde_json::json!({})),
    ] {
        let answer = ctx
            .request(method, &path, &[bearer(&firm)], Some(body))
            .await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job_history")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    assert_eq!(before, after);
    ctx.close().await;
}
