//! The catalogue: its compiled model, the compiler and the content version.

mod model;
mod parse;
mod profile;
mod tree;
mod version;

pub use model::{
    Capture, CaptureKind, Catalog, Check, ChoiceOption, DEFAULT_ATTEMPTS, DEFAULT_SHARP_THRESHOLD,
    DEVICE_CHANGE_V1, Fact, JobType, MAX_ATTEMPTS, MAX_SHARP_THRESHOLD, NachweisKind, Per,
    RESULT_SHAPES, Requirement, ResultField, Retention, Step, Subject, Version,
};
pub use parse::{CompileCode, CompileError, Shape, SourceFile, compile};
pub(crate) use tree::{Entry, Errors, Table};
pub(crate) use version::Canonical;

pub use profile::{JobProfile, LocationMode, schema_for, valid_opaque, valid_text};
pub(crate) use profile::{MAX_OBSERVATIONS, Projection, ProjectionOp, opaque_bytes, projections};
