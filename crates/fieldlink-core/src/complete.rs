//! „Ist es fertig?": is a visit's evidence complete, in the order of the steps.

use serde::{Serialize, Serializer};

use crate::catalog::{Capture, CaptureKind, Catalog, Check, Step, Version};
use crate::evidence::{Captured, Evidence, JobFacts, parse_reading};
use crate::explain::{self, Refusal};
use crate::ids::Id;
use crate::scan;

/// Why a capture is not met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemCode {
    /// Nothing usable was recorded.
    Missing,
    /// A scan differs from the fact it is compared with.
    Mismatch,
    /// A reading is not a decimal within the limits.
    NotANumber,
    /// A reading is for a register the job does not name.
    UnknownRegister,
    /// The capture failed a required check.
    CheckFailed,
    /// The evidence holds a capture the job type does not define.
    UnknownCapture,
    /// The chosen value is not one of the options.
    NotAnOption,
}

impl ItemCode {
    /// Every item code.
    pub const ALL: [Self; 7] = [
        Self::Missing,
        Self::Mismatch,
        Self::NotANumber,
        Self::UnknownRegister,
        Self::CheckFailed,
        Self::UnknownCapture,
        Self::NotAnOption,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Mismatch => "mismatch",
            Self::NotANumber => "not-a-number",
            Self::UnknownRegister => "unknown-register",
            Self::CheckFailed => "check-failed",
            Self::UnknownCapture => "unknown-capture",
            Self::NotAnOption => "not-an-option",
        }
    }
}

impl Serialize for ItemCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One unmet item of a visit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnmetItem {
    /// The stable code.
    pub code: ItemCode,
    /// The step; absent for a capture the job type does not define.
    pub step: Option<Id>,
    /// The capture.
    pub capture: Id,
    /// The register of a reading.
    pub register: Option<String>,
    /// The failed check.
    pub check: Option<Check>,
    /// What the job expects, for a mismatch.
    pub expected: Option<String>,
    /// What was recorded, for a mismatch.
    pub actual: Option<String>,
    /// The German sentence.
    pub sentence: String,
}

impl UnmetItem {
    /// The short form golden tests state: `<step>/<capture>[<register>]: <code>`; a
    /// capture the job type does not define has no step.
    pub fn short(&self) -> String {
        let step = self
            .step
            .as_ref()
            .map(|step| format!("{step}/"))
            .unwrap_or_default();
        let register = self
            .register
            .as_ref()
            .map(|register| format!("[{register}]"))
            .unwrap_or_default();
        format!("{step}{}{register}: {}", self.capture, self.code.as_str())
    }
}

/// The code of a [`Mark`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkCode {
    /// A photo was kept with a reason although a check failed.
    PhotoKept,
}

impl MarkCode {
    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PhotoKept => "photo-kept",
        }
    }
}

impl Serialize for MarkCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Something a person should look at although it is no unmet item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mark {
    /// The stable code.
    pub code: MarkCode,
    /// The step.
    pub step: Id,
    /// The capture.
    pub capture: Id,
    /// The reason that was given on site.
    pub reason: String,
    /// The German sentence.
    pub sentence: String,
}

impl Mark {
    /// The short form golden tests state: `<step>/<capture>: <code>`.
    pub fn short(&self) -> String {
        format!("{}/{}: {}", self.step, self.capture, self.code.as_str())
    }
}

/// The answer to „Ist es fertig?".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Completeness {
    /// The catalogue version the answer was decided under.
    pub catalog: Version,
    /// The job type.
    pub job: Id,
    /// Whether the evidence is complete.
    pub complete: bool,
    /// The unmet items in step order, then captures the job type does not define.
    pub items: Vec<UnmetItem>,
    /// What a person should look at.
    pub marks: Vec<Mark>,
}

struct Walk<'a> {
    facts: &'a JobFacts,
    items: Vec<UnmetItem>,
    marks: Vec<Mark>,
}

