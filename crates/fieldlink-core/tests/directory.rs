//! The data directory: Auftraggeber, firms and frameworks, every error at once.

mod common;

use common::{
    AUFTRAGGEBER, FIRM, FRAMEWORK, codes, day, directory_files, files, id, places, sample,
};
use fieldlink_core::framework::{self, assign};
use fieldlink_core::party::{self, Anrede, Bundesland};
use fieldlink_core::{Assignment, CompileError, Directory, Subject, eligible};

fn directory() -> Directory {
    party::compile(&sample(), &directory_files()).unwrap()
}

/// The contract's directory with one file's text changed.
fn with(path: &str, from: &str, to: &str) -> Result<Directory, Vec<CompileError>> {
    let mut files = directory_files();
    let file = files.iter_mut().find(|file| file.path == path).unwrap();
    assert!(file.text.contains(from), "{from} not in {path}");
    file.text = file.text.replace(from, to);
    party::compile(&sample(), &files)
}

fn framework_errors(from: &str, to: &str) -> Vec<CompileError> {
    with("frameworks/elektro-meier.toml", from, to).unwrap_err()
}

#[test]
fn the_contract_s_directory_compiles() {
    let directory = directory();
    let auftraggeber = &directory.auftraggeber;
    assert_eq!(auftraggeber.id.as_str(), "stadtwerke-musterstadt");
    assert_eq!(auftraggeber.bundesland, Bundesland::NW);
    assert_eq!(auftraggeber.anrede, Anrede::Sie);
    assert_eq!(
        auftraggeber.sender_name,
        "Stadtwerke Musterstadt, Messwesen"
    );

    let firm = &directory.firms[0];
    assert_eq!(
        (firm.id.as_str(), firm.name.as_str()),
        ("elektro-meier", "Elektro Meier GmbH")
    );
    assert_eq!(firm.nachweise.len(), 2);
    let ids: Vec<&str> = firm.people.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["kemal-aydin", "jonas-keller", "lea-brandt"]);
    assert_eq!(firm.people[0].holder.name, "Kemal Aydın");
    assert_eq!(
        firm.people[0].holder.nachweise[0].kind.as_str(),
        "elektrofachkraft"
    );
    assert_eq!(
        firm.person("jonas-keller").unwrap().holder.name,
        "Jonas Keller"
    );
    assert!(firm.person("jonas").is_none());

    let framework = &directory.frameworks[0];
    assert_eq!(framework.firm, firm.id);
    assert_eq!(framework.email, "auftrag@elektro-meier.example");
    assert_eq!(framework.answer_within_working_days, 5);
    assert_eq!(
        framework.payment_term_sentence(),
        "Zahlung 14 Tage nach der Wochenabrechnung"
    );
    assert_eq!(
        (
            framework.acceptance_working_days,
            framework.review_working_days,
            framework.payment_days,
            framework.sample_percent
        ),
        (10, 4, 14, 20)
    );
    assert_eq!(framework.lots[0].postcodes[0].to_string(), "48143-48149");
    let prices = &framework.prices[&id("zaehlerwechsel")];
    assert_eq!(prices[&id("done")].german(), "38,50 €");
    assert_eq!(prices[&id("wasted-trip")].to_string(), "12.00");
}

#[test]
fn a_compiled_firm_and_its_people_can_be_asked_about() {
    let catalog = sample();
    let directory = directory();
    let firm = &directory.firms[0];
    let holder = firm.holder();
    assert!(holder.validate(&catalog, Subject::Firm).is_ok());
    let person = &firm.people[0].holder;
    assert!(person.validate(&catalog, Subject::Person).is_ok());
    let job = id("zaehlerwechsel");
    let yes = eligible(&catalog, &job, &holder, Some(person), day("2027-01-31")).unwrap();
    assert!(yes.eligible);
    let no = eligible(&catalog, &job, &holder, None, day("2028-01-31")).unwrap();
    assert_eq!(no.reasons[0].code.as_str(), "nachweis-expired");
    // One of the sample's people holds a record that has ended.
    let lea = &firm.person("lea-brandt").unwrap().holder;
    let lapsed = eligible(&catalog, &job, &holder, Some(lea), day("2026-11-19")).unwrap();
    assert!(!lapsed.eligible);
    assert_eq!(lapsed.reasons[0].code.as_str(), "nachweis-expired");
    assert_eq!(lapsed.reasons[0].until, Some(day("2026-10-31")));
}

