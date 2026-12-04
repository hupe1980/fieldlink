//! The record as one signed file (`fieldlink-record/1`), and its verification.
//!
//! A ZIP archive of stored entries only, written and read here: equal facts and instant
//! give equal bytes, and the reader is total, bounded and linear in its input, so the
//! same function checks a bundle natively, in the command line and in a browser.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::canonical;
use crate::explain;
use crate::job::Timestamp;
use crate::keys::{self, Keys, Sign, base64url};
use crate::record::{self, JobRecord};

/// The format of a bundle.
pub const FORMAT: &str = "fieldlink-record/1";
/// Most bytes of a bundle.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Most entries of a bundle.
pub const MAX_ENTRIES: usize = 256;
/// Most bytes of an entry's name.
pub const MAX_NAME: usize = 200;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// 1980-01-01 in MS-DOS form; the time is 00:00.
const DOS_DATE: u16 = (1 << 5) | 1;

/// What a bundle is made of besides the record.
#[derive(Debug, Clone, Default)]
pub struct BundleFiles {
    /// The stored result documents by digest, oldest first.
    pub results: Vec<(String, Vec<u8>)>,
    /// The stored photos by digest: those of the latest result and of failed visits.
    pub photos: Vec<(String, Vec<u8>)>,
    /// `statement-line.json`.
    pub line: Value,
}

/// A bundle that would exceed its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooLarge {
    /// The German sentence.
    pub sentence: String,
}

