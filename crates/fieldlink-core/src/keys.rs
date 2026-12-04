//! Signing keys: the fingerprint, the development key, signing from a seed, and the
//! published keys a verifier compares a bundle's key with.

use std::fmt;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::date::Date;

/// The text whose SHA-256 is the development key's seed.
pub const DEVELOPMENT_SEED_TEXT: &str = "fieldlink-development-key-1";

/// The development key's fingerprint.
pub const DEVELOPMENT_KID: &str = "8eb75fb864d6efe8dbbc3dd43355c2d4";

/// The first day the development key signs.
pub const DEVELOPMENT_VALID_FROM: &str = "2026-01-01";

/// The development key's seed: published, so it proves nothing.
pub fn development_seed() -> [u8; 32] {
    Sha256::digest(DEVELOPMENT_SEED_TEXT.as_bytes()).into()
}

/// 32 lower-case hex digits of the first 16 bytes of SHA-256 over the public key.
pub fn fingerprint(public_key: &[u8; 32]) -> String {
    let digest = Sha256::digest(public_key);
    hex(&digest[..16])
}

/// The fingerprint in groups of four: `3f2a 9c11 …`.
pub fn grouped(kid: &str) -> String {
    let mut out = String::new();
    for (index, c) in kid.chars().enumerate() {
        if index > 0 && index % 4 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    out
}

/// Reads lower- or upper-case hex of exactly `N` bytes.
pub fn parse_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let bytes = text.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let digit = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut out = [0_u8; N];
    for (index, pair) in bytes.chunks_exact(2).enumerate() {
        out[index] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

/// What signs a bundle: a key that never leaves its holder.
pub trait Sign {
    /// The Ed25519 signature of `message`.
    fn sign(&self, message: &[u8]) -> [u8; 64];
    /// The public key.
    fn public_key(&self) -> [u8; 32];
    /// The fingerprint.
    fn kid(&self) -> String;
    /// Whether it is the published development key.
    fn is_development(&self) -> bool;
}

impl Sign for Signing {
    fn sign(&self, message: &[u8]) -> [u8; 64] {
        Signing::sign(self, message)
    }

    fn public_key(&self) -> [u8; 32] {
        Signing::public_key(self)
    }

    fn kid(&self) -> String {
        self.kid.clone()
    }

    fn is_development(&self) -> bool {
        self.development
    }
}

/// The key a deployment signs with. Its `Debug` shows the fingerprint only.
#[derive(Clone)]
pub struct Signing {
    key: SigningKey,
    kid: String,
    development: bool,
}

impl Signing {
    /// The key of a 32-byte seed.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let key = SigningKey::from_bytes(seed);
        let kid = fingerprint(&key.verifying_key().to_bytes());
        Self {
            development: kid == DEVELOPMENT_KID,
            key,
            kid,
        }
    }

    /// The development key.
    pub fn development() -> Self {
        Self::from_seed(&development_seed())
    }

    /// The Ed25519 signature of `message`: deterministic, so it needs no random source.
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.key.sign(message).to_bytes()
    }

    /// The public key.
    pub fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// The fingerprint.
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// Whether it is the published development key.
    pub fn is_development(&self) -> bool {
        self.development
    }
}

impl fmt::Debug for Signing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signing({})", self.kid)
    }
}

/// Whether `signature` is `public_key`'s over `message`, verified strictly: a small-order
/// key, a non-canonical scalar and a malleable signature fail.
pub fn verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(public_key) else {
        return false;
    };
    key.verify_strict(message, &Signature::from_bytes(signature))
        .is_ok()
}

/// One key a verifier was given as published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedKey {
    /// The fingerprint.
    pub kid: String,
    /// The public key, when it was given and not only its fingerprint.
    pub public_key: Option<[u8; 32]>,
    /// The first day it signs; none when only a key or fingerprint was given.
    pub valid_from: Option<Date>,
    /// The last day it signs; none while it is current.
    pub valid_until: Option<Date>,
    /// Whether the document marks it as the development key.
    pub development: bool,
}

