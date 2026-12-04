//! The record on the command line: verify a bundle offline, export one from a running
//! service, make a signing key, and play the road of development mode.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::ExitCode;

use fieldlink_core::bundle;
use fieldlink_core::keys::{Keys, Signing, base64url, hex};
use serde_json::{Value, json};

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into()
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(1)
}

/// The published keys given as a file or as the text itself.
fn keys_text(keys: Option<&str>) -> String {
    match keys {
        None => String::new(),
        Some(given) if Path::new(given).is_file() => {
            std::fs::read_to_string(given).unwrap_or_default()
        }
        Some(text) => text.to_owned(),
    }
}

/// Verifies a bundle offline: reads at most 64 MB, prints the verdict, each failed
/// check, the key's fingerprint and the three answers.
pub fn verify(
    file: &Path,
    keys: Option<&str>,
    json_out: bool,
    require_published: bool,
) -> ExitCode {
    let size = std::fs::metadata(file).map(|meta| meta.len());
    let Ok(size) = size else {
        return fail(&format!("{} ist nicht lesbar.", file.display()));
    };
    let limit = u64::try_from(bundle::MAX_BYTES).unwrap_or(u64::MAX);
    // Refused before reading: a file above the limit is never loaded.
    let bytes = if size > limit {
        Vec::new()
    } else {
        let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        let read =
            std::fs::File::open(file).and_then(|f| f.take(limit + 1).read_to_end(&mut bytes));
        if read.is_err() {
            return fail(&format!("{} ist nicht lesbar.", file.display()));
        }
        bytes
    };
    let verdict = if size > limit {
        bundle::too_large()
    } else {
        bundle::verify(&bytes, &Keys::parse(&keys_text(keys)))
    };
    if json_out {
        println!("{}", verdict.to_json());
    } else {
        println!("{}", verdict.sentence);
        for check in verdict
            .checks
            .iter()
            .filter(|check| check.ok == Some(false))
        {
            println!("  ✗ {}: {}", check.subject, check.sentence);
        }
        if let Some(fingerprint) = &verdict.fingerprint {
            println!("Schlüssel: {fingerprint}");
        }
        if verdict.valid && verdict.trust == Some("none") {
            println!(
                "{}",
                fieldlink_core::explain::verdict_not_compared_warning()
            );
        }
        if let Some(answers) = &verdict.answers {
            for (question, key) in [
                ("Durfte er?", "allowed"),
                ("Erledigt?", "done"),
                ("Was ist geschuldet?", "owed"),
            ] {
                println!(
                    "{question} {}",
                    answers[key]["sentence"].as_str().unwrap_or_default()
                );
            }
        }
    }
    // A key that is not among the published keys given is a refusal.
    let good = verdict.valid
        && verdict.trust != Some("unknown-key")
        && (!require_published || verdict.trust == Some("trusted"));
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Writes a new key file with mode 0600 from the operating system's random source,
/// never over an existing file, and prints its fingerprint and public key.
pub fn keygen(out: &Path) -> ExitCode {
    let mut seed = [0_u8; 32];
    if getrandom::fill(&mut seed).is_err() {
        return fail("Der Zufallsgenerator des Betriebssystems ist nicht erreichbar.");
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut text = format!("{}\n", hex(&seed)).into_bytes();
    let written = options
        .open(out)
        .and_then(|mut file| file.write_all(&text).and_then(|()| file.sync_all()));
    // The text holds the seed too.
    text.fill(0);
    if let Err(error) = written {
        seed.fill(0);
        return fail(&if error.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "{} gibt es schon; es wird nichts überschrieben.",
                out.display()
            )
        } else {
            format!("{} lässt sich nicht schreiben.", out.display())
        });
    }
    let key = Signing::from_seed(&seed);
    seed.fill(0);
    println!(
        "Fingerabdruck: {}",
        fieldlink_core::keys::grouped(key.kid())
    );
    println!(
        "Öffentlicher Schlüssel: {}",
        base64url::encode(&key.public_key())
    );
    ExitCode::SUCCESS
}

struct Service {
    agent: ureq::Agent,
    base: String,
    token: String,
}

