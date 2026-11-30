//! „Darf er?": refusals, boundaries, the best candidate, and what an answer never says.

mod common;

use common::{day, job, sample};
use fieldlink_core::{
    Eligibility, EligibilityReason, Holder, Nachweis, Parties, Refusal, Review, eligible,
};

const NUMBER: &str = "GEHEIM-4711";
const ISSUER: &str = "Kammer Sonderbar";

fn record(
    kind: &str,
    from: &str,
    until: Option<&str>,
    scopes: &[&str],
    reviewed: bool,
) -> Nachweis {
    Nachweis {
        kind: common::id(kind),
        issuer: ISSUER.to_owned(),
        number: Some(NUMBER.to_owned()),
        valid_from: day(from),
        valid_until: until.map(day),
        scopes: scopes.iter().map(|s| common::id(s)).collect(),
        review: reviewed.then(|| Review {
            by: "j.schmidt".to_owned(),
            on: day("2026-11-02"),
        }),
    }
}

fn holder(records: Vec<Nachweis>) -> Holder {
    Holder {
        name: "Elektro Meier GmbH".to_owned(),
        nachweise: records,
    }
}

fn rolle() -> Nachweis {
    record(
        "handwerksrolle",
        "2019-03-01",
        None,
        &["elektrotechniker"],
        true,
    )
}

fn verzeichnis(from: &str, until: Option<&str>) -> Nachweis {
    record("installateurverzeichnis", from, until, &[], true)
}

fn fachkraft() -> Nachweis {
    record(
        "elektrofachkraft",
        "2025-06-01",
        None,
        &["niederspannung"],
        true,
    )
}

fn ask(firm: &Holder, person: Option<&Holder>, on: &str) -> Result<Eligibility, Refusal> {
    eligible(&sample(), &job(), firm, person, day(on))
}

fn shorts(answer: &Eligibility) -> Vec<String> {
    answer
        .reasons
        .iter()
        .map(EligibilityReason::short)
        .collect()
}

#[test]
fn the_sample_parties_may_in_2027_and_not_in_2028() {
    let parties = Parties::from_json(common::PARTIES).unwrap();
    let person = parties.person_if(true).unwrap();
    let yes = ask(&parties.firm, person, "2027-01-12").unwrap();
    assert!(yes.eligible && yes.reasons.is_empty() && yes.from.is_none());
    let no = ask(&parties.firm, person, "2028-01-12").unwrap();
    assert_eq!(
        no.reasons[0].sentence,
        "Der Nachweis \u{201A}Eintrag im Installateurverzeichnis\u{2018} ist am 31.12.2027 abgelaufen."
    );
}

#[test]
fn the_answer_serialises_in_the_contract_s_field_order() {
    let firm = holder(vec![rolle(), verzeichnis("2024-01-01", Some("2026-12-31"))]);
    let answer = ask(&firm, None, "2027-01-12").unwrap();
    let expected = format!(
        "{{\"catalog\":\"{}\",\"job\":\"zaehlerwechsel\",\"on\":\"2027-01-12\",\"eligible\":false,\
         \"reasons\":[{{\"code\":\"nachweis-expired\",\"subject\":\"firm\",\
         \"nachweis\":\"installateurverzeichnis\",\"scope\":null,\"until\":\"2026-12-31\",\
         \"from\":null,\"sentence\":\"Der Nachweis \u{201A}Eintrag im Installateurverzeichnis\u{2018} \
         ist am 31.12.2026 abgelaufen.\"}}],\"from\":null}}",
        sample().version()
    );
    assert_eq!(serde_json::to_string(&answer).unwrap(), expected);
}

#[test]
fn the_last_valid_day_counts_and_the_next_does_not() {
    let firm = holder(vec![rolle(), verzeichnis("2024-01-01", Some("2026-12-31"))]);
    assert!(ask(&firm, None, "2026-12-15").unwrap().eligible);
    assert!(ask(&firm, None, "2026-12-31").unwrap().eligible);
    let after = ask(&firm, None, "2027-01-01").unwrap();
    assert_eq!(
        shorts(&after),
        ["firm/installateurverzeichnis: nachweis-expired"]
    );
    assert_eq!(after.reasons[0].until, Some(day("2026-12-31")));

    let starting = holder(vec![rolle(), verzeichnis("2027-02-01", None)]);
    assert!(ask(&starting, None, "2027-02-01").unwrap().eligible);
    let before = ask(&starting, None, "2027-01-31").unwrap();
    assert_eq!(
        shorts(&before),
        ["firm/installateurverzeichnis: nachweis-not-yet-valid"]
    );
    assert_eq!(before.reasons[0].from, Some(day("2027-02-01")));
    assert_eq!(before.from, Some(day("2027-02-01")));
}

