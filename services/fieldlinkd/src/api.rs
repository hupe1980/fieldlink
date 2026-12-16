//! The shapes of the interface, as the OpenAPI document states them, and the
//! extractors that turn a request that cannot be read into a problem.

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::request::Parts;
use fieldlink_core::explain;
use fieldlink_core::limits::MAX_REQUEST_BYTES;
use fieldlink_service::{Problem as Refusal, ProblemCode as RefusalCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ── Extractors ───────────────────────────────────────────────────────────────

/// A JSON body of at most 5 MB; anything else is a problem that says so.
#[derive(Debug, Clone)]
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = Refusal;

    async fn from_request(request: Request, _: &S) -> Result<Self, Refusal> {
        let body = axum::body::to_bytes(request.into_body(), MAX_REQUEST_BYTES)
            .await
            .map_err(|_| Refusal::new(RefusalCode::Limit, explain::json_too_large()))?;
        serde_json::from_slice(&body)
            .map(Self)
            .map_err(|_| Refusal::invalid(explain::unreadable_json()))
    }
}

/// The query of the address.
#[derive(Debug, Clone)]
pub struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Refusal> {
        let query: Result<Query<T>, QueryRejection> = Query::from_request_parts(parts, state).await;
        query
            .map(|Query(query)| Self(query))
            .map_err(|_| Refusal::invalid(explain::unreadable_query()))
    }
}

/// An id in the address; an address with anything else there leads nowhere.
#[derive(Debug, Clone, Copy)]
pub struct ApiId(pub Uuid);

impl<S: Send + Sync> FromRequestParts<S> for ApiId {
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Refusal> {
        let path: Result<Path<Uuid>, PathRejection> = Path::from_request_parts(parts, state).await;
        path.map(|Path(id)| Self(id))
            .map_err(|_| Refusal::not_found())
    }
}

/// An id and a name in the address; an address with anything else in the id's
/// place leads nowhere.
#[derive(Debug, Clone)]
pub struct ApiIdAnd(pub Uuid, pub String);

impl<S: Send + Sync> FromRequestParts<S> for ApiIdAnd {
    type Rejection = Refusal;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Refusal> {
        let path: Result<Path<(Uuid, String)>, PathRejection> =
            Path::from_request_parts(parts, state).await;
        path.map(|Path((id, name))| Self(id, name))
            .map_err(|_| Refusal::not_found())
    }
}

// ── Refusals ─────────────────────────────────────────────────────────────────

/// `unavailable`: the route is declared, and this service does not serve it.
pub fn not_served() -> Refusal {
    Refusal::new(RefusalCode::Unavailable, explain::not_served())
}

/// A refusal, as RFC 9457 `application/problem+json`.
#[derive(Debug, Serialize, ToSchema)]
#[schema(example = json!({
    "type": "https://fieldlink.dev/problems/not-eligible",
    "title": "Nicht berechtigt",
    "status": 409,
    "detail": "Elektro Meier GmbH darf diese Arbeit am 31.01.2028, dem letzten Fälligkeitstag, nicht ausführen.",
    "code": "not-eligible",
    "faults": [{
        "field": "firm/installateurverzeichnis",
        "code": "nachweis-expired",
        "sentence": "Der Nachweis ‚Eintrag im Installateurverzeichnis‘ ist am 31.12.2027 abgelaufen."
    }]
}))]
pub struct Problem {
    /// A stable URI: `https://fieldlink.dev/problems/<code>`.
    #[serde(rename = "type")]
    pub kind: String,
    /// A short German title of the code.
    pub title: String,
    /// The HTTP status.
    pub status: u16,
    /// A German sentence a person can read and act on.
    pub detail: String,
    /// The stable code.
    pub code: ProblemCode,
    /// What is wrong, by field.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub faults: Option<Vec<Fault>>,
    /// With `already-started`: when the open visit began, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub started_at: Option<String>,
    /// With `not-eligible` for a person: the earliest day on which every reason is
    /// cured, or `null` if waiting alone does not cure them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Option<String>>,
    /// With `wrong-state` for an acceptance or objection of a job that is accepted, or
    /// whose acceptance date has ended: the acceptance date, `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub accepted_on: Option<String>,
}

/// The stable code of a refusal.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ProblemCode {
    /// 401: no valid credential.
    Unauthorised,
    /// 403: the role may not do this, or an answer to an offer came from another origin.
    Forbidden,
    /// 404: nothing under this address.
    NotFound,
    /// 422: the request cannot be read or breaks a rule; `faults` say where.
    InvalidInput,
    /// 413: a stated limit was exceeded.
    Limit,
    /// 429: too many requests of one kind today; tomorrow takes them again.
    RateLimited,
    /// 409: the request collides with what is stored.
    Conflict,
    /// 409: the firm or the person may not do the work; `faults` carry the reasons
    /// with `field` `/firm` or `/person`, and the member `from` the earliest day that
    /// cures them, or `null`.
    NotEligible,
    /// 409: the action does not fit the state of its subject.
    WrongState,
    /// 422: the idempotency key was used with another request.
    IdempotencyMismatch,
    /// 400: the `Idempotency-Key` names another reference than the body.
    ReferenceMismatch,
    /// 415: the upload is not the kind of file the route takes.
    UnsupportedFile,
    /// 422: a submission whose evidence is not complete; `faults` name each unmet
    /// item by `/captures/<capture>` or `/captures/<capture>/values/<register>`.
    NotComplete,
    /// 409: a cancel while a visit is open; the member `started_at` says since when.
    AlreadyStarted,
    /// 422: a subscription's address that is not allowed; `faults` say why at `/url`.
    AddressRefused,
    /// 410: the household's data of the job was erased.
    Erased,
    /// 503: the service cannot reach its database.
    Unavailable,
    /// 500: a fault of the service.
    Internal,
}

/// One thing wrong, by field.
#[derive(Debug, Serialize, ToSchema)]
pub struct Fault {
    /// A JSON pointer into the request, or the name of what the fault concerns.
    pub field: String,
    /// The stable code.
    pub code: String,
    /// The German sentence.
    pub sentence: String,
}

// ── Who and when ─────────────────────────────────────────────────────────────

/// What a credential may do.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// A person coordinating work.
    Coordinator,
    /// A client system.
    System,
    /// A system that reads events and nothing else.
    Subscriber,
}

impl From<fieldlink_service::Role> for Role {
    fn from(role: fieldlink_service::Role) -> Self {
        match role {
            fieldlink_service::Role::Coordinator => Self::Coordinator,
            fieldlink_service::Role::System => Self::System,
            fieldlink_service::Role::Subscriber => Self::Subscriber,
        }
    }
}

/// The service's time.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Clock {
    /// Now, RFC 3339.
    pub now: String,
    /// Whether the clock is simulated.
    pub simulated: bool,
}

/// The Auftraggeber the service works for.
#[derive(Debug, Serialize, ToSchema)]
pub struct AuftraggeberName {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
}

/// Who is asking, for whom the service works, and what time it is.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    /// The role of the credential.
    pub role: Role,
    /// The Auftraggeber.
    pub auftraggeber: AuftraggeberName,
    /// The clock.
    pub clock: Clock,
    /// Whether the service runs in development mode.
    pub development: bool,
    /// The person the operator's sign-in proxy names, for a coordinator when the
    /// operator header is configured.
    #[schema(required = true)]
    pub operator: Option<Operator>,
}

/// A person named by the operator's sign-in proxy.
#[derive(Debug, Serialize, ToSchema)]
pub struct Operator {
    /// The identity provider's id.
    pub id: String,
    /// The display name; the id when the proxy sends none.
    pub name: String,
}

/// Who did something.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ByKind {
    /// The Auftraggeber's coordinator in the Desk.
    Coordinator,
    /// The Auftraggeber's system, through the API.
    System,
    /// A firm: its office, its Monteur or its offer page.
    Firm,
    /// The household, on its appointment page.
    Household,
    /// fieldlink itself: a deadline, a seal.
    Pass,
}

/// Who did something, as the history shows it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct By {
    /// The kind of actor.
    pub kind: ByKind,
    /// The coordinator's name, or the firm's.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub name: Option<String>,
    /// The firm's id, for `firm`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub firm: Option<String>,
}

// ── The job document ─────────────────────────────────────────────────────────

/// Where the work is done.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// The street, without the house number. The profile sets its length limit.
    pub street: String,
    /// The house number; 1 to 20 characters.
    pub house_number: String,
    /// What follows the house number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub addition: Option<String>,
    /// Exactly five digits.
    pub postcode: String,
    /// The town. The profile sets its length limit.
    pub town: String,
}

/// The customer at the site.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Customer {
    /// The name; 1 to 200 characters.
    pub name: String,
}

/// The device the job is about.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Device {
    /// The serial a scan is compared with.
    pub serial: String,
}

/// What a register counts in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub enum Unit {
    /// Kilowatt hours.
    #[serde(rename = "kWh")]
    KWh,
    /// Cubic metres.
    #[serde(rename = "m3")]
    M3,
}

/// One register of the device.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Register {
    /// 1 to 20 digits and `. : * -`, such as the OBIS code `1.8.1`.
    pub code: String,
    /// The unit of its readings.
    pub unit: Unit,
}

/// A job as a client states it. Unknown fields are refused; every fault of a
/// document is reported at once.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(example = json!({
    "type": "zaehlerwechsel",
    "reference": "PM-4711",
    "assets": ["DE0005620000000000000000000012345"],
    "not_before": "2026-12-01",
    "due": "2027-01-31",
    "site": { "street": "Hauptstraße", "house_number": "12", "addition": "a",
              "postcode": "48143", "town": "Musterstadt" },
    "customer": { "name": "E. Beispiel" },
    "device": { "serial": "1ESY1160123456" },
    "registers": [{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" }],
    "facts": []
}))]
#[serde(deny_unknown_fields)]
pub struct JobDocument {
    /// A job type of the catalogue.
    #[serde(rename = "type")]
    pub kind: String,
    /// The client's reference: opaque, stored byte for byte, the key of the job and
    /// the subject of its events; 1 to 200 characters.
    pub reference: String,
    /// The client's asset identifiers: opaque, at most 20.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<Vec<String>>,
    /// The earliest moment: `YYYY-MM-DD` or an RFC 3339 instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_before: Option<String>,
    /// The moment by which the work must be done: `YYYY-MM-DD` or an RFC 3339 instant.
    pub due: String,
    /// Where the work is done.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub site: Option<Site>,
    /// The operator-issued reference for a job at a registered site.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub site_ref: Option<String>,
    /// The customer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub customer: Option<Customer>,
    /// The device, where the job type compares a scan with its serial.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
    /// The registers; without any, the job type's own registers are taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registers: Option<Vec<Register>>,
    /// Facts of the visit the job type names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facts: Option<Vec<String>>,
    /// What to install, such as a class or a model: shown to the firm and the Monteur
    /// as written; at most 200 characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
}

/// Job documents, at most 1,000 and 5 MB.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct JobsRequest {
    /// The documents.
    #[schema(value_type = Vec<JobDocument>)]
    pub documents: Vec<Value>,
}

/// Whether to store.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DryRun {
    /// `true` checks and stores nothing.
    #[serde(default)]
    pub dry_run: bool,
}

// ── Arrivals ─────────────────────────────────────────────────────────────────

/// What a column of a spreadsheet can hold.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs, reason = "each variant is its field")]
pub enum Field {
    Reference,
    Type,
    Street,
    HouseNumber,
    StreetAndNumber,
    Addition,
    Postcode,
    Town,
    Customer,
    Serial,
    Registers,
    NotBefore,
    Due,
    Asset,
    SiteRef,
    Install,
}

/// What a column is mapped to: a field, or `ignore`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs, reason = "each variant is its field")]
pub enum MappingChoice {
    Reference,
    Type,
    Street,
    HouseNumber,
    StreetAndNumber,
    Addition,
    Postcode,
    Town,
    Customer,
    Serial,
    Registers,
    NotBefore,
    Due,
    Asset,
    SiteRef,
    Install,
    /// The user chose not to use the column.
    Ignore,
}

/// The choice for each column, by column index.
#[derive(Debug)]
pub struct MappingChoices;

impl utoipa::PartialSchema for MappingChoices {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::Schema> {
        use utoipa::openapi::schema::{ObjectBuilder, OneOfBuilder, Schema, Type};
        let choice = OneOfBuilder::new()
            .item(utoipa::openapi::Ref::from_schema_name("MappingChoice"))
            .item(ObjectBuilder::new().schema_type(Type::Null))
            .build();
        ObjectBuilder::new()
            .additional_properties(Some(Schema::OneOf(choice)))
            .description(Some(
                "By column index: a field, `ignore` for a column the user chose not to use, \
                 `null` for a column without a choice.",
            ))
            .into()
    }
}

impl ToSchema for MappingChoices {
    fn schemas(schemas: &mut Vec<(String, utoipa::openapi::RefOr<utoipa::openapi::Schema>)>) {
        schemas.push((
            MappingChoice::name().into_owned(),
            <MappingChoice as utoipa::PartialSchema>::schema(),
        ));
    }
}

/// One column of an uploaded spreadsheet.
#[derive(Debug, Serialize, ToSchema)]
pub struct ArrivalHeader {
    /// The column, counted from 0.
    pub index: usize,
    /// The header as the file has it.
    pub header: String,
    /// The column's first three values that are not empty.
    pub sample: Vec<String>,
}

/// A job type by id and name.
#[derive(Debug, Serialize, ToSchema)]
pub struct JobTypeName {
    /// The id.
    pub id: String,
    /// The German name.
    pub name: String,
}

/// An arrival's state.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ArrivalState {
    /// Uploaded; nothing is stored as a job.
    Open,
    /// Imported; its rows are gone.
    Committed,
}

/// Where an arrival came from.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ArrivalSource {
    /// Documents over the interface.
    Rest,
    /// A spreadsheet.
    Sheet,
}

