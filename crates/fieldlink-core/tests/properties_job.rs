//! Properties of what arrives: any document, row or data directory ends in a value or
//! in faults, never in a panic, and what a client wrote stays as it wrote it.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{AUFTRAGGEBER, DOCUMENT, FIRM, FRAMEWORK, day, files, sample};
use fieldlink_core::job::validate;
use fieldlink_core::sheet::{
    Defaults, Field, Mapping, Row, check_row, propose_mapping, to_document,
};
use fieldlink_core::{Date, JobDocument, Moment, framework, party, workdays};
use proptest::prelude::*;
use serde_json::{Value, json};

fn today() -> Date {
    day("2026-11-19")
}

fn document() -> Value {
    serde_json::from_str(DOCUMENT).unwrap()
}

/// Text close to what a field of a document holds.
fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        "(?s).{0,12}",
        Just("zaehlerwechsel".to_owned()),
        Just("2027-01-31".to_owned()),
        Just("2026-11-18".to_owned()),
        Just("2027-01-31T16:00:00+01:00".to_owned()),
        Just("31.02.2027".to_owned()),
        Just("48143".to_owned()),
        Just("4814".to_owned()),
        Just("1.8.1".to_owned()),
        Just("kWh".to_owned()),
        Just("nobody-present".to_owned()),
        Just("1,23E+13".to_owned()),
        Just(String::new()),
    ]
}

fn value(depth: u32) -> BoxedStrategy<Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        word().prop_map(Value::from),
    ];
    if depth == 0 {
        return leaf.boxed();
    }
    let key = prop_oneof![
        prop::sample::select(vec![
            "type",
            "reference",
            "assets",
            "not_before",
            "due",
            "site",
            "customer",
            "device",
            "registers",
            "facts",
            "street",
            "house_number",
            "addition",
            "postcode",
            "town",
            "name",
            "serial",
            "code",
            "unit",
        ])
        .prop_map(str::to_owned),
        "(?s).{0,6}",
    ];
    prop_oneof![
        leaf,
        prop::collection::vec(value(depth - 1), 0..4).prop_map(Value::from),
        prop::collection::btree_map(key, value(depth - 1), 0..6)
            .prop_map(|map| Value::Object(map.into_iter().collect())),
    ]
    .boxed()
}

/// The contract's document with some places overwritten by arbitrary values.
fn mutated() -> impl Strategy<Value = Value> {
    let place = prop::sample::select(vec![
        "/type",
        "/reference",
        "/assets",
        "/assets/0",
        "/not_before",
        "/due",
        "/site",
        "/site/street",
        "/site/house_number",
        "/site/addition",
        "/site/postcode",
        "/site/town",
        "/customer",
        "/customer/name",
        "/device",
        "/device/serial",
        "/registers",
        "/registers/0",
        "/registers/0/code",
        "/registers/1/unit",
        "/facts",
    ]);
    prop::collection::vec((place, value(2)), 0..4).prop_map(|changes| {
        let mut document = document();
        for (pointer, value) in changes {
            if let Some(place) = document.pointer_mut(pointer) {
                *place = value;
            }
        }
        document
    })
}

fn check_document(value: Value) -> Result<(), TestCaseError> {
    let catalog = sample();
    let document = JobDocument::from_value(value);
    let first = validate(&catalog, &document, today());
    prop_assert_eq!(&first, &validate(&catalog, &document.clone(), today()));
    match first {
        Ok(job) => {
            // A valid job says itself again, and its facts fit its job type.
            let again = validate(&catalog, &job.document(), today());
            prop_assert_eq!(again.as_ref(), Ok(&job));
            prop_assert_eq!(job.digest(), job.document().digest());
            let job_type = catalog.job(&job.job_type).unwrap();
            prop_assert!(job.facts().validate(job_type).is_ok());
            prop_assert!(job.due_day() >= today());
        }
        Err(faults) => {
            prop_assert!(!faults.is_empty() && faults.len() <= 50);
            for fault in &faults {
                prop_assert!(fault.field.is_empty() || fault.field.starts_with('/'));
                prop_assert!(!fault.sentence.is_empty() && !fault.code.as_str().is_empty());
            }
        }
    }
    Ok(())
}

/// A reference or an asset as a client may write it: anything without control characters.
fn opaque() -> impl Strategy<Value = String> {
    "\\PC{1,200}"
}

fn cells() -> impl Strategy<Value = Vec<String>> {
    let cell = prop_oneof![
        word(),
        Just("Hauptstraße 12 a".to_owned()),
        Just("31.01.2027".to_owned()),
        Just("1.8.1; 1.8.2 kWh".to_owned()),
        Just("m3".to_owned()),
        Just("PM-4711".to_owned()),
    ];
    prop::collection::vec(cell, 0..16)
}