impl Walk<'_> {
    fn item(&mut self, code: ItemCode, step: &Step, capture: &Capture, sentence: String) {
        self.items.push(UnmetItem {
            code,
            step: Some(step.id.clone()),
            capture: capture.id.clone(),
            register: None,
            check: None,
            expected: None,
            actual: None,
            sentence,
        });
    }

    fn register_item(
        &mut self,
        code: ItemCode,
        step: &Step,
        capture: &Capture,
        register: &str,
        sentence: String,
    ) {
        self.item(code, step, capture, sentence);
        if let Some(item) = self.items.last_mut() {
            item.register = Some(register.to_owned());
        }
    }

    fn readings(
        &mut self,
        step: &Step,
        capture: &Capture,
        readings: &std::collections::BTreeMap<String, String>,
    ) {
        let (at, label) = (step.label.as_str(), capture.label.as_str());
        let named = || self.facts.registers.iter().map(|r| r.code.as_str());
        for register in named() {
            let (code, sentence) = match readings.get(register) {
                None => (
                    ItemCode::Missing,
                    explain::missing(at, label, Some(register)),
                ),
                Some(value) if parse_reading(value).is_none() => (
                    ItemCode::NotANumber,
                    explain::not_a_number(at, label, register),
                ),
                Some(_) => continue,
            };
            self.register_item(code, step, capture, register, sentence);
        }
        for register in readings.keys() {
            if !named().any(|code| code == register) {
                let sentence = explain::unknown_register(at, label, register);
                self.register_item(ItemCode::UnknownRegister, step, capture, register, sentence);
            }
        }
    }

    fn capture(&mut self, step: &Step, capture: &Capture, captured: Option<&Captured>) {
        let (at, label) = (step.label.as_str(), capture.label.as_str());
        match (&capture.kind, captured) {
            (CaptureKind::Signature { unless: Some(fact) }, _)
                if self.facts.facts.contains(fact) => {}
            (CaptureKind::Scan { expect }, Some(Captured::Scan(scanned)))
                if !scanned.trim().is_empty() =>
            {
                // A meter's label holds more than the serial, and whitespace around a
                // scan is no content: the comparison is by the serial alone.
                let scanned = scan::serial_of(scanned);
                let expected = expect
                    .and(self.facts.device.as_ref())
                    .map(|device| device.serial.as_str());
                if let Some(expected) = expected.filter(|serial| *serial != scanned) {
                    self.item(ItemCode::Mismatch, step, capture, explain::mismatch(at));
                    if let Some(item) = self.items.last_mut() {
                        item.expected = Some(expected.to_owned());
                        item.actual = Some(scanned.to_owned());
                    }
                }
            }
            (CaptureKind::Reading { .. }, Some(Captured::Reading(readings))) => {
                self.readings(step, capture, readings);
            }
            (CaptureKind::Photo { checks }, Some(Captured::Photo { findings, kept, .. })) => {
                let reason = kept.as_deref().filter(|reason| !reason.trim().is_empty());
                let failed = checks
                    .iter()
                    .find(|check| findings.get(check) != Some(&true));
                match (failed, reason) {
                    (None, _) => {}
                    (Some(_), Some(reason)) => self.marks.push(Mark {
                        code: MarkCode::PhotoKept,
                        step: step.id.clone(),
                        capture: capture.id.clone(),
                        reason: reason.to_owned(),
                        sentence: explain::photo_kept(at, label, reason),
                    }),
                    (Some(check), None) => {
                        let sentence = explain::check_failed(at, label);
                        self.item(ItemCode::CheckFailed, step, capture, sentence);
                        if let Some(item) = self.items.last_mut() {
                            item.check = Some(*check);
                        }
                    }
                }
            }
            (CaptureKind::Text, Some(Captured::Text(value))) => {
                if !crate::catalog::valid_text(value) {
                    self.item(
                        ItemCode::CheckFailed,
                        step,
                        capture,
                        format!("{at}: {label} braucht druckbaren Text mit höchstens 80 Byte."),
                    );
                }
            }
            (CaptureKind::Opaque, Some(Captured::Opaque(value))) => {
                if !crate::catalog::valid_opaque(value) {
                    self.item(
                        ItemCode::CheckFailed,
                        step,
                        capture,
                        format!("{at}: {label} hat ein ungültiges Dateiformat."),
                    );
                }
            }
            (CaptureKind::Signature { .. }, Some(Captured::Signature { .. })) => {}
            (CaptureKind::Choice { options }, Some(Captured::Choice(chosen))) => {
                if !options.iter().any(|option| option.id.as_str() == chosen) {
                    let sentence = explain::not_an_option(at, label);
                    self.item(ItemCode::NotAnOption, step, capture, sentence);
                }
            }
            // Absent, empty, or evidence of another kind than the capture asks for.
            _ => {
                let sentence = explain::missing(at, label, None);
                self.item(ItemCode::Missing, step, capture, sentence);
            }
        }
    }
}

