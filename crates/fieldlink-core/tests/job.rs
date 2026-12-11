//! The job document: every fault with its field, and a valid job taken as written.

mod common;

use common::{DOCUMENT, day, sample};
use fieldlink_core::job::validate;
use fieldlink_core::{Fault, JobDocument, Moment, Unit, ValidJob, complete};
use serde_json::{Value, json};

fn today() -> fieldlink_core::Date {
    day("2026-11-19")
}

fn document() -> Value {
    serde_json::from_str(DOCUMENT).unwrap()
}

fn check(value: &Value) -> Result<ValidJob, Vec<Fault>> {
    validate(&sample(), &JobDocument::from_value(value.clone()), today())
}

/// `field code` of each fault, in order.
fn faults(value: &Value) -> Vec<String> {
    let faults = check(value).unwrap_err();
    for fault in &faults {
        assert!(fault.sentence.ends_with('.'), "{fault:?}");
    }
    faults
        .iter()
        .map(|fault| format!("{} {}", fault.field, fault.code.as_str()))
        .collect()
}

/// The contract's document with one value replaced.
fn with(pointer: &str, value: Value) -> Value {
    let mut document = document();
    *document.pointer_mut(pointer).unwrap() = value;
    document
}

/// The contract's document without one key.
fn without(parent: &str, key: &str) -> Value {
    let mut document = document();
    let object = document
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap();
    assert!(object.remove(key).is_some());
    document
}

#[test]
fn the_contract_s_document_is_a_job() {
    let job = check(&document()).unwrap();
    assert_eq!(job.job_type.as_str(), "zaehlerwechsel");
    assert_eq!(job.reference, "PM-4711");
    assert_eq!(job.assets, ["DE0005620000000000000000000012345"]);
    assert_eq!(job.not_before_day(), Some(day("2026-12-01")));
    assert_eq!(job.due_day(), day("2027-01-31"));
    assert_eq!(job.site.as_ref().unwrap().addition.as_deref(), Some("a"));
    assert_eq!(job.site.as_ref().unwrap().postcode, "48143");
    assert_eq!(job.customer.as_ref().unwrap().name, "E. Beispiel");
    assert_eq!(job.registers[1].code, "1.8.2");
    assert_eq!(job.registers[1].unit, Unit::KWh);
    // The job's own document is the one that arrived.
    assert_eq!(job.document().as_value(), &document());
}

#[test]
fn the_facts_of_a_valid_job_are_what_complete_takes() {
    let job = check(&document()).unwrap();
    let evidence = fieldlink_core::Evidence::from_json(common::EVIDENCE).unwrap();
    let answer = complete(&sample(), &job.job_type, &job.facts(), &evidence).unwrap();
    assert!(answer.complete);
}

#[test]
fn an_unknown_type_an_inverted_window_and_a_register_without_unit_are_three_faults() {
    let mut value = with("/type", json!("heizung"));
    value["not_before"] = json!("2027-02-01");
    value["registers"][0] = json!({ "code": "1.8.1" });
    let found = check(&value).unwrap_err();
    assert_eq!(
        found
            .iter()
            .map(|f| (f.field.as_str(), f.code.as_str(), f.sentence.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "/type",
                "unknown-job-type",
                "Den Auftragstyp ‚heizung‘ gibt es nicht."
            ),
            (
                "/not_before",
                "window-inverted",
                "Der früheste Tag liegt nach dem Fälligkeitsdatum."
            ),
            (
                "/registers/0/unit",
                "missing-unit",
                "Dem Zählwerk ‚1.8.1‘ fehlt die Einheit: kWh oder m3."
            ),
        ]
    );
    assert_eq!(
        serde_json::to_value(&found[0]).unwrap(),
        json!({ "field": "/type", "code": "unknown-job-type",
                "sentence": "Den Auftragstyp ‚heizung‘ gibt es nicht." })
    );
}

#[test]
fn a_postcode_has_five_digits() {
    for bad in ["4814", "481430", "4814a", " 48143", "４８１４３"] {
        let found = check(&with("/site/postcode", json!(bad))).unwrap_err();
        assert_eq!(found.len(), 1, "{bad}");
        assert_eq!(found[0].field, "/site/postcode");
        assert_eq!(found[0].code.as_str(), "invalid-postcode");
        assert_eq!(found[0].sentence, "Die Postleitzahl hat fünf Ziffern.");
    }
    assert!(check(&with("/site/postcode", json!("01067"))).is_ok());
}

