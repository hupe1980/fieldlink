//! Text that may travel: what a CloudEvents String allows, so a client's reference
//! can be an event's `subject`.

/// Whether `text` has no control character and no Unicode noncharacter
/// (U+FDD0–U+FDEF, U+xFFFE, U+xFFFF), which a CloudEvents String must not hold.
pub fn is_plain(text: &str) -> bool {
    !text.chars().any(|c| {
        let code = u32::from(c);
        c.is_control() || (0xFDD0..=0xFDEF).contains(&code) || code & 0xFFFE == 0xFFFE
    })
}

#[cfg(test)]
mod tests {
    use super::is_plain;

    #[test]
    fn controls_and_noncharacters_are_not_plain() {
        assert!(is_plain("PM-4711 Zähler ✓"));
        for bad in [
            "PM\u{7}",
            "PM\n1",
            "PM-\u{FDD0}",
            "PM-\u{FFFE}",
            "PM-\u{10FFFF}",
        ] {
            assert!(!is_plain(bad), "{bad:?}");
        }
        assert!(is_plain("\u{FDCF}\u{FDF0}\u{FFFD}"));
    }
}
