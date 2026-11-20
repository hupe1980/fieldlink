//! The result document: its bytes, its schema, and that it holds nothing the input
//! did not.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{id, register, sample};
use fieldlink::result::{
    Entered, FailedVisit, Kept, ResultCapture, ResultInput, ResultJob, SubmittedVisit,
    device_change,
};
use fieldlink::{JobType, KeepReason, Outcome, OutcomeReason, Party};
use proptest::prelude::*;
use serde_json::{Value, json};

const SCHEMA: &str = include_str!("../../../schemas/results/device-change.v1.json");

fn validator() -> jsonschema::Validator {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn job_type() -> JobType {
    sample().job(&common::job()).unwrap().clone()
}

fn digest(byte: char) -> String {
    format!("sha256:{}", byte.to_string().repeat(64))
}

fn photo(byte: char, sharpness: u32, kept: Option<Kept>) -> ResultCapture {
    ResultCapture::Photo {
        digest: digest(byte),
        sharpness,
        threshold: 100,
        kept,
    }
}

fn readings(first: &str, second: &str) -> ResultCapture {
    ResultCapture::Reading(BTreeMap::from([
        ("1.8.1".to_owned(), first.to_owned()),
        ("1.8.2".to_owned(), second.to_owned()),
    ]))
}

fn job() -> ResultJob {
    ResultJob {
        id: "0193a5c2-0000-7000-8000-000000000001".to_owned(),
        reference: "PM-4711".to_owned(),
        assets: vec!["DE0005620000000000000000000012345".to_owned()],
        catalog_version: sample().version().as_str().to_owned(),
        registers: vec![register("1.8.1"), register("1.8.2")],
    }
}

fn failed(attempt: u8) -> FailedVisit {
    FailedVisit {
        attempt,
        ended_at: "2026-11-20T10:15:00Z".to_owned(),
        outcome: Outcome::NoAccess,
        reason: Some(OutcomeReason::RoomLocked),
        party: Party::Customer,
        photo: Some(digest('d')),
        note: Some("Hausmeister nicht erreichbar".to_owned()),
    }
}

fn submitted() -> SubmittedVisit {
    let kept = Kept {
        reason: KeepReason::TooDark,
        note: None,
    };
    SubmittedVisit {
        id: "0193a5c2-0000-7000-8000-000000000002".to_owned(),
        attempt: 1,
        started_at: "2026-11-24T09:31:07Z".to_owned(),
        ended_at: "2026-11-24T09:52:40Z".to_owned(),
        firm_id: "elektro-meier".to_owned(),
        firm_name: "Elektro Meier GmbH".to_owned(),
        person_id: "jonas-keller".to_owned(),
        captures: BTreeMap::from([
            (
                id("old-serial"),
                ResultCapture::Scan {
                    raw: "1ESY1160123456".to_owned(),
                    entered: Entered::Typed,
                },
            ),
            (id("old-reading"), readings("45210.5", "1200")),
            (id("old-photo"), photo('a', 412, None)),
            (
                id("new-serial"),
                ResultCapture::Scan {
                    raw: "{V1\r\nAA1ESY1160777001\r\n}".to_owned(),
                    entered: Entered::Scanned,
                },
            ),
            (id("new-reading"), readings("0", "0")),
            (id("new-photo"), photo('b', 61, Some(kept))),
            (id("marks"), ResultCapture::Choice("intact".to_owned())),
        ]),
    }
}

fn done() -> ResultInput {
    ResultInput {
        job: job(),
        submitted: Some(submitted()),
        failed_visits: Vec::new(),
    }
}

#[test]
fn a_submitted_visit_gives_the_contract_s_document_byte_for_byte() {
    let document = device_change(&job_type(), &done()).unwrap();
    let version = sample().version().as_str().to_owned();
    let expected = format!(
        concat!(
            r#"{{"shape":"device-change.v1","outcome":"done","#,
            r#""job":{{"id":"0193a5c2-0000-7000-8000-000000000001","reference":"PM-4711","#,
            r#""assets":["DE0005620000000000000000000012345"],"type":"zaehlerwechsel","#,
            r#""catalog_version":"{version}"}},"#,
            r#""visit":{{"id":"0193a5c2-0000-7000-8000-000000000002","attempt":1,"#,
            r#""started_at":"2026-11-24T09:31:07Z","ended_at":"2026-11-24T09:52:40Z","#,
            r#""firm":{{"id":"elektro-meier","name":"Elektro Meier GmbH"}},"#,
            r#""person":{{"id":"jonas-keller"}}}},"#,
            r#""old_device":{{"serial":"1ESY1160123456","#,
            r#""scan":{{"raw":"1ESY1160123456","entered":"typed"}},"#,
            r#""readings":[{{"register":"1.8.1","unit":"kWh","value":"45210.5"}},"#,
            r#"{{"register":"1.8.2","unit":"kWh","value":"1200"}}],"#,
            r#""photo":{{"capture":"old-photo","digest":"{a}","sharpness":412,"threshold":100,"#,
            r#""sharp":true,"kept":null}}}},"#,
            r#""new_device":{{"serial":"1ESY1160777001","#,
            r#""scan":{{"raw":"{{V1\r\nAA1ESY1160777001\r\n}}","entered":"scanned"}},"#,
            r#""readings":[{{"register":"1.8.1","unit":"kWh","value":"0"}},"#,
            r#"{{"register":"1.8.2","unit":"kWh","value":"0"}}],"#,
            r#""photo":{{"capture":"new-photo","digest":"{b}","sharpness":61,"threshold":100,"#,
            r#""sharp":false,"kept":{{"code":"too-dark","label":"Zu dunkel im Raum","note":null}}}}}},"#,
            r#""seals":{{"option":"intact","label":"unversehrt"}},"#,
            r#""marks":[{{"code":"photo-kept","label":"Foto mit Begründung behalten","capture":"new-photo"}}],"#,
            r#""failed_visits":[]}}"#
        ),
        version = version,
        a = digest('a'),
        b = digest('b'),
    );
    assert_eq!(serde_json::to_string(&document).unwrap(), expected);
    let value = serde_json::to_value(&document).unwrap();
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .map(|e| e.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_failed_job_has_no_visit_no_devices_and_its_failed_visits_oldest_first() {
    let input = ResultInput {
        job: job(),
        submitted: None,
        failed_visits: vec![
            failed(1),
            FailedVisit {
                attempt: 2,
                outcome: Outcome::NobodyHome,
                reason: None,
                party: Party::Nobody,
                photo: None,
                note: None,
                ..failed(2)
            },
        ],
    };
    let value = serde_json::to_value(device_change(&job_type(), &input).unwrap()).unwrap();
    assert!(validator().is_valid(&value), "{value}");
    assert_eq!(value["outcome"], "failed");
    for key in ["visit", "old_device", "new_device", "seals"] {
        assert!(value[key].is_null(), "{key}");
    }
    assert_eq!(value["marks"], json!([]));
    assert_eq!(
        value["failed_visits"],
        json!([
            { "attempt": 1, "ended_at": "2026-11-20T10:15:00Z",
              "outcome": { "code": "no-access", "label": "Kein Zugang" },
              "reason": { "code": "room-locked", "label": "Zählerraum verschlossen" },
              "responsible": { "code": "customer", "label": "Kunde" },
              "photo": digest('d'), "note": "Hausmeister nicht erreichbar" },
            { "attempt": 2, "ended_at": "2026-11-20T10:15:00Z",
              "outcome": { "code": "nobody-home", "label": "Niemand angetroffen" },
              "reason": null,
              "responsible": { "code": "nobody", "label": "niemand" },
              "photo": null, "note": null },
        ])
    );
    // A submission after a failed visit carries that visit too.
    let mut second = done();
    second.failed_visits = vec![failed(1)];
    let value = serde_json::to_value(device_change(&job_type(), &second).unwrap()).unwrap();
    assert!(validator().is_valid(&value));
    assert_eq!(value["failed_visits"].as_array().unwrap().len(), 1);
}

#[test]
fn a_job_type_without_photo_or_seal_captures_gives_null_there() {
    let job = common::JOB
        .replace("  fills  = \"old.photo\"\n", "")
        .replace("  fills  = \"new.photo\"\n", "")
        .replace("  fills   = \"seals\"\n", "");
    let catalog = common::with_job(&job).unwrap();
    let job_type = catalog.job(&common::job()).unwrap();
    let value = serde_json::to_value(device_change(job_type, &done()).unwrap()).unwrap();
    assert!(validator().is_valid(&value), "{value}");
    assert!(value["old_device"]["photo"].is_null() && value["new_device"]["photo"].is_null());
    assert!(value["seals"].is_null());
    assert_eq!(value["marks"], json!([]));
}

#[test]
fn a_reason_for_a_sharp_photo_marks_nothing() {
    let mut input = done();
    let kept = Kept {
        reason: KeepReason::Other,
        note: Some("Rohr im Weg".to_owned()),
    };
    let visit = input.submitted.as_mut().unwrap();
    visit
        .captures
        .insert(id("old-photo"), photo('a', 100, Some(kept.clone())));
    visit
        .captures
        .insert(id("new-photo"), photo('b', 99, Some(kept)));
    let value = serde_json::to_value(device_change(&job_type(), &input).unwrap()).unwrap();
    assert!(value["old_device"]["photo"]["kept"].is_null());
    assert_eq!(value["old_device"]["photo"]["sharp"], true);
    assert_eq!(
        value["new_device"]["photo"]["kept"],
        json!({ "code": "other", "label": "Anderes", "note": "Rohr im Weg" })
    );
    assert_eq!(value["marks"].as_array().unwrap().len(), 1);
}

#[test]
fn a_visit_that_lacks_what_a_field_needs_is_refused() {
    let without = |capture: &str| {
        let mut input = done();
        input
            .submitted
            .as_mut()
            .unwrap()
            .captures
            .remove(&id(capture));
        device_change(&job_type(), &input).unwrap_err()
    };
    for (capture, field) in [
        ("old-serial", "old.serial"),
        ("old-reading", "old.readings"),
        ("old-photo", "old.photo"),
        ("new-serial", "new.serial"),
        ("new-reading", "new.readings"),
        ("new-photo", "new.photo"),
        ("marks", "seals"),
    ] {
        let refusal = without(capture);
        assert_eq!(refusal.code.as_str(), "invalid-input");
        assert!(refusal.sentence.contains(field), "{refusal:?}");
    }
    let mut input = done();
    let visit = input.submitted.as_mut().unwrap();
    visit.captures.insert(
        id("new-reading"),
        ResultCapture::Reading(BTreeMap::from([("1.8.1".to_owned(), "0".to_owned())])),
    );
    assert!(device_change(&job_type(), &input).is_err());
    let mut input = done();
    let visit = input.submitted.as_mut().unwrap();
    visit
        .captures
        .insert(id("marks"), ResultCapture::Choice("unknown".to_owned()));
    assert!(device_change(&job_type(), &input).is_err());
    let mut input = done();
    let visit = input.submitted.as_mut().unwrap();
    visit
        .captures
        .insert(id("old-serial"), ResultCapture::Choice("intact".to_owned()));
    assert!(device_change(&job_type(), &input).is_err());
}

#[test]
fn the_schema_refuses_what_a_client_must_not_get() {
    let valid = serde_json::to_value(device_change(&job_type(), &done()).unwrap()).unwrap();
    let validator = validator();
    let broken = |pointer: &str, value: Value| {
        let mut document = valid.clone();
        *document.pointer_mut(pointer).unwrap() = value;
        !validator.is_valid(&document)
    };
    // A reading is text: a number would lose its digits on the way.
    assert!(broken("/old_device/readings/0/value", json!(45210.5)));
    assert!(broken("/old_device/readings/0/value", json!("45210,5")));
    assert!(broken("/old_device/readings/0/unit", json!("MWh")));
    assert!(broken("/shape", json!("device-change.v2")));
    assert!(broken("/outcome", json!("cancelled")));
    assert!(broken("/visit", Value::Null));
    assert!(broken("/new_device", Value::Null));
    assert!(broken("/old_device/photo/digest", json!("sha256:aa")));
    assert!(broken("/old_device/scan/entered", json!("guessed")));
    assert!(broken("/marks/0/code", json!("other")));
    for key in [
        "shape",
        "outcome",
        "job",
        "visit",
        "old_device",
        "new_device",
        "seals",
        "marks",
        "failed_visits",
    ] {
        let mut document = valid.clone();
        document.as_object_mut().unwrap().remove(key);
        assert!(!validator.is_valid(&document), "{key}");
    }
    // A field may be added at every level.
    let mut extended = valid.clone();
    extended["trusted_timestamp"] = json!("x");
    extended["visit"]["device_signature"] = json!("y");
    extended["new_device"]["type"] = json!("z");
    assert!(validator.is_valid(&extended));
    let id = serde_json::from_str::<Value>(SCHEMA).unwrap()["$id"].clone();
    assert_eq!(
        id,
        "https://fieldlink.dev/schemas/results/device-change.v1.json"
    );
}

fn leaves(value: &Value, out: &mut Vec<Value>) {
    match value {
        Value::Null => {}
        Value::Array(items) => items.iter().for_each(|item| leaves(item, out)),
        Value::Object(map) => map.values().for_each(|item| leaves(item, out)),
        leaf => out.push(leaf.clone()),
    }
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9äöüß .:/-]{0,24}",
        "(?s).{0,16}",
        Just("{V1\r\nAA1ESY1160777001\r\n}".to_owned()),
    ]
}

fn reading() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("0".to_owned()),
        "[0-9]{1,12}",
        "[0-9]{1,12}\\.[0-9]{1,3}"
    ]
}