/// An uploaded spreadsheet with its mapping.
#[derive(Debug, Serialize, ToSchema)]
pub struct ArrivalView {
    /// The arrival.
    pub id: Uuid,
    /// Where it came from.
    #[schema(value_type = ArrivalSource)]
    pub source: String,
    /// The file's name as it was uploaded.
    pub file_name: String,
    /// The rows below the header.
    pub rows: usize,
    /// The columns.
    pub headers: Vec<ArrivalHeader>,
    /// The choice for each column, by column index: a field, `ignore` for a column
    /// the user chose not to use, `null` for a column that was not recognised.
    #[schema(value_type = MappingChoices)]
    pub mapping: Value,
    /// Whether the mapping was remembered from an earlier file with these headers.
    pub mapping_remembered: bool,
    /// The job type of rows that name none.
    #[schema(required = true)]
    pub job_type: Option<String>,
    /// The job types to choose from.
    pub job_types: Vec<JobTypeName>,
    /// The fields that still need a column.
    #[schema(value_type = Vec<Field>)]
    pub missing_required: Vec<String>,
    /// The state.
    #[schema(value_type = ArrivalState)]
    pub state: String,
    /// The counts of the import, once committed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub summary: Option<ArrivalSummary>,
    /// The packages of the import as they are now, once committed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub packages: Option<Vec<Package>>,
}

/// A mapping to confirm.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(example = json!({ "mapping": { "0": "reference", "1": "street", "2": null }, "job_type": "zaehlerwechsel" }))]
pub struct MappingRequest {
    /// The choice for each column, by column index: a field, `ignore` for „nicht
    /// verwenden", `null` or absent for a column still without a choice.
    #[schema(value_type = MappingChoices)]
    pub mapping: std::collections::BTreeMap<String, Option<String>>,
    /// The job type of rows that name none.
    #[serde(default)]
    pub job_type: Option<String>,
}

/// A spreadsheet to upload.
#[derive(Debug, ToSchema)]
pub struct Upload {
    /// Delimited text as office software writes it, or `.xlsx`; at most 20 MB.
    #[schema(value_type = String, format = Binary)]
    pub file: Vec<u8>,
}

/// What became of a document or a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Valid; a dry run stops here.
    Ready,
    /// Stored.
    Created,
    /// The reference exists with identical content.
    Existing,
    /// The reference exists with other content; nothing changed.
    Conflict,
    /// Faults; nothing stored.
    Refused,
}

/// The counts of an arrival.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ArrivalSummary {
    /// Valid and new, in a dry run.
    pub ready: usize,
    /// Stored.
    pub created: usize,
    /// Already there with identical content.
    pub existing: usize,
    /// Already there with other content.
    pub conflict: usize,
    /// With faults.
    pub refused: usize,
    /// Of the ready or created: in a postcode no framework covers.
    pub uncovered: usize,
}

/// A fault of a row or a document.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RowFault {
    /// A JSON pointer into the job document.
    pub field: String,
    /// The column the field was read from, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub column: Option<usize>,
    /// The column's header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub header: Option<String>,
    /// The cell's value, at most 60 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub value: Option<String>,
    /// The stable code.
    pub code: String,
    /// The German sentence.
    pub sentence: String,
}

/// A document or a row that is not simply ready or created.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RowResult {
    /// The row as the spreadsheet numbers it; the header is row 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub row: Option<u32>,
    /// The position among the documents of the request, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub index: Option<usize>,
    /// The reference, where the document has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub reference: Option<String>,
    /// What became of it.
    pub outcome: Outcome,
    /// Whether an eligible routing scope covers the job.
    pub covered: bool,
    /// What is wrong.
    pub faults: Vec<RowFault>,
}

/// Unrouted jobs grouped by postcode or site-routing refusal.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UncoveredPostcode {
    /// The postcode for postal jobs, absent for site reference routing.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The number of ready or created jobs in it.
    pub count: usize,
    /// „Kein Rahmenvertrag deckt 48231 ab."
    pub sentence: String,
}

/// The result of a check or a commit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(example = json!({
    "arrival_id": "01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10",
    "dry_run": true,
    "summary": { "ready": 37, "created": 0, "existing": 0, "conflict": 0, "refused": 3, "uncovered": 1 },
    "rows": [{
        "row": 12, "reference": "PM-4721", "outcome": "refused", "covered": false,
        "faults": [{ "field": "/site/postcode", "column": 3, "header": "PLZ", "value": "4814",
                     "code": "invalid-postcode", "sentence": "Die Postleitzahl hat fünf Ziffern." }]
    }],
    "uncovered": [{ "postcode": "48231", "count": 1, "sentence": "Kein Rahmenvertrag deckt 48231 ab." }]
}))]
pub struct ArrivalResult {
    /// The arrival, where one is stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub arrival_id: Option<Uuid>,
    /// Whether nothing was stored.
    pub dry_run: bool,
    /// The counts.
    pub summary: ArrivalSummary,
    /// Only what is not ready or created, at most 500.
    pub rows: Vec<RowResult>,
    /// Set when more than 500 rows need attention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub truncated: Option<bool>,
    /// The postcodes of ready or created jobs no framework covers.
    #[serde(default)]
    pub uncovered: Vec<UncoveredPostcode>,
    /// The packages a commit proposed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub packages: Option<Vec<Package>>,
}

// ── Jobs ─────────────────────────────────────────────────────────────────────

/// A job's state.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    /// Arrived and stored.
    Created,
    /// Its package is called off.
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

/// A job in a list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobListItem {
    /// The job.
    pub id: Uuid,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_name: String,
    /// The state.
    #[schema(value_type = JobState)]
    pub state: String,
    /// The German label of the state.
    pub state_label: String,
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The town.
    #[schema(required = true)]
    pub town: Option<String>,
    /// The customer's name.
    #[schema(required = true)]
    pub customer_name: Option<String>,
    /// The device's serial.
    #[schema(required = true)]
    pub serial: Option<String>,
    /// The moment by which the work must be done, as the document states it.
    pub due: String,
    /// The firm whose framework covers the job.
    #[schema(required = true)]
    pub firm: Option<String>,
    /// The firm's name.
    #[schema(required = true)]
    pub firm_name: Option<String>,
    /// The job's package.
    #[schema(required = true)]
    pub package_id: Option<Uuid>,
    /// Whether a framework covers the job.
    pub covered: bool,
    /// Whether a visit is open.
    pub visit_open: bool,
    /// How many visits ended with an outcome instead of the work.
    pub failed_visits: u32,
    /// When an `erasure@1` took the household's data: name and address are then
    /// empty, and the record and the result documents answer `erased`.
    #[schema(required = true)]
    pub erased_at: Option<String>,
    /// The acceptance date of the current notice while the job is submitted.
    #[schema(required = true)]
    pub accept_by: Option<String>,
    /// Whether a person is asked to look at the job: a kept photo or the sample.
    pub marked: bool,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
}

/// A page of jobs.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct JobList {
    /// The jobs, oldest first.
    pub items: Vec<JobListItem>,
    /// Pass as `cursor` for the next page; `null` on the last.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// Which jobs to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct JobQuery {
    /// Matches reference, serial, street, postcode and customer by prefix, without
    /// regard to case.
    pub q: Option<String>,
    /// Only jobs in this state.
    #[param(value_type = Option<JobState>)]
    pub state: Option<String>,
    /// Only jobs of this package.
    pub package: Option<Uuid>,
    /// `true`: only jobs a framework covers; `false`: only those none covers.
    pub covered: Option<bool>,
    /// `true`: only jobs a person is asked to look at.
    pub marked: Option<bool>,
    /// Only the job of this reference, matched exactly.
    pub reference: Option<String>,
    /// `true`: only jobs with a notice, ordered by their latest notice, newest first.
    pub noticed: Option<bool>,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 100 unless stated, at most 500.
    pub limit: Option<i64>,
}

/// Which jobs waiting for acceptance to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceQuery {
    /// `true`: only marked jobs; `false`: only the others.
    pub marked: Option<bool>,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 50 unless stated, at most 200.
    pub limit: Option<i64>,
}

/// Which statements to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct StatementQuery {
    /// Only this firm's.
    pub firm: Option<String>,
    /// Only those in this state.
    #[param(value_type = Option<StatementState>)]
    pub state: Option<String>,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 50 unless stated, at most 200.
    pub limit: Option<i64>,
}

/// Which lines of a statement to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LinesQuery {
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 100 unless stated, at most 500.
    pub limit: Option<i64>,
}

/// One change of a job's state.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HistoryEntry {
    /// The position in the job's history, from 1.
    pub seq: i32,
    /// When, RFC 3339.
    pub at: String,
    /// The state before; `null` for the arrival.
    #[schema(required = true, value_type = Option<JobState>)]
    pub from: Option<String>,
    /// The state after.
    #[schema(value_type = JobState)]
    pub to: String,
    /// What changed it: `arrived`, `called-off`, `taken`, `declined`, `no-answer`,
    /// `mail-not-sent`, `cancelled`, `submitted`, `visit-failed`, `failed`,
    /// `visit-abandoned`, `flag-seen`, `accepted`, `returned`, `settled`,
    /// `line-objected`, `agreed`, `announced`, `day-requested`, `alternative-taken`,
    /// `client-stated`, `disputed`, `resolved`, `erased`. A failed visit, an acknowledgement, an
    /// objection to a line, an appointment and a household's wish leave the state as
    /// it was.
    pub cause: String,
    /// The German label of the cause.
    pub label: String,
    /// The reason the client gave, for `cancelled`; it is read here and nowhere
    /// else, since no event carries a person's words.
    #[schema(required = true)]
    pub reason: Option<String>,
    /// Who did it.
    pub by: By,
}

/// A job with its document and history.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Job {
    /// What a list shows.
    #[serde(flatten)]
    pub item: JobListItem,
    /// The document as stored: reference and assets byte for byte.
    #[schema(value_type = JobDocument)]
    pub document: Value,
    /// The catalogue version the job was created under.
    pub catalog_version: String,
    /// The earliest moment, as the document states it.
    #[schema(required = true)]
    pub not_before: Option<String>,
    /// How the job type's appointment comes about.
    pub policy: AppointmentPolicy,
    /// The day the firm agreed with the customer or announced.
    #[schema(required = true)]
    pub agreed: Option<AgreedAppointment>,
    /// The household's open wish for another day.
    #[schema(required = true)]
    pub day_request: Option<DayRequest>,
    /// The work order the job is a line of.
    #[schema(required = true)]
    pub work_order: Option<JobWorkOrder>,
    /// When the job's live household link was made, RFC 3339.
    #[schema(required = true)]
    pub household_link_at: Option<String>,
    /// When the job arrived, RFC 3339.
    pub created_at: String,
    /// Every change of state, oldest first.
    pub history: Vec<HistoryEntry>,
    /// The failed visit that ends a job of this type.
    pub attempts_allowed: u32,
    /// The visits, oldest first.
    pub visits: Vec<VisitView>,
    /// The result, once the job is submitted or has failed.
    #[schema(required = true)]
    pub result: Option<ResultRef>,
    /// What a person is asked to look at.
    pub flags: Vec<Flag>,
    /// The notice of the latest submission.
    #[schema(required = true)]
    pub notice: Option<Notice>,
    /// Every notice, oldest first.
    pub notices: Vec<Notice>,
    /// The acceptance.
    #[schema(required = true)]
    pub acceptance: Option<Acceptance>,
    /// The objections, oldest first.
    pub objections: Vec<Objection>,
    /// Why a person is asked to look at the job.
    pub marks: Vec<Mark>,
    /// How often an objection returned the job.
    pub returns: u32,
    /// Working days left until the acceptance date ends, today included, while the
    /// job waits for acceptance; `null` otherwise.
    #[schema(required = true)]
    pub working_days_left: Option<u32>,
    /// Every result, oldest first; `result` is the newest.
    pub results: Vec<ResultEntry>,
    /// What the job earns.
    pub money: JobMoney,
}

/// The work order a job is a line of, as the job's page shows it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct JobWorkOrder {
    /// The work order.
    pub id: Uuid,
    /// The register's reference of the request.
    pub reference: String,
    /// The job's line.
    pub line: String,
    /// The register's id of the site.
    pub site: String,
    /// Why the work is due, in German.
    #[schema(required = true)]
    pub cause_label: Option<String>,
    /// The register's plan.
    #[schema(required = true)]
    pub plan: Option<String>,
    /// The register's lot.
    #[schema(required = true)]
    pub lot: Option<String>,
    /// The German label of the work order's state.
    pub state_label: String,
    /// Every line of the visit, in the order of the request.
    pub lines: Vec<JobWorkLine>,
}

/// A line of a work order.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct JobWorkLine {
    /// The register's id of the line.
    pub id: String,
    /// The job that does it.
    pub job_id: Uuid,
    /// The German label of the kind of work.
    pub kind_label: String,
    /// The requested device's serial.
    #[schema(required = true)]
    pub serial: Option<String>,
    /// The German label of the line's state.
    pub state_label: String,
}

/// A `work-request@1` Request: one visit, a line per device.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct WorkRequest {
    /// `work-request@1`.
    pub profile: String,
    /// The register's reference, 1 to 128 characters; the subject of every event.
    pub client_reference: String,
    /// `id`, and `metering_point` and `address` where the register has them.
    #[schema(value_type = Object)]
    pub site: Value,
    /// `code`, and the register's `plan` and `lot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>, nullable = false)]
    pub cause: Option<Value>,
    /// The first day the work may be done, `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub earliest_date: Option<String>,
    /// The last day, `YYYY-MM-DD`.
    pub due_date: String,
    /// 0 to 4; not read, since the due day decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub priority: Option<u8>,
    /// `none-needed`, `met`, or `pending`, which is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub market_precondition: Option<String>,
    /// 1 to 20 lines: `id`, `kind`, `medium`, `device`, `install`, `metering_point`.
    #[schema(value_type = Vec<Object>)]
    pub lines: Vec<Value>,
    /// The sender's own members; not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>, nullable = false)]
    pub extensions: Option<Value>,
}

/// `work-request@1`: the state of a work order, the same in the answer, the event and
/// the read.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct WorkOrder {
    /// `work-request@1`.
    pub profile: String,
    /// The register's reference.
    pub client_reference: String,
    /// `id`: the work order, for `GET /api/v1/workOrder/{id}`.
    #[schema(value_type = Object)]
    pub work_order: Value,
    /// `acknowledged`, `inProgress`, `completed`, `partial`, `failed` or `cancelled`.
    pub state: String,
    /// One outcome per requested line, in its order.
    #[schema(value_type = Vec<Object>)]
    pub lines: Vec<Value>,
    /// The id of the firm at work, if it is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub firm: Option<String>,
    /// `code` and `text`, when a line was not done.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>, nullable = false)]
    pub reason: Option<Value>,
    /// When the state was reached, RFC 3339 in UTC.
    pub at: String,
    /// `de.fieldlink`: the job and the result document of each line.
    #[schema(value_type = Object)]
    pub extensions: Value,
}

