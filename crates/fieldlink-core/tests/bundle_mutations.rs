//! The bundle verifier against every way a file can be changed.

use std::collections::BTreeMap;

use fieldlink_core::bundle::{self, Verdict, unzip, verify, zip_entries};
use fieldlink_core::canonical;
use fieldlink_core::demo;
use fieldlink_core::keys::{Keys, Signing, base64url, hex};
use proptest::prelude::*;
use serde_json::Value;

fn photos() -> Vec<Vec<u8>> {
    (0..3_u8)
        .map(|n| {
            let mut photo = vec![0xff, 0xd8];
            photo.extend((0..400_u16).map(|i| u8::try_from(i % 256).unwrap().wrapping_mul(n + 3)));
            photo.extend([0xff, 0xd9]);
            photo
        })
        .collect()
}

fn sample() -> Vec<u8> {
    demo::bundle(&photos(), &Signing::development(), false)
}

fn signed_by(key: &Signing) -> Vec<u8> {
    demo::bundle(&photos(), key, false)
}

fn none() -> Keys {
    Keys::none()
}

fn failed(verdict: &Verdict) -> Vec<(String, String)> {
    verdict
        .checks
        .iter()
        .filter(|check| check.ok == Some(false))
        .map(|check| (check.subject.clone(), check.code.clone()))
        .collect()
}

fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    unzip(bytes).expect("a well-formed archive")
}

fn pack(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let list: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    zip_entries(&list)
}

/// Writes a new manifest over the files and signs it with the development key, as
/// someone holding the key would.
fn resign(mut files: Vec<(String, Vec<u8>)>, manifest_edit: impl Fn(&mut Value)) -> Vec<u8> {
    let original = files
        .iter()
        .find(|(name, _)| name == "manifest.json")
        .map(|(_, data)| data.clone())
        .unwrap();
    files.retain(|(name, _)| name != "manifest.json" && name != "signature.json");
    let mut manifest: Value = serde_json::from_slice(&original).unwrap();
    let listed: Vec<Value> = files
        .iter()
        .map(|(path, data)| {
            serde_json::json!({ "bytes": data.len(), "path": path,
                                "sha256": hex(&sha2_digest(data)) })
        })
        .collect();
    manifest["files"] = Value::Array(listed);
    manifest_edit(&mut manifest);
    let text = canonical::write(&manifest);
    sign_into(files, text.into_bytes())
}

fn sign_into(mut files: Vec<(String, Vec<u8>)>, manifest: Vec<u8>) -> Vec<u8> {
    let key = Signing::development();
    let signature = key.sign(&bundle::signed_message(&manifest));
    let signature = canonical::write(&serde_json::json!({
        "alg": "Ed25519", "kid": key.kid(), "signature": base64url::encode(&signature)
    }));
    files.push(("manifest.json".to_owned(), manifest));
    files.push(("signature.json".to_owned(), signature.into_bytes()));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    pack(&files)
}

fn sha2_digest(data: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(data).into()
}

#[test]
fn the_untouched_sample_is_valid_and_every_check_holds() {
    let verdict = verify(&sample(), &none());
    assert!(verdict.valid, "{}", verdict.to_json());
    assert_eq!(verdict.trust, Some("development"));
    assert!(verdict.checks.iter().all(|check| check.ok == Some(true)));
    assert!(
        verdict
            .checks
            .iter()
            .any(|c| c.subject.starts_with("photos/"))
    );
    let job = verdict.job.as_ref().unwrap();
    assert_eq!(
        (job.reference.as_str(), job.type_label.as_str()),
        ("PM-4712", "Zählerwechsel Strom")
    );
    let answers = verdict.answers.as_ref().unwrap();
    assert!(
        answers["allowed"]["sentence"]
            .as_str()
            .unwrap()
            .starts_with("Ja: Elektro Meier GmbH und Jonas Keller")
    );
    assert_eq!(
        verdict.sentence,
        "Gültig, aber mit dem Entwicklungsschlüssel signiert: nur zum Ausprobieren."
    );
}

#[test]
fn one_changed_byte_at_each_of_200_positions_is_invalid_and_named() {
    let original = sample();
    let len = original.len();
    // Positions over every part: spread evenly, plus each header region's start.
    let mut positions: Vec<usize> = (0..200).map(|i| i * (len - 1) / 199).collect();
    positions.extend([
        0,
        4,
        8,
        10,
        14,
        18,
        22,
        26,
        28,
        len - 22,
        len - 12,
        len - 8,
        len - 2,
    ]);
    positions.sort_unstable();
    positions.dedup();
    assert!(positions.len() >= 200);
    for at in positions {
        let mut changed = original.clone();
        changed[at] ^= 0x01;
        let verdict = verify(&changed, &none());
        assert!(!verdict.valid, "byte {at} of {len}");
        assert!(verdict.sentence.starts_with("Ungültig: "), "{at}");
        assert!(!failed(&verdict).is_empty(), "byte {at}: nothing named");
    }
}

