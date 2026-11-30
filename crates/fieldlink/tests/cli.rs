//! The `fieldlink` command end to end: output, exit statuses, and what it refuses to read.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use fieldlink_core::{
    Date, Evidence, Id, JobFacts, Parties, SourceFile, compile, complete, eligible,
};

fn fieldlink() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fieldlink"))
}

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/example-msb")
}

fn run(args: &[&str]) -> (i32, String, String) {
    output(fieldlink().args(args).output().unwrap())
}

fn output(out: Output) -> (i32, String, String) {
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn path(dir: &Path, file: &str) -> String {
    dir.join(file).to_str().unwrap().to_owned()
}

/// A copy of the sample catalogue that a test may change.
fn copy_sample() -> tempdir::Dir {
    let dir = tempdir::Dir::new();
    for sub in ["", "jobs", "tests"] {
        let to = dir.path().join(sub);
        std::fs::create_dir_all(&to).unwrap();
        for e in std::fs::read_dir(sample().join(sub)).unwrap().flatten() {
            if e.path().is_file() {
                std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
            }
        }
    }
    dir
}

fn replace_in(file: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains(from), "{from} not in {}", file.display());
    std::fs::write(file, text.replace(from, to)).unwrap();
}

mod tempdir {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "fieldlink-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// The sample catalogue compiled by the library, for comparing answers.
fn library_catalog() -> fieldlink_core::Catalog {
    let read = |file: &str| SourceFile {
        path: file.to_owned(),
        text: std::fs::read_to_string(sample().join(file)).unwrap(),
    };
    compile(&[read("catalog.toml"), read("jobs/zaehlerwechsel.toml")]).unwrap()
}

fn eligible_args<'a>(dir: &'a str, parties: &'a str, on: &'a str) -> Vec<&'a str> {
    vec![
        "eligible",
        dir,
        "--job",
        "zaehlerwechsel",
        "--parties",
        parties,
        "--on",
        on,
    ]
}

fn complete_args<'a>(dir: &'a str, facts: &'a str, evidence: &'a str) -> Vec<&'a str> {
    vec![
        "complete",
        dir,
        "--job",
        "zaehlerwechsel",
        "--facts",
        facts,
        "--evidence",
        evidence,
    ]
}

#[test]
fn check_passes_on_the_sample_and_names_version_and_counts() {
    let dir = sample();
    let (code, stdout, stderr) = run(&["catalog", "check", dir.to_str().unwrap()]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let rest = stdout
        .strip_prefix("Katalog \u{201A}Beispielkatalog Messstellenbetrieb\u{2018} ")
        .unwrap();
    let (version, counts) = rest.split_once(": ").unwrap();
    assert_eq!(version, library_catalog().version().short());
    assert_eq!(version.len(), 12);
    assert_eq!(counts, "1 Auftragstyp, 23 Tests bestanden.\n");
}

#[test]
fn a_changed_expectation_fails_naming_test_expected_and_actual() {
    let dir = copy_sample();
    replace_in(
        &dir.path().join("tests/eligibility.toml"),
        "\"firm/installateurverzeichnis: nachweis-expired\"]",
        "\"firm/installateurverzeichnis: nachweis-missing\"]",
    );
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "Test \u{201A}expired-register-entry\u{2018} weicht ab.\n\
         erwartet: nein\n  firm/installateurverzeichnis: nachweis-missing\n\
         tatsächlich: nein\n  firm/installateurverzeichnis: nachweis-expired\n"
    );
}

#[test]
fn a_visit_expected_complete_shows_the_actual_reason() {
    let dir = copy_sample();
    replace_in(
        &dir.path().join("tests/completeness.toml"),
        "expect = { complete = false, because = [\"old-meter/old-serial: mismatch\"] }",
        "expect = { complete = true }",
    );
    let (code, _, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        stderr.contains("Test \u{201A}wrong-meter\u{2018}"),
        "{stderr}"
    );
    assert!(stderr.contains("erwartet: fertig\n"), "{stderr}");
    assert!(
        stderr.contains("tatsächlich: nicht fertig\n  old-meter/old-serial: mismatch\n"),
        "{stderr}"
    );
}

