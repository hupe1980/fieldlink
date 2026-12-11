//! Builds the typed result selected by the catalogue when a job is submitted or fails.

use std::collections::BTreeMap;

use serde::Serialize;

pub use crate::catalog::schema_for;

use crate::catalog::{
    CaptureKind, DEVICE_CHANGE_V1, JobType, Projection, ProjectionOp, ResultField,
};
use crate::complete::MarkCode;
use crate::evidence::{Register, Unit};
use crate::explain::{self, Refusal};
use crate::ids::Id;
use crate::scan;
use crate::visit::{KeepReason, Outcome, OutcomeReason, Party};

/// How a serial came to be: read by the camera or typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Entered {
    /// A code was read.
    Scanned,
    /// The text was typed.
    Typed,
}

impl Entered {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scanned => "scanned",
            Self::Typed => "typed",
        }
    }

    /// The value of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Scanned, Self::Typed]
            .into_iter()
            .find(|entered| entered.as_str() == text)
    }
}

/// Why a photo that is not sharp was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The reason chosen on site.
    pub reason: KeepReason,
    /// The note, for a reason that needs one.
    pub note: Option<String>,
}

/// One capture of the submitted visit, with what the service knows about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultCapture {
    /// A short external reference as entered.
    Text(String),
    /// The base64-encoded original bytes of a signed device record.
    Opaque(String),
    /// A scan as it was read or typed.
    Scan {
        /// The content, byte for byte.
        raw: String,
        /// How it came to be.
        entered: Entered,
    },
    /// The reading of each register, as typed.
    Reading(BTreeMap<String, String>),
    /// A stored photo with its measure.
    Photo {
        /// The digest of the stored bytes.
        digest: String,
        /// The measure the service took.
        sharpness: u32,
        /// The threshold the measure was held against.
        threshold: u32,
        /// Why it was kept although not sharp.
        kept: Option<Kept>,
    },
    /// The chosen option.
    Choice(String),
}

/// The job a result is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultJob {
    /// The job's id.
    pub id: String,
    /// The client's reference, byte for byte.
    pub reference: String,
    /// The client's asset identifiers, byte for byte.
    pub assets: Vec<String>,
    /// The catalogue version the visit was decided under.
    pub catalog_version: String,
    /// The job's registers, in the job's order.
    pub registers: Vec<Register>,
}

/// The visit whose evidence was accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedVisit {
    /// The visit's id.
    pub id: String,
    /// Which visit of the job it is, from 1.
    pub attempt: u8,
    /// When it began, RFC 3339 UTC.
    pub started_at: String,
    /// When its submission was accepted, RFC 3339 UTC.
    pub ended_at: String,
    /// When the phone says it finished, RFC 3339 UTC, if it said.
    pub finished_at: Option<String>,
    /// The firm's id.
    pub firm_id: String,
    /// The firm's name.
    pub firm_name: String,
    /// The id of the person who did the work.
    pub person_id: String,
    /// What was recorded, by capture.
    pub captures: BTreeMap<Id, ResultCapture>,
}

/// A visit that ended with an outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedVisit {
    /// Which visit of the job it was, from 1.
    pub attempt: u8,
    /// When it ended, RFC 3339 UTC.
    pub ended_at: String,
    /// When the phone says it ended, RFC 3339 UTC, if it said.
    pub finished_at: Option<String>,
    /// The outcome.
    pub outcome: Outcome,
    /// Its reason.
    pub reason: Option<OutcomeReason>,
    /// Who is responsible.
    pub party: Party,
    /// The digest of the outcome's photo.
    pub photo: Option<String>,
    /// What the Monteur wrote.
    pub note: Option<String>,
}

/// Everything a result is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultInput {
    /// The job.
    pub job: ResultJob,
    /// The submitted visit; `None` for a job that failed.
    pub submitted: Option<SubmittedVisit>,
    /// Every failed visit of the job, oldest first.
    pub failed_visits: Vec<FailedVisit>,
}

/// A code with its German label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Labelled {
    /// The stable code.
    pub code: &'static str,
    /// The German label.
    pub label: &'static str,
}

impl From<Outcome> for Labelled {
    fn from(outcome: Outcome) -> Self {
        Self {
            code: outcome.as_str(),
            label: outcome.label(),
        }
    }
}

impl From<OutcomeReason> for Labelled {
    fn from(reason: OutcomeReason) -> Self {
        Self {
            code: reason.as_str(),
            label: reason.label(),
        }
    }
}

