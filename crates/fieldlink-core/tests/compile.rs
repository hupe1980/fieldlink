//! Compiling catalogues: every error at once, strict keys, limits, the content version.

mod common;

use common::{CATALOG, JOB, JOB_PATH, codes, files, sample, sample_files, with_job};
use fieldlink_core::{CompileError, compile, golden};

const HEADER: &str = "[catalogue]\nname = \"Test\"\n";

const HEAD: &str = "name = \"J\"\nresult = \"device-change.v1\"\nprices = [\"done\"]\nretention = \"werk-2\"\nappointment = { policy = \"agreed\" }\n\
     [price_for]\naccepted = \"done\"\n";

/// The capture that fills the `index`th field a result cannot do without; after
/// those, a scan that fills nothing.
fn capture(index: usize) -> String {
    let own = match index {
        0 => "kind = \"scan\"\nfills = \"old.serial\"",
        1 => "kind = \"reading\"\nper = \"register\"\nfills = \"old.readings\"",
        2 => "kind = \"scan\"\nfills = \"new.serial\"",
        3 => "kind = \"reading\"\nper = \"register\"\nfills = \"new.readings\"",
        _ => "kind = \"scan\"",
    };
    format!("[[step.capture]]\nid = \"c{index}\"\nlabel = \"C\"\n{own}\n")
}

/// A job type whose first step fills the result and whose second step has the single
/// capture `capture`.
fn job_with(extra: &str) -> String {
    let base: String = (0..4).map(capture).collect();
    format!(
        "{HEAD}\n[[step]]\nid = \"base\"\nlabel = \"B\"\n{base}\n\
         [[step]]\nid = \"s\"\nlabel = \"S\"\n\n[[step.capture]]\n{extra}\n"
    )
}

fn errors_of(job: &str) -> Vec<CompileError> {
    compile(&files(&[("catalog.toml", HEADER), ("jobs/j.toml", job)])).unwrap_err()
}

#[test]
fn the_sample_catalogue_compiles_and_its_golden_tests_pass() {
    let catalog = sample();
    assert_eq!(catalog.name(), "Beispielkatalog Messstellenbetrieb");
    assert_eq!(catalog.jobs().len(), 1);
    assert_eq!(catalog.nachweis_kinds().len(), 3);
    assert_eq!(golden::run(&catalog).unwrap(), catalog.golden().len());
    assert_eq!(catalog.golden().len(), 23);
}

#[test]
fn every_reason_and_every_item_has_a_golden_test_in_the_sample() {
    let catalog = sample();
    let stated: Vec<&String> = catalog
        .golden()
        .iter()
        .filter_map(|t| t.expected.as_ref().ok())
        .flat_map(|expected| expected.because.iter().chain(&expected.marks))
        .collect();
    let codes = fieldlink_core::EligibilityCode::ALL
        .iter()
        .map(|c| c.as_str())
        .chain(fieldlink_core::ItemCode::ALL.iter().map(|c| c.as_str()))
        .chain(["photo-kept"]);
    for code in codes {
        assert!(
            stated.iter().any(|s| s.ends_with(&format!(": {code}"))),
            "no golden test states {code}"
        );
    }
    assert!(catalog.golden().iter().any(|t| t.expected.is_err()));
}

#[test]
fn a_golden_test_can_expect_a_refusal_by_its_code() {
    let test = |expect: &str| {
        let body = format!(
            "[test.no-registers]\njob = \"zaehlerwechsel\"\nask = \"complete\"\n\
             facts = {{ device = {{ serial = \"1ESY1160123456\" }} }}\nexpect = {expect}\n"
        );
        compile(&files(&[
            ("catalog.toml", CATALOG),
            (JOB_PATH, JOB),
            ("tests/a.toml", &body),
        ]))
    };
    let catalog = test("{ refused = \"inconsistent-facts\" }").unwrap();
    assert_eq!(golden::run(&catalog).unwrap(), 1);

    let catalog = test("{ refused = \"unknown-job\" }").unwrap();
    let failure = golden::run(&catalog).unwrap_err().remove(0);
    assert_eq!(failure.expected.unwrap_err().as_str(), "unknown-job");
    assert_eq!(
        failure.actual.unwrap_err().code.as_str(),
        "inconsistent-facts"
    );

    let catalog = test("{ complete = false }").unwrap();
    assert!(golden::run(&catalog).unwrap_err()[0].actual.is_err());

    // A refusal has a code the crate knows, and neither verdict nor reasons.
    for expect in [
        "{ refused = \"no-such-code\" }",
        "{ refused = \"inconsistent-facts\", complete = false }",
        "{ refused = \"inconsistent-facts\", because = [] }",
    ] {
        assert_eq!(
            codes(&test(expect).unwrap_err()),
            ["invalid-test"],
            "{expect}"
        );
    }
}

#[test]
fn a_changed_expectation_fails_naming_test_expected_and_actual() {
    let changed = common::COMPLETENESS.replacen(
        "expect = { complete = false, because = [\"old-meter/old-serial: mismatch\"] }",
        "expect = { complete = true }",
        1,
    );
    let catalog = compile(&files(&[
        ("catalog.toml", CATALOG),
        (JOB_PATH, JOB),
        ("tests/completeness.toml", &changed),
    ]))
    .unwrap();
    let mut failures = golden::run(&catalog).unwrap_err();
    assert_eq!(failures.len(), 1);
    let failure = failures.remove(0);
    assert_eq!(failure.name, "wrong-meter");
    assert!(failure.expected.unwrap().positive);
    let actual = failure.actual.unwrap();
    assert!(!actual.positive);
    assert_eq!(actual.because, ["old-meter/old-serial: mismatch"]);
}