/// An `erasure@1` `CloudEvent` in structured mode; other attributes are allowed.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErasureEvent {
    /// `1.0`.
    pub specversion: String,
    /// The event's id; with `source`, it names the erasure in the Confirmation.
    pub id: String,
    /// The sending deployment.
    pub source: String,
    /// The sender's type; not read.
    #[serde(rename = "type")]
    pub kind: String,
    /// `urn:open-utility-stack:erasure:1`.
    pub dataschema: String,
    /// The `erasure@1` document.
    pub data: Value,
}

/// What was kept, by which norm, until when.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErasureRetained {
    /// `invoices`: the Gutschriften with the job's reference.
    pub category: String,
    /// The norm.
    pub basis: String,
    /// The last day, `YYYY-MM-DD`.
    pub until: String,
}

/// The `erasure@1` Confirmation: what fieldlink did with the household's data.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErasureConfirmation {
    /// `erasure@1`.
    pub profile: String,
    /// The erasure's `subject`, as sent.
    pub subject: Value,
    /// The erasure's `CloudEvent` `id`.
    pub erasure: String,
    /// `fieldlink`.
    pub consumer: String,
    /// When, RFC 3339 in UTC.
    pub done_at: String,
    /// `none-held`, `anonymised` or `retained`.
    pub outcome: String,
    /// With `retained`: the Gutschriften kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub retained: Option<Vec<ErasureRetained>>,
}

/// Why a job is cancelled.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CancelRequest {
    /// The reason, 1 to 500 characters.
    pub reason: String,
}

/// Which firm does a job, and why.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Assignment {
    /// Whether a framework covers the job's postcode and job type.
    pub covered: bool,
    /// The firm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub firm: Option<String>,
    /// The firm's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub firm_name: Option<String>,
    /// The lot the postcode lies in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub lot: Option<String>,
    /// The German sentence.
    pub sentence: String,
}

/// One unmet requirement.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EligibilityReason {
    /// `nachweis-missing`, `nachweis-not-reviewed`, `nachweis-not-yet-valid`,
    /// `nachweis-expired` or `nachweis-out-of-scope`.
    pub code: String,
    /// `firm` or `person`.
    pub subject: String,
    /// The required Nachweis kind.
    pub nachweis: String,
    /// The required scope.
    #[schema(required = true)]
    pub scope: Option<String>,
    /// The last valid day of an expired record.
    #[schema(required = true)]
    pub until: Option<String>,
    /// The first day on which waiting cures the reason.
    #[schema(required = true)]
    pub from: Option<String>,
    /// The German sentence.
    pub sentence: String,
}

/// The answer to „Darf die Firma?".
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Eligibility {
    /// The catalogue version the answer was decided under.
    pub catalog: String,
    /// The job type.
    pub job: String,
    /// The day asked about.
    pub on: String,
    /// Whether the work is allowed.
    pub eligible: bool,
    /// The unmet requirements.
    pub reasons: Vec<EligibilityReason>,
    /// The earliest day on which every reason is cured, if waiting alone cures all.
    #[schema(required = true)]
    pub from: Option<String>,
}

/// Who does a job and whether they may.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Why {
    /// The firm and the lot.
    pub assignment: Assignment,
    /// „Darf die Firma?" on the job's due day; `null` without a firm.
    #[schema(required = true)]
    pub eligibility: Option<Eligibility>,
}

// ── packages ───────────────────────────────────────────────────────────────────

/// How many jobs of a package lie in one street.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Street {
    /// The postcode.
    pub postcode: String,
    /// The street, without any house number.
    pub street: String,
    /// The number of jobs.
    pub count: usize,
}

/// One unit price.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PriceLine {
    /// The price item.
    pub item: String,
    /// The German label, such as „je erledigtem Auftrag".
    pub label: String,
    /// The amount in euros, such as `38.50`.
    pub amount: String,
}

/// Why a package is unplaced.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Reason {
    /// `no-capacity`, `outside-area`, `price`, `other`, `no-answer` or `mail-not-sent`.
    pub code: String,
    /// The German label.
    pub label: String,
}

/// A package's state.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PackageState {
    /// Formed from an arrival, not yet called off.
    Proposed,
    /// Called off, waiting for the answer.
    Offered,
    /// Taken by the firm.
    Taken,
    /// The firm cannot take it or did not answer in time, or its e-mail did not arrive.
    Unplaced,
}

/// Jobs of one arrival, one firm and one job type.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Package {
    /// The package.
    pub id: Uuid,
    /// The state.
    #[schema(value_type = PackageState)]
    pub state: String,
    /// The German label of the state.
    pub state_label: String,
    /// The firm.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_name: String,
    /// The number of jobs that are not cancelled. A package without any is not listed.
    pub count: usize,
    /// The postcodes, each once, in order.
    pub postcodes: Vec<String>,
    /// The streets with their counts.
    pub streets: Vec<Street>,
    /// The earliest day a job may be done.
    #[schema(required = true)]
    pub not_before: Option<String>,
    /// The last day a job is due.
    pub last_due: String,
    /// The unit prices.
    pub prices: Vec<PriceLine>,
    /// When the firm is paid, in the framework's words.
    pub payment_term: String,
    /// When it was last called off, RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub offered_at: Option<String>,
    /// When the answer deadline ends, RFC 3339: the end of the last day to answer in
    /// Europe/Berlin, itself no longer in time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub answer_due: Option<String>,
    /// When the firm answered or the deadline passed, RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub answered_at: Option<String>,
    /// Why it is unplaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub reason: Option<Reason>,
    /// The firm's note to its reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub note: Option<String>,
    /// The asset register's plan, for a package of requested work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub plan: Option<String>,
    /// What happened to the package, oldest first; only when one package is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub history: Option<Vec<PackageHistoryEntry>>,
    /// „Darf die Firma?" on the last due day; only when one package is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub eligibility: Option<Eligibility>,
    /// The catalogue version it was formed or last called off under.
    pub catalog_version: String,
    /// The framework version it was formed or last called off under.
    pub framework_version: String,
}

/// One step of a package's life.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackageHistoryEntry {
    /// When, RFC 3339.
    pub at: String,
    /// The state the package came into.
    #[schema(value_type = PackageState)]
    pub state: String,
    /// What brought it there: `proposed`, `called-off`, `taken`, `declined`, `no-answer` or
    /// `mail-not-sent`.
    pub cause: String,
    /// The German label of the cause.
    pub label: String,
}

/// packages.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PackageList {
    /// The packages, newest first.
    pub items: Vec<Package>,
}

/// Which packages to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PackageQuery {
    /// Only packages in this state.
    #[param(value_type = Option<PackageState>)]
    pub state: Option<String>,
}

// ── Inbox and events ─────────────────────────────────────────────────────────

/// What the one button of an inbox row does.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InboxAction {
    /// The button's German label.
    pub label: String,
    /// What it does.
    #[schema(value_type = InboxActionKind)]
    pub kind: String,
}

/// The action of an inbox row.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum InboxActionKind {
    /// Call the package off again.
    CallOff,
    /// Show the jobs.
    ShowJobs,
    /// Show the job.
    ShowJob,
    /// Show the subscription's delivery log.
    ShowSubscription,
    /// Send the firm a workspace link again.
    SendFirmLink,
    /// Show the statement.
    ShowStatement,
}

/// The kind of an inbox row.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum InboxKind {
    /// A package no firm has.
    PackageUnplaced,
    /// Jobs in a postcode no framework covers.
    JobsUncovered,
    /// A photo that was kept with a reason although it is not sharp.
    PhotoKept,
    /// A job that failed.
    JobFailed,
    /// A subscription that paused by itself.
    SubscriptionPaused,
    /// A firm's workspace link whose e-mail could not be sent.
    FirmLinkNotSent,
    /// A submitted job a person is asked to look at: the sample picked it.
    JobMarked,
    /// A job returned for the second time or more.
    JobReturnedAgain,
    /// A firm objected to a line or a statement.
    LineObjected,
    /// A statement that could not be computed.
    StatementRefused,
}

/// Something that needs a person.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InboxItem {
    /// What it is.
    #[schema(value_type = InboxKind)]
    pub kind: String,
    /// The German title.
    pub title: String,
    /// The reason, a German sentence.
    pub reason: String,
    /// Since when, RFC 3339.
    pub since: String,
    /// The package, for `package-unplaced`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub package_id: Option<Uuid>,
    /// The postcodes, for `jobs-uncovered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub postcodes: Option<Vec<String>>,
    /// The number of jobs.
    pub count: usize,
    /// The job, for `photo-kept` and `job-failed`.
    #[schema(required = true)]
    pub job_id: Option<Uuid>,
    /// The flag „Gesehen" acknowledges, for `photo-kept` and `job-failed`.
    #[schema(required = true)]
    pub flag_id: Option<Uuid>,
    /// The subscription, for `subscription-paused`.
    #[schema(required = true)]
    pub subscription_id: Option<Uuid>,
    /// The firm's id, for `firm-link-not-sent`, `line-objected` and `statement-refused`.
    #[schema(required = true)]
    pub firm: Option<String>,
    /// The firm's name, whenever `firm` is set.
    #[schema(required = true)]
    pub firm_name: Option<String>,
    /// The statement, for `line-objected` and `statement-refused`.
    #[schema(required = true)]
    pub statement_id: Option<String>,
    /// The one action.
    pub action: InboxAction,
}

/// What needs a person.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Inbox {
    /// Unplaced packages, uncovered jobs by postcode, then flags, paused subscriptions
    /// and links that were not sent.
    pub items: Vec<InboxItem>,
}

/// The data of an event: an object whose keys its type's schema states.
#[derive(Debug)]
pub struct EventData;

impl utoipa::PartialSchema for EventData {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::Schema> {
        use utoipa::openapi::schema::{AdditionalProperties, ObjectBuilder};
        ObjectBuilder::new()
            .additional_properties(Some(AdditionalProperties::FreeForm(true)))
            .into()
    }
}

impl ToSchema for EventData {}

fn event_example() -> Value {
    serde_json::json!({
        "specversion": "1.0",
        "id": "01938f2e-7c1a-7b3e-9d43-0d6f1f4f2a10",
        "source": "urn:fieldlink:fieldlinkd:tenant:stadtwerke-musterstadt",
        "type": crate::kinds::JOB_PLACED.as_str(),
        "time": "2026-11-19T07:05:00Z",
        "subject": "PM-4711",
        "datacontenttype": "application/json",
        "dataschema": crate::kinds::JOB_PLACED.dataschema(),
        "dataclassification": "confidential",
        "dataregulation": "GDPR",
        "datacategory": "standard",
        "sequence": "2",
        "partitionkey": "PM-4711",
        "data": {
            "job_id": "01938f2e-0000-7000-8000-000000000001", "client_reference": "PM-4711",
            "firm": "elektro-meier",
            "firm_name": "Elektro Meier GmbH", "package_id": "01938f2e-0000-7000-8000-000000000002"
        }
    })
}

/// A recorded change as a CloudEvents 1.0 envelope in structured-mode JSON. Route on
/// `dataschema`; correlate on `data.client_reference`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(example = event_example)]
pub struct Event {
    /// `1.0`.
    pub specversion: String,
    /// The id, a UUID v7.
    pub id: Uuid,
    /// `urn:fieldlink:fieldlinkd:tenant:<auftraggeber id>`.
    pub source: String,
    /// `de.fieldlink.<aggregate>.<fact>`, such as `de.fieldlink.job.created`.
    #[serde(rename = "type")]
    pub kind: String,
    /// When, RFC 3339 in UTC, from the service's clock.
    pub time: String,
    /// The aggregate: the client's reference for a job event, else the package's,
    /// statement's, subscription's or erasure's id.
    pub subject: String,
    /// `application/json`.
    pub datacontenttype: String,
    /// The schema of `data`: a role contract's URI (`urn:open-utility-stack:appointment:1`
    /// for a visit fact), or fieldlink's own under `https://fieldlink.dev/schemas/events/v1/`.
    pub dataschema: String,
    /// `confidential`, or `public` for the test event.
    pub dataclassification: String,
    /// `GDPR` when the data is about a household's order or a firm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub dataregulation: Option<String>,
    /// `standard` with `dataregulation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub datacategory: Option<String>,
    /// For a job event: its position among the job's events, from `1` without a gap,
    /// zero-padded to ten digits so that it sorts as a string (`0000000001`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub sequence: Option<String>,
    /// The subject, so a broker keeps an aggregate's events in order.
    pub partitionkey: String,
    /// One id per command: the events one request caused share it.
    pub correlationid: Uuid,
    /// The `id` of the received event that caused this one, such as an erasure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub causationid: Option<String>,
    /// Who acted (CloudEvents Auth Context): `user`, `app_user`, `service_account`,
    /// `unauthenticated` (a household on its page) or `system`.
    pub authtype: String,
    /// `operator:<id>`, `firm:<id>`, a machine's `sub` or `token:<16 hex>`; absent for
    /// `unauthenticated` and `system`.
    /// A firm's work names the firm, never the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub authid: Option<String>,
    /// The data of the type. It never holds an address, a customer's name or a serial.
    #[schema(value_type = EventData)]
    pub data: Value,
}

/// A page of events.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EventList {
    /// The events in the order they were recorded.
    pub items: Vec<Event>,
    /// The position after the last event of this page: pass it as `after` to read on.
    /// With no event on the page it is the `after` that was asked.
    pub next: i64,
}

/// Which events to read.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EventQuery {
    /// Only events after this position: the `next` of the page before; 0 or absent reads from the start.
    pub after: Option<i64>,
    /// Entries per page: 100 unless stated, at most 500.
    pub limit: Option<i64>,
    /// Only the events of this subject, matched exactly: a job's or a package's id.
    pub subject: Option<String>,
}

// ── The offer ────────────────────────────────────────────────────────────────

/// What a firm may know of a package before it takes it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PackagePublic {
    /// The job type's German name.
    pub job_type_name: String,
    /// The number of jobs.
    pub count: usize,
    /// The postcodes.
    pub postcodes: Vec<String>,
    /// The streets with their counts; never a house number.
    pub streets: Vec<Street>,
    /// The earliest day a job may be done.
    #[schema(required = true)]
    pub not_before: Option<String>,
    /// The last day a job is due.
    pub last_due: String,
    /// The unit prices.
    pub prices: Vec<PriceLine>,
    /// When the firm is paid.
    pub payment_term: String,
}

