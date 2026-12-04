//! `fieldlink record`: verify offline, make a key, and what each exits with.

use std::path::{Path, PathBuf};
use std::process::Command;

use fieldlink_core::bundle;
use fieldlink_core::keys::{Keys, Signing, base64url};

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_fieldlink"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn dir() -> PathBuf {
    // Tests run in parallel and the clock's resolution may be coarse: a counter
    // keeps each directory its own.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "fieldlink-record-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn photos() -> Vec<Vec<u8>> {
    vec![
        vec![0xff, 0xd8, 1, 2, 3, 0xff, 0xd9],
        vec![0xff, 0xd8, 4, 5, 0xff, 0xd9],
    ]
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn verify_exits_0_for_a_valid_bundle_and_1_for_a_changed_one() {
    let dir = dir();
    let sample = fieldlink_core::demo::bundle(&photos(), &Signing::development(), false);
    let good = write(&dir, "good.zip", &sample);
    let (code, out, _) = run(&["record", "verify", &good]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("Gültig, aber mit dem Entwicklungsschlüssel signiert"));
    assert!(out.contains("Schlüssel: "));
    assert!(out.contains("Durfte er? Ja: "));
    let mut changed = sample.clone();
    let at = changed
        .windows(4)
        .position(|w| w == [0xff, 0xd8, 1, 2])
        .unwrap()
        + 2;
    changed[at] ^= 1;
    let bad = write(&dir, "bad.zip", &changed);
    let (code, out, _) = run(&["record", "verify", &bad]);
    assert_eq!(code, 1);
    assert!(out.starts_with("Ungültig: "), "{out}");
    assert!(out.contains("  ✗ "), "{out}");
    // The JSON verdict is the domain's, byte for byte.
    let (_, json, _) = run(&["record", "verify", &bad, "--json"]);
    assert_eq!(
        json.trim(),
        bundle::verify(&changed, &Keys::none()).to_json()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn require_published_exits_1_unless_the_key_is_the_published_one() {
    let dir = dir();
    let key = Signing::from_seed(&[9; 32]);
    let sample = fieldlink_core::demo::bundle(&photos(), &key, false);
    let file = write(&dir, "record.zip", &sample);
    let other = base64url::encode(&Signing::from_seed(&[10; 32]).public_key());
    let (code, out, _) = run(&[
        "record",
        "verify",
        &file,
        "--keys",
        &other,
        "--require-published",
    ]);
    assert_eq!(code, 1);
    assert!(out.starts_with("Nicht bestätigt: "), "{out}");
    // A key not on the list given is a refusal, with or without the flag.
    let (code, _, _) = run(&["record", "verify", &file, "--keys", &other]);
    assert_eq!(code, 1);
    // No list: valid, with a warning to compare the fingerprint.
    let (code, out, _) = run(&["record", "verify", &file]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("Signatur stimmt; ob der Schlüssel"),
        "{out}"
    );
    assert!(
        out.contains("Achtung: Der Schlüssel ist nicht geprüft."),
        "{out}"
    );
    let own = base64url::encode(&key.public_key());
    let (code, out, _) = run(&[
        "record",
        "verify",
        &file,
        "--keys",
        &own,
        "--require-published",
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("Gültig. Signiert mit dem veröffentlichten Schlüssel"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_above_64_mb_is_refused_before_it_is_read() {
    let dir = dir();
    let path = dir.join("large.zip");
    let file = std::fs::File::create(&path).unwrap();
    // Sparse: the size is there, the bytes are never written or read.
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    let (code, out, _) = run(&["record", "verify", path.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert_eq!(
        out.lines().next(),
        Some("Ungültig: Die Datei ist größer als 64 MB.")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn keygen_writes_mode_0600_and_never_over_a_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dir();
    let path = dir.join("signing.key");
    let file = path.to_str().unwrap();
    let (code, out, _) = run(&["record", "keygen", "--out", file]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Fingerabdruck: "));
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let seed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(seed.trim().len(), 64);
    assert!(!out.contains(seed.trim()));
    let (code, _, err) = run(&["record", "keygen", "--out", file]);
    assert_eq!(code, 1);
    assert!(err.contains("gibt es schon"));
    // Export never overwrites either, before it asks anything.
    let (code, _, err) = run(&[
        "record",
        "export",
        "--last",
        "--server",
        "http://127.0.0.1:9",
        "--out",
        file,
    ]);
    assert_eq!(code, 1);
    assert!(!err.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