#[test]
fn a_person_needs_an_id_that_is_unique_in_the_firm() {
    let firm = "firms/elektro-meier.toml";
    let errors = with(firm, "id   = \"jonas-keller\"\n", "").unwrap_err();
    assert_eq!(codes(&errors), ["missing-key"]);
    assert!(errors[0].sentence.contains("id"), "{errors:?}");
    assert_eq!(errors[0].file, firm);

    let errors = with(firm, "\"jonas-keller\"", "\"kemal-aydin\"").unwrap_err();
    assert_eq!(codes(&errors), ["duplicate-id"]);
    assert!(errors[0].sentence.contains("kemal-aydin"));

    let errors = with(firm, "\"jonas-keller\"", "\"Jonas Keller\"").unwrap_err();
    assert_eq!(codes(&errors), ["invalid-id"]);

    let long = format!("\"{}\"", "a".repeat(41));
    let errors = with(firm, "\"jonas-keller\"", &long).unwrap_err();
    assert_eq!(codes(&errors), ["invalid-id"]);
    assert!(errors[0].sentence.contains("40"), "{errors:?}");
    let longest = format!("\"{}\"", "a".repeat(40));
    assert!(with(firm, "\"jonas-keller\"", &longest).is_ok());

    // Every faulty person is named in one run.
    let both = with(firm, "id   = \"jonas-keller\"\n", "")
        .map(|_| ())
        .unwrap_err()
        .len()
        + with(firm, "id   = \"lea-brandt\"\n", "").unwrap_err().len();
    assert_eq!(both, 2);
}

#[test]
fn a_job_is_assigned_by_postcode_and_job_type() {
    let frameworks = directory().frameworks;
    let job = id("zaehlerwechsel");
    let covered = Assignment::Covered {
        firm: id("elektro-meier"),
        lot: id("innenstadt"),
    };
    for postcode in ["48143", "48146", "48149", "48151"] {
        assert_eq!(assign(&frameworks, &job, postcode), covered, "{postcode}");
    }
    for postcode in ["48142", "48150", "48231", "4814", "", "48143 "] {
        assert_eq!(assign(&frameworks, &job, postcode), Assignment::Uncovered);
    }
    // The postcode is covered, the job type is not.
    assert_eq!(
        assign(&frameworks, &id("gaszaehler"), "48143"),
        Assignment::Uncovered
    );
    assert_eq!(assign(&[], &job, "48143"), Assignment::Uncovered);
    assert_eq!(
        serde_json::to_string(&covered).unwrap(),
        r#"{"covered":{"firm":"elektro-meier","lot":"innenstadt"}}"#
    );
}

#[test]
fn a_framework_s_version_follows_its_content() {
    let version = |from: &str, to: &str| {
        let directory = with("frameworks/elektro-meier.toml", from, to).unwrap();
        directory.frameworks[0].version.clone()
    };
    let original = directory().frameworks[0].version.clone();
    assert!(original.as_str().starts_with("sha256:") && original.as_str().len() == 71);
    assert_eq!(version("id        =", "id ="), original);
    assert_eq!(version("\"38.50\"", "38.5"), original);
    for (from, to) in [
        ("38.50", "38.51"),
        ("48151", "48152"),
        ("= 5", "= 6"),
        ("payment_days               = 14", "payment_days = 15"),
        (
            "acceptance_working_days    = 10",
            "acceptance_working_days = 9",
        ),
        ("[\"customer\", \"client\"]", "[\"customer\"]"),
        ("sample_percent             = 20", "sample_percent = 19"),
        ("auftrag@", "auftraege@"),
        ("innenstadt", "mitte"),
    ] {
        assert_ne!(version(from, to), original, "{from}");
    }
}

#[test]
fn an_unknown_key_and_a_price_that_is_no_number_are_both_named() {
    let mut all = directory_files();
    all[2].text = all[2]
        .text
        .replace("email        =", "emial =")
        .replace("\"38.50\"", "\"viel\"\nbonus = \"1.00\"");
    let errors = party::compile(&sample(), &all).unwrap_err();
    assert_eq!(
        errors.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "frameworks/elektro-meier.toml:1:1: Der Schlüssel ‚email‘ fehlt.",
            "frameworks/elektro-meier.toml:2:1: Der Schlüssel ‚emial‘ ist nicht vorgesehen.",
            "frameworks/elektro-meier.toml:17:15: ‚viel‘ ist kein Preis: Ziffern mit höchstens \
             zwei Nachkommastellen wie 38.50.",
            "frameworks/elektro-meier.toml:18:1: Die Preisposition ‚bonus‘ hat der Auftragstyp \
             nicht.",
        ]
    );
}