#[test]
fn every_failing_golden_test_is_reported_in_name_order() {
    let eligibility = common::ELIGIBILITY.replace(
        "\"firm/installateurverzeichnis: nachweis-expired\"]",
        "\"firm/installateurverzeichnis: nachweis-missing\"]",
    );
    let completeness = common::COMPLETENESS
        .replacen(
            "expect = { complete = false, because = [\"old-meter/old-serial: mismatch\"] }",
            "expect = { complete = true }",
            1,
        )
        .replace(
            "expect = { refused = \"inconsistent-facts\" }",
            "expect = { complete = true }",
        );
    let catalog = compile(&files(&[
        ("catalog.toml", CATALOG),
        (JOB_PATH, JOB),
        ("tests/eligibility.toml", &eligibility),
        ("tests/completeness.toml", &completeness),
    ]))
    .unwrap();
    let failures = golden::run(&catalog).unwrap_err();
    let names: Vec<&str> = failures.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "expired-register-entry",
            "job-without-registers",
            "wrong-meter"
        ]
    );
    assert!(failures[1].actual.is_err());
}

#[test]
fn a_register_of_a_golden_test_states_code_and_unit() {
    let test = |registers: &str| {
        let body = format!(
            "[test.units]\njob = \"zaehlerwechsel\"\nask = \"complete\"\n\
             facts = {{ device = {{ serial = \"1\" }}, registers = {registers} }}\n\
             expect = {{ complete = false }}\n"
        );
        compile(&files(&[
            ("catalog.toml", CATALOG),
            (JOB_PATH, JOB),
            ("tests/a.toml", &body),
        ]))
    };
    let catalog = test("[{ code = \"7-0:3.0.0\", unit = \"m3\" }]").unwrap();
    assert_eq!(catalog.golden().len(), 1);
    for (registers, expected) in [
        ("[\"1.8.1\"]", vec!["wrong-type"]),
        ("[{ code = \"1.8.1\" }]", vec!["missing-key"]),
        (
            "[{ code = \"1.8.1\", unit = \"MWh\" }]",
            vec!["invalid-test"],
        ),
        (
            "[{ code = \"1.8.1\", unit = \"kWh\", tariff = 1 }]",
            vec!["unknown-key"],
        ),
    ] {
        assert_eq!(
            codes(&test(registers).unwrap_err()),
            expected,
            "{registers}"
        );
    }
}

#[test]
fn three_independent_mistakes_are_all_reported() {
    let job = JOB
        .replace(
            "nachweis = \"installateurverzeichnis\"",
            "nachweis = \"gasregister\"",
        )
        .replace("id     = \"old-photo\"", "id     = \"old-serial\"")
        .replacen("checks = [\"sharp\"]", "checks = [\"bright\"]", 1);
    let errors = with_job(&job).unwrap_err();
    assert_eq!(
        codes(&errors),
        ["unknown-nachweis", "duplicate-id", "unknown-check"]
    );
    for e in &errors {
        assert_eq!(e.file, JOB_PATH);
        assert!(e.line > 1 && e.column > 1, "{e:?}");
        assert!(!e.sentence.is_empty());
    }
    assert!(errors[0].sentence.contains("gasregister"));
    assert!(errors[1].sentence.contains("old-serial"));
    assert!(errors[2].sentence.contains("bright"));
}

#[test]
fn a_misspelled_a_missing_and_a_mistyped_key_do_not_hide_each_other() {
    let job = JOB
        .replace(
            "scope    = \"elektrotechniker\"",
            "scpoe    = \"elektrotechniker\"",
        )
        .replace("retention = \"messgeraet-5\"", "# retention")
        .replace(
            "prices    = [\"done\", \"wasted-trip\"]",
            "prices    = \"done\"",
        )
        .replace(
            "nachweis = \"installateurverzeichnis\"",
            "nachweis = \"gasregister\"",
        );
    let errors = with_job(&job).unwrap_err();
    let found: Vec<(&str, usize, usize)> = errors
        .iter()
        .map(|e| (e.code.as_str(), e.line, e.column))
        .collect();
    assert_eq!(
        found,
        [
            ("missing-key", 1, 1),
            ("wrong-type", 4, 13),
            ("unknown-key", 13, 1),
            ("unknown-nachweis", 16, 12),
        ]
    );
    assert!(errors.iter().all(|e| e.file == JOB_PATH));
    assert!(errors[0].sentence.contains("\u{201A}retention\u{2018}"));
    assert_eq!(
        errors[1].sentence,
        "Der Wert von \u{201A}prices\u{2018} muss eine Liste sein."
    );
    assert!(errors[2].sentence.contains("\u{201A}scpoe\u{2018}"));
    assert!(errors[3].sentence.contains("\u{201A}gasregister\u{2018}"));
    assert_eq!(
        errors[0].to_string(),
        format!("{JOB_PATH}:1:1: {}", errors[0].sentence)
    );
}

