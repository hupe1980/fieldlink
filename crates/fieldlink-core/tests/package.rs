//! A package's summary: counts, streets and prices, and nothing that names a customer.

mod common;

use common::{day, directory_files, id, sample};
use fieldlink_core::job::validate;
use fieldlink_core::package::summarise;
use fieldlink_core::{Framework, JobDocument, ValidJob, party};
use serde_json::json;

fn framework() -> Framework {
    let directory = party::compile(&sample(), &directory_files()).unwrap();
    directory.frameworks.into_iter().next().unwrap()
}

struct Sample<'a> {
    reference: &'a str,
    street: &'a str,
    number: &'a str,
    postcode: &'a str,
    name: &'a str,
    serial: &'a str,
    not_before: Option<&'a str>,
    due: &'a str,
}

fn job(sample_job: &Sample<'_>) -> ValidJob {
    let mut document = json!({
        "type": "zaehlerwechsel",
        "reference": sample_job.reference,
        "assets": [format!("DE-MELO-{}", sample_job.reference)],
        "due": sample_job.due,
        "site": { "street": sample_job.street, "house_number": sample_job.number,
                  "addition": "Hinterhaus-QQ", "postcode": sample_job.postcode,
                  "town": "Musterstadt" },
        "customer": { "name": sample_job.name },
        "device": { "serial": sample_job.serial },
        "registers": [{ "code": "1.8.1", "unit": "kWh" }],
    });
    if let Some(not_before) = sample_job.not_before {
        document["not_before"] = json!(not_before);
    }
    validate(
        &sample(),
        &JobDocument::from_value(document),
        day("2026-11-19"),
    )
    .unwrap()
}

fn jobs() -> Vec<ValidJob> {
    let job = |reference, street, number, postcode, name, serial, not_before, due| {
        job(&Sample {
            reference,
            street,
            number,
            postcode,
            name,
            serial,
            not_before,
            due,
        })
    };
    vec![
        job(
            "REF-7001",
            "Hauptstraße",
            "971",
            "48145",
            "Zacharias Quittenbaum",
            "SER-55501",
            Some("2026-12-05"),
            "2027-01-31",
        ),
        job(
            "REF-7002",
            "Am Markt",
            "972",
            "48143",
            "Xaver Yilmaz-Öztürk",
            "SER-55502",
            None,
            "2027-01-15",
        ),
        job(
            "REF-7003",
            "Hauptstraße",
            "973",
            "48145",
            "Wilhelmine Vogelsang",
            "SER-55503",
            Some("2026-12-01T08:00:00+01:00"),
            "2027-02-01T00:30:00+01:00",
        ),
        job(
            "REF-7004",
            "Hauptstraße",
            "974",
            "48143",
            "Ulrich Tiefenbach",
            "SER-55504",
            Some("2026-12-03"),
            "2027-01-20",
        ),
        job(
            "REF-7005",
            "Am Markt",
            "975",
            "48143",
            "Sieglinde Rosenkranz",
            "SER-55505",
            None,
            "2027-01-31",
        ),
    ]
}

#[test]
fn a_summary_counts_by_postcode_and_street_and_takes_the_widest_window() {
    let summary = summarise(&jobs(), &framework()).unwrap();
    assert_eq!(summary.firm, id("elektro-meier"));
    assert_eq!(summary.job_type, id("zaehlerwechsel"));
    assert_eq!(summary.count, 5);
    assert_eq!(summary.postcodes, ["48143", "48145"]);
    let streets: Vec<(&str, &str, usize)> = summary
        .streets
        .iter()
        .map(|s| (s.postcode.as_str(), s.street.as_str(), s.count))
        .collect();
    assert_eq!(
        streets,
        [
            ("48143", "Am Markt", 2),
            ("48143", "Hauptstraße", 1),
            ("48145", "Hauptstraße", 2)
        ]
    );
    assert_eq!(summary.not_before, Some(day("2026-12-01")));
    assert_eq!(summary.last_due, day("2027-02-01"));
    assert_eq!(
        summary.payment_term,
        "Zahlung 14 Tage nach der Wochenabrechnung"
    );
    assert_eq!(
        serde_json::to_value(&summary.prices).unwrap(),
        json!([
            { "item": "done", "label": "je erledigtem Auftrag", "amount": "38.50" },
            { "item": "wasted-trip", "label": "je Fehlfahrt", "amount": "12.00" },
        ])
    );
}

#[test]
fn a_summary_carries_no_house_number_name_serial_reference_or_asset() {
    let jobs = jobs();
    let text = serde_json::to_string(&summarise(&jobs, &framework()).unwrap()).unwrap();
    let debug = format!("{:?}", summarise(&jobs, &framework()).unwrap());
    for job in &jobs {
        let name_parts = job.customer.as_ref().unwrap().name.split(' ');
        let secrets = [
            job.site.as_ref().unwrap().house_number.as_str(),
            job.reference.as_str(),
            job.assets[0].as_str(),
            job.device.as_ref().unwrap().serial.as_str(),
            job.site.as_ref().unwrap().addition.as_deref().unwrap(),
            "MELO",
            "Musterstadt\"",
        ];
        for secret in secrets.into_iter().chain(name_parts) {
            assert!(!text.contains(secret), "{secret} in {text}");
            assert!(!debug.contains(secret), "{secret} in {debug}");
        }
    }
    assert_eq!(
        text,
        "{\"firm\":\"elektro-meier\",\"job_type\":\"zaehlerwechsel\",\"count\":5,\
         \"postcodes\":[\"48143\",\"48145\"],\"streets\":[\
         {\"postcode\":\"48143\",\"street\":\"Am Markt\",\"count\":2},\
         {\"postcode\":\"48143\",\"street\":\"Hauptstraße\",\"count\":1},\
         {\"postcode\":\"48145\",\"street\":\"Hauptstraße\",\"count\":2}],\
         \"not_before\":\"2026-12-01\",\"last_due\":\"2027-02-01\",\"prices\":[\
         {\"item\":\"done\",\"label\":\"je erledigtem Auftrag\",\"amount\":\"38.50\"},\
         {\"item\":\"wasted-trip\",\"label\":\"je Fehlfahrt\",\"amount\":\"12.00\"}],\
         \"payment_term\":\"Zahlung 14 Tage nach der Wochenabrechnung\"}"
    );
}

#[test]
fn no_jobs_give_no_summary_and_the_order_of_jobs_does_not_matter() {
    assert_eq!(summarise(&[], &framework()), None);
    let mut reversed = jobs();
    reversed.reverse();
    assert_eq!(
        summarise(&reversed, &framework()),
        summarise(&jobs(), &framework())
    );
    let one = &jobs()[1..2];
    let summary = summarise(one, &framework()).unwrap();
    assert_eq!((summary.count, summary.not_before), (1, None));
    assert_eq!(summary.last_due, day("2027-01-15"));
}