#[test]
#[allow(clippy::too_many_lines, reason = "one framework per mistake")]
fn every_mistake_of_a_framework_has_its_code() {
    for (from, to, expected) in [
        (
            "email        = \"auftrag@elektro-meier.example\"",
            "",
            vec!["missing-key"],
        ),
        (
            "auftrag@elektro-meier.example",
            "Meier <a@b.de>",
            vec!["invalid-email"],
        ),
        ("[\"zaehlerwechsel\"]", "[]", vec!["empty", "unlisted-job"]),
        (
            "[\"zaehlerwechsel\"]",
            "[\"gaszaehler\"]",
            vec!["unknown-job", "unlisted-job"],
        ),
        (
            "[\"zaehlerwechsel\"]",
            "[\"zaehlerwechsel\", \"zaehlerwechsel\"]",
            vec!["duplicate-id"],
        ),
        (
            "acceptance_working_days    = 10",
            "acceptance_working_days = 16",
            vec!["out-of-range"],
        ),
        ("acceptance_working_days    = 10", "", vec!["missing-key"]),
        (
            "sample_percent             = 20",
            "sample_percent = 21",
            vec!["out-of-range"],
        ),
        (
            "review_working_days        = 4",
            "review_working_days = 11",
            vec!["out-of-range"],
        ),
        (
            "payment_days               = 14",
            "payment_days = 31",
            vec!["out-of-range"],
        ),
        (
            "payment_days               = 14",
            "payment_days = 0",
            vec!["out-of-range"],
        ),
        ("\"weekly\"", "\"monthly\"", vec!["invalid-value"]),
        (
            "[\"customer\", \"client\"]",
            "[\"customer\", \"boss\"]",
            vec!["unknown-party"],
        ),
        (
            "[\"customer\", \"client\"]",
            "[\"client\", \"client\"]",
            vec!["duplicate-id"],
        ),
        (
            "answer_within_working_days",
            "payment_term = \"14 Tage\"\nanswer_within_working_days",
            vec!["unknown-key"],
        ),
        ("= 5", "= 0", vec!["out-of-range"]),
        ("= 5", "= 31", vec!["out-of-range"]),
        ("= 5", "= 300", vec!["out-of-range"]),
        ("= 5", "= \"5\"", vec!["wrong-type"]),
        ("= 5", "= 5.0", vec!["wrong-type"]),
        ("\"48151\"", "\"4815\"", vec!["invalid-postcode-range"]),
        (
            "\"48143-48149\"",
            "\"48149-48143\"",
            vec!["invalid-postcode-range"],
        ),
        ("\"48151\"", "\"48145\"", vec!["overlapping-lots"]),
        (
            "postcodes = [\"48143-48149\", \"48151\"]",
            "postcodes = []",
            vec!["empty"],
        ),
        (
            "[[lot]]\nid        = \"innenstadt\"\n",
            "[[lot]]\n",
            vec!["missing-key"],
        ),
        ("wasted-trip = \"12.00\"", "", vec!["missing-price"]),
        ("\"12.00\"", "true", vec!["invalid-price"]),
        ("\"12.00\"", "-12", vec!["invalid-price"]),
        (
            "[prices.zaehlerwechsel]",
            "[prices.heizung]",
            vec!["missing-price", "missing-price", "unlisted-job"],
        ),
    ] {
        assert_eq!(
            codes(&framework_errors(from, to)),
            expected,
            "{from} → {to}"
        );
    }
    // The sample is optional and no failed visit need be paid.
    let lenient = with(
        "frameworks/elektro-meier.toml",
        "sample_percent             = 20",
        "",
    )
    .unwrap();
    assert_eq!(lenient.frameworks[0].sample_percent, 0);
    let unpaid = with(
        "frameworks/elektro-meier.toml",
        "[\"customer\", \"client\"]",
        "[]",
    )
    .unwrap();
    assert!(unpaid.frameworks[0].paid_failed_visits.is_empty());
    let window = framework_errors(
        "acceptance_working_days    = 10",
        "acceptance_working_days = 16",
    );
    assert!(
        window[0].sentence.contains("DE-BGB-271a-3"),
        "{}",
        window[0].sentence
    );
    let no_lot = FRAMEWORK.replace(
        "[[lot]]\nid        = \"innenstadt\"\npostcodes = [\"48143-48149\", \"48151\"]\n",
        "",
    );
    let errors = framework::compile(
        &sample(),
        &files(&[("frameworks/elektro-meier.toml", &no_lot)]),
    );
    assert_eq!(codes(&errors.unwrap_err()), ["empty"]);
}

