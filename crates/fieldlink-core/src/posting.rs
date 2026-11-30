//! Field comparisons for a receiver's locally observed result.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Timestamp, parse_reading};

pub mod reconcile;

/// How a source value must match the receiver's field.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Comparison {
    /// Non-empty strings with identical contents.
    Exact,
    /// Date-times denoting the same second and fractional second.
    Instant,
    /// Equal sets of register codes, each with the same unit and decimal reading.
    Registers,
}

/// A required field in one version of a receiver mapping.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MappingField {
    /// JSON Pointer selecting a field in the stored result.
    pub source: String,
    /// Member name in the receiver's observed fields.
    pub target: String,
    /// Comparison the mapping author chose for the field.
    pub compare: Comparison,
}

/// Whether the mapping contains 1–100 valid field pointers with distinct target names.
pub fn valid_mapping(fields: &[MappingField]) -> bool {
    let mut targets = BTreeSet::new();
    (1..=100).contains(&fields.len())
        && fields.iter().all(|field| {
            field.source.starts_with('/')
                && field
                    .source
                    .split('~')
                    .skip(1)
                    .all(|s| s.starts_with(['0', '1']))
                && !field.target.trim().is_empty()
                && targets.insert(&field.target)
        })
}

/// Indices of unmet required fields in declaration order, for a validated mapping.
pub fn check_fields(fields: &[MappingField], result: &Value, observed: &Value) -> Vec<usize> {
    fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            let matched = result
                .pointer(&field.source)
                .zip(observed.get(&field.target))
                .is_some_and(|(source, target)| match field.compare {
                    Comparison::Exact => source
                        .as_str()
                        .zip(target.as_str())
                        .is_some_and(|(left, right)| !left.trim().is_empty() && left == right),
                    Comparison::Instant => instant(source)
                        .zip(instant(target))
                        .is_some_and(|(left, right)| left == right),
                    Comparison::Registers => registers_match(source, target),
                });
            (!matched).then_some(index)
        })
        .collect()
}

// Keep all fractional digits: two receiver records can differ below nanosecond precision.
fn instant(value: &Value) -> Option<(i64, &str)> {
    let (datetime, suffix) = value.as_str()?.split_at_checked(19)?;
    let (fraction, offset) = if let Some(rest) = suffix.strip_prefix('.') {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest.split_at(digits)
    } else {
        ("", suffix)
    };
    if !matches!(offset.len(), 1 | 6) {
        return None;
    }
    let time = Timestamp::parse(&format!("{datetime}{offset}").to_ascii_uppercase())?;
    Some((time.epoch_seconds(), fraction.trim_end_matches('0')))
}

fn registers_match(source: &Value, target: &Value) -> bool {
    let (Some(readings), Some(keyed)) = (source.as_array(), target.as_object()) else {
        return false;
    };
    if readings.is_empty() || readings.len() != keyed.len() {
        return false;
    }
    let mut codes = BTreeSet::new();
    readings.iter().all(|reading| {
        let Some(code) = reading["register"].as_str() else {
            return false;
        };
        let Some(observation) = keyed.get(code) else {
            return false;
        };
        let Some(unit) = reading["unit"].as_str() else {
            return false;
        };
        !code.trim().is_empty()
            && codes.insert(code)
            && !unit.trim().is_empty()
            && observation["unit"].as_str() == Some(unit)
            && reading["value"]
                .as_str()
                .and_then(parse_reading)
                .zip(observation["value"].as_str().and_then(parse_reading))
                .is_some_and(|(left, right)| left == right)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(source: &str, target: &str, compare: Comparison) -> MappingField {
        MappingField {
            source: source.to_owned(),
            target: target.to_owned(),
            compare,
        }
    }

    #[test]
    fn escaped_member_names_and_opaque_strings_are_exact() {
        let fields = [
            field("/a~1b/~0", "reference", Comparison::Exact),
            field("/pages/0", "ticket", Comparison::Exact),
        ];
        let result = json!({"a/b":{"~":"000217"}, "pages":["K-2"]});
        assert!(valid_mapping(&fields));
        assert!(
            check_fields(
                &fields,
                &result,
                &json!({"reference":"000217", "ticket":"K-2"})
            )
            .is_empty()
        );
        for wrong in [json!("217"), json!(217), Value::Null] {
            assert_eq!(
                check_fields(&fields, &result, &json!({"reference":wrong})),
                [0, 1]
            );
        }
        assert_eq!(check_fields(&fields, &Value::Null, &Value::Null), [0, 1]);
        assert_eq!(
            check_fields(&fields, &json!({"pages":[""]}), &json!({"ticket":""})),
            [0, 1]
        );
    }

    #[test]
    fn refused_mappings_cover_unknown_operations_invalid_pointers_duplicate_targets_and_limits() {
        assert!(
            serde_json::from_value::<MappingField>(
                json!({"source":"/x","target":"x","compare":"script"})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<MappingField>(
                json!({"source":"/x","target":"x","compare":"exact","script":"x"})
            )
            .is_err()
        );
        for pointer in ["", "#/x", "x", "/~", "/x~2y"] {
            assert!(!valid_mapping(&[field(pointer, "x", Comparison::Exact)]));
        }
        let valid = field("/a", "x", Comparison::Exact);
        assert!(!valid_mapping(&[valid.clone(), valid]));
        assert!(!valid_mapping(&[]));
        let fields: Vec<_> = (0..101)
            .map(|i| field("/a", &i.to_string(), Comparison::Exact))
            .collect();
        assert!(valid_mapping(&fields[..100]));
        assert!(!valid_mapping(&fields));
    }

    #[test]
    fn instants_compare_offsets_and_fractions_without_rounding_across_midnight() {
        let original = json!("2027-01-01T00:25:00.10000000019+01:00");
        assert_eq!(
            instant(&original),
            instant(&json!("2026-12-31t23:25:00.100000000190z"))
        );
        assert_ne!(
            instant(&original),
            instant(&json!("2026-12-31T23:25:00.10000000018Z"))
        );
        for invalid in [
            "2027-01-01",
            "2027-01-01T26:25:00Z",
            "2027-01-01T00:25:00.Z",
            "2027-01-01T00:25:00.1",
            "2027-01-01T00:25:00+12:62",
        ] {
            assert!(instant(&json!(invalid)).is_none());
        }
    }

    #[test]
    fn registers_match_by_code_with_exact_units_and_decimal_values() {
        let result = json!([
            {"register":"02","unit":"kWh","value":"999999999999.999"},
            {"register":"01","unit":"kWh","value":"124.300"}
        ]);
        let observed = json!({"01":{"unit":"kWh","value":"124.3"}, "02":{"unit":"kWh","value":"999999999999.999"}});
        assert!(registers_match(&result, &observed));
        for wrong in [
            json!("124.301"),
            json!("124,3"),
            json!("124.3001"),
            json!(124),
            Value::Null,
        ] {
            let mut changed = observed.clone();
            changed["01"]["value"] = wrong;
            assert!(!registers_match(&result, &changed));
        }
        let mut swapped = observed.clone();
        swapped["01"]["unit"] = json!("Wh");
        assert!(!registers_match(&result, &swapped));
        assert!(!registers_match(&json!([result[0], result[0]]), &observed));
        assert!(!registers_match(&json!([result[0]]), &observed));
        assert!(!registers_match(&json!([]), &json!({})));
    }
}
