//! The screens, served from the binary: embedded in a release build, read from
//! `web/dist` in a debug build so that a rebuilt screen shows at once.

use std::fmt::Write as _;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use fieldlink_service::Problem;

use crate::state::AppState;

/// No inline script, and of what `unsafe-eval` would allow only the compiling of
/// WebAssembly, for the domain module. A photo is fetched with the credential and
/// shown from a blob address; the outbox shows an e-mail in a sandboxed frame of
/// its own.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
     style-src 'self'; connect-src 'self'; img-src 'self' data: blob:; frame-src 'self'; \
     base-uri 'none'; form-action 'self'";

/// The camera for the screens themselves; no position and no microphone for anyone.
pub const PERMISSIONS_POLICY: &str = "camera=(self), geolocation=(), microphone=()";

/// The documents of the build: the main entry, the offer page, the field app and the
/// household's appointment page.
const DOCUMENTS: [&str; 4] = ["index.html", "offer.html", "einsatz.html", "termin.html"];

/// The document that routes a path: the offer page under `/a/`, the field app under
/// `/einsatz`, the household's page under `/t/`, the main entry for everything else.
fn entry_of(path: &str) -> &'static str {
    let under = |prefix: &str| path == prefix || path.starts_with(&format!("{prefix}/"));
    if under("/a") {
        "offer.html"
    } else if under("/einsatz") {
        "einsatz.html"
    } else if under("/t") {
        "termin.html"
    } else {
        "index.html"
    }
}

/// A file of the build and the digest of its bytes, which names its version.
pub struct File {
    data: Vec<u8>,
    digest: [u8; 32],
}

#[cfg(all(not(debug_assertions), has_dist))]
mod files {
    #[derive(rust_embed::RustEmbed)]
    #[folder = "../../web/dist"]
    struct Dist;

    pub fn get(path: &str) -> Option<super::File> {
        Dist::get(path).map(|file| super::File {
            digest: file.metadata.sha256_hash(),
            data: file.data.into_owned(),
        })
    }
}

#[cfg(all(not(debug_assertions), not(has_dist)))]
mod files {
    pub fn get(_: &str) -> Option<super::File> {
        None
    }
}

#[cfg(debug_assertions)]
mod files {
    use std::path::{Component, Path};

    use sha2::{Digest, Sha256};

    pub fn get(path: &str) -> Option<super::File> {
        // Only plain names below the directory: no `..`, no absolute path.
        let plain = Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !plain {
            return None;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
        let data = std::fs::read(root.join(path)).ok()?;
        Some(super::File {
            digest: Sha256::digest(&data).into(),
            data,
        })
    }
}

const NOT_BUILT: &str = "<!doctype html>\n<html lang=\"de\"><head><meta charset=\"utf-8\">\
<title>fieldlink</title></head><body><h1>fieldlink</h1>\
<p>Die Oberfläche ist noch nicht gebaut. Bitte <code>just web</code> ausführen und den Dienst neu starten.</p>\
<p>Die Schnittstelle läuft: <a href=\"/openapi.json\">/openapi.json</a>.</p></body></html>\n";

fn content_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map_or("", |(_, extension)| extension) {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The encodings the build writes next to a file (`just web`), best first.
const ENCODINGS: [(&str, &str); 2] = [("br", "br"), ("gzip", "gz")];

/// Whether the request's `Accept-Encoding` takes `coding` (a `q=0` refuses it).
fn accepts(headers: &HeaderMap, coding: &str) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|item| {
            let mut parts = item.split(';').map(str::trim);
            parts
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(coding))
                && !parts.any(|param| {
                    param
                        .strip_prefix("q=")
                        .is_some_and(|q| q.trim_end_matches(['0', '.']).is_empty())
                })
        })
}

/// A file of the build in the best encoding the client takes, revalidated by its
/// digest: an unchanged file costs a `304` and no bytes.
fn file_response(path: &str, file: File, request: &HeaderMap, cache: &'static str) -> Response {
    let (coding, data) = ENCODINGS
        .iter()
        .filter(|(coding, _)| accepts(request, coding))
        .find_map(|(coding, suffix)| {
            files::get(&format!("{path}.{suffix}")).map(|encoded| (Some(*coding), encoded.data))
        })
        .unwrap_or((None, file.data));
    let tag = file.digest[..12]
        .iter()
        .fold(String::with_capacity(24), |mut tag, byte| {
            let _ = write!(tag, "{byte:02x}");
            tag
        });
    let etag = format!(
        "\"{tag}{}\"",
        coding.map_or(String::new(), |coding| format!("-{coding}"))
    );
    let fresh = request
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|candidate| candidate.trim().trim_start_matches("W/") == etag);
    let mut response = if fresh {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        data.into_response()
    };
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(path)),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    if let Ok(value) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, value);
    }
    if let Some(coding) = coding {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(coding));
    }
    response
}

fn document(path: &str, file: Option<File>, request: &HeaderMap) -> Response {
    let mut response = file.map_or_else(
        || {
            let mut response = NOT_BUILT.into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            response
        },
        |file| file_response(path, file, request, "no-cache"),
    );
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static(PERMISSIONS_POLICY),
    );
    response
}

