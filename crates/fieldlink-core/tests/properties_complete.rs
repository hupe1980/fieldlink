//! Properties of „Ist es fertig?": total, deterministic, and ordered as the steps.

mod common;

use common::{id, job, sample};
use fieldlink_core::{
    Captured, Check, Completeness, Device, Evidence, JobFacts, Refusal, complete, parse_reading,
};
use proptest::prelude::*;

const CAPTURES: [&str; 7] = [
    "old-serial",
    "old-reading",
    "old-photo",
    "new-serial",
    "new-reading",
    "new-photo",
    "marks",
];

fn reading_value() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("0".to_owned()),
        Just("45210.5".to_owned()),
        Just("45.21o".to_owned()),
        "[0-9.+e,-]{0,18}",
        "(?s).{0,8}",
    ]
}

fn captured() -> impl Strategy<Value = Captured> {
    let text = prop_oneof![
        Just(String::new()),
        Just("1ESY1160123456".to_owned()),
        Just("{V1\r\nAA1ESY1160123456\r\n}".to_owned()),
        Just("{V1\r\nAA1ESY1160999999\r\n}".to_owned()),
        "(?s).{0,12}"
    ];
    prop_oneof![
        text.clone().prop_map(Captured::Scan),
        prop::collection::btree_map(
            prop::sample::select(vec!["1.8.1", "1.8.2", "9.9.9"]).prop_map(str::to_owned),
            reading_value(),
            0..=3
        )
        .prop_map(Captured::Reading),
        (
            prop::option::of(any::<bool>()),
            prop::option::of(text.clone())
        )
            .prop_map(|(finding, kept)| Captured::Photo {
                digest: "sha256:aa".to_owned(),
                findings: finding.map(|f| (Check::Sharp, f)).into_iter().collect(),
                kept,
            }),
        text.prop_map(|digest| Captured::Signature { digest }),
        prop::sample::select(vec!["intact", "damaged", "other"])
            .prop_map(|option| Captured::Choice(option.to_owned())),
    ]
}

/// Mostly the capture's own kind of evidence, so every branch is reached often.
fn evidence() -> impl Strategy<Value = Evidence> {
    let ids: Vec<&str> = CAPTURES
        .iter()
        .copied()
        .chain(["attic", "cellar"])
        .collect();
    prop::collection::btree_map(prop::sample::select(ids), captured(), 0..=10).prop_map(|map| {
        Evidence {
            captures: map.into_iter().map(|(k, v)| (id(k), v)).collect(),
        }
    })
}

fn facts() -> impl Strategy<Value = JobFacts> {
    (
        prop::sample::subsequence(vec!["1.8.2", "1.8.1"], 0..=2),
        any::<bool>(),
        prop::option::weighted(0.9, Just("1ESY1160123456")),
    )
        .prop_map(|(registers, nobody, serial)| JobFacts {
            device: serial.map(|s| Device {
                serial: s.to_owned(),
            }),
            registers: registers.into_iter().map(common::register).collect(),
            facts: nobody.then(|| id("nobody-present")).into_iter().collect(),
        })
}

fn text(result: &Result<Completeness, Refusal>) -> String {
    match result {
        Ok(answer) => serde_json::to_string(answer).unwrap(),
        Err(refusal) => serde_json::to_string(refusal).unwrap(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases()))]

    #[test]
    fn deciding_twice_gives_the_same_bytes_in_step_order(facts in facts(), evidence in evidence()) {
        let catalog = sample();
        let first = complete(&catalog, &job(), &facts, &evidence);
        let second = complete(&catalog, &job(), &facts.clone(), &evidence.clone());
        prop_assert_eq!(text(&first), text(&second));
        if let Ok(answer) = first {
            prop_assert_eq!(answer.complete, answer.items.is_empty());
            prop_assert_eq!(&answer.catalog, catalog.version());
            // Known captures in step order, then unknown ones in id order; within a
            // reading, registers in the order the job names them.
            let places: Vec<(usize, usize, String)> = answer
                .items
                .iter()
                .map(|item| {
                    let capture = item.capture.as_str();
                    // A register the job does not name comes after the job's own.
                    let register = item.register.as_ref().map_or(0, |r| {
                        let named = facts.registers.iter().position(|f| f.code == *r);
                        named.unwrap_or(usize::MAX)
                    });
                    if let Some(place) = CAPTURES.iter().position(|c| *c == capture) {
                        assert!(item.step.is_some());
                        (place, register, String::new())
                    } else {
                        assert_eq!(item.code.as_str(), "unknown-capture");
                        (CAPTURES.len(), 0, capture.to_owned())
                    }
                })
                .collect();
            let mut sorted = places.clone();
            sorted.sort();
            prop_assert_eq!(&places, &sorted);
            for mark in &answer.marks {
                prop_assert!(!mark.reason.trim().is_empty());
            }
        }
    }

    #[test]
    fn the_parsers_of_facts_evidence_and_readings_are_total(text in "(?s).{0,200}") {
        let _ = JobFacts::from_json(&text);
        let _ = Evidence::from_json(&text);
        let _ = Evidence::from_json(&format!("{{\"captures\":{{\"a\":{text}}}}}"));
        if let Some(value) = parse_reading(&text) {
            prop_assert!(!value.is_sign_negative());
            prop_assert!(text.len() <= 16);
        }
    }
}
