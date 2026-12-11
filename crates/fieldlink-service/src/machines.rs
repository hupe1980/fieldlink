//! Machine callers by the operator's access tokens: a client system presents a JWT
//! its identity provider signed (RFC 9068), and the service checks it against the
//! provider's published keys. No secret is shared between the two platforms.
//!
//! Only public-key algorithms are accepted (RS256, ES256, `EdDSA`); `none` and HMAC never
//! are. The token names its role in the OAuth `scope` claim.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use jsonwebtoken::jwk::{Jwk, JwkSet, KeyAlgorithm};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;

use crate::auth::Role;

/// The scope that makes a caller the client's system.
pub const SYSTEM_SCOPE: &str = "fieldlink:system";
/// The scope that lets a caller read events and nothing else.
pub const SUBSCRIBER_SCOPE: &str = "fieldlink:subscriber";
/// Seconds of clock skew allowed on `exp` and `nbf`.
const LEEWAY: u64 = 60;
/// The longest `sub` kept as a credential.
const MAX_SUBJECT: usize = 128;

/// The issuer, audience and keys machine callers are checked against.
#[derive(Clone)]
pub struct Machines {
    issuer: String,
    audience: String,
    keys: Vec<(Option<String>, Algorithm, DecodingKey)>,
}

impl fmt::Debug for Machines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Machines")
            .field("issuer", &self.issuer)
            .field("audience", &self.audience)
            .field("keys", &self.keys.len())
            .finish()
    }
}

/// A verified machine caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// What it may do.
    pub role: Role,
    /// Who it is, as its issuer names it.
    pub subject: String,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    scope: String,
}

impl Machines {
    /// The checker of `issuer` and `audience` with the public keys of the JWKS at `path`.
    pub fn load(issuer: &str, audience: &str, path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("`machines.jwks_file` {}: {error}", path.display()))?;
        Self::from_jwks(issuer, audience, &text)
    }

    /// The checker with the keys of a JWKS document.
    pub fn from_jwks(issuer: &str, audience: &str, jwks: &str) -> Result<Self, String> {
        let set: JwkSet = serde_json::from_str(jwks)
            .map_err(|error| format!("`machines.jwks_file` is no JWK set: {error}"))?;
        let mut keys = Vec::new();
        for jwk in &set.keys {
            keys.push(key_of(jwk)?);
        }
        if keys.is_empty() {
            return Err("`machines.jwks_file` holds no key".to_owned());
        }
        if issuer.trim().is_empty() || audience.trim().is_empty() {
            return Err("`machines.issuer` and `machines.audience` are required".to_owned());
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            keys,
        })
    }

    /// The caller `token` proves, if it is an access token of the configured issuer,
    /// for the configured audience, unexpired, signed by a configured key and naming a
    /// fieldlink scope.
    pub fn verify(&self, token: &str) -> Option<Caller> {
        let header = decode_header(token).ok()?;
        // RFC 9068 § 4: anything else, such as an ID token of the same issuer, is no
        // access token. A media type is compared without regard to case.
        if !header.typ.as_deref().is_some_and(|typ| {
            ["at+jwt", "application/at+jwt"]
                .iter()
                .any(|access| typ.eq_ignore_ascii_case(access))
        }) {
            return None;
        }
        // The key is chosen by `kid`; without one only a single key is unambiguous.
        let (_, algorithm, key) = match header.kid.as_deref() {
            Some(kid) => self
                .keys
                .iter()
                .find(|(id, ..)| id.as_deref() == Some(kid))?,
            None if self.keys.len() == 1 => self.keys.first()?,
            None => return None,
        };
        // The key's own algorithm decides, never the token's header.
        if header.alg != *algorithm {
            return None;
        }
        let mut validation = Validation::new(*algorithm);
        validation.leeway = LEEWAY;
        validation.validate_nbf = true;
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[&self.audience]);
        validation.required_spec_claims = ["exp", "iss", "aud", "sub"]
            .into_iter()
            .map(str::to_owned)
            .collect::<HashSet<_>>();
        let claims = decode::<Claims>(token, key, &validation).ok()?.claims;
        if claims.sub.is_empty() || claims.sub.chars().count() > MAX_SUBJECT {
            return None;
        }
        let scopes: Vec<&str> = claims.scope.split(' ').collect();
        let role = if scopes.contains(&SYSTEM_SCOPE) {
            Role::System
        } else if scopes.contains(&SUBSCRIBER_SCOPE) {
            Role::Subscriber
        } else {
            return None;
        };
        Some(Caller {
            role,
            subject: claims.sub,
        })
    }
}