/// The CRC-32 of ZIP (IEEE 802.3, reflected).
pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0_u32; 256];
        let mut n = 0_u32;
        while n < 256 {
            let mut c = n;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[n as usize] = c;
            n += 1;
        }
        table
    };
    let mut crc = 0xffff_ffff_u32;
    for byte in bytes {
        crc = TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn sha256_hex(bytes: &[u8]) -> String {
    keys::hex(&Sha256::digest(bytes))
}

/// Writes `entries`, sorted by name, as a ZIP archive of stored entries.
pub fn zip(entries: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let list: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    zip_entries(&list)
}

/// Writes `entries` in the order given as a ZIP archive of stored entries.
pub fn zip_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
        let crc = crc32(data);
        let fields = |buf: &mut Vec<u8>| {
            buf.extend_from_slice(&10_u16.to_le_bytes()); // version needed
            buf.extend_from_slice(&0_u16.to_le_bytes()); // flags
            buf.extend_from_slice(&0_u16.to_le_bytes()); // stored
            buf.extend_from_slice(&0_u16.to_le_bytes()); // 00:00
            buf.extend_from_slice(&DOS_DATE.to_le_bytes());
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&name_len.to_le_bytes());
            buf.extend_from_slice(&0_u16.to_le_bytes()); // extra
        };
        out.extend_from_slice(&LOCAL.to_le_bytes());
        fields(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&CENTRAL.to_le_bytes());
        central.extend_from_slice(&10_u16.to_le_bytes()); // made by: MS-DOS, 1.0
        fields(&mut central);
        central.extend_from_slice(&0_u16.to_le_bytes()); // comment
        central.extend_from_slice(&0_u16.to_le_bytes()); // disk
        central.extend_from_slice(&0_u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0_u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    let cd_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let cd_size = u32::try_from(central.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&central);
    out.extend_from_slice(&END.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

/// The manifest of `entries` (without `manifest.json` and `signature.json`).
fn manifest(
    record: &JobRecord,
    entries: &BTreeMap<String, Vec<u8>>,
    key: &dyn Sign,
    created_at: &str,
    source: &str,
) -> String {
    let files: Vec<Value> = entries
        .iter()
        .map(
            |(path, data)| json!({ "bytes": data.len(), "path": path, "sha256": sha256_hex(data) }),
        )
        .collect();
    canonical::write(&json!({
        "created_at": created_at,
        "development": key.is_development(),
        "files": files,
        "format": FORMAT,
        "job": { "id": record.job.id, "reference": record.job.reference, "type": record.job.job_type },
        "key": { "alg": "Ed25519", "kid": key.kid(), "public_key": base64url::encode(&key.public_key()) },
        "source": source,
    }))
}

/// What the signature of a bundle is over: the format line and the manifest.
pub fn signed_message(manifest: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(FORMAT.len() + 1 + manifest.len());
    message.extend_from_slice(FORMAT.as_bytes());
    message.push(b'\n');
    message.extend_from_slice(manifest);
    message
}

/// The bundle of `record` (built for [`record::View::Bundle`]) and `files`, signed by `key`
/// at `created_at` (RFC 3339 UTC) for the deployment `source`.
pub fn write(
    record: &JobRecord,
    files: BundleFiles,
    key: &dyn Sign,
    created_at: &str,
    source: &str,
) -> Result<Vec<u8>, TooLarge> {
    Ok(zip(&entries(record, files, key, created_at, source)?))
}

/// The entries of a bundle by name, the given bytes moved in, not copied.
fn entries(
    record: &JobRecord,
    files: BundleFiles,
    key: &dyn Sign,
    created_at: &str,
    source: &str,
) -> Result<BTreeMap<String, Vec<u8>>, TooLarge> {
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let data = serde_json::to_value(record).unwrap_or(Value::Null);
    entries.insert("record.html".to_owned(), record::html(record).into_bytes());
    entries.insert(
        "record.json".to_owned(),
        canonical::write(&data).into_bytes(),
    );
    // The bytes move into the entries: a bundle of 64 MB is held once, then zipped.
    let BundleFiles {
        results,
        photos,
        line,
    } = files;
    for (digest, bytes) in photos {
        if let Some(path) = record::photo_path(&digest) {
            entries.insert(path, bytes);
        }
    }
    for (index, (digest, bytes)) in results.into_iter().enumerate() {
        let hex = digest.strip_prefix("sha256:").unwrap_or(&digest);
        entries.insert(format!("results/{}-sha256-{hex}.json", index + 1), bytes);
    }
    entries.insert(
        "statement-line.json".to_owned(),
        canonical::write(&line).into_bytes(),
    );
    let too_large = || TooLarge {
        sentence: explain::bundle_too_large(),
    };
    if entries.len() + 2 > MAX_ENTRIES {
        return Err(too_large());
    }
    let manifest = manifest(record, &entries, key, created_at, source);
    let signature = key.sign(&signed_message(manifest.as_bytes()));
    let signature = canonical::write(&json!({
        "alg": "Ed25519",
        "kid": key.kid(),
        "signature": base64url::encode(&signature),
    }));
    entries.insert("manifest.json".to_owned(), manifest.into_bytes());
    entries.insert("signature.json".to_owned(), signature.into_bytes());
    let content: usize = entries
        .iter()
        .map(|(name, data)| 2 * name.len() + data.len() + 76)
        .sum();
    if content + 22 > MAX_BYTES {
        return Err(too_large());
    }
    Ok(entries)
}

// ── Reading ──────────────────────────────────────────────────────────────────

/// Why the archive as a whole is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    TooLarge,
    NotABundle,
    TooManyEntries,
    BadStructure,
}

/// One entry as the archive holds it.
struct Entry<'a> {
    name: &'a [u8],
    method: u16,
    crc: u32,
    data: &'a [u8],
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn read(bytes: &[u8]) -> Result<Vec<Entry<'_>>, Fault> {
    if bytes.len() > MAX_BYTES {
        return Err(Fault::TooLarge);
    }
    let len = bytes.len();
    let Some(end) = len.checked_sub(22) else {
        return Err(Fault::NotABundle);
    };
    if u32_at(bytes, end) != Some(END) {
        return Err(Fault::NotABundle);
    }
    let field = |at: usize| u16_at(bytes, end + at).ok_or(Fault::BadStructure);
    let total = usize::from(field(10)?);
    if total > MAX_ENTRIES {
        return Err(Fault::TooManyEntries);
    }
    let cd_size = u32_at(bytes, end + 12).ok_or(Fault::BadStructure)? as usize;
    let cd_offset = u32_at(bytes, end + 16).ok_or(Fault::BadStructure)? as usize;
    if field(4)? != 0
        || field(6)? != 0
        || usize::from(field(8)?) != total
        || field(20)? != 0
        || cd_offset.checked_add(cd_size) != Some(end)
    {
        return Err(Fault::BadStructure);
    }
    let mut entries = Vec::with_capacity(total);
    let mut at = cd_offset;
    let mut next_local = 0_usize;
    for _ in 0..total {
        let c = |offset: usize| u16_at(bytes, at + offset).ok_or(Fault::BadStructure);
        let w = |offset: usize| u32_at(bytes, at + offset).ok_or(Fault::BadStructure);
        if w(0)? != CENTRAL {
            return Err(Fault::BadStructure);
        }
        let (flags, method, time, date) = (c(8)?, c(10)?, c(12)?, c(14)?);
        let (crc, csize, usize_) = (w(16)?, w(20)? as usize, w(24)? as usize);
        let (name_len, extra_len, comment_len) = (
            usize::from(c(28)?),
            usize::from(c(30)?),
            usize::from(c(32)?),
        );
        let local = w(42)? as usize;
        // Every field is fixed by the format, so no byte of a header can change unseen.
        let fixed = c(4)? == 10
            && c(6)? == 10
            && time == 0
            && date == DOS_DATE
            && c(36)? == 0
            && w(38)? == 0;
        if !fixed
            || extra_len != 0
            || comment_len != 0
            || c(34)? != 0
            || flags != 0
            || local != next_local
        {
            return Err(Fault::BadStructure);
        }
        let name_end = at
            .checked_add(46 + name_len)
            .filter(|e| *e <= end)
            .ok_or(Fault::BadStructure)?;
        let name = &bytes[at + 46..name_end];
        at = name_end;

        let l = |offset: usize| u16_at(bytes, local + offset).ok_or(Fault::BadStructure);
        let lw = |offset: usize| u32_at(bytes, local + offset).ok_or(Fault::BadStructure);
        let same = lw(0)? == LOCAL
            && l(4)? == 10
            && l(6)? == flags
            && l(8)? == method
            && l(10)? == time
            && l(12)? == date
            && lw(14)? == crc
            && lw(18)? as usize == csize
            && lw(22)? as usize == usize_
            && usize::from(l(26)?) == name_len
            && l(28)? == 0;
        if !same || (method == 0 && csize != usize_) {
            return Err(Fault::BadStructure);
        }
        let data_start = local + 30 + name_len;
        if bytes.get(local + 30..data_start) != Some(name) {
            return Err(Fault::BadStructure);
        }
        let data_end = data_start
            .checked_add(csize)
            .filter(|e| *e <= cd_offset)
            .ok_or(Fault::BadStructure)?;
        entries.push(Entry {
            name,
            method,
            crc,
            data: &bytes[data_start..data_end],
        });
        next_local = data_end;
    }
    if at != end || next_local != cd_offset {
        return Err(Fault::BadStructure);
    }
    Ok(entries)
}

