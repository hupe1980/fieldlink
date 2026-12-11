//! Spreadsheet rows: the mapping from headers, a row as a document, faults by column.

mod common;

use std::collections::BTreeMap;

use common::{day, id, sample};
use fieldlink_core::sheet::{
    self, Defaults, Field, Mapping, Row, RowFault, check_row, headers_digest, propose_mapping,
    to_document,
};
use fieldlink_core::{Date, ValidJob};
use serde_json::json;

const HEADERS: [&str; 8] = [
    "Auftragsnummer",
    "Adresse",
    "PLZ",
    "Ort",
    "Kunde",
    "Zähler-Nr.",
    "Zählwerke",
    "Fällig bis",
];

fn headers() -> Vec<String> {
    HEADERS.iter().map(|header| (*header).to_owned()).collect()
}

fn today() -> Date {
    day("2026-11-19")
}

fn defaults() -> Defaults {
    Defaults {
        job_type: Some(id("zaehlerwechsel")),
    }
}

fn row(number: u32, cells: [&str; 8]) -> Row {
    Row {
        number,
        cells: cells.iter().map(|cell| (*cell).to_owned()).collect(),
        ..Row::default()
    }
}

fn good() -> Row {
    row(
        2,
        [
            "PM-4711",
            "Hauptstraße 12 a",
            "48143",
            "Musterstadt",
            "E. Beispiel",
            "1ESY1160123456",
            "1.8.1, 1.8.2",
            "31.01.2027",
        ],
    )
}

fn check(row: &Row) -> Result<ValidJob, Vec<RowFault>> {
    let mapping = propose_mapping(&headers());
    check_row(&sample(), row, &headers(), &mapping, &defaults(), today())
}

/// The lines a person reads for a row that does not work.
fn lines(row: &Row) -> Vec<String> {
    let faults = check(row).unwrap_err();
    faults.iter().map(|fault| fault.line(row.number)).collect()
}

fn with(column: usize, value: &str) -> Row {
    let mut row = good();
    value.clone_into(&mut row.cells[column]);
    row
}

#[test]
fn german_headers_are_mapped_without_help() {
    let mapping = propose_mapping(&headers());
    assert_eq!(
        mapping.columns().values().copied().collect::<Vec<_>>(),
        [
            Field::Reference,
            Field::StreetAndNumber,
            Field::Postcode,
            Field::Town,
            Field::Customer,
            Field::Serial,
            Field::Registers,
            Field::Due
        ]
    );
    assert_eq!(mapping.column(Field::Due), Some(7));
    assert_eq!(mapping.missing_required(&sample(), &defaults()), []);
    assert!(mapping.check(&sample(), &defaults()).is_ok());
    assert_eq!(
        serde_json::to_value(&mapping).unwrap()["2"],
        json!("postcode")
    );

    let other: Vec<String> = [
        "Zählpunkt alt",
        "",
        "auftrag",
        "AUFTRAGS-NR.",
        "Str.",
        "Nr",
        "Bis",
    ]
    .iter()
    .map(|header| (*header).to_owned())
    .collect();
    let mapping = propose_mapping(&other);
    // The first of two columns for one field is taken.
    assert_eq!(
        mapping
            .columns()
            .iter()
            .map(|(c, f)| (*c, *f))
            .collect::<Vec<_>>(),
        [
            (2, Field::Reference),
            (4, Field::Street),
            (5, Field::HouseNumber),
            (6, Field::Due)
        ]
    );
}