#[test]
fn what_is_required_and_absent_is_missing() {
    for (parent, key, field) in [
        ("", "type", "/type"),
        ("", "reference", "/reference"),
        ("", "due", "/due"),
        ("", "site", "/site"),
        ("", "customer", "/customer"),
        ("/site", "street", "/site/street"),
        ("/site", "house_number", "/site/house_number"),
        ("/site", "postcode", "/site/postcode"),
        ("/site", "town", "/site/town"),
        ("/customer", "name", "/customer/name"),
        ("/device", "serial", "/device/serial"),
    ] {
        assert_eq!(faults(&without(parent, key)), [format!("{field} missing")]);
    }
    // Empty and blank text and `null` say as little as an absent key.
    for empty in [json!(""), json!(null)] {
        assert_eq!(
            faults(&with("/reference", empty.clone())),
            ["/reference missing"]
        );
        assert_eq!(faults(&with("/site/town", empty)), ["/site/town missing"]);
    }
    assert_eq!(
        faults(&with("/customer/name", json!("  "))),
        ["/customer/name missing"]
    );
    assert_eq!(
        check(&without("", "reference")).unwrap_err()[0].sentence,
        "Die Auftragsnummer fehlt."
    );
}

#[test]
fn what_may_be_omitted_is_omitted() {
    let mut value = document();
    for key in ["assets", "not_before", "facts"] {
        value.as_object_mut().unwrap().remove(key);
    }
    value["site"].as_object_mut().unwrap().remove("addition");
    let job = check(&value).unwrap();
    assert!(job.assets.is_empty() && job.facts.is_empty());
    assert_eq!(
        (job.not_before_day(), &job.site.as_ref().unwrap().addition),
        (None, &None)
    );

    // Without what the job type's captures need there is no job.
    assert_eq!(
        faults(&without("", "device")),
        ["/device/serial serial-required"]
    );
}

#[test]
fn a_document_without_registers_has_those_of_its_job_type() {
    let default = [("1.8.0", Unit::KWh)];
    for value in [without("", "registers"), with("/registers", json!([]))] {
        let job = check(&value).unwrap();
        let registers: Vec<(&str, Unit)> = job
            .registers
            .iter()
            .map(|r| (r.code.as_str(), r.unit))
            .collect();
        assert_eq!(registers, default);
        // What was taken from the job type is part of the stored document.
        assert_eq!(
            job.document().as_value()["registers"],
            json!([{ "code": "1.8.0", "unit": "kWh" }])
        );
        assert_eq!(job.facts().registers.len(), 1);
    }
    // The document's own registers win.
    let own = check(&document()).unwrap();
    let codes: Vec<&str> = own.registers.iter().map(|r| r.code.as_str()).collect();
    assert_eq!(codes, ["1.8.1", "1.8.2"]);
    // A register that is wrong is that fault; the default does not paper over it.
    assert_eq!(
        faults(&with("/registers", json!([{ "code": "1.8.1" }]))),
        ["/registers/0/unit missing-unit"]
    );
}

#[test]
fn registers_are_required_only_if_neither_the_job_nor_its_type_names_one() {
    let catalog = common::sample_without_default_registers();
    for value in [without("", "registers"), with("/registers", json!([]))] {
        let faults = validate(&catalog, &JobDocument::from_value(value), today()).unwrap_err();
        let found: Vec<(&str, &str)> = faults
            .iter()
            .map(|f| (f.field.as_str(), f.code.as_str()))
            .collect();
        assert_eq!(found, [("/registers", "registers-required")]);
    }
    assert!(validate(&catalog, &JobDocument::from_value(document()), today()).is_ok());
}

#[test]
fn a_text_with_a_control_character_is_refused() {
    for (pointer, field) in [
        ("/site/street", "/site/street"),
        ("/site/house_number", "/site/house_number"),
        ("/site/addition", "/site/addition"),
        ("/site/town", "/site/town"),
        ("/customer/name", "/customer/name"),
    ] {
        for bad in [
            "A\nBcc: x@y.example",
            "A\r\nB",
            "A\tB",
            "A\u{0}",
            "A\u{85}B",
        ] {
            let found = check(&with(pointer, json!(bad))).unwrap_err();
            assert_eq!(found.len(), 1, "{pointer} {bad:?}");
            assert_eq!(
                (found[0].field.as_str(), found[0].code.as_str()),
                (field, "invalid-text")
            );
        }
    }
    let found = check(&with("/site/street", json!("Haupt\nstraße"))).unwrap_err();
    assert_eq!(
        found[0].sentence,
        "Die Straße enthält ein Steuerzeichen, etwa einen Zeilenumbruch."
    );
    // Marks and letters of any script are text.
    assert!(check(&with("/customer/name", json!("Kemal Aydın & Søn <b>"))).is_ok());
}