/// The entries of a well-formed archive, in its order; none for anything else. For
/// tools and tests: [`verify`] is what judges a bundle.
pub fn unzip(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let entries = read(bytes).ok()?;
    Some(
        entries
            .into_iter()
            .map(|entry| {
                (
                    String::from_utf8_lossy(entry.name).into_owned(),
                    entry.data.to_vec(),
                )
            })
            .collect(),
    )
}

/// Whether `name` is allowed: ASCII `[a-z0-9._/-]`, relative, no empty or dot segment,
/// at most 200 bytes.
fn good_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'/' | b'-'))
        && name
            .split(|b| *b == b'/')
            .all(|segment| !segment.is_empty() && segment != b"." && segment != b"..")
}

/// One check of a verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// `archive`, `signature`, or a file's name.
    pub subject: String,
    /// `ok`, `skipped`, or the code of what failed.
    pub code: String,
    /// Whether it held; none when it could not run.
    pub ok: Option<bool>,
    /// The German sentence.
    pub sentence: String,
    /// The file's size, for a file that is in the archive.
    pub bytes: Option<u64>,
    rank: u8,
}

impl Check {
    fn pass(subject: &str, bytes: Option<u64>) -> Self {
        Self {
            subject: subject.to_owned(),
            code: "ok".to_owned(),
            ok: Some(true),
            sentence: explain::check_ok(subject),
            bytes,
            rank: 0,
        }
    }

    fn skip(subject: &str, bytes: Option<u64>) -> Self {
        Self {
            subject: subject.to_owned(),
            code: "skipped".to_owned(),
            ok: None,
            sentence: explain::check_skipped(subject),
            bytes,
            rank: 0,
        }
    }

