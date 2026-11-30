//! The fieldlink decisions behind a five-function C ABI: JSON in, JSON out.
//!
//! | Export | Takes | Returns |
//! |---|---|---|
//! | `fl_alloc(len)` | a number of bytes | a buffer's pointer; null if memory is exhausted |
//! | `fl_free(ptr, len)` | a buffer from `fl_alloc`, `fl_call` or `fl_measure` | nothing |
//! | `fl_call(ptr, len)` | a UTF-8 JSON request | the JSON response, packed |
//! | `fl_measure(ptr, len, width, height)` | RGBA pixels, four bytes each | the JSON measure, packed |
//! | `fl_verify(bundle_ptr, bundle_len, keys_ptr, keys_len)` | an Akte bundle and the published keys as UTF-8 text, which may be empty | the JSON verdict, packed |
//!
//! A packed result holds the response's pointer in the high 32 bits and its length
//! in the low 32 bits; 0 means memory is exhausted. The host reads the response and
//! releases both buffers with `fl_free`.
//!
//! `fl_call` answers `compile`, `eligible`, `complete`, `validate-opaque` (device
//! envelope), `measure` (luminance as base64) and `verify` (a bundle as base64). `fl_measure` and
//! `fl_verify` exist beside it because a camera frame and a bundle of 20 MB are too
//! large for JSON: they answer the same bytes as the requests `measure` and `verify`
//! give for the same input.
//!
//! Everything that decides lives in the safe functions [`call`], [`measure_rgba`] and
//! [`verify`].

// The three exports are the only unsafe code; each allows it where it stands.
#![deny(unsafe_code)]

use base64::Engine as _;

use fieldlink_core::explain::Input;
use fieldlink_core::photo;
use fieldlink_core::{
    Catalog, CompileError, Date, Evidence, Id, JobFacts, NachweisKind, Parties, Refusal,
    Requirement, SourceFile, Step, Version, compile, complete, eligible,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Compile {
        files: Vec<SourceFile>,
    },
    Eligible {
        files: Vec<SourceFile>,
        job: String,
        parties: Value,
        on: String,
        person: bool,
    },
    Complete {
        files: Vec<SourceFile>,
        job: String,
        facts: Value,
        evidence: Value,
    },
    #[serde(rename = "validate-opaque")]
    ValidateOpaque {
        value: String,
    },
    Measure {
        width: u32,
        height: u32,
        /// One byte of luminance per pixel, row by row, as standard base64.
        luma: String,
    },
    Verify {
        /// The bundle's bytes as standard base64.
        bundle: String,
        /// The published keys as text, if any were given.
        keys: Option<String>,
    },
}

/// Why a request has no answer.
enum Stop {
    Errors(Vec<CompileError>),
    Refused(Refusal),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

#[derive(Serialize)]
struct Errors {
    errors: Vec<CompileError>,
}

#[derive(Serialize)]
struct Refused {
    refused: Refusal,
}

#[derive(Serialize)]
struct Compiled<'a> {
    ok: Summary<'a>,
}

#[derive(Serialize)]
struct Summary<'a> {
    name: &'a str,
    version: &'a Version,
    jobs: Vec<Job<'a>>,
    nachweis_kinds: Vec<&'a NachweisKind>,
}

#[derive(Serialize)]
struct Job<'a> {
    id: &'a Id,
    name: &'a str,
    requires_firm: &'a [Requirement],
    requires_person: &'a [Requirement],
    steps: &'a [Step],
}

fn json(value: &impl Serialize) -> String {
    // Serialising these types cannot fail: every map key is a string.
    serde_json::to_string(value).unwrap_or_default()
}

fn load(files: &[SourceFile]) -> Result<Catalog, Stop> {
    compile(files).map_err(Stop::Errors)
}

fn job_id(job: &str) -> Result<Id, Refusal> {
    Id::parse(job).map_err(|_| Refusal::unknown_job(job))
}

