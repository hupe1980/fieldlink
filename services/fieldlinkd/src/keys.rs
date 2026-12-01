//! The keys document: the deployment's current signing key and every retired one,
//! published without a credential so that anybody can compare a bundle's key.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::keys::{base64url, fingerprint};

use crate::api;
use crate::state::AppState;

/// The keys document as the service publishes it.
pub fn document(state: &AppState) -> api::KeysDocument {
    let mut keys = vec![api::PublishedKey {
        kid: state.signer.kid().to_owned(),
        alg: api::KeyAlg::Ed25519,
        public_key: base64url::encode(&state.signer.public_key()),
        valid_from: state.key_valid_from.iso(),
        valid_until: None,
        development: state.signer.is_development(),
    }];
    let mut retired: Vec<_> = state.config.retired_keys.iter().collect();
    retired.sort_by(|a, b| b.valid_until.cmp(&a.valid_until));
    for key in retired {
        let Some(bytes) = base64url::decode(&key.public_key)
            .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
        else {
            continue;
        };
        keys.push(api::PublishedKey {
            kid: fingerprint(&bytes),
            alg: api::KeyAlg::Ed25519,
            public_key: key.public_key.clone(),
            valid_from: key.valid_from.clone(),
            valid_until: Some(key.valid_until.clone()),
            development: false,
        });
    }
    api::KeysDocument { keys }
}

/// Publishes the keys bundles and statements are signed with.
#[utoipa::path(
    get, path = "/.well-known/fieldlink-keys.json", operation_id = "keys", tag = "record",
    responses(
        (status = 200, description = "The current key first, then retired keys, newest first; days are Berlin days. No credential.", body = api::KeysDocument),
    )
)]
pub async fn keys(State(state): State<AppState>) -> Response {
    let mut response = Json(document(&state)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    response
}
