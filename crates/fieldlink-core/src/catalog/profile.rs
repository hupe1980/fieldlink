//! Reviewed input policies and local projection contracts.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;

use super::{DEVICE_CHANGE_V1, ResultField};
use crate::visit::Outcome;

/// How the Auftraggeber locates this work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationMode {
    /// A physical postal address.
    Address,
    /// A reference resolved by an authorised framework.
    SiteRef,
}

/// Immutable intake, field-start and terminal-outcome policy.
#[derive(Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent intake and field-start policy switches."
)]
pub struct JobProfile {
    /// Versioned policy identifier.
    pub id: &'static str,
    /// The required location input.
    pub location: LocationMode,
    /// Whether intake includes a named customer.
    pub customer_required: bool,
    /// Whether the job must name at least one asset.
    pub assets_required: bool,
    /// Whether meter-specific input is accepted.
    pub meter_fields: bool,
    /// Whether field work requires an online start.
    pub online_start: bool,
    /// Endings that are applicable to the work.
    pub allowed_outcomes: &'static [Outcome],
}

pub(super) static LEGACY: JobProfile = JobProfile {
    id: "meter-address.v1",
    location: LocationMode::Address,
    customer_required: true,
    assets_required: false,
    meter_fields: true,
    online_start: false,
    allowed_outcomes: &Outcome::ALL,
};

static ADDRESS_WORK: JobProfile = JobProfile {
    id: "address-work.v1",
    location: LocationMode::Address,
    customer_required: false,
    assets_required: true,
    meter_fields: false,
    online_start: false,
    allowed_outcomes: &[Outcome::Aborted],
};

static POSTAL_WORK: JobProfile = JobProfile {
    id: "postal-work.v1",
    assets_required: false,
    ..ADDRESS_WORK
};

static AUTHORISED_SITE: JobProfile = JobProfile {
    id: "authorised-site.v1",
    location: LocationMode::SiteRef,
    online_start: true,
    ..ADDRESS_WORK
};

/// Work at one device the client knows by its number, with no name to call for.
static DEVICE_WORK: JobProfile = JobProfile {
    id: "device-work.v1",
    customer_required: false,
    ..LEGACY
};

pub(super) fn input_policy(id: &str) -> Option<&'static JobProfile> {
    [
        &LEGACY,
        &DEVICE_WORK,
        &ADDRESS_WORK,
        &AUTHORISED_SITE,
        &POSTAL_WORK,
    ]
    .into_iter()
    .find(|p| p.id == id)
}

pub(crate) const MAX_OBSERVATIONS: usize = 32;
pub(crate) const WORK_REPORT: &str = "work-report.v1";
pub(crate) const REPAIR: &str = "repair.v1";
pub(crate) const COMMISSIONING: &str = "commissioning.v1";

/// Exact release bytes bound to each reviewed contract; compact enough to pin in the field app.
pub(super) fn schema_digest(shape: &str) -> Option<&'static str> {
    match shape {
        WORK_REPORT => {
            Some("sha256:578aa4c5633032a30fc746abc0ca7efe0d7dfc2bbbea91badf1e323c26236b14")
        }
        DEVICE_CHANGE_V1 => {
            Some("sha256:17a766e7ff245586c6de6111c1ca454b3c4569a18c2facae083132e3599c09d8")
        }
        REPAIR => Some("sha256:26985490bf7f319564955f9bf717caa0ff2fd35af0831fa9b2383d556466a52d"),
        COMMISSIONING => {
            Some("sha256:7299c01e964440fd2c4d82456e124b7a159a67d54da5d9360ee1f324c13ed365")
        }
        _ => None,
    }
}

/// Locates only immutable resources shipped with this build.
pub fn schema_for(shape: &str) -> Option<&'static str> {
    let schema = match shape {
        WORK_REPORT => Some(include_str!("../../schemas/results/work-report.v1.json")),
        DEVICE_CHANGE_V1 => Some(include_str!("../../schemas/results/device-change.v1.json")),
        REPAIR => Some(include_str!("../../schemas/results/repair.v1.json")),
        COMMISSIONING => Some(include_str!("../../schemas/results/commissioning.v1.json")),
        _ => None,
    }?;
    (Some(crate::settle::digest(schema.as_bytes()).as_str()) == schema_digest(shape))
        .then_some(schema)
}

#[derive(Clone, Copy)]
pub(crate) enum ProjectionOp {
    Observations,
    Text,
    Choice(&'static [&'static str]),
    SignedRecord { digest_key: &'static str },
}

pub(crate) struct Projection {
    pub(crate) field: ResultField,
    pub(crate) key: &'static str,
    pub(crate) op: ProjectionOp,
}

pub(crate) fn projections(shape: &str) -> Option<&'static [Projection]> {
    match shape {
        WORK_REPORT => Some(&[Projection {
            field: ResultField::Observation,
            key: "observations",
            op: ProjectionOp::Observations,
        }]),
        REPAIR => Some(&[
            Projection {
                field: ResultField::OutcomeCode,
                key: "outcome_code",
                op: ProjectionOp::Choice(&["service-restored", "follow-up-required"]),
            },
            Projection {
                field: ResultField::TestReference,
                key: "test_reference",
                op: ProjectionOp::Text,
            },
        ]),
        COMMISSIONING => Some(&[Projection {
            field: ResultField::Record,
            key: "record_b64",
            op: ProjectionOp::SignedRecord {
                digest_key: "record_sha256",
            },
        }]),
        _ => None,
    }
}

pub(crate) fn fields(shape: &str) -> (&'static [ResultField], &'static [ResultField]) {
    use ResultField::{OutcomeCode, Record, TestReference};
    match shape {
        WORK_REPORT => (&[ResultField::Observation], &[ResultField::Observation]),
        REPAIR => (&[OutcomeCode, TestReference], &[OutcomeCode, TestReference]),
        COMMISSIONING => (&[Record], &[Record]),
        _ => (&ResultField::DEVICE_CHANGE, &ResultField::REQUIRED),
    }
}

/// True for a printable reference of at most 80 UTF-8 bytes.
pub fn valid_text(value: &str) -> bool {
    value.len() <= 80 && !value.trim().is_empty() && !value.chars().any(char::is_control)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedRecord {
    payload_b64: String,
    signature_b64: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommissioningPayload {
    unit: String,
    state: CommissioningState,
    counter: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum CommissioningState {
    Commissioned,
}

fn object<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Option<T> {
    // Serde also accepts a struct as a positional sequence; our signed wire contract requires keys.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

pub(crate) fn opaque_bytes(record: &str) -> Option<Vec<u8>> {
    if record.len() > 5464 || record.is_empty() {
        return None;
    }
    let bytes = STANDARD.decode(record).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    // Deserialize directly to reject duplicate or extra fields at both boundaries.
    let envelope: SignedRecord = object(&bytes)?;
    let signature = STANDARD.decode(envelope.signature_b64).ok()?;
    if signature.len() != 64 {
        return None;
    }
    let payload = STANDARD.decode(envelope.payload_b64).ok()?;
    let CommissioningPayload {
        unit,
        state: CommissioningState::Commissioned,
        counter: _counter,
    } = object(&payload)?;
    let asset_id = (1..=64).contains(&unit.len())
        && unit
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    asset_id.then_some(bytes)
}

/// Checks the commissioning record's closed structure; the receiver authenticates its signature.
pub fn valid_opaque(record: &str) -> bool {
    opaque_bytes(record).is_some()
}
