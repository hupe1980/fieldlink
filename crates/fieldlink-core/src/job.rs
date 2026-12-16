//! The job document: what arrives, the faults it may have, and the job it is once
//! every rule holds.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::{Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::canonical;
use crate::catalog::{CaptureKind, Catalog, CompileCode, JobType, LocationMode};
use crate::date::Date;
use crate::evidence::{Device, JobFacts, Register, Unit};
use crate::explain::{self, Input, Refusal};
use crate::ids::{Id, clip};
use crate::limits::{
    Limit, MAX_ASSETS, MAX_FAULTS, MAX_FILE_BYTES, MAX_HOUSE_NUMBER_CHARS, MAX_REFERENCE_CHARS,
    MAX_REGISTERS, MAX_STREET_CHARS, MAX_TEXT_CHARS, exceeds_chars,
};

/// The stable code of a [`Fault`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[allow(missing_docs, reason = "each variant is its code, spelled in `as_str`")]
pub enum FaultCode {
    Missing,
    WrongType,
    UnknownJobType,
    InvalidReference,
    InvalidPostcode,
    InvalidDate,
    WindowInverted,
    DueInThePast,
    InvalidRegister,
    DuplicateRegister,
    MissingUnit,
    RegistersRequired,
    SerialRequired,
    UnknownFact,
    InvalidText,
    TooLong,
    UnknownField,
    ScientificNotation,
    UnmappedRequiredColumn,
    FieldMappedTwice,
    DuplicateReferenceInFile,
    NotAnOutcome,
    NotAReason,
    NotADefect,
    Duplicate,
}

impl FaultCode {
    /// Every code a fault can carry.
    pub const ALL: [Self; 25] = [
        Self::Missing,
        Self::WrongType,
        Self::UnknownJobType,
        Self::InvalidReference,
        Self::InvalidPostcode,
        Self::InvalidDate,
        Self::WindowInverted,
        Self::DueInThePast,
        Self::InvalidRegister,
        Self::DuplicateRegister,
        Self::MissingUnit,
        Self::RegistersRequired,
        Self::SerialRequired,
        Self::UnknownFact,
        Self::InvalidText,
        Self::TooLong,
        Self::UnknownField,
        Self::ScientificNotation,
        Self::UnmappedRequiredColumn,
        Self::FieldMappedTwice,
        Self::DuplicateReferenceInFile,
        Self::NotAnOutcome,
        Self::NotAReason,
        Self::NotADefect,
        Self::Duplicate,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::WrongType => "wrong-type",
            Self::UnknownJobType => "unknown-job-type",
            Self::InvalidReference => "invalid-reference",
            Self::InvalidPostcode => "invalid-postcode",
            Self::InvalidDate => "invalid-date",
            Self::WindowInverted => "window-inverted",
            Self::DueInThePast => "due-in-the-past",
            Self::InvalidRegister => "invalid-register",
            Self::DuplicateRegister => "duplicate-register",
            Self::MissingUnit => "missing-unit",
            Self::RegistersRequired => "registers-required",
            Self::SerialRequired => "serial-required",
            Self::UnknownFact => "unknown-fact",
            Self::InvalidText => "invalid-text",
            Self::TooLong => "too-long",
            Self::UnknownField => "unknown-field",
            Self::ScientificNotation => "scientific-notation",
            Self::UnmappedRequiredColumn => "unmapped-required-column",
            Self::FieldMappedTwice => "field-mapped-twice",
            Self::DuplicateReferenceInFile => "duplicate-reference-in-file",
            Self::NotAnOutcome => "not-an-outcome",
            Self::NotAReason => "not-a-reason",
            Self::NotADefect => "not-a-defect",
            Self::Duplicate => "duplicate",
        }
    }
}

impl Serialize for FaultCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One thing wrong with a job document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fault {
    /// A JSON pointer into the document (`/site/postcode`); empty for the document itself.
    pub field: String,
    /// The stable code.
    pub code: FaultCode,
    /// The German sentence.
    pub sentence: String,
}

impl Fault {
    pub(crate) fn new(field: impl Into<String>, code: FaultCode, sentence: String) -> Self {
        Self {
            field: field.into(),
            code,
            sentence,
        }
    }

    /// `duplicate-reference-in-file`: an earlier row of the same file has this reference.
    pub fn duplicate_reference_in_file() -> Self {
        Self::new(
            "/reference",
            FaultCode::DuplicateReferenceInFile,
            explain::duplicate_reference_in_file(),
        )
    }
}

/// A job document as it arrived: any JSON, checked by [`validate`] and by nothing before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobDocument(Value);

impl JobDocument {
    /// Reads a document from JSON text; only text that is not JSON is refused here.
    pub fn from_json(text: &str) -> Result<Self, Refusal> {
        if text.len() > MAX_FILE_BYTES {
            return Err(Refusal::limit(Limit::FileSize));
        }
        serde_json::from_str(text)
            .map(Self)
            .map_err(|_| Refusal::unreadable(Input::Document))
    }

    /// The document a JSON value is.
    pub fn from_value(value: Value) -> Self {
        Self(value)
    }