    fn fail(subject: &str, code: &str, rank: u8, sentence: String, bytes: Option<u64>) -> Self {
        Self {
            subject: subject.to_owned(),
            code: code.to_owned(),
            ok: Some(false),
            sentence,
            bytes,
            rank,
        }
    }
}

/// The job a valid bundle is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictJob {
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub type_label: String,
}

/// The answer of a verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// Whether every check held.
    pub valid: bool,
    /// `trusted`, `unknown-key`, `none` or `development`; none when invalid.
    pub trust: Option<&'static str>,
    /// The German sentence.
    pub sentence: String,
    /// The signing key's fingerprint in groups of four.
    pub fingerprint: Option<String>,
    /// The signing key's fingerprint.
    pub kid: Option<String>,
    /// The instant the bundle states.
    pub created_at: Option<String>,
    /// The job.
    pub job: Option<VerdictJob>,
    /// Every check, in order.
    pub checks: Vec<Check>,
    /// The three answers of a valid bundle, as `record.json` states them.
    pub answers: Option<Value>,
}

impl Verdict {
    /// The verdict as JSON.
    pub fn to_json(&self) -> String {
        canonical::write(&self.to_value())
    }

    /// The verdict as a JSON value: `checks` with `subject`, `code`, `ok`, `sentence`
    /// and `bytes`; `job` with `reference`, `type` and `type_label`.
    pub fn to_value(&self) -> Value {
        let checks: Vec<Value> = self
            .checks
            .iter()
            .map(|check| {
                json!({ "subject": check.subject, "code": check.code, "ok": check.ok,
                        "sentence": check.sentence, "bytes": check.bytes })
            })
            .collect();
        let job = self.job.as_ref().map(|job| {
            json!({ "reference": job.reference, "type": job.job_type, "type_label": job.type_label })
        });
        json!({
            "valid": self.valid, "trust": self.trust, "sentence": self.sentence,
            "fingerprint": self.fingerprint, "kid": self.kid, "created_at": self.created_at,
            "job": job, "checks": checks, "answers": self.answers,
        })
    }
}

// Read from `Value` by hand: derived readers would double the verifier's share of
// the WebAssembly module.
struct ManifestFile {
    bytes: u64,
    path: String,
    sha256: String,
}

struct Manifest {
    created_at: String,
    files: Vec<ManifestFile>,
    reference: String,
    job_type: String,
    alg: String,
    kid: String,
    public_key: String,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

impl Manifest {
    fn read(value: &Value) -> Option<Self> {
        let files = value["files"]
            .as_array()
            .filter(|files| files.len() <= MAX_ENTRIES)?
            .iter()
            .map(|file| {
                Some(ManifestFile {
                    bytes: file["bytes"].as_u64()?,
                    path: text(&file["path"])?,
                    sha256: text(&file["sha256"])?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            created_at: text(&value["created_at"])?,
            files,
            reference: text(&value["job"]["reference"])?,
            job_type: text(&value["job"]["type"])?,
            alg: text(&value["key"]["alg"])?,
            kid: text(&value["key"]["kid"])?,
            public_key: text(&value["key"]["public_key"])?,
        })
    }
}

/// Whether a name's digest part, `photos/sha256-{hex}.jpg` or
/// `results/{n}-sha256-{hex}.json`, matches `sha256`; other names have none.
fn name_digest(path: &str) -> Option<&str> {
    if let Some(rest) = path.strip_prefix("photos/sha256-") {
        return Some(rest.strip_suffix(".jpg").unwrap_or(""));
    }
    let rest = path.strip_prefix("results/")?;
    let (_, hex) = rest.split_once("-sha256-")?;
    Some(hex.strip_suffix(".json").unwrap_or(""))
}

/// A map of at most a few hundred entries, searched in order. The verifier holds no
/// more than an archive's 256 entries, and a tree map's code would weigh more in the
/// WebAssembly module than the searching costs.
struct Small<V>(Vec<(String, V)>);

impl<V> Small<V> {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn get(&self, key: &str) -> Option<&V> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    fn remove(&mut self, key: &str) -> Option<V> {
        let at = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(at).1)
    }

    fn insert(&mut self, key: String, value: V) {
        if !self.contains_key(&key) {
            self.0.push((key, value));
        }
    }

    fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(k, _)| k)
    }
}