#[test]
fn the_reference_is_opaque_but_bounded() {
    for reference in [
        " PM 4711 ",
        "00042",
        "ä/ö\\ü\"'",
        "1,23E+13",
        &"x".repeat(200),
    ] {
        let job = check(&with("/reference", json!(reference))).unwrap();
        assert_eq!(job.reference, reference);
    }
    // A reference is an event's subject: no noncharacter a CloudEvents String refuses.
    for bad in [
        "PM\n4711",
        "PM\u{0}",
        "PM\u{7f}",
        "PM-\u{FDD0}",
        "PM-\u{FFFF}",
        &"x".repeat(201),
    ] {
        assert_eq!(
            faults(&with("/reference", json!(bad))),
            ["/reference invalid-reference"]
        );
    }
}

#[test]
fn dates_are_days_or_instants_in_order_and_not_past() {
    for bad in ["31.01.2027", "2027-02-30", "morgen", "2027-01-31T16:00:00"] {
        assert_eq!(faults(&with("/due", json!(bad))), ["/due invalid-date"]);
        assert_eq!(
            faults(&with("/not_before", json!(bad))),
            ["/not_before invalid-date"]
        );
    }
    let job = check(&with("/due", json!("2027-01-31T23:30:00Z"))).unwrap();
    assert_eq!(job.due_day(), day("2027-02-01"));
    assert!(matches!(job.due, Moment::Instant(_)));
    assert_eq!(job.document().as_value()["due"], "2027-01-31T23:30:00Z");

    assert_eq!(
        faults(&with("/due", json!("2026-11-30"))),
        ["/not_before window-inverted"]
    );
    assert!(check(&with("/due", json!("2026-12-01"))).is_ok());

    let mut past = without("", "not_before");
    past["due"] = json!("2026-11-18");
    assert_eq!(faults(&past), ["/due due-in-the-past"]);
    past["due"] = json!("2026-11-19");
    assert!(check(&past).is_ok());
    // Still the 19th in Berlin, although the 18th in UTC.
    past["due"] = json!("2026-11-18T23:30:00Z");
    assert!(check(&past).is_ok());
}

