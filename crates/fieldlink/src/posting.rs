//! Offline conformance for catalogue jobs and their reference receiver.

mod files;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use fieldlink_core::job::{JobDocument, validate};
use fieldlink_core::posting::reconcile::{Identities, Observation, Revision, Scope, Verdict};
use fieldlink_core::posting::{MappingField, valid_mapping};
use fieldlink_core::settle::digest;
use fieldlink_core::{Catalog, Date, Id};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use files::Files;

mod types;
use types::{FAILED, INPUT, JOB_FAILED, JOB_SUBMITTED, SUBMITTED};
const LIMIT: usize = 100;

#[derive(Subcommand)]
pub enum PostingCommand {
    /// Aufträge, Besuchsergebnisse und Empfängerbelege offline abgleichen.
    Check {
        /// Verzeichnis mit manifest.json und den zugehörigen Belegen.
        dir: PathBuf,
        /// Lokal freigegebener Katalog.
        #[arg(long, default_value = "catalog/example-field-work")]
        catalog: PathBuf,
        /// Auch erwartete Ablehnungen anhand der Sollwerte prüfen.
        #[arg(long)]
        expect: bool,
        /// Maschinenlesbaren Bericht ausgeben.
        #[arg(long)]
        json: bool,
    },
}

impl PostingCommand {
    pub fn run(self) -> ExitCode {
        let Self::Check {
            dir,
            catalog,
            expect,
            json,
        } = self;
        match check(&dir, &catalog, expect) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::json!(report));
                } else {
                    println!("Empfängerprobe mit Beispieldaten");
                    for case in &report.cases {
                        println!(
                            "{} · {} · Bestätigte Aktionen: {}",
                            case.case,
                            label(case.verdict),
                            case.applied
                        );
                        if expect && case.expectation_met == Some(false) {
                            println!("  Sollwerte prüfen: Ergebnis oder Anzahl weicht ab.");
                        }
                        for field in &case.fields {
                            if !field.matched {
                                println!("  {} · Feld weicht ab", field.field);
                            }
                        }
                    }
                    println!(
                        "{} Fälle · {}",
                        report.cases.len(),
                        if report.passed {
                            "Probe bestanden"
                        } else {
                            "Bitte prüfen"
                        }
                    );
                }
                ExitCode::from(u8::from(!report.passed))
            }
            Err(code) => {
                if json {
                    println!("{}", serde_json::json!({"tier":"rehearsal", "error":code}));
                } else {
                    eprintln!(
                        "Empfängerprobe mit Beispieldaten · {} ({code})",
                        input_message(code)
                    );
                }
                ExitCode::from(2)
            }
        }
    }
}

fn input_message(code: &str) -> &'static str {
    match code {
        "invalid-directory" => "Bitte das lokale Verzeichnis der Probe auswählen.",
        "invalid-catalog" => "Bitte mit --catalog einen gültigen lokalen Katalog angeben.",
        "input-limit" => "Die Probe ist zu groß. Bitte Dateien oder Fallzahl verkleinern.",
        "unreadable-file" | "invalid-file-name" => {
            "Bitte reguläre Dateien direkt im Probenverzeichnis verwenden."
        }
        "invalid-json" => "JSON-Dateien auf Syntaxfehler und doppelte Schlüssel prüfen.",
        "unknown-contract" => "Formatkennung und Prüfsumme des Auftragsschemas prüfen.",
        "missing-expectation" => "Für jeden Fall die erwarteten Ergebnisse und Anzahlen angeben.",
        "unknown-mapping" | "invalid-mapping" => {
            "Feldzuordnung, Vergleichsregel und Profil prüfen."
        }
        "invalid-case" => {
            "Für jeden Auftrag eine eindeutige Fallkennung und mindestens einen Ergebnisstand angeben."
        }
        "invalid-digest" => "Die Prüfsumme des Ergebnisstands prüfen.",
        "invalid-observation" => "Den Aufbau des Empfängerbelegs prüfen.",
        _ => "Den Aufbau der Probe prüfen.",
    }
}

