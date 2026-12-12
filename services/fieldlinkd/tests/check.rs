//! `fieldlinkd check`: the start's own file checks, run without a database.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check(args: &[&str]) -> (i32, Vec<String>) {
    let out = Command::new(env!("CARGO_BIN_EXE_fieldlinkd"))
        .arg("check")
        .args(args)
        .env_remove("FIELDLINK_CATALOG_DIR")
        .env_remove("FIELDLINK_DATA_DIR")
        .output()
        .unwrap();
    let lines = String::from_utf8(out.stdout).unwrap();
    (
        out.status.code().unwrap(),
        lines.lines().map(str::to_owned).collect(),
    )
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

const HEADER: &str = "site;street;house_number;addition;postcode;town\n";

#[test]
fn the_check_names_what_the_start_names_without_a_database() {
    let catalog = repo().join("catalog/example-field-work");
    let data = std::env::temp_dir().join(format!("fieldlink-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    copy(&repo().join("examples/field-work"), &data);
    let (catalog_arg, data_arg) = (catalog.to_str().unwrap(), data.to_str().unwrap());

    let (code, lines) = check(&["--catalog", catalog_arg, "--data", data_arg]);
    assert_eq!(code, 0, "{lines:?}");

    std::fs::write(
        data.join("sites.csv"),
        format!(
            "{HEADER}s-1;Lindenstraße;12;;48143;Musterstadt\n\
             s-2;Lindenstraße;;;48143;Musterstadt\n\
             s-1;Lindenstraße;12;;48143;Musterstadt\n"
        ),
    )
    .unwrap();
    let (code, lines) = check(&["--catalog", catalog_arg, "--data", data_arg]);
    let start = fieldlinkd::load::load(&catalog, &data).unwrap_err().0;
    assert_eq!((code, &lines), (1, &start));
    assert_eq!(
        lines,
        [
            "sites.csv:3: Die Adresse ist unvollständig.",
            "sites.csv:4: Der Standort steht schon weiter oben."
        ]
    );
    let sites = data.join("sites.csv");
    assert_eq!(check(&["--sites", sites.to_str().unwrap()]), (1, lines));
    std::fs::remove_dir_all(&data).unwrap();
}

#[test]
fn a_generated_table_of_ten_thousand_sites_is_checked_at_once() {
    let file = std::env::temp_dir().join(format!("fieldlink-sites-{}.csv", std::process::id()));
    let mut text = HEADER.to_owned();
    for n in 0..10_000 {
        writeln!(text, "site-{n};Lindenstraße;{n};;48143;Musterstadt").unwrap();
    }
    std::fs::write(&file, text).unwrap();
    // Timed in-process: a new binary's first start is slowed by the system, not by us.
    let began = Instant::now();
    assert_eq!(
        fieldlinkd::work_orders::read_sites(&file).unwrap().len(),
        10_000
    );
    assert!(began.elapsed().as_secs_f64() < 1.0, "{:?}", began.elapsed());
    let (code, lines) = check(&["--sites", file.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(
        lines[0].ends_with(": 10000 Standorte, in Ordnung."),
        "{lines:?}"
    );
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_wrong_call_is_two() {
    for args in [
        &["--sites"][..],
        &["--bogus", "x"],
        &["--sites", "a.csv", "--data", "d"],
        &["--catalog", "c"],
    ] {
        assert_eq!(check(args).0, 2, "{args:?}");
    }
}