impl From<Party> for Labelled {
    fn from(party: Party) -> Self {
        Self {
            code: party.as_str(),
            label: party.label(),
        }
    }
}

/// Whether the work was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultOutcome {
    /// A visit was submitted.
    Done,
    /// The job failed.
    Failed,
}

/// `job` of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobPart {
    /// The job's id.
    pub id: String,
    /// The client's reference.
    pub reference: String,
    /// The client's asset identifiers.
    pub assets: Vec<String>,
    /// The job type.
    #[serde(rename = "type")]
    pub job_type: String,
    /// The catalogue version the visit was decided under.
    pub catalog_version: String,
}

/// `visit.firm` of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirmPart {
    /// The firm's id.
    pub id: String,
    /// The firm's name.
    pub name: String,
}

/// `visit.person` of the document: the id, never a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PersonPart {
    /// The person's id in the data directory.
    pub id: String,
}

/// `visit` of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VisitPart {
    /// The visit's id.
    pub id: String,
    /// Which visit of the job it is.
    pub attempt: u8,
    /// When it began.
    pub started_at: String,
    /// When its submission was accepted.
    pub ended_at: String,
    /// When the phone says it finished; absent when it said nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The firm.
    pub firm: FirmPart,
    /// The person.
    pub person: PersonPart,
}

/// `scan` of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanPart {
    /// Exactly what was read or typed.
    pub raw: String,
    /// How it came to be.
    pub entered: Entered,
}

/// One reading of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadingPart {
    /// The client's code of the register.
    pub register: String,
    /// The register's unit.
    pub unit: Unit,
    /// The digits as typed; never a number.
    pub value: String,
}

/// `kept` of a photo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptPart {
    /// The reason's code.
    pub code: &'static str,
    /// The reason's German label.
    pub label: &'static str,
    /// The note.
    pub note: Option<String>,
}

/// `photo` of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhotoPart {
    /// The capture the photo belongs to.
    pub capture: String,
    /// The digest of the stored bytes.
    pub digest: String,
    /// The measure.
    pub sharpness: u32,
    /// The threshold the measure was held against.
    pub threshold: u32,
    /// Whether the measure reached the threshold.
    pub sharp: bool,
    /// Why it was kept although not sharp.
    pub kept: Option<KeptPart>,
}

/// `plate` of the installed device: what the job type asks to be copied from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlatePart {
    /// The device's own number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// Its type approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// The year of its metrology marking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marking_year: Option<String>,
}

/// `old_device` and `new_device` of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DevicePart {
    /// What the comparison used: the label's identification number, or the text
    /// without surrounding blanks.
    pub serial: String,
    /// The scan.
    pub scan: ScanPart,
    /// One reading per register of the job, in the job's order.
    pub readings: Vec<ReadingPart>,
    /// The photo, for a job type that has a capture for it.
    pub photo: Option<PhotoPart>,
    /// The plate, for a job type that has a capture for a part of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<PlatePart>,
}

/// `seals` of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SealsPart {
    /// The chosen option.
    pub option: String,
    /// The option's German label.
    pub label: String,
}

/// One of `marks`: what a person should look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarkPart {
    /// The stable code.
    pub code: &'static str,
    /// The German label.
    pub label: &'static str,
    /// The capture.
    pub capture: String,
}

/// One of `failed_visits`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedVisitPart {
    /// Which visit of the job it was.
    pub attempt: u8,
    /// When it ended.
    pub ended_at: String,
    /// When the phone says it ended; absent when it said nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// The outcome.
    pub outcome: Labelled,
    /// Its reason.
    pub reason: Option<Labelled>,
    /// Who is responsible.
    pub responsible: Labelled,
    /// The digest of the outcome's photo.
    pub photo: Option<String>,
    /// What the Monteur wrote.
    pub note: Option<String>,
}

/// The document `device-change.v1`. Its keys are written in this order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceChange {
    /// Always `device-change.v1`.
    pub shape: &'static str,
    /// Whether the work was done.
    pub outcome: ResultOutcome,
    /// The job.
    pub job: JobPart,
    /// The submitted visit; `null` for a job that failed.
    pub visit: Option<VisitPart>,
    /// The removed device; `null` for a job that failed.
    pub old_device: Option<DevicePart>,
    /// The installed device; `null` for a job that failed.
    pub new_device: Option<DevicePart>,
    /// The state of the seals; `null` without a capture for it or for a job that failed.
    pub seals: Option<SealsPart>,
    /// What a person should look at.
    pub marks: Vec<MarkPart>,
    /// Every failed visit of the job, oldest first.
    pub failed_visits: Vec<FailedVisitPart>,
}