const MANIFEST: &str = "manifest.json";
const SIGNATURE: &str = "signature.json";
/// The files every bundle holds beside its manifest and signature.
const REQUIRED: [&str; 3] = ["record.html", "record.json", "statement-line.json"];

/// Whether `hex` is 64 lower-case hex digits.
fn is_digest(hex: &str) -> bool {
    hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether the format has a place for `path`: a required file, a photo
/// `photos/sha256-{hex}.jpg` or a result `results/{n}-sha256-{hex}.json`.
fn allowed(path: &str) -> bool {
    if REQUIRED.contains(&path) || path == MANIFEST || path == SIGNATURE {
        return true;
    }
    if let Some(hex) = path
        .strip_prefix("photos/sha256-")
        .and_then(|rest| rest.strip_suffix(".jpg"))
    {
        return is_digest(hex);
    }
    path.strip_prefix("results/")
        .and_then(|rest| rest.strip_suffix(".json"))
        .and_then(|rest| rest.split_once("-sha256-"))
        .is_some_and(|(n, hex)| {
            !n.is_empty()
                && !n.starts_with('0')
                && n.bytes().all(|b| b.is_ascii_digit())
                && is_digest(hex)
        })
}

/// Verifies a bundle against the keys a verifier was given: every check, the verdict
/// and, when valid, the job and its answers. Total: any input gives a verdict.
#[allow(
    clippy::too_many_lines,
    reason = "the checks in the order of the format"
)]
pub fn verify(bytes: &[u8], published: &Keys) -> Verdict {
    let mut checks = Vec::new();
    let entries = match read(bytes) {
        Ok(entries) => entries,
        Err(fault) => {
            let (code, rank) = match fault {
                Fault::TooLarge => ("too-large", 1),
                Fault::NotABundle => ("not-a-bundle", 2),
                Fault::TooManyEntries => ("too-many-entries", 3),
                Fault::BadStructure => ("bad-structure", 4),
            };
            checks.push(Check::fail(
                "archive",
                code,
                rank,
                explain::archive_fault(code),
                None,
            ));
            for subject in [MANIFEST, SIGNATURE, "signature"] {
                checks.push(Check::skip(subject, None));
            }
            return finish(checks, None, None, published, None);
        }
    };
    checks.push(Check::pass("archive", None));

    // Entry checks: name, method, uniqueness, CRC.
    let mut files: Small<&[u8]> = Small::new();
    let mut entry_failed: Small<Check> = Small::new();
    let mut seen: Vec<&[u8]> = Vec::new();
    let mut crc_bad: Vec<String> = Vec::new();
    for entry in &entries {
        let shown = String::from_utf8_lossy(entry.name).into_owned();
        let size = Some(entry.data.len() as u64);
        let fault = if entry.method != 0 {
            Some(("compressed", 5, explain::entry_compressed(&shown)))
        } else if !good_name(entry.name) {
            Some(("bad-name", 6, explain::entry_bad_name(&shown)))
        } else if seen.contains(&entry.name) {
            Some(("duplicate", 7, explain::entry_duplicate(&shown)))
        } else {
            // A wrong CRC is named after what the manifest says of the file: a changed
            // byte is a wrong digest first, the archive's own sum only when nothing
            // else tells.
            if crc32(entry.data) != entry.crc {
                crc_bad.push(shown.clone());
            }
            None
        };
        seen.push(entry.name);
        match fault {
            Some((code, rank, sentence)) => {
                let check = Check::fail(&shown, code, rank, sentence, size);
                files.remove(&shown);
                entry_failed.insert(shown, check);
            }
            None => {
                if !entry_failed.contains_key(&shown) {
                    files.insert(shown, entry.data);
                }
            }
        }
    }

    // The manifest.
    let mut manifest = None;
    let manifest_check = match files.get(MANIFEST) {
        None if entry_failed.contains_key(MANIFEST) => entry_failed.remove(MANIFEST),
        None => Some(Check::fail(
            MANIFEST,
            "missing",
            9,
            explain::manifest_fault("missing"),
            None,
        )),
        Some(data) => {
            let size = Some(data.len() as u64);
            let parsed: Option<Value> = serde_json::from_slice(data).ok();
            Some(match parsed {
                None => Check::fail(
                    MANIFEST,
                    "unreadable",
                    9,
                    explain::manifest_fault("unreadable"),
                    size,
                ),
                Some(value) if canonical::write(&value).as_bytes() != *data => Check::fail(
                    MANIFEST,
                    "not-canonical",
                    9,
                    explain::manifest_fault("not-canonical"),
                    size,
                ),
                Some(value) if value["format"] != FORMAT => Check::fail(
                    MANIFEST,
                    "wrong-format",
                    9,
                    explain::manifest_fault("wrong-format"),
                    size,
                ),
                Some(value) => match Manifest::read(&value) {
                    Some(parsed) => {
                        manifest = Some(parsed);
                        Check::pass(MANIFEST, size)
                    }
                    _ => Check::fail(
                        MANIFEST,
                        "unreadable",
                        9,
                        explain::manifest_fault("unreadable"),
                        size,
                    ),
                },
            })
        }
    };
    checks.extend(manifest_check.map(|check| crc_first(check, &crc_bad)));

    // The signature file.
    let mut signature = None;
    let signature_check = match files.get(SIGNATURE) {
        None if entry_failed.contains_key(SIGNATURE) => entry_failed.remove(SIGNATURE),
        None => Some(Check::fail(
            SIGNATURE,
            "missing",
            10,
            explain::signature_file_fault("missing"),
            None,
        )),
        Some(data) => {
            let size = Some(data.len() as u64);
            let parsed = serde_json::from_slice::<Value>(data)
                .ok()
                .filter(|file| file["alg"] == "Ed25519")
                .and_then(|file| {
                    let bytes = base64url::decode(file["signature"].as_str()?)?;
                    Some((
                        text(&file["kid"])?,
                        <[u8; 64]>::try_from(bytes.as_slice()).ok()?,
                    ))
                });
            Some(match parsed {
                Some(parsed) => {
                    signature = Some(parsed);
                    Check::pass(SIGNATURE, size)
                }
                None => Check::fail(
                    SIGNATURE,
                    "unreadable",
                    10,
                    explain::signature_file_fault("unreadable"),
                    size,
                ),
            })
        }
    };
    checks.extend(signature_check.map(|check| crc_first(check, &crc_bad)));

    // The signature over the manifest, by the manifest's key.
    let mut key = None;
    if let (Some(m), Some((kid, sig)), Some(data)) = (&manifest, &signature, files.get(MANIFEST)) {
        let public = base64url::decode(&m.public_key)
            .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok());
        let good = public.is_some_and(|public| {
            m.alg == "Ed25519"
                && keys::fingerprint(&public) == m.kid
                && kid == &m.kid
                && keys::verify(&public, &signed_message(data), sig)
        });
        if good {
            key = public.map(|public| (m.kid.clone(), public));
            checks.push(Check::pass("signature", None));
        } else {
            checks.push(Check::fail(
                "signature",
                "invalid",
                11,
                explain::signature_invalid(),
                None,
            ));
        }
    } else {
        checks.push(Check::skip("signature", None));
    }

    // The files: listed, present, of their size and digest, named by their content.
    let listed: Vec<&ManifestFile> = manifest
        .as_ref()
        .map(|m| m.files.iter().collect())
        .unwrap_or_default();
    let mut subjects: Vec<String> = files
        .keys()
        .filter(|name| *name != MANIFEST && *name != SIGNATURE)
        .cloned()
        .collect();
    subjects.extend(entry_failed.keys().cloned());
    subjects.extend(listed.iter().map(|file| file.path.clone()));
    subjects.extend(REQUIRED.iter().map(|name| (*name).to_owned()));
    subjects.sort_unstable();
    subjects.dedup();
    let mut record_value = None;
    for subject in subjects {
        if let Some(failed) = entry_failed.remove(&subject) {
            checks.push(failed);
            continue;
        }
        let data = files.get(&subject).copied();
        let size = data.map(|d| d.len() as u64);
        let entry = listed.iter().find(|file| file.path == subject);
        // The format's path table first: a file it has no place for, listed or not,
        // and a required one that is absent, listed or not.
        if manifest.is_some() && !allowed(&subject) {
            checks.push(Check::fail(
                &subject,
                "not-allowed",
                12,
                explain::file_not_allowed(&subject),
                size,
            ));
            continue;
        }
        let required = REQUIRED.contains(&subject.as_str());
        let check = match (data, manifest.as_ref(), entry) {
            (None, Some(_), None) if required => Check::fail(
                &subject,
                "missing",
                13,
                explain::file_missing(&subject),
                None,
            ),
            (Some(_), None, _) if crc_bad.contains(&subject) => {
                Check::fail(&subject, "crc", 8, explain::entry_crc(&subject), size)
            }
            (_, None, _) => Check::skip(&subject, size),
            (Some(_), Some(_), None) => Check::fail(
                &subject,
                "not-listed",
                12,
                explain::file_not_listed(&subject),
                size,
            ),
            (None, Some(_), Some(_)) => Check::fail(
                &subject,
                "missing",
                13,
                explain::file_missing(&subject),
                None,
            ),
            (None, Some(_), None) => Check::skip(&subject, None),
            (Some(data), Some(_), Some(entry)) => {
                let digest = sha256_hex(data);
                if entry.bytes != data.len() as u64 {
                    Check::fail(&subject, "size", 14, explain::file_size(&subject), size)
                } else if entry.sha256 != digest {
                    Check::fail(&subject, "digest", 14, explain::file_digest(&subject), size)
                } else if crc_bad.contains(&subject) {
                    Check::fail(&subject, "crc", 8, explain::entry_crc(&subject), size)
                } else if name_digest(&subject).is_some_and(|hex| hex != digest) {
                    Check::fail(
                        &subject,
                        "photo-name",
                        15,
                        explain::file_name_content(&subject),
                        size,
                    )
                } else if subject == "record.json" {
                    match serde_json::from_slice::<Value>(data) {
                        Err(_) => Check::fail(
                            &subject,
                            "unreadable",
                            16,
                            explain::record_unreadable(),
                            size,
                        ),
                        Ok(value) => {
                            let missing = refers_missing(&value, &files);
                            record_value = Some(value);
                            match missing {
                                Some(digest) => Check::fail(
                                    &subject,
                                    "refers-missing",
                                    16,
                                    explain::record_refers_missing(&digest),
                                    size,
                                ),
                                None => Check::pass(&subject, size),
                            }
                        }
                    }
                } else {
                    Check::pass(&subject, size)
                }
            }
        };
        checks.push(check);
    }
    let created = manifest.as_ref().map(|m| m.created_at.clone());
    let job = manifest.as_ref().map(|m| VerdictJob {
        reference: m.reference.clone(),
        job_type: m.job_type.clone(),
        type_label: record_value
            .as_ref()
            .and_then(|a| a["job"]["job_type_label"].as_str())
            .unwrap_or_default()
            .to_owned(),
    });
    let answers = record_value
        .map(|a| a["answers"].clone())
        .filter(|answers| {
            ["allowed", "done", "owed"]
                .iter()
                .all(|key| answers[key]["sentence"].is_string())
        });
    let kid = key.as_ref().map(|(kid, _)| kid.clone()).or_else(|| {
        manifest
            .as_ref()
            .map(|m| m.kid.clone())
            .filter(|kid| keys::parse_hex::<16>(kid).is_some())
    });
    let mut verdict = finish(checks, key.as_ref(), created, published, kid);
    if verdict.valid {
        verdict.job = job;
        verdict.answers = answers;
    }
    verdict
}

