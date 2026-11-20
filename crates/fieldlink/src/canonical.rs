//! Canonical JSON: object keys sorted by their bytes, no whitespace, strings escaped as
//! `serde_json` escapes them.
//!
//! For property names in ASCII and integers below 2^53 the bytes equal RFC 8785 (JCS),
//! so a manifest or a statement written here verifies with any JCS implementation.

use std::fmt::Write as _;

use serde_json::Value;

/// Deeper than any JSON parser reads; what lies below is written as `null`.
const MAX_DEPTH: usize = 128;

/// The canonical text of `value`.
pub fn write(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, MAX_DEPTH, &mut out);
    out
}

fn write_value(value: &Value, depth: usize, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => {
            let _ = write!(out, "{number}");
        }
        Value::String(text) => string(text, out),
        Value::Array(_) | Value::Object(_) if depth == 0 => out.push_str("null"),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, depth - 1, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            // The map's own order depends on how serde_json was built.
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (index, (key, item)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                string(key, out);
                out.push(':');
                write_value(item, depth - 1, out);
            }
            out.push('}');
        }
    }
}

fn string(text: &str, out: &mut String) {
    // Serialising a string cannot fail.
    out.push_str(&serde_json::to_string(text).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(text: &str) -> String {
        write(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn the_rfc_8785_example_restricted_to_ascii_keys_and_integers_gives_its_bytes() {
        // RFC 8785 § 3.2.2 without its non-integer numbers.
        let input = "{\n  \"string\": \"\\u20ac$\\u000F\\u000aA'\\u0042\\u0022\\u005c\\\\\\\"\\/\",\n  \
                     \"literals\": [null, true, false]\n}";
        assert_eq!(
            canonical(input),
            "{\"literals\":[null,true,false],\"string\":\"\u{20ac}$\\u000f\\nA'B\\\"\\\\\\\\\\\"/\"}"
        );
        // Integers as ECMAScript writes them, up to 2^53 - 1.
        assert_eq!(
            canonical("[0, -1, 9007199254740991, 1000000]"),
            "[0,-1,9007199254740991,1000000]"
        );
    }

    #[test]
    fn key_order_and_whitespace_never_survive() {
        let a = canonical("{ \"b\" : 1 , \"a\" : { \"d\" : [ 1 , 2 ] , \"c\" : null } }");
        let b = canonical("{\"a\":{\"c\":null,\"d\":[1,2]},\"b\":1}");
        assert_eq!(a, b);
        assert_eq!(a, "{\"a\":{\"c\":null,\"d\":[1,2]},\"b\":1}");
        // Upper case sorts before lower case, as the bytes do.
        assert_eq!(
            canonical("{\"b\":1,\"B\":2,\"a\":3}"),
            "{\"B\":2,\"a\":3,\"b\":1}"
        );
    }

    #[test]
    fn control_characters_escape_as_jcs_does() {
        assert_eq!(
            canonical("\"\\u0000\\b\\t\\n\\f\\r\\u001f\\u007f\""),
            "\"\\u0000\\b\\t\\n\\f\\r\\u001f\u{7f}\""
        );
        // Only `"` and `\` among the printable characters are escaped; `/` is not.
        assert_eq!(canonical("\"<a href='/x'>\""), "\"<a href='/x'>\"");
    }

    #[test]
    fn nesting_beyond_the_depth_is_written_as_null() {
        let mut value = Value::Null;
        for _ in 0..200 {
            value = Value::Array(vec![value]);
        }
        let text = write(&value);
        assert!(text.contains("null"));
        assert_eq!(text.matches('[').count(), MAX_DEPTH);
    }
}
