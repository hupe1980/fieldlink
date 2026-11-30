//! What a job brings and what a visit recorded.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::catalog::{CaptureKind, Check, JobType};
use crate::explain::{Input, Refusal};
use crate::ids::Id;
use crate::limits::{
    Limit, MAX_EVIDENCE, MAX_READING_FRACTION_DIGITS, MAX_READING_INTEGER_DIGITS,
    MAX_REGISTER_CHARS, MAX_REGISTERS, MAX_SCAN_BYTES, MAX_TEXT_CHARS, exceeds_chars,
};
use crate::nachweis::from_json;

/// The device a job is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    /// The serial a scan is compared with.
    pub serial: String,
}

/// What a register counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Unit {
    /// Kilowatt hours.
    #[serde(rename = "kWh")]
    KWh,
    /// Cubic metres.
    #[serde(rename = "m3")]
    M3,
}

impl Unit {
    /// Every unit.
    pub const ALL: [Self; 2] = [Self::KWh, Self::M3];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KWh => "kWh",
            Self::M3 => "m3",
        }
    }

    /// The unit of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.as_str() == text)
    }
}

/// One register of a device: what it is called and what it counts in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    /// The register's code, such as the OBIS code `1.8.1`.
    pub code: String,
    /// The unit of its readings.
    pub unit: Unit,
}

impl Register {
    /// Whether `code` is a register's code: 1 to 20 digits and `. : * -`.
    pub fn is_code(code: &str) -> bool {
        (1..=MAX_REGISTER_CHARS).contains(&code.len())
            && code
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b':' | b'*' | b'-'))
    }
}

/// What a single job brings: the expected device, its registers and the visit's facts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobFacts {
    /// The device the job is about.
    #[serde(default)]
    pub device: Option<Device>,
    /// The registers a reading is taken for, in the order they are asked.
    #[serde(default)]
    pub registers: Vec<Register>,
    /// Facts of the visit, such as `nobody-present`.
    #[serde(default)]
    pub facts: Vec<Id>,
}

/// The captures of one visit by capture id.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// What was recorded for each capture.
    #[serde(default)]
    pub captures: BTreeMap<Id, Captured>,
}

/// One recorded capture.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Captured {
    /// The scanned text.
    Scan(String),
    /// The reading of each register, as the digits that were entered.
    Reading(BTreeMap<String, String>),
    /// A photo with the findings the capturing app reported.
    Photo {
        /// The photo's digest; its content is never looked at.
        digest: String,
        /// The outcome of each check that ran.
        #[serde(default)]
        findings: BTreeMap<Check, bool>,
        /// Why the photo was kept although a check failed.
        #[serde(default)]
        kept: Option<String>,
    },
    /// A signature.
    Signature {
        /// The signature's digest.
        digest: String,
    },
    /// A bounded text reference, preserved as entered.
    Text(String),
    /// A bounded device envelope, encoded as standard padded base64.
    Opaque(String),
    /// The chosen option.
    Choice(String),
}

/// Parses a reading: digits with at most one dot, at most 12 digits before and 3
/// after it. No sign, exponent or separator; a reading is never a float.
pub fn parse_reading(text: &str) -> Option<Decimal> {
    let (integer, fraction) = match text.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (text, None),
    };
    let digits = |part: &str, max: usize| {
        !part.is_empty() && part.len() <= max && part.bytes().all(|b| b.is_ascii_digit())
    };
    let well_formed = digits(integer, MAX_READING_INTEGER_DIGITS)
        && fraction.is_none_or(|f| digits(f, MAX_READING_FRACTION_DIGITS));
    if well_formed {
        Decimal::from_str(text).ok()
    } else {
        None
    }
}

fn too_long(text: &str) -> bool {
    exceeds_chars(text, MAX_TEXT_CHARS)
}

impl JobFacts {
    /// Reads job facts from JSON.
    pub fn from_json(text: &str) -> Result<Self, Refusal> {
        from_json(text, Input::Facts)
    }

