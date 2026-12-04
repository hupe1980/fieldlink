//! The event types fieldlink emits and the patterns a subscription names.

/// A job arrived and is stored.
pub const JOB_CREATED: &str = "de.fieldlink.job.created";
/// A firm took the job's package.
pub const JOB_PLACED: &str = "de.fieldlink.job.placed";
/// The firm cannot take the job's package, or did not answer in time.
pub const JOB_UNPLACED: &str = "de.fieldlink.job.unplaced";
/// The client cancelled the job.
pub const JOB_CANCELLED: &str = "de.fieldlink.job.cancelled";
/// A visit was submitted with complete evidence.
pub const JOB_SUBMITTED: &str = "de.fieldlink.job.submitted";
/// The last allowed visit failed, or an outcome ended the job.
pub const JOB_FAILED: &str = "de.fieldlink.job.failed";
/// A submitted job was accepted.
pub const JOB_ACCEPTED: &str = "de.fieldlink.job.accepted";
/// An objection returned a job to its firm.
pub const JOB_RETURNED: &str = "de.fieldlink.job.returned";

/// A firm's weekly statement was sealed.
pub const STATEMENT_SEALED: &str = "de.fieldlink.statement.sealed";
/// A paid date was recorded for a sealed statement.
pub const STATEMENT_PAID: &str = "de.fieldlink.statement.paid";

/// A visit ended with an outcome instead of the work.
pub const VISIT_FAILED: &str = "de.fieldlink.visit.failed";
/// A firm agreed the day of a visit with the customer.
pub const VISIT_SCHEDULED: &str = "de.fieldlink.visit.scheduled";

/// A package was called off to its firm.
pub const PACKAGE_OFFERED: &str = "de.fieldlink.package.offered";
/// The firm took the package.
pub const PACKAGE_TAKEN: &str = "de.fieldlink.package.taken";
/// The firm cannot take the package, or did not answer in time.
pub const PACKAGE_UNPLACED: &str = "de.fieldlink.package.unplaced";

/// fieldlink's answer to an `erasure@1`: what it did with the household's data.
pub const ERASURE_CONFIRMED: &str = "de.fieldlink.erasure.confirmed";

/// Reserved for the test of a subscription.
pub const TEST_PING: &str = "de.fieldlink.test.ping";

/// Every event of a job, as a subscription names them.
pub const JOB_PATTERN: &str = "de.fieldlink.job.*";
/// Every event of a package, as a subscription names them.
pub const PACKAGE_PATTERN: &str = "de.fieldlink.package.*";

/// Every event of a visit, as a subscription names them.
pub const VISIT_PATTERN: &str = "de.fieldlink.visit.*";
/// Every event of a statement, as a subscription names them.
pub const STATEMENT_PATTERN: &str = "de.fieldlink.statement.*";
/// Every answer to an erasure, as a subscription names them.
pub const ERASURE_PATTERN: &str = "de.fieldlink.erasure.*";
/// Every event.
pub const ALL_PATTERN: &str = "de.fieldlink.*";

/// The role contract a visit fact is published as: the profile's schema URI.
pub const APPOINTMENT: &str = "urn:open-utility-stack:appointment:1";
/// The role contract of an erasure fieldlink receives.
pub const ERASURE: &str = "urn:open-utility-stack:erasure:1";
/// The role contract of fieldlink's answer to an erasure.
pub const ERASURE_CONFIRMATION: &str = "urn:open-utility-stack:erasure:1#/$defs/Confirmation";

/// Where the schema of a type's `data` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schema {
    /// fieldlink's own, published under [`super::SCHEMA_BASE`].
    Own,
    /// A role contract's URI; fieldlink's own schema describes its `de.fieldlink` extension.
    Profile(&'static str),
}

/// How a type's events are classified (`dataclassification` and, for personal data,
/// `dataregulation` and `datacategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    /// Nothing worth protecting.
    Public,
    /// Business data of the Auftraggeber and its firms.
    Confidential,
    /// About a household's order or a firm that may be one person: GDPR, standard category.
    Personal,
}

impl Classification {
    /// The CloudEvents `dataclassification` value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Confidential | Self::Personal => "confidential",
        }
    }
}

/// A type the service may emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The type.
    pub kind: &'static str,
    /// Where its data's schema is.
    pub schema: Schema,
    /// How its events are classified.
    pub classification: Classification,
}

const fn entry(kind: &'static str, schema: Schema, classification: Classification) -> Entry {
    Entry {
        kind,
        schema,
        classification,
    }
}

const OWN: Schema = Schema::Own;
const VISIT: Schema = Schema::Profile(APPOINTMENT);
const PERSONAL: Classification = Classification::Personal;

/// Every type the service emits; nothing else is appended.
pub const ENTRIES: [Entry; 17] = [
    entry(JOB_CREATED, OWN, PERSONAL),
    entry(JOB_PLACED, OWN, PERSONAL),
    entry(JOB_UNPLACED, OWN, PERSONAL),
    entry(JOB_CANCELLED, VISIT, PERSONAL),
    entry(JOB_SUBMITTED, VISIT, PERSONAL),
    entry(JOB_FAILED, OWN, PERSONAL),
    entry(JOB_ACCEPTED, OWN, PERSONAL),
    entry(JOB_RETURNED, OWN, PERSONAL),
    entry(VISIT_FAILED, VISIT, PERSONAL),
    entry(VISIT_SCHEDULED, VISIT, PERSONAL),
    entry(STATEMENT_SEALED, OWN, PERSONAL),
    entry(STATEMENT_PAID, OWN, PERSONAL),
    entry(PACKAGE_OFFERED, OWN, Classification::Confidential),
    entry(PACKAGE_TAKEN, OWN, Classification::Confidential),
    entry(PACKAGE_UNPLACED, OWN, Classification::Confidential),
    entry(
        ERASURE_CONFIRMED,
        Schema::Profile(ERASURE_CONFIRMATION),
        PERSONAL,
    ),
    entry(TEST_PING, OWN, Classification::Public),
];

/// The entry of a type.
pub fn find(kind: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|entry| entry.kind == kind)
}

/// Every type.
pub fn all() -> [&'static str; 17] {
    ENTRIES.map(|entry| entry.kind)
}

/// The subscription patterns: one per aggregate, and one for everything.
pub const fn patterns() -> [&'static str; 6] {
    [
        JOB_PATTERN,
        PACKAGE_PATTERN,
        VISIT_PATTERN,
        STATEMENT_PATTERN,
        ERASURE_PATTERN,
        ALL_PATTERN,
    ]
}

/// Whether a subscription that names `pattern` gets events of `kind`: a pattern
/// covers the types under its prefix, a type covers itself.
pub fn matches(pattern: &str, kind: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => prefix.ends_with('.') && kind.starts_with(prefix),
        None => pattern == kind,
    }
}

/// Whether a subscription may name `text`: one of [`patterns`], or a type that
/// is stored. The test event is sent on request and never matched.
pub fn is_subscribable(text: &str) -> bool {
    patterns().contains(&text) || (text != TEST_PING && all().contains(&text))
}