    /// The document as a JSON value.
    pub fn as_value(&self) -> &Value {
        &self.0
    }

    /// The document as canonical JSON: object keys sorted, no whitespace.
    pub fn canonical(&self) -> String {
        canonical::write(&self.0)
    }

    /// `sha256:<hex>` over the canonical JSON: equal documents have equal digests,
    /// however their keys were ordered.
    pub fn digest(&self) -> String {
        let mut out = String::from("sha256:");
        for byte in Sha256::digest(self.canonical().as_bytes()) {
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

/// A point in time with its offset, kept as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timestamp {
    text: String,
    /// Seconds since the epoch and the nanoseconds within the second.
    at: (i64, u32),
    day: Date,
}

impl Timestamp {
    /// Parses an RFC 3339 instant: `2027-01-31T16:00:00+01:00`, with `Z` or an offset
    /// and optionally with a fraction of a second.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        // The longest form with nine fraction digits has 35 characters.
        if !text.is_ascii() || !(20..=40).contains(&bytes.len()) {
            return None;
        }
        let two = |at: usize| -> Option<u8> {
            let pair = bytes.get(at..at + 2)?;
            pair.iter()
                .all(u8::is_ascii_digit)
                .then(|| (pair[0] - b'0') * 10 + (pair[1] - b'0'))
        };
        let date = Date::parse(text.get(..10)?).ok()?;
        if (bytes[10], bytes[13], bytes[16]) != (b'T', b':', b':') {
            return None;
        }
        let (hour, minute, second) = (two(11)?, two(14)?, two(17)?);
        let mut rest = text.get(19..)?;
        let mut nanos = 0_u32;
        if let Some(fraction) = rest.strip_prefix('.') {
            let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return None;
            }
            let mut scale = 100_000_000_u32;
            for digit in fraction.bytes().take(digits.min(9)) {
                nanos += u32::from(digit - b'0') * scale;
                scale /= 10;
            }
            rest = fraction.get(digits..)?;
        }
        let offset = if rest == "Z" {
            UtcOffset::UTC
        } else {
            let sign: i8 = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            if rest.len() != 6 || rest.as_bytes()[3] != b':' {
                return None;
            }
            let at = bytes.len() - 6;
            let (hours, minutes) = (two(at + 1)?, two(at + 4)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let signed = |part: u8| i8::try_from(part).ok().map(|part| part * sign);
            UtcOffset::from_hms(signed(hours)?, signed(minutes)?, 0).ok()?
        };
        let time = Time::from_hms_nano(hour, minute, second, nanos).ok()?;
        let instant = PrimitiveDateTime::new(date.inner(), time).assume_offset(offset);
        let utc = instant.checked_to_offset(UtcOffset::UTC)?;
        let local = utc.checked_to_offset(berlin_offset(utc)?)?;
        Some(Self {
            text: text.to_owned(),
            at: (instant.unix_timestamp(), nanos),
            day: Date::from_inner(local.date())?,
        })
    }

    /// The whole UTC second containing this instant.
    pub(crate) const fn epoch_seconds(&self) -> i64 {
        self.at.0
    }

    /// The instant as it was written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The calendar day in Europe/Berlin the instant falls on.
    pub fn day(&self) -> Date {
        self.day
    }
}

/// The offset of Europe/Berlin at `utc`: summer time runs from the last Sunday of
/// March to the last Sunday of October, changing at 01:00 UTC.
fn berlin_offset(utc: OffsetDateTime) -> Option<UtcOffset> {
    let change = |month: Month| {
        let last = time::Date::from_calendar_date(utc.year(), month, 31).ok()?;
        let sunday = 31 - last.weekday().number_days_from_sunday();
        let day = time::Date::from_calendar_date(utc.year(), month, sunday).ok()?;
        Some(PrimitiveDateTime::new(day, Time::from_hms(1, 0, 0).ok()?))
    };
    let now = PrimitiveDateTime::new(utc.date(), utc.time());
    let summer = change(Month::March)? <= now && now < change(Month::October)?;
    UtcOffset::from_hms(if summer { 2 } else { 1 }, 0, 0).ok()
}

/// A day or an instant. As `due` a day means its end in Europe/Berlin, as `not_before`
/// its start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    /// A calendar day.
    Day(Date),
    /// A point in time.
    Instant(Timestamp),
}

impl Moment {
    /// Parses `YYYY-MM-DD` or an RFC 3339 instant.
    pub fn parse(text: &str) -> Option<Self> {
        match Date::parse(text) {
            Ok(day) => Some(Self::Day(day)),
            Err(_) => Timestamp::parse(text).map(Self::Instant),
        }
    }

    /// The calendar day in Europe/Berlin.
    pub fn day(&self) -> Date {
        match self {
            Self::Day(day) => *day,
            Self::Instant(instant) => instant.day,
        }
    }

    /// Whether this moment, as a `not_before`, lies after `due`.
    fn is_after(&self, due: &Self) -> bool {
        match (self, due) {
            (Self::Instant(start), Self::Instant(end)) => start.at > end.at,
            // A day reaches from its start to its end, so only the days decide.
            _ => self.day() > due.day(),
        }
    }
}