/// A job of a package the firm has taken.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OfferJob {
    /// The client’s reference on the placed job.
    pub reference: String,
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// What follows the house number.
    #[schema(required = true)]
    pub addition: Option<String>,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The town.
    #[schema(required = true)]
    pub town: Option<String>,
    /// The customer's name.
    #[schema(required = true)]
    pub customer_name: Option<String>,
    /// The device's serial.
    #[schema(required = true)]
    pub serial: Option<String>,
    /// The moment by which the work must be done.
    pub due: String,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
}

/// The state of an offer.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OfferState {
    /// Waiting for the firm's answer.
    Offered,
    /// Taken.
    Taken,
    /// The firm cannot take it, or the deadline passed.
    Unplaced,
}

/// The Auftraggeber by name.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OfferAuftraggeber {
    /// The name.
    pub name: String,
}

/// An offer as its link shows it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Offer {
    /// The state.
    #[schema(value_type = OfferState)]
    pub state: String,
    /// Who offers.
    pub auftraggeber: OfferAuftraggeber,
    /// The package, without anything that identifies a customer.
    pub package: PackagePublic,
    /// When the answer deadline ends, RFC 3339: the end of the last day to answer in
    /// Europe/Berlin, itself no longer in time.
    pub answer_due: String,
    /// When the firm answered or the deadline passed, RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub answered_at: Option<String>,
    /// Why it is unplaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub reason: Option<Reason>,
    /// The firm's own note to its reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub note: Option<String>,
    /// The jobs by postcode, street and house number; only once the package is taken, and
    /// no longer than 14 days after its last due day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub jobs: Option<Vec<OfferJob>>,
}

/// Why a firm does not take a package.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeclineCode {
    /// „Keine Kapazität".
    NoCapacity,
    /// „Außerhalb unseres Gebiets".
    OutsideArea,
    /// „Der Preis passt nicht".
    Price,
    /// „Anderes"; needs `note`.
    Other,
}

/// That a firm cannot take a package.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclineRequest {
    /// The reason.
    #[schema(value_type = DeclineCode)]
    pub reason: String,
    /// A sentence; required for `other`, at most 500 characters.
    #[serde(default)]
    pub note: Option<String>,
}

/// Which picture of a photo to read.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PhotoQuery {
    /// 480 for a rendition 480 pixels wide, the original when it is no wider;
    /// absent for the original.
    pub w: Option<u32>,
}

/// The bytes of a JPEG file.
#[derive(Debug, ToSchema)]
#[schema(value_type = String, format = Binary)]
pub struct Jpeg(pub Vec<u8>);

/// An empty JSON object.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

// ── Development mode ─────────────────────────────────────────────────────────

/// Whom development mode hands a token for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DevRole {
    /// A person coordinating work.
    Coordinator,
    /// A client system.
    System,
    /// A system that reads events.
    Subscriber,
    /// A firm's office.
    Firm,
    /// A Monteur.
    Monteur,
}

/// A token for a role.
#[derive(Debug, Serialize, ToSchema)]
pub struct DevSession {
    /// The bearer token. For `firm` and `monteur` it is a link key made for this
    /// answer; the development key handed out before it is ended.
    pub token: String,
    /// Whose it is.
    pub role: DevRole,
}

/// Which role to be.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DevSessionQuery {
    /// `coordinator` unless stated.
    #[param(value_type = Option<DevRole>)]
    pub role: Option<String>,
    /// The firm, for `firm` and `monteur`; `elektro-meier` unless stated.
    pub firm: Option<String>,
    /// The person of the firm, for `monteur`; `jonas-keller` unless stated.
    pub person: Option<String>,
}

/// What a sample photo stands for.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SamplePhotoFor {
    /// The removed meter.
    Old,
    /// The installed meter.
    New,
    /// A door that is locked.
    Door,
    /// Anything.
    Any,
}

/// A sample photo of development mode.
#[derive(Debug, Serialize, ToSchema)]
pub struct SamplePhoto {
    /// The file's name, as the address takes it.
    pub name: String,
    /// The German label.
    pub label: String,
    /// What it stands for.
    #[serde(rename = "for")]
    pub stands_for: SamplePhotoFor,
    /// Whether it is the picture taken with a moving hand.
    pub blurred: bool,
    /// The file's size.
    pub bytes: u64,
}

/// The sample photos.
#[derive(Debug, Serialize, ToSchema)]
pub struct SamplePhotoList {
    /// The photos.
    pub items: Vec<SamplePhoto>,
}

/// Which job's serial to give.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SampleScanQuery {
    /// The job.
    pub job: Uuid,
}

/// A job's serial as a scan would hold it.
#[derive(Debug, Serialize, ToSchema)]
pub struct SampleScan {
    /// The serial as it is typed.
    pub typed: String,
    /// The serial inside the frame of a meter's label.
    pub label: String,
}

/// A message the test receiver got.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SinkMessage {
    /// When, RFC 3339.
    pub received_at: String,
    /// The header `webhook-id`.
    pub webhook_id: String,
    /// The header `webhook-timestamp`.
    pub webhook_timestamp: String,
    /// The event's type.
    #[serde(rename = "type")]
    pub kind: String,
    /// The event's subject.
    #[schema(required = true)]
    pub subject: Option<String>,
    /// Whether the signature verifies with a secret of a subscription to this route.
    pub signature_valid: bool,
    /// The envelope.
    #[schema(value_type = Object)]
    pub body: Value,
}

/// What the test receiver got.
#[derive(Debug, Serialize, ToSchema)]
pub struct SinkList {
    /// The last 100 messages, newest first.
    pub items: Vec<SinkMessage>,
}

/// An e-mail in the outbox.
#[derive(Debug, Serialize, ToSchema)]
pub struct MailSummary {
    /// The message.
    pub id: Uuid,
    /// The recipient.
    pub to: String,
    /// The subject.
    pub subject: String,
    /// When it was written, RFC 3339.
    pub created_at: String,
}

/// The outbox.
#[derive(Debug, Serialize, ToSchema)]
pub struct MailList {
    /// The messages, newest first.
    pub items: Vec<MailSummary>,
}

/// An e-mail as its recipient sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct Mail {
    /// The envelope.
    #[serde(flatten)]
    pub summary: MailSummary,
    /// The plain text.
    pub text: String,
    /// The HTML part.
    pub html: String,
    /// The links of the plain text.
    pub links: Vec<String>,
}

/// The time to set.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ClockSet {
    /// An RFC 3339 instant.
    pub now: String,
}

/// How far to advance.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ClockAdvance {
    /// Whole days.
    #[serde(default)]
    pub days: Option<u32>,
    /// Whole hours.
    #[serde(default)]
    pub hours: Option<u32>,
}

// ── The visit, as the Auftraggeber and the firm see it ───────────────────────

/// A code with its German label.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Label {
    /// The stable code.
    pub code: String,
    /// The German label.
    pub label: String,
}

/// Where a job's result is read.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResultRef {
    /// The document's shape, such as `device-change.v1`.
    pub shape: String,
    /// `sha256:` and 64 hex digits over the stored bytes.
    pub digest: String,
    /// The absolute address of `GET /api/v1/jobs/{id}/result`.
    pub href: String,
    /// When the result was stored, RFC 3339.
    pub created_at: String,
}

/// The kind of a job's flag.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FlagKind {
    /// A photo was kept with a reason although it is not sharp.
    PhotoKept,
    /// The job failed.
    JobFailed,
    /// The framework's sample picked the job.
    Sample,
    /// The job was returned a second time or more.
    ReturnedAgain,
    /// The firm objected to a line of the job.
    LineObjected,
}

/// What a person is asked to look at on a job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Flag {
    /// The flag.
    pub id: Uuid,
    /// What it is about.
    pub kind: FlagKind,
    /// The German sentence.
    pub sentence: String,
    /// Since when, RFC 3339.
    pub created_at: String,
    /// When a person acknowledged it, RFC 3339.
    #[schema(required = true)]
    pub seen_at: Option<String>,
}

/// A visit's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum VisitState {
    /// Begun and not ended.
    Open,
    /// Ended with complete evidence.
    Submitted,
    /// Ended with an outcome instead of the work.
    Failed,
    /// Taken back; it counts nothing.
    Abandoned,
}

/// The person who did a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitPerson {
    /// The person's id in the firm's data-directory entry.
    pub id: String,
    /// The person's name.
    pub name: String,
}

/// Why a photo was kept although it is not sharp.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KeptView {
    /// The reason chosen on site.
    pub reason: Label,
    /// What was written to it.
    #[schema(required = true)]
    pub note: Option<String>,
}

/// A stored photo with its measure.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PhotoView {
    /// `sha256:` and 64 hex digits over the stored bytes; the photo routes take it.
    pub digest: String,
    /// The file's size.
    pub bytes: u32,
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// The measure the service took.
    pub sharpness: u32,
    /// The threshold the measure was held against.
    pub threshold: u32,
    /// Whether the measure reached the threshold.
    pub sharp: bool,
    /// Why it was kept although not sharp.
    #[schema(required = true)]
    pub kept: Option<KeptView>,
}

/// How a serial came to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Entered {
    /// A code was read.
    Scanned,
    /// The text was typed.
    Typed,
}

/// A scan of a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScanView {
    /// Exactly what was read or typed.
    pub raw: String,
    /// What the comparison used: the label's identification number, or the text
    /// without surrounding blanks.
    pub serial: String,
    /// How it came to be.
    pub entered: Entered,
    /// The serial the job expects, where the capture compares.
    #[schema(required = true)]
    pub expected: Option<String>,
}

/// One reading of a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReadingView {
    /// The register's code.
    pub register: String,
    /// The register's unit.
    pub unit: Unit,
    /// The digits as typed, with a dot.
    pub value: String,
}

/// The chosen option of a choice.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChoiceView {
    /// The option's id.
    pub option: String,
    /// The option's German label.
    pub label: String,
}

/// The kind of a capture that the field app records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RecordedKind {
    /// A reviewed device record in canonical base64.
    Opaque,
    /// A short catalogue-defined text value.
    Text,
    /// A scanned or typed code.
    Scan,
    /// A reading per register.
    Reading,
    /// A photo.
    Photo,
    /// One of the stated options.
    Choice,
}

/// One capture of a submitted visit. Of `scan`, `readings`, `photo` and `choice` the
/// one of its kind is set.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CaptureView {
    /// The short text for a text capture. Device record bytes travel in the receiver result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The step's id.
    pub step: String,
    /// The step's German label.
    pub step_label: String,
    /// The capture's id.
    pub capture: String,
    /// The capture's German label.
    pub label: String,
    /// The capture's kind.
    pub kind: RecordedKind,
    /// The scan.
    #[schema(required = true)]
    pub scan: Option<ScanView>,
    /// The readings, in the job's order.
    #[schema(required = true)]
    pub readings: Option<Vec<ReadingView>>,
    /// The photo.
    #[schema(required = true)]
    pub photo: Option<PhotoView>,
    /// The choice.
    #[schema(required = true)]
    pub choice: Option<ChoiceView>,
}

/// „Darf er?" for a closed visit, on the day it began.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitEligibility {
    /// The firm.
    pub firm: Eligibility,
    /// The person.
    pub person: Eligibility,
}

/// A visit of a job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitView {
    /// The visit.
    pub id: Uuid,
    /// Which visit of the job it is, from 1.
    pub attempt: u32,
    /// The state.
    pub state: VisitState,
    /// When it began, RFC 3339.
    pub started_at: String,
    /// When the service received its end, RFC 3339.
    #[schema(required = true)]
    pub ended_at: Option<String>,
    /// When the phone says it finished, RFC 3339; `null` when it said nothing.
    #[schema(required = true)]
    pub finished_at: Option<String>,
    /// The firm's id.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// Who did it; `null` while the visit is open.
    #[schema(required = true)]
    pub person: Option<VisitPerson>,
    /// The outcome of a failed visit.
    #[schema(required = true)]
    pub outcome: Option<Label>,
    /// The outcome's reason.
    #[schema(required = true)]
    pub reason: Option<Label>,
    /// Who is responsible for a failed visit: as resolved, else as the outcome says.
    #[schema(required = true)]
    pub responsible: Option<Label>,
    /// The customer's dispute of a failed visit.
    #[schema(required = true)]
    pub dispute: Option<VisitDispute>,
    /// Whether a statement line holds the failed visit: a dispute is then refused.
    pub on_statement: bool,
    /// What the Monteur wrote to the outcome.
    #[schema(required = true)]
    pub note: Option<String>,
    /// The outcome's photo.
    #[schema(required = true)]
    pub outcome_photo: Option<PhotoView>,
    /// The evidence in step order; empty unless the visit was submitted.
    pub captures: Vec<CaptureView>,
    /// „Darf er?" for firm and person; `null` while the visit is open.
    #[schema(required = true)]
    pub eligibility: Option<VisitEligibility>,
}

/// That a firm's workspace link was made and its e-mail written.
#[derive(Debug, Serialize, ToSchema)]
pub struct FirmLinkSent {
    /// The firm's id.
    pub firm: String,
    /// Until when the link is valid, RFC 3339.
    pub expires_at: String,
}

// ── Subscriptions ────────────────────────────────────────────────────────────

/// What a subscription is made or changed with.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionInput {
    /// The name, 1 to 100 characters.
    pub name: String,
    /// The address events are sent to: `https`, at most 2,000 characters, a public
    /// host or one the configuration lists.
    pub url: String,
    /// 1 to 10 CloudEvents Subscriptions API filters (`exact`, `prefix`, `suffix`,
    /// `all`, `any`, `not`, `sql`), at most 4 KiB as JSON; all must hold. They see the
    /// envelope's attributes, never `data`. Every event:
    /// `{"prefix": {"type": "de.fieldlink."}}`; every appointment fact:
    /// `{"exact": {"dataschema": "urn:open-utility-stack:appointment:1"}}`.
    #[schema(value_type = Vec<std::collections::BTreeMap<String, serde_json::Value>>)]
    pub filters: Vec<serde_json::Value>,
}

/// A subscription's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SubscriptionState {
    /// Events are delivered.
    Active,
    /// Nothing is delivered and nothing collected.
    Paused,
}

/// Why and since when a subscription is paused.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Paused {
    /// `manual`, `gone` or `exhausted`, with its German label.
    pub reason: Label,
    /// Since when, RFC 3339.
    pub at: String,
}