#[test]
fn registers_have_a_code_a_unit_and_no_twin() {
    let registers = |list: Value| faults(&with("/registers", list));
    assert_eq!(
        registers(json!([{ "code": "Tarif 1", "unit": "kWh" }])),
        ["/registers/0/code invalid-register"]
    );
    assert_eq!(
        registers(json!([{ "code": "1.8.1", "unit": "MWh" }])),
        ["/registers/0/unit invalid-register"]
    );
    assert_eq!(
        registers(json!([{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.1", "unit": "m3" }])),
        ["/registers/1/code duplicate-register"]
    );
    assert_eq!(
        registers(json!([{ "unit": "kWh" }, "1.8.1", { "code": "1.8.2", "unit": 3 }])),
        [
            "/registers/0/code missing",
            "/registers/1 wrong-type",
            "/registers/2/unit wrong-type"
        ]
    );
    let many: Vec<Value> = (0..17)
        .map(|i| json!({ "code": format!("1.8.{i}"), "unit": "kWh" }))
        .collect();
    assert_eq!(registers(json!(many)), ["/registers too-long"]);
    let gas = check(&with(
        "/registers",
        json!([{ "code": "7-0:3.0.0", "unit": "m3" }]),
    ));
    assert_eq!(gas.unwrap().registers[0].unit, Unit::M3);
}

#[test]
fn a_fact_is_one_the_job_type_names() {
    // The sample has no signature, so its jobs know no visit fact.
    let nobody = with("/facts", json!(["nobody-present"]));
    assert_eq!(faults(&nobody), ["/facts/0 unknown-fact"]);
    let signed = format!(
        "{}\n[[step]]\nid = \"customer\"\nlabel = \"Unterschrift\"\n\n[[step.capture]]\n\
         id = \"signature\"\nkind = \"signature\"\nlabel = \"Unterschrift des Kunden\"\n\
         unless = \"nobody-present\"\n",
        common::JOB
    );
    let catalog = common::with_job(&signed).unwrap();
    let job = validate(&catalog, &JobDocument::from_value(nobody), today()).unwrap();
    assert_eq!(job.facts[0].as_str(), "nobody-present");
    assert_eq!(
        faults(&with("/facts", json!(["dog-present", "Nobody", 7]))),
        [
            "/facts/0 unknown-fact",
            "/facts/1 unknown-fact",
            "/facts/2 wrong-type"
        ]
    );
}

#[test]
fn text_and_lists_have_their_limits() {
    let long = |n: usize| json!("ß".repeat(n));
    for (pointer, max) in [
        ("/site/street", 120),
        ("/site/town", 120),
        ("/site/house_number", 20),
        ("/site/addition", 20),
        ("/customer/name", 200),
        ("/device/serial", 500),
        ("/assets/0", 200),
    ] {
        assert!(check(&with(pointer, long(max))).is_ok(), "{pointer}");
        assert_eq!(
            faults(&with(pointer, long(max + 1))),
            [format!("{pointer} too-long")]
        );
    }
    assert_eq!(
        check(&with("/site/town", long(121))).unwrap_err()[0].sentence,
        "Der Ort hat höchstens 120 Zeichen."
    );
    assert!(check(&with("/assets", json!(vec!["a"; 20]))).is_ok());
    assert_eq!(
        faults(&with("/assets", json!(vec!["a"; 21]))),
        ["/assets too-long"]
    );
    assert_eq!(
        faults(&with("/assets", json!(["", 5]))),
        ["/assets/0 missing", "/assets/1 wrong-type"]
    );
}

#[test]
fn unknown_fields_and_wrong_shapes_are_faults_with_their_place() {
    let mut value = document();
    value["colour"] = json!("red");
    value["site"]["floor"] = json!(3);
    value["customer"]["a/b~c"] = json!(null);
    value["device"]["model"] = json!("x");
    assert_eq!(
        faults(&value),
        [
            "/site/floor unknown-field",
            "/customer/a~1b~0c unknown-field",
            "/device/model unknown-field",
            "/colour unknown-field",
        ]
    );
    assert_eq!(
        check(&value).unwrap_err()[0].sentence,
        "Das Feld ‚floor‘ ist nicht vorgesehen."
    );
    for (pointer, wrong) in [
        ("/type", json!(1)),
        ("/reference", json!(4711)),
        ("/due", json!(20_270_131)),
        ("/site", json!("Hauptstraße 12")),
        ("/site/postcode", json!(48143)),
        ("/customer", json!([])),
        ("/assets", json!("a")),
        ("/facts", json!({})),
    ] {
        assert_eq!(
            faults(&with(pointer, wrong)),
            [format!("{pointer} wrong-type")]
        );
    }
    for root in [json!([]), json!("x"), json!(null), json!(1)] {
        assert_eq!(faults(&root), [" wrong-type"]);
    }
}

#[test]
fn at_most_fifty_faults_are_listed() {
    let mut value = document();
    for i in 0..500 {
        value[format!("extra-{i}")] = json!(i);
    }
    assert_eq!(check(&value).unwrap_err().len(), 50);
}

#[test]
fn the_digest_is_of_the_job_not_of_its_spelling() {
    let job = check(&document()).unwrap();
    let mut respelled = without("", "facts");
    respelled["site"]["addition"] = json!("a");
    let reordered: Value = serde_json::from_str(
        &serde_json::to_string(&respelled)
            .unwrap()
            .replacen('{', "{\"facts\":[],", 1),
    )
    .unwrap();
    for same in [&respelled, &reordered] {
        assert_eq!(check(same).unwrap().digest(), job.digest());
    }
    for (pointer, other) in [
        ("/site/house_number", json!("13")),
        ("/reference", json!("PM-4711 ")),
        ("/due", json!("2027-01-31T23:59:59+01:00")),
        ("/registers/0/unit", json!("m3")),
    ] {
        assert_ne!(check(&with(pointer, other)).unwrap().digest(), job.digest());
    }
    assert_eq!(job.digest(), job.document().digest());
    assert!(job.digest().starts_with("sha256:"));
}

#[test]
fn what_to_install_is_the_client_s_own_text() {
    let mut value = document();
    value["install"] = json!("Moderne Messeinrichtung, Dreipunkt");
    let job = check(&value).unwrap();
    assert_eq!(
        job.install.as_deref(),
        Some("Moderne Messeinrichtung, Dreipunkt")
    );
    assert_eq!(job.document().as_value(), &value);
    value["install"] = json!("a\nb");
    assert_eq!(faults(&value), ["/install invalid-text"]);
}
