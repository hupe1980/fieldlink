//! The verifier's single file, the sample bundles of the docs site, the guard of the
//! pages that must run no foreign script, and the lock file's Ed25519.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine as _;
use fieldlink_core::bundle;
use fieldlink_core::keys::Signing;
use sha2::{Digest, Sha256};

/// The policy of the single file: its own inline script by hash, WebAssembly, no
/// network at all.
fn single_file_policy(script_hash: &str) -> String {
    format!(
        "default-src 'none'; script-src 'sha256-{script_hash}' 'wasm-unsafe-eval'; \
         style-src 'unsafe-inline'; img-src data:; connect-src 'none'; base-uri 'none'; \
         form-action 'none'"
    )
}

const SINGLE_FILE_STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:46rem;\
margin:1.5rem auto;padding:0 1rem;line-height:1.5;color:#1a1a1a;background:#fff}\
@media (prefers-color-scheme:dark){body{color:#e8e8e8;background:#111}}\
.drop{border:1px dashed #888;border-radius:10px;padding:1.5rem;display:grid;gap:.75rem;justify-items:start}\
.drop.over{border-color:#3b4cca}.file-button{position:relative;display:inline-block;padding:.6rem 1rem;\
border:1px solid #888;border-radius:6px;cursor:pointer}.file-input{position:absolute;inset:0;opacity:0;width:100%}\
.keys{display:grid;gap:.5rem;margin:1.5rem 0;justify-items:start}.keys textarea{width:100%;font-family:monospace}\
.verdict-line{padding:.75rem 1rem;border-radius:10px;font-weight:600}\
.verdict-line[data-state=yes]{background:#e3f4e8;color:#0b5c2a}.verdict-line[data-state=no]{background:#fbe5e3;color:#8f1d12}\
.verdict-line[data-state=warn]{background:#fbf0d9;color:#6b4500}\
@media (prefers-color-scheme:dark){.verdict-line[data-state=yes]{background:#0f2a18;color:#9fe0b5}\
.verdict-line[data-state=no]{background:#3a1410;color:#f3b0a8}.verdict-line[data-state=warn]{background:#33270c;color:#f0d08a}}\
.answers-list{display:grid;grid-template-columns:max-content 1fr;gap:.4rem 1rem}.answers-list dd{margin:0}\
.files{width:100%;border-collapse:collapse;font-size:.875rem}.files td,.files th{text-align:start;padding:.3rem .5rem;\
border-bottom:1px solid #8884}code{word-break:break-all}.btn{padding:.6rem 1rem;border-radius:6px;border:1px solid #888;\
background:none;color:inherit;font:inherit;cursor:pointer}";

/// The base64 standard encoding of SHA-256 over `bytes`, as a CSP hash names it.
fn csp_hash(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(Sha256::digest(bytes))
}

/// Lower-case hex of SHA-256 over `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    fieldlink_core::keys::hex(&Sha256::digest(bytes))
}

/// Writes `site/static/pruefen/fieldlink-pruefen.html`: the verifier page without the
/// site's frame, its script inline and the module as base64.
pub fn verifier_file(root: &Path) -> Result<String, Vec<String>> {
    let read = |path: &str| {
        std::fs::read(root.join(path)).map_err(|_| vec![format!("{path}: not readable")])
    };
    let module = read("site/static/playground/fieldlink.wasm").map_err(|_| {
        vec!["site/static/playground/fieldlink.wasm: run `just wasm` first".to_owned()]
    })?;
    let body = String::from_utf8(read("site/templates/verify-body.html")?)
        .map_err(|_| vec!["verify-body.html: not UTF-8".to_owned()])?;
    let script = String::from_utf8(read("site/static/pruefen/verify.js")?)
        .map_err(|_| vec!["verify.js: not UTF-8".to_owned()])?;
    let digest = sha256_hex(&module);
    let encoded = base64::engine::general_purpose::STANDARD.encode(&module);
    let policy = single_file_policy(&csp_hash(script.as_bytes()));
    let page = format!(
        "<!doctype html>\n<html lang=\"de\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n\
         <title>Akte prüfen</title>\n<style>{SINGLE_FILE_STYLE}</style>\n</head>\n<body>\n\
         <main>\n{body}\n<p><small>Modul SHA-256: <code id=\"module-digest\">{digest}</code></small></p>\n</main>\n\
         <script type=\"application/wasm-base64\" id=\"module\">{encoded}</script>\n\
         <script type=\"module\">{script}</script>\n</body>\n</html>\n"
    );
    let out = root.join("site/static/pruefen/fieldlink-pruefen.html");
    std::fs::write(&out, page).map_err(|_| vec![format!("{}: not writable", out.display())])?;
    Ok(format!(
        "🔎 verifier file: {} with module sha256:{digest}",
        out.display()
    ))
}

/// Fails unless the single file states the digest of the site's module and its
/// policy allows exactly its own script.
pub fn check_verifier_file(root: &Path) -> Result<String, Vec<String>> {
    let page = std::fs::read_to_string(root.join("site/static/pruefen/fieldlink-pruefen.html"))
        .map_err(|_| {
            vec!["fieldlink-pruefen.html: missing; run `cargo xtask verifier-file`".to_owned()]
        })?;
    let module = std::fs::read(root.join("site/static/playground/fieldlink.wasm"))
        .map_err(|_| vec!["fieldlink.wasm: missing; run `just wasm`".to_owned()])?;
    let mut problems = Vec::new();
    let digest = sha256_hex(&module);
    if !page.contains(&format!("<code id=\"module-digest\">{digest}</code>")) {
        problems.push(
            "fieldlink-pruefen.html: its stated module digest is not the site's module's"
                .to_owned(),
        );
    }
    let embedded = page
        .split("id=\"module\">")
        .nth(1)
        .and_then(|rest| rest.split("</script>").next())
        .and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok());
    if embedded.as_deref() != Some(module.as_slice()) {
        problems.push(
            "fieldlink-pruefen.html: the embedded module is not the site's module".to_owned(),
        );
    }
    let script = page
        .split("<script type=\"module\">")
        .nth(1)
        .and_then(|rest| rest.split("</script>").next())
        .unwrap_or_default();
    if !page.contains(&single_file_policy(&csp_hash(script.as_bytes()))) {
        problems.push("fieldlink-pruefen.html: the policy does not name its own script".to_owned());
    }
    if problems.is_empty() {
        Ok(format!(
            "🔎 verifier file: states the module's sha256:{digest}"
        ))
    } else {
        Err(problems)
    }
}

/// The sample road's photos.
fn sample_photos(root: &Path) -> Result<Vec<Vec<u8>>, Vec<String>> {
    ["alt-zaehler.jpg", "neu-zaehler.jpg"]
        .iter()
        .map(|name| {
            std::fs::read(root.join("examples/musterstadt/fotos").join(name))
                .map_err(|_| vec![format!("{name}: not readable")])
        })
        .collect()
}

/// The sample bundle and a copy with one byte of a photo changed.
pub fn sample_bundles(root: &Path) -> Result<(Vec<u8>, Vec<u8>), Vec<String>> {
    let photos = sample_photos(root)?;
    let good = fieldlink_core::demo::bundle(&photos, &Signing::development(), false);
    let mut changed = good.clone();
    // A byte in the middle of the first photo's data.
    let probe = &photos[0][photos[0].len() / 2..photos[0].len() / 2 + 16];
    let at = changed
        .windows(probe.len())
        .position(|window| window == probe)
        .ok_or_else(|| vec!["the photo is not in the bundle".to_owned()])?;
    changed[at] ^= 0x01;
    Ok((good, changed))
}

/// Writes the bundles of the verifier's browser test into `dir`: one whose reference
/// and labels hold markup, one signed by a test key (seed of 42s), and one of about
/// 20 MB with ten photos.
pub fn test_bundles(root: &Path, dir: &Path) -> Result<String, Vec<String>> {
    let photos = sample_photos(root)?;
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).map_err(|_| vec![format!("{name}: not writable")])
    };
    write(
        "markup.zip",
        &fieldlink_core::demo::bundle(&photos, &Signing::development(), true),
    )?;
    let test_key = Signing::from_seed(&[42; 32]);
    write(
        "testkey.zip",
        &fieldlink_core::demo::bundle(&photos, &test_key, false),
    )?;
    // Ten photos of 2 MB each, of bytes no two alike.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let large: Vec<Vec<u8>> = (0..10)
        .map(|_| {
            (0..2 * 1024 * 1024)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state.to_le_bytes()[0]
                })
                .collect()
        })
        .collect();
    write(
        "large.zip",
        &fieldlink_core::demo::bundle(&large, &Signing::development(), false),
    )?;
    Ok(format!(
        "🗂️ test bundles in {}; the test key's fingerprint is {}",
        dir.display(),
        fieldlink_core::keys::grouped(test_key.kid())
    ))
}

/// Writes `beispiel-akte.zip` and `beispiel-akte-veraendert.zip`; with `markup` the
/// test bundle whose reference and labels hold markup.
pub fn sample_record(root: &Path, markup: bool) -> Result<String, Vec<String>> {
    let dir = root.join("site/static/pruefen");
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).map_err(|_| vec![format!("{name}: not writable")])
    };
    if markup {
        let photos = sample_photos(root)?;
        let bundle = fieldlink_core::demo::bundle(&photos, &Signing::development(), true);
        write("beispiel-akte-markup.zip", &bundle)?;
        return Ok("🗂️ sample Akte with markup written".to_owned());
    }
    let (good, changed) = sample_bundles(root)?;
    write("beispiel-akte.zip", &good)?;
    write("beispiel-akte-veraendert.zip", &changed)?;
    Ok(format!(
        "🗂️ sample Akte: {} bytes, sha256 {}",
        good.len(),
        sha256_hex(&good)
    ))
}

/// What a page that must run no script may not contain.
fn scripted(page: &str) -> Vec<String> {
    let lower = page.to_ascii_lowercase();
    let mut found = Vec::new();
    if lower.contains("<script") {
        found.push("a script element".to_owned());
    }
    if lower.contains("javascript:") {
        found.push("a javascript: address".to_owned());
    }
    for scheme in ["http://", "https://", "src=\"//", "href=\"//"] {
        if lower.contains(scheme) {
            found.push(format!("an absolute address ({scheme})"));
        }
    }
    // An attribute named on…= inside a tag.
    let mut in_tag = false;
    let bytes = lower.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'<' => in_tag = true,
            b'>' => in_tag = false,
            b' ' | b'\n' | b'\t' if in_tag => {
                let rest = &lower[index + 1..];
                if let Some(name) = rest.strip_prefix("on") {
                    let word: String = name.chars().take_while(char::is_ascii_alphabetic).collect();
                    if !word.is_empty() && name[word.len()..].trim_start().starts_with('=') {
                        found.push(format!("an event handler on{word}="));
                    }
                }
            }
            _ => {}
        }
    }
    if !lower.contains("script-src 'none'") {
        found.push("no policy that forbids script".to_owned());
    }
    found
}