#[test]
fn mistakes_in_golden_tests_are_all_reported_with_their_places() {
    let tests = "[test.a]\njob = \"zaehlerwechsel\"\nask = \"eligible\"\non = \"2027-01-12\"\n\
                 firm = [{ kind = \"handwerksrolle\", valid_from = 2019-03-01, since = 1 }]\n\
                 expect = { eligible = \"no\" }\n\n\
                 [test.b]\njob = \"zaehlerwechsel\"\nask = \"complete\"\nexpect = { complete = true }\n\n\
                 [test.b.evidence]\nold-serial = { scan = 5 }\n\
                 old-photo = { photo = { digest = \"d\", findings = { bright = true } } }\n";
    let errors = compile(&files(&[
        ("catalog.toml", CATALOG),
        (JOB_PATH, JOB),
        ("tests/t.toml", tests),
    ]))
    .unwrap_err();
    let found: Vec<(&str, usize)> = errors.iter().map(|e| (e.code.as_str(), e.line)).collect();
    assert_eq!(
        found,
        [
            ("wrong-type", 4),
            ("missing-key", 5),
            ("unknown-key", 5),
            ("wrong-type", 6),
            ("wrong-type", 14),
            ("unknown-check", 15),
        ]
    );
}

#[test]
fn errors_are_sorted_by_file_line_and_column() {
    let errors = compile(&files(&[
        (
            "tests/z.toml",
            "[test.t]\njob = \"zaehlerwechsel\"\nbogus = 1\n",
        ),
        (
            JOB_PATH,
            &JOB.replace("\"messgeraet-5\"", "\"ewig\"")
                .replace("\"sharp\"", "\"hell\""),
        ),
        (
            "catalog.toml",
            &CATALOG.replace("\"DE-NAV-13-2\"", "\"NAV 13\""),
        ),
    ]))
    .unwrap_err();
    let places: Vec<(&str, usize, usize)> = errors
        .iter()
        .map(|e| (e.file.as_str(), e.line, e.column))
        .collect();
    let mut sorted = places.clone();
    sorted.sort_unstable();
    assert_eq!(places, sorted);
    assert_eq!(
        codes(&errors),
        [
            "invalid-rule-id",
            "unknown-retention",
            "unknown-check",
            "unknown-check",
            "missing-key",
            "missing-key",
            "unknown-key"
        ]
    );
}

#[test]
fn an_unknown_key_is_refused_by_name_and_place() {
    let errors = with_job(&JOB.replace("result    =", "pirce = 1\nresult    =")).unwrap_err();
    assert_eq!(codes(&errors), ["unknown-key"]);
    assert_eq!((errors[0].line, errors[0].column), (2, 1));
    assert!(errors[0].sentence.contains("\u{201A}pirce\u{2018}"));

    let nested = JOB.replacen(
        "per   = \"register\"",
        "per   = \"register\"\n  unit  = \"kWh\"",
        1,
    );
    let errors = with_job(&nested).unwrap_err();
    assert_eq!(codes(&errors), ["unknown-key"]);
    assert!(errors[0].sentence.contains("unit"));

    let errors = compile(&files(&[(
        "catalog.toml",
        "[catalogue]\nname = \"x\"\n[nachweis.a]\nsubject = \"firm\"\nlabel = \"A\"\nlable = \"B\"\n",
    )]))
    .unwrap_err();
    assert_eq!(codes(&errors), ["unknown-key"]);
    assert_eq!(errors[0].line, 6);
}

#[test]
fn a_key_of_another_capture_kind_is_unknown() {
    let errors = errors_of(&job_with(
        "id = \"c\"\nkind = \"photo\"\nlabel = \"C\"\nexpect = \"device.serial\"",
    ));
    assert_eq!(codes(&errors), ["unknown-key"]);
    assert!(errors[0].sentence.contains("expect"));
}

#[test]
fn a_capture_id_is_unique_across_the_job_type() {
    let errors =
        with_job(&JOB.replace("id    = \"new-reading\"", "id    = \"old-reading\"")).unwrap_err();
    assert_eq!(codes(&errors), ["duplicate-id"]);
    assert!(errors[0].sentence.contains("old-reading"));
}

#[test]
fn duplicate_steps_options_scopes_and_prices_are_errors() {
    let job = JOB
        .replace("id    = \"new-meter\"", "id    = \"old-meter\"")
        .replace("{ id = \"damaged\"", "{ id = \"intact\"")
        .replace("[\"done\", \"wasted-trip\"]", "[\"done\", \"done\"]");
    assert_eq!(
        codes(&with_job(&job).unwrap_err()),
        // `failed-visit = "wasted-trip"` names an item the list no longer has.
        [
            "duplicate-id",
            "unknown-price-item",
            "duplicate-id",
            "duplicate-id"
        ]
    );
    let catalog = CATALOG.replace("\"installateur-heizungsbauer\"", "\"elektrotechniker\"");
    let errors = compile(&files(&[("catalog.toml", &catalog), (JOB_PATH, JOB)])).unwrap_err();
    assert_eq!(codes(&errors), ["duplicate-id"]);
}

#[test]
fn a_stated_job_id_must_equal_the_file_stem() {
    assert!(with_job(&format!("id = \"zaehlerwechsel\"\n{JOB}")).is_ok());
    let errors = with_job(&format!("id = \"zaehlertausch\"\n{JOB}")).unwrap_err();
    assert_eq!(codes(&errors), ["job-id-mismatch"]);
    assert_eq!(errors[0].line, 1);

    let errors = compile(&files(&[
        ("catalog.toml", CATALOG),
        ("jobs/Zähler.toml", JOB),
    ]))
    .unwrap_err();
    assert_eq!(codes(&errors), ["invalid-id"]);
}