#[test]
fn lots_do_not_overlap_across_frameworks() {
    let other = FRAMEWORK
        .replace("innenstadt", "nord")
        .replace("\"48143-48149\", \"48151\"", "\"48100-48143\", \"48160\"");
    let mut all = directory_files();
    all.extend(files(&[
        ("firms/blitz.toml", "name = \"Blitz GmbH\"\n"),
        ("frameworks/blitz.toml", &other),
    ]));
    let errors = party::compile(&sample(), &all).unwrap_err();
    assert_eq!(
        errors.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "frameworks/elektro-meier.toml:14:14: Die Postleitzahlen ‚48143-48149‘ gehören schon \
          zum Los ‚nord‘ der Firma ‚blitz‘."
        ]
    );
    let apart = other.replace("48100-48143", "48100-48142");
    all.last_mut().unwrap().text = apart;
    let directory = party::compile(&sample(), &all).unwrap();
    let firms: Vec<&str> = directory
        .frameworks
        .iter()
        .map(|f| f.firm.as_str())
        .collect();
    assert_eq!(firms, ["blitz", "elektro-meier"]);
    let job = id("zaehlerwechsel");
    assert!(matches!(
        assign(&directory.frameworks, &job, "48160"),
        Assignment::Covered { firm, .. } if firm.as_str() == "blitz"
    ));
}

#[test]
fn frameworks_alone_compile_as_the_directory_compiles_them() {
    let only = files(&[("frameworks/elektro-meier.toml", FRAMEWORK)]);
    assert_eq!(
        framework::compile(&sample(), &only).unwrap(),
        directory().frameworks
    );
    let errors = framework::compile(&sample(), &directory_files()).unwrap_err();
    assert_eq!(
        places(&errors),
        [
            "auftraggeber.toml:1:1 unexpected-file",
            "firms/elektro-meier.toml:1:1 unexpected-file"
        ]
    );
    assert_eq!(framework::compile(&sample(), &[]).unwrap(), []);
}

#[test]
fn every_mistake_of_the_auftraggeber_has_its_code() {
    let errors = |from: &str, to: &str| codes(&with("auftraggeber.toml", from, to).unwrap_err());
    assert_eq!(errors("\"NW\"", "\"NRW\""), ["unknown-bundesland"]);
    assert_eq!(errors("\"sie\"", "\"ihr\""), ["unknown-anrede"]);
    assert_eq!(errors("\"sie\"", "true"), ["wrong-type"]);
    assert_eq!(
        errors("messwesen@stadtwerke-musterstadt.example", "messwesen"),
        ["invalid-email"]
    );
    assert_eq!(
        errors("\"stadtwerke-musterstadt\"", "\"Stadtwerke\""),
        ["invalid-id"]
    );
    assert_eq!(
        errors("name         = \"Stadtwerke Musterstadt\"", "nmae = \"x\""),
        ["missing-key", "unknown-key"]
    );
    assert_eq!(
        errors("Stadtwerke Musterstadt, Messwesen", "A\\r\\nB"),
        ["invalid-text"]
    );
    let du = with("auftraggeber.toml", "\"sie\"", "\"du\"").unwrap();
    assert_eq!(du.auftraggeber.anrede, Anrede::Du);
    let default = with("auftraggeber.toml", "anrede       = \"sie\"", "").unwrap();
    assert_eq!(default.auftraggeber.anrede, Anrede::Sie);
    for land in Bundesland::ALL {
        assert_eq!(Bundesland::parse(land.as_str()), Some(land));
    }
    assert_eq!(Bundesland::parse("nw"), None);
}