/// A subscription. It never holds its secret.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Subscription {
    /// The subscription.
    pub id: Uuid,
    /// The name.
    pub name: String,
    /// The address.
    pub url: String,
    /// The filters, as the service evaluates them (`cesql` is written `sql`).
    #[schema(value_type = Vec<std::collections::BTreeMap<String, serde_json::Value>>)]
    pub filters: serde_json::Value,
    /// The state.
    pub state: SubscriptionState,
    /// Why and since when it is paused.
    #[schema(required = true)]
    pub paused: Option<Paused>,
    /// When it was made, RFC 3339.
    pub created_at: String,
    /// When its secret was last renewed, RFC 3339.
    #[schema(required = true)]
    pub secret_renewed_at: Option<String>,
    /// Until when the secret before the last renewal still signs, RFC 3339.
    #[schema(required = true)]
    pub previous_secret_until: Option<String>,
    /// The deliveries that wait.
    pub pending: u32,
    /// The deliveries that failed.
    pub failed: u32,
    /// When a delivery last arrived, RFC 3339.
    #[schema(required = true)]
    pub last_delivered_at: Option<String>,
}

/// The subscriptions.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SubscriptionList {
    /// The subscriptions, oldest first.
    pub items: Vec<Subscription>,
}

/// A subscription with its secret: the answer to creating one and to renewing its
/// secret, and the only shape that holds a secret.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SubscriptionSecret {
    /// The subscription.
    pub subscription: Subscription,
    /// `whsec_` and the base64 of 32 random bytes. Shown this once.
    pub secret: String,
}

/// What a test event did.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PingResult {
    /// Whether the receiver answered with a success.
    pub delivered: bool,
    /// The receiver's status.
    #[schema(required = true)]
    pub status: Option<u16>,
    /// How long the attempt took.
    pub duration_ms: u32,
    /// Why it failed.
    #[schema(required = true)]
    pub error: Option<Label>,
    /// The delivery in the log.
    pub delivery_id: Uuid,
}

/// The kind of a delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryKind {
    /// An event, sent because it happened.
    Event,
    /// An event sent again on request.
    Replay,
    /// A test event.
    Ping,
}

/// The state of a delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryState {
    /// It waits for its next attempt.
    Pending,
    /// The receiver answered with a success.
    Delivered,
    /// Every attempt failed, or the receiver said its address is gone.
    Failed,
}

/// One delivery of an event to a subscription.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Delivery {
    /// The delivery.
    pub id: Uuid,
    /// The kind.
    pub kind: DeliveryKind,
    /// The event's id, which is the header `webhook-id`.
    pub event_id: Uuid,
    /// The event's position in the log; `null` for a test event.
    #[schema(required = true)]
    pub position: Option<i64>,
    /// The event's type.
    #[serde(rename = "type")]
    pub event_type: String,
    /// The event's subject.
    #[schema(required = true)]
    pub subject: Option<String>,
    /// The state.
    pub state: DeliveryState,
    /// The attempts made.
    pub attempts: u32,
    /// When the next attempt is due, RFC 3339.
    #[schema(required = true)]
    pub next_attempt_at: Option<String>,
    /// The receiver's last status.
    #[schema(required = true)]
    pub last_status: Option<u16>,
    /// Why the last attempt failed: `timeout`, `connect`, `tls`, `address-refused`,
    /// `redirect`, `status` or `gone`, with its German label.
    #[schema(required = true)]
    pub last_error: Option<Label>,
    /// When the delivery was made, RFC 3339.
    pub created_at: String,
    /// When it arrived, RFC 3339.
    #[schema(required = true)]
    pub delivered_at: Option<String>,
}

/// A page of deliveries.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DeliveryList {
    /// The deliveries, newest first.
    pub items: Vec<Delivery>,
    /// Pass as `cursor` for the next page; `null` on the last.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// Which deliveries to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeliveryQuery {
    /// Only deliveries in this state.
    #[param(value_type = Option<DeliveryState>)]
    pub state: Option<String>,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 100 unless stated, at most 500.
    pub limit: Option<i64>,
}

/// One attempt of a delivery.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeliveryTry {
    /// Which attempt, from 1.
    pub number: u32,
    /// When, RFC 3339.
    pub at: String,
    /// The receiver's status.
    #[schema(required = true)]
    pub status: Option<u16>,
    /// How long it took.
    pub duration_ms: u32,
    /// Why it failed.
    #[schema(required = true)]
    pub error: Option<Label>,
}

/// A delivery with its attempts.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DeliveryDetail {
    /// What the log shows.
    #[serde(flatten)]
    pub delivery: Delivery,
    /// The attempts, oldest first.
    pub tries: Vec<DeliveryTry>,
}

/// From where to send events again.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplayRequest {
    /// Every stored event after this position that the subscription matches is sent
    /// again.
    pub after: i64,
}

/// What a replay enqueued.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReplayResult {
    /// The number of deliveries made.
    pub enqueued: u32,
}

// ── The firm's workspace ─────────────────────────────────────────────────────

/// An id with its name.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Named {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
}

/// A name.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NameOnly {
    /// The name.
    pub name: String,
}

/// How many of a firm's jobs are in each state of its workspace.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmCounts {
    /// Placed and not assigned.
    pub open: u32,
    /// Placed and assigned, a started visit included.
    pub assigned: u32,
    /// Submitted.
    pub done: u32,
    /// Failed.
    pub failed: u32,
}

/// What a firm's workspace opens with.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FirmHome {
    /// The firm.
    pub firm: Named,
    /// The Auftraggeber.
    pub auftraggeber: NameOnly,
    /// Until when the link is valid, RFC 3339.
    pub link_expires_at: String,
    /// The clock.
    pub clock: Clock,
    /// Whether the service runs in development mode.
    pub development: bool,
    /// The firm's jobs by state.
    pub counts: FirmCounts,
}

/// A street of a firm's jobs.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmStreet {
    /// The postcode.
    pub postcode: String,
    /// The street.
    pub street: String,
    /// The town.
    pub town: String,
    /// Placed and not assigned.
    pub open: u32,
    /// Placed and assigned.
    pub assigned: u32,
    /// Submitted.
    pub done: u32,
    /// Failed.
    pub failed: u32,
    /// Placed jobs whose household wishes for another day.
    pub wishes: u32,
    /// The earliest due day among the jobs that are not done, `YYYY-MM-DD`.
    #[schema(required = true)]
    pub earliest_due: Option<String>,
}

/// A firm's streets.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FirmStreetList {
    /// The streets, by postcode and street.
    pub items: Vec<FirmStreet>,
}

/// A job's state as a firm's workspace shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum FirmJobState {
    /// Placed and not assigned.
    Open,
    /// Placed and assigned.
    Assigned,
    /// A visit is open.
    Started,
    /// Submitted.
    Done,
    /// Failed.
    Failed,
}

/// Who does a job and on which day. Only a firm's routes carry it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmAssignment {
    /// The person's id.
    pub person: String,
    /// The person's name.
    pub name: String,
    /// The day, `YYYY-MM-DD`.
    pub day: String,
}

/// A job as a firm's workspace shows it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmJob {
    /// The client’s reference on the placed job.
    pub reference: String,
    /// The job.
    pub id: Uuid,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_name: String,
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// What follows the house number.
    #[schema(required = true)]
    pub addition: Option<String>,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The town.
    #[schema(required = true)]
    pub town: Option<String>,
    /// The customer's name.
    #[schema(required = true)]
    pub customer_name: Option<String>,
    /// The device's serial.
    #[schema(required = true)]
    pub serial: Option<String>,
    /// What to install, as the client wrote it.
    #[schema(required = true)]
    pub install: Option<String>,
    /// The earliest moment, as the job states it.
    #[schema(required = true)]
    pub not_before: Option<String>,
    /// The moment by which the work must be done, as the job states it.
    pub due: String,
    /// The state.
    pub state: FirmJobState,
    /// The German label of the state.
    pub state_label: String,
    /// How many visits ended with an outcome.
    pub failed_visits: u32,
    /// The failed visit that ends a job of this type.
    pub attempts_allowed: u32,
    /// Who does it and when.
    #[schema(required = true)]
    pub assignment: Option<FirmAssignment>,
    /// How the job type's appointment comes about.
    pub policy: AppointmentPolicy,
    /// The day agreed with the customer or announced.
    #[schema(required = true)]
    pub agreed: Option<AgreedAppointment>,
    /// The places of the Ersatztermin offered with the announcement, for the firm alone.
    #[schema(required = true)]
    pub alternative_places: Option<AlternativePlaces>,
    /// The household's open wish for another day.
    #[schema(required = true)]
    pub day_request: Option<DayRequest>,
    /// The open visit: when it began and when the phone was last in touch.
    #[schema(required = true)]
    pub visit: Option<VisitUnderWay>,
    /// The accepted-job line, expected or later; `null` before the submission.
    #[schema(required = true)]
    pub line: Option<MoneyLine>,
    /// What to do again, while placed after a return.
    #[schema(required = true)]
    pub rework: Option<Rework>,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
}

/// A visit that has begun and has not reached the service's end yet.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitUnderWay {
    /// When it began, RFC 3339.
    pub started_at: String,
    /// The phone's latest contact for it, RFC 3339: the start or the latest photo received.
    pub last_contact: String,
}

/// A page of a firm's jobs.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FirmJobList {
    /// The jobs, by postcode, street and house number. A job that ended more than
    /// 14 days ago is not listed.
    pub items: Vec<FirmJob>,
    /// Pass as `cursor` for the next page; `null` on the last.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// Which of a firm's jobs to list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct FirmJobQuery {
    /// Only jobs routed by an operator-approved site reference.
    pub site_only: Option<bool>,
    /// Only jobs of this postcode.
    pub postcode: Option<String>,
    /// Only jobs of this street, as it is written.
    pub street: Option<String>,
    /// Only jobs in this state.
    #[param(value_type = Option<FirmJobState>)]
    pub state: Option<String>,
    /// Only jobs assigned to this person.
    pub person: Option<String>,
    /// Only jobs assigned for this day, `YYYY-MM-DD`.
    pub day: Option<String>,
    /// The `next_cursor` of the page before.
    pub cursor: Option<String>,
    /// Entries per page: 100 unless stated, at most 500.
    pub limit: Option<i64>,
}

/// A firm's job with its visits.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FirmJobDetail {
    /// What a list shows.
    #[serde(flatten)]
    pub job: FirmJob,
    /// The visits, oldest first.
    pub visits: Vec<VisitView>,
    /// The notice of the latest submission.
    #[schema(required = true)]
    pub notice: Option<Notice>,
    /// The acceptance.
    #[schema(required = true)]
    pub acceptance: Option<Acceptance>,
    /// The objections, oldest first.
    pub objections: Vec<Objection>,
    /// What the job earns.
    pub money: JobMoney,
}

/// „Darf er?" for one job type, today.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PersonEligibility {
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_name: String,
    /// Whether the person may do the work today.
    pub eligible: bool,
    /// The unmet requirements.
    pub reasons: Vec<EligibilityReason>,
    /// The earliest day on which every reason is cured, if waiting alone cures all.
    #[schema(required = true)]
    pub from: Option<String>,
}

/// The state of a person's link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PersonLinkState {
    /// No link was ever made.
    None,
    /// The link is valid.
    Active,
    /// The link is past its end.
    Expired,
    /// The office ended the link.
    Revoked,
}

/// A person's link, without its key.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PersonLink {
    /// The state.
    pub state: PersonLinkState,
    /// Until when it is or was valid, RFC 3339.
    #[schema(required = true)]
    pub expires_at: Option<String>,
    /// When it was made, RFC 3339.
    #[schema(required = true)]
    pub created_at: Option<String>,
}

/// A person of a firm's data-directory entry.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmPerson {
    /// The person's id.
    pub person: String,
    /// The person's name.
    pub name: String,
    /// „Darf er?" today, for each job type among the firm's placed jobs.
    pub eligibility: Vec<PersonEligibility>,
    /// The person's link.
    pub link: PersonLink,
}

/// A firm's people.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FirmPersonList {
    /// The people, by name.
    pub items: Vec<FirmPerson>,
}

/// A Monteur's link with its key: the answer to making one, and nothing else holds it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MonteurLink {
    /// The person's id.
    pub person: String,
    /// The person's name.
    pub name: String,
    /// `{public_url}/einsatz#<key>`. Shown this once.
    pub url: String,
    /// Until when the link is valid, RFC 3339.
    pub expires_at: String,
}

/// A street, by postcode and name.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StreetRef {
    /// The postcode.
    pub postcode: String,
    /// The street, as it is written.
    pub street: String,
}

/// Whom to give which jobs for which day. Exactly one of `jobs` and `street` is set.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignmentInput {
    /// The person's id.
    pub person: String,
    /// The day, `YYYY-MM-DD`.
    pub day: String,
    /// The jobs, at most 500.
    #[schema(required = true)]
    pub jobs: Option<Vec<Uuid>>,
    /// Every open or assigned job of this street without an open visit.
    #[schema(required = true)]
    pub street: Option<StreetRef>,
    /// Set when the day is agreed with the customer for every job of the request: the
    /// Auftraggeber is told. Without it, the day stays the firm's own plan.
    #[serde(default)]
    pub agreed: Option<AgreedInput>,
    /// Set when the firm announces the day in writing (`MsbG` § 38) for every job of the
    /// request, with an Ersatztermin; excludes `agreed`. The Auftraggeber is told.
    #[serde(default)]
    pub announced: Option<AnnouncedInput>,
}

/// A day announced in writing: its part of the day as `agreed` states it, and the
/// Ersatztermin.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnouncedInput {
    /// Its start, `HH:MM` in Europe/Berlin.
    #[serde(default)]
    pub from: Option<String>,
    /// Its end, `HH:MM`, after the start.
    #[serde(default)]
    pub until: Option<String>,
    /// A half of the day instead of a window.
    #[serde(default)]
    pub half_day: Option<HalfDay>,
    /// The Ersatztermin the notice offers.
    pub alternative: AlternativeInput,
}

/// The Ersatztermin of an announcement, shared by its jobs.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AlternativeInput {
    /// The day, `YYYY-MM-DD`, another than the announced one.
    pub day: String,
    /// Its start, `HH:MM`.
    #[serde(default)]
    pub from: Option<String>,
    /// Its end, `HH:MM`.
    #[serde(default)]
    pub until: Option<String>,
    /// A half of the day instead of a window.
    #[serde(default)]
    pub half_day: Option<HalfDay>,
    /// How many households can take it: 1 to the number of jobs announced.
    pub places: u16,
}

