//! Golden tests: inputs and the expected answer, kept beside the catalogue.

use std::collections::{BTreeMap, BTreeSet};

use toml::de::DeValue;

use crate::catalog::{
    Catalog, Check, CompileCode, Entry, Errors, JobType, Shape, SourceFile, Table,
};
use crate::complete::{Mark, UnmetItem, complete};
use crate::date::Date;
use crate::eligible::{EligibilityReason, eligible};
use crate::evidence::{Captured, Device, Evidence, JobFacts, Register, Unit};
use crate::explain::{Refusal, RefusalCode};
use crate::ids::Id;
use crate::nachweis::{Holder, Nachweis, Review};

/// One golden test of a catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenTest {
    /// The test's name, unique in the catalogue.
    pub name: String,
    /// The job type asked about.
    pub job: Id,
    /// The question and its inputs.
    pub case: GoldenCase,
    /// The answer the author expects, or the code of the refusal.
    pub expected: Result<Outcome, RefusalCode>,
}

/// The question a golden test asks, with its inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoldenCase {
    /// „Darf er?"
    Eligible {
        /// The day asked about.
        on: Date,
        /// The firm's records.
        firm: Holder,
        /// The person's records, if the test asks with a person.
        person: Option<Holder>,
    },
    /// „Ist es fertig?"
    Complete {
        /// The job's facts.
        facts: JobFacts,
        /// The visit's evidence.
        evidence: Evidence,
    },
}

/// Which of the two questions a golden test asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// „Darf er?"
    Eligible,
    /// „Ist es fertig?"
    Complete,
}

impl GoldenCase {
    /// The question this case asks.
    pub const fn ask(&self) -> Ask {
        match self {
            Self::Eligible { .. } => Ask::Eligible,
            Self::Complete { .. } => Ask::Complete,
        }
    }
}

/// An answer reduced to what a golden test states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Eligible, or complete.
    pub positive: bool,
    /// The reasons or unmet items in their short form, in order.
    pub because: Vec<String>,
    /// The marks in their short form, in order.
    pub marks: Vec<String>,
    /// The earliest curing day of an eligibility answer.
    pub from: Option<Date>,
}

/// A golden test whose actual answer differs from the expected one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenFailure {
    /// The test's name.
    pub name: String,
    /// The question the test asks.
    pub ask: Ask,
    /// The expected answer, or the code of the expected refusal.
    pub expected: Result<Outcome, RefusalCode>,
    /// The actual answer, or why the test's inputs were refused.
    pub actual: Result<Outcome, Refusal>,
}

/// Runs every golden test in name order; returns how many there are, or every test
/// whose answer differs.
pub fn run(catalog: &Catalog) -> Result<usize, Vec<GoldenFailure>> {
    let mut failures = Vec::new();
    for test in catalog.golden() {
        let actual = match &test.case {
            GoldenCase::Eligible { on, firm, person } => {
                eligible(catalog, &test.job, firm, person.as_ref(), *on).map(|answer| Outcome {
                    positive: answer.eligible,
                    because: answer
                        .reasons
                        .iter()
                        .map(EligibilityReason::short)
                        .collect(),
                    marks: Vec::new(),
                    from: answer.from,
                })
            }
            GoldenCase::Complete { facts, evidence } => {
                complete(catalog, &test.job, facts, evidence).map(|answer| Outcome {
                    positive: answer.complete,
                    because: answer.items.iter().map(UnmetItem::short).collect(),
                    marks: answer.marks.iter().map(Mark::short).collect(),
                    from: None,
                })
            }
        };
        let passed = match (&test.expected, &actual) {
            (Ok(expected), Ok(actual)) => expected == actual,
            (Err(code), Err(refusal)) => *code == refusal.code,
            _ => false,
        };
        if !passed {
            failures.push(GoldenFailure {
                name: test.name.clone(),
                ask: test.case.ask(),
                expected: test.expected.clone(),
                actual,
            });
        }
    }
    if failures.is_empty() {
        Ok(catalog.golden().len())
    } else {
        Err(failures)
    }
}

