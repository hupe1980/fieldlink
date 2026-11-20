//! Link keys: the credentials of a firm's office and of a Monteur. A key is made
//! once, handed out in a link's fragment and stored only as its digest.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::auth::hex;

/// Whose key it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A firm's office.
    Firm,
    /// A Monteur.
    Monteur,
}

impl Kind {
    /// The prefix of a key of this kind. It lets the credential check pick the table
    /// and a secret scanner find a leaked key.
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Firm => "flf_",
            Self::Monteur => "flm_",
        }
    }
}

/// The random bytes of a key.
const KEY_BYTES: usize = 32;
/// The characters of a key after its prefix: 32 bytes as base64url without padding.
const KEY_CHARS: usize = 43;
/// The characters of a whole key.
pub const KEY_LEN: usize = 4 + KEY_CHARS;

/// The operating system gave no random bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRandom;

/// The digest a key is stored and looked up by: SHA-256 over the whole key, as hex.
pub fn digest(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

/// Makes a key of `kind` and returns it with its digest. The key is shown once; the
/// digest is what is stored.
pub fn mint(kind: Kind) -> Result<(String, String), NoRandom> {
    let mut bytes = [0_u8; KEY_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| NoRandom)?;
    let key = format!("{}{}", kind.prefix(), URL_SAFE_NO_PAD.encode(bytes));
    let digest = digest(&key);
    Ok((key, digest))
}

/// The kind and the digest of a token that has the form of a link key; `None` for
/// anything else, which is then no link key at all.
pub fn parse(token: &str) -> Option<(Kind, String)> {
    let kind = [Kind::Firm, Kind::Monteur]
        .into_iter()
        .find(|kind| token.starts_with(kind.prefix()))?;
    let rest = &token[kind.prefix().len()..];
    let well_formed = rest.len() == KEY_CHARS
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    well_formed.then(|| (kind, digest(token)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_its_prefix_47_characters_and_a_digest_that_is_not_the_key() {
        for kind in [Kind::Firm, Kind::Monteur] {
            let (key, stored) = mint(kind).unwrap();
            assert_eq!(key.len(), 47);
            assert_eq!(key.len(), KEY_LEN);
            assert!(key.starts_with(kind.prefix()));
            assert_eq!(stored.len(), 64);
            assert!(stored.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(!stored.contains(&key[4..]) && !key.contains(&stored));
            assert_eq!(parse(&key), Some((kind, stored.clone())));
            assert_eq!(digest(&key), stored);
            let (other, other_digest) = mint(kind).unwrap();
            assert_ne!(other, key);
            assert_ne!(other_digest, stored);
        }
        assert_eq!(Kind::Firm.prefix(), "flf_");
        assert_eq!(Kind::Monteur.prefix(), "flm_");
    }

    #[test]
    fn a_changed_prefix_or_length_is_no_key() {
        let (key, stored) = mint(Kind::Monteur).unwrap();
        let body = &key[4..];
        // The same bytes under the other prefix are another key with another digest.
        let (kind, other) = parse(&format!("flf_{body}")).unwrap();
        assert_eq!(kind, Kind::Firm);
        assert_ne!(other, stored);
        for bad in [
            String::new(),
            body.to_owned(),
            format!("flx_{body}"),
            format!("FLM_{body}"),
            format!("flm{body}"),
            format!(" flm_{body}"),
            format!("flm_{body} "),
            format!("flm_{}", &body[1..]),
            format!("flm_{body}A"),
            format!("flm_{}=", &body[1..]),
            format!("flm_{}+", &body[1..]),
            format!("flm_{}/", &body[1..]),
            format!("flm_{}ä", &body[2..]),
            "flm_".to_owned(),
        ] {
            assert_eq!(parse(&bad), None, "{bad}");
        }
    }
}
