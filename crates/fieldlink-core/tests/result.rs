//! The result document: its bytes, its schema, and that it holds nothing the input
//! did not.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use common::{id, register, sample};
use fieldlink_core::result::{
    Entered, FailedVisit, Kept, ResultCapture, ResultInput, ResultJob, SubmittedVisit,
    device_change,
};
use fieldlink_core::{JobType, KeepReason, Outcome, OutcomeReason, Party};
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
        finished_at: None,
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
        finished_at: None,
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
    let bytes = serde_json::to_vec(&device_change(&job_type(), &input).unwrap()).unwrap();
    assert_eq!(
        fieldlink_core::keys::hex(&<sha2::Sha256 as sha2::Digest>::digest(&bytes)),
        "efeaa068575c39c57391f12189060875225fc475547dad9bc7ff85556d62b621"
    );
    let value: Value = serde_json::from_slice(&bytes).unwrap();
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
            finished_at: None,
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
        if let fieldlink_core::CaptureKind::Choice { options } = &capture.kind {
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
                    add(fieldlink_core::scan::serial_of(raw));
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
                ResultCapture::Choice(text)
                | ResultCapture::Text(text)
                | ResultCapture::Opaque(text) => add(text),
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

const REPAIR_JOB: &str = include_str!("../../../catalog/example-field-work/jobs/telco-repair.toml");
const COMMISSION_JOB: &str =
    include_str!("../../../catalog/example-field-work/jobs/hems-commissioning.toml");
const RECORD: &[u8] =
    include_bytes!("../../../catalog/example-field-work/fixtures/device-record.bin");
const CLOSING: &str = "0193a5c2-0000-7000-8000-000000000002";

fn mixed_catalog(
    repair: &str,
    commissioning: &str,
) -> Result<fieldlink_core::Catalog, Vec<fieldlink_core::CompileError>> {
    fieldlink_core::compile(&common::files(&[
        (
            "catalog.toml",
            include_str!("../../../catalog/example-field-work/catalog.toml"),
        ),
        (
            common::JOB_PATH,
            include_str!("../../../catalog/example-field-work/jobs/zaehlerwechsel.toml"),
        ),
        ("jobs/telco-repair.toml", repair),
        ("jobs/hems-commissioning.toml", commissioning),
        (
            "jobs/site-inspection.toml",
            include_str!("../../../catalog/example-field-work/jobs/site-inspection.toml"),
        ),
        (
            "tests/completeness.toml",
            include_str!("../../../catalog/example-field-work/tests/completeness.toml"),
        ),
    ]))
}

fn profile_input(
    catalog: &fieldlink_core::Catalog,
    captures: BTreeMap<fieldlink_core::Id, ResultCapture>,
) -> ResultInput {
    let mut input = done();
    input.job.registers.clear();
    catalog
        .version()
        .as_str()
        .clone_into(&mut input.job.catalog_version);
    input.submitted.as_mut().unwrap().captures = captures;
    input
}

fn typed_result(job: &JobType, input: &ResultInput) -> Value {
    let result = fieldlink_core::result::build(job, input, CLOSING).unwrap();
    let value = serde_json::to_value(result).unwrap();
    let schema: Value =
        serde_json::from_str(fieldlink_core::result::schema_for(&job.result).unwrap()).unwrap();
    jsonschema::validator_for(&schema)
        .unwrap()
        .validate(&value)
        .unwrap();
    value
}

#[test]
fn mixed_catalogue_interleaves_three_contracts_without_rewriting_signed_bytes() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let catalog = mixed_catalog(REPAIR_JOB, COMMISSION_JOB).unwrap();
    assert_eq!(fieldlink_core::golden::run(&catalog).unwrap(), 5);
    let meter = catalog.job(&common::job()).unwrap();
    let repair = catalog.job(&id("telco-repair")).unwrap();
    let commissioning = catalog.job(&id("hems-commissioning")).unwrap();
    let mut meter_input = done();
    catalog
        .version()
        .as_str()
        .clone_into(&mut meter_input.job.catalog_version);
    let before = serde_json::to_vec(&device_change(meter, &meter_input).unwrap()).unwrap();
    let telco_input = profile_input(
        &catalog,
        BTreeMap::from([
            (
                id("diagnosis"),
                ResultCapture::Choice("service-restored".to_owned()),
            ),
            (id("test-id"), ResultCapture::Text("  Tx-ß/09".to_owned())),
        ]),
    );
    let telco = typed_result(repair, &telco_input);
    assert_eq!(
        telco["data"],
        json!({"outcome_code":"service-restored", "test_reference":"  Tx-ß/09"})
    );
    let encoded = STANDARD.encode(RECORD);
    let commissioning_input = profile_input(
        &catalog,
        BTreeMap::from([(id("device-record"), ResultCapture::Opaque(encoded))]),
    );
    let hems = typed_result(commissioning, &commissioning_input);
    let bytes = STANDARD
        .decode(hems["data"]["record_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(bytes, RECORD);
    assert!(bytes.ends_with(b"\r\n"));
    assert_eq!(
        hems["data"]["record_sha256"],
        "sha256:d8fab51a18cd9280c53c51bc364440cd987746d43b05a84b723c9d340f20e41c"
    );
    let record: Value = serde_json::from_slice(&bytes).unwrap();
    let key: Value = serde_json::from_str(include_str!(
        "../../../catalog/example-field-work/fixtures/device-key.json"
    ))
    .unwrap();
    let public_key = STANDARD
        .decode(key["public_key_b64"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let signature = STANDARD
        .decode(record["signature_b64"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let payload = STANDARD
        .decode(record["payload_b64"].as_str().unwrap())
        .unwrap();
    assert!(fieldlink_core::keys::verify(
        &public_key,
        &payload,
        &signature
    ));
    assert!(!fieldlink_core::keys::verify(
        &public_key,
        b"other payload",
        &signature
    ));
    assert!(fieldlink_core::result::build(commissioning, &telco_input, CLOSING).is_err());
    assert!(fieldlink_core::result::build(repair, &commissioning_input, CLOSING).is_err());
    assert_eq!(typed_result(repair, &telco_input), telco);
    assert_eq!(
        serde_json::to_vec(&fieldlink_core::result::build(meter, &meter_input, CLOSING).unwrap())
            .unwrap(),
        before
    );
}

#[test]
fn selecting_an_input_policy_does_not_select_a_result_contract() {
    use fieldlink_core::catalog::LocationMode;
    let normal = mixed_catalog(REPAIR_JOB, COMMISSION_JOB).unwrap();
    let swapped = mixed_catalog(
        &REPAIR_JOB.replace("address-work.v1", "authorised-site.v1"),
        &COMMISSION_JOB.replace("authorised-site.v1", "address-work.v1"),
    )
    .unwrap();
    assert_ne!(normal.version(), swapped.version());
    let template = |text: &str, job_type: &str| {
        let mut value: Value = serde_json::from_str(text).unwrap();
        value["type"] = json!(job_type);
        fieldlink_core::job::JobDocument::from_value(value)
    };
    let repair_id = "telco-repair";
    let commissioning_id = "hems-commissioning";
    let repair = swapped.job(&id(repair_id)).unwrap();
    let commissioning = swapped.job(&id(commissioning_id)).unwrap();
    assert_eq!(
        (
            repair.profile().location,
            repair.profile().online_start,
            &*repair.result
        ),
        (LocationMode::SiteRef, true, "repair.v1")
    );
    assert_eq!(
        (
            commissioning.profile().location,
            commissioning.profile().online_start,
            &*commissioning.result
        ),
        (LocationMode::Address, false, "commissioning.v1")
    );
    let site_job = template(
        include_str!("../../../examples/field-work/hems-commissioning.json"),
        repair_id,
    );
    let postal_job = template(
        include_str!("../../../examples/field-work/telco-repair.json"),
        commissioning_id,
    );
    for job in [site_job, postal_job] {
        let today = fieldlink_core::Date::parse("2027-02-01").unwrap();
        assert!(fieldlink_core::job::validate(&swapped, &job, today).is_ok());
        assert!(fieldlink_core::job::validate(&normal, &job, today).is_err());
    }
}

#[test]
fn profiles_reject_unreviewed_resources_cross_shape_bindings_and_invalid_capture_types() {
    assert!(fieldlink_core::result::schema_for("https://example.invalid/schema.json").is_none());
    assert!(fieldlink_core::result::schema_for("../../secrets.json").is_none());
    for (old, new) in [
        ("address-work.v1", "unregistered.v1"),
        ("repair.v1", "https://example.invalid/schema"),
        ("data.test_reference", "data.record_b64"),
        ("kind = \"text\"", "kind = \"choice\""),
        ("service-restored", "undocumented-code"),
    ] {
        assert!(mixed_catalog(&REPAIR_JOB.replace(old, new), COMMISSION_JOB).is_err());
    }
}

#[test]
fn malformed_or_open_ended_device_records_and_invalid_references_cannot_leave_in_a_result() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use fieldlink_core::catalog::{valid_opaque, valid_text};
    let catalog = mixed_catalog(REPAIR_JOB, COMMISSION_JOB).unwrap();
    let job = catalog.job(&id("hems-commissioning")).unwrap();
    let envelope: Value = serde_json::from_slice(RECORD).unwrap();
    let mut extra = envelope.clone();
    extra["password"] = json!("DO-NOT-EXPORT");
    let mut extra_payload = envelope.clone();
    extra_payload["payload_b64"] =
        json!(STANDARD.encode(
            br#"{"unit":"demo","state":"commissioned","counter":1,"token":"DO-NOT-EXPORT"}"#
        ));
    let positional_envelope = json!([envelope["payload_b64"], envelope["signature_b64"]]);
    let mut positional_payload = envelope.clone();
    positional_payload["payload_b64"] = json!(STANDARD.encode(br#"["demo","commissioned",1]"#));
    let mut short_signature = envelope;
    short_signature["signature_b64"] = json!(STANDARD.encode([0; 63]));
    for invalid in [
        String::new(),
        "A/==".to_owned(),
        STANDARD.encode([0; 4097]),
        STANDARD.encode(extra.to_string()),
        STANDARD.encode(extra_payload.to_string()),
        STANDARD.encode(short_signature.to_string()),
        STANDARD.encode(positional_envelope.to_string()),
        STANDARD.encode(positional_payload.to_string()),
    ] {
        assert!(!valid_opaque(&invalid));
        let input = profile_input(
            &catalog,
            BTreeMap::from([(id("device-record"), ResultCapture::Opaque(invalid))]),
        );
        let error = fieldlink_core::result::build(job, &input, CLOSING).unwrap_err();
        assert!(!format!("{error:?}").contains("DO-NOT-EXPORT"));
    }
    assert!(!valid_text(&"ß".repeat(41)));
    assert!(!valid_text(" \t "));
    assert!(!valid_text("first\nsecond"));
    assert!(valid_text(&"ß".repeat(40)));
}

#[test]
fn terminal_profile_results_link_to_the_closing_visit_and_exclude_notes_and_photos() {
    let catalog = mixed_catalog(REPAIR_JOB, COMMISSION_JOB).unwrap();
    let mut input = profile_input(&catalog, BTreeMap::new());
    input.submitted = None;
    let mut failure = failed(1);
    failure.outcome = Outcome::Aborted;
    failure.reason = Some(OutcomeReason::Other);
    failure.party = Party::Firm;
    failure.note = Some("DO-NOT-EXPORT".to_owned());
    input.failed_visits = vec![failure];
    for job in ["telco-repair", "hems-commissioning"] {
        let job = catalog.job(&id(job)).unwrap();
        let result = typed_result(job, &input);
        assert_eq!(
            result["data"],
            json!({"outcome_code":"aborted","reason":"other","responsible":"firm"})
        );
        assert_eq!(result["visit"]["id"], CLOSING);
        assert_eq!(result["outcome"], "failed");
        assert!(!result.to_string().contains("DO-NOT-EXPORT"));
        let mut invalid = input.clone();
        invalid.failed_visits.clear();
        assert!(fieldlink_core::result::build(job, &invalid, CLOSING).is_err());
        invalid.failed_visits = vec![failed(1)];
        assert!(fieldlink_core::result::build(job, &invalid, CLOSING).is_err());
    }
}

#[test]
fn an_inspection_projects_only_named_observations_in_the_authored_order() {
    let catalog = mixed_catalog(REPAIR_JOB, COMMISSION_JOB).unwrap();
    let job = catalog.job(&id("site-inspection")).unwrap();
    assert!(!job.profile().assets_required);
    let mut input = profile_input(
        &catalog,
        BTreeMap::from([
            (
                id("condition"),
                ResultCapture::Choice("needs-repair".to_owned()),
            ),
            (
                id("inspection-reference"),
                ResultCapture::Text("B-14".to_owned()),
            ),
            (
                id("internal-reference"),
                ResultCapture::Text("DO-NOT-EXPORT".to_owned()),
            ),
        ]),
    );
    input.job.assets.clear();
    let receipt = typed_result(job, &input);
    assert_eq!(receipt["shape"], "work-report.v1");
    assert_eq!(
        receipt["data"]["observations"],
        json!([
            {"capture":"condition","kind":"choice","value":"needs-repair"},
            {"capture":"inspection-reference","kind":"text","value":"B-14"},
        ])
    );
    assert!(!receipt.to_string().contains("DO-NOT-EXPORT"));
    for (_, capture) in job.captures() {
        assert_eq!(
            job.exposes_capture(capture),
            capture.id.as_str() != "internal-reference"
        );
    }
    input.submitted.as_mut().unwrap().captures.insert(
        id("condition"),
        ResultCapture::Choice("service-restored".to_owned()),
    );
    assert!(fieldlink_core::result::build(job, &input, CLOSING).is_err());
}

#[test]
fn report_captures_must_be_bounded_and_cannot_expose_device_records() {
    let inspection = include_str!("../../../catalog/example-field-work/jobs/site-inspection.toml");
    let compile = |job: &str| {
        fieldlink_core::compile(&common::files(&[
            ("catalog.toml", common::CATALOG),
            ("jobs/site-inspection.toml", job),
        ]))
    };
    let different = inspection
        .replace("condition", "location-code")
        .replace("needs-repair", "follow-up")
        .replace("Begehungsreferenz", "Prüfnummer");
    assert!(compile(&different).is_ok());
    assert!(compile(&inspection.replace("kind = \"text\"", "kind = \"opaque\"")).is_err());
    assert!(compile(&inspection.replace("fills = \"data.observations\"", "")).is_err());
    let mut many = inspection.to_owned();
    for i in 0..31 {
        if i % 12 == 0 {
            writeln!(
                many,
                "\n[[step]]\nid = \"group-{i}\"\nlabel = \"Gruppe {i}\""
            )
            .unwrap();
        }
        writeln!(many, "\n[[step.capture]]\nid = \"field-{i}\"\nlabel = \"Referenz {i}\"\nkind = \"text\"\nfills = \"data.observations\"" ).unwrap();
        if i == 29 {
            assert!(compile(&many).is_ok());
        }
    }
    let errors = compile(&many).unwrap_err();
    assert!(errors.iter().any(|e| e.sentence.contains("32")));
}

const PERIODIC: &str = include_str!("../../../catalog/example-field-work/jobs/turnuswechsel.toml");

fn periodic(job: &str) -> Result<JobType, Vec<fieldlink_core::CompileError>> {
    fieldlink_core::compile(&common::files(&[
        ("catalog.toml", common::CATALOG),
        ("jobs/turnuswechsel.toml", job),
    ]))
    .map(|catalog| catalog.job(&id("turnuswechsel")).unwrap().clone())
}

#[test]
fn an_exchange_carries_the_plate_its_job_type_asks_for() {
    let job = periodic(PERIODIC).unwrap();
    assert!(job.profile().meter_fields && !job.profile().customer_required);
    let mut input = done();
    let captures = &mut input.submitted.as_mut().unwrap().captures;
    for (capture, value) in [
        ("new-number", " 1ESY1160777001"),
        ("new-approval", "T10417"),
        ("new-marking-year", "2026"),
    ] {
        captures.insert(id(capture), ResultCapture::Text(value.to_owned()));
    }
    let result = serde_json::to_value(device_change(&job, &input).unwrap()).unwrap();
    assert_eq!(
        result["new_device"]["plate"],
        json!({"number":"1ESY1160777001","approval":"T10417","marking_year":"2026"})
    );
    assert!(result["old_device"].get("plate").is_none());
    assert!(validator().is_valid(&result));

    input
        .submitted
        .as_mut()
        .unwrap()
        .captures
        .remove(&id("new-approval"));
    assert!(device_change(&job, &input).is_err());
}

#[test]
fn an_inspection_of_a_device_compares_its_number_and_may_find_nobody_home() {
    let inspection = r#"
name      = "Zähler prüfen"
profile   = "device-work.v1"
result    = "work-report.v1"
prices    = ["done"]
retention = "messgeraet-5"
appointment = { policy = "none" }
[price_for]
accepted = "done"
[[step]]
id = "check"
label = "Prüfen"
  [[step.capture]]
  id = "serial"
  kind = "scan"
  label = "Zählernummer"
  expect = "device.serial"
  [[step.capture]]
  id = "condition"
  kind = "text"
  label = "Befund"
  fills = "data.observations"
"#;
    let job = periodic(inspection).unwrap();
    assert!(periodic(&inspection.replace("device-work.v1", "meter-address.v1")).is_err());
    assert!(periodic(&inspection.replace("device-work.v1", "postal-work.v1")).is_err());

    let mut input = done();
    input.submitted = None;
    let mut visit = failed(1);
    visit.outcome = Outcome::NobodyHome;
    visit.reason = None;
    visit.party = Party::Nobody;
    input.failed_visits = vec![visit];
    let result = typed_result(&job, &input);
    assert_eq!(
        result["data"],
        json!({"outcome_code":"nobody-home","responsible":"nobody"})
    );
    let schema: Value =
        serde_json::from_str(fieldlink_core::result::schema_for("work-report.v1").unwrap())
            .unwrap();
    assert!(jsonschema::is_valid(&schema, &result));
}