/// The captures of a visit, read by the result field they fill.
struct Filled<'a> {
    job_type: &'a JobType,
    captures: &'a BTreeMap<Id, ResultCapture>,
}

impl<'a> Filled<'a> {
    /// The capture that fills `field` with what was recorded for it.
    fn get(&self, field: ResultField) -> Option<(&'a Id, &'a ResultCapture)> {
        let (_, capture) = self.job_type.filler(field)?;
        self.captures
            .get(&capture.id)
            .map(|recorded| (&capture.id, recorded))
    }

    fn project(
        &self,
        projections: &[Projection],
    ) -> Result<BTreeMap<&'static str, DataValue>, Refusal> {
        let mut data = BTreeMap::new();
        for projection in projections {
            let missing = || Refusal::result_incomplete(projection.field.as_str());
            if matches!(projection.op, ProjectionOp::Observations) {
                data.insert(
                    projection.key,
                    DataValue::Observations(self.observations()?),
                );
                continue;
            }
            let (_, capture) = self.get(projection.field).ok_or_else(missing)?;
            let value = match (projection.op, capture) {
                (ProjectionOp::Text, ResultCapture::Text(value))
                    if crate::catalog::valid_text(value) =>
                {
                    value
                }
                (ProjectionOp::Choice(allowed), ResultCapture::Choice(value))
                    if allowed.contains(&value.as_str()) =>
                {
                    value
                }
                (ProjectionOp::SignedRecord { digest_key }, ResultCapture::Opaque(value)) => {
                    let bytes = crate::catalog::opaque_bytes(value).ok_or_else(missing)?;
                    data.insert(digest_key, DataValue::Text(crate::settle::digest(&bytes)));
                    value
                }
                _ => return Err(missing()),
            };
            data.insert(projection.key, DataValue::Text(value.clone()));
        }
        Ok(data)
    }

    fn observations(&self) -> Result<Vec<Observation>, Refusal> {
        let mut rows = Vec::new();
        for (_, capture) in self
            .job_type
            .captures()
            .filter(|(_, c)| c.fills == Some(ResultField::Observation))
        {
            let missing = || Refusal::result_incomplete(capture.id.as_str());
            let recorded = self.captures.get(&capture.id).ok_or_else(missing)?;
            let value = match (&capture.kind, recorded) {
                (CaptureKind::Text, ResultCapture::Text(value))
                    if crate::catalog::valid_text(value) =>
                {
                    value
                }
                (CaptureKind::Choice { options }, ResultCapture::Choice(value))
                    if options.iter().any(|o| o.id.as_str() == value) =>
                {
                    value
                }
                _ => return Err(missing()),
            };
            rows.push(Observation {
                capture: capture.id.clone(),
                kind: capture.kind.name(),
                value: value.clone(),
            });
        }
        if !(1..=crate::catalog::MAX_OBSERVATIONS).contains(&rows.len()) {
            return Err(Refusal::result_incomplete(
                ResultField::Observation.as_str(),
            ));
        }
        Ok(rows)
    }

    fn photo(&self, field: ResultField) -> Result<Option<PhotoPart>, Refusal> {
        if self.job_type.filler(field).is_none() {
            return Ok(None);
        }
        let Some((
            id,
            ResultCapture::Photo {
                digest,
                sharpness,
                threshold,
                kept,
            },
        )) = self.get(field)
        else {
            return Err(Refusal::result_incomplete(field.as_str()));
        };
        let sharp = sharpness >= threshold;
        // A reason given for a photo that is sharp explains nothing.
        let kept = kept.as_ref().filter(|_| !sharp).map(|kept| KeptPart {
            code: kept.reason.as_str(),
            label: kept.reason.label(),
            note: kept.note.clone(),
        });
        Ok(Some(PhotoPart {
            capture: id.as_str().to_owned(),
            digest: digest.clone(),
            sharpness: *sharpness,
            threshold: *threshold,
            sharp,
            kept,
        }))
    }

    fn device(
        &self,
        registers: &[Register],
        serial: ResultField,
        readings: ResultField,
        photo: ResultField,
    ) -> Result<DevicePart, Refusal> {
        let Some((_, ResultCapture::Scan { raw, entered })) = self.get(serial) else {
            return Err(Refusal::result_incomplete(serial.as_str()));
        };
        let Some((_, ResultCapture::Reading(values))) = self.get(readings) else {
            return Err(Refusal::result_incomplete(readings.as_str()));
        };
        let readings = registers
            .iter()
            .map(|register| {
                let value = values
                    .get(&register.code)
                    .ok_or_else(|| Refusal::result_incomplete(readings.as_str()))?;
                Ok(ReadingPart {
                    register: register.code.clone(),
                    unit: register.unit,
                    value: value.clone(),
                })
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        Ok(DevicePart {
            serial: scan::serial_of(raw).to_owned(),
            scan: ScanPart {
                raw: raw.clone(),
                entered: *entered,
            },
            readings,
            photo: self.photo(photo)?,
            plate: None,
        })
    }

    fn text(&self, field: ResultField) -> Result<Option<String>, Refusal> {
        if self.job_type.filler(field).is_none() {
            return Ok(None);
        }
        match self.get(field) {
            Some((_, ResultCapture::Text(value))) if crate::catalog::valid_text(value) => {
                Ok(Some(value.trim().to_owned()))
            }
            _ => Err(Refusal::result_incomplete(field.as_str())),
        }
    }

    fn plate(&self) -> Result<Option<PlatePart>, Refusal> {
        let plate = PlatePart {
            number: self.text(ResultField::NewNumber)?,
            approval: self.text(ResultField::NewApproval)?,
            marking_year: self.text(ResultField::NewMarkingYear)?,
        };
        let any =
            plate.number.is_some() || plate.approval.is_some() || plate.marking_year.is_some();
        Ok(any.then_some(plate))
    }

    fn seals(&self) -> Result<Option<SealsPart>, Refusal> {
        let field = ResultField::Seals;
        let Some((_, capture)) = self.job_type.filler(field) else {
            return Ok(None);
        };
        let Some((_, ResultCapture::Choice(chosen))) = self.get(field) else {
            return Err(Refusal::result_incomplete(field.as_str()));
        };
        let CaptureKind::Choice { options } = &capture.kind else {
            return Err(Refusal::result_incomplete(field.as_str()));
        };
        let option = options
            .iter()
            .find(|option| option.id.as_str() == chosen)
            .ok_or_else(|| Refusal::result_incomplete(field.as_str()))?;
        Ok(Some(SealsPart {
            option: chosen.clone(),
            label: option.label.clone(),
        }))
    }
}

/// Builds the result of a job of `job_type` from stored rows.
///
/// Refuses a job type of another result shape, and a submitted visit that lacks
/// what its result fields need: the evidence was complete before this is asked, so a
/// refusal here is a defect of the caller.
pub fn device_change(job_type: &JobType, input: &ResultInput) -> Result<DeviceChange, Refusal> {
    if job_type.result != DEVICE_CHANGE_V1 {
        return Err(Refusal::no_result_shape(job_type.id.as_str()));
    }
    let job = JobPart {
        id: input.job.id.clone(),
        reference: input.job.reference.clone(),
        assets: input.job.assets.clone(),
        job_type: job_type.id.as_str().to_owned(),
        catalog_version: input.job.catalog_version.clone(),
    };
    let failed_visits = input
        .failed_visits
        .iter()
        .map(|visit| FailedVisitPart {
            attempt: visit.attempt,
            ended_at: visit.ended_at.clone(),
            finished_at: visit.finished_at.clone(),
            outcome: visit.outcome.into(),
            reason: visit.reason.map(Labelled::from),
            responsible: visit.party.into(),
            photo: visit.photo.clone(),
            note: visit.note.clone(),
        })
        .collect();
    let Some(visit) = &input.submitted else {
        return Ok(DeviceChange {
            shape: DEVICE_CHANGE_V1,
            outcome: ResultOutcome::Failed,
            job,
            visit: None,
            old_device: None,
            new_device: None,
            seals: None,
            marks: Vec::new(),
            failed_visits,
        });
    };
    let filled = Filled {
        job_type,
        captures: &visit.captures,
    };
    let registers = &input.job.registers;
    let old_device = filled.device(
        registers,
        ResultField::OldSerial,
        ResultField::OldReadings,
        ResultField::OldPhoto,
    )?;
    let mut new_device = filled.device(
        registers,
        ResultField::NewSerial,
        ResultField::NewReadings,
        ResultField::NewPhoto,
    )?;
    new_device.plate = filled.plate()?;
    let marks = [&old_device, &new_device]
        .into_iter()
        .filter_map(|device| device.photo.as_ref())
        .filter(|photo| photo.kept.is_some())
        .map(|photo| MarkPart {
            code: MarkCode::PhotoKept.as_str(),
            label: explain::photo_kept_label(),
            capture: photo.capture.clone(),
        })
        .collect();
    Ok(DeviceChange {
        shape: DEVICE_CHANGE_V1,
        outcome: ResultOutcome::Done,
        job,
        visit: Some(VisitPart {
            id: visit.id.clone(),
            attempt: visit.attempt,
            started_at: visit.started_at.clone(),
            ended_at: visit.ended_at.clone(),
            finished_at: visit.finished_at.clone(),
            firm: FirmPart {
                id: visit.firm_id.clone(),
                name: visit.firm_name.clone(),
            },
            person: PersonPart {
                id: visit.person_id.clone(),
            },
        }),
        seals: filled.seals()?,
        old_device: Some(old_device),
        new_device: Some(new_device),
        marks,
        failed_visits,
    })
}

/// The result document persisted byte for byte at the service boundary.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ResultDocument {
    /// The original exchange contract, including its established property order.
    DeviceChange(Box<DeviceChange>),
    /// A closed profile projection.
    Profile(Box<ProfileResult>),
}

