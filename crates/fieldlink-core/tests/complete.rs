//! „Ist es fertig?": findings fail closed, readings are exact, facts must fit.

mod common;

use common::{JOB, job, register, sample, with_job};
use fieldlink_core::{
    Captured, Check, Completeness, Evidence, JobFacts, Refusal, UnmetItem, complete,
};

fn facts() -> JobFacts {
    JobFacts::from_json(common::FACTS).unwrap()
}

fn evidence() -> Evidence {
    Evidence::from_json(common::EVIDENCE).unwrap()
}

fn ask(facts: &JobFacts, evidence: &Evidence) -> Result<Completeness, Refusal> {
    complete(&sample(), &job(), facts, evidence)
}

fn shorts(answer: &Completeness) -> Vec<String> {
    answer.items.iter().map(UnmetItem::short).collect()
}

fn photo(findings: &[(Check, bool)], kept: Option<&str>) -> Captured {
    Captured::Photo {
        digest: "sha256:aa".to_owned(),
        findings: findings.iter().copied().collect(),
        kept: kept.map(str::to_owned),
    }
}

fn reading(values: &[(&str, &str)]) -> Captured {
    Captured::Reading(
        values
            .iter()
            .map(|(r, v)| ((*r).to_owned(), (*v).to_owned()))
            .collect(),
    )
}

#[test]
fn the_sample_visit_is_complete_without_marks() {
    let answer = ask(&facts(), &evidence()).unwrap();
    assert!(answer.complete && answer.items.is_empty() && answer.marks.is_empty());
    assert_eq!(&answer.catalog, sample().version());
}

#[test]
fn the_answer_serialises_in_the_contract_s_field_order() {
    let mut visit = evidence();
    visit.captures.insert(
        common::id("old-serial"),
        Captured::Scan("1ESY1160999999".to_owned()),
    );
    let answer = ask(&facts(), &visit).unwrap();
    let expected = format!(
        "{{\"catalog\":\"{}\",\"job\":\"zaehlerwechsel\",\"complete\":false,\
         \"items\":[{{\"code\":\"mismatch\",\"step\":\"old-meter\",\"capture\":\"old-serial\",\
         \"register\":null,\"check\":null,\"expected\":\"1ESY1160123456\",\
         \"actual\":\"1ESY1160999999\",\
         \"sentence\":\"Alten Zähler ablesen: Die gescannte Zählernummer passt nicht zum \
         Auftrag.\"}}],\"marks\":[]}}",
        sample().version()
    );
    assert_eq!(serde_json::to_string(&answer).unwrap(), expected);
}

#[test]
fn unmet_items_come_in_the_order_of_the_steps() {
    let mut visit = evidence();
    visit
        .captures
        .insert(common::id("new-reading"), reading(&[("1.8.1", "0")]));
    visit.captures.insert(
        common::id("old-photo"),
        photo(&[(Check::Sharp, false)], None),
    );
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(
        shorts(&answer),
        [
            "old-meter/old-photo: check-failed",
            "new-meter/new-reading[1.8.2]: missing"
        ]
    );
    assert_eq!(answer.items[0].check, Some(Check::Sharp));
    assert_eq!(
        answer.items[0].sentence,
        "Alten Zähler ablesen: \u{201A}Foto des alten Zählers\u{2018} ist unscharf."
    );
    assert_eq!(answer.items[1].register.as_deref(), Some("1.8.2"));
    assert_eq!(
        answer.items[1].sentence,
        "Neuen Zähler einbauen: \u{201A}Zählerstand\u{2018} fehlt für Zählwerk 1.8.2."
    );
}

#[test]
fn two_captures_with_one_label_are_told_apart_by_their_step() {
    let mut visit = evidence();
    for capture in ["old-reading", "new-reading"] {
        visit
            .captures
            .insert(common::id(capture), reading(&[("1.8.1", "0")]));
    }
    let answer = ask(&facts(), &visit).unwrap();
    let sentences: Vec<&str> = answer.items.iter().map(|i| i.sentence.as_str()).collect();
    assert_eq!(
        sentences,
        [
            "Alten Zähler ablesen: \u{201A}Zählerstand\u{2018} fehlt für Zählwerk 1.8.2.",
            "Neuen Zähler einbauen: \u{201A}Zählerstand\u{2018} fehlt für Zählwerk 1.8.2.",
        ]
    );
}

