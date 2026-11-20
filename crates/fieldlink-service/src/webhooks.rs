//! Signed deliveries as the Standard Webhooks specification describes them: the
//! secret, the signature over id, timestamp and body, and its verification.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use time::{Duration, OffsetDateTime};

/// What a secret begins with.
pub const SECRET_PREFIX: &str = "whsec_";
/// What a signature of the symmetric scheme begins with.
const SCHEME: &str = "v1,";
/// The bytes of a secret.
const SECRET_BYTES: usize = 32;

/// The operating system gave no random bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRandom;

/// Why a delivery is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// The timestamp is no number of seconds.
    Timestamp,
    /// The timestamp is further from the receiver's clock than it tolerates.
    TooOld,
    /// No signature of the header is one of a known secret.
    Signature,
}

/// A new secret: `whsec_` and the base64 of 32 bytes from the operating system.
pub fn new_secret() -> Result<String, NoRandom> {
    let mut bytes = [0_u8; SECRET_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| NoRandom)?;
    Ok(format!("{SECRET_PREFIX}{}", STANDARD.encode(bytes)))
}

fn mac(secret: &str, id: &str, timestamp: i64, body: &[u8]) -> Option<Hmac<Sha256>> {
    let key = STANDARD.decode(secret.strip_prefix(SECRET_PREFIX)?).ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).ok()?;
    mac.update(id.as_bytes());
    mac.update(b".");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    Some(mac)
}

/// `v1,` and the base64 of HMAC-SHA256 over `{id}.{timestamp}.{body}`, keyed with
/// the bytes behind `whsec_`. `None` for a secret that is none.
pub fn sign(secret: &str, id: &str, timestamp: i64, body: &[u8]) -> Option<String> {
    let signature = mac(secret, id, timestamp, body)?.finalize().into_bytes();
    Some(format!("{SCHEME}{}", STANDARD.encode(signature)))
}

/// The value of `webhook-signature`: one signature per secret, separated by one
/// blank, in the order given.
pub fn header(secrets: &[&str], id: &str, timestamp: i64, body: &[u8]) -> Option<String> {
    let signatures: Option<Vec<String>> = secrets
        .iter()
        .map(|secret| sign(secret, id, timestamp, body))
        .collect();
    Some(signatures?.join(" ")).filter(|header| !header.is_empty())
}