#[test]
fn files_have_their_places() {
    let errors = compile(&files(&[
        ("catalog.toml", HEADER),
        ("extra.toml", ""),
        ("jobs/nested/j.toml", ""),
        ("jobs/notes.txt", "x"),
        ("tests/data.json", "{}"),
        ("lib/x.toml", ""),
    ]))
    .unwrap_err();
    // Only TOML is catalogue content: notes and data beside it are left alone.
    assert_eq!(codes(&errors), ["unexpected-file"; 3]);
    let named: Vec<&str> = errors.iter().map(|e| e.file.as_str()).collect();
    assert_eq!(named, ["extra.toml", "jobs/nested/j.toml", "lib/x.toml"]);

    let ignored = compile(&files(&[
        ("catalog.toml", HEADER),
        ("parties.json", "not even json"),
        ("docs/README.md", "# notes"),
        ("jobs/.DS_Store", "\u{0}"),
    ]));
    assert!(ignored.is_ok());

    let twice = compile(&files(&[
        ("catalog.toml", HEADER),
        ("catalog.toml", HEADER),
    ]));
    assert_eq!(codes(&twice.unwrap_err()), ["unexpected-file"]);
}

#[test]
fn a_catalogue_needs_its_header() {
    let errors = compile(&[]).unwrap_err();
    assert_eq!(codes(&errors), ["missing-key"]);
    assert_eq!(errors[0].file, "catalog.toml");
    assert!(errors[0].sentence.contains("catalogue"));

    let errors = compile(&files(&[("catalog.toml", "[catalogue\nname = 1")])).unwrap_err();
    assert_eq!(codes(&errors), ["toml-syntax"]);
}

#[test]
fn a_catalogue_without_job_types_compiles_and_a_job_type_without_steps_does_not() {
    let catalog = compile(&files(&[("catalog.toml", HEADER)])).unwrap();
    assert!(catalog.jobs().is_empty());
    assert_eq!(golden::run(&catalog).unwrap(), 0);

    let no_steps = HEAD;
    assert_eq!(codes(&errors_of(no_steps)), ["empty"]);
    let no_captures = format!("{no_steps}[[step]]\nid = \"s\"\nlabel = \"S\"\n");
    assert_eq!(codes(&errors_of(&no_captures)), ["empty"]);
    let no_prices =
        job_with("id = \"c\"\nkind = \"scan\"\nlabel = \"C\"").replace("[\"done\"]", "[]");
    assert_eq!(codes(&errors_of(&no_prices)), ["empty"]);
    let one_option = job_with(
        "id = \"c\"\nkind = \"choice\"\nlabel = \"C\"\noptions = [{ id = \"a\", label = \"A\" }]",
    );
    assert_eq!(codes(&errors_of(&one_option)), ["empty"]);
    let no_options = job_with("id = \"c\"\nkind = \"choice\"\nlabel = \"C\"");
    assert_eq!(codes(&errors_of(&no_options)), ["empty"]);
}

#[test]
fn vocabulary_outside_the_release_is_refused() {
    for (capture, code) in [
        (
            "id = \"c\"\nkind = \"video\"\nlabel = \"C\"",
            "unknown-capture-kind",
        ),
        (
            "id = \"c\"\nkind = \"photo\"\nlabel = \"C\"\nchecks = [\"bright\"]",
            "unknown-check",
        ),
        (
            "id = \"c\"\nkind = \"scan\"\nlabel = \"C\"\nexpect = \"device.model\"",
            "unknown-fact",
        ),
        ("id = \"C\"\nkind = \"scan\"\nlabel = \"C\"", "invalid-id"),
        (
            "id = \"c\"\nkind = \"signature\"\nlabel = \"C\"\nunless = \"Nobody\"",
            "invalid-id",
        ),
        (
            "id = \"c\"\nkind = \"reading\"\nlabel = \"C\"",
            "missing-key",
        ),
        (
            "id = \"c\"\nkind = \"reading\"\nlabel = \"C\"\nper = \"phase\"",
            "unknown-per",
        ),
    ] {
        assert_eq!(codes(&errors_of(&job_with(capture))), [code], "{capture}");
    }
    let job = job_with("id = \"c\"\nkind = \"scan\"\nlabel = \"C\"");
    assert_eq!(
        codes(&errors_of(&job.replace("werk-2", "werk-3"))),
        ["unknown-retention"]
    );
}

#[test]
fn requirements_refer_to_declared_kinds_subjects_and_scopes() {
    let wrong_side = JOB.replace("[[requires.person]]", "[[requires.firm]]");
    let errors = with_job(&wrong_side).unwrap_err();
    assert_eq!(codes(&errors), ["wrong-subject"]);
    assert_eq!(
        errors[0].sentence,
        "\u{201A}elektrofachkraft\u{2018} ist ein Nachweis für Personen und kann nicht von der \
         Firma verlangt werden."
    );
    let other_side = JOB.replacen("[[requires.firm]]", "[[requires.person]]", 1);
    let errors = with_job(&other_side).unwrap_err();
    assert_eq!(codes(&errors), ["wrong-subject"]);
    assert_eq!(
        errors[0].sentence,
        "\u{201A}handwerksrolle\u{2018} ist ein Nachweis für Firmen und kann nicht von der \
         Person verlangt werden."
    );
    let scope = JOB.replace(
        "scope    = \"elektrotechniker\"",
        "scope    = \"dachdecker\"",
    );
    let errors = with_job(&scope).unwrap_err();
    assert_eq!(codes(&errors), ["unknown-scope"]);
    assert!(errors[0].sentence.contains("dachdecker"));

    let subject = CATALOG.replace("subject = \"person\"", "subject = \"company\"");
    let errors = compile(&files(&[("catalog.toml", &subject), (JOB_PATH, JOB)])).unwrap_err();
    // The kind's own mistake is reported once, not again for the job type that uses it.
    assert_eq!(codes(&errors), ["wrong-subject"]);
    assert_eq!(errors[0].file, "catalog.toml");
}

