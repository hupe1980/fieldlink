//! Requested work on the road: what becomes a job and what is refused, what the
//! asset register hears, and what an erasure takes back from it.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use axum::http::StatusCode;
use common::{COORDINATOR, Ctx, Options, SUBSCRIBER, SYSTEM, bearer, catalog, repo};
use serde_json::{Value, json};
use uuid::Uuid;

const FIRM: &str = "elektro-meier";
const PATH: &str = "/api/v1/workOrder";

async fn field_work() -> Option<Ctx> {
    common::ctx_with(Options {
        catalog_dir: repo().join("catalog/example-field-work"),
        data_dir: repo().join("examples/field-work"),
        ..Options::default()
    })
    .await
}

fn sample() -> Value {
    let path = repo().join("examples/field-work/work-request.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The sample with one line, under another reference.
fn single(reference: &str, due: &str) -> Value {
    let mut request = sample();
    request["client_reference"] = json!(reference);
    request["due_date"] = json!(due);
    request["lines"].as_array_mut().unwrap().truncate(1);
    request
}

async fn send(ctx: &Ctx, request: &Value) -> common::Answer {
    ctx.request("POST", PATH, &[bearer(SYSTEM)], Some(request.clone()))
        .await
}

async fn order(ctx: &Ctx, request: &Value) -> Value {
    let answer = send(ctx, request).await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text());
    answer.json()
}

/// The data of every stored event of a work order, oldest first.
async fn heard(ctx: &Ctx, reference: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT data FROM event WHERE type = $1 AND subject = $2 ORDER BY seq")
        .bind(catalog::WORK_ORDER_CHANGED)
        .bind(reference)
        .fetch_all(&ctx.pool)
        .await
        .unwrap()
}

/// The states of the whole and of its lines.
fn states(document: &Value) -> Vec<&str> {
    let lines = document["lines"].as_array().unwrap();
    std::iter::once(&document["state"])
        .chain(lines.iter().map(|line| &line["state"]))
        .map(|state| state.as_str().unwrap())
        .collect()
}

fn validator() -> jsonschema::Validator {
    let read = |path: &str| -> Value {
        let path = repo().join("schemas/contracts").join(path);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let mut registry = jsonschema::Registry::new();
    for path in ["common/time.schema.json", "common/reference.schema.json"] {
        let schema = read(path);
        let id = schema["$id"].as_str().unwrap().to_owned();
        registry = registry.add(id, schema).unwrap();
    }
    let registry: &'static _ = Box::leak(Box::new(registry.prepare().unwrap()));
    jsonschema::options()
        .should_validate_formats(true)
        .with_registry(registry)
        .build(&read("profiles/work-request@1.schema.json"))
        .unwrap()
}

/// Holds an outcome to the profile and to its sample, which the stack's own checker
/// reads. Ids, digests and instants change from run to run.
fn hold(name: &str, data: &Value) {
    let faults: Vec<String> = validator()
        .iter_errors(data)
        .map(|e| e.to_string())
        .collect();
    assert!(faults.is_empty(), "{faults:#?}\n{data:#}");
    let mut text = data.to_string();
    let mut seen: Vec<String> = Vec::new();
    for (at, _) in data.to_string().char_indices() {
        let Some(found) = text.get(at..at + 36).filter(|t| Uuid::parse_str(t).is_ok()) else {
            continue;
        };
        let found = found.to_owned();
        let n = seen.iter().position(|id| *id == found).unwrap_or_else(|| {
            seen.push(found.clone());
            seen.len() - 1
        });
        text.replace_range(
            at..at + 36,
            &format!("00000000-0000-7000-8000-{:012}", n + 1),
        );
    }
    for (at, _) in text.clone().match_indices("sha256:") {
        text.replace_range(at + 7..at + 71, &"0".repeat(64));
    }
    for (at, _) in text.clone().match_indices("T0") {
        if text.get(at + 9..at + 10) == Some("Z") {
            text.replace_range(at..at + 10, "T07:00:00Z");
        }
    }
    let value: Value = serde_json::from_str(&text).unwrap();
    let text = format!("{}\n", serde_json::to_string_pretty(&value).unwrap());
    let path = repo().join(format!("tests/contracts/work-request@1.{name}.json"));
    if std::env::var_os("FIELDLINK_BLESS").is_some() || !path.exists() {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        stored,
        text,
        "{}: rerun with FIELDLINK_BLESS=1 if meant",
        path.display()
    );
}

/// The jobs of a work order called off, taken and given to Jonas Keller; his key and
/// the jobs in the order of the lines.
async fn placed(ctx: &Ctx, reference: &str) -> (String, Vec<Uuid>) {
    let package: Uuid =
        sqlx::query_scalar("SELECT package_id FROM job WHERE reference = $1 || '#1'")
            .bind(reference)
            .fetch_one(&ctx.pool)
            .await
            .unwrap();
    ctx.take(&package.to_string()).await;
    let jobs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT l.job_id FROM work_line l JOIN work_order o ON o.id = l.work_order_id
         WHERE o.reference = $1 ORDER BY l.position",
    )
    .bind(reference)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    let (key, monteur, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    ctx.assign(monteur, &jobs, &ctx.state.today().iso()).await;
    (key, jobs)
}

/// Submits a visit with everything the sample job type asks for.
async fn submit(ctx: &Ctx, key: &str, job: Uuid, serial: &str, seals: &str) {
    let visit = ctx.start(key, job).await;
    let old = ctx
        .stored_photo(key, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let new = ctx
        .stored_photo(key, visit, "new-photo", "neu-zaehler.jpg")
        .await;
    let mut body = common::submission(serial, &old, &new);
    let captures = &mut body["captures"];
    captures["old-reading"]["values"] = json!({ "1.8.0": "018342.7" });
    captures["new-reading"]["values"] = json!({ "1.8.0": "0" });
    captures["marks"]["option"] = json!(seals);
    captures["new-number"] = json!({ "kind": "text", "value": "1ESY1160777001" });
    captures["new-approval"] = json!({ "kind": "text", "value": "DE-16-MI003-PTB012" });
    captures["new-marking-year"] = json!({ "kind": "text", "value": "2026" });
    let path = format!("/api/v1/field/visits/{visit}/submit");
    let answer = ctx.with(key, "POST", &path, Some(body)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
}

async fn accept(ctx: &Ctx, job: Uuid) {
    ctx.post(
        &format!("/api/v1/jobs/{job}/acceptance"),
        json!({ "decision": "accept", "defects": [], "note": null }),
    )
    .await;
}

#[tokio::test]
async fn a_request_becomes_a_job_per_line_once() {
    let Some(ctx) = field_work().await else {
        return;
    };
    let request = sample();
    // Both arrive at once: one creates, the other finds.
    let (one, two) = tokio::join!(send(&ctx, &request), send(&ctx, &request));
    let mut statuses = [one.status, two.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CREATED],
        "{}",
        one.text()
    );
    let created = one.json();
    assert_eq!(created, two.json());
    assert_eq!(states(&created), ["acknowledged"; 3]);
    hold("acknowledged", &created);
    let id = created["work_order"]["id"].as_str().unwrap();
    assert_eq!(ctx.get(&format!("{PATH}/{id}")).await, created);
    assert_eq!(
        (ctx.count("job").await, ctx.count("work_order").await),
        (2, 1)
    );

    let job = ctx.job_of("register:plan/P-7/0042#1").await;
    let job = ctx.get(&format!("/api/v1/jobs/{job}")).await;
    // The address is the operator's, the device is compared by its identification.
    assert_eq!(job["street"], "Lindenstraße");
    assert_eq!(job["serial"], "1EMH0012345678");
    assert_eq!(job["customer_name"], Value::Null);
    assert_eq!(job["document"]["install"], "eBZD");
    assert_eq!(
        job["document"]["assets"],
        json!(["DE0001234567890000000000000012345", "Z-100233"])
    );
    let shown = &job["work_order"];
    assert_eq!(
        (&shown["line"], &shown["plan"]),
        (&json!("1"), &json!("P-7"))
    );
    assert_eq!(shown["cause_label"], "Eichfrist endet");
    assert_eq!(shown["lines"].as_array().unwrap().len(), 2);

    // Another content under the reference changes nothing.
    let mut other = request.clone();
    other["due_date"] = json!("2027-11-30");
    let answer = send(&ctx, &other).await;
    assert_eq!(
        answer.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        answer.text()
    );
    assert_eq!(answer.json()["code"], "idempotency-mismatch");
    // Work that was taken stays taken, also once its due day has passed.
    ctx.clock_to("2028-01-03T08:00:00+01:00").await;
    assert_eq!(send(&ctx, &request).await.status, StatusCode::OK);
    assert_eq!(ctx.count("job").await, 2);
    ctx.close().await;
}

/// The request as other bytes of the same content: its members in reverse order, spaced.
fn reordered(request: &Value) -> Vec<u8> {
    let members: Vec<String> = request
        .as_object()
        .unwrap()
        .iter()
        .rev()
        .map(|(name, value)| format!("\n  {}: {}", json!(name), value))
        .collect();
    format!("{{{}\n}}", members.join(",")).into_bytes()
}

async fn send_keyed(ctx: &Ctx, key: &str, body: Vec<u8>) -> common::Answer {
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(PATH)
        .header("authorization", format!("Bearer {SYSTEM}"))
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .body(axum::body::Body::from(body))
        .unwrap();
    ctx.send(request).await
}

#[tokio::test]
async fn the_reference_is_the_key_with_or_without_the_header_for_as_long_as_it_lasts() {
    let Some(ctx) = field_work().await else {
        return;
    };
    let request = single("register:rehearsal/1", "2027-03-31");
    let reference = request["client_reference"].as_str().unwrap();
    let bytes = request.to_string().into_bytes();

    // A header that names another reference is refused before anything is stored.
    let answer = send_keyed(&ctx, "register:rehearsal/2", bytes.clone()).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.text());
    assert_eq!(answer.json()["code"], "reference-mismatch");
    assert_eq!(
        (ctx.count("work_order").await, ctx.count("job").await),
        (0, 0)
    );

    let answer = send_keyed(&ctx, reference, bytes).await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text());
    let id = answer.json()["work_order"]["id"].clone();

    // The same content in other bytes, keyed or not, now and a month later: the work
    // order as it is, never a replay of the first answer.
    for later in ["2027-01-04T08:00:00+01:00", "2027-02-04T08:00:00+01:00"] {
        ctx.clock_to(later).await;
        let keyed = send_keyed(&ctx, reference, reordered(&request)).await;
        let plain = send(&ctx, &request).await;
        for answer in [&keyed, &plain] {
            assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
            assert_eq!(answer.json()["work_order"]["id"], id);
            assert!(answer.headers.get("idempotent-replayed").is_none());
        }
    }
    assert_eq!(ctx.count("job").await, 1);
    assert_eq!(ctx.count("idempotency_key").await, 0);

    // Other content under the reference, keyed: refused for good.
    let mut other = request.clone();
    other["due_date"] = json!("2027-04-30");
    let answer = send_keyed(&ctx, reference, other.to_string().into_bytes()).await;
    assert_eq!(
        answer.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        answer.text()
    );
    assert_eq!(answer.json()["code"], "idempotency-mismatch");
    assert_eq!(ctx.count("job").await, 1);
    ctx.close().await;
}

#[tokio::test]
async fn a_request_that_cannot_be_work_names_its_fields_and_leaves_nothing() {
    let Some(ctx) = field_work().await else {
        return;
    };
    let faults = |answer: &common::Answer| -> Vec<String> {
        assert_eq!(
            answer.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            answer.text()
        );
        let body = answer.json();
        let list = body["faults"].as_array().cloned().unwrap_or_default();
        list.iter()
            .map(|fault| {
                let (field, code) = (&fault["field"], &fault["code"]);
                format!("{} {}", field.as_str().unwrap(), code.as_str().unwrap())
            })
            .collect()
    };
    let with = |pointer: &str, value: Value| {
        let mut request = sample();
        *request.pointer_mut(pointer).unwrap() = value;
        request
    };
    let address = json!({ "street": "Am Markt", "postal_code": "4814", "city": "Musterstadt" });
    let mut abroad = address.clone();
    abroad["house_number"] = json!("1");
    abroad["country"] = json!("AT");
    let mut placed = sample();
    placed["site"]["address"] = address;
    let mut foreign = sample();
    foreign["site"]["address"] = abroad;
    let mut many = sample();
    let line = many["lines"][0].clone();
    many["lines"] = json!(vec![line; 21]);
    for (request, expected) in [
        // One good line does not save the other.
        (
            with("/lines/1/medium", json!("gas")),
            &["/lines/1/kind no-job-type"][..],
        ),
        (with("/lines/1/id", json!("1")), &["/lines/1/id duplicate"]),
        (
            with("/site/id", json!("site-0")),
            &["/site/address missing"],
        ),
        (
            with("/market_precondition", json!("pending")),
            &["/market_precondition market-pending"],
        ),
        // Said once, although it spoils both lines.
        (
            with("/due_date", json!("2026-11-18")),
            &["/due_date due-in-the-past"],
        ),
        (with("/site/id", json!("a\nb")), &["/site/id invalid-text"]),
        (
            placed,
            &[
                "/site/address/house_number missing",
                "/site/address/postal_code invalid-postcode",
            ],
        ),
        (foreign, &["/site/address/country abroad"]),
        (many, &["/lines profile"]),
        (
            json!({}),
            &[" profile", " profile", " profile", " profile", " profile"],
        ),
    ] {
        assert_eq!(faults(&send(&ctx, &request).await), expected);
    }
    let huge = with("/lines/0/id", json!("x".repeat(70_000)));
    assert_eq!(
        send(&ctx, &huge).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    let firm = ctx.firm_key(FIRM).await;
    let (monteur, _, _) = ctx.monteur_key(FIRM, "jonas-keller").await;
    let unknown = format!("{PATH}/{}", Uuid::now_v7());
    for key in [firm.as_str(), monteur.as_str(), SUBSCRIBER] {
        let posted = ctx.with(key, "POST", PATH, Some(sample())).await;
        let read = ctx.with(key, "GET", &unknown, None).await;
        assert_eq!(
            (posted.status, read.status),
            (StatusCode::FORBIDDEN, StatusCode::FORBIDDEN)
        );
    }
    let read = ctx.with(COORDINATOR, "GET", &unknown, None).await;
    assert_eq!(read.status, StatusCode::NOT_FOUND);
    for table in ["job", "work_order", "event", "arrival"] {
        assert_eq!(ctx.count(table).await, 0, "{table}");
    }
    ctx.close().await;

    let Some(plain) = common::ctx().await else {
        return;
    };
    let answer = send(&plain, &sample()).await;
    assert_eq!(
        answer.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        answer.text()
    );
    plain.close().await;
}

#[tokio::test]
async fn the_register_hears_every_change_and_an_erasure_takes_the_readings_back() {
    let Some(ctx) = field_work().await else {
        return;
    };
    let request = sample();
    let reference = request["client_reference"].as_str().unwrap().to_owned();
    let id = order(&ctx, &request).await["work_order"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (key, jobs) = placed(&ctx, &reference).await;
    let events = heard(&ctx, &reference).await;
    assert_eq!(events.len(), 2);
    assert_eq!(states(&events[1]), ["inProgress"; 3]);
    assert_eq!(events[1]["firm"], FIRM);

    // A submission may come back: nobody is told it is done.
    submit(&ctx, &key, jobs[0], "1EMH0012345678", "damaged").await;
    assert_eq!(heard(&ctx, &reference).await.len(), 2);
    accept(&ctx, jobs[0]).await;
    let events = heard(&ctx, &reference).await;
    assert_eq!(events.len(), 3);
    assert_eq!(
        states(&events[2]),
        ["inProgress", "completed", "inProgress"]
    );
    let line = &events[2]["lines"][0];
    assert_eq!(line["done_on"], ctx.state.today().iso());
    assert_eq!(line["metrology_concern"]["code"], "seal-broken");
    let (removed, installed) = (&line["removed"], &line["installed"]);
    assert_eq!(
        (&removed["number"], &removed["seals_intact"]),
        (&json!("Z-100233"), &json!(false))
    );
    assert_eq!(removed["readings"][0]["obis"], "1-0:1.8.0");
    assert_eq!(removed["readings"][0]["value"], "18342.7");
    assert_eq!(installed["identification"], "1ESY1160777001");
    assert_eq!(
        (&installed["serial"], &installed["marking_year"]),
        (&json!("60777001"), &json!(2026))
    );
    assert!(installed.get("seals_intact").is_none() && installed.get("number").is_none());
    // The photo is where the event says it is, under the register's own credential.
    let evidence = line["evidence"][0].clone();
    let href = evidence["ref"]
        .as_str()
        .unwrap()
        .strip_prefix(common::PUBLIC_URL)
        .unwrap();
    let photo = ctx.with(SYSTEM, "GET", href, None).await;
    assert_eq!(photo.status, StatusCode::OK);

    // Nobody home twice: the second line fails for good.
    for note in ["Hund im Garten", "Frau Beispiel verreist"] {
        let outcome = json!({ "outcome": "nobody-home", "note": note, "photo": "sample" });
        ctx.fail(&key, jobs[1], outcome).await;
    }
    let events = heard(&ctx, &reference).await;
    assert_eq!(events.len(), 4);
    let last = &events[3];
    assert_eq!(states(last), ["partial", "completed", "failed"]);
    assert_eq!(last["reason"]["code"], "access.denied");
    // What was said of the line that ended is said again, unchanged.
    assert_eq!(&last["lines"][0], line);
    hold("partial", last);
    let words = last.to_string();
    for absent in [
        "Hund",
        "Beispiel",
        "Lindenstraße",
        "48143",
        "Jonas",
        "Keller",
    ] {
        assert!(!words.contains(absent), "{absent}");
    }
    assert_eq!(&ctx.get(&format!("{PATH}/{id}")).await, last);

    // The result an event names is the job's.
    let named = &last["extensions"]["de.fieldlink"]["lines"][0];
    assert_eq!(named["job_id"], jobs[0].to_string());
    let result = ctx.get(&format!("/api/v1/jobs/{}/result", jobs[0])).await;
    assert_eq!(result["new_device"]["plate"]["number"], "1ESY1160777001");

    let erased = json!({
        "specversion": "1.0", "id": "erase-1", "source": "urn:test:tenant:a",
        "type": "de.test.erased", "dataschema": "urn:open-utility-stack:erasure:1",
        "data": {
            "profile": "erasure@1", "client_reference": "dsar-1",
            "subject": { "kind": "job", "id": format!("{reference}#1") },
            "basis": "request", "erased_at": "2026-11-19T07:30:00Z"
        }
    });
    ctx.post("/api/v1/erasures", erased).await;
    let events = heard(&ctx, &reference).await;
    assert_eq!(events.len(), 4, "an erasure changes no state");
    let mut documents = events.clone();
    documents.push(ctx.get(&format!("{PATH}/{id}")).await);
    for document in &documents {
        let line = &document["lines"][0];
        assert!(!document.to_string().contains("18342.7"));
        assert!(line.get("evidence").is_none() && !line.to_string().contains("readings"));
        assert!(validator().is_valid(document));
    }
    assert_eq!(events[3]["lines"][0]["installed"]["serial"], "60777001");
    assert_eq!(states(&events[3]), ["partial", "completed", "failed"]);
    // Nothing else may touch an event, not even the owner.
    let touched = sqlx::query("UPDATE event SET data = '{}'::jsonb")
        .execute(&ctx.owner)
        .await;
    assert!(touched.is_err());
    ctx.close().await;
}

#[tokio::test]
async fn a_work_order_ends_completed_or_cancelled() {
    let Some(ctx) = field_work().await else {
        return;
    };
    order(&ctx, &single("done", "2027-03-31")).await;
    let (key, jobs) = placed(&ctx, "done").await;
    submit(&ctx, &key, jobs[0], "1EMH0012345678", "intact").await;
    // Returned for rework and submitted again: the register hears of neither.
    let before = heard(&ctx, "done").await;
    ctx.post(
        &format!("/api/v1/jobs/{}/acceptance", jobs[0]),
        json!({ "decision": "object", "defects": ["photo-unusable"], "note": null }),
    )
    .await;
    let monteur = sqlx::query_scalar("SELECT id FROM monteur WHERE person = 'jonas-keller'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    ctx.assign(monteur, &jobs, &ctx.state.today().iso()).await;
    submit(&ctx, &key, jobs[0], "1EMH0012345678", "intact").await;
    assert_eq!(heard(&ctx, "done").await, before);
    accept(&ctx, jobs[0]).await;
    let events = heard(&ctx, "done").await;
    assert_eq!(events.len(), before.len() + 1);
    let last = events.last().unwrap();
    assert_eq!(states(last), ["completed"; 2]);
    assert_eq!(last["lines"][0]["removed"]["seals_intact"], true);
    assert!(last.get("reason").is_none());
    hold("completed", last);

    order(&ctx, &single("off", "2027-04-30")).await;
    let job = ctx.job_of("off#1").await;
    let words = json!({ "reason": "Storno-Marder" });
    ctx.post(&format!("/api/v1/jobs/{job}/cancel"), words).await;
    let events = heard(&ctx, "off").await;
    let last = events.last().unwrap();
    assert_eq!(states(last), ["cancelled"; 2]);
    assert_eq!(last["reason"]["code"], "withdrawn");
    assert!(!last.to_string().contains("Marder"));
    hold("cancelled", last);
    ctx.close().await;
}

#[tokio::test]
async fn the_visits_of_a_plan_and_month_are_one_package() {
    let Some(ctx) = field_work().await else {
        return;
    };
    let mut other = single("e", "2027-03-12");
    other["cause"]["plan"] = json!("P-8");
    let mut loose = single("f", "2027-03-12");
    loose.as_object_mut().unwrap().remove("cause");
    for request in [
        single("a", "2027-03-01"),
        single("b", "2027-03-31"),
        single("c", "2027-04-01"),
        other,
        loose,
    ] {
        order(&ctx, &request).await;
    }
    let packages = ctx.get("/api/v1/packages?state=proposed").await;
    let mut found: Vec<(Option<&str>, u64, &str)> = packages["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| {
            let due = package["last_due"].as_str().unwrap();
            (
                package["plan"].as_str(),
                package["count"].as_u64().unwrap(),
                due,
            )
        })
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            (None, 1, "2027-03-12"),
            (Some("P-7"), 1, "2027-04-01"),
            (Some("P-7"), 2, "2027-03-31"),
            (Some("P-8"), 1, "2027-03-12"),
        ]
    );
    // What is called off is closed: a late visit is another package.
    placed(&ctx, "a").await;
    order(&ctx, &single("d", "2027-03-15")).await;
    let packages = ctx.get("/api/v1/packages?state=proposed").await;
    assert_eq!(packages["items"].as_array().unwrap().len(), 4);
    ctx.close().await;
}

#[test]
fn a_mapping_or_a_site_that_cannot_work_stops_the_start_naming_both_files() {
    let dir = std::env::temp_dir().join(format!("fieldlink-test-{}", Uuid::now_v7().simple()));
    for sub in ["firms", "frameworks"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for name in [
        "auftraggeber.toml",
        "firms/elektro-meier.toml",
        "frameworks/elektro-meier.toml",
        "work-requests.toml",
        "sites.csv",
    ] {
        let text = std::fs::read_to_string(repo().join("examples/field-work").join(name)).unwrap();
        let text = match name {
            "work-requests.toml" => text.replace("\"turnuswechsel\"", "\"nirgends\""),
            "sites.csv" => format!("{text}site-4711;Ring;1;;48143;Musterstadt\n"),
            _ => text,
        };
        std::fs::write(dir.join(name), text).unwrap();
    }
    let catalog = repo().join("catalog/example-field-work");
    let error = fieldlinkd::load::load(&catalog, &dir)
        .unwrap_err()
        .to_string();
    std::fs::remove_dir_all(&dir).unwrap();
    for said in ["work-requests.toml", "nirgends", "sites.csv"] {
        assert!(error.contains(said), "{said}: {error}");
    }
}