#[test]
fn a_golden_test_that_expects_a_refusal_shows_it_when_it_differs() {
    let dir = copy_sample();
    replace_in(
        &dir.path().join("tests/completeness.toml"),
        "expect = { refused = \"inconsistent-facts\" }",
        "expect = { refused = \"unknown-job\" }",
    );
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "Test \u{201A}job-without-registers\u{2018} weicht ab.\n\
         erwartet: abgelehnt [unknown-job]\n\
         tatsächlich: abgelehnt\n  Der Auftrag nennt kein Zählwerk, der Auftragstyp verlangt \
         aber einen Zählerstand je Zählwerk. [inconsistent-facts]\n"
    );
}

#[test]
fn every_failing_golden_test_is_printed_in_one_run() {
    let dir = copy_sample();
    replace_in(
        &dir.path().join("tests/eligibility.toml"),
        "\"firm/installateurverzeichnis: nachweis-expired\"]",
        "\"firm/installateurverzeichnis: nachweis-missing\"]",
    );
    let completeness = dir.path().join("tests/completeness.toml");
    replace_in(
        &completeness,
        "expect = { complete = false, because = [\"old-meter/old-serial: mismatch\"] }",
        "expect = { complete = true }",
    );
    replace_in(
        &completeness,
        "expect = { refused = \"inconsistent-facts\" }",
        "expect = { refused = \"unknown-job\" }",
    );
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "Test \u{201A}expired-register-entry\u{2018} weicht ab.\n\
         erwartet: nein\n  firm/installateurverzeichnis: nachweis-missing\n\
         tatsächlich: nein\n  firm/installateurverzeichnis: nachweis-expired\n\
         Test \u{201A}job-without-registers\u{2018} weicht ab.\n\
         erwartet: abgelehnt [unknown-job]\n\
         tatsächlich: abgelehnt\n  Der Auftrag nennt kein Zählwerk, der Auftragstyp verlangt \
         aber einen Zählerstand je Zählwerk. [inconsistent-facts]\n\
         Test \u{201A}scanned-label-other-meter\u{2018} weicht ab.\n\
         erwartet: fertig\n\
         tatsächlich: nicht fertig\n  old-meter/old-serial: mismatch\n\
         Test \u{201A}wrong-meter\u{2018} weicht ab.\n\
         erwartet: fertig\n\
         tatsächlich: nicht fertig\n  old-meter/old-serial: mismatch\n"
    );
}

#[test]
fn every_mistake_of_a_file_is_printed_in_one_run() {
    let dir = copy_sample();
    let job = dir.path().join("jobs/zaehlerwechsel.toml");
    replace_in(
        &job,
        "scope    = \"elektrotechniker\"",
        "scpoe    = \"elektrotechniker\"",
    );
    replace_in(&job, "retention = \"messgeraet-5\"", "# retention");
    replace_in(
        &job,
        "prices    = [\"done\", \"wasted-trip\"]",
        "prices    = \"done\"",
    );
    replace_in(&job, "\"installateurverzeichnis\"", "\"gasregister\"");
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "jobs/zaehlerwechsel.toml:1:1: Der Schlüssel \u{201A}retention\u{2018} fehlt. [missing-key]\n\
         jobs/zaehlerwechsel.toml:4:13: Der Wert von \u{201A}prices\u{2018} muss eine Liste sein. [wrong-type]\n\
         jobs/zaehlerwechsel.toml:13:1: Der Schlüssel \u{201A}scpoe\u{2018} ist nicht vorgesehen. [unknown-key]\n\
         jobs/zaehlerwechsel.toml:16:12: Der Nachweis \u{201A}gasregister\u{2018} ist im Katalog nicht erklärt. [unknown-nachweis]\n"
    );
}

#[test]
fn compile_errors_print_place_sentence_and_code_only() {
    let dir = copy_sample();
    let job = dir.path().join("jobs/zaehlerwechsel.toml");
    replace_in(&job, "result    =", "pirce = \"GEHEIM-4711\"\nresult    =");
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "jobs/zaehlerwechsel.toml:2:1: Der Schlüssel \u{201A}pirce\u{2018} ist nicht vorgesehen. [unknown-key]\n"
    );
}