#[test]
fn each_limit_is_named() {
    let big = format!("{HEADER}# {}\n", "x".repeat(256 * 1024));
    let errors = compile(&files(&[("catalog.toml", &big)])).unwrap_err();
    assert_eq!(codes(&errors), ["limit-file-size"]);

    let many: Vec<(String, &str)> = (0..201).map(|i| (format!("notes/{i}.txt"), "")).collect();
    let many: Vec<(&str, &str)> = many.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    assert_eq!(codes(&compile(&files(&many)).unwrap_err()), ["limit-files"]);

    let step = |i: usize| format!("[[step]]\nid = \"s{i}\"\nlabel = \"S\"\n{}", capture(i));
    let head = HEAD;

    let steps = |n: usize| format!("{head}{}", (0..n).map(step).collect::<String>());
    assert!(
        compile(&files(&[
            ("catalog.toml", HEADER),
            ("jobs/j.toml", &steps(50))
        ]))
        .is_ok()
    );
    assert_eq!(codes(&errors_of(&steps(51))), ["limit-steps"]);

    let captures = |n: usize| {
        format!(
            "{head}[[step]]\nid = \"s\"\nlabel = \"S\"\n{}",
            (0..n).map(capture).collect::<String>()
        )
    };
    assert!(
        compile(&files(&[
            ("catalog.toml", HEADER),
            ("jobs/j.toml", &captures(20))
        ]))
        .is_ok()
    );
    assert_eq!(codes(&errors_of(&captures(21))), ["limit-captures"]);

    let options = |n: usize| {
        let list = (0..n)
            .map(|i| format!("{{ id = \"o{i}\", label = \"O\" }}"))
            .collect::<Vec<_>>()
            .join(", ");
        job_with(&format!(
            "id = \"c\"\nkind = \"choice\"\nlabel = \"C\"\noptions = [{list}]"
        ))
    };
    assert!(
        compile(&files(&[
            ("catalog.toml", HEADER),
            ("jobs/j.toml", &options(20))
        ]))
        .is_ok()
    );
    assert_eq!(codes(&errors_of(&options(21))), ["limit-options"]);

    let label = |n: usize| {
        job_with(&format!(
            "id = \"c\"\nkind = \"scan\"\nlabel = \"{}\"",
            "ä".repeat(n)
        ))
    };
    assert!(
        compile(&files(&[
            ("catalog.toml", HEADER),
            ("jobs/j.toml", &label(200))
        ]))
        .is_ok()
    );
    assert_eq!(codes(&errors_of(&label(201))), ["limit-label"]);
}

#[test]
fn deep_nesting_is_refused_not_followed() {
    let deep = format!("{HEADER}x = {}1{}\n", "[".repeat(5_000), "]".repeat(5_000));
    let errors = compile(&files(&[("catalog.toml", &deep)])).unwrap_err();
    assert_eq!(codes(&errors), ["toml-syntax"]);
}

#[test]
fn the_version_depends_on_the_content_alone() {
    let version = sample().version().clone();
    assert_eq!(version.as_str().len(), "sha256:".len() + 64);
    assert_eq!(version.short().len(), 12);

    let mut reversed = sample_files();
    reversed.reverse();
    assert_eq!(compile(&reversed).unwrap().version(), &version);

    let commented = format!(
        "# a remark\n{}\n\n",
        JOB.replace("# optional; vocabulary: sharp", "")
    );
    assert_eq!(with_job(&commented).unwrap().version(), &version);

    // Golden tests are not part of the version: the rules did not change.
    assert_eq!(with_job(JOB).unwrap().version(), &version);

    for changed in [
        JOB.replace("Zählerwechsel Strom", "Zählerwechsel Strom."),
        JOB.replace("scope    = \"elektrotechniker\"\n", ""),
        JOB.replace("checks = [\"sharp\"]", "checks = []"),
        JOB.replace("attempts  = 2", "attempts  = 3"),
        JOB.replace("  fills   = \"seals\"\n", ""),
        JOB.replace("  fills  = \"old.photo\"\n", ""),
        JOB.replace("\"messgeraet-5\"", "\"werk-2\""),
    ] {
        assert_ne!(with_job(&changed).unwrap().version(), &version, "{changed}");
    }
    let relabelled = CATALOG.replace(
        "Eintrag im Installateurverzeichnis",
        "Eintrag im Verzeichnis",
    );
    let other = compile(&files(&[("catalog.toml", &relabelled), (JOB_PATH, JOB)])).unwrap();
    assert_ne!(other.version(), &version);
    // The threshold decides whether a photo counts, so it is content.
    let stricter = CATALOG.replace("threshold = 100", "threshold = 101");
    let other = compile(&files(&[("catalog.toml", &stricter), (JOB_PATH, JOB)])).unwrap();
    assert_ne!(other.version(), &version);
    // Stating the default changes nothing.
    let (unstated, _) = CATALOG.split_once("[check.sharp]").unwrap();
    let same = compile(&files(&[("catalog.toml", unstated), (JOB_PATH, JOB)])).unwrap();
    assert_eq!(same.version(), &version);
}