fn mapping() -> impl Strategy<Value = Mapping> {
    prop::collection::btree_map(
        0_usize..18,
        prop::sample::select(Field::ALL.to_vec()),
        0..14,
    )
    .prop_map(|columns| {
        let mut seen = BTreeSet::new();
        let once: BTreeMap<usize, Field> = columns
            .into_iter()
            .filter(|(_, field)| seen.insert(*field))
            .collect();
        Mapping::new(once).unwrap()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(common::cases()))]

    #[test]
    fn any_json_ends_in_a_job_or_in_faults(value in value(3)) {
        check_document(value)?;
    }

    #[test]
    fn a_document_changed_anywhere_ends_in_a_job_or_in_faults(value in mutated()) {
        check_document(value)?;
    }

    #[test]
    fn any_text_ends_in_a_document_or_in_a_refusal(text in "(?s).{0,200}") {
        if let Ok(document) = JobDocument::from_json(&text) {
            let _ = validate(&sample(), &document, today());
            prop_assert!(document.digest().starts_with("sha256:"));
        }
        let _ = Moment::parse(&text);
    }

    #[test]
    fn reference_and_assets_are_taken_byte_for_byte(
        reference in opaque(),
        assets in prop::collection::vec(opaque(), 0..=20),
    ) {
        let mut value = document();
        value["reference"] = json!(reference);
        value["assets"] = json!(assets);
        let job = validate(&sample(), &JobDocument::from_value(value.clone()), today()).unwrap();
        prop_assert_eq!(&job.reference, &reference);
        prop_assert_eq!(&job.assets, &assets);
        let document = job.document();
        prop_assert_eq!(document.as_value(), &value);
        // Through its canonical text as well.
        let read = JobDocument::from_json(&document.canonical()).unwrap();
        let again = validate(&sample(), &read, today()).unwrap();
        prop_assert_eq!(&again.reference, &reference);
        prop_assert_eq!(&again.assets, &assets);
        prop_assert_eq!(again.digest(), job.digest());
    }

    #[test]
    fn an_instant_is_kept_as_written_and_falls_on_a_day_near_its_own(
        (year, month, day_of_month) in (1_u16..=9998, 1_u8..=12, 1_u8..=28),
        (hour, minute, second) in (0_u8..24, 0_u8..60, 0_u8..60),
        fraction in prop::option::of("[0-9]{1,12}"),
        offset in prop_oneof![
            Just("Z".to_owned()),
            (prop::bool::ANY, 0_u8..24, 0_u8..60)
                .prop_map(|(east, h, m)| format!("{}{h:02}:{m:02}", if east { '+' } else { '-' })),
        ],
    ) {
        let date = format!("{year:04}-{month:02}-{day_of_month:02}");
        let fraction = fraction.map(|digits| format!(".{digits}")).unwrap_or_default();
        let text = format!("{date}T{hour:02}:{minute:02}:{second:02}{fraction}{offset}");
        let moment = Moment::parse(&text);
        prop_assert!(moment.is_some(), "{}", text);
        let moment = moment.unwrap();
        prop_assert_eq!(moment.to_string(), text);
        // Offsets reach a day back and forth, Berlin two hours more.
        let written = Date::parse(&date).unwrap();
        let near = [written.iso(), moment.day().iso()];
        let apart = (0..=2).any(|steps| {
            let step = |from: &str| {
                let mut day = Date::parse(from).unwrap();
                for _ in 0..steps {
                    day = day.next().unwrap_or(day);
                }
                day.iso()
            };
            step(&near[0]) == near[1] || step(&near[1]) == near[0]
        });
        prop_assert!(apart, "{} falls on {}", near[0], near[1]);
    }

    #[test]
    fn any_row_ends_in_a_document_or_in_faults(
        cells in cells(),
        mapping in mapping(),
        numeric in prop::collection::btree_set(0_usize..18, 0..4),
        number in any::<u32>(),
        typed in any::<bool>(),
    ) {
        let headers: Vec<String> = (0..12).map(|column| format!("Spalte {column}")).collect();
        let row = Row { number, cells, numeric };
        let defaults = Defaults { job_type: typed.then(common::job) };
        let catalog = sample();
        let converted = to_document(&row, &headers, &mapping, &defaults);
        let checked = check_row(&catalog, &row, &headers, &mapping, &defaults, today());
        prop_assert_eq!(&checked, &check_row(&catalog, &row, &headers, &mapping, &defaults, today()));
        let places = |faults: &[fieldlink_core::RowFault]| -> Result<(), TestCaseError> {
            prop_assert!(!faults.is_empty());
            for fault in faults {
                prop_assert!(!fault.line(row.number).is_empty());
                prop_assert_eq!(fault.column.is_some(), fault.header.is_some() || fault.column >= Some(12));
                if let Some(column) = fault.column {
                    prop_assert!(mapping.columns().contains_key(&column));
                }
                if let Some(value) = &fault.value {
                    prop_assert!(value.chars().count() <= 60);
                }
            }
            Ok(())
        };
        match (&converted, &checked) {
            // A row is a job exactly when its document is one.
            (Ok(document), Ok(job)) => {
                let of_document = validate(&catalog, document, today());
                prop_assert_eq!(of_document.as_ref(), Ok(job));
            }
            (Ok(document), Err(faults)) => {
                prop_assert!(validate(&catalog, document, today()).is_err());
                places(faults)?;
            }
            (Err(of_cells), Err(faults)) => {
                places(of_cells)?;
                prop_assert_eq!(&faults[..of_cells.len()], &of_cells[..]);
            }
            (Err(_), Ok(_)) => prop_assert!(false, "a row with a fault became a job"),
        }
    }

    #[test]
    fn any_headers_give_a_mapping_with_each_field_once(
        headers in prop::collection::vec(
            prop_oneof!["(?s).{0,12}", prop::sample::select(vec![
                "PLZ", "plz", "Postleitzahl", "Ort", "Auftrags-Nr.", "Fällig bis", "Adresse", "Straße",
            ]).prop_map(str::to_owned)],
            0..20,
        ),
    ) {
        let mapping = propose_mapping(&headers);
        prop_assert!(Mapping::new(mapping.columns().clone()).is_ok());
        prop_assert!(mapping.columns().keys().all(|column| *column < headers.len()));
        let _ = mapping.missing_required(&sample(), &Defaults::default());
    }

    #[test]
    fn a_changed_data_directory_ends_in_a_directory_or_in_errors(
        which in 0_usize..3,
        at in any::<prop::sample::Index>(),
        remove in 0_usize..12,
        insert in prop_oneof![
            "(?s).{0,16}",
            Just("[[lot]]\n".to_owned()),
            Just("[[nachweis]]\n".to_owned()),
            Just("[prices.zaehlerwechsel]\n".to_owned()),
            Just("postcodes = [\"00000-99999\"]\n".to_owned()),
            Just("= ".to_owned()),
            Just("\"".to_owned()),
            Just("\n".to_owned()),
        ],
    ) {
        let mut texts = [AUFTRAGGEBER.to_owned(), FIRM.to_owned(), FRAMEWORK.to_owned()];
        let text = &texts[which];
        let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let start = at.index(boundaries.len());
        let end = boundaries.get(start + remove).copied().unwrap_or(text.len());
        texts[which] = format!("{}{insert}{}", &text[..boundaries[start]], &text[end..]);
        let all = files(&[
            ("auftraggeber.toml", &texts[0]),
            ("firms/elektro-meier.toml", &texts[1]),
            ("frameworks/elektro-meier.toml", &texts[2]),
        ]);
        let catalog = sample();
        let first = party::compile(&catalog, &all);
        prop_assert_eq!(&first, &party::compile(&catalog, &all));
        match first {
            Ok(directory) => {
                for framework in &directory.frameworks {
                    prop_assert!(framework.version.as_str().starts_with("sha256:"));
                    prop_assert!((1..=30).contains(&framework.answer_within_working_days));
                }
                for firm in &directory.firms {
                    prop_assert!(firm.holder().validate(&catalog, fieldlink_core::Subject::Firm).is_ok());
                }
            }
            Err(errors) => {
                prop_assert!(!errors.is_empty());
                for e in &errors {
                    prop_assert!(e.line >= 1 && e.column >= 1 && !e.sentence.is_empty());
                }
                let places: Vec<_> = errors.iter().map(|e| (&e.file, e.line, e.column)).collect();
                let mut sorted = places.clone();
                sorted.sort();
                prop_assert_eq!(places, sorted);
            }
        }
        let _ = framework::compile(&catalog, &all[2..]);
    }

    #[test]
    fn working_days_are_counted_forward_and_never_land_on_a_day_off(
        (year, month, day_of_month) in (2000_u16..2100, 1_u8..=12, 1_u8..=28),
        n in any::<u8>(),
        holidays in prop::collection::btree_set(0_u16..400, 0..40),
    ) {
        let start = Date::from_ymd(year, month, day_of_month).unwrap();
        // Holidays as days after the start.
        let mut off = BTreeSet::new();
        let mut day = start;
        for index in 0..400_u16 {
            day = day.next().unwrap();
            if holidays.contains(&index) {
                off.insert(day);
            }
        }
        let is_holiday = |date: Date| off.contains(&date);
        let end = workdays::add(start, n, is_holiday);
        prop_assert!(end >= start);
        prop_assert_eq!(end == start, n == 0);
        if n > 0 {
            prop_assert!(!end.is_weekend() && !is_holiday(end));
            prop_assert!(workdays::add(start, n - 1, is_holiday) < end);
            prop_assert_eq!(workdays::add(workdays::add(start, n - 1, is_holiday), 1, is_holiday), end);
        }
    }
}