fn photo_capture() -> impl Strategy<Value = ResultCapture> {
    (
        "[0-9a-f]{64}",
        0_u32..2_000,
        1_u32..1_000,
        prop::option::of((
            prop::sample::select(KeepReason::ALL.to_vec()),
            prop::option::of(text()),
        )),
    )
        .prop_map(|(hex, sharpness, threshold, kept)| ResultCapture::Photo {
            digest: format!("sha256:{hex}"),
            sharpness,
            threshold,
            kept: kept.map(|(reason, note)| Kept { reason, note }),
        })
}

fn scan_capture() -> impl Strategy<Value = ResultCapture> {
    (text(), any::<bool>()).prop_map(|(raw, scanned)| ResultCapture::Scan {
        raw,
        entered: if scanned {
            Entered::Scanned
        } else {
            Entered::Typed
        },
    })
}

fn reading_capture() -> impl Strategy<Value = ResultCapture> {
    (reading(), reading()).prop_map(|(a, b)| readings(&a, &b))
}

fn failed_visit() -> impl Strategy<Value = FailedVisit> {
    (
        1_u8..9,
        prop::sample::select(OutcomeReason::ALL.to_vec()),
        any::<bool>(),
        prop::option::of("[0-9a-f]{64}"),
        prop::option::of(text()),
    )
        .prop_map(|(attempt, reason, nobody, photo, note)| FailedVisit {
            attempt,
            ended_at: "2026-11-20T10:15:00Z".to_owned(),
            outcome: if nobody {
                Outcome::NobodyHome
            } else {
                reason.outcome()
            },
            reason: (!nobody).then_some(reason),
            party: if nobody {
                Party::Nobody
            } else {
                reason.party()
            },
            photo: photo.map(|hex| format!("sha256:{hex}")),
            note,
        })
}