/// A check of a file that passed is the archive's CRC failure when its CRC is wrong.
fn crc_first(check: Check, crc_bad: &[String]) -> Check {
    if check.ok == Some(true) && crc_bad.contains(&check.subject) {
        let subject = check.subject.clone();
        Check::fail(
            &subject,
            "crc",
            8,
            explain::entry_crc(&subject),
            check.bytes,
        )
    } else {
        check
    }
}

/// The first digest the record needs that the file does not hold.
fn refers_missing(record: &Value, files: &Small<&[u8]>) -> Option<String> {
    let held: Vec<&str> = files.keys().filter_map(|name| name_digest(name)).collect();
    let results = record["done"]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|result| result["digest"].as_str());
    let photos = record::bundled_photos(record);
    for digest in results.chain(photos.iter().map(String::as_str)) {
        let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
        if !held.contains(&hex) {
            return Some(digest.to_owned());
        }
    }
    None
}

fn finish(
    checks: Vec<Check>,
    key: Option<&(String, [u8; 32])>,
    created_at: Option<String>,
    published: &Keys,
    kid: Option<String>,
) -> Verdict {
    let first_failed = checks
        .iter()
        .filter(|check| check.ok == Some(false))
        .min_by_key(|check| check.rank);
    let fingerprint = kid.as_deref().map(keys::grouped);
    let (valid, trust, sentence) = match (first_failed, key) {
        (Some(failed), _) => (false, None, explain::verdict_invalid(&failed.sentence)),
        (None, None) => (
            false,
            None,
            explain::verdict_invalid(&explain::signature_invalid()),
        ),
        (None, Some((kid, public))) => {
            let day = created_at
                .as_deref()
                .and_then(Timestamp::parse)
                .map(|at| at.day());
            let shown = keys::grouped(kid);
            if kid == keys::DEVELOPMENT_KID {
                (true, Some("development"), explain::verdict_development())
            } else if !published.given {
                (true, Some("none"), explain::verdict_not_compared(&shown))
            } else if day.is_some_and(|day| {
                published
                    .keys
                    .iter()
                    .any(|entry| entry.matches(kid, public, day))
            }) {
                (true, Some("trusted"), explain::verdict_trusted(&shown))
            } else {
                (
                    true,
                    Some("unknown-key"),
                    explain::verdict_unknown_key(&shown),
                )
            }
        }
    };
    Verdict {
        valid,
        trust,
        sentence,
        fingerprint,
        kid,
        created_at,
        job: None,
        checks,
        answers: None,
    }
}