#[test]
fn a_record_of_the_other_subject_is_refused() {
    let firm = holder(vec![rolle(), verzeichnis("2024-01-01", None), fachkraft()]);
    let refusal = ask(&firm, None, "2027-01-12").unwrap_err();
    assert_eq!(refusal.code.as_str(), "wrong-subject");
    assert!(refusal.sentence.contains("Elektrofachkraft"));

    let firm = holder(vec![rolle(), verzeichnis("2024-01-01", None)]);
    let person = holder(vec![rolle()]);
    let refusal = ask(&firm, Some(&person), "2027-01-12").unwrap_err();
    assert_eq!(refusal.code.as_str(), "wrong-subject");
}

#[test]
fn malformed_records_and_unknown_jobs_are_refused() {
    let firm = holder(vec![rolle()]);
    let refusal = eligible(
        &sample(),
        &common::id("gaszaehler"),
        &firm,
        None,
        day("2027-01-12"),
    );
    assert_eq!(refusal.unwrap_err().code.as_str(), "unknown-job");

    let unknown = holder(vec![record("meisterbrief", "2020-01-01", None, &[], true)]);
    assert_eq!(
        ask(&unknown, None, "2027-01-12").unwrap_err().code.as_str(),
        "unknown-nachweis"
    );

    let backwards = holder(vec![verzeichnis("2027-01-01", Some("2026-12-31"))]);
    assert_eq!(
        ask(&backwards, None, "2027-01-12")
            .unwrap_err()
            .code
            .as_str(),
        "invalid-input"
    );

    let many = holder(vec![rolle(); 1_001]);
    assert_eq!(
        ask(&many, None, "2027-01-12").unwrap_err().code.as_str(),
        "limit-records"
    );
    assert!(ask(&holder(vec![rolle(); 1_000]), None, "2027-01-12").is_ok());

    let mut wordy = rolle();
    wordy.issuer = "ä".repeat(501);
    assert_eq!(
        ask(&holder(vec![wordy]), None, "2027-01-12")
            .unwrap_err()
            .code
            .as_str(),
        "limit-text"
    );
}