/// `YYYY-MM-DD` for a day, the instant as it was written otherwise.
impl std::fmt::Display for Moment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Day(day) => f.write_str(&day.iso()),
            Self::Instant(instant) => f.write_str(&instant.text),
        }
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Where the work is done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Site {
    /// The street, without the house number.
    pub street: String,
    /// The house number.
    pub house_number: String,
    /// What follows the house number, such as a staircase.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addition: Option<String>,
    /// The postcode: five digits.
    pub postcode: String,
    /// The town.
    pub town: String,
}

/// The customer at the site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Customer {
    /// The customer's name.
    pub name: String,
}

/// A job document in which every rule holds. Only [`validate`] builds one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ValidJob {
    /// The job type.
    pub job_type: Id,
    /// The client's reference, byte for byte.
    pub reference: String,
    /// The client's asset identifiers, byte for byte.
    pub assets: Vec<String>,
    /// The earliest moment the work may be done.
    pub not_before: Option<Moment>,
    /// The moment by which the work must be done.
    pub due: Moment,
    /// Where the work is done.
    pub site: Option<Site>,
    /// The operator-scoped location for work without a postal address.
    pub site_ref: Option<String>,
    /// The customer at the site.
    pub customer: Option<Customer>,
    meter_fields: bool,
    /// The device the job is about.
    pub device: Option<Device>,
    /// The device's registers.
    pub registers: Vec<Register>,
    /// Facts of the visit.
    pub facts: Vec<Id>,
    /// What is to be installed, in the client's words.
    pub install: Option<String>,
}

impl ValidJob {
    /// What [`complete`](crate::complete()) takes.
    pub fn facts(&self) -> JobFacts {
        JobFacts {
            device: self.device.clone(),
            registers: self.registers.clone(),
            facts: self.facts.clone(),
        }
    }

    /// The day in Europe/Berlin by whose end the work must be done.
    pub fn due_day(&self) -> Date {
        self.due.day()
    }

    /// The day in Europe/Berlin from whose start the work may be done.
    pub fn not_before_day(&self) -> Option<Date> {
        self.not_before.as_ref().map(Moment::day)
    }

    /// The job as a document: the lists always present, what is absent omitted.
    pub fn document(&self) -> JobDocument {
        let text = |text: &str| Value::String(text.to_owned());
        let mut root = Map::new();
        root.insert("type".to_owned(), text(self.job_type.as_str()));
        root.insert("reference".to_owned(), text(&self.reference));
        let assets = self.assets.iter().map(|asset| text(asset)).collect();
        root.insert("assets".to_owned(), Value::Array(assets));
        if let Some(not_before) = &self.not_before {
            root.insert("not_before".to_owned(), text(&not_before.to_string()));
        }
        root.insert("due".to_owned(), text(&self.due.to_string()));
        if let Some(site) = &self.site {
            root.insert("site".to_owned(), serde_json::json!(site));
        }
        if let Some(site_ref) = &self.site_ref {
            root.insert("site_ref".to_owned(), text(site_ref));
        }
        if let Some(customer) = &self.customer {
            root.insert("customer".to_owned(), serde_json::json!(customer));
        }
        if !self.meter_fields {
            return JobDocument(Value::Object(root));
        }
        if let Some(device) = &self.device {
            let mut map = Map::new();
            map.insert("serial".to_owned(), text(&device.serial));
            root.insert("device".to_owned(), Value::Object(map));
        }
        let registers = self.registers.iter().map(|register| {
            let mut map = Map::new();
            map.insert("code".to_owned(), text(&register.code));
            map.insert("unit".to_owned(), text(register.unit.as_str()));
            Value::Object(map)
        });
        root.insert("registers".to_owned(), Value::Array(registers.collect()));
        let facts = self.facts.iter().map(|fact| text(fact.as_str())).collect();
        root.insert("facts".to_owned(), Value::Array(facts));
        if let Some(install) = &self.install {
            root.insert("install".to_owned(), text(install));
        }
        JobDocument(Value::Object(root))
    }

    /// The digest of [`document`](Self::document): equal for two documents that say
    /// the same job, whether or not they wrote out an empty list.
    pub fn digest(&self) -> String {
        self.document().digest()
    }
}

/// Whether `text` is a postcode: exactly five digits.
pub fn is_postcode(text: &str) -> bool {
    text.len() == 5 && text.bytes().all(|b| b.is_ascii_digit())
}

/// A job's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum JobState {
    /// Arrived and stored.
    Created,
    /// Its package is called off to a firm.
    Offered,
    /// A firm has taken its package.
    Placed,
    /// The firm cannot take it, or did not answer in time.
    Unplaced,
    /// Cancelled by the client.
    Cancelled,
    /// A visit was submitted with complete evidence.
    Submitted,
    /// The last allowed visit failed, or an outcome ended the job.
    Failed,
    /// Accepted: by its date's passing, a person or the client's system.
    Accepted,
    /// Its accepted-job line is on a sealed statement.
    Settled,
}