fn invalid(e: &mut Errors, file: &str, at: usize, key: &str) {
    e.push(file, at, CompileCode::InvalidTest, key);
}

/// Reports each of `keys` that `table` has: they do not fit the test's question.
fn stray(e: &mut Errors, table: Table<'_>, keys: &[&str]) {
    for entry in keys.iter().filter_map(|key| table.get(key)) {
        invalid(e, entry.file, entry.key_at, entry.key);
    }
}

/// The entry a question needs, or an `invalid-test` error at the table.
fn required<'t>(e: &mut Errors, table: Table<'t>, key: &str) -> Option<Entry<'t>> {
    let entry = table.get(key);
    if entry.is_none() {
        invalid(e, table.file, table.at, key);
    }
    entry
}

/// A TOML date without a time.
pub(crate) fn date(e: &mut Errors, entry: Entry<'_>) -> Option<Date> {
    let date = match entry.value() {
        DeValue::Datetime(value) => match (value.date, value.time, value.offset) {
            (Some(d), None, None) => Date::from_ymd(d.year, d.month, d.day),
            _ => None,
        },
        _ => None,
    };
    if date.is_none() {
        e.wrong(entry, Shape::Date);
    }
    date
}

fn flag(e: &mut Errors, entry: Entry<'_>) -> Option<bool> {
    let DeValue::Boolean(flag) = entry.value() else {
        e.wrong(entry, Shape::Flag);
        return None;
    };
    Some(*flag)
}

/// The strings of the optional list under `key`.
fn strings(e: &mut Errors, table: Table<'_>, key: &str) -> Vec<String> {
    let texts = table.get(key).and_then(|entry| e.texts(entry));
    let texts = texts.unwrap_or_default();
    texts.iter().map(|text| text.text.to_owned()).collect()
}

/// The ids of the optional list under `key`.
fn ids(e: &mut Errors, table: Table<'_>, key: &str) -> Vec<Id> {
    let texts = table.get(key).and_then(|entry| e.texts(entry));
    let texts = texts.unwrap_or_default();
    texts.into_iter().filter_map(|text| e.id(text)).collect()
}

fn holder(e: &mut Errors, entry: Entry<'_>) -> Option<Holder> {
    let records = e.tables(entry)?;
    Some(Holder {
        name: String::new(),
        nachweise: records.into_iter().filter_map(|r| record(e, r)).collect(),
    })
}

/// One Nachweis record written as a table.
pub(crate) fn record(e: &mut Errors, r: Table<'_>) -> Option<Nachweis> {
    e.known(
        r,
        &[
            "kind",
            "issuer",
            "number",
            "valid_from",
            "valid_until",
            "scopes",
            "review",
        ],
    );
    let kind = e.need_text(r, "kind").and_then(|raw| e.id(raw));
    let issuer = e.need_text(r, "issuer");
    let number = e.opt_text(r, "number");
    let valid_from = e.need(r, "valid_from").and_then(|entry| date(e, entry));
    let valid_until = r.get("valid_until").and_then(|entry| date(e, entry));
    let scopes = ids(e, r, "scopes");
    let review = r.get("review").and_then(|entry| e.table(entry));
    let review = review.and_then(|review| {
        e.known(review, &["by", "on"]);
        let by = e.need_text(review, "by");
        let on = e.need(review, "on").and_then(|entry| date(e, entry));
        Some(Review {
            by: by?.text.to_owned(),
            on: on?,
        })
    });
    Some(Nachweis {
        kind: kind?,
        issuer: issuer?.text.to_owned(),
        number: number.map(|number| number.text.to_owned()),
        valid_from: valid_from?,
        valid_until,
        scopes,
        review,
    })
}