    /// Checks the facts against the limits and the job type: register codes are
    /// well-formed, each once, and the job brings what the job type's captures need.
    pub fn validate(&self, job: &JobType) -> Result<(), Refusal> {
        if self.registers.len() > MAX_REGISTERS {
            return Err(Refusal::limit(Limit::Registers));
        }
        let codes = || self.registers.iter().map(|register| register.code.as_str());
        let unique: BTreeSet<&str> = codes().collect();
        if unique.len() != self.registers.len() || !codes().all(Register::is_code) {
            return Err(Refusal::invalid_registers());
        }
        if self.device.as_ref().is_some_and(|d| too_long(&d.serial)) {
            return Err(Refusal::limit(Limit::Text));
        }
        for capture in job.steps.iter().flat_map(|step| &step.captures) {
            match capture.kind {
                CaptureKind::Reading { .. } if self.registers.is_empty() => {
                    return Err(Refusal::no_registers());
                }
                CaptureKind::Scan { expect: Some(_) } if self.device.is_none() => {
                    return Err(Refusal::no_device());
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Evidence {
    /// Reads evidence from JSON.
    pub fn from_json(text: &str) -> Result<Self, Refusal> {
        from_json(text, Input::Evidence)
    }

    /// Checks the evidence against the limits.
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.captures.len() > MAX_EVIDENCE {
            return Err(Refusal::limit(Limit::Evidence));
        }
        let within = self.captures.values().all(|captured| match captured {
            Captured::Text(value) => value.len() <= 80,
            Captured::Opaque(value) => value.len() <= MAX_SCAN_BYTES.div_ceil(3) * 4,
            Captured::Scan(text) => text.len() <= MAX_SCAN_BYTES,
            Captured::Reading(readings) => readings
                .iter()
                .all(|(register, value)| !too_long(register) && !too_long(value)),
            Captured::Photo { digest, kept, .. } => {
                !too_long(digest) && !kept.as_deref().is_some_and(too_long)
            }
            Captured::Signature { digest } => !too_long(digest),
            Captured::Choice(chosen) => !too_long(chosen),
        });
        if within {
            Ok(())
        } else {
            Err(Refusal::limit(Limit::Text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_plain_decimals() {
        for ok in ["0", "45210.5", "1200", "999999999999.999"] {
            assert_eq!(
                parse_reading(ok).map(|d| d.to_string()).as_deref(),
                Some(ok)
            );
        }
        assert!(parse_reading("000.000").is_some());
        for bad in [
            "",
            ".",
            ".5",
            "5.",
            "+5",
            "-5",
            "1e3",
            "1.000,5",
            "1,5",
            "1 200",
            "45.21o",
            "1.2.3",
            "1234567890123",
            "1.2345",
            "１２",
        ] {
            assert!(parse_reading(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn registers_look_like_obis_codes() {
        for ok in ["1.8.1", "1-0:1.8.2*255", "2.8.0"] {
            assert!(Register::is_code(ok), "{ok}");
        }
        for bad in ["", "1.8.1 ", "A", "1.8.1/2", &"1".repeat(21)] {
            assert!(!Register::is_code(bad), "{bad}");
        }
    }

    #[test]
    fn a_register_states_its_unit_on_the_wire() {
        let facts = JobFacts::from_json(r#"{ "registers": [{ "code": "1.8.1", "unit": "kWh" }] }"#)
            .unwrap();
        assert_eq!(facts.registers[0].unit, Unit::KWh);
        assert_eq!(
            serde_json::to_string(&facts.registers).unwrap(),
            r#"[{"code":"1.8.1","unit":"kWh"}]"#
        );
        for bad in [
            r#"{ "registers": ["1.8.1"] }"#,
            r#"{ "registers": [{ "code": "1.8.1" }] }"#,
            r#"{ "registers": [{ "code": "1.8.1", "unit": "MWh" }] }"#,
            r#"{ "registers": [{ "code": "1.8.1", "unit": "kWh", "tariff": 1 }] }"#,
        ] {
            assert_eq!(
                JobFacts::from_json(bad).unwrap_err().code.as_str(),
                "invalid-input"
            );
        }
        assert_eq!(Unit::parse("m3"), Some(Unit::M3));
        assert_eq!(Unit::parse("kwh"), None);
    }
}
