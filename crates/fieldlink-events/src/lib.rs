//! The CloudEvents types fieldlink sends, and nothing else.
//!
//! Each [`EventType`] carries its wire name (`de.fieldlink.<aggregate>.<event>`), the
//! versioned URI of the JSON Schema its `data` follows, its data classification and
//! whether it is a household's personal data. A sender takes all four from here, so no
//! handler decides them; a receiver looks a type up by name.
//!
//! ```
//! use fieldlink_events::{Classification, EventType, JOB_PLACED};
//!
//! let kind: EventType = "de.fieldlink.job.placed".parse().expect("a fieldlink type");
//! assert_eq!(kind, JOB_PLACED);
//! assert_eq!(kind.classification(), Classification::Confidential);
//! assert!(kind.personal_data().is_some());
//! assert_eq!(
//!     kind.dataschema(),
//!     "https://fieldlink.dev/schemas/events/v1/de.fieldlink.job.placed.json"
//! );
//! assert!("de.fieldlink.job.invented".parse::<EventType>().is_err());
//! ```
//!
//! Some of fieldlink's types carry a document another specification owns (a role
//! contract); the daemon that sends them declares them with [`EventType::declare`]
//! and that specification's URI. They are not in [`all`].
//!
//! Without features the crate has no dependency and needs no standard library.
//! Feature `envelope` builds and opens the events themselves ([`envelope`]).

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

// The README's examples run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

#[cfg(feature = "envelope")]
extern crate alloc;

use core::fmt;
use core::str::FromStr;

#[cfg(feature = "envelope")]
pub mod envelope;

/// The prefix of every fieldlink type.
pub const PREFIX: &str = "de.fieldlink.";

/// Where fieldlink's own schemas are published: `<base><type>.json`. The major version
/// is in the path.
pub const SCHEMA_BASE: &str = "https://fieldlink.dev/schemas/events/v1/";

/// The `dataregulation` of every event that carries personal data.
pub const GDPR: &str = "GDPR";

/// How sensitive an event is: the CloudEvents `dataclassification`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Classification {
    /// Nothing worth protecting.
    Public,
    /// Business data of the Auftraggeber and its firms, or a household's.
    Confidential,
}

impl Classification {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Confidential => "confidential",
        }
    }

    /// The classification of a wire value.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Public, Self::Confidential]
            .into_iter()
            .find(|level| level.as_str() == text)
    }
}

/// The GDPR category of an event about a household: the CloudEvents `datacategory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PersonalData {
    /// Name, address, readings, photos of a household's job: not Art. 9 data.
    Standard,
}

impl PersonalData {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
        }
    }

    /// The category of a wire value.
    pub fn parse(text: &str) -> Option<Self> {
        (text == Self::Standard.as_str()).then_some(Self::Standard)
    }
}

/// A type fieldlink sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventType {
    name: &'static str,
    dataschema: &'static str,
    classification: Classification,
    personal: Option<PersonalData>,
}

impl EventType {
    /// A type whose `data` is a document another specification owns, such as a role
    /// contract: `dataschema` is that document's URI.
    ///
    /// # Panics
    /// When `name` does not start with [`PREFIX`], or `dataschema` has a fragment,
    /// which CloudEvents forbids; in a `const`, at compile time.
    pub const fn declare(
        name: &'static str,
        dataschema: &'static str,
        classification: Classification,
        personal: Option<PersonalData>,
    ) -> Self {
        assert!(
            in_namespace(name),
            "a fieldlink type starts with `de.fieldlink.`"
        );
        assert!(
            !has_fragment(dataschema),
            "a dataschema is an absolute URI without fragment"
        );
        Self {
            name,
            dataschema,
            classification,
            personal,
        }
    }

    /// The wire name, the CloudEvents `type`.
    pub const fn as_str(self) -> &'static str {
        self.name
    }

    /// The URI of the schema `data` follows, the CloudEvents `dataschema`.
    pub const fn dataschema(self) -> &'static str {
        self.dataschema
    }

    /// The `dataclassification`.
    pub const fn classification(self) -> Classification {
        self.classification
    }

    /// The `datacategory`, when the event is a household's personal data; then its
    /// `dataregulation` is [`GDPR`].
    pub const fn personal_data(self) -> Option<PersonalData> {
        self.personal
    }

    /// Whether `data` follows a schema fieldlink publishes under [`SCHEMA_BASE`].
    pub fn is_own(self) -> bool {
        self.dataschema.starts_with(SCHEMA_BASE)
    }
}

impl fmt::Display for EventType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// A name that is not a type of [`all`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownType;

impl fmt::Display for UnknownType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a fieldlink event type")
    }
}

impl core::error::Error for UnknownType {}

impl FromStr for EventType {
    type Err = UnknownType;

    fn from_str(name: &str) -> Result<Self, UnknownType> {
        find(name).ok_or(UnknownType)
    }
}