fn facts(e: &mut Errors, t: Table<'_>) -> JobFacts {
    e.known(t, &["device", "registers", "facts"]);
    let device = t.get("device").and_then(|entry| e.table(entry));
    let serial = device.and_then(|device| {
        e.known(device, &["serial"]);
        e.need_text(device, "serial")
    });
    JobFacts {
        device: serial.map(|serial| Device {
            serial: serial.text.to_owned(),
        }),
        registers: registers(e, t),
        facts: ids(e, t, "facts"),
    }
}

/// The registers of a test's facts, each a table with its code and its unit.
fn registers(e: &mut Errors, t: Table<'_>) -> Vec<Register> {
    let tables = t.get("registers").and_then(|entry| e.tables(entry));
    let mut out = Vec::new();
    for r in tables.unwrap_or_default() {
        e.known(r, &["code", "unit"]);
        let code = e.need_text(r, "code");
        let unit = e.need_text(r, "unit").and_then(|raw| {
            let unit = Unit::parse(raw.text);
            if unit.is_none() {
                invalid(e, raw.file, raw.at, "unit");
            }
            unit
        });
        if let (Some(code), Some(unit)) = (code, unit) {
            out.push(Register {
                code: code.text.to_owned(),
                unit,
            });
        }
    }
    out
}

/// One capture of a test's evidence: a table with the one key of its kind.
fn captured(e: &mut Errors, entry: Entry<'_>) -> Option<Captured> {
    const KINDS: [&str; 7] = [
        "scan",
        "reading",
        "photo",
        "signature",
        "choice",
        "text",
        "opaque",
    ];
    let t = e.table(entry)?;
    e.known(t, &KINDS);
    let mut present = KINDS.iter().filter_map(|kind| t.get(kind));
    let (Some(one), None) = (present.next(), present.next()) else {
        invalid(e, t.file, t.at, entry.key);
        return None;
    };
    match one.key {
        "scan" => Some(Captured::Scan(e.text(one)?.text.to_owned())),
        "text" => Some(Captured::Text(e.text(one)?.text.to_owned())),
        "opaque" => Some(Captured::Opaque(e.text(one)?.text.to_owned())),
        "choice" => Some(Captured::Choice(e.text(one)?.text.to_owned())),
        "reading" => {
            let mut readings = BTreeMap::new();
            for reading in e.table(one)?.entries() {
                if let Some(value) = e.text(reading) {
                    readings.insert(reading.key.to_owned(), value.text.to_owned());
                }
            }
            Some(Captured::Reading(readings))
        }
        "photo" => {
            let photo = e.table(one)?;
            e.known(photo, &["digest", "findings", "kept"]);
            let mut findings = BTreeMap::new();
            let table = photo.get("findings").and_then(|entry| e.table(entry));
            for finding in table.into_iter().flat_map(Table::entries) {
                let passed = flag(e, finding);
                if finding.key != Check::Sharp.as_str() {
                    let at = finding.key_at;
                    e.push(t.file, at, CompileCode::UnknownCheck, finding.key);
                } else if let Some(passed) = passed {
                    findings.insert(Check::Sharp, passed);
                }
            }
            Some(Captured::Photo {
                digest: e.need_text(photo, "digest")?.text.to_owned(),
                findings,
                kept: e.opt_text(photo, "kept").map(|kept| kept.text.to_owned()),
            })
        }
        _ => {
            let signature = e.table(one)?;
            e.known(signature, &["digest"]);
            Some(Captured::Signature {
                digest: e.need_text(signature, "digest")?.text.to_owned(),
            })
        }
    }
}

