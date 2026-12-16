//! The compiled catalogue. Maps are ordered; lists keep the catalogue's order.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::evidence::Register;
use crate::golden::GoldenTest;
use crate::ids::{Id, RuleId};

/// A compiled catalogue. Only [`compile`](crate::compile) builds one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub(crate) name: String,
    pub(crate) nachweis_kinds: BTreeMap<Id, NachweisKind>,
    pub(crate) jobs: BTreeMap<Id, JobType>,
    pub(crate) sharp_threshold: u32,
    pub(crate) golden: Vec<GoldenTest>,
    pub(crate) version: Version,
}

impl Catalog {
    /// The catalogue's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The declared Nachweis kinds by id.
    pub fn nachweis_kinds(&self) -> &BTreeMap<Id, NachweisKind> {
        &self.nachweis_kinds
    }

    /// The job types by id.
    pub fn jobs(&self) -> &BTreeMap<Id, JobType> {
        &self.jobs
    }

    /// The job type of this id.
    pub fn job(&self, id: &Id) -> Option<&JobType> {
        self.jobs.get(id)
    }

    /// The least measure a photo needs to pass the check `sharp`.
    pub fn sharp_threshold(&self) -> u32 {
        self.sharp_threshold
    }

    /// The golden tests, ordered by name.
    pub fn golden(&self) -> &[GoldenTest] {
        &self.golden
    }

    /// The version derived from the content.
    pub fn version(&self) -> &Version {
        &self.version
    }
}

/// A content version, of a catalogue or of a framework: `sha256:` and 64 hex digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Version(pub(crate) String);

impl Version {
    /// `sha256:<64 hex>`.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first twelve hex digits, for a line a person reads.
    pub fn short(&self) -> &str {
        let hex = self.0.strip_prefix("sha256:").unwrap_or(&self.0);
        hex.get(..12).unwrap_or(hex)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whom a Nachweis is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Subject {
    /// The partner firm.
    Firm,
    /// The person doing the work.
    Person,
}

impl Subject {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Firm => "firm",
            Self::Person => "person",
        }
    }
}

/// A kind of proof a firm or a person can hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NachweisKind {
    /// The kind's id.
    pub id: Id,
    /// Whom the proof is about.
    pub subject: Subject,
    /// The German label.
    pub label: String,
    /// The scopes a record of this kind can carry.
    pub scopes: Vec<Id>,
    /// The paragraph that requires the proof.
    pub rule: Option<RuleId>,
}

/// A job type: who may do it, what is captured, and what follows from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobType {
    /// The job type's id, the stem of its file.
    pub id: Id,
    /// The German name.
    pub name: String,
    /// What the firm must hold.
    pub requires_firm: Vec<Requirement>,
    /// What the person must hold.
    pub requires_person: Vec<Requirement>,
    /// The steps in the order a Monteur meets them.
    pub steps: Vec<Step>,
    /// The name of the result shape, one of [`RESULT_SHAPES`].
    pub result: String,
    pub(crate) profile: &'static super::JobProfile,
    /// The failed visit that ends a job of this type.
    pub attempts: u8,
    /// The price items.
    pub prices: Vec<Id>,
    /// Which price item an accepted job and a paid failed visit earn.
    pub price_for: crate::owed::PriceRoles,
    /// The retention class.
    pub retention: Retention,
    /// The registers of a job that names none.
    pub registers: Vec<Register>,
    /// How its appointment comes about.
    pub appointment: crate::appointment::AppointmentPolicy,
}

/// One required Nachweis, optionally with a scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Requirement {
    /// The required kind.
    pub nachweis: Id,
    /// The scope a record must carry.
    pub scope: Option<Id>,
}

/// One step of a visit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    /// The step's id.
    pub id: Id,
    /// The German label.
    pub label: String,
    /// What is recorded in this step.
    pub captures: Vec<Capture>,
}

/// One thing a Monteur records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capture {
    /// The capture's id, unique in its job type.
    pub id: Id,
    /// The German label.
    pub label: String,
    /// What kind of record it is.
    #[serde(flatten)]
    pub kind: CaptureKind,
    /// The field of the result this capture fills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fills: Option<ResultField>,
}