#[test]
fn a_byte_changed_in_each_file_names_that_file() {
    for target in [
        "record.json",
        "record.html",
        "statement-line.json",
        "photos/",
        "results/",
    ] {
        let mut files = entries(&sample());
        let file = files
            .iter_mut()
            .find(|(name, _)| name.starts_with(target))
            .unwrap();
        let name = file.0.clone();
        let middle = file.1.len() / 2;
        file.1[middle] ^= 0x20;
        let verdict = verify(&pack(&files), &none());
        assert!(!verdict.valid);
        assert_eq!(
            failed(&verdict)[0],
            (name.clone(), "digest".to_owned()),
            "{name}"
        );
        assert!(verdict.sentence.contains(&name), "{}", verdict.sentence);
    }
    // The manifest and the signature.
    for (target, subject) in [
        ("manifest.json", "signature"),
        ("signature.json", "signature"),
    ] {
        let mut files = entries(&sample());
        let file = files.iter_mut().find(|(name, _)| name == target).unwrap();
        // A character inside a value, so the text stays canonical JSON.
        let at = file.1.windows(4).position(|w| w == b"elek").unwrap_or(10) + 1;
        let at = if target == "signature.json" {
            file.1
                .windows(11)
                .position(|w| w == b"\"signature\"")
                .unwrap()
                + 15
        } else {
            at
        };
        file.1[at] = if file.1[at] == b'A' { b'B' } else { b'A' };
        let verdict = verify(&pack(&files), &none());
        assert!(!verdict.valid, "{target}");
        assert!(
            failed(&verdict)
                .iter()
                .any(|(s, _)| s == subject || s == target),
            "{target}: {:?}",
            failed(&verdict)
        );
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "each change of the file list in turn"
)]
fn added_removed_renamed_and_duplicate_files_are_named() {
    let base = entries(&sample());
    // Each change twice: under the old signature, and re-signed with a new manifest
    // that lists exactly the files there are, as someone holding the key would.
    let both = |files: &[(String, Vec<u8>)]| {
        [
            ("kept", verify(&pack(files), &none())),
            (
                "re-signed",
                verify(&resign(files.to_vec(), |_| {}), &none()),
            ),
        ]
    };
    // Added.
    let mut added = base.clone();
    added.push(("extra.txt".to_owned(), b"x".to_vec()));
    for (how, verdict) in both(&added) {
        assert!(!verdict.valid, "{how}");
        assert_eq!(
            failed(&verdict),
            [("extra.txt".to_owned(), "not-allowed".to_owned())],
            "{how}"
        );
        assert_eq!(
            verdict.sentence, "Ungültig: extra.txt gehört nicht in eine Akte.",
            "{how}"
        );
    }
    // Removed: each required file in turn.
    for gone in ["record.html", "record.json", "statement-line.json"] {
        let mut removed = base.clone();
        removed.retain(|(name, _)| name != gone);
        for (how, verdict) in both(&removed) {
            assert!(!verdict.valid, "{gone} {how}");
            assert_eq!(
                failed(&verdict)[0],
                (gone.to_owned(), "missing".to_owned()),
                "{how}"
            );
            assert_eq!(
                verdict.sentence,
                format!("Ungültig: {gone} fehlt."),
                "{how}"
            );
        }
    }
    // Renamed.
    let mut renamed = base.clone();
    renamed
        .iter_mut()
        .find(|(name, _)| name == "record.html")
        .unwrap()
        .0 = "record2.html".to_owned();
    for (how, verdict) in both(&renamed) {
        assert!(!verdict.valid, "{how}");
        let named = failed(&verdict);
        assert!(
            named.contains(&("record.html".to_owned(), "missing".to_owned())),
            "{how}"
        );
        assert!(
            named.contains(&("record2.html".to_owned(), "not-allowed".to_owned())),
            "{how}"
        );
    }
    // A photo or a result under a name outside its pattern.
    for (from, to) in [("photos/", "photos/x-"), ("results/1-", "results/01-")] {
        let mut odd = base.clone();
        let entry = odd
            .iter_mut()
            .find(|(name, _)| name.starts_with(from))
            .unwrap();
        entry.0 = entry.0.replacen(from, to, 1);
        let name = entry.0.clone();
        let verdict = verify(&resign(odd, |_| {}), &none());
        assert!(!verdict.valid, "{name}");
        assert!(
            failed(&verdict).contains(&(name.clone(), "not-allowed".to_owned())),
            "{name}"
        );
    }
    // Nothing but a manifest and its signature.
    let manifest_only: Vec<(String, Vec<u8>)> = base
        .iter()
        .filter(|(name, _)| name == "manifest.json")
        .cloned()
        .collect();
    let verdict = verify(&resign(manifest_only, |_| {}), &none());
    assert!(!verdict.valid);
    let named = failed(&verdict);
    for required in ["record.html", "record.json", "statement-line.json"] {
        assert!(
            named.contains(&(required.to_owned(), "missing".to_owned())),
            "{required}"
        );
    }
    // A second entry with an existing name.
    let mut twice = base.clone();
    let copy = twice
        .iter()
        .find(|(name, _)| name == "record.json")
        .unwrap()
        .clone();
    twice.push(copy);
    let verdict = verify(&pack(&twice), &none());
    assert_eq!(
        failed(&verdict)[0],
        ("record.json".to_owned(), "duplicate".to_owned())
    );
    assert_eq!(verdict.sentence, "Ungültig: record.json kommt zweimal vor.");
}