/// The `expect` table: a refusal's code alone, or the verdict under `verdict` with
/// its lists. `other` are the keys of the other question.
fn expected(
    e: &mut Errors,
    x: Table<'_>,
    verdict: &str,
    other: &[&str],
) -> Option<Result<Outcome, RefusalCode>> {
    e.known(
        x,
        &[
            "eligible", "complete", "because", "from", "marks", "refused",
        ],
    );
    if let Some(refused) = x.get("refused") {
        // A refusal has no verdict and no reasons.
        stray(e, x, &["eligible", "complete", "because", "from", "marks"]);
        let raw = e.text(refused)?;
        let code = RefusalCode::ALL
            .into_iter()
            .find(|code| code.as_str() == raw.text);
        if code.is_none() {
            invalid(e, x.file, raw.at, "refused");
        }
        return code.map(Err);
    }
    stray(e, x, other);
    let positive = required(e, x, verdict).and_then(|entry| flag(e, entry));
    Some(Ok(Outcome {
        because: strings(e, x, "because"),
        marks: strings(e, x, "marks"),
        from: x.get("from").and_then(|entry| date(e, entry)),
        positive: positive?,
    }))
}

/// One test's question with its inputs and the expected answer.
fn case(e: &mut Errors, t: Table<'_>) -> Option<(GoldenCase, Result<Outcome, RefusalCode>)> {
    let expect = e.need(t, "expect").and_then(|entry| e.table(entry));
    let ask = e.need_text(t, "ask")?;
    match ask.text {
        "eligible" => {
            stray(e, t, &["facts", "evidence"]);
            let on = required(e, t, "on").and_then(|entry| date(e, entry));
            let firm = required(e, t, "firm").and_then(|entry| holder(e, entry));
            let person = t.get("person").and_then(|entry| holder(e, entry));
            let expected = expected(e, expect?, "eligible", &["complete", "marks"]);
            let case = GoldenCase::Eligible {
                on: on?,
                firm: firm?,
                person,
            };
            Some((case, expected?))
        }
        "complete" => {
            stray(e, t, &["on", "firm", "person"]);
            let table = t.get("facts").and_then(|entry| e.table(entry));
            let facts = table.map(|table| facts(e, table)).unwrap_or_default();
            let mut captures = BTreeMap::new();
            let evidence = t.get("evidence").and_then(|entry| e.table(entry));
            for capture in evidence.into_iter().flat_map(Table::entries) {
                if let (Some(id), Some(captured)) = (e.id(capture.name()), captured(e, capture)) {
                    captures.insert(id, captured);
                }
            }
            let expected = expected(e, expect?, "complete", &["eligible", "from"]);
            let evidence = Evidence { captures };
            Some((GoldenCase::Complete { facts, evidence }, expected?))
        }
        _ => {
            invalid(e, t.file, ask.at, "ask");
            None
        }
    }
}

/// Reads one file of golden tests. `jobs` is given once the catalogue itself is
/// valid, so a test for a job type that does not exist is an error only then.
pub(crate) fn parse(
    file: &SourceFile,
    jobs: Option<&BTreeMap<Id, JobType>>,
    names: &mut BTreeSet<String>,
    e: &mut Errors,
) -> Vec<GoldenTest> {
    let Some(tree) = e.parse(file) else {
        return Vec::new();
    };
    let root = Table::root(&file.path, &tree);
    e.known(root, &["test"]);
    let tests = root.get("test").and_then(|entry| e.table(entry));
    let mut out = Vec::new();
    for entry in tests.into_iter().flat_map(Table::entries) {
        let before = e.len();
        let name = entry.name();
        if !names.insert(name.text.to_owned()) {
            e.push(name.file, name.at, CompileCode::DuplicateId, name.text);
        }
        let Some(t) = e.table(entry) else {
            continue;
        };
        e.known(
            t,
            &[
                "job", "ask", "on", "firm", "person", "facts", "evidence", "expect",
            ],
        );
        let job = e.need_text(t, "job").and_then(|raw| {
            let job = e.id(raw)?;
            if jobs.is_some_and(|jobs| !jobs.contains_key(&job)) {
                e.push(raw.file, raw.at, CompileCode::UnknownJob, job.as_str());
            }
            Some(job)
        });
        let case = case(e, t);
        if let (Some(job), Some((case, expected)), true) = (job, case, e.len() == before) {
            out.push(GoldenTest {
                name: name.text.to_owned(),
                job,
                case,
                expected,
            });
        }
    }
    out
}