impl JobState {
    /// Every state.
    pub const ALL: [Self; 9] = [
        Self::Created,
        Self::Offered,
        Self::Placed,
        Self::Unplaced,
        Self::Cancelled,
        Self::Submitted,
        Self::Failed,
        Self::Accepted,
        Self::Settled,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Offered => "offered",
            Self::Placed => "placed",
            Self::Unplaced => "unplaced",
            Self::Cancelled => "cancelled",
            Self::Submitted => "submitted",
            Self::Failed => "failed",
            Self::Accepted => "accepted",
            Self::Settled => "settled",
        }
    }

    /// The state of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::job_state(self)
    }
}

impl Serialize for JobState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What changed a job's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HistoryCause {
    /// The job arrived.
    Arrived,
    /// Its package was called off.
    CalledOff,
    /// The firm took the package.
    Taken,
    /// The firm reported that it cannot take the package.
    Declined,
    /// The answer deadline passed.
    NoAnswer,
    /// The offer e-mail could not be delivered.
    MailNotSent,
    /// The client cancelled the job.
    Cancelled,
    /// A visit was submitted.
    Submitted,
    /// A visit ended with an outcome.
    VisitFailed,
    /// The job failed.
    Failed,
    /// A started visit was taken back.
    VisitAbandoned,
    /// A person acknowledged a flag.
    FlagSeen,
    /// The job was accepted.
    Accepted,
    /// An objection returned the job to its firm.
    Returned,
    /// Its accepted-job line was sealed.
    Settled,
    /// The firm objected to a line of the job.
    LineObjected,
    /// The firm agreed the day of a visit with the customer.
    Agreed,
    /// The firm announced the day of a visit in writing, with an Ersatztermin.
    Announced,
    /// The household asked for another day on its appointment page.
    DayRequested,
    /// The household took the Ersatztermin on its appointment page.
    AlternativeTaken,
    /// The Auftraggeber stated a revision of the appointment it owns.
    ClientStated,
    /// A failed visit was disputed.
    Disputed,
    /// A dispute was resolved.
    Resolved,
    /// An erasure request of the Auftraggeber took the household's data.
    Erased,
}

impl HistoryCause {
    /// Every cause.
    pub const ALL: [Self; 24] = [
        Self::Arrived,
        Self::CalledOff,
        Self::Taken,
        Self::Declined,
        Self::NoAnswer,
        Self::MailNotSent,
        Self::Cancelled,
        Self::Submitted,
        Self::VisitFailed,
        Self::Failed,
        Self::VisitAbandoned,
        Self::FlagSeen,
        Self::Accepted,
        Self::Returned,
        Self::Settled,
        Self::LineObjected,
        Self::Agreed,
        Self::Announced,
        Self::DayRequested,
        Self::AlternativeTaken,
        Self::ClientStated,
        Self::Disputed,
        Self::Resolved,
        Self::Erased,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arrived => "arrived",
            Self::CalledOff => "called-off",
            Self::Taken => "taken",
            Self::Declined => "declined",
            Self::NoAnswer => "no-answer",
            Self::MailNotSent => "mail-not-sent",
            Self::Cancelled => "cancelled",
            Self::Submitted => "submitted",
            Self::VisitFailed => "visit-failed",
            Self::Failed => "failed",
            Self::VisitAbandoned => "visit-abandoned",
            Self::FlagSeen => "flag-seen",
            Self::Accepted => "accepted",
            Self::Returned => "returned",
            Self::Settled => "settled",
            Self::LineObjected => "line-objected",
            Self::Agreed => "agreed",
            Self::Announced => "announced",
            Self::DayRequested => "day-requested",
            Self::AlternativeTaken => "alternative-taken",
            Self::ClientStated => "client-stated",
            Self::Disputed => "disputed",
            Self::Resolved => "resolved",
            Self::Erased => "erased",
        }
    }

    /// The cause of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cause| cause.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::history_cause(self)
    }
}

impl Serialize for HistoryCause {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What a person at the Auftraggeber is asked to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlagKind {
    /// A photo was kept with a reason although it is not sharp.
    PhotoKept,
    /// The job failed.
    JobFailed,
    /// The e-mail with a firm's workspace link could not be sent.
    FirmLinkNotSent,
    /// The framework's sample picked the job.
    Sample,
    /// The job was returned a second time or more.
    ReturnedAgain,
    /// The firm objected to a line or a statement.
    LineObjected,
    /// A statement could not be computed.
    StatementRefused,
}

impl FlagKind {
    /// Every kind.
    pub const ALL: [Self; 7] = [
        Self::PhotoKept,
        Self::JobFailed,
        Self::FirmLinkNotSent,
        Self::Sample,
        Self::ReturnedAgain,
        Self::LineObjected,
        Self::StatementRefused,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PhotoKept => "photo-kept",
            Self::JobFailed => "job-failed",
            Self::FirmLinkNotSent => "firm-link-not-sent",
            Self::Sample => "sample",
            Self::ReturnedAgain => "returned-again",
            Self::LineObjected => "line-objected",
            Self::StatementRefused => "statement-refused",
        }
    }

    /// The kind of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::flag_kind(self)
    }
}