/// A public key and the one algorithm it verifies.
fn key_of(jwk: &Jwk) -> Result<(Option<String>, Algorithm, DecodingKey), String> {
    use jsonwebtoken::jwk::AlgorithmParameters;
    let algorithm = match &jwk.algorithm {
        AlgorithmParameters::RSA(_) => Algorithm::RS256,
        AlgorithmParameters::EllipticCurve(params)
            if params.curve == jsonwebtoken::jwk::EllipticCurve::P256 =>
        {
            Algorithm::ES256
        }
        AlgorithmParameters::OctetKeyPair(_) => Algorithm::EdDSA,
        _ => {
            return Err(
                "`machines.jwks_file`: only RSA, P-256 and Ed25519 public keys are accepted"
                    .to_owned(),
            );
        }
    };
    // A key that states its algorithm must state this one.
    if let Some(stated) = jwk.common.key_algorithm {
        let same = matches!(
            (stated, algorithm),
            (KeyAlgorithm::RS256, Algorithm::RS256)
                | (KeyAlgorithm::ES256, Algorithm::ES256)
                | (KeyAlgorithm::EdDSA, Algorithm::EdDSA)
        );
        if !same {
            return Err(format!(
                "`machines.jwks_file`: a key's `alg` {stated:?} is not accepted"
            ));
        }
    }
    let key =
        DecodingKey::from_jwk(jwk).map_err(|error| format!("`machines.jwks_file`: {error}"))?;
    Ok((jwk.common.key_id.clone(), algorithm, key))
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::json;

    use super::*;

    // An Ed25519 key pair made for these tests only.
    const PRIVATE: &str = "-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEIPDmhTYg/0oEb5ndzKLIqajmpJIdoRoT4IT/Pnv2dM+P
-----END PRIVATE KEY-----";

    /// The public half of [`PRIVATE`], as a JWK's `x`.
    const PUBLIC_X: &str = "pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o";

    fn public_x() -> String {
        PUBLIC_X.to_owned()
    }

    fn machines() -> Machines {
        let jwks =
            json!({ "keys": [{ "kty": "OKP", "crv": "Ed25519", "x": public_x(), "kid": "k1" }] });
        Machines::from_jwks("https://idp.example", "fieldlink", &jwks.to_string()).unwrap()
    }

    fn token(claims: &serde_json::Value, kid: Option<&str>) -> String {
        typed(claims, kid, Some("at+jwt"))
    }

    fn typed(claims: &serde_json::Value, kid: Option<&str>, typ: Option<&str>) -> String {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = kid.map(str::to_owned);
        header.typ = typ.map(str::to_owned);
        encode(
            &header,
            &claims,
            &EncodingKey::from_ed_pem(PRIVATE.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    fn unix_seconds() -> u64 {
        jsonwebtoken::get_current_timestamp()
    }

    fn claims(scope: &str) -> serde_json::Value {
        json!({ "iss": "https://idp.example", "aud": "fieldlink", "sub": "esales-orderd",
                "exp": unix_seconds() + 300, "nbf": unix_seconds() - 10, "scope": scope })
    }

    #[test]
    fn a_token_of_the_issuer_names_its_role_and_subject() {
        let machines = machines();
        let caller = machines.verify(&token(&claims("openid fieldlink:system"), Some("k1")));
        assert_eq!(
            caller,
            Some(Caller {
                role: Role::System,
                subject: "esales-orderd".to_owned()
            })
        );
        let reader = machines.verify(&token(&claims("fieldlink:subscriber"), Some("k1")));
        assert_eq!(reader.map(|caller| caller.role), Some(Role::Subscriber));
    }

    #[test]
    fn only_a_token_typed_as_an_access_token_is_one() {
        let machines = machines();
        let with = |typ| machines.verify(&typed(&claims("fieldlink:system"), Some("k1"), typ));
        for typ in ["at+jwt", "application/at+jwt", "AT+JWT"] {
            assert!(with(Some(typ)).is_some(), "{typ}");
        }
        for typ in [None, Some("JWT"), Some("jwt"), Some("id+jwt"), Some("")] {
            assert_eq!(with(typ), None, "{typ:?}");
        }
    }

    #[test]
    fn every_other_token_is_refused() {
        let machines = machines();
        let refused = |claims: serde_json::Value, kid: Option<&str>| {
            assert_eq!(machines.verify(&token(&claims, kid)), None);
        };
        let mut expired = claims("fieldlink:system");
        expired["exp"] = json!(unix_seconds() - 3600);
        refused(expired, Some("k1"));
        let mut early = claims("fieldlink:system");
        early["nbf"] = json!(unix_seconds() + 3600);
        refused(early, Some("k1"));
        let mut issuer = claims("fieldlink:system");
        issuer["iss"] = json!("https://other.example");
        refused(issuer, Some("k1"));
        let mut audience = claims("fieldlink:system");
        audience["aud"] = json!("esales");
        refused(audience, Some("k1"));
        refused(claims("openid profile"), Some("k1"));
        refused(claims("fieldlink:system"), Some("unknown"));
        let mut no_subject = claims("fieldlink:system");
        no_subject.as_object_mut().unwrap().remove("sub");
        refused(no_subject, Some("k1"));
        // Unsigned and HMAC tokens never pass, whatever they claim.
        let unsigned = format!(
            "{}.{}.",
            base64_url(r#"{"alg":"none","kid":"k1"}"#),
            base64_url(&claims("fieldlink:system").to_string())
        );
        assert_eq!(machines.verify(&unsigned), None);
        let mut header = Header::new(Algorithm::HS256);
        header.kid = Some("k1".to_owned());
        let hmac = encode(
            &header,
            &claims("fieldlink:system"),
            &EncodingKey::from_secret(public_x().as_bytes()).unwrap(),
        )
        .unwrap();
        assert_eq!(machines.verify(&hmac), None);
        // A changed byte in the payload breaks the signature.
        let good = token(&claims("fieldlink:system"), Some("k1"));
        let mut parts: Vec<String> = good.split('.').map(str::to_owned).collect();
        let forged = claims("fieldlink:system")
            .to_string()
            .replace("esales-orderd", "telco-contractd");
        parts[1] = base64_url(&forged);
        assert_eq!(machines.verify(&parts.join(".")), None);
    }

    #[test]
    fn a_set_without_keys_or_with_a_shared_secret_is_refused() {
        assert!(Machines::from_jwks("i", "a", r#"{"keys":[]}"#).is_err());
        let secret = json!({ "keys": [{ "kty": "oct", "k": "c2VjcmV0" }] });
        assert!(Machines::from_jwks("i", "a", &secret.to_string()).is_err());
    }

    fn base64_url(text: &str) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
    }
}