#[test]
fn a_manifest_in_another_form_is_not_canonical_even_when_signed() {
    let files = entries(&sample());
    let manifest = files
        .iter()
        .find(|(name, _)| name == "manifest.json")
        .unwrap()
        .1
        .clone();
    let value: Value = serde_json::from_slice(&manifest).unwrap();
    let rest: Vec<(String, Vec<u8>)> = files
        .into_iter()
        .filter(|(name, _)| name != "manifest.json" && name != "signature.json")
        .collect();
    for text in [
        serde_json::to_string_pretty(&value).unwrap(),
        canonical::write(&value).replacen("{\"created_at\"", "{ \"created_at\"", 1),
    ] {
        let verdict = verify(&sign_into(rest.clone(), text.into_bytes()), &none());
        assert_eq!(
            failed(&verdict)[0],
            ("manifest.json".to_owned(), "not-canonical".to_owned())
        );
        assert_eq!(
            verdict.sentence,
            "Ungültig: Das Inhaltsverzeichnis ist verändert worden (nicht in kanonischer Form)."
        );
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one case per row of the format's table"
)]
fn every_check_row_fails_with_its_code_and_sentence() {
    let base = entries(&sample());
    let without = |name: &str| -> Vec<(String, Vec<u8>)> {
        base.iter().filter(|(n, _)| n != name).cloned().collect()
    };
    let with = |name: &str, data: &[u8]| -> Vec<(String, Vec<u8>)> {
        base.iter()
            .map(|(n, d)| {
                if n == name {
                    (n.clone(), data.to_vec())
                } else {
                    (n.clone(), d.clone())
                }
            })
            .collect()
    };
    let cases: Vec<(Vec<u8>, &str, &str, &str)> = vec![
        (
            pack(&without("manifest.json")),
            "manifest.json",
            "missing",
            "Das Inhaltsverzeichnis fehlt.",
        ),
        (
            pack(&with("manifest.json", b"{nope")),
            "manifest.json",
            "unreadable",
            "Das Inhaltsverzeichnis ist nicht lesbar.",
        ),
        (
            resign(base.clone(), |m| m["format"] = "fieldlink-record/9".into()),
            "manifest.json",
            "wrong-format",
            "Diese Akte hat ein unbekanntes Format.",
        ),
        (
            pack(&without("signature.json")),
            "signature.json",
            "missing",
            "Die Signatur fehlt.",
        ),
        (
            pack(&with("signature.json", b"[]")),
            "signature.json",
            "unreadable",
            "Die Signatur ist nicht lesbar.",
        ),
        (
            resign(base.clone(), |m| {
                m["key"]["kid"] = "00000000000000000000000000000000".into();
            }),
            "signature",
            "invalid",
            "Die Signatur passt nicht zum Inhaltsverzeichnis.",
        ),
        (
            resign(base.clone(), |m| {
                let files = m["files"].as_array_mut().unwrap();
                let first = files
                    .iter_mut()
                    .find(|f| f["path"] == "record.html")
                    .unwrap();
                first["bytes"] = 1.into();
            }),
            "record.html",
            "size",
            "Die Größe von record.html stimmt nicht.",
        ),
        (
            resign(base.clone(), |m| {
                let files = m["files"].as_array_mut().unwrap();
                let first = files
                    .iter_mut()
                    .find(|f| f["path"] == "record.html")
                    .unwrap();
                first["sha256"] = "00".repeat(32).into();
            }),
            "record.html",
            "digest",
            "Die Prüfsumme von record.html stimmt nicht.",
        ),
    ];
    for (bytes, subject, code, sentence) in cases {
        let verdict = verify(&bytes, &none());
        assert!(!verdict.valid, "{subject} {code}");
        assert_eq!(
            failed(&verdict)[0],
            (subject.to_owned(), code.to_owned()),
            "{code}"
        );
        assert_eq!(verdict.sentence, format!("Ungültig: {sentence}"));
    }

    // A photo whose name is not its content, listed and signed as it is.
    let mut renamed = base.clone();
    let photo = renamed
        .iter_mut()
        .find(|(n, _)| n.starts_with("photos/"))
        .unwrap();
    photo.1.push(0);
    let name = photo.0.clone();
    let verdict = verify(&resign(renamed, |_| {}), &none());
    assert_eq!(failed(&verdict)[0], (name.clone(), "photo-name".to_owned()));
    assert_eq!(
        verdict.sentence,
        format!("Ungültig: Der Name von {name} passt nicht zu seinem Inhalt.")
    );

    // A record that is not JSON, and one naming a photo the file lacks.
    let verdict = verify(&resign(with("record.json", b"not json"), |_| {}), &none());
    assert_eq!(
        failed(&verdict)[0],
        ("record.json".to_owned(), "unreadable".to_owned())
    );
    let missing: Vec<(String, Vec<u8>)> = base
        .iter()
        .filter(|(n, _)| !n.starts_with("photos/"))
        .cloned()
        .collect();
    let verdict = verify(&resign(missing, |_| {}), &none());
    assert_eq!(
        failed(&verdict)[0],
        ("record.json".to_owned(), "refers-missing".to_owned())
    );
    assert!(verdict.sentence.contains("das in der Datei fehlt"));

    // A check that could not run says so.
    let verdict = verify(&pack(&without("manifest.json")), &none());
    let signature = verdict
        .checks
        .iter()
        .find(|c| c.subject == "signature")
        .unwrap();
    assert_eq!(signature.ok, None);
    assert_eq!(signature.sentence, "Signatur: nicht geprüft.");
}