/// How a job type's appointment comes about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PolicyKind {
    /// Deadline-only work: no appointment.
    None,
    /// Agreed with the household.
    Agreed,
    /// Agreed with the household, or announced in writing (`MsbG` § 38).
    Notice,
    /// Agreed by the Auftraggeber with its customer and stated to fieldlink.
    Client,
}

/// A job type's appointment policy, with what it means today.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AppointmentPolicy {
    /// `none`, `agreed`, `notice` or `client`.
    pub policy: PolicyKind,
    /// Whether only a clock window is an agreement.
    pub window: bool,
    /// The days a written announcement runs ahead, for `notice`.
    #[schema(required = true)]
    pub lead_days: Option<u16>,
    /// The first day an announcement made today may name, for `notice`.
    #[schema(required = true)]
    pub earliest_announced: Option<String>,
}

/// How the current appointment came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AppointmentBasis {
    /// Agreed with the household, or the Ersatztermin it took.
    Agreed,
    /// Announced in writing by the firm.
    Notice,
    /// Stated by the Auftraggeber, who owns it.
    Client,
}

/// A day and its part, as an Ersatztermin states it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AlternativeSlot {
    /// The day, `YYYY-MM-DD`.
    pub on: String,
    /// The window's start, `HH:MM`; `null` for a half or the whole day.
    #[schema(required = true)]
    pub from: Option<String>,
    /// The window's end, `HH:MM`.
    #[schema(required = true)]
    pub until: Option<String>,
    /// The half of the day, where no window is stated.
    #[schema(required = true)]
    pub half_day: Option<HalfDay>,
}

/// The places of an Ersatztermin: the firm's own planning.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AlternativePlaces {
    /// How many households can take it.
    pub places: u32,
    /// How many have.
    pub taken: u32,
}

/// The window agreed within the day, both times or neither.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AgreedInput {
    /// Its start, `HH:MM` in Europe/Berlin.
    #[serde(default)]
    pub from: Option<String>,
    /// Its end, `HH:MM`, after the start.
    #[serde(default)]
    pub until: Option<String>,
    /// A half of the day instead of a window.
    #[serde(default)]
    pub half_day: Option<HalfDay>,
}

/// A half of the day in Europe/Berlin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HalfDay {
    /// Before noon.
    Morning,
    /// After noon.
    Afternoon,
}

impl HalfDay {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Morning => "morning",
            Self::Afternoon => "afternoon",
        }
    }

    /// The half of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Morning, Self::Afternoon]
            .into_iter()
            .find(|half| half.as_str() == text)
    }
}

/// The day a firm agreed with the customer.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AgreedAppointment {
    /// The day, `YYYY-MM-DD`.
    pub on: String,
    /// The window's start, `HH:MM` in Europe/Berlin; `null` for the whole day.
    #[schema(required = true)]
    pub from: Option<String>,
    /// The window's end, `HH:MM`.
    #[schema(required = true)]
    pub until: Option<String>,
    /// The half of the day, where no window was agreed.
    #[schema(required = true)]
    pub half_day: Option<HalfDay>,
    /// Whether the day was agreed with the household, announced in writing, or stated by
    /// the Auftraggeber.
    pub basis: AppointmentBasis,
    /// The Auftraggeber's revision of a stated appointment; `null` for any other basis.
    #[schema(required = true)]
    pub revision: Option<u32>,
    /// The Ersatztermin the announcement offers, while the household has not taken it.
    #[schema(required = true)]
    pub alternative: Option<AlternativeSlot>,
}

/// The Auftraggeber's statement of a client-owned appointment.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ClientAppointmentInput {
    /// The Auftraggeber's own number of this statement; only a higher one replaces the
    /// stored appointment.
    #[schema(minimum = 1)]
    pub revision: u32,
    /// The day, `YYYY-MM-DD`, not before today.
    pub day: String,
    /// The window's start, `HH:MM` in Europe/Berlin; with `until`.
    #[serde(default)]
    pub from: Option<String>,
    /// The window's end, `HH:MM`.
    #[serde(default)]
    pub until: Option<String>,
    /// The half of the day, where no window is stated.
    #[serde(default)]
    pub half_day: Option<HalfDay>,
}

/// A household's open wish for another day: a wish, never a booking.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DayRequest {
    /// One to three days, `YYYY-MM-DD`, in order.
    pub days: Vec<String>,
    /// The half of the day, if the household named one.
    #[schema(required = true)]
    pub half_day: Option<HalfDay>,
    /// When, RFC 3339.
    pub created_at: String,
}

/// A household link, shown once.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HouseholdLink {
    /// The page's address with its key. Only its digest is kept.
    pub url: String,
    /// When, RFC 3339.
    pub created_at: String,
}

/// How a job stands, as its household is told.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HouseholdState {
    /// Not yet done.
    Open,
    /// The work is done.
    Done,
    /// The Auftraggeber called the work off.
    Cancelled,
    /// The work could not be done.
    Failed,
}

/// Whom a household asks.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HouseholdContact {
    /// The Auftraggeber's name.
    pub name: String,
    /// Its phone number.
    #[schema(required = true)]
    pub phone: Option<String>,
    /// The address its messages come from.
    pub email: String,
}

/// The days a job's work falls in.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HouseholdPeriod {
    /// The first day, `YYYY-MM-DD`, where the job names one.
    #[schema(required = true)]
    pub first: Option<String>,
    /// The last day.
    pub last: String,
}

/// One job as its household's page shows it: no name, no address, no serial, no
/// reference.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Household {
    /// How the household is addressed: `sie` or `du`.
    pub anrede: String,
    /// Whom to ask.
    pub auftraggeber: HouseholdContact,
    /// The work, in German.
    pub job_type_name: String,
    /// Whether the Auftraggeber agrees the appointment itself: a wish for another day
    /// goes to it, not to the firm.
    pub client_owned: bool,
    /// The firm that does it, once placed.
    #[schema(required = true)]
    pub firm_name: Option<String>,
    /// How the job stands.
    pub state: HouseholdState,
    /// The day the firm agreed or announced, with exactly its precision.
    #[schema(required = true)]
    pub agreed: Option<AgreedAppointment>,
    /// The Ersatztermin of an announcement, and whether the household can take it.
    #[schema(required = true)]
    pub alternative: Option<HouseholdAlternative>,
    /// The days the work falls in.
    pub period: HouseholdPeriod,
    /// The open wish for another day.
    #[schema(required = true)]
    pub request: Option<DayRequest>,
    /// The days a request may name: working days after today within the period, at
    /// most 20.
    pub choosable: Vec<String>,
    /// Whether a request is taken now.
    pub requestable: bool,
}

/// Where an Ersatztermin stands for a household. No count of places: neighbours'
/// choices stay theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlternativeState {
    /// A place is free, and the day before the announced day has not passed.
    Free,
    /// No place is left, or the time to take it is over.
    Gone,
    /// This household took it.
    Taken,
}

/// An Ersatztermin as its household's page shows it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HouseholdAlternative {
    /// The day and its part.
    #[serde(flatten)]
    pub slot: AlternativeSlot,
    /// The last day it can be taken, `YYYY-MM-DD`; `null` once taken.
    #[schema(required = true)]
    pub take_until: Option<String>,
    /// Whether it can be taken.
    pub state: AlternativeState,
}

/// A household's wish for other days.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DayRequestInput {
    /// One to three of the `choosable` days, `YYYY-MM-DD`.
    pub days: Vec<String>,
    /// `morning` or `afternoon`.
    #[serde(default)]
    pub half_day: Option<String>,
}

/// What an assignment did.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AssignmentResult {
    /// The person's id.
    pub person: String,
    /// The person's name.
    pub name: String,
    /// The day, `YYYY-MM-DD`.
    pub day: String,
    /// The number of jobs assigned.
    pub assigned: u32,
}

/// Which assignments to remove.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UnassignRequest {
    /// The jobs.
    pub jobs: Vec<Uuid>,
}

/// What removing assignments did.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UnassignResult {
    /// The number of assignments removed.
    pub removed: u32,
    /// The visits that were begun for these jobs and are ended as not begun.
    pub abandoned: u32,
}

// ── the field app ──────────────────────────────────────────────────────────────────

/// A day with its open jobs.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FieldDayCount {
    /// The day, `YYYY-MM-DD`.
    pub day: String,
    /// The open jobs assigned for it.
    pub open: u32,
}

/// Whether an outcome needs a photo.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PhotoRule {
    /// The visit cannot end without one.
    Required,
    /// One may be added.
    Optional,
}

/// A reason of an outcome.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutcomeReasonDef {
    /// The stable code.
    pub code: String,
    /// The German label.
    pub label: String,
    /// Who is responsible; it follows from the reason and is not chosen.
    pub responsible: Label,
    /// Whether a note is required.
    pub needs_note: bool,
}

/// One way a visit ends without the work.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutcomeDef {
    /// The stable code.
    pub code: OutcomeCode,
    /// The German label.
    pub label: String,
    /// Whether a photo is required.
    pub photo: PhotoRule,
    /// Whether the outcome ends the job whatever attempts are left.
    pub ends_job: bool,
    /// Who is responsible, for an outcome without reasons.
    #[schema(required = true)]
    pub responsible: Option<Label>,
    /// The reasons; one is stated unless there is none.
    pub reasons: Vec<OutcomeReasonDef>,
}

/// A reason for keeping a photo that is not sharp.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KeepReasonDef {
    /// The stable code.
    pub code: KeepCode,
    /// The German label.
    pub label: String,
    /// Whether a note is required.
    pub needs_note: bool,
}

/// The limits the field app holds a photo to before it sends it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FieldLimits {
    /// Most bytes of a photo.
    pub photo_bytes: u32,
    /// Most pixels of a side.
    pub photo_max_side: u32,
    /// Fewest pixels of the long side.
    pub photo_min_long_side: u32,
    /// The retakes after which a photo that is still not sharp may be kept.
    pub retakes_before_keep: u32,
    /// A mean brightness below this is too dark.
    pub dark_below: u32,
}

/// What the field app opens with.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FieldHome {
    /// The Monteur's id, the same for each of his links: the phone keeps his
    /// waiting visits under it, so a new link sends what the old one left.
    pub monteur: Uuid,
    /// The Monteur.
    pub person: NameOnly,
    /// His firm.
    pub firm: NameOnly,
    /// The Auftraggeber.
    pub auftraggeber: NameOnly,
    /// Until when the link is valid, RFC 3339.
    pub link_expires_at: String,
    /// The clock.
    pub clock: Clock,
    /// Whether the service runs in development mode.
    pub development: bool,
    /// Today in Europe/Berlin, `YYYY-MM-DD`.
    pub today: String,
    /// The days with open assigned jobs, ascending.
    pub days: Vec<FieldDayCount>,
    /// How a visit can end without the work.
    pub outcomes: Vec<OutcomeDef>,
    /// Why a photo that is not sharp can be kept.
    pub keep_reasons: Vec<KeepReasonDef>,
    /// The limits of a photo.
    pub limits: FieldLimits,
}

/// A job's state as the field app shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum FieldJobState {
    /// Assigned and not begun.
    Open,
    /// His visit is open.
    Started,
    /// Submitted.
    Done,
    /// His visit ended with an outcome.
    Failed,
}

/// A Monteur's own open visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OpenVisit {
    /// The visit.
    pub id: Uuid,
    /// When it began, RFC 3339.
    pub started_at: String,
}

/// A job as the field app lists it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FieldJob {
    /// The job.
    pub id: Uuid,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_name: String,
    /// The catalogue version the job is decided under; `GET
    /// /api/v1/field/catalogs/{version}` gives its files.
    pub catalog_version: String,
    /// The customer's name.
    #[schema(required = true)]
    pub customer_name: Option<String>,
    /// The device's serial.
    #[schema(required = true)]
    pub serial: Option<String>,
    /// What to install, as the client wrote it.
    #[schema(required = true)]
    pub install: Option<String>,
    /// The moment by which the work must be done, as the job states it.
    pub due: String,
    /// The day it is assigned for, `YYYY-MM-DD`.
    pub day: String,
    /// The state.
    pub state: FieldJobState,
    /// The German label of the state; for a failed visit the outcome's label.
    pub state_label: String,
    /// How many visits ended with an outcome.
    pub failed_visits: u32,
    /// The failed visit that ends a job of this type.
    pub attempts_allowed: u32,
    /// His own open visit.
    #[schema(required = true)]
    pub visit: Option<OpenVisit>,
    /// The first day the work may be done, `YYYY-MM-DD`.
    #[schema(required = true)]
    pub not_before: Option<String>,
    /// What to do again, after a return.
    #[schema(required = true)]
    pub rework: Option<Rework>,
    /// The opaque job reference the firm operates under.
    pub reference: String,
}

/// A building with its jobs.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FieldBuilding {
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// What follows the house number.
    #[schema(required = true)]
    pub addition: Option<String>,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The town.
    #[schema(required = true)]
    pub town: Option<String>,
    /// The jobs of the building.
    pub jobs: Vec<FieldJob>,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
}

/// A Monteur's day.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FieldDay {
    /// The day, `YYYY-MM-DD`.
    pub day: String,
    /// His jobs assigned for the day and still open, and those he ended on it, by
    /// street and house number.
    pub buildings: Vec<FieldBuilding>,
}

/// Which day to show.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct FieldDayQuery {
    /// The day, `YYYY-MM-DD`; today in Europe/Berlin unless stated.
    pub day: Option<String>,
}

/// The serial of an open assigned job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FieldSerial {
    /// The job.
    pub job_id: Uuid,
    /// The device's serial.
    pub serial: String,
    /// The day the job is assigned for, `YYYY-MM-DD`.
    pub day: String,
}

/// The serials a scan is matched against.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FieldSerialList {
    /// The serials of his open assigned jobs that have one.
    pub items: Vec<FieldSerial>,
}

/// A fact of the job a scan is compared with.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub enum CaptureFact {
    /// The serial of the device the job is about.
    #[serde(rename = "device.serial")]
    DeviceSerial,
}

/// The kind of a capture of a job type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaptureKind {
    /// A reviewed device record in canonical base64.
    Opaque,
    /// A short catalogue-defined text value.
    Text,
    /// A scanned code.
    Scan,
    /// A reading per register.
    Reading,
    /// A photo.
    Photo,
    /// A signature.
    Signature,
    /// One of the stated options.
    Choice,
}

/// What a reading is taken once for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CapturePer {
    /// Each register of the device.
    Register,
}

/// A check a photo must pass.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaptureCheck {
    /// The photo is sharp enough to read.
    Sharp,
}