impl Service {
    fn get(&self, path: &str) -> Option<(u16, Vec<u8>)> {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .call()
            .ok()?;
        let status = response.status().as_u16();
        let bytes = response
            .body_mut()
            .with_config()
            .limit(u64::try_from(bundle::MAX_BYTES).unwrap_or(u64::MAX) + 1)
            .read_to_vec()
            .ok()?;
        Some((status, bytes))
    }
}

/// Downloads a job's bundle from a running service and writes it to `out`.
pub fn export(
    reference: Option<&str>,
    last: bool,
    server: &str,
    token_env: &str,
    out: &Path,
) -> ExitCode {
    let base = server.trim_end_matches('/').to_owned();
    let agent = agent();
    let token = if let Some(token) = std::env::var(token_env)
        .ok()
        .filter(|token| !token.is_empty())
    {
        token
    } else {
        {
            let session = agent
                .get(format!("{base}/api/v1/dev/session?role=system"))
                .call()
                .ok()
                .filter(|response| response.status().is_success())
                .and_then(|mut response| response.body_mut().read_to_string().ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|session| session["token"].as_str().map(str::to_owned));
            match session {
                Some(token) => token,
                None => return fail(&format!("Bitte ein Token in {token_env} angeben.")),
            }
        }
    };
    let service = Service { agent, base, token };
    let path = match (reference, last) {
        (Some(reference), false) => {
            let encoded: String = reference
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                        char::from(b).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            format!("/api/v1/jobs?reference={encoded}")
        }
        (None, true) => "/api/v1/jobs?noticed=true&limit=1".to_owned(),
        _ => return fail("Bitte eine Auftragsnummer oder --last angeben."),
    };
    let Some((200, found)) = service.get(&path) else {
        return fail(&format!(
            "Der Dienst unter {} antwortet nicht.",
            service.base
        ));
    };
    let found: Value = serde_json::from_slice(&found).unwrap_or(Value::Null);
    let Some(id) = found["items"][0]["id"].as_str() else {
        return fail("Für diesen Auftrag gibt es noch keine Akte.");
    };
    let Some((status, bytes)) = service.get(&format!("/api/v1/jobs/{id}/record/bundle")) else {
        return fail(&format!(
            "Der Dienst unter {} antwortet nicht.",
            service.base
        ));
    };
    if status != 200 {
        let problem: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        return fail(
            problem["detail"]
                .as_str()
                .unwrap_or("Der Dienst hat abgelehnt."),
        );
    }
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .and_then(|mut file| file.write_all(&bytes));
    match written {
        Ok(()) => {
            println!("{} geschrieben ({} Bytes).", out.display(), bytes.len());
            ExitCode::SUCCESS
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => fail(&format!(
            "{} gibt es schon; es wird nichts überschrieben.",
            out.display()
        )),
        Err(_) => fail(&format!("{} lässt sich nicht schreiben.", out.display())),
    }
}

/// Plays the road of a service in development mode until `until`.
pub fn play(until: &str, server: &str, json_out: bool) -> ExitCode {
    let base = server.trim_end_matches('/');
    let response = agent()
        .post(format!("{base}/api/v1/dev/play"))
        .header("content-type", "application/json")
        .send(json!({ "until": until }).to_string());
    let Ok(mut response) = response else {
        return fail(&format!("Der Dienst unter {base} ist nicht erreichbar."));
    };
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let report: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status == 404 {
        eprintln!("Dieser Dienst ist nicht im Entwicklungsmodus.");
        return ExitCode::from(2);
    }
    if status != 200 {
        return fail(
            report["detail"]
                .as_str()
                .unwrap_or("Der Dienst hat abgelehnt."),
        );
    }
    if json_out {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    for step in report["steps"].as_array().into_iter().flatten() {
        println!(
            "── {} · {} ──",
            step["heading"].as_str().unwrap_or_default(),
            step["clock"].as_str().unwrap_or_default()
        );
        for sentence in step["sentences"].as_array().into_iter().flatten() {
            println!("{}", sentence.as_str().unwrap_or_default());
        }
        println!();
    }
    if let Some(statement) = report["statement_id"].as_str() {
        println!("Abrechnung: {statement}");
    }
    if let Some(record) = report["record_href"].as_str() {
        println!("Akte: {base}{record}");
    }
    ExitCode::SUCCESS
}