#[test]
fn the_sample_states_its_threshold_attempts_and_result_fields() {
    let catalog = sample();
    assert_eq!(catalog.sharp_threshold(), 100);
    let job = catalog.job(&common::job()).unwrap();
    assert_eq!(job.attempts, 2);
    assert_eq!(job.result, "device-change.v1");
    let filled: Vec<(&str, &str)> = job
        .captures()
        .filter_map(|(_, capture)| Some((capture.fills?.as_str(), capture.id.as_str())))
        .collect();
    assert_eq!(
        filled,
        [
            ("old.serial", "old-serial"),
            ("old.readings", "old-reading"),
            ("old.photo", "old-photo"),
            ("new.serial", "new-serial"),
            ("new.readings", "new-reading"),
            ("new.photo", "new-photo"),
            ("seals", "marks"),
        ]
    );
    for field in fieldlink_core::ResultField::DEVICE_CHANGE {
        let Some((step, capture)) = job.filler(field) else {
            continue;
        };
        assert_eq!(capture.kind.name(), field.kind());
        assert!(step.captures.contains(capture));
        assert_eq!(
            fieldlink_core::ResultField::parse(field.as_str()),
            Some(field)
        );
    }
    // A capture says on the wire which field it fills, and nothing when it fills none.
    let (_, capture) = job.filler(fieldlink_core::ResultField::Seals).unwrap();
    let wire = serde_json::to_value(capture).unwrap();
    assert_eq!(wire["fills"], "seals");
    let plain = with_job(&JOB.replace("  fills   = \"seals\"\n", "")).unwrap();
    let job = plain.job(&common::job()).unwrap();
    let marks = job
        .captures()
        .find(|(_, c)| c.id.as_str() == "marks")
        .unwrap()
        .1;
    assert!(serde_json::to_value(marks).unwrap().get("fills").is_none());
}

#[test]
fn attempts_and_threshold_have_defaults_and_ranges() {
    let (unstated, _) = CATALOG.split_once("[check.sharp]").unwrap();
    let job = JOB.replace("attempts  = 2", "");
    let catalog = compile(&files(&[("catalog.toml", unstated), (JOB_PATH, &job)])).unwrap();
    assert_eq!(catalog.sharp_threshold(), 100);
    assert_eq!(catalog.job(&common::job()).unwrap().attempts, 1);

    for (value, ok) in [("0", false), ("1", true), ("9", true), ("10", false)] {
        let result = with_job(&JOB.replace("attempts  = 2", &format!("attempts  = {value}")));
        match result {
            Ok(catalog) => {
                assert!(ok, "{value}");
                let attempts = catalog.job(&common::job()).unwrap().attempts;
                assert_eq!(attempts.to_string(), value);
            }
            Err(errors) => {
                assert!(!ok, "{value}");
                assert_eq!(codes(&errors), ["invalid-value"]);
                assert_eq!((errors[0].line, errors[0].column), (3, 13));
                assert_eq!(
                    errors[0].sentence,
                    "Der Wert von \u{201A}attempts\u{2018} liegt nicht zwischen 1 und 9."
                );
            }
        }
    }
    let errors = with_job(&JOB.replace("attempts  = 2", "attempts  = \"2\"")).unwrap_err();
    assert_eq!(codes(&errors), ["wrong-type"]);

    for (value, ok) in [
        ("0", false),
        ("1", true),
        ("100000", true),
        ("100001", false),
    ] {
        let catalog = CATALOG.replace("threshold = 100", &format!("threshold = {value}"));
        let result = compile(&files(&[("catalog.toml", &catalog), (JOB_PATH, JOB)]));
        match result {
            Ok(catalog) => {
                assert!(ok, "{value}");
                assert_eq!(catalog.sharp_threshold().to_string(), value);
            }
            Err(errors) => {
                assert!(!ok, "{value}");
                assert_eq!(codes(&errors), ["invalid-value"]);
                assert_eq!(errors[0].file, "catalog.toml");
                assert!(errors[0].sentence.contains("100.000"), "{errors:?}");
            }
        }
    }
    for (from, to, code) in [
        ("threshold = 100", "threshold = -1", "wrong-type"),
        ("threshold = 100", "treshold = 100", "unknown-key"),
        ("[check.sharp]", "[check.bright]", "unknown-key"),
        (
            "[check.sharp]\nthreshold = 100",
            "[check]\nsharp = 1",
            "wrong-type",
        ),
    ] {
        let catalog = CATALOG.replace(from, to);
        assert_ne!(catalog, CATALOG, "{from}");
        let errors = compile(&files(&[("catalog.toml", &catalog), (JOB_PATH, JOB)])).unwrap_err();
        assert_eq!(codes(&errors), [code], "{to}");
    }
}