#[test]
fn trust_follows_the_published_keys() {
    let key = Signing::from_seed(&[42; 32]);
    let other = Signing::from_seed(&[43; 32]);
    let bytes = signed_by(&key);
    let document = |key: &Signing, from: &str, until: &str| {
        format!(
            "{{\"keys\":[{{\"kid\":\"{}\",\"alg\":\"Ed25519\",\"public_key\":\"{}\",\"valid_from\":\"{from}\",\"valid_until\":{until},\"development\":false}}]}}",
            key.kid(),
            base64url::encode(&key.public_key())
        )
    };
    let fingerprint = fieldlink_core::keys::grouped(key.kid());

    let trusted = verify(&bytes, &Keys::parse(&document(&key, "2026-01-01", "null")));
    assert_eq!(trusted.trust, Some("trusted"));
    assert_eq!(
        trusted.sentence,
        format!("Gültig. Signiert mit dem veröffentlichten Schlüssel {fingerprint}.")
    );
    assert_eq!(trusted.fingerprint.as_deref(), Some(fingerprint.as_str()));
    assert_eq!(
        verify(&bytes, &Keys::parse(&fingerprint)).trust,
        Some("trusted")
    );

    let unknown = verify(
        &bytes,
        &Keys::parse(&document(&other, "2026-01-01", "null")),
    );
    assert_eq!(unknown.trust, Some("unknown-key"));
    assert!(unknown.valid);
    assert_eq!(
        unknown.sentence,
        format!(
            "Nicht bestätigt: Die Signatur stimmt, aber der Schlüssel {fingerprint} ist keiner der angegebenen veröffentlichten Schlüssel."
        )
    );

    let retired = verify(
        &bytes,
        &Keys::parse(&document(&key, "2026-01-01", "\"2026-12-17\"")),
    );
    assert_eq!(retired.trust, Some("unknown-key"));

    let not_compared = verify(&bytes, &Keys::none());
    assert_eq!(not_compared.trust, Some("none"));
    assert_eq!(
        not_compared.sentence,
        format!(
            "Signatur stimmt; ob der Schlüssel der Stadtwerke gehört, ist nicht geprüft. Fingerabdruck zum Vergleich: {fingerprint}."
        )
    );

    let development = Signing::development();
    let dev_bytes = signed_by(&development);
    let pasted = document(&development, "2026-01-01", "null");
    let verdict = verify(&dev_bytes, &Keys::parse(&pasted));
    assert_eq!(verdict.trust, Some("development"));
    assert!(verdict.sentence.contains("Entwicklungsschlüssel"));
}