#[test]
fn a_mapping_names_what_it_lacks_and_holds_each_field_once() {
    let catalog = sample();
    let none = Mapping::default();
    assert_eq!(
        none.missing_required(&catalog, &Defaults::default()),
        [
            Field::Reference,
            Field::Type,
            Field::Street,
            Field::HouseNumber,
            Field::Postcode,
            Field::Town,
            Field::Customer,
            Field::Due
        ]
    );
    // The chosen job type scans the serial; its registers it states itself.
    let faults = none.check(&catalog, &defaults()).unwrap_err();
    let fields: Vec<&str> = faults.iter().map(|fault| fault.field.as_str()).collect();
    assert_eq!(
        fields,
        [
            "reference",
            "street",
            "house_number",
            "postcode",
            "town",
            "customer",
            "serial",
            "due"
        ]
    );
    // A job type that reads each register and states none needs the column.
    let bare = common::sample_without_default_registers();
    assert!(
        none.missing_required(&bare, &defaults())
            .contains(&Field::Registers)
    );
    assert!(
        faults
            .iter()
            .all(|f| f.code.as_str() == "unmapped-required-column")
    );
    assert_eq!(
        faults[7].sentence,
        "Für ‚Fällig bis‘ fehlt noch eine Spalte."
    );

    let whole = Mapping::new(BTreeMap::from([
        (0, Field::StreetAndNumber),
        (1, Field::Type),
    ]));
    let missing = whole.unwrap().missing_required(&catalog, &defaults());
    assert!(!missing.contains(&Field::Street) && !missing.contains(&Field::HouseNumber));
    // With a column for the job type the rows decide what they need.
    assert!(!missing.contains(&Field::Serial) && !missing.contains(&Field::Registers));

    let twice = Mapping::new(BTreeMap::from([
        (0, Field::Postcode),
        (1, Field::Town),
        (2, Field::Postcode),
    ]));
    let faults = twice.unwrap_err();
    assert_eq!(faults.len(), 1);
    assert_eq!(
        (faults[0].field.as_str(), faults[0].code.as_str()),
        ("postcode", "field-mapped-twice")
    );
    assert_eq!(
        faults[0].sentence,
        "‚PLZ‘ ist mehr als einer Spalte zugeordnet."
    );
}

#[test]
fn a_row_becomes_the_document_a_client_system_would_send() {
    let mapping = propose_mapping(&headers());
    let document = to_document(&good(), &headers(), &mapping, &defaults()).unwrap();
    assert_eq!(
        document.as_value(),
        &json!({
            "type": "zaehlerwechsel",
            "reference": "PM-4711",
            "due": "2027-01-31",
            "site": { "street": "Hauptstraße", "house_number": "12 a",
                      "postcode": "48143", "town": "Musterstadt" },
            "customer": { "name": "E. Beispiel" },
            "device": { "serial": "1ESY1160123456" },
            "registers": [ { "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" } ],
        })
    );
    let job = check(&good()).unwrap();
    assert_eq!(job.due_day(), day("2027-01-31"));
    assert_eq!(job.site.as_ref().unwrap().house_number, "12 a");

    // Surrounding spaces are no content; cells beyond the row's end are empty.
    let mut spaced = good();
    for cell in &mut spaced.cells {
        *cell = format!("  {cell}\u{a0}");
    }
    assert_eq!(check(&spaced).unwrap(), job);
    let mut short = good();
    short.cells.truncate(3);
    assert_eq!(lines(&short).len(), 4);
}

#[test]
fn separate_columns_a_type_column_and_an_asset_are_read() {
    let headers: Vec<String> = [
        "Referenz",
        "Art",
        "Straße",
        "Hausnr.",
        "Zusatz",
        "Postleitzahl",
        "Stadt",
        "Name",
        "Seriennummer",
        "OBIS",
        "Nicht vor",
        "Termin",
        "MeLo",
        "Neuer Zähler",
    ]
    .iter()
    .map(|header| (*header).to_owned())
    .collect();
    let mapping = propose_mapping(&headers);
    assert_eq!(mapping.columns().len(), 14);
    assert_eq!(
        mapping.missing_required(&sample(), &Defaults::default()),
        []
    );
    let row = Row {
        number: 5,
        cells: [
            "00042",
            "zaehlerwechsel",
            "Straße des 17. Juni",
            "135",
            "Hinterhaus",
            "01067",
            "Dresden",
            "A. Muster",
            "1ESY1160123456",
            "1.8.1 kWh",
            "1.12.26",
            "2027-01-31",
            "DE00056200000000000000000000123",
            "mME, Dreipunkt",
        ]
        .iter()
        .map(|cell| (*cell).to_owned())
        .collect(),
        ..Row::default()
    };
    let job = check_row(
        &sample(),
        &row,
        &headers,
        &mapping,
        &Defaults::default(),
        today(),
    )
    .unwrap();
    assert_eq!(job.reference, "00042");
    assert_eq!(job.site.as_ref().unwrap().street, "Straße des 17. Juni");
    assert_eq!(
        job.site.as_ref().unwrap().addition.as_deref(),
        Some("Hinterhaus")
    );
    assert_eq!(job.not_before_day(), Some(day("2026-12-01")));
    assert_eq!(job.assets, ["DE00056200000000000000000000123"]);
    assert_eq!(job.install.as_deref(), Some("mME, Dreipunkt"));
}

