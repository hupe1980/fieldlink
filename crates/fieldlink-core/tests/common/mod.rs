//! Shared helpers: the sample catalogue, embedded so the tests read no file.
#![allow(dead_code)]

use fieldlink_core::{Catalog, CompileError, Date, Id, Register, SourceFile, Unit, compile};

pub const CATALOG: &str = include_str!("../../../../catalog/example-msb/catalog.toml");
pub const JOB: &str = include_str!("../../../../catalog/example-msb/jobs/zaehlerwechsel.toml");
pub const ELIGIBILITY: &str =
    include_str!("../../../../catalog/example-msb/tests/eligibility.toml");
pub const COMPLETENESS: &str =
    include_str!("../../../../catalog/example-msb/tests/completeness.toml");
pub const PARTIES: &str = include_str!("../../../../catalog/example-msb/parties.json");
pub const FACTS: &str = include_str!("../../../../catalog/example-msb/facts.json");
pub const EVIDENCE: &str = include_str!("../../../../catalog/example-msb/evidence.json");

pub const JOB_PATH: &str = "jobs/zaehlerwechsel.toml";

pub fn files(list: &[(&str, &str)]) -> Vec<SourceFile> {
    list.iter()
        .map(|(path, text)| SourceFile {
            path: (*path).to_owned(),
            text: (*text).to_owned(),
        })
        .collect()
}

pub fn sample_files() -> Vec<SourceFile> {
    files(&[
        ("catalog.toml", CATALOG),
        (JOB_PATH, JOB),
        ("tests/eligibility.toml", ELIGIBILITY),
        ("tests/completeness.toml", COMPLETENESS),
    ])
}

pub fn sample() -> Catalog {
    compile(&sample_files()).unwrap()
}

/// The sample catalogue with its job type's text replaced.
pub fn with_job(job: &str) -> Result<Catalog, Vec<CompileError>> {
    compile(&files(&[("catalog.toml", CATALOG), (JOB_PATH, job)]))
}

/// The sample catalogue whose job type states no registers of its own.
pub fn sample_without_default_registers() -> Catalog {
    let (job, defaults) = JOB.split_once("[[register]]").unwrap();
    assert!(defaults.contains("1.8.0"));
    with_job(job).unwrap()
}

pub fn job() -> Id {
    Id::parse("zaehlerwechsel").unwrap()
}

pub fn id(s: &str) -> Id {
    Id::parse(s).unwrap()
}

/// The job document of the contract.
pub const DOCUMENT: &str = r#"{
  "type": "zaehlerwechsel",
  "reference": "PM-4711",
  "assets": ["DE0005620000000000000000000012345"],
  "not_before": "2026-12-01",
  "due": "2027-01-31",
  "site": { "street": "Hauptstraße", "house_number": "12", "addition": "a",
            "postcode": "48143", "town": "Musterstadt" },
  "customer": { "name": "E. Beispiel" },
  "device": { "serial": "1ESY1160123456" },
  "registers": [ { "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" } ],
  "facts": []
}"#;

pub const AUFTRAGGEBER: &str = r#"
id           = "stadtwerke-musterstadt"
name         = "Stadtwerke Musterstadt"
bundesland   = "NW"
sender_name  = "Stadtwerke Musterstadt, Messwesen"
sender_email = "messwesen@stadtwerke-musterstadt.example"
anrede       = "sie"
"#;

pub const FIRM: &str = r#"
name  = "Elektro Meier GmbH"

[[nachweis]]
kind       = "handwerksrolle"
issuer     = "HWK Münster"
valid_from = 2019-03-01
scopes     = ["elektrotechniker"]
review     = { by = "s.schmidt", on = 2026-11-02 }

[[nachweis]]
kind        = "installateurverzeichnis"
issuer      = "Stadtwerke Musterstadt Netz"
valid_from  = 2024-01-01
valid_until = 2027-12-31
review      = { by = "s.schmidt", on = 2026-11-02 }

[[person]]
id   = "kemal-aydin"
name = "Kemal Aydın"
  [[person.nachweis]]
  kind       = "elektrofachkraft"
  issuer     = "Elektro Meier GmbH"
  valid_from = 2025-06-01
  scopes     = ["niederspannung"]
  review     = { by = "s.schmidt", on = 2026-11-02 }

[[person]]
id   = "jonas-keller"
name = "Jonas Keller"
  [[person.nachweis]]
  kind       = "elektrofachkraft"
  issuer     = "Elektro Meier GmbH"
  valid_from = 2024-02-01
  scopes     = ["niederspannung"]
  review     = { by = "s.schmidt", on = 2026-11-02 }

[[person]]
id   = "lea-brandt"
name = "Lea Brandt"
  [[person.nachweis]]
  kind        = "elektrofachkraft"
  issuer      = "Elektro Meier GmbH"
  valid_from  = 2023-11-01
  valid_until = 2026-10-31
  scopes      = ["niederspannung"]
  review      = { by = "s.schmidt", on = 2025-11-03 }
"#;

pub const FRAMEWORK: &str = r#"
email        = "auftrag@elektro-meier.example"
jobs         = ["zaehlerwechsel"]
answer_within_working_days = 5
acceptance_working_days    = 10
sample_percent             = 20
paid_failed_visits         = ["customer", "client"]
statement                  = "weekly"
review_working_days        = 4
payment_days               = 14

[[lot]]
id        = "innenstadt"
postcodes = ["48143-48149", "48151"]

[prices.zaehlerwechsel]
done        = "38.50"
wasted-trip = "12.00"
"#;

/// The data directory of the contract.
pub fn directory_files() -> Vec<SourceFile> {
    files(&[
        ("auftraggeber.toml", AUFTRAGGEBER),
        ("firms/elektro-meier.toml", FIRM),
        ("frameworks/elektro-meier.toml", FRAMEWORK),
    ])
}

/// `file:line:column code` of each error, in order.
pub fn places(errors: &[CompileError]) -> Vec<String> {
    errors
        .iter()
        .map(|e| format!("{}:{}:{} {}", e.file, e.line, e.column, e.code.as_str()))
        .collect()
}

/// A register counting kilowatt hours.
pub fn register(code: &str) -> Register {
    Register {
        code: code.to_owned(),
        unit: Unit::KWh,
    }
}

pub fn day(s: &str) -> Date {
    Date::parse(s).unwrap()
}

/// The codes of a failed compilation, in order.
pub fn codes(errors: &[CompileError]) -> Vec<&'static str> {
    errors.iter().map(|e| e.code.as_str()).collect()
}

/// Property tests run the full count in release and a quick one in debug.
pub fn cases() -> u32 {
    if cfg!(debug_assertions) { 256 } else { 10_000 }
}
