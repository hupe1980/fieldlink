//! Rehearse immutable receiver handoffs through the public offline command.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

const MANIFEST: &str = "manifest.json";
const PRIVATE: &str = "privater-beleg-8221";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn example() -> PathBuf {
    root().join("examples/field-work/receiver-conformance")
}

fn cli(dir: &Path, flags: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fieldlink"))
        .current_dir(root())
        .args(["posting", "check"])
        .arg(dir)
        .args(flags)
        .output()
        .unwrap()
}

fn report(dir: &Path, expected_code: i32, expect: bool) -> Value {
    let output = if expect {
        cli(dir, &["--json", "--expect"])
    } else {
        cli(dir, &["--json"])
    };
    assert_eq!(output.status.code(), Some(expected_code), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert!(!text.contains(PRIVATE));
    assert!(!text.contains(dir.to_str().unwrap()));
    let json: Value = serde_json::from_str(text).unwrap();
    assert_eq!(json["tier"], "rehearsal");
    json
}

fn file(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()
}

fn write(dir: &Path, name: &str, value: &Value) {
    fs::write(dir.join(name), serde_json::to_vec(value).unwrap()).unwrap();
}

fn edit(dir: &Path, name: &str, change: impl FnOnce(&mut Value)) {
    let mut value = file(dir, name);
    change(&mut value);
    write(dir, name, &value);
}

fn bundle(ids: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for path in fs::read_dir(example()).unwrap() {
        let entry = path.unwrap();
        fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
    }
    edit(dir.path(), MANIFEST, |m| {
        m["cases"]
            .as_array_mut()
            .unwrap()
            .retain(|case| ids.contains(&case["id"].as_str().unwrap()));
    });
    dir
}

fn blocked(dir: &Path, expected: &str) {
    let result = report(dir, 1, false);
    assert_eq!(result["passed"], false);
    let cases = result["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        assert_eq!(case["verdict"], expected, "{case}");
        assert_eq!(case["applied"], 0);
    }
}

#[test]
fn published_suite_distinguishes_expected_discrepancies_and_repeats_byte_for_byte() {
    let dir = example();
    let first = cli(&dir, &["--expect", "--json"]);
    assert!(first.status.success(), "{first:?}");
    assert_eq!(cli(&dir, &["--expect", "--json"]).stdout, first.stdout);
    let reference: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(reference["passed"], true);
    let ordinary = report(&dir, 1, false);
    assert_eq!(ordinary["passed"], false);
    assert_eq!(ordinary["cases"], reference["cases"]);
    let expected = [
        ("case-001", "applied", 1, 1, 10),
        ("case-002", "corrected", 1, 2, 0),
        ("case-003", "rejected", 0, 1, 0),
        ("case-004", "no-change", 0, 1, 0),
        ("case-005", "pending", 0, 1, 0),
        ("case-006", "stale-revision", 0, 0, 0),
        ("case-007", "field-mismatch", 0, 1, 0),
        ("case-008", "applied", 1, 1, 0),
        ("case-009", "applied", 1, 1, 0),
    ];
    let actual = reference["cases"].as_array().unwrap();
    assert_eq!(actual.len(), expected.len());
    for (row, (id, verdict, applied, deliveries, replays)) in actual.iter().zip(expected) {
        assert_eq!(row["case"], id);
        assert_eq!(row["verdict"], verdict);
        assert_eq!(row["applied"], applied);
        assert_eq!(row["deliveries"], deliveries);
        assert_eq!(row["replays"], replays);
    }
    let human = cli(&dir, &[]);
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .starts_with("Empfängerprobe mit Beispieldaten")
    );
    assert_eq!(actual[0]["result_digests"].as_array().unwrap().len(), 1);
    assert_eq!(actual[1]["result_digests"].as_array().unwrap().len(), 2);
    assert_eq!(actual[6]["fields"][2]["matched"], false);
}

#[test]
fn expected_outcomes_include_counts_and_require_an_oracle_for_every_case() {
    let dir = bundle(&["case-001"]);
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["expected"]["replays"] = json!(0);
    });
    assert_eq!(report(dir.path(), 1, true)["passed"], false);
    assert_eq!(report(dir.path(), 0, false)["passed"], true);
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0].as_object_mut().unwrap().remove("expected");
    });
    assert_eq!(report(dir.path(), 2, true)["error"], "missing-expectation");
    assert_eq!(report(dir.path(), 0, false)["cases"][0]["applied"], 1);
}

#[test]
fn rework_requires_retained_exact_bytes_a_complete_chain_and_an_explicit_correction() {
    let dir = bundle(&["case-002"]);
    let original = file(dir.path(), MANIFEST);
    for (field, replacement, verdict) in [
        ("result", Value::Null, "missing-revision"),
        ("result", json!("02-1-result.json"), "stale-revision"),
        ("previous", json!(PRIVATE), "unresolved-correction"),
        ("ordinal", json!(3), "unresolved-correction"),
    ] {
        let mut changed = original.clone();
        changed["cases"][0]["revisions"][1][field] = replacement;
        write(dir.path(), MANIFEST, &changed);
        blocked(dir.path(), verdict);
    }
    write(dir.path(), MANIFEST, &original);
    edit(dir.path(), "02-2-observed.json", |o| {
        o["corrects"] = json!(PRIVATE);
    });
    blocked(dir.path(), "unresolved-correction");
}