impl PublishedKey {
    /// Whether this entry is `public_key` and covers `day`.
    pub fn matches(&self, kid: &str, public_key: &[u8; 32], day: Date) -> bool {
        self.kid == kid
            && self.public_key.is_none_or(|key| &key == public_key)
            && self.valid_from.is_none_or(|from| from <= day)
            && self.valid_until.is_none_or(|until| day <= until)
    }
}

/// What a verifier was told the published keys are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Keys {
    /// Whether anything was given at all.
    pub given: bool,
    /// The keys read from it; empty when the text named none it could read.
    pub keys: Vec<PublishedKey>,
}

impl Keys {
    /// No key given.
    pub fn none() -> Self {
        Self::default()
    }

    /// Reads a keys document (`/.well-known/fieldlink-keys.json`), a bare fingerprint
    /// (32 hex digits, blanks allowed) or a bare public key (base64url). Empty text is
    /// no key; text that is none of these is a key that matches nothing.
    pub fn parse(text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::none();
        }
        let keys = if text.starts_with('{') {
            let document: Value = serde_json::from_str(text).unwrap_or(Value::Null);
            let day = |value: &Value| value.as_str().and_then(|d| Date::parse(d).ok());
            document["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|key| {
                    let public_key = <[u8; 32]>::try_from(
                        base64url::decode(key["public_key"].as_str()?)?.as_slice(),
                    )
                    .ok()?;
                    let kid = fingerprint(&public_key);
                    if key["kid"].as_str().is_some_and(|given| given != kid) {
                        return None;
                    }
                    Some(PublishedKey {
                        kid,
                        public_key: Some(public_key),
                        valid_from: day(&key["valid_from"]),
                        valid_until: day(&key["valid_until"]),
                        development: key["development"] == true,
                    })
                })
                .collect()
        } else {
            let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if let Some(kid) = parse_hex::<16>(&compact) {
                vec![PublishedKey {
                    kid: hex(&kid),
                    public_key: None,
                    valid_from: None,
                    valid_until: None,
                    development: false,
                }]
            } else if let Some(key) = base64url::decode(&compact)
                .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
            {
                vec![PublishedKey {
                    kid: fingerprint(&key),
                    public_key: Some(key),
                    valid_from: None,
                    valid_until: None,
                    development: false,
                }]
            } else {
                Vec::new()
            }
        };
        Self { given: true, keys }
    }
}