fn input() -> impl Strategy<Value = ResultInput> {
    let captures = (
        (scan_capture(), reading_capture(), photo_capture()),
        (scan_capture(), reading_capture(), photo_capture()),
        prop::sample::select(vec!["intact", "damaged"]),
    );
    (
        (
            text(),
            prop::collection::vec(text(), 0..3),
            text(),
            text(),
            text(),
        ),
        prop::option::of(captures),
        prop::collection::vec(failed_visit(), 0..3),
        1_u8..9,
    )
        .prop_map(|(texts, captures, failed_visits, attempt)| {
            let (reference, assets, firm_id, firm_name, person_id) = texts;
            let submitted = captures.map(|(old, new, seals)| SubmittedVisit {
                attempt,
                firm_id,
                firm_name,
                person_id,
                captures: BTreeMap::from([
                    (id("old-serial"), old.0),
                    (id("old-reading"), old.1),
                    (id("old-photo"), old.2),
                    (id("new-serial"), new.0),
                    (id("new-reading"), new.1),
                    (id("new-photo"), new.2),
                    (id("marks"), ResultCapture::Choice(seals.to_owned())),
                ]),
                ..submitted()
            });
            ResultInput {
                job: ResultJob {
                    reference,
                    assets,
                    ..job()
                },
                submitted,
                failed_visits,
            }
        })
}