#[test]
fn a_reading_for_a_register_the_job_does_not_name_is_an_item() {
    let mut visit = evidence();
    visit.captures.insert(
        common::id("new-reading"),
        reading(&[("1.8.1", "0"), ("2.8.0", "17"), ("1.8.0", "x")]),
    );
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(
        shorts(&answer),
        [
            "new-meter/new-reading[1.8.2]: missing",
            "new-meter/new-reading[1.8.0]: unknown-register",
            "new-meter/new-reading[2.8.0]: unknown-register",
        ]
    );
    assert_eq!(answer.items[2].register.as_deref(), Some("2.8.0"));
    assert_eq!(
        answer.items[2].sentence,
        "Neuen Zähler einbauen: \u{201A}Zählerstand\u{2018} für Zählwerk 2.8.0 gehört nicht zu \
         diesem Auftrag."
    );
}

#[test]
fn a_scan_is_compared_without_the_whitespace_around_it() {
    let mut visit = evidence();
    visit.captures.insert(
        common::id("old-serial"),
        Captured::Scan(" 1ESY1160123456\n".to_owned()),
    );
    assert!(ask(&facts(), &visit).unwrap().complete);

    visit.captures.insert(
        common::id("old-serial"),
        Captured::Scan(" 1ESY1160 123456 ".to_owned()),
    );
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(shorts(&answer), ["old-meter/old-serial: mismatch"]);
    assert_eq!(answer.items[0].actual.as_deref(), Some("1ESY1160 123456"));
}

#[test]
fn a_photo_without_a_passed_finding_fails() {
    for (findings, kept) in [
        (vec![], None),
        (vec![(Check::Sharp, false)], None),
        (vec![], Some("")),
        (vec![(Check::Sharp, false)], Some("   ")),
    ] {
        let mut visit = evidence();
        visit
            .captures
            .insert(common::id("new-photo"), photo(&findings, kept));
        let answer = ask(&facts(), &visit).unwrap();
        assert_eq!(shorts(&answer), ["new-meter/new-photo: check-failed"]);
        assert!(answer.marks.is_empty());
    }
}

#[test]
fn a_photo_kept_with_a_reason_is_complete_and_marked() {
    let mut visit = evidence();
    visit.captures.insert(
        common::id("new-photo"),
        photo(&[(Check::Sharp, false)], Some("Zählerraum zu dunkel")),
    );
    let answer = ask(&facts(), &visit).unwrap();
    assert!(answer.complete);
    assert_eq!(answer.marks.len(), 1);
    assert_eq!(answer.marks[0].short(), "new-meter/new-photo: photo-kept");
    assert_eq!(answer.marks[0].reason, "Zählerraum zu dunkel");
    assert_eq!(
        serde_json::to_string(&answer.marks[0]).unwrap(),
        "{\"code\":\"photo-kept\",\"step\":\"new-meter\",\"capture\":\"new-photo\",\
         \"reason\":\"Zählerraum zu dunkel\",\"sentence\":\"Neuen Zähler einbauen: \
         \u{201A}Foto des neuen Zählers\u{2018} wurde trotz Prüfhinweis verwendet \
         (Zählerraum zu dunkel).\"}"
    );

    // A reason on a photo that passed is no mark: nothing was overridden.
    visit.captures.insert(
        common::id("new-photo"),
        photo(&[(Check::Sharp, true)], Some("vorsorglich")),
    );
    assert!(ask(&facts(), &visit).unwrap().marks.is_empty());
}

