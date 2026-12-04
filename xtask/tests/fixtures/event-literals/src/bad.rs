// A comment may name de.fieldlink.job.created.
/// So may documentation: `de.fieldlink.package.offered`.
fn kind(placed: bool) -> &'static str {
    if placed { "de.fieldlink.job.placed" } else { catalog::JOB_CREATED }
}
const PATTERN: &str = "de.fieldlink.package.*";