#[test]
fn the_sample_s_three_faults_name_row_column_and_value() {
    assert_eq!(
        lines(&Row {
            number: 12,
            ..with(2, "4814")
        }),
        ["Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)"]
    );
    assert_eq!(
        lines(&Row {
            number: 23,
            ..with(7, "31.02.2027")
        }),
        ["Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)"]
    );
    assert_eq!(
        lines(&Row {
            number: 31,
            ..with(0, " ")
        }),
        ["Zeile 31, Spalte „Auftragsnummer“: Die Auftragsnummer fehlt."]
    );
    let fault = &check(&with(2, "4814")).unwrap_err()[0];
    assert_eq!(
        serde_json::to_value(fault).unwrap(),
        json!({ "field": "/site/postcode", "column": 2, "header": "PLZ", "value": "4814",
                "code": "invalid-postcode", "sentence": "Die Postleitzahl hat fünf Ziffern." })
    );
}

#[test]
fn a_numeric_postcode_gets_its_leading_zeros_back() {
    let mut numeric = with(2, "4109");
    assert_eq!(lines(&numeric).len(), 1);
    numeric.numeric.insert(2);
    assert_eq!(check(&numeric).unwrap().site.unwrap().postcode, "04109");
    // Only the postcode, and only digits.
    numeric.numeric.insert(0);
    numeric.cells[0] = "42".to_owned();
    assert_eq!(check(&numeric).unwrap().reference, "42");
    numeric.cells[2] = "4109a".to_owned();
    assert_eq!(lines(&numeric).len(), 1);
    numeric.cells[2] = "481430".to_owned();
    assert_eq!(lines(&numeric).len(), 1);
}

#[test]
fn scientific_notation_is_refused_where_digits_are_identity() {
    assert_eq!(
        lines(&with(5, "1,23E+13")),
        [
            "Zeile 2, Spalte „Zähler-Nr.“: Die Zählernummer steht in Exponentialschreibweise. \
          Bitte die Spalte als Text formatieren und die Liste erneut exportieren. (1,23E+13)"
        ]
    );
    // The cell is reported once, not also as missing.
    let faults = check(&with(0, "4,71E+11")).unwrap_err();
    assert_eq!(faults.len(), 1);
    assert_eq!(
        (
            faults[0].field.as_str(),
            faults[0].code.as_str(),
            faults[0].column
        ),
        ("/reference", "scientific-notation", Some(0))
    );
    let mapping = propose_mapping(&headers());
    let refused = to_document(&with(0, "4,71E+11"), &headers(), &mapping, &defaults());
    assert_eq!(refused.unwrap_err()[0].code.as_str(), "scientific-notation");
    // A name or a street may look like it.
    assert!(check(&with(4, "1E+5")).is_ok());
}