/// Decides whether a visit's `evidence` is complete for `job`, given the job's `facts`.
///
/// Check findings are data the capturing app reported; a required check without a
/// passed finding fails. Facts and evidence beyond a limit, or facts that do not fit
/// the job type, are refused.
pub fn complete(
    catalog: &Catalog,
    job: &Id,
    facts: &JobFacts,
    evidence: &Evidence,
) -> Result<Completeness, Refusal> {
    let job_type = catalog
        .job(job)
        .ok_or_else(|| Refusal::unknown_job(job.as_str()))?;
    facts.validate(job_type)?;
    evidence.validate()?;

    let mut walk = Walk {
        facts,
        items: Vec::new(),
        marks: Vec::new(),
    };
    for step in &job_type.steps {
        for capture in &step.captures {
            walk.capture(step, capture, evidence.captures.get(&capture.id));
        }
    }
    let Walk {
        mut items, marks, ..
    } = walk;
    let defined = |id: &Id| {
        job_type
            .steps
            .iter()
            .flat_map(|step| &step.captures)
            .any(|capture| capture.id == *id)
    };
    for id in evidence.captures.keys().filter(|id| !defined(id)) {
        items.push(UnmetItem {
            code: ItemCode::UnknownCapture,
            step: None,
            capture: id.clone(),
            register: None,
            check: None,
            expected: None,
            actual: None,
            sentence: explain::unknown_capture(id.as_str()),
        });
    }
    Ok(Completeness {
        catalog: catalog.version().clone(),
        job: job.clone(),
        complete: items.is_empty(),
        items,
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{SourceFile, compile};

    /// A job type that ends with a signature, which the sample catalogue has not.
    const JOB: &str = r#"
name      = "Abnahme"
result    = "device-change.v1"
prices    = ["done"]
retention = "werk-2"
price_for = { accepted = "done" }
appointment = { policy = "agreed" }

[[step]]
id    = "meter"
label = "Zähler"

  [[step.capture]]
  id    = "old"
  kind  = "scan"
  label = "Alter Zähler"
  fills = "old.serial"

  [[step.capture]]
  id    = "old-reading"
  kind  = "reading"
  label = "Alter Stand"
  per   = "register"
  fills = "old.readings"

  [[step.capture]]
  id    = "new"
  kind  = "scan"
  label = "Neuer Zähler"
  fills = "new.serial"

  [[step.capture]]
  id    = "new-reading"
  kind  = "reading"
  label = "Neuer Stand"
  per   = "register"
  fills = "new.readings"

[[step]]
id    = "customer"
label = "Unterschrift"

  [[step.capture]]
  id     = "signature"
  kind   = "signature"
  label  = "Unterschrift des Kunden"
  unless = "nobody-present"

  [[step.capture]]
  id    = "second"
  kind  = "signature"
  label = "Unterschrift des Monteurs"
"#;

    fn catalog() -> Catalog {
        let file = |path: &str, text: &str| SourceFile {
            path: path.to_owned(),
            text: text.to_owned(),
        };
        compile(&[
            file("catalog.toml", "[catalogue]\nname = \"Test\"\n"),
            file("jobs/abnahme.toml", JOB),
        ])
        .unwrap()
    }

    fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    fn facts(visit_facts: &[&str]) -> JobFacts {
        let text = format!(
            r#"{{ "registers": [{{ "code": "1.8.0", "unit": "kWh" }}], "facts": {} }}"#,
            serde_json::to_string(visit_facts).unwrap()
        );
        JobFacts::from_json(&text).unwrap()
    }

    fn evidence(signatures: &[&str]) -> Evidence {
        let mut text = String::from(
            r#"{ "captures": { "old": { "scan": "A" }, "new": { "scan": "B" },
                "old-reading": { "reading": { "1.8.0": "1" } },
                "new-reading": { "reading": { "1.8.0": "0" } }"#,
        );
        for capture in signatures {
            text.push_str(", \"");
            text.push_str(capture);
            text.push_str(r#"": { "signature": { "digest": "sha256:cc" } }"#);
        }
        text.push_str("} }");
        Evidence::from_json(&text).unwrap()
    }

    fn shorts(facts: &JobFacts, evidence: &Evidence) -> Vec<String> {
        let answer = complete(&catalog(), &id("abnahme"), facts, evidence).unwrap();
        assert_eq!(answer.complete, answer.items.is_empty());
        answer.items.iter().map(UnmetItem::short).collect()
    }

    #[test]
    fn a_signature_is_met_by_being_there() {
        let both = evidence(&["signature", "second"]);
        assert!(shorts(&facts(&[]), &both).is_empty());
        assert_eq!(
            shorts(&facts(&[]), &evidence(&[])),
            ["customer/signature: missing", "customer/second: missing"]
        );
        let answer = complete(
            &catalog(),
            &id("abnahme"),
            &facts(&[]),
            &evidence(&["second"]),
        );
        assert_eq!(
            answer.unwrap().items[0].sentence,
            "Unterschrift: \u{201A}Unterschrift des Kunden\u{2018} fehlt."
        );
    }

    #[test]
    fn a_signature_is_waived_only_by_the_visit_fact_it_names() {
        let one = evidence(&["second"]);
        assert_eq!(shorts(&facts(&[]), &one), ["customer/signature: missing"]);
        assert!(shorts(&facts(&["nobody-present"]), &one).is_empty());
        assert_eq!(
            shorts(&facts(&["dog-present"]), &one),
            ["customer/signature: missing"]
        );
        // A signature without `unless` is waived by nothing.
        assert_eq!(
            shorts(&facts(&["nobody-present"]), &evidence(&[])),
            ["customer/second: missing"]
        );
    }

    #[test]
    fn evidence_of_another_kind_is_no_signature() {
        let mut wrong = evidence(&["signature"]);
        wrong
            .captures
            .insert(id("second"), Captured::Choice("yes".to_owned()));
        assert_eq!(shorts(&facts(&[]), &wrong), ["customer/second: missing"]);
    }
}