impl Serialize for FlagKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

type Object = Map<String, Value>;

/// What stands under a key that should hold text.
enum Got<'a> {
    Absent,
    Wrong,
    Text(&'a str),
}

/// An absent key, `null` and the empty string all say nothing.
fn got<'a>(parent: &'a Object, key: &str) -> Got<'a> {
    match parent.get(key) {
        None | Some(Value::Null) => Got::Absent,
        Some(Value::String(text)) if text.is_empty() => Got::Absent,
        Some(Value::String(text)) => Got::Text(text),
        Some(_) => Got::Wrong,
    }
}

/// `~` and `/` of a key, written as a JSON pointer writes them.
fn pointer(prefix: &str, key: &str) -> String {
    format!(
        "{prefix}/{}",
        clip(key).replace('~', "~0").replace('/', "~1")
    )
}

#[derive(Default)]
struct Walk {
    faults: Vec<Fault>,
    /// Every fault found, also those beyond the number that is listed.
    found: usize,
}

impl Walk {
    fn fault(&mut self, field: &str, code: FaultCode, sentence: String) {
        self.found = self.found.saturating_add(1);
        if self.faults.len() < MAX_FAULTS {
            self.faults.push(Fault::new(field, code, sentence));
        }
    }

    fn wrong(&mut self, field: &str) {
        self.fault(
            field,
            FaultCode::WrongType,
            explain::field_wrong_type(field),
        );
    }

    fn missing(&mut self, field: &str) {
        self.fault(field, FaultCode::Missing, explain::field_missing(field));
    }

    fn unknown(&mut self, object: &Object, known: &[&str], prefix: &str) {
        let mut keys: Vec<&String> = object.keys().collect();
        keys.sort();
        for key in keys {
            if !known.contains(&key.as_str()) {
                let sentence = explain::unknown_field(key);
                self.fault(&pointer(prefix, key), FaultCode::UnknownField, sentence);
            }
        }
    }

    fn customer(&mut self, root: &Object, required: bool) -> Option<Customer> {
        let customer = self.object(root, "customer", required)?;
        let name = self.words(
            customer,
            "name",
            "/customer/name",
            true,
            MAX_REFERENCE_CHARS,
        );
        self.unknown(customer, &["name"], "/customer");
        Some(Customer { name: name? })
    }

    fn device(&mut self, root: &Object) -> Option<Device> {
        let device = self.object(root, "device", false)?;
        let serial = self.words(device, "serial", "/device/serial", true, MAX_TEXT_CHARS);
        self.unknown(device, &["serial"], "/device");
        Some(Device { serial: serial? })
    }

