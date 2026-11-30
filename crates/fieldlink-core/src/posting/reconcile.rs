//! Correlate exact visit revisions with independently recorded reference actions.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{MappingField, check_fields};

/// The target that interprets one profile's results.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    /// Catalogue job type.
    pub profile: String,
    /// Content digest of the admitted catalogue.
    pub catalog_version: String,
    /// Published result shape.
    pub shape: String,
    /// Digest of the published result schema.
    pub schema_digest: String,
    /// Reference receiver identity.
    pub receiver: String,
    /// Receiver environment.
    pub environment: String,
    /// Target business operation.
    pub action: String,
    /// Mapping version.
    pub version: String,
}

impl Scope {
    /// Require an explicit value for every target identity component.
    pub fn is_complete(&self) -> bool {
        [
            &self.profile,
            &self.catalog_version,
            &self.shape,
            &self.schema_digest,
            &self.receiver,
            &self.environment,
            &self.action,
            &self.version,
        ]
        .iter()
        .all(|s| !s.trim().is_empty())
    }
}

/// One private record exported by a reference receiver.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// Target mapping identity.
    pub scope: Scope,
    /// Deployment source of the notification.
    pub source: String,
    /// Immutable job identifier.
    pub job_id: String,
    /// Immutable visit identifier.
    pub visit_id: String,
    /// Digest of the exact result bytes.
    pub digest: String,
    /// Opaque receiver record reference.
    pub record: String,
    /// Observed receiver outcome.
    pub status: Action,
    /// Independently recorded target fields.
    pub fields: Value,
    /// Receiver record explicitly replaced by this action.
    pub corrects: Option<String>,
}

/// A receiver can explicitly record an action, a refusal or a failed visit without change.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// Action applied by the reference receiver.
    Applied,
    /// Receiver declined the result.
    Rejected,
    /// Failure recorded without a successful business action.
    NoChange,
}

/// Safe, machine-readable outcome of a case.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Reference action confirmed.
    Applied,
    /// Prior action explicitly replaced.
    Corrected,
    /// A failed visit received its declared no-change response.
    NoChange,
    /// Receiver declined the revision.
    Rejected,
    /// Independent business evidence is outstanding.
    Pending,
    /// Available bytes do not match the declared digest.
    StaleRevision,
    /// Historical result bytes are unavailable.
    MissingRevision,
    /// Evidence belongs to a different scope or job.
    ScopeMismatch,
    /// Intake or catalogue validation failed.
    InvalidJob,
    /// Stored result violates its shape.
    InvalidResult,
    /// Notification does not identify this revision.
    InvalidEvent,
    /// Observed target fields disagree with the result.
    FieldMismatch,
    /// Evidence contains conflicting identities or business outcomes.
    Conflict,
    /// The preceding revision or action is unaccounted for.
    UnresolvedCorrection,
}

impl Verdict {
    /// Whether the reference receiver corroborated its declared outcome.
    pub fn passed(self) -> bool {
        matches!(self, Self::Applied | Self::Corrected | Self::NoChange)
    }
}

/// Check the receipt against the exact scope and mapped result before crediting an action.
pub struct Revision<'a> {
    /// Target mapping identity.
    pub scope: &'a Scope,
    /// Deployment source of the notification.
    pub source: &'a str,
    /// Immutable job identifier.
    pub job_id: &'a str,
    /// Immutable visit identifier.
    pub visit_id: &'a str,
    /// Digest of the exact result bytes.
    pub digest: &'a str,
    /// Schema-validated result document.
    pub result: &'a Value,
}

impl Revision<'_> {
    /// Verify the fields and any reference to the action replaced by this revision.
    pub fn observe(
        &self,
        observation: &Observation,
        fields: &[MappingField],
        prior_record: Option<&str>,
    ) -> (Verdict, Vec<usize>) {
        if &observation.scope != self.scope
            || observation.source != self.source
            || observation.job_id != self.job_id
            || observation.visit_id != self.visit_id
            || observation.digest != self.digest
            || observation.record.trim().is_empty()
        {
            return (Verdict::ScopeMismatch, vec![]);
        }
        let mismatches = check_fields(fields, self.result, &observation.fields);
        if !mismatches.is_empty() {
            return (Verdict::FieldMismatch, mismatches);
        }
        if observation.corrects.as_deref() != prior_record {
            return (Verdict::UnresolvedCorrection, vec![]);
        }
        let failed = self.result["outcome"] == "failed";
        let verdict = match (observation.status, prior_record, failed) {
            (Action::Rejected, None, _) => Verdict::Rejected,
            (Action::Rejected, Some(_), _) => Verdict::UnresolvedCorrection,
            (Action::NoChange, _, true) => Verdict::NoChange,
            (Action::Applied, Some(_), false) => Verdict::Corrected,
            (Action::Applied, None, false) => Verdict::Applied,
            _ => Verdict::Conflict,
        };
        (verdict, mismatches)
    }
}

/// A case sharing an immutable identity with another case must fail on both sides.
#[derive(Default)]
pub struct Identities {
    owners: BTreeMap<Vec<String>, (usize, String)>,
    conflicts: BTreeSet<usize>,
}

impl Identities {
    /// Returns false for an identical replay; inconsistent reuse marks the owners as conflicted.
    pub fn register(&mut self, key: &[&str], case: usize, fingerprint: &str) -> bool {
        let key = key.iter().map(|s| (*s).to_owned()).collect();
        match self.owners.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((case, fingerprint.to_owned()));
                true
            }
            std::collections::btree_map::Entry::Occupied(entry) => {
                let (owner, original) = entry.get();
                if *owner != case || original != fingerprint {
                    self.conflicts.extend([*owner, case]);
                }
                false
            }
        }
    }
    /// The cases whose identities were reused inconsistently.
    pub fn conflicts(&self) -> &BTreeSet<usize> {
        &self.conflicts
    }
}
