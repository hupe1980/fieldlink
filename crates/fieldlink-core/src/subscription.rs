//! The vocabulary of deliveries to a subscriber: why an address is refused, why an
//! attempt failed and why a subscription stands still.

use serde::{Serialize, Serializer};

use crate::explain;

/// Implements `Serialize` as the wire value.
macro_rules! wire {
    ($type:ty) => {
        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }
    };
}

/// Why an address cannot be a subscription's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AddressFault {
    /// The scheme is not `https`.
    NotHttps,
    /// The address carries a user name or a password.
    Credentials,
    /// The address names no host.
    NoHost,
    /// The host is, or resolves to, an address that is not public.
    NotPublic,
    /// The address is longer than [`MAX_URL_CHARS`](crate::limits::MAX_URL_CHARS).
    TooLong,
}

impl AddressFault {
    /// Every fault.
    pub const ALL: [Self; 5] = [
        Self::NotHttps,
        Self::Credentials,
        Self::NoHost,
        Self::NotPublic,
        Self::TooLong,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotHttps => "not-https",
            Self::Credentials => "credentials",
            Self::NoHost => "no-host",
            Self::NotPublic => "not-public",
            Self::TooLong => "too-long",
        }
    }

    /// The German sentence.
    pub fn sentence(self) -> String {
        explain::address_fault(self)
    }
}

wire!(AddressFault);

/// Why a delivery attempt failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeliveryError {
    /// No answer in time.
    Timeout,
    /// No connection.
    Connect,
    /// The receiver's certificate does not verify.
    Tls,
    /// The address no longer passes the guard.
    AddressRefused,
    /// The receiver answered with a redirect, which is not followed.
    Redirect,
    /// The receiver answered with a status that is not a success.
    Status,
    /// The receiver says the address is gone.
    Gone,
}

impl DeliveryError {
    /// Every error.
    pub const ALL: [Self; 7] = [
        Self::Timeout,
        Self::Connect,
        Self::Tls,
        Self::AddressRefused,
        Self::Redirect,
        Self::Status,
        Self::Gone,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Connect => "connect",
            Self::Tls => "tls",
            Self::AddressRefused => "address-refused",
            Self::Redirect => "redirect",
            Self::Status => "status",
            Self::Gone => "gone",
        }
    }

    /// The error of this code.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|error| error.as_str() == text)
    }

    /// The German label; `status` is the receiver's answer, where there was one.
    pub fn label(self, status: Option<u16>) -> String {
        explain::delivery_error(self, status)
    }
}

wire!(DeliveryError);

/// Why a subscription is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PauseReason {
    /// A coordinator paused it.
    Manual,
    /// The receiver said its address is gone.
    Gone,
    /// A delivery failed on every attempt.
    Exhausted,
}

impl PauseReason {
    /// Every reason.
    pub const ALL: [Self; 3] = [Self::Manual, Self::Gone, Self::Exhausted];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Gone => "gone",
            Self::Exhausted => "exhausted",
        }
    }

    /// The reason of this code.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == text)
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::pause_reason(self)
    }
}

wire!(PauseReason);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_the_stated_ones_and_read_back() {
        let faults: Vec<&str> = AddressFault::ALL.map(AddressFault::as_str).to_vec();
        assert_eq!(
            faults,
            [
                "not-https",
                "credentials",
                "no-host",
                "not-public",
                "too-long"
            ]
        );
        let errors: Vec<&str> = DeliveryError::ALL.map(DeliveryError::as_str).to_vec();
        assert_eq!(
            errors,
            [
                "timeout",
                "connect",
                "tls",
                "address-refused",
                "redirect",
                "status",
                "gone"
            ]
        );
        for error in DeliveryError::ALL {
            assert_eq!(DeliveryError::parse(error.as_str()), Some(error));
        }
        for reason in PauseReason::ALL {
            assert_eq!(PauseReason::parse(reason.as_str()), Some(reason));
        }
        assert_eq!(
            serde_json::to_string(&(PauseReason::Exhausted, DeliveryError::Tls)).unwrap(),
            r#"["exhausted","tls"]"#
        );
    }

    #[test]
    fn labels_are_the_screens_words() {
        assert_eq!(DeliveryError::Timeout.label(None), "Zeitüberschreitung");
        assert_eq!(DeliveryError::Connect.label(None), "Keine Verbindung");
        assert_eq!(DeliveryError::Tls.label(None), "Zertifikat ungültig");
        assert_eq!(
            DeliveryError::AddressRefused.label(None),
            "Adresse nicht erlaubt"
        );
        assert_eq!(DeliveryError::Redirect.label(Some(302)), "Weiterleitung");
        assert_eq!(DeliveryError::Status.label(Some(500)), "Antwort 500");
        assert_eq!(DeliveryError::Status.label(None), "Antwort ohne Erfolg");
        assert_eq!(
            DeliveryError::Gone.label(Some(410)),
            "Adresse gibt es nicht mehr"
        );
        assert_eq!(
            AddressFault::NotHttps.sentence(),
            "Die Adresse muss mit https beginnen."
        );
        assert_eq!(
            AddressFault::Credentials.sentence(),
            "Die Adresse darf keine Zugangsdaten enthalten."
        );
        assert_eq!(
            AddressFault::NotPublic.sentence(),
            "Diese Adresse ist nicht öffentlich erreichbar. Interne Adressen trägt der Betrieb \
             in der Konfiguration ein."
        );
    }
}