#[test]
fn repeated_observations_count_once_and_two_target_records_conflict() {
    let dir = bundle(&["case-001"]);
    let mut observation = file(dir.path(), "01-1-observed.json");
    write(dir.path(), "another.json", &observation);
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["revisions"][0]["observations"] =
            json!(["01-1-observed.json", "another.json"]);
    });
    assert_eq!(report(dir.path(), 0, false)["cases"][0]["applied"], 1);
    observation["record"] = json!(PRIVATE);
    write(dir.path(), "another.json", &observation);
    blocked(dir.path(), "conflict");
}

#[test]
fn reusing_event_ids_or_scoped_receiver_records_invalidates_both_cases() {
    let dir = bundle(&["case-002", "case-003"]);
    let prior = file(dir.path(), "02-1-event.json");
    let original = file(dir.path(), "03-1-event.json");
    edit(dir.path(), "03-1-event.json", |e| {
        e["id"] = prior["id"].clone();
    });
    blocked(dir.path(), "conflict");
    write(dir.path(), "03-1-event.json", &original);
    let prior = file(dir.path(), "02-2-observed.json");
    edit(dir.path(), "03-1-observed.json", |o| {
        o["record"] = prior["record"].clone();
    });
    blocked(dir.path(), "conflict");
    edit(dir.path(), MANIFEST, |m| {
        m["cases"].as_array_mut().unwrap().reverse();
    });
    blocked(dir.path(), "conflict");
}

#[test]
fn wrong_scope_and_a_latest_result_link_cannot_credit_the_reference_receiver() {
    let dir = bundle(&["case-001"]);
    let original = file(dir.path(), "01-1-observed.json");
    for key in [
        "profile",
        "schema_digest",
        "environment",
        "receiver",
        "action",
        "version",
    ] {
        let mut changed = original.clone();
        changed["scope"][key] = json!(PRIVATE);
        write(dir.path(), "01-1-observed.json", &changed);
        blocked(dir.path(), "scope-mismatch");
    }
    write(dir.path(), "01-1-observed.json", &original);
    edit(dir.path(), "01-1-event.json", |event| {
        let own = &mut event["data"]["extensions"]["de.fieldlink"];
        let href = own["result"]["href"]
            .as_str()
            .unwrap()
            .replace("fieldlink.example", "another.example");
        own["result"]["href"] = json!(href);
    });
    blocked(dir.path(), "invalid-event");
    edit(dir.path(), "01-1-event.json", |e| {
        let own = &mut e["data"]["extensions"]["de.fieldlink"];
        let job = own["job_id"].as_str().unwrap().to_owned();
        own["result"]["href"] = json!(format!(
            "https://fieldlink.example/api/v1/jobs/{job}/result"
        ));
    });
    blocked(dir.path(), "invalid-event");
}

#[test]
fn schema_and_catalogue_checks_run_before_field_comparison() {
    let dir = bundle(&["case-001"]);
    let job = file(dir.path(), "01-order.json");
    edit(dir.path(), "01-order.json", |j| {
        j.as_object_mut().unwrap().remove("customer");
    });
    blocked(dir.path(), "invalid-job");
    write(
        dir.path(),
        "01-order.json",
        &json!({"documents":[job.clone()]}),
    );
    blocked(dir.path(), "invalid-job");
    write(dir.path(), "01-order.json", &job);

    let manifest = file(dir.path(), MANIFEST);
    edit(dir.path(), MANIFEST, |m| {
        m["mappings"]["exchange"]["scope"]["shape"] = json!("unknown.v1");
    });
    blocked(dir.path(), "scope-mismatch");
    write(dir.path(), MANIFEST, &manifest);

    edit(dir.path(), "01-1-result.json", |r| {
        r.as_object_mut().unwrap().remove("job");
    });
    let digest =
        fieldlink_core::settle::digest(&fs::read(dir.path().join("01-1-result.json")).unwrap());
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["revisions"][0]["digest"] = json!(digest);
    });
    blocked(dir.path(), "invalid-result");
}

#[test]
fn missing_fields_are_reported_by_safe_alias_and_values_stay_private() {
    let dir = bundle(&["case-001"]);
    edit(dir.path(), MANIFEST, |m| {
        m["mappings"]["exchange"]["fields"][1]["target"] = json!(PRIVATE);
    });
    edit(dir.path(), "01-1-observed.json", |o| {
        o["record"] = json!(PRIVATE);
    });
    let check = report(dir.path(), 1, false);
    let finding = &check["cases"][0]["fields"][1];
    assert_eq!(finding["field"], "field-002");
    assert_eq!(finding["matched"], false);
    assert_eq!(finding["reason"], "missing-target");
    assert_eq!(check["cases"][0]["applied"], 0);
    let human = cli(dir.path(), &[]);
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("field-002") && text.contains("Feld weicht ab"));
    assert!(!text.contains(PRIVATE));

    fs::write(
        dir.path().join("01-1-observed.json"),
        format!("{{\"{PRIVATE}\":"),
    )
    .unwrap();
    assert_eq!(
        report(dir.path(), 2, false),
        json!({"tier":"rehearsal","error":"invalid-json"})
    );
    let human = cli(dir.path(), &[]);
    assert!(human.stdout.is_empty());
    let error = String::from_utf8(human.stderr).unwrap();
    assert!(error.contains("invalid-json"));
    assert!(!error.contains(PRIVATE) && !error.contains(dir.path().to_str().unwrap()));
}