/// Accepts a delivery if its timestamp is within `tolerance` of `now` and one `v1`
/// signature of the header is that of one of `secrets`. Signatures are compared in
/// constant time.
pub fn verify(
    secrets: &[&str],
    id: &str,
    timestamp: &str,
    body: &[u8],
    header: &str,
    now: OffsetDateTime,
    tolerance: Duration,
) -> Result<(), VerifyError> {
    // Digits only: a sign or a blank would sign another text than the one compared.
    let plain = !timestamp.is_empty() && timestamp.bytes().all(|b| b.is_ascii_digit());
    let seconds: i64 = timestamp
        .parse()
        .ok()
        .filter(|_| plain)
        .ok_or(VerifyError::Timestamp)?;
    let sent = OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| VerifyError::Timestamp)?;
    if (now - sent).abs() > tolerance {
        return Err(VerifyError::TooOld);
    }
    let given: Vec<Vec<u8>> = header
        .split(' ')
        .filter_map(|entry| entry.strip_prefix(SCHEME))
        .filter_map(|signature| STANDARD.decode(signature).ok())
        .collect();
    let mut accepted = false;
    for secret in secrets {
        for signature in &given {
            if let Some(mac) = mac(secret, id, seconds, body) {
                accepted |= mac.verify_slice(signature).is_ok();
            }
        }
    }
    if accepted {
        Ok(())
    } else {
        Err(VerifyError::Signature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The example the specification's libraries are tested with.
    const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
    const ID: &str = "msg_p5jXN8AQM9LWM0D4loKWxJek";
    const TIMESTAMP: i64 = 1_614_265_330;
    const BODY: &[u8] = br#"{"test": 2432232314}"#;
    const SIGNATURE: &str = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";

    fn at(offset: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(TIMESTAMP + offset).unwrap()
    }

    const FIVE_MINUTES: Duration = Duration::minutes(5);

    #[test]
    fn the_published_example_signs_as_published() {
        assert_eq!(
            sign(SECRET, ID, TIMESTAMP, BODY).as_deref(),
            Some(SIGNATURE)
        );
        let stamp = TIMESTAMP.to_string();
        assert_eq!(
            verify(&[SECRET], ID, &stamp, BODY, SIGNATURE, at(0), FIVE_MINUTES),
            Ok(())
        );
    }

    #[test]
    fn a_changed_body_timestamp_id_or_secret_is_refused() {
        let stamp = TIMESTAMP.to_string();
        let check = |secret: &str, id: &str, stamp: &str, body: &[u8], header: &str| {
            verify(&[secret], id, stamp, body, header, at(0), FIVE_MINUTES)
        };
        assert_eq!(check(SECRET, ID, &stamp, BODY, SIGNATURE), Ok(()));
        let refused = Err(VerifyError::Signature);
        assert_eq!(
            check(SECRET, ID, &stamp, br#"{"test": 2432232315}"#, SIGNATURE),
            refused
        );
        let later = (TIMESTAMP + 1).to_string();
        assert_eq!(check(SECRET, ID, &later, BODY, SIGNATURE), refused);
        assert_eq!(check(SECRET, "msg_other", &stamp, BODY, SIGNATURE), refused);
        let other = new_secret().unwrap();
        assert_eq!(check(&other, ID, &stamp, BODY, SIGNATURE), refused);
        let changed = SIGNATURE.replacen('g', "h", 1);
        assert_eq!(check(SECRET, ID, &stamp, BODY, &changed), refused);
        for header in [
            "",
            "v1,",
            "v2,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=",
            "v1,%%%",
        ] {
            assert_eq!(check(SECRET, ID, &stamp, BODY, header), refused, "{header}");
        }
        for stamp in ["", "soon", "+1614265330", " 1614265330", "1614265330.0"] {
            let refused = Err(VerifyError::Timestamp);
            assert_eq!(
                check(SECRET, ID, stamp, BODY, SIGNATURE),
                refused,
                "{stamp}"
            );
        }
        assert_eq!(
            sign("MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw", ID, TIMESTAMP, BODY),
            None
        );
        assert_eq!(sign("whsec_%%%", ID, TIMESTAMP, BODY), None);
    }

    #[test]
    fn a_timestamp_six_minutes_off_is_refused_either_way() {
        let stamp = TIMESTAMP.to_string();
        let check = |now| verify(&[SECRET], ID, &stamp, BODY, SIGNATURE, now, FIVE_MINUTES);
        assert_eq!(check(at(299)), Ok(()));
        assert_eq!(check(at(-299)), Ok(()));
        assert_eq!(check(at(360)), Err(VerifyError::TooOld));
        assert_eq!(check(at(-360)), Err(VerifyError::TooOld));
    }

    #[test]
    fn a_renewed_secret_signs_beside_the_one_before_it() {
        let (new, old) = (new_secret().unwrap(), new_secret().unwrap());
        assert_ne!(new, old);
        assert!(new.starts_with(SECRET_PREFIX));
        assert_eq!(
            STANDARD.decode(&new[SECRET_PREFIX.len()..]).unwrap().len(),
            32
        );
        let both = header(&[&new, &old], ID, TIMESTAMP, BODY).unwrap();
        let parts: Vec<&str> = both.split(' ').collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(Some(parts[0]), sign(&new, ID, TIMESTAMP, BODY).as_deref());
        let stamp = TIMESTAMP.to_string();
        // A receiver that knows either secret accepts; one that knows neither does not.
        for known in [&new, &old] {
            let accepted = verify(&[known], ID, &stamp, BODY, &both, at(0), FIVE_MINUTES);
            assert_eq!(accepted, Ok(()));
        }
        let only_new = header(&[&new], ID, TIMESTAMP, BODY).unwrap();
        assert_eq!(
            verify(&[&old], ID, &stamp, BODY, &only_new, at(0), FIVE_MINUTES),
            Err(VerifyError::Signature)
        );
        assert_eq!(header(&[], ID, TIMESTAMP, BODY), None);
    }
}