fn label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Applied => "Aktion bestätigt",
        Verdict::Corrected => "Korrektur bestätigt",
        Verdict::NoChange => "Ohne Änderung bestätigt",
        Verdict::Rejected => "Abgelehnt",
        Verdict::Pending => "Empfängerbeleg fehlt",
        Verdict::MissingRevision => "Besuchsergebnis fehlt",
        Verdict::StaleRevision => "Anderer Ergebnisstand",
        Verdict::ScopeMismatch => "Zuordnung stimmt nicht",
        Verdict::InvalidJob => "Auftrag ungültig",
        Verdict::InvalidResult => "Ergebnis ungültig",
        Verdict::InvalidEvent => "Ereignis ungültig",
        Verdict::FieldMismatch => "Feldvergleich fehlgeschlagen",
        Verdict::Conflict => "Widersprüchliche Belege",
        Verdict::UnresolvedCorrection => "Korrektur ungeklärt",
    }
}

type Checked<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    intake_day: Date,
    input_schema_digest: String,
    mappings: BTreeMap<String, Mapping>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    scope: Scope,
    outcome: String,
    fields: Vec<MappingField>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    origin: String,
    source: String,
    job_id: String,
    job: String,
    revisions: Vec<Entry>,
    expected: Option<Expected>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    ordinal: usize,
    previous: Option<String>,
    visit_id: String,
    digest: String,
    mapping: String,
    result: Option<String>,
    events: Vec<String>,
    observations: Vec<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Expected {
    verdict: Verdict,
    applied: usize,
    deliveries: usize,
    replays: usize,
}

#[derive(Serialize)]
struct Report {
    tier: &'static str,
    input_schema_digest: String,
    passed: bool,
    cases: Vec<CaseReport>,
}

#[derive(Serialize)]
struct FieldCheck {
    ordinal: usize,
    field: String,
    matched: bool,
    reason: &'static str,
}

#[derive(Serialize)]
struct CaseReport {
    case: String,
    expectation_met: Option<bool>,
    order_digest: String,
    verdict: Verdict,
    applied: usize,
    deliveries: usize,
    replays: usize,
    result_digests: Vec<String>,
    schema_digests: BTreeSet<String>,
    fields: Vec<FieldCheck>,
}

impl CaseReport {
    fn outcome(&self) -> Expected {
        Expected {
            verdict: self.verdict,
            applied: self.applied,
            deliveries: self.deliveries,
            replays: self.replays,
        }
    }
}

fn validator(source: &str) -> Checked<jsonschema::Validator> {
    let schema = serde_json::from_str(source).map_err(|_| "invalid-contract")?;
    jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .map_err(|_| "invalid-contract")
}