const fn in_namespace(name: &str) -> bool {
    let (name, prefix) = (name.as_bytes(), PREFIX.as_bytes());
    if name.len() <= prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if name[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn has_fragment(uri: &str) -> bool {
    let uri = uri.as_bytes();
    let mut i = 0;
    while i < uri.len() {
        if uri[i] == b'#' {
            return true;
        }
        i += 1;
    }
    false
}

macro_rules! own {
    ($(#[$doc:meta])* $constant:ident = $name:literal, $classification:ident, $personal:expr) => {
        $(#[$doc])*
        pub const $constant: EventType = EventType {
            name: $name,
            dataschema: concat!("https://fieldlink.dev/schemas/events/v1/", $name, ".json"),
            classification: Classification::$classification,
            personal: $personal,
        };
    };
}

const HOUSEHOLD: Option<PersonalData> = Some(PersonalData::Standard);

own!(
    /// A job arrived and is stored.
    JOB_CREATED = "de.fieldlink.job.created", Confidential, HOUSEHOLD
);
own!(
    /// A firm took the job's package.
    JOB_PLACED = "de.fieldlink.job.placed", Confidential, HOUSEHOLD
);
own!(
    /// The firm cannot take the job's package, or did not answer in time.
    JOB_UNPLACED = "de.fieldlink.job.unplaced", Confidential, HOUSEHOLD
);
own!(
    /// The client withdrew the job.
    JOB_CANCELLED = "de.fieldlink.job.cancelled", Confidential, HOUSEHOLD
);
own!(
    /// The last allowed visit failed, or an outcome ended the job.
    JOB_FAILED = "de.fieldlink.job.failed", Confidential, HOUSEHOLD
);
own!(
    /// A submitted job was accepted.
    JOB_ACCEPTED = "de.fieldlink.job.accepted", Confidential, HOUSEHOLD
);
own!(
    /// An objection returned a job to its firm.
    JOB_RETURNED = "de.fieldlink.job.returned", Confidential, HOUSEHOLD
);
own!(
    /// A firm's weekly statement was sealed.
    STATEMENT_SEALED = "de.fieldlink.statement.sealed", Confidential, HOUSEHOLD
);
own!(
    /// A paid date was recorded for a sealed statement.
    STATEMENT_PAID = "de.fieldlink.statement.paid", Confidential, HOUSEHOLD
);
own!(
    /// A package was called off to its firm.
    PACKAGE_OFFERED = "de.fieldlink.package.offered", Confidential, None
);
own!(
    /// The firm took the package.
    PACKAGE_TAKEN = "de.fieldlink.package.taken", Confidential, None
);
own!(
    /// The firm cannot take the package, or did not answer in time.
    PACKAGE_UNPLACED = "de.fieldlink.package.unplaced", Confidential, None
);
own!(
    /// Sent on request to test a subscription; never matched by its filters.
    TEST_PING = "de.fieldlink.test.ping", Public, None
);

const ALL: [EventType; 13] = [
    JOB_CREATED,
    JOB_PLACED,
    JOB_UNPLACED,
    JOB_CANCELLED,
    JOB_FAILED,
    JOB_ACCEPTED,
    JOB_RETURNED,
    STATEMENT_SEALED,
    STATEMENT_PAID,
    PACKAGE_OFFERED,
    PACKAGE_TAKEN,
    PACKAGE_UNPLACED,
    TEST_PING,
];

/// Every type whose schema fieldlink publishes.
pub const fn all() -> &'static [EventType] {
    &ALL
}

/// The type of this name, if fieldlink publishes its schema.
pub fn find(name: &str) -> Option<EventType> {
    ALL.iter().copied().find(|kind| kind.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_grammar_are_unique_and_found() {
        for (i, kind) in all().iter().enumerate() {
            let rest = kind.as_str().strip_prefix(PREFIX).unwrap();
            let segments: [&str; 2] = {
                let mut parts = rest.split('.');
                [parts.next().unwrap(), parts.next().unwrap()]
            };
            assert!(rest.split('.').count() == 2, "{kind}");
            for segment in segments {
                assert!(
                    !segment.is_empty()
                        && segment.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                    "{kind}"
                );
            }
            assert!(all()[..i].iter().all(|other| other != kind), "{kind}");
            assert_eq!(find(kind.as_str()), Some(*kind));
            assert!(kind.is_own());
        }
        assert_eq!(find("de.fieldlink.job"), None);
    }

    #[test]
    fn a_declared_type_is_not_in_the_catalogue() {
        const ROLE: EventType = EventType::declare(
            "de.fieldlink.visit.scheduled",
            "urn:example:appointment:1",
            Classification::Confidential,
            Some(PersonalData::Standard),
        );
        assert!(!ROLE.is_own());
        assert_eq!(find(ROLE.as_str()), None);
    }

    #[test]
    #[should_panic(expected = "starts with")]
    fn a_declared_type_stays_in_the_namespace() {
        let _ = EventType::declare("de.other.thing.done", "urn:x", Classification::Public, None);
    }

    #[test]
    #[should_panic(expected = "without fragment")]
    fn a_dataschema_names_a_document_not_a_part_of_it() {
        let _ = EventType::declare(
            "de.fieldlink.thing.done",
            "urn:x:1#/$defs/Part",
            Classification::Public,
            None,
        );
    }
}