/// Base64url without padding, as keys and signatures travel.
pub mod base64url {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    /// Encodes without padding.
    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
            let take = chunk.len() + 1;
            for index in 0..take {
                let six = (n >> (18 - 6 * index)) & 63;
                out.push(char::from(ALPHABET[six as usize]));
            }
        }
        out
    }

    /// Decodes text without padding; anything else, also a non-canonical last
    /// character, is refused.
    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let value = |c: u8| {
            ALPHABET
                .iter()
                .position(|a| *a == c)
                .and_then(|p| u32::try_from(p).ok())
        };
        let bytes = text.as_bytes();
        if bytes.len() % 4 == 1 {
            return None;
        }
        let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
        for chunk in bytes.chunks(4) {
            let mut n = 0_u32;
            for (index, c) in chunk.iter().enumerate() {
                n |= value(*c)? << (18 - 6 * index);
            }
            let produced = chunk.len() - 1;
            let all = n.to_be_bytes();
            out.extend_from_slice(&all[1..=produced]);
        }
        (encode(&out) == text).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_development_key_is_the_published_one() {
        let key = Signing::development();
        assert_eq!(key.kid(), DEVELOPMENT_KID);
        assert!(key.is_development());
        assert_eq!(fingerprint(&key.public_key()), DEVELOPMENT_KID);
        assert!(!Signing::from_seed(&[1; 32]).is_development());
        assert_eq!(format!("{key:?}"), format!("Signing({DEVELOPMENT_KID})"));
    }

    #[test]
    fn debug_never_shows_the_seed() {
        let seed = [0xab_u8; 32];
        let shown = format!("{:?}", Signing::from_seed(&seed));
        assert!(!shown.contains(&hex(&seed)));
        assert!(!shown.contains(&base64url::encode(&seed)));
    }

    /// RFC 8032 § 7.1, tests 1 and 2.
    #[test]
    fn the_rfc_8032_vectors_sign_and_verify() {
        let vectors: [(&str, &str, &str, &str); 2] = [
            (
                "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
                "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
                "",
                "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
            ),
            (
                "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
                "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
                "72",
                "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
            ),
        ];
        for (seed, public, message, signature) in vectors {
            let key = Signing::from_seed(&parse_hex::<32>(seed).unwrap());
            assert_eq!(hex(&key.public_key()), public);
            let message = if message.is_empty() {
                Vec::new()
            } else {
                parse_hex::<1>(message).unwrap().to_vec()
            };
            let signed = key.sign(&message);
            assert_eq!(hex(&signed), signature);
            assert!(verify(&key.public_key(), &message, &signed));
            let mut wrong = signed;
            wrong[0] ^= 1;
            assert!(!verify(&key.public_key(), &message, &wrong));
        }
    }

    #[test]
    fn malleable_signatures_and_small_order_keys_fail() {
        let key = Signing::from_seed(&[3; 32]);
        let message = b"fieldlink-record/1\n{}";
        let good = key.sign(message);
        assert!(verify(&key.public_key(), message, &good));
        // S + L: the same signature with a non-canonical scalar.
        let l: [u8; 32] = [
            0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9,
            0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
        ];
        let mut malleable = good;
        let mut carry = 0_u16;
        for index in 0..32 {
            let sum = u16::from(malleable[32 + index]) + u16::from(l[index]) + carry;
            malleable[32 + index] = (sum & 0xff) as u8;
            carry = sum >> 8;
        }
        assert!(!verify(&key.public_key(), message, &malleable));
        // The identity point is of small order: any signature by it is refused.
        let mut identity = [0_u8; 32];
        identity[0] = 1;
        let mut forged = [0_u8; 64];
        forged[..32].copy_from_slice(&identity);
        assert!(!verify(&identity, message, &forged));
        assert!(!verify(&identity, b"", &forged));
    }

    #[test]
    fn keys_are_read_from_a_document_a_fingerprint_or_a_public_key() {
        let key = Signing::from_seed(&[5; 32]);
        let public = base64url::encode(&key.public_key());
        let day = Date::parse("2026-12-18").unwrap();
        let document = format!(
            "{{\"keys\":[{{\"kid\":\"{}\",\"alg\":\"Ed25519\",\"public_key\":\"{public}\",\
             \"valid_from\":\"2026-01-01\",\"valid_until\":null,\"development\":false}}]}}",
            key.kid()
        );
        let keys = Keys::parse(&document);
        assert!(keys.given);
        assert!(keys.keys[0].matches(key.kid(), &key.public_key(), day));
        assert!(!keys.keys[0].matches(
            key.kid(),
            &key.public_key(),
            Date::parse("2025-12-31").unwrap()
        ));
        let by_kid = Keys::parse(&grouped(key.kid()));
        assert!(by_kid.keys[0].matches(key.kid(), &key.public_key(), day));
        let by_key = Keys::parse(&public);
        assert!(by_key.keys[0].matches(key.kid(), &key.public_key(), day));
        assert_eq!(Keys::parse("  "), Keys::none());
        let nonsense = Keys::parse("hello");
        assert!(nonsense.given && nonsense.keys.is_empty());
        // A kid that is not the key's fingerprint is dropped.
        let lying = document.replace(key.kid(), "00000000000000000000000000000000");
        assert!(Keys::parse(&lying).keys.is_empty());
    }

    #[test]
    fn base64url_round_trips_and_refuses_padding() {
        for n in 0..70_u8 {
            let bytes: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37)).collect();
            let text = base64url::encode(&bytes);
            assert!(!text.contains('='));
            assert_eq!(base64url::decode(&text), Some(bytes));
        }
        assert_eq!(base64url::decode("AA=="), None);
        assert_eq!(base64url::decode("AB"), None);
        assert_eq!(base64url::decode("A"), None);
        assert_eq!(base64url::decode("a+b/"), None);
    }

    #[test]
    fn grouped_fingerprints_read_in_fours() {
        assert_eq!(grouped("3f2a9c11"), "3f2a 9c11");
    }
}
