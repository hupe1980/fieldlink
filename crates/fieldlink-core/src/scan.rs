//! What a scanned code says about a device: the serial inside a meter's label.

/// The first line of a meter label's frame.
const FRAME_OPEN: &str = "{V1";
/// The last line of a meter label's frame.
const FRAME_CLOSE: &str = "}";
/// The prefix of the field that holds the identification number.
const SERIAL_FIELD: &str = "AA";

/// The serial a scan is compared by: the `AA` field of a meter label's frame
/// (`{V1`, one field per line, `}`), else the text without surrounding blanks.
///
/// Nothing else is recognised: a frame without a non-empty `AA` field and a lone
/// `AA…` text are returned as they were read.
pub fn serial_of(scan: &str) -> &str {
    let text = scan.trim();
    let mut lines = text.split('\n').map(|line| line.trim_end_matches('\r'));
    if lines.next() != Some(FRAME_OPEN) || lines.next_back() != Some(FRAME_CLOSE) {
        return text;
    }
    lines
        .find_map(|line| line.strip_prefix(SERIAL_FIELD))
        .map(str::trim)
        .filter(|serial| !serial.is_empty())
        .unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_frame_gives_its_identification_number() {
        assert_eq!(serial_of("{V1\r\nAA1ESY1160123456\r\n}"), "1ESY1160123456");
        assert_eq!(
            serial_of("  {V1\r\nAA1EMH0002882156\r\nAB2024\r\nAC0815\r\n}\r\n"),
            "1EMH0002882156"
        );
        // A reader that turns the line ends into plain line feeds reads the same label.
        assert_eq!(serial_of("{V1\nAA1ESY1160123456\n}"), "1ESY1160123456");
        // The field is found wherever it stands.
        assert_eq!(serial_of("{V1\r\nAB2024\r\nAA 7 \r\n}"), "7");
    }

    #[test]
    fn a_frame_without_the_field_is_text() {
        for text in [
            "{V1\r\nAB2024\r\n}",
            "{V1\r\nAA\r\n}",
            "{V1\r\nAA  \r\n}",
            "{V1\r\n}",
            "{V1}",
            "{V2\r\nAA1ESY1160123456\r\n}",
            "{V1\r\nAA1ESY1160123456",
            "{V1 \r\nAA1ESY1160123456\r\n}",
            "x{V1\r\nAA1ESY1160123456\r\n}",
        ] {
            assert_eq!(serial_of(text), text, "{text:?}");
        }
    }

    #[test]
    fn anything_else_is_the_text_without_surrounding_blanks() {
        assert_eq!(serial_of("1ESY1160123456"), "1ESY1160123456");
        assert_eq!(serial_of("  1ESY1160123456\r\n"), "1ESY1160123456");
        assert_eq!(serial_of("AA1ESY1160123456"), "AA1ESY1160123456");
        assert_eq!(serial_of(""), "");
        assert_eq!(serial_of(" \t\r\n"), "");
        assert_eq!(serial_of("a b"), "a b");
    }

    #[test]
    fn the_longest_scan_is_read_whole() {
        let padding = "AB".repeat(2_000);
        let label = format!("{{V1\r\n{padding}\r\nAA1ESY1160123456\r\n}}");
        assert!(label.len() <= crate::limits::MAX_SCAN_BYTES);
        assert_eq!(serial_of(&label), "1ESY1160123456");
        let text = "9".repeat(crate::limits::MAX_SCAN_BYTES);
        assert_eq!(serial_of(&text), text);
    }
}