#[test]
fn crafted_archives_are_refused_with_their_sentence() {
    let refused = |bytes: &[u8]| -> (String, String) {
        let verdict = verify(bytes, &none());
        assert!(!verdict.valid);
        failed(&verdict).into_iter().next().unwrap()
    };
    // 10,000 entries.
    let names: Vec<String> = (0..10_000).map(|n| format!("f{n}")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
    assert_eq!(
        refused(&zip_entries(&many)),
        ("archive".into(), "too-many-entries".into())
    );
    // A declared size of 4 GB.
    let one = zip_entries(&[("a.txt", b"abc")]);
    let mut huge = one.clone();
    let cd = one.len() - 22 - 46 - 5;
    for at in [18, 22, cd + 20, cd + 24] {
        huge[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    }
    assert_eq!(refused(&huge), ("archive".into(), "bad-structure".into()));
    // Overlapping local headers: the second entry claims the first's offset.
    let two = zip_entries(&[("a.txt", b"abc"), ("b.txt", b"def")]);
    let mut overlap = two.clone();
    let second_central = two.len() - 22 - (46 + 5);
    overlap[second_central + 42..second_central + 46].copy_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        refused(&overlap),
        ("archive".into(), "bad-structure".into())
    );
    // Names that leave the archive.
    for name in ["../x", "/x", "a\\b"] {
        let bytes = zip_entries(&[(name, b"x")]);
        let verdict = verify(&bytes, &none());
        assert!(failed(&verdict).contains(&(name.to_owned(), "bad-name".to_owned())));
        assert_eq!(
            verdict.sentence,
            format!("Ungültig: Der Name {name} ist in einer Akte nicht erlaubt.")
        );
    }
    // A deflated entry.
    let mut deflated = zip_entries(&[("a.txt", b"abc")]);
    deflated[8] = 8;
    let cd = deflated.len() - 22 - 46 - 5;
    deflated[cd + 10] = 8;
    let verdict = verify(&deflated, &none());
    assert!(failed(&verdict).contains(&("a.txt".into(), "compressed".into())));
    assert_eq!(
        verdict.sentence,
        "Ungültig: a.txt ist komprimiert; eine Akte enthält nur gespeicherte Einträge."
    );
    // 64 MB and one byte.
    let large = vec![0_u8; bundle::MAX_BYTES + 1];
    assert_eq!(refused(&large), ("archive".into(), "too-large".into()));
    assert_eq!(
        verify(&large, &none()).sentence,
        "Ungültig: Die Datei ist größer als 64 MB."
    );
    // Not an archive at all.
    assert_eq!(refused(b"hello"), ("archive".into(), "not-a-bundle".into()));
    assert_eq!(
        verify(b"hello", &none()).sentence,
        "Ungültig: Die Datei ist keine Akte (kein ZIP-Archiv)."
    );
}

#[test]
fn the_bytes_of_a_bundle_depend_only_on_the_facts_and_the_instant() {
    assert_eq!(sample(), sample());
    let markup = demo::bundle(&photos(), &Signing::development(), true);
    assert_ne!(sample(), markup);
    assert!(verify(&markup, &none()).valid);
    let files: BTreeMap<String, Vec<u8>> = entries(&markup).into_iter().collect();
    let page = String::from_utf8(files["record.html"].clone()).unwrap();
    assert!(!page.contains("<script") && !page.contains("<img src=x"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5_000))]
    #[test]
    fn arbitrary_bytes_always_get_a_verdict(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let verdict = verify(&bytes, &none());
        prop_assert!(!verdict.valid);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5_000))]
    #[test]
    fn mutated_bundles_always_get_a_verdict(
        edits in proptest::collection::vec((any::<u32>(), any::<u8>()), 1..8),
        cut in any::<u32>(),
    ) {
        let mut bytes = sample();
        for (at, value) in edits {
            let at = at as usize % bytes.len();
            bytes[at] = value;
        }
        if cut % 5 == 0 {
            let keep = cut as usize % bytes.len();
            bytes.truncate(keep);
        }
        let _ = verify(&bytes, &none());
    }
}