/// Whether a template's policy allows script from its own origin and WebAssembly only.
fn script_from_self_only(template: &str) -> Vec<String> {
    let Some(policy) = template
        .split("Content-Security-Policy\" content=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
    else {
        return vec!["no policy".to_owned()];
    };
    let mut found = Vec::new();
    let script = policy
        .split(';')
        .map(str::trim)
        .find(|part| part.starts_with("script-src"))
        .unwrap_or_default();
    let allowed: Vec<&str> = script.split_whitespace().skip(1).collect();
    for source in &allowed {
        if !["'self'", "'wasm-unsafe-eval'"].contains(source) {
            found.push(format!("script-src allows {source}"));
        }
    }
    if allowed.is_empty() {
        found.push("no script-src".to_owned());
    }
    let lower = template.to_ascii_lowercase();
    if lower.contains("<script>") || lower.contains("<script type=\"module\">") {
        found.push("an inline script".to_owned());
    }
    found
}

/// The guard of the pages: the bundle's page runs nothing and reaches nothing; the
/// verifier and the playground run only their own origin's script.
pub fn check_pages(
    record_pages: &[(String, String)],
    templates: &[(String, String)],
) -> Result<String, Vec<String>> {
    let mut problems = Vec::new();
    for (name, page) in record_pages {
        for found in scripted(page) {
            problems.push(format!("{name}: {found}"));
        }
    }
    for (name, template) in templates {
        for found in script_from_self_only(template) {
            problems.push(format!("{name}: {found}"));
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "🧱 pages: {} Akte pages run no script, {} templates run only their own",
            record_pages.len(),
            templates.len()
        ))
    } else {
        Err(problems)
    }
}