#[test]
fn every_mistake_of_a_firm_has_its_code_and_its_place() {
    let errors =
        |from: &str, to: &str| places(&with("firms/elektro-meier.toml", from, to).unwrap_err());
    assert_eq!(
        errors("\"handwerksrolle\"", "\"meisterbrief\""),
        ["firms/elektro-meier.toml:5:14 unknown-nachweis"]
    );
    assert_eq!(
        errors("\"handwerksrolle\"", "\"elektrofachkraft\""),
        ["firms/elektro-meier.toml:5:14 wrong-subject"]
    );
    assert_eq!(
        errors(
            "kind       = \"elektrofachkraft\"",
            "kind       = \"handwerksrolle\""
        ),
        [
            "firms/elektro-meier.toml:22:16 wrong-subject",
            "firms/elektro-meier.toml:32:16 wrong-subject"
        ]
    );
    assert_eq!(
        errors("2027-12-31", "2023-12-31"),
        ["firms/elektro-meier.toml:15:15 invalid-validity"]
    );
    assert_eq!(
        errors(
            "valid_from = 2019-03-01",
            "valid_from = \"2019-03-01\"\nnummer = \"815\""
        ),
        [
            "firms/elektro-meier.toml:7:14 wrong-type",
            "firms/elektro-meier.toml:8:1 unknown-key"
        ]
    );
    assert_eq!(
        errors("name = \"Kemal Aydın\"", "nmae = \"Kemal Aydın\""),
        [
            "firms/elektro-meier.toml:18:1 missing-key",
            "firms/elektro-meier.toml:20:1 unknown-key"
        ]
    );
    assert_eq!(
        errors(
            "name  = \"Elektro Meier GmbH\"",
            "name  = \"\"\nowner = \"Meier\""
        ),
        [
            "firms/elektro-meier.toml:2:9 invalid-text",
            "firms/elektro-meier.toml:3:1 unknown-key"
        ]
    );
    let wrong = with(
        "firms/elektro-meier.toml",
        "\"HWK Münster\"",
        "\"HWK\"\nvalid_until = 2018-01-01",
    )
    .unwrap_err();
    assert_eq!(
        wrong[0].sentence,
        "Der Nachweis ‚Eintrag in der Handwerksrolle‘ endet vor seinem Beginn."
    );
}

#[test]
fn every_error_of_every_file_comes_in_one_run() {
    let all = files(&[
        (
            "auftraggeber.toml",
            &AUFTRAGGEBER.replace("\"NW\"", "\"XX\""),
        ),
        (
            "firms/elektro-meier.toml",
            &FIRM.replace("\"handwerksrolle\"", "\"x\""),
        ),
        ("firms/Blitz GmbH.toml", "name = \"Blitz\"\n"),
        ("firms/kaputt.toml", "name = \n"),
        (
            "frameworks/elektro-meier.toml",
            &FRAMEWORK.replace("= 5", "= 50"),
        ),
        ("frameworks/niemand.toml", FRAMEWORK),
        ("frameworks/alt/elektro-meier.toml", FRAMEWORK),
        ("notes.toml", "x = 1\n"),
        ("README.md", "not TOML"),
        ("firms/.DS_Store", "\u{0}"),
    ]);
    assert_eq!(
        places(&party::compile(&sample(), &all).unwrap_err()),
        [
            "auftraggeber.toml:4:16 unknown-bundesland",
            "firms/Blitz GmbH.toml:1:1 invalid-id",
            "firms/elektro-meier.toml:5:14 unknown-nachweis",
            "firms/kaputt.toml:1:8 toml-syntax",
            "frameworks/alt/elektro-meier.toml:1:1 unexpected-file",
            "frameworks/elektro-meier.toml:4:30 out-of-range",
            "frameworks/niemand.toml:1:1 unknown-firm",
            "frameworks/niemand.toml:14:14 overlapping-lots",
            "frameworks/niemand.toml:14:29 overlapping-lots",
            "notes.toml:1:1 unexpected-file",
        ]
    );
}

#[test]
fn a_directory_needs_its_auftraggeber_and_refuses_oversized_and_doubled_files() {
    let errors = party::compile(&sample(), &[]).unwrap_err();
    assert_eq!(
        codes(&errors),
        [
            "missing-key",
            "missing-key",
            "missing-key",
            "missing-key",
            "missing-key"
        ]
    );
    assert!(
        errors
            .iter()
            .all(|e| e.file == "auftraggeber.toml" && e.line == 1)
    );

    let mut all = directory_files();
    all.push(all[2].clone());
    all.extend(files(&[("firms/gross.toml", &"#".repeat(256 * 1024 + 1))]));
    assert_eq!(
        places(&party::compile(&sample(), &all).unwrap_err()),
        [
            "firms/gross.toml:1:1 limit-file-size",
            "frameworks/elektro-meier.toml:1:1 unexpected-file"
        ]
    );
}

#[test]
fn compiling_does_not_depend_on_the_order_of_the_files() {
    let mut reversed = directory_files();
    reversed.reverse();
    assert_eq!(party::compile(&sample(), &reversed).unwrap(), directory());
}

#[test]
fn a_firm_name_has_at_most_100_characters() {
    let firm = "firms/elektro-meier.toml";
    let long = format!("name  = \"{}\"", "M".repeat(101));
    let errors = with(firm, "name  = \"Elektro Meier GmbH\"", &long).unwrap_err();
    assert_eq!(codes(&errors), ["limit-name"]);
    assert_eq!(errors[0].file, firm);
    let longest = format!("name  = \"{}\"", "M".repeat(100));
    assert!(with(firm, "name  = \"Elektro Meier GmbH\"", &longest).is_ok());
}