#[test]
fn refuses_excess_cases_fields_remote_references_and_oversize_files() {
    let dir = bundle(&["case-001"]);
    let original = file(dir.path(), MANIFEST);
    let mut changed = original.clone();
    changed["cases"] = Value::Array(vec![original["cases"][0].clone(); 101]);
    write(dir.path(), MANIFEST, &changed);
    assert_eq!(report(dir.path(), 2, false)["error"], "input-limit");

    let mut changed = original.clone();
    let fields = (0..101).map(|index| json!({"source":"/job/reference","target":format!("target-{index}"),"compare":"exact"})).collect();
    changed["mappings"]["exchange"]["fields"] = Value::Array(fields);
    write(dir.path(), MANIFEST, &changed);
    assert_eq!(report(dir.path(), 2, false)["error"], "invalid-mapping");

    let mut changed = original.clone();
    changed["mappings"]["exchange"]["fields"][0]["compare"] = json!(PRIVATE);
    write(dir.path(), MANIFEST, &changed);
    assert_eq!(report(dir.path(), 2, false)["error"], "invalid-manifest");

    for name in [
        "../private-order.json",
        "https://fieldlink.invalid/private-order.json",
    ] {
        let mut changed = original.clone();
        changed["cases"][0]["job"] = json!(name);
        write(dir.path(), MANIFEST, &changed);
        assert_eq!(report(dir.path(), 2, false)["error"], "invalid-file-name");
    }
    write(dir.path(), MANIFEST, &original);
    fs::File::create(dir.path().join("01-order.json"))
        .unwrap()
        .set_len(2 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(report(dir.path(), 2, false)["error"], "input-limit");
}

#[test]
fn an_event_identity_with_changed_content_is_a_conflict_even_in_one_case() {
    let dir = bundle(&["case-001"]);
    let mut event = file(dir.path(), "01-1-event.json");
    event["time"] = json!("2026-12-01T09:00:00Z");
    write(dir.path(), "changed-event.json", &event);
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["revisions"][0]["events"] = json!(["01-1-event.json", "changed-event.json"]);
    });
    blocked(dir.path(), "conflict");
}

#[test]
fn a_failed_visit_cannot_be_promoted_to_a_successful_business_action() {
    let dir = bundle(&["case-004"]);
    edit(dir.path(), "04-1-observed.json", |o| {
        o["status"] = json!("applied");
    });
    blocked(dir.path(), "conflict");
}

#[test]
fn rejects_duplicate_keys_and_private_case_labels_before_reporting() {
    let dir = bundle(&["case-001"]);
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["id"] = json!(PRIVATE);
    });
    assert_eq!(report(dir.path(), 2, false)["error"], "invalid-case");
    fs::write(
        dir.path().join(MANIFEST),
        format!("{{\"cases\":[],\"cases\":\"{PRIVATE}\"}}"),
    )
    .unwrap();
    assert_eq!(report(dir.path(), 2, false)["error"], "invalid-json");
}

#[test]
fn repeated_reads_share_one_budget_with_the_manifest() {
    let dir = bundle(&["case-001"]);
    let mut padded = fs::read(dir.path().join("01-1-event.json")).unwrap();
    padded.resize(2 * 1024 * 1024, b' ');
    fs::write(dir.path().join("01-1-event.json"), padded).unwrap();
    edit(dir.path(), MANIFEST, |m| {
        m["cases"][0]["revisions"][0]["events"] = json!(vec!["01-1-event.json"; 16]);
    });
    assert_eq!(report(dir.path(), 2, false)["error"], "input-limit");
}

#[test]
fn malformed_event_data_and_out_of_order_rework_are_not_receiver_evidence() {
    let dir = bundle(&["case-002"]);
    let original = file(dir.path(), "02-2-event.json");
    edit(dir.path(), "02-2-event.json", |e| {
        e["data"]["extensions"]["de.fieldlink"]
            .as_object_mut()
            .unwrap()
            .remove("attempt");
    });
    blocked(dir.path(), "invalid-event");
    // The reference in the data is the subject's, byte for byte.
    let mut changed = original.clone();
    changed["data"]["client_reference"] = json!("000218");
    write(dir.path(), "02-2-event.json", &changed);
    blocked(dir.path(), "invalid-event");
    let mut changed = original;
    changed["sequence"] = json!("2");
    write(dir.path(), "02-2-event.json", &changed);
    blocked(dir.path(), "unresolved-correction");
}