/// Pages by name.
pub type Pages = Vec<(String, String)>;

/// The pages the guard reads in the repository: the sample bundles' `record.html`, with
/// and without markup, and the two templates.
pub fn repository_pages(root: &Path) -> Result<(Pages, Pages), Vec<String>> {
    let photos = sample_photos(root)?;
    let mut pages = Vec::new();
    for markup in [false, true] {
        let bytes = fieldlink_core::demo::bundle(&photos, &Signing::development(), markup);
        let entries: BTreeMap<String, Vec<u8>> = bundle::unzip(&bytes)
            .ok_or_else(|| vec!["the sample bundle does not read".to_owned()])?
            .into_iter()
            .collect();
        let page = String::from_utf8(entries.get("record.html").cloned().unwrap_or_default())
            .unwrap_or_default();
        pages.push((format!("record.html (markup: {markup})"), page));
    }
    let mut templates = Vec::new();
    for name in [
        "site/templates/verify.html",
        "site/templates/playground.html",
    ] {
        let text = std::fs::read_to_string(root.join(name))
            .map_err(|_| vec![format!("{name}: not readable")])?;
        templates.push((name.to_owned(), text));
    }
    Ok((pages, templates))
}

/// The versions of a package in a lock file.
#[cfg(test)]
pub fn locked_versions(lock: &str, package: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut name = None;
    for line in lock.lines() {
        if line == "[[package]]" {
            name = None;
        } else if let Some(value) = line.strip_prefix("name = ") {
            name = Some(value.trim_matches('"').to_owned());
        } else if let Some(value) = line.strip_prefix("version = ")
            && name.as_deref() == Some(package)
        {
            out.push(value.trim_matches('"').to_owned());
        }
    }
    out
}

