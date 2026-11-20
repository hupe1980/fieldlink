//! Nachweis records: the dated, optionally reviewed proofs a firm or a person holds.

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::catalog::{Catalog, Subject};
use crate::date::Date;
use crate::explain::{Input, Refusal};
use crate::ids::Id;
use crate::limits::{Limit, MAX_FILE_BYTES, MAX_RECORDS, MAX_TEXT_CHARS, exceeds_chars};

/// One proof held by a firm or a person.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nachweis {
    /// The Nachweis kind of the catalogue.
    pub kind: Id,
    /// Who issued it. Never part of an answer.
    pub issuer: String,
    /// The document's number. Never part of an answer.
    #[serde(default)]
    pub number: Option<String>,
    /// The first valid day.
    pub valid_from: Date,
    /// The last valid day; absent means valid from the first day onward.
    #[serde(default)]
    pub valid_until: Option<Date>,
    /// The scopes it carries.
    #[serde(default)]
    pub scopes: Vec<Id>,
    /// Who checked the document and when; an unreviewed record never counts.
    #[serde(default)]
    pub review: Option<Review>,
}

/// That a person looked at a Nachweis, and when.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    /// Who reviewed it.
    pub by: String,
    /// The day of the review.
    pub on: Date,
}

/// A firm or a person with its records.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holder {
    /// The holder's name.
    pub name: String,
    /// The holder's records.
    #[serde(default)]
    pub nachweise: Vec<Nachweis>,
}

/// A firm and, optionally, the person who would do the work.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parties {
    /// The partner firm.
    pub firm: Holder,
    /// The person, if the question is about one.
    #[serde(default)]
    pub person: Option<Holder>,
}

/// Reads a record from JSON; unknown fields and oversized text are refused.
pub(crate) fn from_json<T: DeserializeOwned>(text: &str, input: Input) -> Result<T, Refusal> {
    if text.len() > MAX_FILE_BYTES {
        return Err(Refusal::limit(Limit::FileSize));
    }
    // serde would also read a struct from an array of its fields in order.
    if !text.trim_start().starts_with('{') {
        return Err(Refusal::unreadable(input));
    }
    serde_json::from_str(text).map_err(|_| Refusal::unreadable(input))
}

impl Parties {
    /// Reads the parties from JSON.
    pub fn from_json(text: &str) -> Result<Self, Refusal> {
        from_json(text, Input::Parties)
    }

    /// The person to ask about: none unless `asked`, and a refusal if asked and absent.
    pub fn person_if(&self, asked: bool) -> Result<Option<&Holder>, Refusal> {
        match (asked, &self.person) {
            (false, _) => Ok(None),
            (true, Some(person)) => Ok(Some(person)),
            (true, None) => Err(Refusal::no_person()),
        }
    }
}

impl Holder {
    /// Checks the records against the catalogue and the limits: every kind exists and
    /// is about `subject`, and no record ends before it begins.
    pub fn validate(&self, catalog: &Catalog, subject: Subject) -> Result<(), Refusal> {
        if self.nachweise.len() > MAX_RECORDS {
            return Err(Refusal::limit(Limit::Records));
        }
        let too_long = |s: &str| exceeds_chars(s, MAX_TEXT_CHARS);
        if too_long(&self.name) {
            return Err(Refusal::limit(Limit::Text));
        }
        for record in &self.nachweise {
            let texts = [
                Some(record.issuer.as_str()),
                record.number.as_deref(),
                record.review.as_ref().map(|r| r.by.as_str()),
            ];
            if texts.into_iter().flatten().any(too_long) {
                return Err(Refusal::limit(Limit::Text));
            }
            let Some(kind) = catalog.nachweis_kinds().get(&record.kind) else {
                return Err(Refusal::unknown_nachweis(record.kind.as_str()));
            };
            if kind.subject != subject {
                return Err(Refusal::wrong_subject(&kind.label, subject));
            }
            if record
                .valid_until
                .is_some_and(|until| until < record.valid_from)
            {
                return Err(Refusal::ends_before_start(&kind.label));
            }
        }
        Ok(())
    }
}