fn valid_case(id: &str) -> bool {
    id.strip_prefix("case-")
        .is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn check(dir: &Path, catalogue: &Path, expect: bool) -> Checked<Report> {
    let mut files = Files::open(dir)?;
    let manifest: Manifest = serde_json::from_value(files::json(&files.read("manifest.json")?)?)
        .map_err(|_| "invalid-manifest")?;
    let input_digest = digest(INPUT.as_bytes());
    if manifest.format != "fieldlink.receiver.v1" || manifest.input_schema_digest != input_digest {
        return Err("unknown-contract");
    }
    if manifest.cases.is_empty()
        || manifest.cases.len() > LIMIT
        || manifest.mappings.is_empty()
        || manifest.mappings.len() > LIMIT
    {
        return Err("input-limit");
    }
    let mut aliases = BTreeSet::new();
    for case in &manifest.cases {
        if !valid_case(&case.id)
            || !aliases.insert(&case.id)
            || case.revisions.is_empty()
            || case.source.trim().is_empty()
            || url::Url::parse(&case.origin).map_or(true, |url| {
                !matches!(url.scheme(), "http" | "https")
                    || url.origin().ascii_serialization() != case.origin
            })
            || uuid::Uuid::try_parse(&case.job_id).is_err()
        {
            return Err("invalid-case");
        }
        if case.revisions.len() > LIMIT
            || case
                .revisions
                .iter()
                .any(|r| r.events.len() > LIMIT || r.observations.len() > LIMIT)
        {
            return Err("input-limit");
        }
        if expect && case.expected.is_none() {
            return Err("missing-expectation");
        }
    }
    let mut scopes = BTreeSet::new();
    for mapping in manifest.mappings.values() {
        if !scopes.insert((&mapping.scope, &mapping.outcome))
            || !valid_mapping(&mapping.fields)
            || !mapping.scope.is_complete()
            || !matches!(mapping.outcome.as_str(), "done" | "failed")
        {
            return Err("invalid-mapping");
        }
    }
    let catalog =
        fieldlink_core::compile(&crate::read::catalogue(catalogue).map_err(|_| "invalid-catalog")?)
            .map_err(|_| "invalid-catalog")?;
    let mut run = Run {
        manifest: &manifest,
        input: validator(INPUT)?,
        submitted: validator(SUBMITTED)?,
        failed: validator(FAILED)?,
        registry: BTreeMap::new(),
        catalog,
        files,
        identities: Identities::default(),
    };
    let mut cases = Vec::new();
    for (index, case) in manifest.cases.iter().enumerate() {
        cases.push(run.case(case, index)?);
    }
    for &index in run.identities.conflicts() {
        cases[index].verdict = Verdict::Conflict;
        cases[index].applied = 0;
    }
    for (report, case) in cases.iter_mut().zip(&manifest.cases) {
        report.expectation_met = case
            .expected
            .as_ref()
            .map(|expected| *expected == report.outcome());
    }
    let passed = cases.iter().all(|report| {
        if expect {
            report.expectation_met == Some(true)
        } else {
            report.verdict.passed()
        }
    });
    cases.sort_by(|a, b| a.case.cmp(&b.case));
    Ok(Report {
        tier: "rehearsal",
        input_schema_digest: input_digest,
        passed,
        cases,
    })
}

struct Handoff<'a> {
    case: &'a Case,
    index: usize,
    job: &'a Value,
    entry: &'a Entry,
    mapping: &'a Mapping,
}

#[derive(Default)]
struct Chain {
    record: Option<String>,
    last_sequence: u64,
}

struct Run<'a> {
    manifest: &'a Manifest,
    input: jsonschema::Validator,
    registry: BTreeMap<String, jsonschema::Validator>,
    submitted: jsonschema::Validator,
    failed: jsonschema::Validator,
    catalog: Catalog,
    files: Files,
    identities: Identities,
}

