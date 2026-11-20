//! Identifiers: the ids a catalogue declares and the rule ids that name a paragraph.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Most characters in an [`Id`].
pub const MAX_ID_LEN: usize = 64;

/// A catalogue identifier: lower-case letters, digits and hyphens, 1–64 characters,
/// starting with a letter.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(String);

/// The text that was refused as an [`Id`] or a [`RuleId`], shortened for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidId(pub String);

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid id `{}`", self.0)
    }
}

impl std::error::Error for InvalidId {}

/// At most [`MAX_ID_LEN`] characters of `s`, so a refused id never echoes a whole file.
pub(crate) fn clip(s: &str) -> String {
    let mut out: String = s.chars().take(MAX_ID_LEN).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

impl Id {
    /// Parses an identifier; anything outside the grammar is refused.
    pub fn parse(s: &str) -> Result<Self, InvalidId> {
        let mut bytes = s.bytes();
        let starts_with_letter = bytes.next().is_some_and(|b| b.is_ascii_lowercase());
        let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if starts_with_letter && rest_ok && s.len() <= MAX_ID_LEN {
            Ok(Self(s.to_owned()))
        } else {
            Err(InvalidId(clip(s)))
        }
    }

    /// The identifier as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Id {
    type Error = InvalidId;

    fn try_from(s: String) -> Result<Self, InvalidId> {
        Self::parse(&s)
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.0
    }
}

/// A rule id naming a paragraph: `DE` or `EU`, then at least two alphanumeric
/// segments joined by hyphens (`DE-NAV-13-2`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RuleId(String);

impl RuleId {
    /// Parses a rule id; anything outside the grammar is refused.
    pub fn parse(s: &str) -> Result<Self, InvalidId> {
        let mut segments = s.split('-');
        let jurisdiction = matches!(segments.next(), Some("DE" | "EU"));
        let mut count = 0_usize;
        let segments_ok = segments.all(|seg| {
            count = count.saturating_add(1);
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric())
        });
        if jurisdiction && segments_ok && count >= 2 {
            Ok(Self(s.to_owned()))
        } else {
            Err(InvalidId(clip(s)))
        }
    }

    /// The rule id as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for RuleId {
    type Error = InvalidId;

    fn try_from(s: String) -> Result<Self, InvalidId> {
        Self::parse(&s)
    }
}

impl From<RuleId> for String {
    fn from(id: RuleId) -> Self {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_grammar() {
        for ok in ["a", "old-meter", "werk-2", "x1", &"a".repeat(64)] {
            assert_eq!(Id::parse(ok).unwrap().as_str(), ok);
        }
        for bad in [
            "",
            "1a",
            "-a",
            "Alt",
            "zähler",
            "a_b",
            "a b",
            "a.b",
            &"a".repeat(65),
        ] {
            assert!(Id::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_refused_id_is_shortened() {
        let InvalidId(shown) = Id::parse(&"X".repeat(10_000)).unwrap_err();
        assert_eq!(shown.chars().count(), MAX_ID_LEN + 1);
    }

    #[test]
    fn rule_ids_name_jurisdiction_instrument_and_paragraph() {
        for ok in ["DE-NAV-13-2", "DE-HwO-1-1", "DE-DGUV-V3-3"] {
            assert_eq!(RuleId::parse(ok).unwrap().as_str(), ok);
        }
        for bad in [
            "",
            "DE",
            "DE-",
            "DE-NAV",
            "FR-NAV-13-2x",
            "DE--13",
            "DE-NAV-13-",
            "de-nav-13-2",
            "DE-NAV-§13",
        ] {
            assert!(RuleId::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ids_are_strings_on_the_wire() {
        let id: Id = serde_json::from_str("\"old-meter\"").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"old-meter\"");
        assert!(serde_json::from_str::<Id>("\"Old Meter\"").is_err());
        assert!(serde_json::from_str::<RuleId>("\"NAV 13\"").is_err());
    }
}