#[test]
fn parties_are_read_strictly() {
    for bad in [
        "",
        "[]",
        r#"{"firm":{"name":"F","nachweise":[]},"extra":1}"#,
        r#"{"firm":{"name":"F","nachweise":[{"kind":"handwerksrolle","issuer":"x","valid_from":"2027-02-30"}]}}"#,
        r#"{"firm":{"name":"F","nachweise":[{"kind":"Handwerksrolle","issuer":"x","valid_from":"2027-02-01"}]}}"#,
        r#"{"firm":{"name":"F","nachweise":[{"kind":"handwerksrolle","issuer":"x","valid_from":"2027-02-01","colour":"red"}]}}"#,
    ] {
        assert_eq!(
            Parties::from_json(bad).unwrap_err().code.as_str(),
            "invalid-input",
            "{bad}"
        );
    }
    let huge = format!("{}{}", " ".repeat(256 * 1024), r#"{"firm":{"name":"F"}}"#);
    assert_eq!(
        Parties::from_json(&huge).unwrap_err().code.as_str(),
        "limit-file-size"
    );
    let firm_only = Parties::from_json(r#"{"firm":{"name":"F"}}"#).unwrap();
    assert!(firm_only.person_if(false).unwrap().is_none());
    assert_eq!(
        firm_only.person_if(true).unwrap_err().code.as_str(),
        "invalid-input"
    );
}

#[test]
fn the_record_closest_to_satisfying_decides_the_reason() {
    let hr = |from, until, scopes: &[&str], reviewed| {
        record("handwerksrolle", from, until, scopes, reviewed)
    };
    let trade = ["elektrotechniker"];
    let expired = || hr("2010-01-01", Some("2020-12-31"), &trade, true);
    let older = || hr("2000-01-01", Some("2009-12-31"), &trade, true);
    let future = || hr("2028-01-01", None, &trade, true);
    let later = || hr("2029-01-01", None, &trade, true);
    let unreviewed = || hr("2019-03-01", None, &trade, false);
    let other_trade = || hr("2019-03-01", None, &["installateur-heizungsbauer"], true);
    let both = || hr("2019-03-01", None, &[], false);

    let reason = |records: Vec<Nachweis>| {
        let mut all = vec![verzeichnis("2024-01-01", None)];
        all.extend(records);
        let answer = ask(&holder(all), None, "2027-01-12").unwrap();
        assert_eq!(answer.reasons.len(), 1);
        answer.reasons[0].clone()
    };

    assert_eq!(reason(vec![]).code.as_str(), "nachweis-missing");
    let r = reason(vec![older(), expired()]);
    assert_eq!(
        (r.code.as_str(), r.until),
        ("nachweis-expired", Some(day("2020-12-31")))
    );
    let r = reason(vec![later(), expired(), future()]);
    assert_eq!(
        (r.code.as_str(), r.from),
        ("nachweis-not-yet-valid", Some(day("2028-01-01")))
    );
    // What cures soonest decides: waiting, then a reviewer, then a renewal, then
    // another document.
    let r = reason(vec![future(), unreviewed(), expired()]);
    assert_eq!(
        (r.code.as_str(), r.from),
        ("nachweis-not-yet-valid", Some(day("2028-01-01")))
    );
    assert_eq!(
        reason(vec![unreviewed(), expired(), other_trade()])
            .code
            .as_str(),
        "nachweis-not-reviewed"
    );
    assert_eq!(
        reason(vec![expired(), other_trade()]).code.as_str(),
        "nachweis-expired"
    );
    let r = reason(vec![other_trade()]);
    assert_eq!(r.code.as_str(), "nachweis-out-of-scope");
    assert_eq!(r.scope, Some(common::id("elektrotechniker")));
    assert!(r.sentence.contains("\u{201A}elektrotechniker\u{2018}"));
    // A record's gravest fault names it: no review cures a missing scope, and
    // waiting is never promised for a record nobody has reviewed.
    assert_eq!(reason(vec![both()]).code.as_str(), "nachweis-out-of-scope");
    let r = reason(vec![hr("2028-01-01", None, &trade, false)]);
    assert_eq!((r.code.as_str(), r.from), ("nachweis-not-reviewed", None));

    let all = vec![
        verzeichnis("2024-01-01", None),
        expired(),
        unreviewed(),
        other_trade(),
        rolle(),
    ];
    assert!(ask(&holder(all), None, "2027-01-12").unwrap().eligible);
}

#[test]
fn the_earliest_curing_day_exists_only_if_waiting_cures_everything() {
    let person = holder(vec![record(
        "elektrofachkraft",
        "2027-03-01",
        None,
        &["niederspannung"],
        true,
    )]);
    let firm = holder(vec![rolle(), verzeichnis("2027-02-01", None)]);
    let answer = ask(&firm, Some(&person), "2027-01-12").unwrap();
    assert_eq!(
        shorts(&answer),
        [
            "firm/installateurverzeichnis: nachweis-not-yet-valid",
            "person/elektrofachkraft: nachweis-not-yet-valid"
        ]
    );
    assert_eq!(answer.from, Some(day("2027-03-01")));

    let firm = holder(vec![verzeichnis("2027-02-01", None)]);
    let answer = ask(&firm, Some(&person), "2027-01-12").unwrap();
    assert_eq!(answer.reasons.len(), 3);
    assert_eq!(answer.from, None);
}

#[test]
fn a_person_is_asked_about_only_when_given() {
    let firm = holder(vec![rolle(), verzeichnis("2024-01-01", None)]);
    assert!(ask(&firm, None, "2027-01-12").unwrap().eligible);
    let nobody = holder(vec![]);
    let answer = ask(&firm, Some(&nobody), "2027-01-12").unwrap();
    assert_eq!(
        shorts(&answer),
        ["person/elektrofachkraft: nachweis-missing"]
    );
    assert!(
        ask(&firm, Some(&holder(vec![fachkraft()])), "2027-01-12")
            .unwrap()
            .eligible
    );
}

#[test]
fn no_answer_and_no_refusal_carries_a_number_or_an_issuer() {
    let cases = [
        vec![],
        vec![record(
            "handwerksrolle",
            "2019-03-01",
            None,
            &["elektrotechniker"],
            false,
        )],
        vec![record(
            "handwerksrolle",
            "2028-03-01",
            None,
            &["elektrotechniker"],
            true,
        )],
        vec![record(
            "handwerksrolle",
            "2019-03-01",
            Some("2020-01-01"),
            &["elektrotechniker"],
            true,
        )],
        vec![record("handwerksrolle", "2019-03-01", None, &[], true)],
        vec![fachkraft()],
        vec![record(
            "handwerksrolle",
            "2021-03-01",
            Some("2020-01-01"),
            &[],
            true,
        )],
    ];
    for records in cases {
        let text = match ask(&holder(records), None, "2027-01-12") {
            Ok(answer) => serde_json::to_string(&answer).unwrap(),
            Err(refusal) => serde_json::to_string(&refusal).unwrap(),
        };
        assert!(!text.contains(NUMBER) && !text.contains(ISSUER), "{text}");
        assert!(!text.contains("j.schmidt"), "{text}");
    }
}