/// One option of a choice.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CaptureOption {
    /// The option's id.
    pub id: String,
    /// The German label.
    pub label: String,
}

/// A field of the result that a capture fills.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub enum CaptureFills {
    /// The removed device's serial.
    #[serde(rename = "old.serial")]
    OldSerial,
    /// The removed device's readings.
    #[serde(rename = "old.readings")]
    OldReadings,
    /// The removed device's photo.
    #[serde(rename = "old.photo")]
    OldPhoto,
    /// The installed device's serial.
    #[serde(rename = "new.serial")]
    NewSerial,
    /// The installed device's readings.
    #[serde(rename = "new.readings")]
    NewReadings,
    /// The installed device's photo.
    #[serde(rename = "new.photo")]
    NewPhoto,
    /// The installed device's own number, such as the one of DIN 43863-5.
    #[serde(rename = "new.number")]
    NewNumber,
    /// The installed device's type approval.
    #[serde(rename = "new.approval")]
    NewApproval,
    /// The year on the installed device's metrology marking.
    #[serde(rename = "new.marking_year")]
    NewMarkingYear,
    /// The state of the seals.
    #[serde(rename = "seals")]
    Seals,
    /// A completion code selected by the worker.
    #[serde(rename = "data.outcome_code")]
    OutcomeCode,
    /// A reference to the completed test.
    #[serde(rename = "data.test_reference")]
    TestReference,
    /// An enrolled device's opaque commissioning record.
    #[serde(rename = "data.record_b64")]
    Record,
    /// A named observation shared with the receiver.
    #[serde(rename = "data.observations")]
    Observation,
}

/// One thing a Monteur records, as the domain crate writes a capture: beside `id`,
/// `label` and `kind` only the member of its kind is present, and `fills` where the
/// capture fills a field of the result.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Capture {
    /// The capture's id, unique in its job type.
    pub id: String,
    /// The German label.
    pub label: String,
    /// The kind.
    pub kind: CaptureKind,
    /// `scan`: the fact the scan must equal, or `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Option<CaptureFact>>,
    /// `reading`: what there is one reading for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub per: Option<CapturePer>,
    /// `photo`: the checks the photo must pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub checks: Option<Vec<CaptureCheck>>,
    /// `choice`: the options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub options: Option<Vec<CaptureOption>>,
    /// `signature`: the visit fact that waives it, or `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless: Option<Option<String>>,
    /// The field of the result the capture fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub fills: Option<CaptureFills>,
}

/// One step of a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Step {
    /// The step's id.
    pub id: String,
    /// The German label.
    pub label: String,
    /// What is recorded in this step.
    pub captures: Vec<Capture>,
}

/// An uploaded photo with the service's verdict.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Photo {
    /// `sha256:` and 64 hex digits over the stored bytes, which carry no metadata.
    pub digest: String,
    /// The capture it was uploaded for, or `outcome`.
    pub capture: String,
    /// The stored file's size.
    pub bytes: u32,
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// The measure the service took.
    pub sharpness: u32,
    /// The mean brightness, 0 to 255.
    pub brightness: u32,
    /// The threshold of the job's catalogue version.
    pub threshold: u32,
    /// Whether the measure reached the threshold.
    pub sharp: bool,
    /// Which upload of this capture it is, from 1.
    pub upload: u32,
    /// Whether it may be kept with a reason: not sharp, and the third upload or later.
    pub may_keep: bool,
    /// When it was stored, RFC 3339.
    pub created_at: String,
}

/// A job as the field app works on it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FieldJobDetail {
    /// What the day shows.
    #[serde(flatten)]
    pub job: FieldJob,
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// What follows the house number.
    #[schema(required = true)]
    pub addition: Option<String>,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The town.
    #[schema(required = true)]
    pub town: Option<String>,
    /// The registers a reading is taken for, in the order they are asked.
    pub registers: Vec<Register>,
    /// The visit facts the job states.
    pub facts: Vec<String>,
    /// The least measure of a sharp photo under the job's catalogue version.
    pub sharp_threshold: u32,
    /// The steps of the job type.
    pub steps: Vec<Step>,
    /// The photos of his open visit, the newest upload of each capture last.
    pub photos: Vec<Photo>,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
    /// The terminal visit outcomes allowed by this job profile.
    pub allowed_outcomes: Vec<OutcomeCode>,
}

/// One file of a catalogue.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CatalogFile {
    /// The path relative to the catalogue directory.
    pub path: String,
    /// The file's text.
    pub text: String,
}

/// The files of a catalogue version: what the domain function compiles.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CatalogFiles {
    /// The version.
    pub version: String,
    /// The files.
    pub files: Vec<CatalogFile>,
}

/// A visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Visit {
    /// The visit.
    pub id: Uuid,
    /// The job.
    pub job_id: Uuid,
    /// Which visit of the job it is, from 1.
    pub attempt: u32,
    /// The state.
    pub state: VisitState,
    /// When it began, RFC 3339.
    pub started_at: String,
    /// When it ended, RFC 3339.
    #[schema(required = true)]
    pub ended_at: Option<String>,
}

/// Why a photo is kept although it is not sharp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeepCode {
    /// The room is too dark.
    TooDark,
    /// There is no room to step back.
    NoSpace,
    /// The display reflects.
    Glare,
    /// Something else, said in a note.
    Other,
}

/// The reason a photo is kept with.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct KeepInput {
    /// The reason.
    pub reason: KeepCode,
    /// A note of at most 200 characters; required for `other`.
    #[schema(required = true)]
    pub note: Option<String>,
}

/// What was recorded for one capture. A photo is named by the digest of an upload of
/// this visit and that capture; what the photo measures is the service's knowledge
/// and is not sent.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum CaptureInput {
    /// A reviewed device record in canonical base64.
    Opaque {
        /// The captured value.
        value: String,
    },
    /// A short catalogue-defined text value.
    Text {
        /// The captured value.
        value: String,
    },
    /// A scanned or typed code.
    Scan {
        /// The content as it was read, at most 4,096 bytes.
        value: String,
        /// How it came to be.
        entered: Entered,
    },
    /// The reading of each register.
    Reading {
        /// By register code: digits with a dot, at most 12 before and 3 after it.
        values: std::collections::BTreeMap<String, String>,
    },
    /// An uploaded photo.
    Photo {
        /// The digest the upload answered with.
        digest: String,
        /// Why it is kept although not sharp; taken only where `may_keep` held.
        #[schema(required = true)]
        kept: Option<KeepInput>,
    },
    /// One of the options.
    Choice {
        /// The option's id.
        option: String,
    },
}

/// The evidence of a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SubmitVisit {
    /// What was recorded, by capture id.
    pub captures: std::collections::BTreeMap<String, CaptureInput>,
    /// When the phone finished the visit, RFC 3339: not before its start, at most five
    /// minutes ahead of the service. Kept beside the service's receipt time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// Why a visit ended without the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OutcomeCode {
    /// The device could not be reached.
    NoAccess,
    /// Nobody opened.
    NobodyHome,
    /// What was found on site does not allow the work.
    Finding,
    /// The Monteur broke the visit off.
    Aborted,
}

/// Whose side a failed visit fell on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PartyCode {
    /// The customer at the site.
    Customer,
    /// The firm.
    Firm,
    /// The Auftraggeber.
    Client,
    /// Nobody.
    Nobody,
}

impl From<PartyCode> for fieldlink_core::Party {
    fn from(code: PartyCode) -> Self {
        match code {
            PartyCode::Customer => Self::Customer,
            PartyCode::Firm => Self::Firm,
            PartyCode::Client => Self::Client,
            PartyCode::Nobody => Self::Nobody,
        }
    }
}

/// A dispute of a failed visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DisputeInput {
    /// What the customer says, at most 500 characters; refused on an erased job.
    #[serde(default)]
    pub note: Option<String>,
}

/// The resolution of a dispute.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolutionInput {
    /// Whose side the visit fell on, after all.
    pub responsible: PartyCode,
}

/// Whether a dispute is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisputeState {
    /// Nothing is settled for the visit until it is resolved.
    Open,
    /// Resolved: settlement follows `responsible`.
    Resolved,
}

/// The dispute of a failed visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitDispute {
    /// Open or resolved.
    pub state: DisputeState,
    /// When it was opened, RFC 3339.
    pub opened_at: String,
    /// What the customer says; never shown to a firm, gone once the household's data is erased.
    #[schema(required = true)]
    pub note: Option<String>,
    /// When it was resolved, RFC 3339.
    #[schema(required = true)]
    pub resolved_at: Option<String>,
    /// Whose side it fell on, as resolved.
    #[schema(required = true)]
    pub responsible: Option<Label>,
}

/// How a visit ends without the work.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OutcomeInput {
    /// The outcome.
    #[schema(value_type = OutcomeCode)]
    pub outcome: String,
    /// One of the outcome's reasons; `null` for an outcome without reasons.
    #[schema(required = true)]
    pub reason: Option<String>,
    /// A note of at most 500 characters; required for the reason `other`.
    #[schema(required = true)]
    pub note: Option<String>,
    /// The digest of a photo uploaded to this visit under the capture `outcome`.
    #[schema(required = true)]
    pub photo: Option<String>,
    /// When the phone ended the visit, RFC 3339, checked as a submission's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// One line of what leaves.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SummaryLine {
    /// What it is, in German.
    pub label: String,
    /// Its value, as German text writes it.
    pub value: String,
}

/// What an ended visit sent, in German words.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitSummary {
    /// The heading: „Erledigt." or „Besuch beendet."
    pub title: String,
    /// To whom it goes: the Auftraggeber's name.
    pub recipient: String,
    /// What leaves, line by line.
    pub lines: Vec<SummaryLine>,
    /// Whether a person at the Auftraggeber looks at the job before it goes on.
    pub held: bool,
    /// His next open job of the same building.
    #[schema(required = true)]
    pub next_job_id: Option<Uuid>,
}

/// The answer to ending a visit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisitEnded {
    /// The visit.
    pub visit: Visit,
    /// The job.
    pub job: FieldJob,
    /// What was sent.
    pub summary: VisitSummary,
}

/// The answer to taking a visit back.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct VisitAbandoned {
    /// The job, open again.
    pub job: FieldJob,
}

// ── Acceptance, money and the record ───────────────────────────────────────────

/// An amount in euro cents and as German text.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Money {
    /// The amount in cents.
    pub cents: i64,
    /// `1.234,56 €`.
    pub text: String,
}

/// An ISO week.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Week {
    /// `2026-w50`.
    pub id: String,
    /// `KW 50/2026`.
    pub label: String,
    /// Its Monday.
    pub from: String,
    /// Its Sunday.
    pub to: String,
}

/// The firm's completion notice of a submission.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Notice {
    /// The notice.
    pub id: Uuid,
    /// The submitted visit.
    pub visit_id: Uuid,
    /// When it was submitted, RFC 3339.
    pub submitted_at: String,
    /// The acceptance date: without an objection the job counts as accepted at its end.
    pub accept_by: String,
    /// The firm's id.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The notice's German sentence.
    pub sentence: String,
}

/// Who recorded an acceptance.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AcceptedBy {
    /// The pass, when the acceptance date ended.
    Pass,
    /// The coordinator.
    Coordinator,
    /// The client's system.
    System,
}

/// The acceptance of a job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Acceptance {
    /// The acceptance date.
    pub accepted_on: String,
    /// How: `lapsed`, `person` or `system`.
    pub how: Label,
    /// The defects reserved.
    pub reserved: Vec<Label>,
    /// Who recorded it.
    pub by: AcceptedBy,
    /// When it was recorded, RFC 3339.
    pub recorded_at: String,
}

/// Who objected.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectedBy {
    /// The coordinator.
    Coordinator,
    /// The client's system.
    System,
}

/// An objection that returned a job to its firm.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Objection {
    /// The objection.
    pub id: Uuid,
    /// The notice it ended.
    pub notice_id: Uuid,
    /// When, RFC 3339.
    pub created_at: String,
    /// The defects.
    pub defects: Vec<Label>,
    /// What was written to it.
    #[schema(required = true)]
    pub note: Option<String>,
    /// Who objected.
    pub by: ObjectedBy,
}

/// Why a person is asked to look at a job.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MarkKind {
    /// A photo kept with a reason.
    PhotoKept,
    /// The framework's sample.
    Sample,
}

/// A reason a person is asked to look at a job; never shown to a firm.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Mark {
    /// What it is.
    pub kind: MarkKind,
    /// „Foto mit Begründung behalten" or „Stichprobe".
    pub label: String,
    /// The keep reason's text.
    #[schema(required = true)]
    pub detail: Option<String>,
    /// Whether a person marked it seen.
    pub seen: bool,
}

/// What a returned job has to do again.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Rework {
    /// How often the job was returned.
    pub returns: u32,
    /// When it was last returned, RFC 3339.
    pub returned_at: String,
    /// The defects.
    pub defects: Vec<Label>,
    /// What was written to it.
    #[schema(required = true)]
    pub note: Option<String>,
}

/// What a line is for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LineKind {
    /// An accepted job.
    Accepted,
    /// A paid failed visit.
    FailedVisit,
}

/// Where a job's line stands.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LineState {
    /// Submitted, not accepted.
    Expected,
    /// Owed, its week not sealed.
    Owed,
    /// On a sealed statement.
    Sealed,
    /// Its statement has a paid date.
    Paid,
    /// A failed visit the framework does not pay.
    NotPaid,
    /// The stored terms lack its price.
    Refused,
}

/// A job's line of money, from submission to payment.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MoneyLine {
    /// The owed item's key.
    pub key: String,
    /// What it is for.
    pub kind: LineKind,
    /// The price item.
    pub item: String,
    /// Its German label.
    pub item_label: String,
    /// The amount; 0 when not paid or refused.
    pub amount: Money,
    /// The state.
    pub state: LineState,
    /// The state's German label.
    pub state_label: String,
    /// One German sentence.
    pub sentence: String,
    /// The acceptance date while expected.
    #[schema(required = true)]
    pub accept_by: Option<String>,
    /// The acceptance date once accepted.
    #[schema(required = true)]
    pub accepted_on: Option<String>,
    /// The week of its statement.
    pub week: Week,
    /// The statement holding it.
    #[schema(required = true)]
    pub statement_id: Option<String>,
    /// The day its statement is or was sealed.
    pub seal_on: String,
    /// The due day.
    pub due_on: String,
    /// The paid day.
    #[schema(required = true)]
    pub paid_on: Option<String>,
}

/// What a job earns.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobMoney {
    /// The lines: the failed visits, then the accepted job.
    pub lines: Vec<MoneyLine>,
}

