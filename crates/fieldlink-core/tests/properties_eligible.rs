//! Properties of „Darf er?": total, deterministic, and never opened by an unreviewed
//! record.

mod common;

use common::{id, job, sample};
use fieldlink_core::{
    Date, Eligibility, Holder, Id, Nachweis, Parties, Refusal, Review, RuleId, eligible,
};
use proptest::prelude::*;

const ISSUER: &str = "Kammer Sonderbar";

fn date() -> impl Strategy<Value = Date> {
    (2025_u16..2030, 1_u8..=12, 1_u8..=28).prop_map(|(y, m, d)| Date::from_ymd(y, m, d).unwrap())
}

fn record(kinds: &'static [&'static str]) -> impl Strategy<Value = Nachweis> {
    (
        prop::sample::select(kinds),
        date(),
        date(),
        // Mostly open-ended or well-ordered; sometimes ending before the start.
        0_u8..10,
        prop::sample::subsequence(
            vec![
                "elektrotechniker",
                "installateur-heizungsbauer",
                "niederspannung",
            ],
            0..=3,
        ),
        any::<bool>(),
        date(),
    )
        .prop_map(|(kind, a, b, shape, scopes, reviewed, on)| {
            let (valid_from, valid_until) = match shape {
                0..=3 => (a, None),
                4..=8 => (a.min(b), Some(a.max(b))),
                _ => (a, Some(b)),
            };
            Nachweis {
                kind: id(kind),
                issuer: ISSUER.to_owned(),
                number: Some("GEHEIM-4711".to_owned()),
                valid_from,
                valid_until,
                scopes: scopes.into_iter().map(id).collect(),
                review: reviewed.then(|| Review {
                    by: "j.schmidt".to_owned(),
                    on,
                }),
            }
        })
}

fn holder(kinds: &'static [&'static str]) -> impl Strategy<Value = Holder> {
    prop::collection::vec(record(kinds), 0..6).prop_map(|nachweise| Holder {
        name: "N".to_owned(),
        nachweise,
    })
}

/// The third firm kind is a person's, so some firms are refused.
const FIRM_KINDS: &[&str] = &[
    "handwerksrolle",
    "handwerksrolle",
    "handwerksrolle",
    "installateurverzeichnis",
    "installateurverzeichnis",
    "installateurverzeichnis",
    "elektrofachkraft",
];
const VALID_FIRM_KINDS: &[&str] = &["handwerksrolle", "installateurverzeichnis"];
const PERSON_KINDS: &[&str] = &["elektrofachkraft"];

fn text(result: &Result<Eligibility, Refusal>) -> String {
    match result {
        Ok(answer) => serde_json::to_string(answer).unwrap(),
        Err(refusal) => serde_json::to_string(refusal).unwrap(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases()))]

    #[test]
    fn deciding_twice_gives_the_same_bytes(
        firm in holder(FIRM_KINDS),
        person in prop::option::of(holder(PERSON_KINDS)),
        on in date(),
    ) {
        let catalog = sample();
        let first = eligible(&catalog, &job(), &firm, person.as_ref(), on);
        let second = eligible(&catalog, &job(), &firm.clone(), person.clone().as_ref(), on);
        let bytes = text(&first);
        prop_assert_eq!(&bytes, &text(&second));
        prop_assert!(!bytes.contains(ISSUER) && !bytes.contains("GEHEIM"));
        if let Ok(answer) = first {
            prop_assert_eq!(answer.eligible, answer.reasons.is_empty());
            prop_assert_eq!(&answer.catalog, catalog.version());
            let order = [
                "firm/handwerksrolle",
                "firm/installateurverzeichnis",
                "person/elektrofachkraft",
            ];
            let places: Vec<usize> = answer
                .reasons
                .iter()
                .map(|r| {
                    let short = r.short();
                    order.iter().position(|o| short.starts_with(o)).unwrap()
                })
                .collect();
            prop_assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
            let curable = answer.reasons.iter().all(|r| r.from.is_some());
            prop_assert_eq!(answer.from.is_some(), curable && !answer.reasons.is_empty());
            prop_assert_eq!(answer.from, answer.reasons.iter().filter_map(|r| r.from).max().filter(|_| curable));
        }
    }

    #[test]
    fn an_unreviewed_record_never_turns_no_into_yes(
        firm in holder(VALID_FIRM_KINDS),
        person in holder(PERSON_KINDS),
        extra_firm in record(VALID_FIRM_KINDS),
        extra_person in record(PERSON_KINDS),
        on in date(),
    ) {
        let catalog = sample();
        let before = eligible(&catalog, &job(), &firm, Some(&person), on);
        let mut firm = firm;
        let mut person = person;
        firm.nachweise.push(Nachweis { review: None, ..extra_firm });
        person.nachweise.insert(0, Nachweis { review: None, ..extra_person });
        let after = eligible(&catalog, &job(), &firm, Some(&person), on);
        if let (Ok(before), Ok(after)) = (before, after) {
            prop_assert!(before.eligible || !after.eligible);
            // It never removes a reason either.
            prop_assert_eq!(before.reasons.len(), after.reasons.len());
        }
    }

    #[test]
    fn the_parsers_of_records_and_values_are_total(text in "(?s).{0,200}") {
        let _ = Parties::from_json(&text);
        let _ = Date::parse(&text);
        let _ = Id::parse(&text);
        let _ = RuleId::parse(&text);
        let wrapped = format!("{{\"firm\":{{\"name\":\"F\",\"nachweise\":[{text}]}}}}");
        let _ = Parties::from_json(&wrapped);
    }

    #[test]
    fn a_date_survives_its_iso_form(on in date()) {
        prop_assert_eq!(Date::parse(&on.iso()), Ok(on));
        prop_assert_eq!(on.german().len(), 10);
    }
}