    /// The text under `key`, verbatim.
    fn text<'a>(&mut self, parent: &'a Object, key: &str, field: &str) -> Option<&'a str> {
        match got(parent, key) {
            Got::Text(text) => Some(text),
            Got::Wrong => {
                self.wrong(field);
                None
            }
            Got::Absent => None,
        }
    }

    /// The required text under `key`, verbatim.
    fn need<'a>(&mut self, parent: &'a Object, key: &str, field: &str) -> Option<&'a str> {
        if matches!(got(parent, key), Got::Absent) {
            self.missing(field);
        }
        self.text(parent, key, field)
    }

    /// Text a person reads, of at most `max` characters and without control
    /// characters, so that none can break a line of a message; blank text says nothing.
    fn words(
        &mut self,
        parent: &Object,
        key: &str,
        field: &str,
        required: bool,
        max: usize,
    ) -> Option<String> {
        let text = self
            .text(parent, key, field)
            .filter(|text| !text.trim().is_empty());
        match text {
            Some(text) if exceeds_chars(text, max) => {
                self.fault(field, FaultCode::TooLong, explain::too_long(field, max));
                None
            }
            Some(text) if !crate::text::is_plain(text) => {
                self.fault(field, FaultCode::InvalidText, explain::invalid_text(field));
                None
            }
            Some(text) => Some(text.to_owned()),
            None => {
                if required && !matches!(got(parent, key), Got::Wrong) {
                    self.missing(field);
                }
                None
            }
        }
    }

    fn object<'a>(&mut self, parent: &'a Object, key: &str, required: bool) -> Option<&'a Object> {
        let field = pointer("", key);
        match parent.get(key) {
            None | Some(Value::Null) => {
                if required {
                    self.missing(&field);
                }
                None
            }
            Some(Value::Object(object)) => Some(object),
            Some(_) => {
                self.wrong(&field);
                None
            }
        }
    }

    /// The items of the optional list under `key`.
    fn list<'a>(&mut self, parent: &'a Object, key: &str) -> &'a [Value] {
        match parent.get(key) {
            None | Some(Value::Null) => &[],
            Some(Value::Array(items)) => items,
            Some(_) => {
                self.wrong(&pointer("", key));
                &[]
            }
        }
    }

    fn moment(&mut self, root: &Object, key: &str, required: bool) -> Option<Moment> {
        let field = pointer("", key);
        let text = if required {
            self.need(root, key, &field)
        } else {
            self.text(root, key, &field)
        }?;
        let moment = Moment::parse(text);
        if moment.is_none() {
            self.fault(
                &field,
                FaultCode::InvalidDate,
                explain::invalid_date(&field),
            );
        }
        moment
    }

    /// `not_before` and `due`: in this order, and not over before `today`.
    fn window(&mut self, root: &Object, today: Date) -> (Option<Moment>, Option<Moment>) {
        let not_before = self.moment(root, "not_before", false);
        let due = self.moment(root, "due", true);
        if let (Some(not_before), Some(due)) = (&not_before, &due)
            && not_before.is_after(due)
        {
            let sentence = explain::window_inverted();
            self.fault("/not_before", FaultCode::WindowInverted, sentence);
        }
        if due.as_ref().is_some_and(|due| due.day() < today) {
            self.fault("/due", FaultCode::DueInThePast, explain::due_in_the_past());
        }
        (not_before, due)
    }

    fn site(&mut self, site: &Object, meter_fields: bool) -> Option<Site> {
        let address_limit = if meter_fields {
            MAX_STREET_CHARS
        } else {
            MAX_REFERENCE_CHARS
        };
        let house_number_limit = if meter_fields {
            MAX_HOUSE_NUMBER_CHARS
        } else {
            16
        };
        let street = self.words(site, "street", "/site/street", true, address_limit);
        let house_number = self.words(
            site,
            "house_number",
            "/site/house_number",
            true,
            house_number_limit,
        );
        let addition = self.words(
            site,
            "addition",
            "/site/addition",
            false,
            MAX_HOUSE_NUMBER_CHARS,
        );
        let postcode = self
            .need(site, "postcode", "/site/postcode")
            .and_then(|postcode| {
                if is_postcode(postcode) {
                    return Some(postcode.to_owned());
                }
                let sentence = explain::invalid_postcode();
                self.fault("/site/postcode", FaultCode::InvalidPostcode, sentence);
                None
            });
        let town = self.words(site, "town", "/site/town", true, address_limit);
        let known: &[&str] = if meter_fields {
            &["street", "house_number", "addition", "postcode", "town"]
        } else {
            &["street", "house_number", "postcode", "town"]
        };
        self.unknown(site, known, "/site");
        Some(Site {
            street: street?,
            house_number: house_number?,
            addition,
            postcode: postcode?,
            town: town?,
        })
    }

    fn assets(&mut self, root: &Object) -> Vec<String> {
        let items = self.list(root, "assets");
        if items.len() > MAX_ASSETS {
            self.fault("/assets", FaultCode::TooLong, explain::too_many_assets());
            return Vec::new();
        }
        let mut assets = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let field = format!("/assets/{index}");
            match item {
                Value::String(asset) if asset.is_empty() => self.missing(&field),
                Value::String(asset) if exceeds_chars(asset, MAX_REFERENCE_CHARS) => {
                    let sentence = explain::too_long(&field, MAX_REFERENCE_CHARS);
                    self.fault(&field, FaultCode::TooLong, sentence);
                }
                Value::String(asset) => assets.push(asset.clone()),
                _ => self.wrong(&field),
            }
        }
        assets
    }

    fn registers(&mut self, root: &Object) -> Vec<Register> {
        let items = self.list(root, "registers");
        if items.len() > MAX_REGISTERS {
            let sentence = explain::limit(Limit::Registers);
            self.fault("/registers", FaultCode::TooLong, sentence);
            return Vec::new();
        }
        let mut seen = BTreeSet::new();
        let mut registers = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let field = format!("/registers/{index}");
            let Value::Object(register) = item else {
                self.wrong(&field);
                continue;
            };
            let at_code = format!("{field}/code");
            let code = self.need(register, "code", &at_code).and_then(|code| {
                if !Register::is_code(code) {
                    let sentence = explain::invalid_register_code();
                    self.fault(&at_code, FaultCode::InvalidRegister, sentence);
                    return None;
                }
                if !seen.insert(code) {
                    let sentence = explain::duplicate_register(code);
                    self.fault(&at_code, FaultCode::DuplicateRegister, sentence);
                    return None;
                }
                Some(code)
            });
            let at_unit = format!("{field}/unit");
            let unit = match got(register, "unit") {
                Got::Text(unit) => {
                    let unit = Unit::parse(unit);
                    if unit.is_none() {
                        let sentence = explain::invalid_register_unit();
                        self.fault(&at_unit, FaultCode::InvalidRegister, sentence);
                    }
                    unit
                }
                Got::Wrong => {
                    self.wrong(&at_unit);
                    None
                }
                Got::Absent => {
                    let code = match got(register, "code") {
                        Got::Text(code) => code,
                        Got::Absent | Got::Wrong => "",
                    };
                    let sentence = explain::missing_unit(code);
                    self.fault(&at_unit, FaultCode::MissingUnit, sentence);
                    None
                }
            };
            self.unknown(register, &["code", "unit"], &field);
            if let (Some(code), Some(unit)) = (code, unit) {
                registers.push(Register {
                    code: code.to_owned(),
                    unit,
                });
            }
        }
        registers
    }

    /// The visit facts; with a known job type each must be one its captures name.
    fn facts(&mut self, root: &Object, job_type: Option<&JobType>) -> Vec<Id> {
        let mut facts = Vec::new();
        for (index, item) in self.list(root, "facts").iter().enumerate() {
            let field = format!("/facts/{index}");
            let Value::String(text) = item else {
                self.wrong(&field);
                continue;
            };
            let fact = Id::parse(text).ok().filter(|fact| {
                job_type.is_none_or(|job| {
                    job.steps.iter().flat_map(|step| &step.captures).any(|c| {
                        matches!(&c.kind, CaptureKind::Signature { unless: Some(named) } if named == fact)
                    })
                })
            });
            if let Some(fact) = fact {
                facts.push(fact);
            } else {
                let sentence = explain::unknown_visit_fact(text);
                self.fault(&field, FaultCode::UnknownFact, sentence);
            }
        }
        facts
    }
}