#[test]
fn readings_that_are_not_plain_decimals_are_not_numbers() {
    for bad in [
        "+45210.5",
        "4.5e4",
        "45.210,5",
        "45,5",
        "1234567890123",
        "1.2345",
        "45.21o",
        "",
    ] {
        let mut visit = evidence();
        visit.captures.insert(
            common::id("old-reading"),
            reading(&[("1.8.1", bad), ("1.8.2", "1200")]),
        );
        let answer = ask(&facts(), &visit).unwrap();
        assert_eq!(
            shorts(&answer),
            ["old-meter/old-reading[1.8.1]: not-a-number"],
            "{bad}"
        );
        assert_eq!(
            answer.items[0].sentence,
            "Alten Zähler ablesen: \u{201A}Zählerstand\u{2018} für Zählwerk 1.8.1 ist keine Zahl."
        );
    }
}

#[test]
fn evidence_of_another_kind_or_an_empty_scan_is_missing() {
    let mut visit = evidence();
    visit
        .captures
        .insert(common::id("old-photo"), Captured::Scan("x".to_owned()));
    visit
        .captures
        .insert(common::id("new-serial"), Captured::Scan("  ".to_owned()));
    visit.captures.insert(
        common::id("marks"),
        Captured::Choice("Nicht vorgesehen!".to_owned()),
    );
    visit.captures.insert(
        common::id("cellar"),
        Captured::Signature {
            digest: "sha256:dd".to_owned(),
        },
    );
    visit.captures.insert(
        common::id("attic"),
        Captured::Signature {
            digest: "sha256:ee".to_owned(),
        },
    );
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(
        shorts(&answer),
        [
            "old-meter/old-photo: missing",
            "new-meter/new-serial: missing",
            "new-meter/marks: not-an-option",
            "attic: unknown-capture",
            "cellar: unknown-capture",
        ]
    );
    assert_eq!(answer.items[3].step, None);
    assert_eq!(
        answer.items[3].sentence,
        "\u{201A}attic\u{2018} gehört nicht zu diesem Auftragstyp."
    );
}

#[test]
fn a_scanned_label_is_compared_by_its_identification_number() {
    let mut visit = evidence();
    let label = "{V1\r\nAA1ESY1160123456\r\nAB2024\r\n}";
    visit
        .captures
        .insert(common::id("old-serial"), Captured::Scan(label.to_owned()));
    assert!(ask(&facts(), &visit).unwrap().complete);

    let other = "{V1\r\nAA1ESY1160999999\r\n}";
    visit
        .captures
        .insert(common::id("old-serial"), Captured::Scan(other.to_owned()));
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(shorts(&answer), ["old-meter/old-serial: mismatch"]);
    // The item names the two serials, not the label's whole content.
    assert_eq!(answer.items[0].expected.as_deref(), Some("1ESY1160123456"));
    assert_eq!(answer.items[0].actual.as_deref(), Some("1ESY1160999999"));

    // A frame without its field is text, and text is not the serial.
    let empty = "{V1\r\nAB2024\r\n}";
    visit
        .captures
        .insert(common::id("old-serial"), Captured::Scan(empty.to_owned()));
    let answer = ask(&facts(), &visit).unwrap();
    assert_eq!(answer.items[0].actual.as_deref(), Some(empty));
}

#[test]
fn a_visit_keeps_the_answer_of_the_version_it_was_recorded_under() {
    let old = sample();
    let extended = format!(
        "{JOB}\n[[step]]\nid = \"seal\"\nlabel = \"Plombieren\"\n\n  [[step.capture]]\n  \
         id = \"seal-photo\"\n  kind = \"photo\"\n  label = \"Foto der Plombe\"\n"
    );
    let new = with_job(&extended).unwrap();
    assert_ne!(old.version(), new.version());

    let under_old = complete(&old, &job(), &facts(), &evidence()).unwrap();
    assert!(under_old.complete);
    assert_eq!(&under_old.catalog, old.version());

    let under_new = complete(&new, &job(), &facts(), &evidence()).unwrap();
    assert_eq!(shorts(&under_new), ["seal/seal-photo: missing"]);
    assert_eq!(&under_new.catalog, new.version());
}

