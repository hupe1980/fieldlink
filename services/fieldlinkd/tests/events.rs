//! Every event the service writes is of a catalogued type and its data fits the
//! type's schema.
#![allow(
    clippy::too_many_lines,
    reason = "a test walks its road from start to end"
)]

mod common;

use std::collections::BTreeSet;

use common::{PUBLIC_URL, ctx, sample};
use fieldlink_service::events::{self, NewEvent, catalog};
use serde_json::{Value, json};

fn schema(kind: &str) -> Value {
    let path = common::repo()
        .join("schemas/events")
        .join(format!("{kind}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The part of JSON Schema the event schemas use: required keys, no key beyond the
/// stated ones, and the stated type of each value.
fn fits(data: &Value, schema: &Value, at: &str) {
    let object = data
        .as_object()
        .unwrap_or_else(|| panic!("{at} is no object"));
    let properties = schema["properties"].as_object().unwrap();
    for required in schema["required"].as_array().unwrap() {
        assert!(
            object.contains_key(required.as_str().unwrap()),
            "{at} lacks {required}"
        );
    }
    for (key, value) in object {
        let stated = properties
            .get(key)
            .unwrap_or_else(|| panic!("{at} has {key}, which its schema lacks"));
        // A type, or a type and `null`.
        let types: Vec<&str> = match &stated["type"] {
            Value::Array(types) => types.iter().filter_map(Value::as_str).collect(),
            one => one.as_str().into_iter().collect(),
        };
        if value.is_null() && types.contains(&"null") {
            continue;
        }
        let kind = types.iter().find(|kind| **kind != "null").unwrap();
        let fine = match *kind {
            "string" => value.is_string(),
            "integer" => value.is_u64(),
            "boolean" => value.is_boolean(),
            "object" => {
                fits(value, stated, &format!("{at}/{key}"));
                true
            }
            "array" => {
                for item in value.as_array().unwrap() {
                    fits(item, &stated["items"], &format!("{at}/{key}[]"));
                }
                true
            }
            other => panic!("{at}/{key}: a type the check does not know: {other}"),
        };
        assert!(fine, "{at}/{key} is not a {}", stated["type"]);
    }
}

#[tokio::test]
async fn every_event_of_the_road_fits_the_schema_of_its_type() {
    let Some(ctx) = ctx().await else { return };
    let origin = [("origin", PUBLIC_URL.to_owned())];
    // Import, call off, decline with a note, call off again, let it lapse, call off
    // again, take, cancel, a visit that is submitted with a kept photo and one that
    // ends the job: every type the service writes.
    let (paket, key) = ctx.called_off_sample().await;
    let declined = json!({ "reason": "other", "note": "Betriebsferien" });
    ctx.request(
        "POST",
        &format!("/api/v1/offers/{key}/decline"),
        &origin,
        Some(declined),
    )
    .await;
    ctx.post(&format!("/api/v1/pakete/{paket}/call-off"), json!({}))
        .await;
    ctx.state
        .clock
        .advance(&ctx.pool, time::Duration::days(30))
        .await
        .unwrap();
    fieldlinkd::passes::run(&ctx.state).await;
    ctx.post(&format!("/api/v1/pakete/{paket}/call-off"), json!({}))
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
        json!({ "reason": "doppelt" }),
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
    let path = format!("/api/v1/einsatz/visits/{visit}/submit");
    let submitted = ctx.with(&monteur, "POST", &path, Some(body)).await;
    assert_eq!(submitted.status, 200, "{}", submitted.text());
    let visit = ctx.start(&monteur, street[0]).await;
    let photo = ctx
        .stored_photo(&monteur, visit, "outcome", "schrank.jpg")
        .await;
    let finding = json!({ "outcome": "finding", "reason": "wrong-device", "note": "Typ passt nicht", "photo": photo });
    let path = format!("/api/v1/einsatz/visits/{visit}/outcome");
    let failed = ctx.with(&monteur, "POST", &path, Some(finding)).await;
    assert_eq!(failed.status, 200, "{}", failed.text());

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
    let office = ctx.mailed_firm_key().await;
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

    let mut seen = BTreeSet::new();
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
                catalog::all().contains(&kind),
                "{kind} is not in the catalogue"
            );
            fits(&event["data"], &schema(kind), kind);
            // A job's and a visit's event count per job, a statement's are 1 and 2; a
            // Paket event has no sequence.
            let counted = kind.starts_with(catalog::JOB_PATTERN.trim_end_matches('*'))
                || kind.starts_with(catalog::VISIT_PATTERN.trim_end_matches('*'))
                || kind.starts_with(catalog::STATEMENT_PATTERN.trim_end_matches('*'));
            assert_eq!(event.get("sequence").is_some(), counted, "{kind}");
            if kind == catalog::STATEMENT_SEALED {
                assert_eq!(event["sequence"], "1");
            }
            if kind == catalog::STATEMENT_PAID {
                assert_eq!(event["sequence"], "2");
            }
            // No amount, price, note or name of a person travels.
            let data = event["data"].to_string();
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
            ] {
                assert!(!data.contains(absent), "{absent} in {kind}");
            }
            seen.insert(kind.to_owned());
        }
        after = page["next"].as_i64().unwrap();
    }
    // Every type but the test event, which is never stored.
    let written: BTreeSet<String> = catalog::all()
        .into_iter()
        .filter(|kind| *kind != catalog::TEST_PING)
        .map(str::to_owned)
        .collect();
    assert_eq!(seen, written);
    let _ = sample;
    ctx.close().await;
}

#[tokio::test]
async fn a_reader_never_passes_an_event_that_is_committed_later() {
    let Some(ctx) = ctx().await else { return };
    let event = |subject: &str| NewEvent {
        job_id: None,
        kind: catalog::TEST_PING,
        subject: subject.to_owned(),
        data: json!({}),
    };
    let now = ctx.state.clock.now();
    let subjects = |page: &[events::StoredEvent]| -> Vec<String> {
        page.iter().map(|event| event.subject.clone()).collect()
    };

    // A long transaction has appended and is not yet committed …
    let mut slow = ctx.pool.begin().await.unwrap();
    events::append(&mut slow, "test", now, &[event("slow")])
        .await
        .unwrap();
    // … so a second one waits, instead of committing a later position first.
    let (pool, quick_event) = (ctx.pool.clone(), event("quick"));
    let quick = tokio::spawn(async move {
        let mut tx = pool.begin().await.unwrap();
        events::append(&mut tx, "test", now, &[quick_event])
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