/// Writes the parity fixtures into `dir`: twenty-two bundles, valid and invalid, each with
/// the published keys it is checked against (`{n}.keys`) and the native verdict
/// (`{n}.json`), for the run that compares the WebAssembly module's verdicts.
#[allow(
    clippy::too_many_lines,
    reason = "one bundle per case, each named in turn"
)]
pub fn parity_bundles(root: &Path, dir: &Path) -> Result<String, Vec<String>> {
    let photos = sample_photos(root)?;
    let dev = fieldlink_core::demo::bundle(&photos, &Signing::development(), false);
    let test_key = Signing::from_seed(&[42; 32]);
    let tested = fieldlink_core::demo::bundle(&photos, &test_key, false);
    let public = fieldlink_core::keys::base64url::encode(&test_key.public_key());
    let document = |until: &str| {
        format!(
            "{{\"keys\":[{{\"kid\":\"{}\",\"alg\":\"Ed25519\",\"public_key\":\"{public}\",\"valid_from\":\"2026-01-01\",\"valid_until\":{until},\"development\":false}}]}}",
            test_key.kid()
        )
    };
    let entries = bundle::unzip(&dev).ok_or_else(|| vec!["the sample does not read".to_owned()])?;
    let pack = |files: &[(String, Vec<u8>)]| {
        let list: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        bundle::zip_entries(&list)
    };
    let changed = |name: &str| {
        let mut copy = dev.clone();
        let data = &entries
            .iter()
            .find(|(n, _)| n.starts_with(name))
            .map(|(_, d)| d.clone())
            .unwrap_or_default();
        let probe = &data[data.len() / 2..(data.len() / 2 + 8).min(data.len())];
        if let Some(at) = copy.windows(probe.len()).position(|w| w == probe) {
            copy[at + 1] ^= 1;
        }
        copy
    };
    let byte = |at: usize| {
        let mut copy = dev.clone();
        let at = at.min(copy.len() - 1);
        copy[at] ^= 0x10;
        copy
    };
    // A new manifest over `files`, signed with the development key: what someone
    // holding the key could make.
    let resign = |mut files: Vec<(String, Vec<u8>)>| {
        let original = entries
            .iter()
            .find(|(n, _)| n == "manifest.json")
            .map(|(_, d)| d.clone())
            .unwrap_or_default();
        files.retain(|(n, _)| n != "manifest.json" && n != "signature.json");
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut manifest: serde_json::Value = serde_json::from_slice(&original).unwrap_or_default();
        manifest["files"] = files
            .iter()
            .map(|(path, data)| {
                serde_json::json!({ "bytes": data.len(), "path": path,
                    "sha256": fieldlink_core::keys::hex(&Sha256::digest(data)) })
            })
            .collect();
        let text = fieldlink_core::canonical::write(&manifest).into_bytes();
        let key = Signing::development();
        let signature =
            fieldlink_core::keys::base64url::encode(&key.sign(&bundle::signed_message(&text)));
        let signature = fieldlink_core::canonical::write(&serde_json::json!({
            "alg": "Ed25519", "kid": key.kid(), "signature": signature
        }));
        files.push(("manifest.json".to_owned(), text));
        files.push(("signature.json".to_owned(), signature.into_bytes()));
        files.sort_by(|a, b| a.0.cmp(&b.0));
        pack(&files)
    };
    let len = dev.len();
    let cases: Vec<(&str, Vec<u8>, String)> = vec![
        (
            "file-added-resigned",
            {
                let mut files = entries.clone();
                files.push(("zzz.txt".to_owned(), b"x".to_vec()));
                resign(files)
            },
            String::new(),
        ),
        (
            "only-manifest-resigned",
            resign(
                entries
                    .iter()
                    .filter(|(n, _)| n == "manifest.json")
                    .cloned()
                    .collect(),
            ),
            String::new(),
        ),
        ("valid-development", dev.clone(), String::new()),
        ("valid-none", tested.clone(), String::new()),
        ("valid-trusted", tested.clone(), document("null")),
        (
            "valid-fingerprint",
            tested.clone(),
            fieldlink_core::keys::grouped(test_key.kid()),
        ),
        (
            "valid-unknown",
            tested.clone(),
            fieldlink_core::keys::grouped(Signing::from_seed(&[7; 32]).kid()),
        ),
        ("valid-retired", tested.clone(), document("\"2026-12-01\"")),
        ("development-pasted", dev.clone(), document("null")),
        ("photo-changed", changed("photos/"), String::new()),
        ("result-changed", changed("results/"), String::new()),
        ("record-changed", changed("record.json"), String::new()),
        ("manifest-changed", changed("manifest.json"), String::new()),
        (
            "signature-changed",
            changed("signature.json"),
            String::new(),
        ),
        ("end-record-changed", byte(len - 10), String::new()),
        ("local-header-changed", byte(6), String::new()),
        ("no-archive", b"no archive".to_vec(), String::new()),
        ("empty", Vec::new(), String::new()),
        (
            "file-added",
            {
                let mut files = entries.clone();
                files.push(("zzz.txt".to_owned(), b"x".to_vec()));
                pack(&files)
            },
            String::new(),
        ),
        (
            "file-removed",
            pack(
                &entries
                    .iter()
                    .filter(|(n, _)| n != "record.html")
                    .cloned()
                    .collect::<Vec<_>>(),
            ),
            String::new(),
        ),
        (
            "bad-name",
            bundle::zip_entries(&[("../x", b"x")]),
            String::new(),
        ),
        (
            "duplicate",
            {
                let mut files = entries.clone();
                files.push(entries[0].clone());
                pack(&files)
            },
            String::new(),
        ),
    ];
    for (index, (name, bytes, keys)) in cases.iter().enumerate() {
        let stem = dir.join(format!("{index:02}-{name}"));
        let verdict = bundle::verify_text(bytes, keys).to_json();
        let write = |ext: &str, data: &[u8]| {
            std::fs::write(stem.with_extension(ext), data)
                .map_err(|_| vec![format!("{name}: not writable")])
        };
        write("zip", bytes)?;
        write("keys", keys.as_bytes())?;
        write("json", verdict.as_bytes())?;
    }
    Ok(format!(
        "⚖️ {} parity bundles in {}",
        cases.len(),
        dir.display()
    ))
}