#[test]
fn facts_that_do_not_fit_the_job_type_are_refused() {
    let mut none = facts();
    none.registers.clear();
    let refusal = ask(&none, &evidence()).unwrap_err();
    assert_eq!(refusal.code.as_str(), "inconsistent-facts");
    assert!(refusal.sentence.contains("Zählwerk"));

    let mut no_device = facts();
    no_device.device = None;
    assert_eq!(
        ask(&no_device, &evidence()).unwrap_err().code.as_str(),
        "inconsistent-facts"
    );

    for registers in [vec!["1.8.1", "1.8.1"], vec!["Tarif 1"], vec![""]] {
        let mut bad = facts();
        bad.registers = registers.into_iter().map(register).collect();
        assert_eq!(
            ask(&bad, &evidence()).unwrap_err().code.as_str(),
            "invalid-input"
        );
    }

    let mut many = facts();
    many.registers = (0..17).map(|i| register(&format!("1.8.{i}"))).collect();
    assert_eq!(
        ask(&many, &evidence()).unwrap_err().code.as_str(),
        "limit-registers"
    );

    let unknown = complete(&sample(), &common::id("gaszaehler"), &facts(), &evidence());
    assert_eq!(unknown.unwrap_err().code.as_str(), "unknown-job");
}

#[test]
fn evidence_beyond_a_limit_is_refused() {
    let mut crowded = evidence();
    for i in 0..1_000 {
        crowded.captures.insert(
            common::id(&format!("extra-{i}")),
            Captured::Scan("x".to_owned()),
        );
    }
    assert_eq!(
        ask(&facts(), &crowded).unwrap_err().code.as_str(),
        "limit-evidence"
    );

    let mut wordy = evidence();
    wordy.captures.insert(
        common::id("new-photo"),
        photo(&[(Check::Sharp, false)], Some(&"ä".repeat(501))),
    );
    assert_eq!(
        ask(&facts(), &wordy).unwrap_err().code.as_str(),
        "limit-text"
    );
    wordy.captures.insert(
        common::id("new-photo"),
        photo(&[(Check::Sharp, false)], Some(&"ä".repeat(500))),
    );
    assert!(ask(&facts(), &wordy).unwrap().complete);
}

#[test]
fn records_are_read_strictly() {
    for bad in [
        "",
        r#"{"captures":{"a":{"scan":1}}}"#,
        r#"{"captures":{"a":{"video":"x"}}}"#,
        r#"{"captures":{"A":{"scan":"x"}}}"#,
        r#"{"captures":{"a":{"photo":{"digest":"d","findings":{"bright":true}}}}}"#,
        r#"{"captures":{"a":{"photo":{"digest":"d","findings":{"sharp":"yes"}}}}}"#,
        r#"{"captures":{"a":{"reading":{"1.8.1":45210.5}}}}"#,
        r#"{"captures":{},"extra":true}"#,
    ] {
        assert_eq!(
            Evidence::from_json(bad).unwrap_err().code.as_str(),
            "invalid-input",
            "{bad}"
        );
    }
    for bad in [
        "",
        "[]",
        r#"{"device":{"serial":"x","model":"y"}}"#,
        r#"{"facts":["Nobody"]}"#,
    ] {
        assert_eq!(
            JobFacts::from_json(bad).unwrap_err().code.as_str(),
            "invalid-input",
            "{bad}"
        );
    }
    assert_eq!(JobFacts::from_json("{}").unwrap(), JobFacts::default());
}

#[test]
fn a_scan_may_hold_a_device_s_signed_statement() {
    // A commissioning record is about a kilobyte, well above other text.
    let statement = format!("eyJ0eXAiOiJoZW1zIn0.{}.sig", "A".repeat(1200));
    let mut visit = evidence();
    visit
        .captures
        .insert(common::id("new-serial"), Captured::Scan(statement));
    assert!(ask(&facts(), &visit).unwrap().complete);

    visit
        .captures
        .insert(common::id("new-serial"), Captured::Scan("A".repeat(4097)));
    assert_eq!(
        ask(&facts(), &visit).unwrap_err().code.as_str(),
        "limit-text"
    );
}