fn answer(request: Request) -> Result<String, Stop> {
    match request {
        Request::Compile { files } => {
            let catalog = load(&files)?;
            Ok(json(&Compiled {
                ok: Summary {
                    name: catalog.name(),
                    version: catalog.version(),
                    jobs: catalog
                        .jobs()
                        .values()
                        .map(|job| Job {
                            id: &job.id,
                            name: &job.name,
                            requires_firm: &job.requires_firm,
                            requires_person: &job.requires_person,
                            steps: &job.steps,
                        })
                        .collect(),
                    nachweis_kinds: catalog.nachweis_kinds().values().collect(),
                },
            }))
        }
        Request::Eligible {
            files,
            job,
            parties,
            on,
            person,
        } => {
            let catalog = load(&files)?;
            let job = job_id(&job)?;
            let on = Date::parse(&on).map_err(|_| Refusal::unreadable(Input::Date))?;
            let parties = Parties::from_json(&parties.to_string())?;
            let person = parties.person_if(person)?;
            Ok(json(&eligible(&catalog, &job, &parties.firm, person, on)?))
        }
        Request::Complete {
            files,
            job,
            facts,
            evidence,
        } => {
            let catalog = load(&files)?;
            let job = job_id(&job)?;
            let facts = JobFacts::from_json(&facts.to_string())?;
            let evidence = Evidence::from_json(&evidence.to_string())?;
            Ok(json(&complete(&catalog, &job, &facts, &evidence)?))
        }
        Request::ValidateOpaque { value } => {
            Ok(json(&fieldlink_core::catalog::valid_opaque(&value)))
        }
        Request::Measure {
            width,
            height,
            luma,
        } => {
            let luma = base64::engine::general_purpose::STANDARD
                .decode(luma)
                .map_err(|_| Refusal::unreadable(Input::Request))?;
            Ok(json(&photo::measure(&luma, width, height)?))
        }
        Request::Verify { bundle, keys } => {
            let bundle = base64::engine::general_purpose::STANDARD
                .decode(bundle)
                .map_err(|_| Refusal::unreadable(Input::Request))?;
            Ok(verify(&bundle, keys.as_deref().unwrap_or_default()))
        }
    }
}

/// Verifies an Akte bundle against the published keys given as text (a keys
/// document, a fingerprint, a public key, or nothing) and returns the JSON verdict.
/// No input panics.
pub fn verify(bundle: &[u8], keys: &str) -> String {
    fieldlink_core::bundle::verify_text(bundle, keys).to_json()
}

/// Measures RGBA pixels of `width`×`height` and returns the JSON response: the
/// measure, or `{"refused": {…}}` for pixels that are not four bytes each or a size
/// outside the limits. No input panics.
pub fn measure_rgba(rgba: &[u8], width: u32, height: u32) -> String {
    let pixels = u64::from(width) * u64::from(height);
    let result = if u64::try_from(rgba.len()).ok() == pixels.checked_mul(4) {
        photo::measure(&photo::luma_from_rgba(rgba), width, height)
    } else {
        // The size is judged first, so that a picture too large says so.
        photo::check_size(width, height).and(Err(Refusal::photo_length()))
    };
    match result {
        Ok(measure) => json(&measure),
        Err(refused) => json(&Refused { refused }),
    }
}

/// Runs one JSON request and returns the JSON response.
///
/// The response is the answer, `{"errors": […]}` for a catalogue that does not
/// compile, or `{"refused": {…}}` for input that is not well-formed, including a
/// request that is not JSON or names an unknown `op`. No input panics.
pub fn call(request: &str) -> String {
    let result = serde_json::from_str::<Request>(request)
        .map_err(|_| Stop::Refused(Refusal::unreadable(Input::Request)))
        .and_then(answer);
    match result {
        Ok(response) => response,
        Err(Stop::Errors(errors)) => json(&Errors { errors }),
        Err(Stop::Refused(refused)) => json(&Refused { refused }),
    }
}

/// The exported functions. Pointers and lengths are 32 bit in WebAssembly, which the
/// packing of `fl_call`'s result relies on.
#[cfg(target_arch = "wasm32")]
mod abi {
    use std::alloc::{Layout, alloc, dealloc};