impl Run<'_> {
    fn case(&mut self, case: &Case, index: usize) -> Checked<CaseReport> {
        let order_bytes = self.files.read(&case.job)?;
        let mut report = CaseReport {
            order_digest: digest(&order_bytes),
            expectation_met: None,
            case: case.id.clone(),
            verdict: Verdict::InvalidJob,
            applied: 0,
            deliveries: 0,
            replays: 0,
            result_digests: vec![],
            schema_digests: BTreeSet::new(),
            fields: vec![],
        };
        self.identities
            .register(&["job", &case.source, &case.job_id], index, "");
        let job = files::json(&order_bytes)?;
        if !self.input.is_valid(&job)
            || validate(
                &self.catalog,
                &JobDocument::from_value(job.clone()),
                self.manifest.intake_day,
            )
            .is_err()
        {
            return Ok(report);
        }
        let mut previous: Option<&Entry> = None;
        let mut chain = Chain::default();
        let mut visits = BTreeSet::new();
        for (position, entry) in case.revisions.iter().enumerate() {
            if entry.ordinal != position + 1
                || entry.previous.as_deref() != previous.map(|p| p.digest.as_str())
                || !visits.insert(&entry.visit_id)
            {
                report.verdict = Verdict::UnresolvedCorrection;
                break;
            }
            let mapping = self
                .manifest
                .mappings
                .get(&entry.mapping)
                .ok_or("unknown-mapping")?;
            if let Some(prior) = previous {
                let before = &self.manifest.mappings[&prior.mapping].scope;
                if before != &mapping.scope {
                    report.verdict = Verdict::ScopeMismatch;
                    break;
                }
            }
            let handoff = Handoff {
                case,
                index,
                job: &job,
                entry,
                mapping,
            };
            report.verdict = self.revision(&handoff, &mut chain, &mut report)?;
            if !report.verdict.passed() && report.verdict != Verdict::Rejected {
                break;
            }
            previous = Some(entry);
        }
        report.applied = usize::from(matches!(
            report.verdict,
            Verdict::Applied | Verdict::Corrected
        ));
        Ok(report)
    }

    fn revision(
        &mut self,
        handoff: &Handoff<'_>,
        chain: &mut Chain,
        report: &mut CaseReport,
    ) -> Checked<Verdict> {
        let Handoff {
            case,
            entry,
            job,
            mapping,
            ..
        } = *handoff;
        let scope = &mapping.scope;
        if uuid::Uuid::try_parse(&entry.visit_id).is_err() {
            return Ok(Verdict::ScopeMismatch);
        }
        let job_type = Id::parse(&scope.profile)
            .ok()
            .and_then(|id| self.catalog.job(&id));
        let Some(schema) = fieldlink_core::result::schema_for(&scope.shape) else {
            return Ok(Verdict::ScopeMismatch);
        };
        if job_type.is_none_or(|ty| ty.result != scope.shape)
            || job["type"] != scope.profile
            || scope.catalog_version != self.catalog.version().as_str()
            || scope.schema_digest != digest(schema.as_bytes())
        {
            return Ok(Verdict::ScopeMismatch);
        }
        report.schema_digests.insert(scope.schema_digest.clone());
        if !valid_digest(&entry.digest) {
            return Err("invalid-digest");
        }
        let Some(file) = &entry.result else {
            return Ok(Verdict::MissingRevision);
        };
        let bytes = self.files.read(file)?;
        let hash = digest(&bytes);
        report.result_digests.push(hash.clone());
        if hash != entry.digest {
            return Ok(Verdict::StaleRevision);
        }
        let result = files::json(&bytes)?;
        if !self.registry.contains_key(&scope.shape) {
            self.registry
                .insert(scope.shape.clone(), validator(schema)?);
        }
        if !self.registry[&scope.shape].is_valid(&result) {
            return Ok(Verdict::InvalidResult);
        }
        // A failed exchange has no submitted visit object. Its immutable event link binds the visit.
        let visit_matches = result["visit"]["id"] == entry.visit_id
            || (scope.shape == "device-change.v1"
                && mapping.outcome == "failed"
                && result["visit"].is_null());
        if result["job"]["type"] != scope.profile
            || result["job"]["reference"] != job["reference"]
            || result["job"]["catalog_version"] != scope.catalog_version
            || result["job"]["id"] != case.job_id
            || result["job"]["assets"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                != job["assets"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
            || !visit_matches
            || result["outcome"] != mapping.outcome
        {
            return Ok(Verdict::ScopeMismatch);
        }
        if let Some(finding) = self.deliveries(handoff, chain, report)? {
            return Ok(finding);
        }
        self.observe(handoff, &result, chain, report)
    }

    fn deliveries(
        &mut self,
        handoff: &Handoff<'_>,
        chain: &mut Chain,
        report: &mut CaseReport,
    ) -> Checked<Option<Verdict>> {
        let Handoff {
            case,
            index,
            entry,
            job,
            mapping,
        } = *handoff;
        if entry.events.is_empty() {
            return Ok(Some(Verdict::Pending));
        }
        let data_schema = if mapping.outcome == "failed" {
            &self.failed
        } else {
            &self.submitted
        };
        let previous_sequence = chain.last_sequence;
        for name in &entry.events {
            let event = files::json(&self.files.read(name)?)?;
            let Some(event_id) = event["id"].as_str().filter(|s| !s.trim().is_empty()) else {
                return Ok(Some(Verdict::InvalidEvent));
            };
            if event["source"] != case.source {
                return Ok(Some(Verdict::InvalidEvent));
            }
            let fingerprint = digest(event.to_string().as_bytes());
            if self
                .identities
                .register(&["event", &case.source, event_id], index, &fingerprint)
            {
                report.deliveries += 1;
            } else {
                report.replays += 1;
            }
            let Some(sequence) = event["sequence"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
            else {
                return Ok(Some(Verdict::InvalidEvent));
            };
            if sequence <= previous_sequence {
                return Ok(Some(Verdict::UnresolvedCorrection));
            }
            chain.last_sequence = chain.last_sequence.max(sequence);
            if !data_schema.is_valid(own_part(&event, mapping))
                || !event_matches(&event, case, entry, mapping, job)
            {
                return Ok(Some(Verdict::InvalidEvent));
            }
        }
        Ok(None)
    }

    fn observe(
        &mut self,
        handoff: &Handoff<'_>,
        result: &Value,
        chain: &mut Chain,
        report: &mut CaseReport,
    ) -> Checked<Verdict> {
        let Handoff {
            case,
            index,
            entry,
            mapping,
            ..
        } = *handoff;
        let scope = &mapping.scope;
        let revision = Revision {
            scope,
            source: &case.source,
            job_id: &case.job_id,
            visit_id: &entry.visit_id,
            digest: &entry.digest,
            result,
        };
        let mut first = None;
        for name in &entry.observations {
            let observation: Observation =
                serde_json::from_value(files::json(&self.files.read(name)?)?)
                    .map_err(|_| "invalid-observation")?;
            if first.as_ref().is_some_and(|seen| seen != &observation) {
                return Ok(Verdict::Conflict);
            }
            first = Some(observation);
        }
        let Some(observation) = first else {
            return Ok(Verdict::Pending);
        };
        let (verdict, mismatches) =
            revision.observe(&observation, &mapping.fields, chain.record.as_deref());
        if !matches!(verdict, Verdict::ScopeMismatch) {
            for (i, field) in mapping.fields.iter().enumerate() {
                let matched = !mismatches.contains(&i);
                let reason = if matched {
                    "match"
                } else if result.pointer(&field.source).is_none() {
                    "missing-source"
                } else if observation.fields.get(&field.target).is_none() {
                    "missing-target"
                } else {
                    "value-mismatch"
                };
                report.fields.push(FieldCheck {
                    ordinal: entry.ordinal,
                    field: format!("field-{:03}", i + 1),
                    matched,
                    reason,
                });
            }
        }
        if verdict.passed() || verdict == Verdict::Rejected {
            self.identities.register(
                &[
                    "record",
                    &scope.receiver,
                    &scope.environment,
                    &scope.action,
                    &observation.record,
                ],
                index,
                &case.job_id,
            );
        }
        if matches!(verdict, Verdict::Applied | Verdict::Corrected) {
            chain.record = Some(observation.record);
        } else if verdict == Verdict::NoChange {
            chain.record = None;
        }
        Ok(verdict)
    }
}

/// fieldlink's own part of an event's data: the `de.fieldlink` extension of a
/// submitted visit, whose data is a visit fact in a shared form, or the whole data.
fn own_part<'a>(event: &'a Value, mapping: &Mapping) -> &'a Value {
    if mapping.outcome == "failed" {
        &event["data"]
    } else {
        &event["data"]["extensions"]["de.fieldlink"]
    }
}

fn event_matches(
    event: &Value,
    case: &Case,
    entry: &Entry,
    mapping: &Mapping,
    job: &Value,
) -> bool {
    let data = own_part(event, mapping);
    let kind = if mapping.outcome == "failed" {
        JOB_FAILED
    } else {
        JOB_SUBMITTED
    };
    let url = format!(
        "{}/api/v1/jobs/{}/results/{}",
        case.origin, case.job_id, entry.visit_id
    );
    event["specversion"] == "1.0"
        && event["source"] == case.source
        && event["type"] == kind
        && event["subject"] == job["reference"]
        && event["data"]["client_reference"] == job["reference"]
        && data["job_id"] == case.job_id
        && (data["visit_id"] == entry.visit_id
            || (mapping.outcome == "failed" && data.get("visit_id").is_none()))
        && data["result"]["digest"] == entry.digest
        && data["result"]["shape"] == mapping.scope.shape
        && data["result"]["href"] == url
}