/// The least measure of a sharp photo when a catalogue states none.
pub const DEFAULT_SHARP_THRESHOLD: u32 = 100;
/// The largest threshold a catalogue may state.
pub const MAX_SHARP_THRESHOLD: u32 = 100_000;
/// The failed visit that ends a job when its type states none.
pub const DEFAULT_ATTEMPTS: u8 = 1;
/// The most failed visits a job type may allow.
pub const MAX_ATTEMPTS: u8 = 9;

/// The result shape of a device exchange.
pub const DEVICE_CHANGE_V1: &str = "device-change.v1";
/// The result shapes a job type can name.
pub const RESULT_SHAPES: [&str; 4] = [
    DEVICE_CHANGE_V1,
    super::profile::REPAIR,
    super::profile::COMMISSIONING,
    super::profile::WORK_REPORT,
];

/// A field of the result that a capture fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResultField {
    /// The removed device's serial.
    OldSerial,
    /// The removed device's readings.
    OldReadings,
    /// The removed device's photo.
    OldPhoto,
    /// The installed device's serial.
    NewSerial,
    /// The installed device's readings.
    NewReadings,
    /// The installed device's photo.
    NewPhoto,
    /// The installed device's own number, such as the one of DIN 43863-5.
    NewNumber,
    /// The installed device's type approval.
    NewApproval,
    /// The year of the metrology marking on the installed device.
    NewMarkingYear,
    /// The state of the seals.
    Seals,
    /// A reviewed completion code.
    OutcomeCode,
    /// An external test reference.
    TestReference,
    /// An opaque signed record and its byte digest.
    Record,
    /// One explicitly shared named observation.
    Observation,
}

impl ResultField {
    /// Every field, in the order of the result.
    pub const ALL: [Self; 14] = [
        Self::OldSerial,
        Self::OldReadings,
        Self::OldPhoto,
        Self::NewSerial,
        Self::NewReadings,
        Self::NewPhoto,
        Self::NewNumber,
        Self::NewApproval,
        Self::NewMarkingYear,
        Self::Seals,
        Self::OutcomeCode,
        Self::TestReference,
        Self::Record,
        Self::Observation,
    ];

    /// All device-exchange fields, including optional captures.
    pub const DEVICE_CHANGE: [Self; 10] = [
        Self::OldSerial,
        Self::OldReadings,
        Self::OldPhoto,
        Self::NewSerial,
        Self::NewReadings,
        Self::NewPhoto,
        Self::NewNumber,
        Self::NewApproval,
        Self::NewMarkingYear,
        Self::Seals,
    ];

    /// Required fields of the device-exchange result.
    pub const REQUIRED: [Self; 4] = [
        Self::OldSerial,
        Self::OldReadings,
        Self::NewSerial,
        Self::NewReadings,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OldSerial => "old.serial",
            Self::OldReadings => "old.readings",
            Self::OldPhoto => "old.photo",
            Self::NewSerial => "new.serial",
            Self::NewReadings => "new.readings",
            Self::NewPhoto => "new.photo",
            Self::NewNumber => "new.number",
            Self::NewApproval => "new.approval",
            Self::NewMarkingYear => "new.marking_year",
            Self::Seals => "seals",
            Self::OutcomeCode => "data.outcome_code",
            Self::TestReference => "data.test_reference",
            Self::Record => "data.record_b64",
            Self::Observation => "data.observations",
        }
    }

    /// The field of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.as_str() == text)
    }

    /// Whether a primitive can populate this output.
    pub fn accepts(self, kind: &str) -> bool {
        match self {
            Self::Observation => matches!(kind, "text" | "choice"),
            _ => self.kind() == kind,
        }
    }

    /// The expected capture kind, or the allowed alternatives.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::OldSerial | Self::NewSerial => "scan",
            Self::OldReadings | Self::NewReadings => "reading",
            Self::OldPhoto | Self::NewPhoto => "photo",
            Self::Seals | Self::OutcomeCode => "choice",
            Self::NewNumber | Self::NewApproval | Self::NewMarkingYear | Self::TestReference => {
                "text"
            }
            Self::Record => "opaque",
            Self::Observation => "text / choice",
        }
    }
}

