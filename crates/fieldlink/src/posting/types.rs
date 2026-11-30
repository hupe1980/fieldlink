//! The two event types the receiver check reads, and the schemas it embeds. The
//! command is published without the service, so it keeps its own copies; tests
//! hold them to the service's catalogue and the repository's schemas.

/// A job document.
pub const INPUT: &str = include_str!("../../schemas/job.v1.json");
/// fieldlink's own part of a submitted visit's event.
pub const SUBMITTED: &str = include_str!("../../schemas/de.fieldlink.job.submitted.json");
/// A failed job's event data.
pub const FAILED: &str = include_str!("../../schemas/de.fieldlink.job.failed.json");
/// The type of a submitted visit's event; its data's `de.fieldlink` extension holds the result.
pub const JOB_SUBMITTED: &str = "de.fieldlink.job.submitted";
/// The type of a failed job's event.
pub const JOB_FAILED: &str = "de.fieldlink.job.failed";