/// Every value the input holds, and the fixed words of the vocabulary.
fn known(job_type: &JobType, input: &ResultInput) -> BTreeSet<String> {
    let mut known: BTreeSet<String> = [
        "device-change.v1",
        "done",
        "failed",
        "scanned",
        "typed",
        "kWh",
        "m3",
        "photo-kept",
        "Foto mit Begründung behalten",
        "true",
        "false",
    ]
    .map(str::to_owned)
    .into();
    let mut add = |text: &str| {
        known.insert(text.to_owned());
    };
    add(job_type.id.as_str());
    for (_, capture) in job_type.captures() {
        add(capture.id.as_str());
        if let fieldlink::CaptureKind::Choice { options } = &capture.kind {
            for option in options {
                add(option.id.as_str());
                add(&option.label);
            }
        }
    }
    for outcome in Outcome::ALL {
        add(outcome.as_str());
        add(outcome.label());
    }
    for reason in OutcomeReason::ALL {
        add(reason.as_str());
        add(reason.label());
    }
    for party in Party::ALL {
        add(party.as_str());
        add(party.label());
    }
    for reason in KeepReason::ALL {
        add(reason.as_str());
        add(reason.label());
    }
    let job = &input.job;
    for text in [&job.id, &job.reference, &job.catalog_version] {
        add(text);
    }
    job.assets.iter().for_each(|asset| add(asset));
    job.registers.iter().for_each(|r| add(&r.code));
    for visit in &input.failed_visits {
        add(&visit.attempt.to_string());
        add(&visit.ended_at);
        visit.photo.iter().for_each(|photo| add(photo));
        visit.note.iter().for_each(|note| add(note));
    }
    if let Some(visit) = &input.submitted {
        add(&visit.attempt.to_string());
        for text in [
            &visit.id,
            &visit.started_at,
            &visit.ended_at,
            &visit.firm_id,
            &visit.firm_name,
            &visit.person_id,
        ] {
            add(text);
        }
        for capture in visit.captures.values() {
            match capture {
                ResultCapture::Scan { raw, .. } => {
                    add(raw);
                    add(fieldlink::scan::serial_of(raw));
                }
                ResultCapture::Reading(values) => values.values().for_each(|value| add(value)),
                ResultCapture::Photo {
                    digest,
                    sharpness,
                    threshold,
                    kept,
                } => {
                    add(digest);
                    add(&sharpness.to_string());
                    add(&threshold.to_string());
                    if let Some(note) = kept.as_ref().and_then(|kept| kept.note.as_ref()) {
                        add(note);
                    }
                }
                ResultCapture::Choice(option) => add(option),
            }
        }
    }
    known
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases()))]

    #[test]
    fn the_document_validates_and_every_leaf_is_a_value_of_the_input(input in input()) {
        let job_type = job_type();
        let document = device_change(&job_type, &input).unwrap();
        let value = serde_json::to_value(&document).unwrap();
        prop_assert!(validator().is_valid(&value), "{}", value);
        let known = known(&job_type, &input);
        let mut found = Vec::new();
        leaves(&value, &mut found);
        for leaf in found {
            let text = match &leaf {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            prop_assert!(known.contains(&text), "{} is not a value of the input", leaf);
        }
        // Building twice gives the same bytes.
        let again = device_change(&job_type, &input.clone()).unwrap();
        prop_assert_eq!(
            serde_json::to_string(&document).unwrap(),
            serde_json::to_string(&again).unwrap()
        );
        prop_assert_eq!(document.visit.is_some(), input.submitted.is_some());
        prop_assert_eq!(document.failed_visits.len(), input.failed_visits.len());
    }
}