const ROOT_KEYS: [&str; 11] = [
    "type",
    "reference",
    "assets",
    "not_before",
    "due",
    "site",
    "customer",
    "device",
    "registers",
    "facts",
    "install",
];

/// Checks a document against the catalogue and the day it arrives on.
///
/// Every fault is returned with the field it concerns, in the order of the document's
/// fields; at most [`MAX_FAULTS`] are listed. `reference` and `assets` are taken byte
/// for byte.
pub fn validate(
    catalog: &Catalog,
    document: &JobDocument,
    today: Date,
) -> Result<ValidJob, Vec<Fault>> {
    let mut w = Walk::default();
    let Value::Object(root) = &document.0 else {
        w.wrong("");
        return Err(w.faults);
    };

    let job_type = w.need(root, "type", "/type").and_then(|text| {
        let job = Id::parse(text).ok().and_then(|id| catalog.job(&id));
        if job.is_none() {
            let sentence = explain::compile_error(CompileCode::UnknownJob, text);
            w.fault("/type", FaultCode::UnknownJobType, sentence);
        }
        job
    });
    let reference = w.need(root, "reference", "/reference").and_then(|text| {
        if exceeds_chars(text, MAX_REFERENCE_CHARS) || !crate::text::is_plain(text) {
            let sentence = explain::invalid_reference();
            w.fault("/reference", FaultCode::InvalidReference, sentence);
            return None;
        }
        Some(text.to_owned())
    });
    let before_assets = w.found;
    let assets = w.assets(root);

    let profile = job_type.map(JobType::profile);
    if assets.is_empty() && w.found == before_assets && profile.is_some_and(|p| p.assets_required) {
        w.missing("/assets");
    }
    let (not_before, due) = w.window(root, today);
    let meter_fields = profile.is_none_or(|p| p.meter_fields);
    let site_routed = profile.is_some_and(|p| p.location == LocationMode::SiteRef);
    let site = w
        .object(root, "site", !site_routed)
        .and_then(|site| w.site(site, meter_fields));
    let site_ref = if site_routed {
        w.words(root, "site_ref", "/site_ref", true, MAX_REFERENCE_CHARS)
    } else {
        None
    };
    let customer = w.customer(root, profile.is_none_or(|p| p.customer_required));
    let device = w.device(root);

    let before = w.found;
    let mut registers = w.registers(root);
    let registers_read = w.found == before;
    // A document that names no register has the registers of its job type.
    if registers.is_empty()
        && registers_read
        && let Some(job) = job_type
    {
        registers.clone_from(&job.registers);
    }
    let facts = w.facts(root, job_type);
    let install = if meter_fields {
        w.words(root, "install", "/install", false, MAX_REFERENCE_CHARS)
    } else {
        None
    };

    // What the job type's captures need of the job, as `complete` will ask it.
    let captures = || {
        job_type
            .into_iter()
            .flat_map(|job| &job.steps)
            .flat_map(|step| &step.captures)
    };
    if registers.is_empty()
        && registers_read
        && captures().any(|c| matches!(c.kind, CaptureKind::Reading { .. }))
    {
        let sentence = explain::registers_required();
        w.fault("/registers", FaultCode::RegistersRequired, sentence);
    }
    if matches!(root.get("device"), None | Some(Value::Null))
        && captures().any(|c| matches!(c.kind, CaptureKind::Scan { expect: Some(_) }))
    {
        let sentence = explain::serial_required();
        w.fault("/device/serial", FaultCode::SerialRequired, sentence);
    }

    let keys: &[&str] = if meter_fields {
        &ROOT_KEYS
    } else if site_routed {
        &["type", "reference", "assets", "due", "site_ref"]
    } else {
        &["type", "reference", "assets", "due", "site"]
    };
    w.unknown(root, keys, "");

    match (job_type, reference, due) {
        (Some(job_type), Some(reference), Some(due)) if w.found == 0 => Ok(ValidJob {
            job_type: job_type.id.clone(),
            reference,
            assets,
            not_before,
            due,
            site,
            site_ref,
            customer,
            meter_fields,
            device,
            registers,
            facts,
            install,
        }),
        _ => Err(w.faults),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instant_falls_on_its_day_in_berlin() {
        let day = |text: &str| Timestamp::parse(text).map(|instant| instant.day().iso());
        assert_eq!(
            day("2027-01-31T16:00:00+01:00").as_deref(),
            Some("2027-01-31")
        );
        // Winter: 23:30 UTC is half past midnight in Berlin.
        assert_eq!(day("2027-01-31T23:30:00Z").as_deref(), Some("2027-02-01"));
        // Summer: 22:30 UTC already is.
        assert_eq!(day("2027-07-31T22:30:00Z").as_deref(), Some("2027-08-01"));
        assert_eq!(
            day("2027-07-31T21:59:59.999Z").as_deref(),
            Some("2027-07-31")
        );
        // The clocks change at 01:00 UTC on the last Sundays of March and October.
        assert_eq!(day("2027-03-28T00:59:59Z").as_deref(), Some("2027-03-28"));
        assert_eq!(day("2027-03-27T22:30:00Z").as_deref(), Some("2027-03-27"));
        assert_eq!(day("2027-03-28T22:30:00Z").as_deref(), Some("2027-03-29"));
        assert_eq!(day("2027-10-30T22:30:00Z").as_deref(), Some("2027-10-31"));
        assert_eq!(day("2027-10-31T22:30:00Z").as_deref(), Some("2027-10-31"));
        assert_eq!(
            day("2027-06-01T00:30:00-11:00").as_deref(),
            Some("2027-06-01")
        );
    }

    #[test]
    fn what_is_not_an_instant_is_refused() {
        for bad in [
            "",
            "2027-01-31T16:00:00",
            "2027-01-31 16:00:00Z",
            "2027-01-31t16:00:00z",
            "2027-01-31T16:00Z",
            "2027-01-31T24:00:00Z",
            "2027-01-31T16:60:00Z",
            "2027-01-31T16:00:60Z",
            "2027-02-30T16:00:00Z",
            "2027-01-31T16:00:00.Z",
            "2027-01-31T16:00:00+0100",
            "2027-01-31T16:00:00+24:00",
            "2027-01-31T16:00:00+01:60",
            "2027-01-31T16:00:00+01:00x",
            "9999-12-31T23:59:59Z",
            "２０２７-01-31T16:00:00Z",
        ] {
            assert!(Timestamp::parse(bad).is_none(), "{bad}");
            assert!(Moment::parse(bad).is_none(), "{bad}");
        }
        assert!(Timestamp::parse("0000-01-01T00:00:00+23:59").is_none());
        assert!(Timestamp::parse("2027-01-31T16:00:00.123456789012+01:00").is_some());
    }

    #[test]
    fn a_window_compares_days_unless_both_ends_are_instants() {
        let moment = |text: &str| Moment::parse(text).unwrap();
        let inverted = |from: &str, to: &str| moment(from).is_after(&moment(to));
        assert!(!inverted("2027-01-31", "2027-01-31"));
        assert!(inverted("2027-02-01", "2027-01-31"));
        assert!(!inverted("2027-01-31", "2027-01-31T00:00:00+01:00"));
        assert!(inverted("2027-02-01", "2027-01-31T23:59:59+01:00"));
        assert!(!inverted("2027-01-31T23:59:59+01:00", "2027-01-31"));
        assert!(inverted("2027-02-01T00:00:00+01:00", "2027-01-31"));
        assert!(inverted(
            "2027-01-31T12:00:00.5Z",
            "2027-01-31T13:00:00+01:00"
        ));
        assert!(!inverted(
            "2027-01-31T12:00:00Z",
            "2027-01-31T13:00:00+01:00"
        ));
    }

    #[test]
    fn canonical_json_sorts_keys_and_keeps_strings() {
        let a = JobDocument::from_json(r#"{ "b": [1, {"z": null, "a": "ä\n"}], "a": true }"#);
        let b = JobDocument::from_json(r#"{"a":true,"b":[1,{"a":"ä\n","z":null}]}"#);
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!(a.canonical(), r#"{"a":true,"b":[1,{"a":"ä\n","z":null}]}"#);
        assert_eq!(a.digest(), b.digest());
        assert!(a.digest().starts_with("sha256:") && a.digest().len() == 71);
        let other = JobDocument::from_json(r#"{"a":true,"b":[1,{"a":"a\n","z":null}]}"#).unwrap();
        assert_ne!(a.digest(), other.digest());
        assert_eq!(
            JobDocument::from_json("{").unwrap_err().code.as_str(),
            "invalid-input"
        );
    }

    #[test]
    fn states_and_causes_have_their_wire_values_and_labels() {
        for state in JobState::ALL {
            assert_eq!(JobState::parse(state.as_str()), Some(state));
            assert!(!state.label().is_empty());
        }
        for cause in HistoryCause::ALL {
            assert_eq!(HistoryCause::parse(cause.as_str()), Some(cause));
            assert!(!cause.label().is_empty());
        }
        assert_eq!(JobState::parse("done"), None);
        assert_eq!(
            serde_json::to_string(&HistoryCause::CalledOff).unwrap(),
            "\"called-off\""
        );
    }
}