/// The verdict of a file above [`MAX_BYTES`], for a caller that refuses it before
/// reading it: the same as [`verify`] gives.
pub fn too_large() -> Verdict {
    let mut checks = vec![Check::fail(
        "archive",
        "too-large",
        1,
        explain::archive_fault("too-large"),
        None,
    )];
    for subject in [MANIFEST, SIGNATURE, "signature"] {
        checks.push(Check::skip(subject, None));
    }
    finish(checks, None, None, &Keys::none(), None)
}

/// [`verify`] with the published keys as text: a keys document, a fingerprint, a
/// public key or nothing.
pub fn verify_text(bytes: &[u8], keys_text: &str) -> Verdict {
    verify(bytes, &Keys::parse(keys_text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Signing;

    #[test]
    fn the_photos_move_into_the_entries_and_are_held_once() {
        let photos = vec![vec![7_u8; 1024 * 1024], vec![8_u8; 1024 * 1024]];
        let key = Signing::development();
        let (record, files) = crate::demo::road(&photos, &key, false);
        let given: Vec<(String, *const u8)> = files
            .photos
            .iter()
            .map(|(digest, bytes)| (digest.clone(), bytes.as_ptr()))
            .collect();
        let entries = entries(&record, files, &key, "2026-12-18T09:00:00Z", "test").unwrap();
        for (digest, pointer) in given {
            let path = record::photo_path(&digest).unwrap();
            assert_eq!(entries[&path].as_ptr(), pointer, "{path} was copied");
        }
    }

    pub(crate) fn sample(key: &Signing) -> Vec<u8> {
        crate::demo::bundle(
            &[
                vec![0xff, 0xd8, 1, 0xff, 0xd9],
                vec![0xff, 0xd8, 2, 0xff, 0xd9],
            ],
            key,
            false,
        )
    }

    #[test]
    fn crc32_is_zip_s() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn equal_facts_and_instant_give_equal_bytes() {
        let key = Signing::development();
        assert_eq!(sample(&key), sample(&key));
    }

    #[test]
    fn the_names_rule() {
        for ok in [
            "record.json",
            "photos/sha256-ab.jpg",
            "results/1-sha256-ab.json",
        ] {
            assert!(good_name(ok.as_bytes()), "{ok}");
        }
        for bad in [
            "../x", "/x", "a\\b", "a//b", "A.json", "a/./b", "", "a\u{1}",
        ] {
            assert!(!good_name(bad.as_bytes()), "{bad}");
        }
        assert!(!good_name("a".repeat(201).as_bytes()));
    }
}