/// Every address that is no route: a file of the screens, else the document of the
/// entry the path belongs to, which routes on its own. An unknown address of the
/// interface is a problem and never a document; outside development mode `/dev`
/// leads nowhere.
pub async fn serve(
    State(state): State<AppState>,
    method: Method,
    uri: Uri,
    request: HeaderMap,
) -> Response {
    let path = uri.path();
    // The development pages exist only in development mode, like their routes.
    let development_page = path == "/dev" || path.starts_with("/dev/");
    if development_page && !state.config.is_development() {
        return (StatusCode::NOT_FOUND, "").into_response();
    }
    // The probes' paths are refused, not answered with a screen: they live on the
    // operations listener, and a monitor asking here must see that it asks wrongly.
    let interface = [
        "/api",
        "/openapi.json",
        "/livez",
        "/readyz",
        "/metrics",
        "/health",
    ]
    .iter()
    .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")));
    if interface || !(method == Method::GET || method == Method::HEAD) {
        return Problem::not_found().into_response();
    }
    let file = path.trim_start_matches('/');
    let named = DOCUMENTS.iter().find(|document| **document == file);
    if !file.is_empty()
        && named.is_none()
        && let Some(found) = files::get(file)
    {
        // Vite names what is under assets/ by its content.
        let cache = if file.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return file_response(file, found, &request, cache);
    }
    // A missing file with an extension is missing; a path without one is a screen.
    if file
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'))
        && named.is_none()
    {
        return (StatusCode::NOT_FOUND, "").into_response();
    }
    let entry = named.copied().unwrap_or_else(|| entry_of(path));
    // A build without the light entries routes everything in its one document.
    match files::get(entry) {
        Some(found) => document(entry, Some(found), &request),
        None => document("index.html", files::get("index.html"), &request),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_path_has_its_entry() {
        for path in ["/a/abc", "/a", "/a/abc/more"] {
            assert_eq!(entry_of(path), "offer.html", "{path}");
        }
        for path in [
            "/einsatz",
            "/einsatz/",
            "/einsatz/auftrag/0193",
            "/einsatz/auftrag/1/geht-nicht",
        ] {
            assert_eq!(entry_of(path), "einsatz.html", "{path}");
        }
        for path in ["/t/abc", "/t"] {
            assert_eq!(entry_of(path), "termin.html", "{path}");
        }
        // A longer word is another path.
        for path in [
            "/",
            "/desk",
            "/desk/abos",
            "/f",
            "/f/monteure",
            "/dev",
            "/abc",
            "/einsatzplan",
            "/termine",
            "/about",
        ] {
            assert_eq!(entry_of(path), "index.html", "{path}");
        }
    }

    #[test]
    fn an_encoding_is_taken_unless_refused() {
        let ask = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_str(value).unwrap(),
            );
            (accepts(&headers, "br"), accepts(&headers, "gzip"))
        };
        assert_eq!(ask("gzip, deflate, br, zstd"), (true, true));
        assert_eq!(ask("gzip;q=1.0, br;q=0"), (false, true));
        assert_eq!(ask("BR;q=0.5"), (true, false));
        assert_eq!(ask("identity"), (false, false));
        assert_eq!(ask("gzip;q=0.000"), (false, false));
        assert!(!accepts(&HeaderMap::new(), "br"));
    }

    #[test]
    fn an_unchanged_file_is_answered_without_its_bytes() {
        let file = || File {
            data: b"body".to_vec(),
            digest: [7; 32],
        };
        let first = file_response("no-such-file.txt", file(), &HeaderMap::new(), "no-cache");
        assert_eq!(first.status(), StatusCode::OK);
        let etag = first.headers()[header::ETAG].clone();
        assert_eq!(etag, "\"070707070707070707070707\"");
        assert!(!first.headers().contains_key(header::CONTENT_ENCODING));
        let mut again = HeaderMap::new();
        again.insert(header::IF_NONE_MATCH, etag);
        let second = file_response("no-such-file.txt", file(), &again, "no-cache");
        assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(second.headers()[header::CACHE_CONTROL], "no-cache");
    }

    #[test]
    fn the_policy_allows_the_module_and_blob_pictures_and_nothing_inline() {
        let directive = |name: &str| {
            CONTENT_SECURITY_POLICY
                .split(';')
                .map(str::trim)
                .find_map(|directive| directive.strip_prefix(name))
                .map(str::trim)
        };
        assert_eq!(directive("script-src"), Some("'self' 'wasm-unsafe-eval'"));
        assert_eq!(directive("img-src"), Some("'self' data: blob:"));
        assert_eq!(directive("default-src"), Some("'self'"));
        assert_eq!(directive("style-src"), Some("'self'"));
        assert_eq!(directive("connect-src"), Some("'self'"));
        assert_eq!(directive("frame-src"), Some("'self'"));
        assert_eq!(directive("base-uri"), Some("'none'"));
        assert_eq!(directive("form-action"), Some("'self'"));
        assert_eq!(CONTENT_SECURITY_POLICY.split(';').count(), 8);
        assert!(!CONTENT_SECURITY_POLICY.contains("unsafe-inline"));
        assert!(!CONTENT_SECURITY_POLICY.contains("'unsafe-eval'"));
        assert_eq!(content_type("fieldlink.wasm"), "application/wasm");
        assert_eq!(
            content_type("assets/einsatz-abc.js"),
            "text/javascript; charset=utf-8"
        );
    }
}