/// A result of a job, by the visit that produced it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResultEntry {
    /// The document's shape.
    pub shape: String,
    /// `sha256:` and 64 hex digits over the stored bytes.
    pub digest: String,
    /// Where it is read: `GET /api/v1/jobs/{id}/results/{visit_id}`.
    pub href: String,
    /// When it was stored, RFC 3339.
    pub created_at: String,
    /// The visit that produced it.
    pub visit_id: Uuid,
}

/// Accept or object.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Decision {
    /// Accept, optionally reserving defects.
    Accept,
    /// Object, naming at least one defect.
    Object,
}

/// An acceptance or an objection. No date or instant: the service decides both.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceInput {
    /// Accept or object.
    pub decision: Decision,
    /// With `accept` the defects reserved, with `object` the defects named: codes of
    /// `serial-mismatch`, `reading-implausible`, `photo-unusable`, `seals-damaged`,
    /// `installation-faulty`, `other`.
    pub defects: Vec<String>,
    /// With `object`: up to 500 characters, required for `other`. With `accept`: `null`.
    #[schema(required = true)]
    pub note: Option<String>,
}

/// A submitted job waiting for acceptance.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AcceptanceItem {
    /// The job.
    pub job_id: Uuid,
    /// The client's reference.
    pub reference: String,
    /// The job type's German name.
    pub job_type_label: String,
    /// The postcode.
    #[schema(required = true)]
    pub postcode: Option<String>,
    /// The street.
    #[schema(required = true)]
    pub street: Option<String>,
    /// The house number.
    #[schema(required = true)]
    pub house_number: Option<String>,
    /// The firm's id.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// When it was submitted, RFC 3339.
    pub submitted_at: String,
    /// The acceptance date.
    pub accept_by: String,
    /// Working days left until the acceptance date ends, today included.
    pub working_days_left: u32,
    /// Why a person is asked to look at it.
    pub marks: Vec<Mark>,
    /// How often it was returned.
    pub returns: u32,
    /// The approved location label of a site-reference job.
    #[schema(required = true)]
    pub location_label: Option<String>,
}

/// A page of jobs waiting for acceptance: marked first, then by acceptance date and
/// reference.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AcceptanceList {
    /// The jobs.
    pub items: Vec<AcceptanceItem>,
    /// How many jobs wait for acceptance, over every page.
    pub total: u32,
    /// How many of them are marked, over every page.
    pub marked: u32,
    /// The cursor of the next page.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// Jobs to accept at once.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptMany {
    /// 1 to 500 submitted jobs.
    pub jobs: Vec<Uuid>,
    /// Defects reserved for every one of them.
    pub reserved: Vec<String>,
}

/// How many jobs were accepted.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AcceptedCount {
    /// The count.
    pub accepted: u32,
}

/// Where a statement stands.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum StatementState {
    /// Its week runs.
    Open,
    /// The firm's review days run.
    Review,
    /// Sealed.
    Sealed,
    /// Sealed, with a paid date.
    Paid,
}

/// A statement in a list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatementSummary {
    /// `{firm}-{yyyy}-w{ww}`.
    pub id: String,
    /// The firm's id.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The week.
    pub week: Week,
    /// The state.
    pub state: StatementState,
    /// „vorläufig", „vorläufig, in Prüfung", „abgeschlossen" or „bezahlt".
    pub state_label: String,
    /// How many lines.
    pub line_count: u32,
    /// The sum of the lines.
    pub total: Money,
    /// The day it is or was sealed.
    pub seal_on: String,
    /// When it was sealed, RFC 3339.
    #[schema(required = true)]
    pub sealed_at: Option<String>,
    /// The due day.
    pub due_on: String,
    /// The paid day.
    #[schema(required = true)]
    pub paid_on: Option<String>,
    /// The firm's objections without an answer.
    pub objections_open: u32,
    /// Whether the development key signs for this deployment.
    pub development: bool,
}

/// A statement with its facts, notice and objections.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Statement {
    /// What a list shows.
    #[serde(flatten)]
    pub summary: StatementSummary,
    /// `sha256:` and 64 hex digits over the signed document, once sealed.
    #[schema(required = true)]
    pub digest: Option<String>,
    /// The fingerprint of the key that signed it, once sealed.
    #[schema(required = true)]
    pub kid: Option<String>,
    /// The same fingerprint in groups of four, as the docs and the verifier show it.
    #[schema(required = true)]
    pub key_fingerprint: Option<String>,
    /// That it names net amounts and is no invoice and no Gutschrift.
    pub notice: String,
    /// The firm's objections that cite it; not part of its signed document.
    pub objections: Vec<LineObjection>,
    /// One German sentence.
    pub sentence: String,
}

/// A page of statements, newest week first.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatementList {
    /// The statements.
    pub items: Vec<StatementSummary>,
    /// The cursor of the next page.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// A firm's statements, newest week first.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FirmStatementList {
    /// The statements.
    pub items: Vec<StatementSummary>,
}

/// Why a line is owed.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LineCause {
    /// An accepted job or a paid failed visit.
    pub kind: LineKind,
    /// The day.
    pub on: String,
    /// Which visit, for a failed visit.
    #[schema(required = true)]
    pub attempt: Option<u32>,
    /// Who was responsible, for a failed visit.
    #[schema(required = true)]
    pub party: Option<Label>,
    /// One German sentence.
    pub sentence: String,
}

/// A line of a statement, with its trace.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatementLine {
    /// The owed item's key.
    pub key: String,
    /// The job.
    pub job_id: Uuid,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_label: String,
    /// The price item.
    pub item: String,
    /// Its German label.
    pub item_label: String,
    /// Why it is owed.
    pub cause: LineCause,
    /// The unit price.
    pub unit: Money,
    /// How many.
    pub quantity: u32,
    /// The unit price times the quantity, rounded once.
    pub amount: Money,
    /// The framework version it is priced under.
    pub framework_version: String,
    /// The job's catalogue version.
    pub catalog_version: String,
    /// The sealed week it was carried from.
    #[schema(required = true)]
    pub carried_from: Option<Week>,
    /// The day of the firm's first objection to it.
    #[schema(required = true)]
    pub objected_on: Option<String>,
    /// The trace in one German sentence.
    pub why: String,
}

/// A page of a statement's lines.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatementLines {
    /// The lines.
    pub items: Vec<StatementLine>,
    /// The cursor of the next page.
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

/// The day a statement was paid.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PaidInput {
    /// `YYYY-MM-DD`, not before the sealing day and not after today.
    pub paid_on: String,
}

/// The coordinator's answer to a firm's objection.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AnswerInput {
    /// 1 to 500 characters.
    pub text: String,
}

/// A firm's objection to a line, or to a statement for a missing line.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LineObjectionInput {
    /// The line; `null` only with `missing-line`.
    #[schema(required = true)]
    pub line_key: Option<String>,
    /// `price-wrong`, `party-wrong`, `missing-line` or `other`.
    pub reason: String,
    /// Up to 500 characters; required for `missing-line` and `other`.
    #[schema(required = true)]
    pub note: Option<String>,
}

/// An answer to a firm's objection.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ObjectionAnswer {
    /// The text.
    pub text: String,
    /// When, RFC 3339.
    pub created_at: String,
}

/// A firm's objection to a line or a statement, with its answer.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LineObjection {
    /// The objection.
    pub id: Uuid,
    /// The statement it cites.
    pub statement_id: String,
    /// The line, or `null` for a missing line.
    #[schema(required = true)]
    pub line_key: Option<String>,
    /// The line's job's reference.
    #[schema(required = true)]
    pub reference: Option<String>,
    /// Why.
    pub reason: Label,
    /// What the firm wrote.
    #[schema(required = true)]
    pub note: Option<String>,
    /// When, RFC 3339.
    pub created_at: String,
    /// The coordinator's answer.
    #[schema(required = true)]
    pub answer: Option<ObjectionAnswer>,
}

/// `yes`, `no` or `open`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AnswerState {
    /// Yes.
    Yes,
    /// No.
    No,
    /// Not answered yet.
    Open,
}

/// One of the record's three answers.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Answer {
    /// The state.
    pub state: AnswerState,
    /// One German sentence.
    pub sentence: String,
    /// The day that will answer an open answer.
    #[schema(required = true)]
    pub until: Option<String>,
}

/// The three answers.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordAnswers {
    /// „Durfte er?"; never open.
    pub allowed: Answer,
    /// „Erledigt?"
    pub done: Answer,
    /// „Was ist geschuldet?"
    pub owed: Answer,
}

/// The job a record is about.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordJob {
    /// The job.
    pub id: Uuid,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_label: String,
    /// The job's catalogue version.
    pub catalog_version: String,
    /// The firm's id.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The job's state.
    pub state: Label,
}

/// Whose Nachweis.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RecordSubject {
    /// The firm.
    Firm,
    /// The person.
    Person,
}

/// A Nachweis record the decision at submission was held against.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordNachweis {
    /// Whose it is.
    pub subject: RecordSubject,
    /// The Nachweis kind.
    pub kind: String,
    /// Its German label.
    pub label: String,
    /// The firm's or the person's name.
    pub holder: String,
    /// The scope the job type requires of it.
    #[schema(required = true)]
    pub scope: Option<String>,
    /// Its first valid day.
    #[schema(required = true)]
    pub valid_from: Option<String>,
    /// Its last valid day.
    #[schema(required = true)]
    pub valid_until: Option<String>,
    /// The paragraph that requires it.
    #[schema(required = true)]
    pub rule: Option<String>,
}

/// A visit under „Durfte er?".
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordAllowedVisit {
    /// The visit.
    pub visit_id: Uuid,
    /// Which visit, from 1.
    pub attempt: u32,
    /// Its day.
    pub day: String,
    /// The person.
    pub person_name: String,
    /// The decision for firm and person, as made when the visit closed.
    pub eligibility: VisitEligibility,
    /// The records it was held against.
    pub nachweise: Vec<RecordNachweis>,
}

/// „Durfte er?"'s evidence.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordAllowed {
    /// The submitted and failed visits.
    pub visits: Vec<RecordAllowedVisit>,
}

/// „Erledigt?"'s evidence.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordDone {
    /// The visits.
    pub visits: Vec<VisitView>,
    /// The notices.
    pub notices: Vec<Notice>,
    /// The acceptance.
    #[schema(required = true)]
    pub acceptance: Option<Acceptance>,
    /// The objections.
    pub objections: Vec<Objection>,
    /// The results.
    pub results: Vec<ResultEntry>,
    /// The marks; empty for a firm.
    pub marks: Vec<Mark>,
}

/// The statement of a record's accepted line.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordStatement {
    /// The statement.
    pub id: String,
    /// Its week.
    pub week: Week,
    /// Its state.
    pub state: Label,
    /// When it was sealed.
    #[schema(required = true)]
    pub sealed_at: Option<String>,
    /// The digest of its document.
    #[schema(required = true)]
    pub digest: Option<String>,
    /// The key that signed it.
    #[schema(required = true)]
    pub kid: Option<String>,
    /// Its due day.
    pub due_on: String,
    /// Its paid day.
    #[schema(required = true)]
    pub paid_on: Option<String>,
}

/// „Was ist geschuldet?"'s evidence.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordOwed {
    /// The lines.
    pub lines: Vec<MoneyLine>,
    /// The statement of the accepted line.
    #[schema(required = true)]
    pub statement: Option<RecordStatement>,
}

/// The deployment's signing key.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordKey {
    /// The fingerprint.
    pub kid: String,
    /// The fingerprint in groups of four.
    pub fingerprint: String,
    /// Whether it is the published development key.
    pub development: bool,
}

/// A job's three answers with their evidence.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JobRecord {
    /// The job.
    pub job: RecordJob,
    /// The instant it states, RFC 3339.
    pub as_of: String,
    /// Whether the development key signs for this deployment.
    pub development: bool,
    /// The three answers.
    pub answers: RecordAnswers,
    /// „Durfte er?"
    pub allowed: RecordAllowed,
    /// „Erledigt?"
    pub done: RecordDone,
    /// „Was ist geschuldet?"
    pub owed: RecordOwed,
    /// The key.
    pub key: RecordKey,
}

/// The signature algorithm.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub enum KeyAlg {
    /// Ed25519.
    Ed25519,
}

/// A key the deployment signs or signed with.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublishedKey {
    /// The fingerprint: 32 hex digits of SHA-256 over the public key.
    pub kid: String,
    /// The algorithm.
    pub alg: KeyAlg,
    /// The 32-byte public key, base64url without padding.
    pub public_key: String,
    /// Its first day.
    pub valid_from: String,
    /// Its last day; `null` while current.
    #[schema(required = true)]
    pub valid_until: Option<String>,
    /// Whether it is the published development key.
    pub development: bool,
}

/// The keys a bundle's signature is compared with: the current one first.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KeysDocument {
    /// The keys.
    pub keys: Vec<PublishedKey>,
}

/// How far `play` goes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum PlayUntil {
    /// The package is taken.
    Taken,
    /// The job is submitted.
    Submitted,
    /// The job is accepted.
    Accepted,
    /// Its statement is sealed.
    Sealed,
}

/// What `play` is asked for.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayInput {
    /// The state to reach.
    pub until: PlayUntil,
}

/// One step of `play`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlayStep {
    /// `imported`, `taken`, `submitted`, `accepted`, `sealed` or `already`.
    pub step: String,
    /// The German heading.
    pub heading: String,
    /// The clock after the step, RFC 3339.
    pub clock: String,
    /// What was decided and why, in German.
    pub sentences: Vec<String>,
}

/// What `play` did.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlayReport {
    /// The steps, in order.
    pub steps: Vec<PlayStep>,
    /// The job of the road.
    #[schema(required = true)]
    pub job_id: Option<Uuid>,
    /// Its reference.
    #[schema(required = true)]
    pub reference: Option<String>,
    /// Its statement.
    #[schema(required = true)]
    pub statement_id: Option<String>,
    /// The address of its record.
    #[schema(required = true)]
    pub record_href: Option<String>,
    /// The state reached.
    pub reached: String,
}

/// What the performance seed added.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SeedReport {
    /// Jobs now waiting for acceptance that the seed added; 0 when it ran before.
    pub waiting: u32,
    /// The open statement of 500 lines.
    #[schema(required = true)]
    pub statement_id: Option<String>,
    /// The job with ten photos.
    #[schema(required = true)]
    pub photo_job_id: Option<Uuid>,
}
