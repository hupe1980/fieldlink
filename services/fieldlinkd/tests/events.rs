//! Every event the service writes is of a catalogued type, its data fits the schema
//! its envelope names, and an event about a job carries the client's reference.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::{PUBLIC_URL, catalog, ctx, filter, sample};
use fieldlink_service::events::{self, NewEvent};
use serde_json::{Value, json};

/// Validates event data: the vendored `appointment@1` with the common definitions it
/// references, and fieldlink's own schema of every type.
struct Schemas {
    appointment: jsonschema::Validator,
    confirmation: jsonschema::Validator,
    work: jsonschema::Validator,
    own: BTreeMap<String, jsonschema::Validator>,
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn schemas() -> Schemas {
    let contracts = common::repo().join("schemas/contracts");
    let mut registry = jsonschema::Registry::new();
    for common in [
        "common/time.schema.json",
        "common/reference.schema.json",
        "profiles/erasure@1.schema.json",
        "profiles/work-request@1.schema.json",
    ] {
        let schema = read(&contracts.join(common));
        let id = schema["$id"].as_str().unwrap().to_owned();
        registry = registry.add(id, schema).unwrap();
    }
    let registry: &'static _ = Box::leak(Box::new(registry.prepare().unwrap()));
    let build = |schema: &Value| {
        jsonschema::options()
            .should_validate_formats(true)
            .with_registry(registry)
            .build(schema)
            .unwrap()
    };
    let appointment = build(&read(&contracts.join("profiles/appointment@1.schema.json")));
    let confirmation = build(&json!({ "$ref": catalog::ERASURE_CONFIRMATION }));
    let work = build(&json!({ "$ref": catalog::WORK_REQUEST }));
    let own = catalog::all()
        .map(|kind| {
            let path = common::repo().join(format!("schemas/events/v1/{kind}.json"));
            (kind.to_owned(), build(&read(&path)))
        })
        .collect();
    Schemas {
        appointment,
        confirmation,
        work,
        own,
    }
}

impl Schemas {
    /// Every fault of an envelope's data against the schemas its type names.
    fn check(&self, event: &Value) {
        let kind = event["type"].as_str().unwrap();
        let data = &event["data"];
        let own = &self.own[kind];
        let fault = |validator: &jsonschema::Validator, value: &Value| {
            let faults: Vec<String> = validator
                .iter_errors(value)
                .map(|e| e.to_string())
                .collect();
            assert!(faults.is_empty(), "{kind}: {faults:#?}\n{value:#}");
        };
        if event["dataschema"] == catalog::APPOINTMENT {
            fault(&self.appointment, data);
            fault(own, &data["extensions"]["de.fieldlink"]);
        } else if event["dataschema"] == catalog::WORK_REQUEST {
            fault(&self.work, data);
            fault(own, &data["extensions"]["de.fieldlink"]);
        } else if kind == catalog::ERASURE_CONFIRMED {
            assert_eq!(event["dataschema"], catalog::ERASURE_CONFIRMATION);
            // The Confirmation is closed: fieldlink adds no detail.
            fault(&self.confirmation, data);
        } else {
            assert_eq!(event["dataschema"], events::own_schema(kind), "{kind}");
            fault(own, data);
        }
    }
}

/// The data with every UUID and digest replaced by a stable stand-in, in the order
/// they first appear, so a sample stays the same from run to run.
fn normalised(data: &Value) -> Value {
    let mut text = data.to_string();
    let mut seen: Vec<String> = Vec::new();
    let mut at = 0;
    while at + 36 <= text.len() {
        let Some(candidate) = text.get(at..at + 36) else {
            at += 1;
            continue;
        };
        if uuid::Uuid::parse_str(candidate).is_ok() && candidate.chars().nth(8) == Some('-') {
            let candidate = candidate.to_owned();
            let n = seen
                .iter()
                .position(|known| *known == candidate)
                .unwrap_or_else(|| {
                    seen.push(candidate.clone());
                    seen.len() - 1
                });
            let stand_in = format!("00000000-0000-7000-8000-{:012}", n + 1);
            text.replace_range(at..at + 36, &stand_in);
            at += 36;
        } else {
            at += 1;
        }
    }
    while let Some(start) = text.find("sha256:").filter(|start| {
        text[start + 7..].len() >= 64 && !text[start + 7..start + 71].starts_with("000000000000")
    }) {
        text.replace_range(start + 7..start + 71, &"0".repeat(64));
    }
    let mut data = serde_json::from_str(&text).unwrap();
    pin_instants(&mut data);
    data
}

/// Every RFC 3339 instant at 07:00 UTC of its day: the test clock may have moved a
/// second between two runs.
fn pin_instants(value: &mut Value) {
    match value {
        Value::String(text) => {
            let rfc3339 = &time::format_description::well_known::Rfc3339;
            if time::OffsetDateTime::parse(text, rfc3339).is_ok() {
                *text = format!("{}T07:00:00Z", &text[..10]);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(pin_instants),
        Value::Object(members) => members.values_mut().for_each(pin_instants),
        _ => {}
    }
}

/// `value` with every string that is a UUID or a URL left empty.
fn without_ids(value: &Value) -> Value {
    match value {
        Value::String(text) if uuid::Uuid::parse_str(text).is_ok() || text.starts_with("http") => {
            Value::String(String::new())
        }
        Value::Array(items) => Value::Array(items.iter().map(without_ids).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), without_ids(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Writes the sample of a status under `tests/contracts/` when it is missing or
/// `FIELDLINK_BLESS` is set, and otherwise holds the emitter to it.
fn sample_of(status: &str, data: &Value) {
    let path = common::repo().join(format!("tests/contracts/appointment@1.{status}.json"));
    let data = normalised(data);
    let text = format!("{}\n", serde_json::to_string_pretty(&data).unwrap());
    if std::env::var_os("FIELDLINK_BLESS").is_some() || !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        text,
        "{}: the emitter changed; rerun with FIELDLINK_BLESS=1 if that is meant",
        path.display()
    );
}

#[tokio::test]
async fn every_event_of_the_road_fits_the_schema_of_its_type() {
    let Some(ctx) = ctx().await else { return };
    let origin = [("origin", PUBLIC_URL.to_owned())];
    // Import, call off, decline with a note, call off again, let it lapse, call off
    // again, take, cancel, a visit that is submitted with a kept photo and one that
    // ends the job: every type the service writes.
    let (package, key) = ctx.called_off_sample().await;
    let declined = json!({ "reason": "other", "note": "Betriebsferien" });
    ctx.request(
        "POST",
        &format!("/api/v1/offers/{key}/decline"),
        &origin,
        Some(declined),
    )
    .await;
    ctx.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
        .await;
    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(30))
        .await
        .unwrap();
    fieldlinkd::passes::run(&ctx.state).await;
    ctx.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
        .await;
    let key = ctx.offer_key().await;
    let taken = ctx
        .request(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            &origin,
            Some(json!({})),
        )
        .await;
    assert_eq!(taken.status, 200, "{}", taken.text());
    let job = ctx.get("/api/v1/jobs?q=PM-4711").await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ctx.post(
        &format!("/api/v1/jobs/{job}/cancel"),
        json!({ "reason": "Storno-Marder" }),
    )
    .await;

    let (monteur, monteur_id, _) = ctx.monteur_key("elektro-meier", "jonas-keller").await;
    let street = ctx.street_jobs("Am Markt").await;
    let done: uuid::Uuid = sqlx::query_scalar("SELECT id FROM job WHERE reference = 'PM-4712'")
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    let today = ctx.state.today().iso();
    ctx.assign(monteur_id, &[done, street[0]], &today).await;
    // The office agrees a window with one household: the Auftraggeber is told.
    let office = ctx.mailed_firm_key().await;
    let agreed = json!({ "person": "jonas-keller", "day": today, "jobs": [street[0]],
                         "agreed": { "from": "08:00", "until": "10:00" } });
    let answer = ctx
        .with(&office, "POST", "/api/v1/firm/assignments", Some(agreed))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let visit = ctx.start(&monteur, done).await;
    let old = ctx
        .stored_photo(&monteur, visit, "old-photo", "alt-zaehler.jpg")
        .await;
    let mut blurred = String::new();
    // Three pictures, none of them sharp: the third may be kept.
    for shade in [110, 120, 130] {
        let answer = ctx
            .put_photo(&monteur, visit, "new-photo", common::blurred(shade))
            .await;
        blurred = answer.json()["digest"].as_str().unwrap().to_owned();
    }
    let mut body = common::submission("1ESY1160131375", &old, &blurred);
    body["captures"]["new-photo"]["kept"] = json!({ "reason": "glare", "note": null });
    let path = format!("/api/v1/field/visits/{visit}/submit");
    let submitted = ctx.with(&monteur, "POST", &path, Some(body)).await;
    assert_eq!(submitted.status, 200, "{}", submitted.text());
    let visit = ctx.start(&monteur, street[0]).await;
    let photo = ctx
        .stored_photo(&monteur, visit, "outcome", "schrank.jpg")
        .await;
    let finding = json!({ "outcome": "finding", "reason": "wrong-device", "note": "Typ passt nicht", "photo": photo });
    let path = format!("/api/v1/field/visits/{visit}/outcome");
    let failed = ctx.with(&monteur, "POST", &path, Some(finding)).await;
    assert_eq!(failed.status, 200, "{}", failed.text());
    // The customer disputes the failed visit; the coordinator resolves it to the firm.
    for (step, body) in [
        ("dispute", json!({ "note": "Widerspruch-Uhu" })),
        ("resolution", json!({ "responsible": "firm" })),
    ] {
        let answer = ctx
            .request(
                "POST",
                &format!("/api/v1/visits/{visit}/{step}"),
                &[common::bearer(common::COORDINATOR)],
                Some(body),
            )
            .await;
        assert_eq!(answer.status, 201, "{}", answer.text());
    }
    // Another household agrees an afternoon.
    let half = json!({ "person": "jonas-keller", "day": today, "jobs": [street[1]],
                       "agreed": { "half_day": "afternoon" } });
    let answer = ctx
        .with(&office, "POST", "/api/v1/firm/assignments", Some(half))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let half_reference: String = sqlx::query_scalar("SELECT reference FROM job WHERE id = $1")
        .bind(street[1])
        .fetch_one(&ctx.pool)
        .await
        .unwrap();
    // A third agrees a window, and the Auftraggeber cancels the job: the agreed day
    // is called off, and the coordinator's words stay at home.
    let window = json!({ "person": "jonas-keller", "day": today, "jobs": [street[2]],
                         "agreed": { "from": "10:00", "until": "12:00" } });
    let answer = ctx
        .with(&office, "POST", "/api/v1/firm/assignments", Some(window))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    for agreed in [street[2], street[1]] {
        ctx.post(
            &format!("/api/v1/jobs/{agreed}/cancel"),
            json!({ "reason": "Storno-Marder" }),
        )
        .await;
    }

    // Returned, done again, accepted with a reserved defect by the client's system,
    // sealed and paid: the four types of acceptance and money.
    let decision_path = format!("/api/v1/jobs/{done}/acceptance");
    let as_coordinator = [common::bearer(common::COORDINATOR)];
    let as_system = [common::bearer(common::SYSTEM)];
    let decide = |body: serde_json::Value, token: &'static str| {
        let headers = if token == common::SYSTEM {
            &as_system
        } else {
            &as_coordinator
        };
        ctx.request("POST", &decision_path, headers, Some(body))
    };
    let returned = decide(
        json!({ "decision": "object", "defects": ["other"], "note": "Notiz-Kranich" }),
        common::COORDINATOR,
    )
    .await;
    assert_eq!(returned.status, 200, "{}", returned.text());
    ctx.assign(monteur_id, &[done], &today).await;
    ctx.submit(&monteur, done).await;
    let accepted = decide(
        json!({ "decision": "accept", "defects": ["seals-damaged"], "note": null }),
        common::SYSTEM,
    )
    .await;
    assert_eq!(accepted.status, 200, "{}", accepted.text());
    let job = accepted.json();
    let line = job["money"]["lines"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    let seal_on = line["seal_on"].as_str().unwrap().to_owned();
    let statement = line["statement_id"].as_str().unwrap().to_owned();
    // The firm objects to the line with a note, and the coordinator answers.
    let objected = ctx
        .with(
            &office,
            "POST",
            &format!("/api/v1/firm/statements/{statement}/objections"),
            Some(json!({ "line_key": line["key"], "reason": "price-wrong",
                         "note": "Einwand-Pelikan" })),
        )
        .await;
    assert_eq!(objected.status, 201, "{}", objected.text());
    let answered = ctx
        .request(
            "POST",
            &format!(
                "/api/v1/statements/{statement}/objections/{}/answer",
                objected.json()["id"].as_str().unwrap()
            ),
            &[common::bearer(common::COORDINATOR)],
            Some(json!({ "text": "Antwort-Flamingo" })),
        )
        .await;
    assert_eq!(answered.status, 200, "{}", answered.text());
    ctx.clock_to(&format!("{seal_on}T00:01:00+01:00")).await;
    let paid = ctx
        .request(
            "POST",
            &format!("/api/v1/statements/{statement}/paid"),
            &[common::bearer(common::COORDINATOR)],
            Some(json!({ "paid_on": seal_on })),
        )
        .await;
    assert_eq!(paid.status, 200, "{}", paid.text());
    let erased = ctx
        .request(
            "POST",
            "/api/v1/erasures",
            &[common::bearer(common::SYSTEM)],
            Some(json!({
                "specversion": "1.0", "id": "erasure-1", "source": "urn:esales:test",
                "type": "de.esales.party.erased", "dataschema": catalog::ERASURE,
                "data": { "profile": "erasure@1", "subject": { "kind": "party", "id": "P-1" },
                          "basis": "request", "erased_at": "2026-11-19T07:00:00Z" }
            })),
        )
        .await;
    assert_eq!(erased.status, 200, "{}", erased.text());

    let schemas = schemas();
    let mut samples = BTreeMap::new();
    let mut disputed = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut called_off = BTreeSet::new();
    let mut after = 0;
    loop {
        let page = ctx
            .get(&format!("/api/v1/events?after={after}&limit=500"))
            .await;
        let items = page["items"].as_array().unwrap();
        if items.is_empty() {
            break;
        }
        for event in items {
            let kind = event["type"].as_str().unwrap();
            assert!(
                catalog::all().any(|known| known == kind),
                "{kind} is not in the catalogue"
            );
            schemas.check(event);
            if kind == catalog::VISIT_CANCELLED {
                called_off.insert(event["subject"].as_str().unwrap().to_owned());
            }
            // About a job: its reference in the data, the subject and the partition key.
            let about_job = kind.contains(&format!(".{}.", filter::JOB))
                || kind.contains(&format!(".{}.", filter::VISIT));
            assert_eq!(
                event["data"].get("client_reference").is_some(),
                about_job,
                "{kind}"
            );
            if about_job {
                assert_eq!(
                    event["data"]["client_reference"], event["subject"],
                    "{kind}"
                );
            }
            // Every envelope names its aggregate, its command and who acted; a firm's
            // work names the firm, never the person.
            assert_eq!(event["partitionkey"], event["subject"], "{kind}");
            assert!(event["correlationid"].as_str().is_some(), "{kind}");
            let authtype = event["authtype"].as_str().unwrap();
            assert!(
                ["user", "app_user", "service_account", "system"].contains(&authtype),
                "{kind}: {authtype}"
            );
            assert_eq!(
                event.get("authid").is_none(),
                authtype == "system",
                "{kind}"
            );
            if authtype == "app_user" {
                assert!(
                    event["authid"].as_str().unwrap().starts_with("firm:"),
                    "{kind}"
                );
            }
            if let Some(sequence) = event["sequence"].as_str() {
                assert!(
                    sequence.len() == 10 && sequence.bytes().all(|b| b.is_ascii_digit()),
                    "{kind}: {sequence}"
                );
            }
            let personal = !kind.contains(".package.");
            assert_eq!(event["dataclassification"], "confidential", "{kind}");
            assert_eq!(event.get("dataregulation").is_some(), personal, "{kind}");
            if event["dataschema"] == catalog::APPOINTMENT {
                let data = &event["data"];
                let status = data["status"].as_str().unwrap();
                let appointment = data["appointment"]["id"].as_str().unwrap().to_owned();
                let name = if data.get("half_day").is_some() {
                    format!("{status}.half-day")
                } else if data.get("disputed").is_some() {
                    disputed.insert(appointment);
                    format!("{status}.disputed")
                } else if disputed.contains(&appointment) {
                    format!("{status}.resolved")
                } else {
                    status.to_owned()
                };
                samples.entry(name).or_insert_with(|| data.clone());
            }
            // A job's and a visit's event count per job, a statement's are 1 and 2; a
            // package event has no sequence.
            let counted = kind.contains(&format!(".{}.", filter::JOB))
                || kind.contains(&format!(".{}.", filter::VISIT))
                || kind.contains(&format!(".{}.", filter::STATEMENT));
            assert_eq!(event.get("sequence").is_some(), counted, "{kind}");
            if kind == catalog::STATEMENT_SEALED {
                assert_eq!(event["sequence"], "0000000001");
            }
            if kind == catalog::STATEMENT_PAID {
                assert_eq!(event["sequence"], "0000000002");
            }
            // No amount, price, note or name of a person travels.
            // Ids are random: one may hold the digits of an amount.
            let data = without_ids(&event["data"]).to_string();
            for absent in [
                "38,50",
                "3850",
                "38.50",
                "12,00",
                "Notiz-Kranich",
                "Jonas",
                "Keller",
                "Typ passt nicht",
                "Einwand-Pelikan",
                "Antwort-Flamingo",
                "Storno-Marder",
                "Widerspruch-Uhu",
            ] {
                assert!(!data.contains(absent), "{absent} in {kind}");
            }
            let envelope = event.to_string();
            for name in ["Jonas", "Keller"] {
                assert!(!envelope.contains(name), "{name} in the envelope of {kind}");
            }
            seen.insert(kind.to_owned());
        }
        after = page["next"].as_i64().unwrap();
    }
    // Every type but the test event, which is never stored, and the work order's,
    // whose road is `work_orders.rs`.
    let written: BTreeSet<String> = catalog::all()
        .filter(|kind| ![catalog::TEST_PING, catalog::WORK_ORDER_CHANGED].contains(kind))
        .map(str::to_owned)
        .collect();
    assert_eq!(seen, written);
    // PM-4711 was placed and cancelled before any day was agreed: no call-off.
    assert!(!called_off.contains("PM-4711"), "{called_off:?}");
    assert!(called_off.contains(&half_reference));
    let statuses: Vec<&str> = samples.keys().map(String::as_str).collect();
    assert_eq!(
        statuses,
        [
            "cancelled",
            "cancelled.half-day",
            "completed",
            "confirmed",
            "confirmed.half-day",
            "failed",
            "failed.disputed",
            "failed.resolved"
        ]
    );
    for (status, data) in &samples {
        sample_of(status, data);
    }
    assert_eq!(samples["confirmed"]["from"], "08:00");
    assert_eq!(samples["confirmed"]["performer"], "Elektro Meier GmbH");
    assert_eq!(samples["failed"]["responsible"], "client");
    assert_eq!(samples["failed.disputed"]["disputed"], true);
    assert_eq!(samples["failed.resolved"]["responsible"], "firm");
    assert_eq!(samples["confirmed.half-day"]["half_day"], "afternoon");
    // A call-off names the day and the slot that were agreed, and no one to blame.
    let cancelled = &samples["cancelled"];
    assert_eq!(cancelled["on"]["date"], today);
    assert_eq!(
        (&cancelled["from"], &cancelled["until"]),
        (&json!("10:00"), &json!("12:00"))
    );
    assert_eq!(cancelled["reason"], "Vom Auftraggeber storniert");
    assert!(cancelled.get("responsible").is_none() && cancelled.get("disputed").is_none());
    let half_off = &samples["cancelled.half-day"];
    assert_eq!(half_off["half_day"], "afternoon");
    assert!(half_off.get("from").is_none() && half_off.get("until").is_none());
    let _ = sample;
    ctx.close().await;
}

#[tokio::test]
async fn a_reader_never_passes_an_event_that_is_committed_later() {
    let Some(ctx) = ctx().await else { return };
    let event = |subject: &str| NewEvent {
        job_id: None,
        kind: fieldlinkd::kinds::TEST_PING,
        subject: subject.to_owned(),
        data: json!({}),
    };
    let now = ctx.state.clock.now();
    let subjects = |page: &[events::StoredEvent]| -> Vec<String> {
        page.iter().map(|event| event.subject.clone()).collect()
    };

    // A long transaction has appended and is not yet committed …
    let mut slow = ctx.pool.begin().await.unwrap();
    events::append(
        &mut slow,
        "test",
        now,
        &events::Command::pass(),
        &[event("slow")],
    )
    .await
    .unwrap();
    // … so a second one waits, instead of committing a later position first.
    let (pool, quick_event) = (ctx.pool.clone(), event("quick"));
    let quick = tokio::spawn(async move {
        let mut tx = pool.begin().await.unwrap();
        events::append(
            &mut tx,
            "test",
            now,
            &events::Command::pass(),
            &[quick_event],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!quick.is_finished(), "the second append did not wait");
    let seen = events::page(&ctx.pool, 0, 100).await.unwrap();
    assert!(seen.is_empty(), "{:?}", subjects(&seen));
    let next = seen.last().map_or(0, |event| event.seq);

    slow.commit().await.unwrap();
    quick.await.unwrap();
    // Reading on from where the reader stood finds both, in the order of their commits.
    let rest = events::page(&ctx.pool, next, 100).await.unwrap();
    assert_eq!(subjects(&rest), ["slow", "quick"]);
    assert!(rest[0].seq < rest[1].seq);
    ctx.close().await;
}

#[tokio::test]
async fn an_event_whose_envelope_cannot_be_built_is_never_stored() {
    let Some(ctx) = ctx().await else { return };
    let now = ctx.state.clock.now();
    let event = |subject: &str| NewEvent {
        job_id: None,
        kind: fieldlinkd::kinds::TEST_PING,
        subject: subject.to_owned(),
        data: json!({}),
    };
    let mut tx = ctx.pool.begin().await.unwrap();
    // A noncharacter is no CloudEvents String: the whole append is refused, so no
    // reader and no delivery ever meets the event.
    let refused = events::append(
        &mut tx,
        "test",
        now,
        &events::Command::pass(),
        &[event("fine"), event("PM-\u{FDD0}")],
    )
    .await;
    assert!(
        matches!(refused, Err(sqlx::Error::Encode(_))),
        "{refused:?}"
    );
    tx.commit().await.unwrap();
    assert!(events::page(&ctx.pool, 0, 10).await.unwrap().is_empty());
    ctx.close().await;
}