    /// Reserves `len` bytes and returns the pointer: dangling for no bytes, null if
    /// memory is exhausted.
    // SAFETY: exporting the symbol is sound because no other `fl_alloc` is linked
    // into the module.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "C" fn fl_alloc(len: usize) -> *mut u8 {
        if len == 0 {
            return std::ptr::NonNull::dangling().as_ptr();
        }
        let Ok(layout) = Layout::array::<u8>(len) else {
            return std::ptr::null_mut();
        };
        // SAFETY: `layout` has a non-zero size, which is all `alloc` requires.
        unsafe { alloc(layout) }
    }

    /// Releases a buffer of `len` bytes that `fl_alloc` or `fl_call` returned.
    ///
    /// # Safety
    ///
    /// `ptr` came from `fl_alloc(len)` or from `fl_call` with this `len`, and has not
    /// been released before.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn fl_free(ptr: *mut u8, len: usize) {
        if ptr.is_null() || len == 0 {
            return;
        }
        if let Ok(layout) = Layout::array::<u8>(len) {
            // SAFETY: by the caller's contract `ptr` was allocated in `fl_alloc`
            // with exactly this layout and is released once.
            unsafe { dealloc(ptr, layout) };
        }
    }

    /// Runs the request in `ptr[..len]`; returns the response's pointer in the high
    /// 32 bits and its length in the low 32 bits, or 0 if memory is exhausted.
    ///
    /// # Safety
    ///
    /// `ptr` points at `len` initialised bytes that are not written to during the
    /// call, as a buffer from `fl_alloc(len)` that the host has filled does.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn fl_call(ptr: *const u8, len: usize) -> u64 {
        let request = if ptr.is_null() || len == 0 {
            &[][..]
        } else {
            // SAFETY: by the caller's contract `ptr[..len]` is initialised, lives
            // for the call and is not written to meanwhile.
            unsafe { std::slice::from_raw_parts(ptr, len) }
        };
        // Bytes that are not UTF-8 are no request; the empty request is refused.
        hand_over(&super::call(
            std::str::from_utf8(request).unwrap_or_default(),
        ))
    }

    /// Measures the RGBA pixels in `ptr[..len]`, four bytes each and `width`×`height`
    /// of them; returns the response packed as `fl_call` does.
    ///
    /// # Safety
    ///
    /// As for `fl_call`.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn fl_measure(
        ptr: *const u8,
        len: usize,
        width: u32,
        height: u32,
    ) -> u64 {
        let rgba = if ptr.is_null() || len == 0 {
            &[][..]
        } else {
            // SAFETY: by the caller's contract `ptr[..len]` is initialised, lives
            // for the call and is not written to meanwhile.
            unsafe { std::slice::from_raw_parts(ptr, len) }
        };
        hand_over(&super::measure_rgba(rgba, width, height))
    }

    /// Verifies the bundle in `bundle_ptr[..bundle_len]` against the keys text in
    /// `keys_ptr[..keys_len]`; returns the verdict packed as `fl_call` does.
    ///
    /// # Safety
    ///
    /// As for `fl_call`, for both buffers.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn fl_verify(
        bundle_ptr: *const u8,
        bundle_len: usize,
        keys_ptr: *const u8,
        keys_len: usize,
    ) -> u64 {
        let read = |ptr: *const u8, len: usize| {
            if ptr.is_null() || len == 0 {
                &[][..]
            } else {
                // SAFETY: by the caller's contract `ptr[..len]` is initialised, lives
                // for the call and is not written to meanwhile.
                unsafe { std::slice::from_raw_parts(ptr, len) }
            }
        };
        let bundle = read(bundle_ptr, bundle_len);
        // Keys that are not UTF-8 are keys that match nothing.
        let keys = std::str::from_utf8(read(keys_ptr, keys_len)).unwrap_or("\u{fffd}");
        hand_over(&super::verify(bundle, keys))
    }

    /// Copies a response into a buffer of its own and packs pointer and length.
    #[allow(unsafe_code)]
    fn hand_over(response: &str) -> u64 {
        let out = fl_alloc(response.len());
        if out.is_null() {
            return 0;
        }
        // SAFETY: `out` is a fresh buffer of `response.len()` bytes, so both ranges
        // are valid and do not overlap.
        unsafe { std::ptr::copy_nonoverlapping(response.as_ptr(), out, response.len()) };
        ((out as u64) << 32) | response.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::{call, measure_rgba, verify};
    use base64::Engine as _;
    use serde_json::{Value, json};

    const CATALOG: &str = include_str!("../../../catalog/example-msb/catalog.toml");
    const JOB: &str = include_str!("../../../catalog/example-msb/jobs/zaehlerwechsel.toml");
    const PARTIES: &str = include_str!("../../../catalog/example-msb/parties.json");
    const FACTS: &str = include_str!("../../../catalog/example-msb/facts.json");
    const EVIDENCE: &str = include_str!("../../../catalog/example-msb/evidence.json");

    fn files() -> Value {
        json!([
            { "path": "catalog.toml", "text": CATALOG },
            { "path": "jobs/zaehlerwechsel.toml", "text": JOB },
        ])
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn ask(request: &Value) -> Value {
        parsed(&call(&request.to_string()))
    }

    #[test]
    fn compile_lists_job_types_with_their_steps() {
        let response = ask(&json!({ "op": "compile", "files": files() }));
        let ok = &response["ok"];
        assert_eq!(ok["name"], "Beispielkatalog Messstellenbetrieb");
        assert!(ok["version"].as_str().unwrap().starts_with("sha256:"));
        let job = &ok["jobs"][0];
        assert_eq!(job["id"], "zaehlerwechsel");
        assert_eq!(job["requires_firm"][0]["scope"], "elektrotechniker");
        assert_eq!(
            job["steps"][0]["captures"][0],
            json!({ "id": "old-serial", "label": "Zählernummer scannen", "kind": "scan",
                    "expect": "device.serial", "fills": "old.serial" })
        );
        assert_eq!(ok["nachweis_kinds"][2]["id"], "installateurverzeichnis");
        assert_eq!(ok["nachweis_kinds"][2]["rule"], "DE-NAV-13-2");
    }

    #[test]
    fn a_catalogue_that_does_not_compile_answers_with_its_errors() {
        let response = ask(&json!({
            "op": "compile",
            "files": [{ "path": "catalog.toml", "text": "[catalogue]\nname = \"x\"\npirce = 1\n" }],
        }));
        let error = &response["errors"][0];
        assert_eq!(error["file"], "catalog.toml");
        assert_eq!(error["line"], 3);
        assert_eq!(error["code"], "unknown-key");
    }

    #[test]
    fn eligible_answers_yes_and_no_with_the_reason() {
        let mut request = json!({
            "op": "eligible", "files": files(), "job": "zaehlerwechsel",
            "parties": parsed(PARTIES), "on": "2027-01-12", "person": true,
        });
        assert_eq!(ask(&request)["eligible"], true);
        request["on"] = json!("2028-01-12");
        let answer = ask(&request);
        assert_eq!(answer["eligible"], false);
        assert_eq!(answer["reasons"][0]["code"], "nachweis-expired");
    }

    #[test]
    fn complete_answers_for_the_sample_visit_and_for_an_empty_one() {
        let mut request = json!({
            "op": "complete", "files": files(), "job": "zaehlerwechsel",
            "facts": parsed(FACTS), "evidence": parsed(EVIDENCE),
        });
        assert_eq!(ask(&request)["complete"], true);
        request["evidence"] = json!({ "captures": {} });
        let answer = ask(&request);
        assert_eq!(answer["complete"], false);
        assert_eq!(answer["items"].as_array().unwrap().len(), 7);
    }

    fn stripes(width: u32, height: u32) -> Vec<u8> {
        (0..width * height)
            .map(|i| {
                if (i % width / 8).is_multiple_of(2) {
                    220
                } else {
                    30
                }
            })
            .collect()
    }

    #[test]
    fn measure_answers_the_same_for_luminance_and_for_grey_pixels() {
        let luma = stripes(640, 480);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&luma);
        let request = json!({ "op": "measure", "width": 640, "height": 480, "luma": encoded });
        let from_luma = call(&request.to_string());
        let answer = parsed(&from_luma);
        assert!(answer["sharpness"].as_u64().unwrap() > 1_000, "{answer}");
        assert_eq!(answer["brightness"], 125);
        assert_eq!(answer.as_object().unwrap().len(), 2);
        // A grey pixel's luminance is its value, so both paths see one picture.
        let rgba: Vec<u8> = luma.iter().flat_map(|l| [*l, *l, *l, 255]).collect();
        assert_eq!(measure_rgba(&rgba, 640, 480), from_luma);
    }

    #[test]
    fn pixels_that_do_not_fit_are_refused_not_trapped() {
        let refused = |text: String| parsed(&text)["refused"]["code"].clone();
        assert_eq!(refused(measure_rgba(&[], 0, 0)), "invalid-input");
        assert_eq!(refused(measure_rgba(&[0; 16], 2, 2)), "invalid-input");
        assert_eq!(refused(measure_rgba(&[0; 15], 640, 480)), "invalid-input");
        assert_eq!(refused(measure_rgba(&[], 5_000, 10)), "limit-photo-side");
        assert_eq!(
            refused(measure_rgba(&[], u32::MAX, u32::MAX)),
            "limit-photo-side"
        );
        let request = |luma: &str, width: u32| {
            call(
                &json!({ "op": "measure", "width": width, "height": 300, "luma": luma })
                    .to_string(),
            )
        };
        assert_eq!(refused(request("not base64!", 300)), "invalid-input");
        assert_eq!(refused(request("AAAA", 300)), "invalid-input");
        assert_eq!(refused(request("", 4_097)), "limit-photo-side");
    }

    #[test]
    fn malformed_requests_are_refused_not_trapped() {
        let no_person = json!({
            "op": "eligible", "files": files(), "job": "zaehlerwechsel",
            "parties": { "firm": { "name": "F" } }, "on": "2027-01-12", "person": true,
        });
        let bad_date = json!({
            "op": "eligible", "files": files(), "job": "zaehlerwechsel",
            "parties": parsed(PARTIES), "on": "2027-02-30", "person": false,
        });
        let unknown_job = json!({
            "op": "complete", "files": files(), "job": "Nope!",
            "facts": parsed(FACTS), "evidence": parsed(EVIDENCE),
        });
        // A register states its unit; a bare code is not one.
        let bare_registers = json!({
            "op": "complete", "files": files(), "job": "zaehlerwechsel",
            "facts": { "registers": ["1.8.1", "1.8.2"] }, "evidence": parsed(EVIDENCE),
        });
        let nested = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        for (request, code) in [
            (String::new(), "invalid-input"),
            ("not json".to_owned(), "invalid-input"),
            ("{}".to_owned(), "invalid-input"),
            (r#"{"op":"delete","files":[]}"#.to_owned(), "invalid-input"),
            (
                r#"{"op":"compile","files":[],"extra":1}"#.to_owned(),
                "invalid-input",
            ),
            (nested, "invalid-input"),
            (no_person.to_string(), "invalid-input"),
            (bad_date.to_string(), "invalid-input"),
            (unknown_job.to_string(), "unknown-job"),
            (bare_registers.to_string(), "invalid-input"),
        ] {
            let response = parsed(&call(&request));
            assert_eq!(response["refused"]["code"], code, "{response}");
            assert!(!response["refused"]["sentence"].as_str().unwrap().is_empty());
        }
    }

    #[test]
    fn verify_answers_the_same_through_json_and_the_bundle_export() {
        let key = fieldlink_core::keys::Signing::development();
        let bundle = fieldlink_core::demo::bundle(&[vec![0xff, 0xd8, 0xff, 0xd9]], &key, false);
        let direct = verify(&bundle, "");
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bundle);
        assert_eq!(
            call(&json!({ "op": "verify", "bundle": encoded, "keys": null }).to_string()),
            direct
        );
        let verdict: Value = serde_json::from_str(&direct).unwrap();
        assert_eq!(verdict["valid"], true);
        assert_eq!(verdict["trust"], "development");
        let broken: Value = serde_json::from_str(&verify(b"no zip", "")).unwrap();
        assert_eq!(broken["valid"], false);
        assert!(call("{\"op\":\"verify\",\"bundle\":\"%%%\",\"keys\":null}").contains("refused"));
    }
}