impl Serialize for ResultField {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl JobType {
    /// The policy compiled and pinned with this job type.
    pub fn profile(&self) -> &'static super::JobProfile {
        self.profile
    }

    /// Whether this capture may appear in a recipient's evidence or archive.
    pub fn exposes_capture(&self, capture: &Capture) -> bool {
        capture.fills.is_some()
            || (self.profile.meter_fields
                && !matches!(capture.kind, CaptureKind::Text | CaptureKind::Opaque))
    }

    /// The first capture that fills `field`, with its step.
    pub fn filler(&self, field: ResultField) -> Option<(&Step, &Capture)> {
        self.steps.iter().find_map(|step| {
            step.captures
                .iter()
                .find(|capture| capture.fills == Some(field))
                .map(|capture| (step, capture))
        })
    }

    /// Every capture with its step, in the order a Monteur meets them.
    pub fn captures(&self) -> impl Iterator<Item = (&Step, &Capture)> {
        self.steps
            .iter()
            .flat_map(|step| step.captures.iter().map(move |capture| (step, capture)))
    }
}

/// The kinds of capture, each with what it is checked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CaptureKind {
    /// A short external reference.
    Text,
    /// A bounded device-signed commissioning record.
    Opaque,
    /// A scanned code, optionally compared with a fact of the job.
    Scan {
        /// The fact the scan must equal.
        expect: Option<Fact>,
    },
    /// A reading for each unit the job names.
    Reading {
        /// What there is one reading for.
        per: Per,
    },
    /// A photo with the checks the capturing app must have passed.
    Photo {
        /// The required checks.
        checks: Vec<Check>,
    },
    /// A signature, not required when a visit fact is set.
    Signature {
        /// The visit fact that waives the signature.
        unless: Option<Id>,
    },
    /// One of the stated options.
    Choice {
        /// The options, at least two.
        options: Vec<ChoiceOption>,
    },
}

impl CaptureKind {
    /// The wire value of the kind.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Opaque => "opaque",
            Self::Scan { .. } => "scan",
            Self::Reading { .. } => "reading",
            Self::Photo { .. } => "photo",
            Self::Signature { .. } => "signature",
            Self::Choice { .. } => "choice",
        }
    }
}

/// One option of a choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChoiceOption {
    /// The option's id.
    pub id: Id,
    /// The German label.
    pub label: String,
}

/// A fact of the job a scan can be compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Fact {
    /// The serial of the device the job is about.
    #[serde(rename = "device.serial")]
    DeviceSerial,
}

impl Fact {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeviceSerial => "device.serial",
        }
    }
}

/// What a reading is taken once for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Per {
    /// Each register of the device.
    Register,
}

impl Per {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
        }
    }
}

/// A check the capturing app runs on a photo; the vocabulary is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    /// The photo is sharp enough to read.
    Sharp,
}

impl Check {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
        }
    }
}

/// How long a job's record is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Retention {
    /// Work on a measuring device: five years, the most § 31 Abs. 2 Nr. 4 MessEG asks
    /// of the Verwender (three months past the Eichfrist, at most five years); the
    /// Eichfrist is the Verwender's to know, so the record keeps the maximum.
    #[serde(rename = "messgeraet-5")]
    Messgeraet5,
    /// A work: two years, the limitation of § 634a Abs. 1 Nr. 1 BGB.
    #[serde(rename = "werk-2")]
    Werk2,
    /// A building work: five years, the limitation of § 634a Abs. 1 Nr. 2 BGB.
    #[serde(rename = "bauwerk-5")]
    Bauwerk5,
}

impl Retention {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Messgeraet5 => "messgeraet-5",
            Self::Werk2 => "werk-2",
            Self::Bauwerk5 => "bauwerk-5",
        }
    }
}