#[test]
fn faults_of_cells_and_of_the_document_come_together() {
    let mut bad = with(5, "1,23E+13");
    bad.cells[2] = "4814".to_owned();
    bad.cells[6] = "kWh".to_owned();
    bad.cells[1] = "Hauptstraße".to_owned();
    let found = check(&bad).unwrap_err();
    assert_eq!(
        found
            .iter()
            .map(|f| (f.field.as_str(), f.code.as_str(), f.header.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("/device/serial", "scientific-notation", Some("Zähler-Nr.")),
            ("/registers", "invalid-register", Some("Zählwerke")),
            ("/site/house_number", "missing", Some("Adresse")),
            ("/site/postcode", "invalid-postcode", Some("PLZ")),
        ]
    );
    assert_eq!(
        lines(&with(6, "Tarif 1")),
        [
            "Zeile 2, Spalte „Zählwerke“: Die Kennzahl eines Zählwerks besteht aus 1 bis 20 \
          Ziffern und den Zeichen . : * und -. (Tarif 1)"
        ]
    );
    // An empty cell takes the job type's registers; without those it is a fault.
    let job = check(&with(6, "")).unwrap();
    assert_eq!(job.registers.len(), 1);
    assert_eq!(job.registers[0].code, "1.8.0");
    let mapping = propose_mapping(&headers());
    let bare = common::sample_without_default_registers();
    let empty = with(6, "");
    let found = check_row(&bare, &empty, &headers(), &mapping, &defaults(), today()).unwrap_err();
    assert_eq!(
        found.iter().map(|f| f.line(2)).collect::<Vec<_>>(),
        [
            "Zeile 2, Spalte „Zählwerke“: Der Auftragstyp verlangt einen Zählerstand je Zählwerk, \
          der Auftrag nennt aber kein Zählwerk."
        ]
    );
}

#[test]
fn an_empty_row_and_a_row_without_a_job_type_say_what_is_missing() {
    let empty = row(9, [""; 8]);
    let found = check(&empty).unwrap_err();
    let fields: Vec<&str> = found.iter().map(|fault| fault.field.as_str()).collect();
    assert_eq!(
        fields,
        [
            "/reference",
            "/due",
            "/site/street",
            "/site/house_number",
            "/site/postcode",
            "/site/town",
            "/customer/name",
            "/device/serial"
        ]
    );
    let mapping = propose_mapping(&headers());
    let untyped = check_row(
        &sample(),
        &good(),
        &headers(),
        &mapping,
        &Defaults::default(),
        today(),
    );
    let fault = &untyped.unwrap_err()[0];
    assert_eq!((fault.field.as_str(), fault.column), ("/type", None));
    assert_eq!(fault.line(2), "Zeile 2: Der Auftragstyp fehlt.");
}

#[test]
fn a_long_value_is_shown_shortened() {
    let long = "x".repeat(300);
    let fault = &check(&with(2, &long)).unwrap_err()[0];
    let shown = fault.value.as_deref().unwrap();
    assert_eq!(shown.chars().count(), 60);
    assert!(shown.ends_with('…'));
    let exact = "9".repeat(60);
    let fault = &check(&with(2, &exact)).unwrap_err()[0];
    assert_eq!(fault.value.as_deref(), Some(exact.as_str()));
}

#[test]
fn a_mapping_is_remembered_under_its_headers() {
    let digest = headers_digest(&headers());
    assert!(digest.starts_with("sha256:") && digest.len() == 71);
    let respelled: Vec<String> = headers()
        .iter()
        .map(|h| h.to_uppercase().replace('-', " "))
        .collect();
    assert_eq!(headers_digest(&respelled), digest);
    let mut reordered = headers();
    reordered.swap(0, 1);
    assert_ne!(headers_digest(&reordered), digest);
    assert_ne!(headers_digest(&headers()[..7]), digest);
    assert_eq!(sheet::normalise_header("Fällig bis"), "faelligbis");
}

#[test]
fn a_row_survives_storage() {
    let mut row = good();
    row.numeric.insert(2);
    let stored = serde_json::to_string(&row).unwrap();
    assert_eq!(serde_json::from_str::<Row>(&stored).unwrap(), row);
    let plain: Row = serde_json::from_str(r#"{ "number": 2, "cells": ["a"] }"#).unwrap();
    assert!(plain.numeric.is_empty());
    assert_eq!(
        serde_json::to_string(&plain).unwrap(),
        r#"{"number":2,"cells":["a"]}"#
    );
}

#[test]
fn every_field_is_recognised_by_its_own_label() {
    for field in Field::ALL {
        let mapping = propose_mapping(&[field.label().to_owned()]);
        assert_ne!(mapping, Mapping::default(), "{}", field.label());
    }
}