#[cfg(unix)]
#[test]
fn a_link_leading_out_of_the_directory_is_refused_unread() {
    let outside = tempdir::Dir::new();
    let secret = outside.path().join("secret.toml");
    std::fs::write(&secret, "GEHEIM-4711 = true\n").unwrap();
    let dir = copy_sample();
    std::os::unix::fs::symlink(&secret, dir.path().join("jobs/extra.toml")).unwrap();
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(
        stderr.starts_with("jobs/extra.toml: Die Verknüpfung"),
        "{stderr}"
    );
    assert!(stderr.ends_with("[unreadable]\n"), "{stderr}");
    assert!(!stderr.contains("GEHEIM"), "{stderr}");
    assert!(!stderr.contains("secret"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_directory_is_read() {
    let dir = copy_sample();
    std::fs::rename(
        dir.path().join("jobs/zaehlerwechsel.toml"),
        dir.path().join("job.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        dir.path().join("job.txt"),
        dir.path().join("jobs/zaehlerwechsel.toml"),
    )
    .unwrap();
    let (code, _, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stderr.as_str()), (0, ""));
}

#[test]
fn an_oversized_file_is_refused() {
    let dir = copy_sample();
    let mut text = std::fs::read_to_string(dir.path().join("catalog.toml")).unwrap();
    text.push_str("# ");
    text.push_str(&"x".repeat(256 * 1024));
    std::fs::write(dir.path().join("catalog.toml"), text).unwrap();
    let (code, stdout, stderr) = run(&["catalog", "check", dir.path().to_str().unwrap()]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "catalog.toml:1:1: Die Datei ist größer als 256 KiB. [limit-file-size]\n"
    );
}

#[test]
fn a_path_that_is_no_catalogue_is_refused() {
    let dir = sample();
    let file = path(&dir, "catalog.toml");
    for not_a_dir in [file.as_str(), "/nonexistent/fieldlink"] {
        let (code, stdout, stderr) = run(&["catalog", "check", not_a_dir]);
        assert_eq!((code, stdout.as_str()), (2, ""));
        assert!(
            stderr.ends_with("Das ist kein lesbares Verzeichnis. [unreadable]\n"),
            "{stderr}"
        );
    }
    let empty = tempdir::Dir::new();
    let (code, _, stderr) = run(&["catalog", "check", empty.path().to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(stderr.starts_with("catalog.toml:1:1: "), "{stderr}");
    assert!(stderr.ends_with("[missing-key]\n"), "{stderr}");
}

#[test]
fn show_prints_requirements_and_steps_from_the_catalogue_s_labels() {
    let dir = sample();
    let (code, stdout, _) = run(&["catalog", "show", dir.to_str().unwrap(), "zaehlerwechsel"]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "Zählerwechsel Strom\n\
         Die Firma braucht:\n\
         \x20 - Eintrag in der Handwerksrolle · elektrotechniker\n\
         \x20 - Eintrag im Installateurverzeichnis\n\
         Der Monteur braucht:\n\
         \x20 - Elektrofachkraft (Erklärung des Arbeitgebers) · niederspannung\n\
         1. Alten Zähler ablesen\n\
         \x20  - Zählernummer scannen\n\
         \x20  - Zählerstand\n\
         \x20  - Foto des alten Zählers\n\
         2. Neuen Zähler einbauen\n\
         \x20  - Zählernummer scannen\n\
         \x20  - Zählerstand\n\
         \x20  - Foto des neuen Zählers\n\
         \x20  - Eichmarken und Plomben\n"
    );
    let (code, stdout, stderr) = run(&["catalog", "show", dir.to_str().unwrap(), "gaszaehler"]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.ends_with("[unknown-job]\n"), "{stderr}");
}

#[test]
fn eligible_says_yes_with_0_in_2027_and_no_with_1_and_the_expiry_in_2028() {
    let dir = sample();
    let (dir_arg, parties) = (dir.to_str().unwrap(), path(&dir, "parties.json"));
    let mut args = eligible_args(dir_arg, &parties, "2027-01-12");
    args.push("--person");
    assert_eq!(run(&args), (0, "Ja.\n".to_owned(), String::new()));

    let mut args = eligible_args(dir_arg, &parties, "2028-01-12");
    args.push("--person");
    assert_eq!(
        run(&args),
        (
            1,
            "Nein:\nDer Nachweis \u{201A}Eintrag im Installateurverzeichnis\u{2018} ist am 31.12.2027 abgelaufen.\n"
                .to_owned(),
            String::new()
        )
    );
}

#[test]
fn eligible_names_the_earliest_day_and_ignores_the_person_unless_asked() {
    let dir = copy_sample();
    let parties = dir.path().join("parties.json");
    replace_in(
        &parties,
        "\"valid_from\": \"2025-06-01\"",
        "\"valid_from\": \"2027-03-01\"",
    );
    let (dir_arg, parties) = (dir.path().to_str().unwrap(), parties.to_str().unwrap());
    let args = eligible_args(dir_arg, parties, "2027-01-12");
    assert_eq!(run(&args).1, "Ja.\n");
    let mut with_person = args.clone();
    with_person.push("--person");
    assert_eq!(
        run(&with_person).1,
        "Nein:\nDer Nachweis \u{201A}Elektrofachkraft (Erklärung des Arbeitgebers)\u{2018} gilt erst ab 01.03.2027.\n\
         Frühestens ab 01.03.2027.\n"
    );
}

#[test]
fn complete_says_fertig_with_0_and_lists_what_is_missing_with_1() {
    let dir = copy_sample();
    let dir_arg = dir.path().to_str().unwrap();
    let (facts, evidence) = (
        path(dir.path(), "facts.json"),
        path(dir.path(), "evidence.json"),
    );
    let args = complete_args(dir_arg, &facts, &evidence);
    assert_eq!(run(&args), (0, "Fertig.\n".to_owned(), String::new()));

    replace_in(
        Path::new(&evidence),
        "\"findings\": { \"sharp\": true }, \"kept\": null } },\n    \"new-serial\"",
        "\"findings\": { \"sharp\": false }, \"kept\": \"Zählerraum zu dunkel\" } },\n    \"new-serial\"",
    );
    assert_eq!(
        run(&args).1,
        "Fertig.\nAlten Zähler ablesen: \u{201A}Foto des alten Zählers\u{2018} wurde trotz Prüfhinweis verwendet (Zählerraum zu dunkel).\n"
    );

    replace_in(Path::new(&evidence), "\"1.8.1\": \"0\", ", "");
    replace_in(
        Path::new(&evidence),
        "\"choice\": \"intact\"",
        "\"choice\": \"lost\"",
    );
    assert_eq!(
        run(&args),
        (
            1,
            // The mark of the kept photo follows the unmet items.
            "Noch nicht fertig:\n\
             Neuen Zähler einbauen: \u{201A}Zählerstand\u{2018} fehlt für Zählwerk 1.8.1.\n\
             Neuen Zähler einbauen: Die Auswahl bei \u{201A}Eichmarken und Plomben\u{2018} ist nicht vorgesehen.\n\
             Alten Zähler ablesen: \u{201A}Foto des alten Zählers\u{2018} wurde trotz Prüfhinweis verwendet (Zählerraum zu dunkel).\n"
                .to_owned(),
            String::new()
        )
    );
}

#[test]
fn json_output_is_the_library_s_serialisation() {
    let dir = sample();
    let dir_arg = dir.to_str().unwrap();
    let catalog = library_catalog();
    let job = Id::parse("zaehlerwechsel").unwrap();
    let read = |file: &str| std::fs::read_to_string(sample().join(file)).unwrap();

    let parties_file = path(&dir, "parties.json");
    let parties = Parties::from_json(&read("parties.json")).unwrap();
    for (on, person) in [
        ("2027-01-12", true),
        ("2028-01-12", true),
        ("2028-01-12", false),
    ] {
        let mut args = eligible_args(dir_arg, &parties_file, on);
        args.push("--json");
        if person {
            args.push("--person");
        }
        let answer = eligible(
            &catalog,
            &job,
            &parties.firm,
            parties.person_if(person).unwrap(),
            Date::parse(on).unwrap(),
        )
        .unwrap();
        let expected = format!("{}\n", serde_json::to_string(&answer).unwrap());
        assert_eq!(
            run(&args),
            (i32::from(!answer.eligible), expected, String::new())
        );
    }

    let (facts_file, evidence_file) = (path(&dir, "facts.json"), path(&dir, "evidence.json"));
    let mut args = complete_args(dir_arg, &facts_file, &evidence_file);
    args.push("--json");
    let answer = complete(
        &catalog,
        &job,
        &JobFacts::from_json(&read("facts.json")).unwrap(),
        &Evidence::from_json(&read("evidence.json")).unwrap(),
    )
    .unwrap();
    let expected = format!("{}\n", serde_json::to_string(&answer).unwrap());
    assert_eq!(run(&args), (0, expected, String::new()));
}

#[test]
fn no_answer_exits_2_with_a_sentence_or_the_refusal_as_json() {
    let dir = sample();
    let (dir_arg, parties) = (dir.to_str().unwrap(), path(&dir, "parties.json"));
    let (code, stdout, stderr) = run(&eligible_args(dir_arg, &parties, "2027-02-30"));
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert_eq!(
        stderr,
        "Das Datum ist kein Kalendertag in der Form JJJJ-MM-TT. [invalid-input]\n"
    );

    let facts = path(&dir, "facts.json");
    let mut args = complete_args(dir_arg, &facts, &parties);
    args.push("--json");
    assert_eq!(
        run(&args),
        (
            2,
            "{\"refused\":{\"code\":\"invalid-input\",\"sentence\":\"Die Erfassungen des Besuchs sind nicht lesbar.\"}}\n"
                .to_owned(),
            String::new()
        )
    );
}

#[test]
fn what_cannot_be_read_is_refused_as_unreadable_in_text_and_in_json() {
    let dir = sample();
    let dir_arg = dir.to_str().unwrap();
    let mut args = eligible_args(dir_arg, "/nonexistent/parties.json", "2027-01-12");
    assert_eq!(
        run(&args),
        (
            2,
            String::new(),
            "/nonexistent/parties.json: Die Datei ist nicht lesbar. [unreadable]\n".to_owned()
        )
    );
    args.push("--json");
    assert_eq!(
        run(&args),
        (
            2,
            "{\"refused\":{\"code\":\"unreadable\",\"sentence\":\"/nonexistent/parties.json: Die Datei ist nicht lesbar.\"}}\n"
                .to_owned(),
            String::new()
        )
    );

    let parties = path(&dir, "parties.json");
    let mut args = eligible_args("/nonexistent/fieldlink", &parties, "2027-01-12");
    args.push("--json");
    assert_eq!(
        run(&args),
        (
            2,
            "{\"refused\":{\"code\":\"unreadable\",\"sentence\":\"/nonexistent/fieldlink: Das ist kein lesbares Verzeichnis.\"}}\n"
                .to_owned(),
            String::new()
        )
    );
}

#[test]
fn a_catalogue_with_errors_gives_a_question_no_answer() {
    let dir = copy_sample();
    replace_in(
        &dir.path().join("jobs/zaehlerwechsel.toml"),
        "result    =",
        "pirce = 1\nresult    =",
    );
    let dir_arg = dir.path().to_str().unwrap();
    let parties = path(dir.path(), "parties.json");
    let mut args = eligible_args(dir_arg, &parties, "2027-01-12");
    args.push("--json");
    assert_eq!(
        run(&args),
        (
            2,
            "{\"errors\":[{\"file\":\"jobs/zaehlerwechsel.toml\",\"line\":2,\"column\":1,\"code\":\"unknown-key\",\"sentence\":\"Der Schlüssel \u{201A}pirce\u{2018} ist nicht vorgesehen.\"}]}\n"
                .to_owned(),
            String::new()
        )
    );
}

#[test]
fn the_help_of_every_command_states_its_exit_statuses() {
    for (args, lines) in [
        (
            vec!["--help"],
            [
                "  0  yes, or the command succeeded",
                "  1  no, or",
                "  2  no answer",
            ],
        ),
        (
            vec!["catalog", "--help"],
            [
                "  0  yes, or the command succeeded",
                "  1  no, or",
                "  2  no answer",
            ],
        ),
        (
            vec!["catalog", "check", "--help"],
            [
                "  0  the catalogue compiles and every golden test passes",
                "  1  the catalogue has errors, or a golden test fails",
                "  2  the directory could not be read",
            ],
        ),
        (
            vec!["catalog", "show", "--help"],
            [
                "  0  the job type was printed",
                "  1  the catalogue has errors",
                "  2  the job type does not exist",
            ],
        ),
        (
            vec!["eligible", "--help"],
            [
                "  0  yes",
                "  1  no; the reasons are printed",
                "  2  no answer",
            ],
        ),
        (
            vec!["complete", "--help"],
            [
                "  0  complete",
                "  1  not complete; the unmet items are printed",
                "  2  no answer",
            ],
        ),
        (
            vec!["job", "--help"],
            [
                "  0  yes, or the command succeeded",
                "  1  no, or",
                "  2  no answer",
            ],
        ),
        (
            vec!["job", "import", "--help"],
            [
                "  0  every row is ready, or was imported",
                "  1  a row needs attention, or the service refused the list",
                "  2  the file or the service could not be read",
            ],
        ),
        (
            vec!["job", "why", "--help"],
            [
                "  0  a firm has the job and may do it on its due day",
                "  1  no firm has it, or the firm may not",
                "  2  no answer",
            ],
        ),
    ] {
        let (code, stdout, stderr) = run(&args);
        assert_eq!((code, stderr.as_str()), (0, ""), "{args:?}");
        let (_, statuses) = stdout
            .split_once("\nExit status:\n")
            .unwrap_or_else(|| panic!("{args:?} does not state its exit statuses:\n{stdout}"));
        let stated: Vec<&str> = statuses.lines().collect();
        assert_eq!(stated.len(), 3, "{args:?}");
        for (stated, expected) in stated.iter().zip(lines) {
            assert!(stated.starts_with(expected), "{args:?}: {stated}");
        }
    }
}

#[test]
fn the_stated_exit_statuses_are_the_ones_the_commands_give() {
    let dir = sample();
    let dir_arg = dir.to_str().unwrap();
    let broken = copy_sample();
    replace_in(
        &broken.path().join("jobs/zaehlerwechsel.toml"),
        "retention = \"messgeraet-5\"",
        "# retention",
    );
    let broken_arg = broken.path().to_str().unwrap();
    let parties = path(&dir, "parties.json");
    for (args, status) in [
        (vec!["catalog", "check", dir_arg], 0),
        (vec!["catalog", "check", broken_arg], 1),
        (vec!["catalog", "check", "/nonexistent/fieldlink"], 2),
        (vec!["catalog", "show", dir_arg, "zaehlerwechsel"], 0),
        (vec!["catalog", "show", broken_arg, "zaehlerwechsel"], 1),
        (vec!["catalog", "show", dir_arg, "heizung"], 2),
        (eligible_args(dir_arg, &parties, "2027-01-12"), 0),
        (eligible_args(dir_arg, &parties, "2028-01-12"), 1),
        (eligible_args(dir_arg, &parties, "2027-02-30"), 2),
        (eligible_args(broken_arg, &parties, "2027-01-12"), 2),
    ] {
        assert_eq!(run(&args).0, status, "{args:?}");
    }
}

#[test]
fn wrong_usage_exits_2() {
    let dir = sample();
    for args in [
        vec![],
        vec!["bogus"],
        vec!["catalog", "check"],
        vec!["eligible", dir.to_str().unwrap(), "--job", "zaehlerwechsel"],
        vec!["catalog", "check", dir.to_str().unwrap(), "--verbose"],
    ] {
        assert_eq!(run(&args).0, 2, "{args:?}");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "the time budget holds for a release build")]
fn checking_the_sample_takes_under_a_second() {
    let dir = sample();
    let start = std::time::Instant::now();
    let (code, _, _) = run(&["catalog", "check", dir.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(start.elapsed() < std::time::Duration::from_secs(1));
}