/// The common envelope of the reviewed projection contracts.
#[derive(Debug, Serialize)]
pub struct ProfileResult {
    shape: String,
    outcome: ResultOutcome,
    job: JobPart,
    visit: ProfileVisit,
    data: BTreeMap<&'static str, DataValue>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum DataValue {
    Text(String),
    Observations(Vec<Observation>),
}

#[derive(Debug, Serialize)]
struct Observation {
    capture: Id,
    kind: &'static str,
    value: String,
}

#[derive(Debug, Serialize)]
struct ProfileVisit {
    id: String,
    attempt: u8,
    ended_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished_at: Option<String>,
}

/// Projects only declared captures or typed terminal facts, with the job's pinned contract.
pub fn build(
    job_type: &JobType,
    input: &ResultInput,
    closing: &str,
) -> Result<ResultDocument, Refusal> {
    if job_type.result == DEVICE_CHANGE_V1 {
        return device_change(job_type, input)
            .map(|result| ResultDocument::DeviceChange(Box::new(result)));
    }
    let projections = crate::catalog::projections(&job_type.result)
        .ok_or_else(|| Refusal::no_result_shape(job_type.id.as_str()))?;
    let (outcome, visit, data) = if let Some(visit) = &input.submitted {
        if visit.id != closing {
            return Err(Refusal::result_incomplete("visit.id"));
        }
        let filled = Filled {
            job_type,
            captures: &visit.captures,
        };
        let data = filled.project(projections)?;
        (
            ResultOutcome::Done,
            ProfileVisit {
                id: visit.id.clone(),
                attempt: visit.attempt,
                ended_at: visit.ended_at.clone(),
                finished_at: visit.finished_at.clone(),
            },
            data,
        )
    } else {
        let visit = input
            .failed_visits
            .last()
            .ok_or_else(|| Refusal::result_incomplete("visit"))?;
        let failed_before = u8::try_from(input.failed_visits.len() - 1).unwrap_or(u8::MAX);
        if closing.is_empty()
            || crate::visit::after_failure(failed_before, job_type.attempts, visit.outcome)
                != crate::job::JobState::Failed
        {
            return Err(Refusal::result_incomplete("visit"));
        }
        let reasoned = match visit.reason {
            Some(reason) => {
                visit.outcome.reasons().contains(&reason) && reason.party() == visit.party
            }
            None => visit.outcome.reasons().is_empty(),
        };
        if !reasoned || !job_type.profile().allowed_outcomes.contains(&visit.outcome) {
            return Err(Refusal::result_incomplete("reason"));
        }
        let mut data = BTreeMap::from([
            (
                "outcome_code",
                DataValue::Text(visit.outcome.as_str().to_owned()),
            ),
            (
                "responsible",
                DataValue::Text(visit.party.as_str().to_owned()),
            ),
        ]);
        if let Some(reason) = visit.reason {
            data.insert("reason", DataValue::Text(reason.as_str().to_owned()));
        }
        (
            ResultOutcome::Failed,
            ProfileVisit {
                id: closing.to_owned(),
                attempt: visit.attempt,
                ended_at: visit.ended_at.clone(),
                finished_at: visit.finished_at.clone(),
            },
            data,
        )
    };
    Ok(ResultDocument::Profile(Box::new(ProfileResult {
        shape: job_type.result.clone(),
        outcome,
        job: JobPart {
            id: input.job.id.clone(),
            reference: input.job.reference.clone(),
            assets: input.job.assets.clone(),
            job_type: job_type.id.as_str().to_owned(),
            catalog_version: input.job.catalog_version.clone(),
        },
        visit,
        data,
    })))
}
