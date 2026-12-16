//! The content version: a hash over a canonical encoding of the compiled model.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use super::model::{CaptureKind, Fact, JobType, NachweisKind, Requirement, ResultField, Version};
use crate::ids::{Id, RuleId};

/// Length-prefixed fields, so no two models share an encoding.
#[derive(Default)]
pub(crate) struct Canonical(Vec<u8>);

impl Canonical {
    pub(crate) fn count(&mut self, n: usize) {
        self.0
            .extend_from_slice(&u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes());
    }

    pub(crate) fn text(&mut self, s: &str) {
        self.count(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }

    fn optional(&mut self, s: Option<&str>) {
        match s {
            Some(s) => {
                self.0.push(1);
                self.text(s);
            }
            None => self.0.push(0),
        }
    }

    pub(crate) fn ids(&mut self, ids: &[Id]) {
        self.count(ids.len());
        for id in ids {
            self.text(id.as_str());
        }
    }

    /// `sha256:<hex>` over everything written.
    pub(crate) fn finish(self) -> Version {
        let mut out = String::from("sha256:");
        for byte in Sha256::digest(&self.0) {
            let _ = write!(out, "{byte:02x}");
        }
        Version(out)
    }

    fn requirements(&mut self, list: &[Requirement]) {
        self.count(list.len());
        for r in list {
            self.text(r.nachweis.as_str());
            self.optional(r.scope.as_ref().map(Id::as_str));
        }
    }

    fn capture_kind(&mut self, kind: &CaptureKind) {
        self.text(kind.name());
        match kind {
            CaptureKind::Text | CaptureKind::Opaque => {}
            CaptureKind::Scan { expect } => self.optional(expect.map(Fact::as_str)),
            CaptureKind::Reading { per } => self.text(per.as_str()),
            CaptureKind::Photo { checks } => {
                self.count(checks.len());
                for c in checks {
                    self.text(c.as_str());
                }
            }
            CaptureKind::Signature { unless } => self.optional(unless.as_ref().map(Id::as_str)),
            CaptureKind::Choice { options } => {
                self.count(options.len());
                for o in options {
                    self.text(o.id.as_str());
                    self.text(&o.label);
                }
            }
        }
    }
}

/// `sha256:<hex>` over everything a catalogue decides with; golden tests are not part
/// of it, so a changed test does not re-version the rules.
pub(crate) fn of(
    name: &str,
    kinds: &BTreeMap<Id, NachweisKind>,
    jobs: &BTreeMap<Id, JobType>,
    sharp_threshold: u32,
) -> Version {
    let mut c = Canonical::default();
    c.text("fieldlink-catalogue-1");
    c.text(name);
    c.count(usize::try_from(sharp_threshold).unwrap_or(usize::MAX));
    c.count(kinds.len());
    for kind in kinds.values() {
        c.text(kind.id.as_str());
        c.text(kind.subject.as_str());
        c.text(&kind.label);
        c.ids(&kind.scopes);
        c.optional(kind.rule.as_ref().map(RuleId::as_str));
    }
    c.count(jobs.len());
    for job in jobs.values() {
        c.text(job.id.as_str());
        c.text(&job.name);
        c.requirements(&job.requires_firm);
        c.requirements(&job.requires_person);
        c.count(job.steps.len());
        for step in &job.steps {
            c.text(step.id.as_str());
            c.text(&step.label);
            c.count(step.captures.len());
            for capture in &step.captures {
                c.text(capture.id.as_str());
                c.text(&capture.label);
                c.capture_kind(&capture.kind);
                c.optional(capture.fills.map(ResultField::as_str));
            }
        }
        c.text(&job.result);
        if job.profile().id != super::profile::LEGACY.id {
            let policy = job.profile();
            c.text(policy.id);
            c.text(match policy.location {
                super::LocationMode::Address => "address",
                super::LocationMode::SiteRef => "site-ref",
            });
            for enabled in [
                policy.customer_required,
                policy.assets_required,
                policy.meter_fields,
                policy.online_start,
            ] {
                c.count(usize::from(enabled));
            }
            c.count(policy.allowed_outcomes.len());
            for outcome in policy.allowed_outcomes {
                c.text(outcome.as_str());
            }
            if let Some(projections) = super::projections(&job.result) {
                c.count(projections.len());
                for p in projections {
                    c.text(p.field.as_str());
                    c.text(p.key);
                    match p.op {
                        super::ProjectionOp::Text => c.text("text-80.v1"),
                        super::ProjectionOp::Observations => {
                            c.text("text-choice-observations.v1");
                            c.count(super::profile::MAX_OBSERVATIONS);
                        }
                        super::ProjectionOp::Choice(codes) => {
                            c.text("choice.v1");
                            c.count(codes.len());
                            for code in codes {
                                c.text(code);
                            }
                        }
                        super::ProjectionOp::SignedRecord { digest_key } => {
                            c.text("commissioning-record-4096.v1");
                            c.text(digest_key);
                        }
                    }
                }
            }
            if let Some(digest) = super::profile::schema_digest(&job.result) {
                c.text(digest);
            }
        }
        c.count(usize::from(job.attempts));
        c.ids(&job.prices);
        c.text(job.price_for.accepted.as_str());
        c.optional(job.price_for.failed_visit.as_ref().map(Id::as_str));
        c.text(job.retention.as_str());
        c.count(job.registers.len());
        for register in &job.registers {
            c.text(&register.code);
            c.text(register.unit.as_str());
        }
        c.text(job.appointment.policy.as_str());
        c.count(usize::from(job.appointment.policy.window()));
        c.count(usize::from(job.appointment.policy.lead_days().unwrap_or(0)));
        c.optional(job.appointment.rule.as_ref().map(RuleId::as_str));
    }
    c.finish()
}