#[test]
fn a_result_names_a_known_shape_and_its_fields_are_filled_once_by_the_right_kind() {
    let errors = with_job(&JOB.replace("\"device-change.v1\"", "\"acceptance.v1\"")).unwrap_err();
    assert_eq!(codes(&errors), ["unknown-result"]);
    assert!(
        errors[0].sentence.contains("acceptance.v1")
            && errors[0].sentence.contains("device-change.v1"),
        "{errors:?}"
    );

    let errors = with_job(&JOB.replace("\"old.serial\"", "\"old.number\"")).unwrap_err();
    assert_eq!(
        codes(&errors),
        ["result-field-missing", "unknown-result-field"]
    );
    assert!(errors[0].sentence.contains("old.serial"));
    assert!(errors[1].sentence.contains("old.number"));

    let errors =
        with_job(&JOB.replace("fills  = \"old.photo\"", "fills  = \"seals\"")).unwrap_err();
    assert_eq!(codes(&errors), ["result-field-kind", "result-field-twice"]);
    assert_eq!(
        errors[0].sentence,
        "Das Ergebnisfeld \u{201A}seals\u{2018} füllt nur eine Erfassung der Art Auswahl (choice)."
    );
    assert!(errors[1].sentence.contains("seals"));

    let errors =
        with_job(&JOB.replace("fills = \"new.serial\"", "fills = \"old.serial\"")).unwrap_err();
    assert_eq!(
        codes(&errors),
        ["result-field-missing", "result-field-twice"]
    );

    // Photos and seals may be left out; serials and readings may not.
    let optional = JOB
        .replace("  fills  = \"old.photo\"\n", "")
        .replace("  fills  = \"new.photo\"\n", "")
        .replace("  fills   = \"seals\"\n", "");
    assert!(with_job(&optional).is_ok());
    let bare = JOB
        .replace("  fills  = \"old.serial\"                    # the field of the result this capture fills\n", "")
        .replace("  fills = \"old.readings\"\n", "")
        .replace("  fills = \"new.serial\"\n", "")
        .replace("  fills = \"new.readings\"\n", "");
    let errors = with_job(&bare).unwrap_err();
    assert_eq!(codes(&errors), ["result-field-missing"; 4]);
    let named: Vec<bool> = ["old.serial", "old.readings", "new.serial", "new.readings"]
        .iter()
        .map(|field| errors.iter().any(|e| e.sentence.contains(field)))
        .collect();
    assert_eq!(named, [true; 4]);
    assert!(errors.iter().all(|e| (e.line, e.column) == (1, 1)));
}

#[test]
fn mistakes_in_the_additions_are_all_reported_in_one_run() {
    let job = JOB
        .replace("\"device-change.v1\"", "\"acceptance.v1\"")
        .replace("attempts  = 2", "attempts  = 12")
        .replace("\"new.readings\"", "\"new.reading\"")
        .replace("fills  = \"new.photo\"", "fills  = \"old.photo\"")
        .replace("fills   = \"seals\"", "fills   = \"new.serial\"");
    let catalog = CATALOG.replace("threshold = 100", "threshold = 0");
    let errors = compile(&files(&[("catalog.toml", &catalog), (JOB_PATH, &job)])).unwrap_err();
    let mut found = codes(&errors);
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "invalid-value",
            "invalid-value",
            "result-field-kind",
            "result-field-missing",
            "result-field-twice",
            "result-field-twice",
            "unknown-result",
            "unknown-result-field",
        ]
    );
}

#[test]
fn golden_tests_are_checked_when_compiled() {
    let test = |body: &str| {
        compile(&files(&[
            ("catalog.toml", CATALOG),
            (JOB_PATH, JOB),
            ("tests/a.toml", body),
        ]))
    };
    let ok = "[test.a]\njob = \"zaehlerwechsel\"\nask = \"eligible\"\non = 2027-01-12\nfirm = []\nexpect = { eligible = false, because = [] }\n";
    assert_eq!(test(ok).unwrap().golden().len(), 1);

    let errors = test(&ok.replace("zaehlerwechsel", "gaszaehler")).unwrap_err();
    assert_eq!(codes(&errors), ["unknown-job"]);
    assert_eq!(errors[0].file, "tests/a.toml");

    for broken in [
        ok.replace("ask = \"eligible\"", "ask = \"allowed\""),
        ok.replace("on = 2027-01-12\n", ""),
        ok.replace("firm = []\n", ""),
        ok.replace("eligible = false", "complete = false"),
        ok.replace(
            "firm = []",
            "firm = []\nfacts = { registers = [{ code = \"1.8.1\", unit = \"kWh\" }] }",
        ),
        ok.replace("ask = \"eligible\"", "ask = \"complete\""),
    ] {
        let errors = test(&broken).unwrap_err();
        assert!(
            codes(&errors).iter().all(|c| *c == "invalid-test"),
            "{broken}: {errors:?}"
        );
    }

    let timed = test(&ok.replace("on = 2027-01-12", "on = 2027-01-12T10:00:00")).unwrap_err();
    assert_eq!(codes(&timed), ["wrong-type"]);
    assert!(timed[0].sentence.contains("JJJJ-MM-TT"));

    let errors = compile(&files(&[
        ("catalog.toml", CATALOG),
        (JOB_PATH, JOB),
        ("tests/a.toml", ok),
        ("tests/b.toml", ok),
    ]))
    .unwrap_err();
    assert_eq!(codes(&errors), ["duplicate-id"]);
    assert_eq!(errors[0].file, "tests/b.toml");
}

#[test]
fn an_error_shows_the_offending_id_and_nothing_else_of_the_file() {
    let secret = "GEHEIM-4711";
    let job = format!(
        "# {secret}\n{}",
        JOB.replace("\"old-serial\"", "\"Old Serial\"")
    );
    let errors = with_job(&job).unwrap_err();
    assert_eq!(codes(&errors), ["invalid-id"]);
    assert!(errors[0].sentence.contains("Old Serial"));
    assert!(!errors[0].sentence.contains(secret));

    let long = JOB.replace("\"old-serial\"", &format!("\"{}\"", "X".repeat(5_000)));
    let errors = with_job(&long).unwrap_err();
    assert!(errors[0].sentence.chars().count() < 300);
}

