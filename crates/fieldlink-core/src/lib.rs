//! # fieldlink
//!
//! The core of a field service platform: a catalogue of job types its author can test,
//! and two pure decisions that always say why.
//!
//! - [`compile`] turns the files of a catalogue directory into a validated [`Catalog`]
//!   with a content version, or into every error at once.
//! - [`eligible()`] decides whether a firm, and optionally a person, may do a job type
//!   on a day, with ordered reasons and the earliest day that cures them.
//! - [`complete()`] decides whether a visit's evidence is complete, with the unmet
//!   items in the order of the steps.
//! - [`golden::run`] runs the catalogue's own golden tests.
//! - [`job::validate`] checks a job document and returns the job or every fault;
//!   [`sheet`] turns a spreadsheet row into such a document.
//! - [`party::compile`] reads the Auftraggeber, the firms and the frameworks of a data
//!   directory; [`framework::assign`] finds the firm for a postcode and a job type,
//!   and [`package::summarise`] says what a firm may know of its jobs before it takes
//!   them.
//! - [`visit::check_end`] says who is responsible when a visit ends without the work,
//!   and [`visit::after_failure`] whether the job gets another visit.
//! - [`photo::measure`] says how sharp and how bright a photo is, in whole numbers;
//!   [`jpeg::strip_metadata`] removes what a photo file says beyond its picture, and
//!   [`scan::serial_of`] finds the serial in a meter's label.
//! - [`result::device_change`] builds the document a client's system books from.
//! - [`appointment`] says whether an agreement or a written announcement fits a job
//!   type's policy, and names the first permitted day.
//! - [`workdays::add`] counts working days.
//!
//! The crate reads no clock, file, environment or network, contains no `unsafe` and no
//! floating point, and iterates only ordered collections: equal inputs give
//! byte-identical answers, natively and in WebAssembly.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod accept;
pub mod appointment;
pub mod bundle;
pub mod canonical;
pub mod catalog;
pub mod complete;
pub mod date;
pub mod demo;
pub mod eligible;
pub mod evidence;
pub mod explain;
pub mod framework;
pub mod golden;
pub mod ids;
pub mod job;
pub mod jpeg;
pub mod keys;
pub mod limits;
pub mod money;
pub mod nachweis;
pub mod owed;
pub mod package;
pub mod party;
pub mod photo;
pub mod posting;
pub mod record;
pub mod result;
pub mod sample;
pub mod scan;
pub mod settle;
pub mod sheet;
pub mod subscription;
pub mod text;
pub mod visit;
pub mod week;
pub mod workdays;

pub use catalog::{
    Capture, CaptureKind, Catalog, Check, ChoiceOption, CompileCode, CompileError, Fact, JobType,
    NachweisKind, Per, Requirement, ResultField, Retention, Shape, SourceFile, Step, Subject,
    Version, compile,
};
pub use complete::{Completeness, ItemCode, Mark, MarkCode, UnmetItem, complete};
pub use date::Date;
pub use eligible::{Eligibility, EligibilityCode, EligibilityReason, eligible};
pub use evidence::{Captured, Device, Evidence, JobFacts, Register, Unit, parse_reading};
pub use explain::{Refusal, RefusalCode};
pub use framework::{Assignment, Framework, Lot, PostcodeRange, Price};
pub use golden::{GoldenFailure, GoldenTest};
pub use ids::{Id, RuleId};
pub use job::{
    Customer, Fault, FaultCode, FlagKind, HistoryCause, JobDocument, JobState, Moment, Site,
    Timestamp, ValidJob,
};
pub use limits::Limit;
pub use nachweis::{Holder, Nachweis, Parties, Review};
pub use package::{DeclineReason, PackageState, PackageSummary, PriceLine, StreetCount};
pub use party::{Anrede, Auftraggeber, Bundesland, Directory, FirmFile, Person};
pub use photo::Measure;
pub use result::{DeviceChange, ResultInput};
pub use sheet::{Defaults, Field, Mapping, Row, RowFault};
pub use subscription::{AddressFault, DeliveryError, PauseReason};
pub use visit::{KeepReason, Outcome, OutcomeReason, Party, PhotoRule, VisitEnd};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// The pages of the documentation site that have Rust examples, run as doctests.
#[cfg(doctest)]
mod site_doctests {
    #[doc = include_str!("../../../site/content/docs/catalogue.md")]
    struct Catalogue;
    #[doc = include_str!("../../../site/content/docs/eligibility.md")]
    struct Eligibility;
    #[doc = include_str!("../../../site/content/docs/completeness.md")]
    struct Completeness;
    #[doc = include_str!("../../../site/content/docs/golden-tests.md")]
    struct GoldenTests;
    #[doc = include_str!("../../../site/content/docs/job-document.md")]
    struct JobDocument;
}
