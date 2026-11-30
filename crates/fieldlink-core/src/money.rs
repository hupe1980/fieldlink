//! Money in whole cents: exact, checked, and rounded by one rule.

use std::fmt;

use serde::de::{self, Deserializer};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use crate::framework::Price;

/// An amount in euro cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Cents(i64);

impl Cents {
    /// The largest amount a line or a statement may reach: 99.999.999.999,99 €.
    pub const MAX: Self = Self(9_999_999_999_999);

    /// Nothing.
    pub const ZERO: Self = Self(0);

    /// The amount of `cents`, if it lies within ±[`MAX`](Self::MAX).
    pub const fn new(cents: i64) -> Option<Self> {
        if cents > Self::MAX.0 || cents < -Self::MAX.0 {
            None
        } else {
            Some(Self(cents))
        }
    }

    /// A price exactly: it has two fraction digits and at most nine before them.
    pub fn from_price(price: Price) -> Self {
        let mut amount = price.amount();
        amount.rescale(2);
        // At most 11 digits: the parser of a price allows no more.
        Self(i64::try_from(amount.mantissa()).unwrap_or(Self::MAX.0))
    }

    /// The number of cents.
    pub const fn get(self) -> i64 {
        self.0
    }

    /// The sum, if it stays within the bound.
    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).and_then(Self::new)
    }

    /// The amount `quantity` times, if it stays within the bound.
    pub fn checked_mul(self, quantity: u32) -> Option<Self> {
        self.0.checked_mul(i64::from(quantity)).and_then(Self::new)
    }

    /// `1.234,56 €`, as German text writes money.
    pub fn german(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let euros = (abs / 100).to_string();
        let mut grouped = String::new();
        for (index, digit) in euros.chars().enumerate() {
            if index > 0 && (euros.len() - index).is_multiple_of(3) {
                grouped.push('.');
            }
            grouped.push(digit);
        }
        format!("{sign}{grouped},{:02} €", abs % 100)
    }

    /// `1234,56`, as a German spreadsheet reads an amount.
    pub fn decimal_comma(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        format!("{sign}{},{:02}", abs / 100, abs % 100)
    }
}

/// `1.234,56 €`.
impl fmt::Display for Cents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.german())
    }
}

/// `{ "cents": 123456, "text": "1.234,56 €" }`.
impl Serialize for Cents {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Money", 2)?;
        s.serialize_field("cents", &self.0)?;
        s.serialize_field("text", &self.german())?;
        s.end()
    }
}

/// Reads `{ "cents": n, … }`; the text is derived, so it is not read.
impl<'de> Deserialize<'de> for Cents {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            cents: i64,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.cents).ok_or_else(|| de::Error::custom("amount out of range"))
    }
}

/// `numerator / denominator` rounded half away from zero: the one rounding rule, used
/// once per line. A zero denominator gives zero.
pub fn round_half_up(numerator: i128, denominator: i128) -> i128 {
    if denominator == 0 {
        return 0;
    }
    let (n, d) = if denominator < 0 {
        (-numerator, -denominator)
    } else {
        (numerator, denominator)
    };
    let half = d / 2 + d % 2;
    if n >= 0 {
        (n + d - half) / d
    } else {
        -((-n + d - half) / d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_read_as_german_money() {
        assert_eq!(Cents(123_456).german(), "1.234,56 €");
        assert_eq!(Cents(3850).german(), "38,50 €");
        assert_eq!(Cents(5).german(), "0,05 €");
        assert_eq!(Cents(0).german(), "0,00 €");
        assert_eq!(Cents(-1200).german(), "-12,00 €");
        assert_eq!(Cents::MAX.german(), "99.999.999.999,99 €");
        assert_eq!(Cents(123_456).decimal_comma(), "1234,56");
        assert_eq!(Cents(3850).decimal_comma(), "38,50");
    }

    #[test]
    fn a_price_converts_exactly() {
        for (text, cents) in [
            ("38.50", 3850),
            ("12", 1200),
            ("0.5", 50),
            ("123456789.99", 12_345_678_999),
        ] {
            assert_eq!(
                Cents::from_price(Price::parse(text).unwrap()).get(),
                cents,
                "{text}"
            );
        }
    }

    #[test]
    fn rounding_is_half_up_and_away_from_zero() {
        assert_eq!(round_half_up(5, 10), 1);
        assert_eq!(round_half_up(4, 10), 0);
        assert_eq!(round_half_up(15, 10), 2);
        assert_eq!(round_half_up(149, 100), 1);
        assert_eq!(round_half_up(150, 100), 2);
        assert_eq!(round_half_up(-15, 10), -2);
        assert_eq!(round_half_up(-14, 10), -1);
        assert_eq!(round_half_up(7, -2), -4);
        assert_eq!(round_half_up(3850, 1), 3850);
        assert_eq!(round_half_up(1, 3), 0);
        assert_eq!(round_half_up(2, 3), 1);
        assert_eq!(round_half_up(1, 0), 0);
    }

    #[test]
    fn overflow_is_refused() {
        assert_eq!(Cents::new(Cents::MAX.get() + 1), None);
        assert_eq!(Cents::MAX.checked_add(Cents(1)), None);
        assert_eq!(Cents(1).checked_add(Cents(2)), Some(Cents(3)));
        assert_eq!(Cents::MAX.checked_mul(2), None);
        assert_eq!(Cents(i64::MAX / 2).checked_mul(3), None);
        assert_eq!(Cents(3850).checked_mul(3), Some(Cents(11_550)));
    }

    #[test]
    fn money_travels_as_cents_and_text() {
        let json = serde_json::to_string(&Cents(12_750)).unwrap();
        assert_eq!(json, "{\"cents\":12750,\"text\":\"127,50 €\"}");
        let back: Cents = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Cents(12_750));
        assert!(serde_json::from_str::<Cents>("{\"cents\":99999999999999999}").is_err());
    }
}