#[test]
fn a_job_type_may_state_the_registers_of_a_job_that_names_none() {
    let catalog = sample();
    let job = catalog.job(&common::job()).unwrap();
    let stated: Vec<(&str, &str)> = job
        .registers
        .iter()
        .map(|r| (r.code.as_str(), r.unit.as_str()))
        .collect();
    assert_eq!(stated, [("1.8.0", "kWh")]);
    // They are rules: another register is another version.
    let other = with_job(&JOB.replace("\"1.8.0\"", "\"2.8.0\"")).unwrap();
    assert_ne!(other.version(), catalog.version());
    let bare = common::sample_without_default_registers();
    assert!(bare.job(&common::job()).unwrap().registers.is_empty());
    assert_ne!(bare.version(), catalog.version());

    let wrong = format!(
        "{JOB}\n[[register]]\ncode = \"1.8.0\"\nunit = \"kWh\"\n\n[[register]]\ncode = \"Tarif 1\"\n\
         unit = \"MWh\"\ncolour = \"red\"\n\n[[register]]\ncode = \"2.8.0\"\n"
    );
    let errors = with_job(&wrong).unwrap_err();
    let found: Vec<(&str, &str)> = errors
        .iter()
        .map(|e| (e.code.as_str(), e.sentence.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("duplicate-id", "‚1.8.0‘ kommt mehrfach vor."),
            (
                "invalid-register",
                "‚Tarif 1‘ passt nicht zu einem Zählwerk: eine Kennzahl aus 1 bis 20 Ziffern und \
                 den Zeichen . : * und -, mit der Einheit kWh oder m3."
            ),
            (
                "invalid-register",
                "‚MWh‘ passt nicht zu einem Zählwerk: eine Kennzahl aus 1 bis 20 Ziffern und den \
                 Zeichen . : * und -, mit der Einheit kWh oder m3."
            ),
            (
                "unknown-key",
                "Der Schlüssel ‚colour‘ ist nicht vorgesehen."
            ),
            ("missing-key", "Der Schlüssel ‚unit‘ fehlt."),
        ]
    );
    let many = format!(
        "{JOB}{}",
        "\n[[register]]\ncode = \"1\"\nunit = \"kWh\"\n".repeat(16)
    );
    let errors = with_job(&many).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code.as_str(), "limit-registers");
}

/// The job type of `job_with` under another `[appointment]`.
fn with_appointment(table: &str) -> String {
    job_with("id = \"x\"\nlabel = \"X\"\nkind = \"scan\"").replace(
        "appointment = { policy = \"agreed\" }\n",
        &format!("appointment = {table}\n"),
    )
}

#[test]
fn every_job_type_states_its_appointment_policy() {
    let job = job_with("id = \"x\"\nlabel = \"X\"\nkind = \"scan\"");
    let catalog = compile(&files(&[("catalog.toml", HEADER), ("jobs/j.toml", &job)])).unwrap();
    let policy = &catalog.jobs()[&fieldlink_core::Id::parse("j").unwrap()].appointment;
    assert_eq!(
        policy.policy,
        fieldlink_core::appointment::Policy::Agreed { window: false }
    );

    let missing = errors_of(&job.replace("appointment = { policy = \"agreed\" }\n", ""));
    assert_eq!(missing[0].code.as_str(), "missing-key");
    assert!(missing[0].sentence.contains("appointment"));
}

#[test]
fn a_notice_runs_two_weeks_ahead_at_least() {
    use fieldlink_core::appointment::Policy;
    let ok = with_appointment("{ policy = \"notice\" }");
    let catalog = compile(&files(&[("catalog.toml", HEADER), ("jobs/j.toml", &ok)])).unwrap();
    assert_eq!(
        catalog.jobs()[&fieldlink_core::Id::parse("j").unwrap()]
            .appointment
            .policy,
        Policy::Notice { lead_days: 14 }
    );

    let short = errors_of(&with_appointment("{ policy = \"notice\", lead_days = 10 }"));
    assert_eq!(short[0].code.as_str(), "invalid-value");
    assert!(
        short[0].sentence.contains("MsbG § 38"),
        "{}",
        short[0].sentence
    );
}

#[test]
fn a_policy_takes_only_its_own_keys_and_known_words() {
    let window = errors_of(&with_appointment("{ policy = \"notice\", window = true }"));
    assert_eq!(window[0].code.as_str(), "unknown-key");
    let lead = errors_of(&with_appointment("{ policy = \"agreed\", lead_days = 14 }"));
    assert_eq!(lead[0].code.as_str(), "unknown-key");
    let unknown = errors_of(&with_appointment("{ policy = \"sometimes\" }"));
    assert!(
        unknown[0]
            .sentence
            .contains("none, agreed, notice oder client")
    );
    let rule = errors_of(&with_appointment("{ policy = \"agreed\", rule = \"TKG\" }"));
    assert_eq!(rule[0].code.as_str(), "invalid-rule-id");
}

#[test]
fn the_policy_is_part_of_the_catalogue_version() {
    let version = |table: &str| {
        let job = with_appointment(table);
        compile(&files(&[("catalog.toml", HEADER), ("jobs/j.toml", &job)]))
            .unwrap()
            .version()
            .as_str()
            .to_owned()
    };
    assert_ne!(
        version("{ policy = \"agreed\" }"),
        version("{ policy = \"agreed\", window = true }")
    );
    assert_ne!(
        version("{ policy = \"notice\" }"),
        version("{ policy = \"notice\", lead_days = 21 }")
    );
}
