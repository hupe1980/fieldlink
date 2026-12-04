//! The commands that talk to a running service: send a list, ask why for a job,
//! read a job's result.

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

use fieldlink_core::explain;
use serde_json::{Value, json};

/// Why a command has no answer from the service.
struct NoAnswer(String);

/// What the service said: a status and JSON.
struct Answer {
    status: u16,
    body: Value,
}

struct Service {
    agent: ureq::Agent,
    base: String,
    token: String,
}

/// The body as JSON; `null` if it is none.
fn json_of(response: &mut ureq::http::Response<ureq::Body>) -> Value {
    let text = response.body_mut().read_to_string().unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn unreachable(base: &str) -> NoAnswer {
    NoAnswer(format!("Der Dienst unter {base} ist nicht erreichbar."))
}

impl Service {
    /// Connects with the token of `token_env`; without one, asks a service in
    /// development mode for the coordinator's.
    fn connect(base: &str, token_env: Option<&str>) -> Result<Self, NoAnswer> {
        let base = base.trim_end_matches('/').to_owned();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let token = if let Some(name) = token_env {
            std::env::var(name).map_err(|_| {
                NoAnswer(format!(
                    "Die Umgebungsvariable {name} enthält kein Zugangstoken."
                ))
            })?
        } else {
            let mut response = agent
                .get(format!("{base}/api/v1/dev/session?role=coordinator"))
                .call()
                .map_err(|_| unreachable(&base))?;
            let session = json_of(&mut response);
            session["token"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| {
                    NoAnswer(
                        "Der Dienst läuft nicht im Entwicklungsmodus: Bitte mit --token-env die \
                     Umgebungsvariable nennen, die das Zugangstoken enthält."
                            .to_owned(),
                    )
                })?
        };
        Ok(Self { agent, base, token })
    }

    fn read(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Answer, NoAnswer> {
        let mut response = response.map_err(|_| unreachable(&self.base))?;
        let status = response.status().as_u16();
        let body = json_of(&mut response);
        Ok(Answer { status, body })
    }

    fn get(&self, path: &str) -> Result<Answer, NoAnswer> {
        let request = self.agent.get(format!("{}{path}", self.base));
        self.read(
            request
                .header("authorization", format!("Bearer {}", self.token))
                .call(),
        )
    }

    fn post(&self, path: &str, content_type: &str, body: &[u8]) -> Result<Answer, NoAnswer> {
        let request = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .header("content-type", content_type);
        self.read(request.send(body))
    }
}

/// Prints a refusal of the service as its sentence and its faults.
fn refused(answer: &Answer) {
    let detail = answer.body["detail"]
        .as_str()
        .unwrap_or("Der Dienst hat die Anfrage abgelehnt.");
    eprintln!("{detail}");
    for fault in answer.body["faults"].as_array().into_iter().flatten() {
        if let Some(sentence) = fault["sentence"]
            .as_str()
            .filter(|sentence| *sentence != detail)
        {
            eprintln!("{sentence}");
        }
    }
}

/// `1 Zeile` or `3 Zeilen`.
fn counted(n: u64, one: &str, many: &str) -> String {
    let count = explain::thousands(usize::try_from(n).unwrap_or(usize::MAX));
    format!("{count} {}", if n == 1 { one } else { many })
}

/// The result as the Import screen says it: a sentence, then only what needs a person.
fn print_result(result: &Value, dry_run: bool) -> bool {
    let n = |key: &str| result["summary"][key].as_u64().unwrap_or(0);
    let (ready, created, existing) = (n("ready"), n("created"), n("existing"));
    let attention = n("conflict") + n("refused");
    let total = ready + created + existing + attention;
    if dry_run {
        let verb = if ready == 1 { "ist" } else { "sind" };
        print!(
            "{} von {} {verb} bereit.",
            explain::thousands(usize::try_from(ready).unwrap_or(0)),
            counted(total, "Zeile", "Zeilen")
        );
    } else {
        print!("{} importiert.", counted(created, "Auftrag", "Aufträge"));
    }
    if attention > 0 {
        let verb = if attention == 1 {
            "braucht"
        } else {
            "brauchen"
        };
        print!(" {} {verb} dich.", counted(attention, "Zeile", "Zeilen"));
    }
    println!();
    if existing > 0 {
        let verb = if existing == 1 { "ist" } else { "sind" };
        println!(
            "{} {verb} schon vorhanden.",
            explain::thousands(usize::try_from(existing).unwrap_or(0))
        );
    }
    for row in result["rows"].as_array().into_iter().flatten() {
        let number = row["row"]
            .as_u64()
            .and_then(|row| u32::try_from(row).ok())
            .unwrap_or(0);
        for fault in row["faults"].as_array().into_iter().flatten() {
            let line = explain::row_fault(
                number,
                fault["header"].as_str(),
                fault["sentence"].as_str().unwrap_or_default(),
                fault["value"].as_str(),
            );
            println!("{line}");
        }
    }
    if result["truncated"] == json!(true) {
        println!("Weitere Zeilen brauchen dich; die Fehlerliste des Dienstes nennt alle.");
    }
    for uncovered in result["uncovered"].as_array().into_iter().flatten() {
        let count = uncovered["count"].as_u64().unwrap_or(0);
        let postcode = uncovered["postcode"].as_str().unwrap_or_default();
        let (lies, lands) = if count == 1 {
            ("liegt", "Er landet")
        } else {
            ("liegen", "Sie landen") // anrede: sie (the jobs, not a person)
        };
        println!(
            "{} {lies} in {postcode}; dafür gibt es keinen Rahmenvertrag. {lands} im Eingang.",
            counted(count, "Auftrag", "Aufträge")
        );
    }
    for package in result["packages"].as_array().into_iter().flatten() {
        let count = usize::try_from(package["count"].as_u64().unwrap_or(0)).unwrap_or(0);
        let title = explain::package_title(
            count,
            package["job_type_name"].as_str().unwrap_or_default(),
            package["firm_name"].as_str().unwrap_or_default(),
        );
        println!("Paket vorgeschlagen: {title}");
    }
    attention == 0
}

fn multipart(file_name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    // A boundary no list contains by accident.
    let boundary = "fieldlink-7f3a9c1e5b2d4860";
    let name: String = file_name
        .chars()
        .filter(|c| !c.is_control() && *c != '"')
        .collect();
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn stop(result: Result<bool, NoAnswer>) -> ExitCode {
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(NoAnswer(sentence)) => {
            eprintln!("{sentence}");
            ExitCode::from(2)
        }
    }
}

/// `fieldlink job import`: upload, then check or commit.
pub fn import(file: &Path, server: &str, token_env: Option<&str>, dry_run: bool) -> ExitCode {
    stop((|| {
        let bytes = std::fs::read(file)
            .map_err(|_| NoAnswer(format!("Die Datei {} ist nicht lesbar.", file.display())))?;
        let service = Service::connect(server, token_env)?;
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("liste");
        let (content_type, body) = multipart(name, &bytes);
        let upload = service.post("/api/v1/arrivals", &content_type, &body)?;
        let Some(id) = upload.body["id"].as_str().filter(|_| upload.status == 200) else {
            refused(&upload);
            return Ok(false);
        };
        let action = if dry_run { "check" } else { "commit" };
        let result = service.post(
            &format!("/api/v1/arrivals/{id}/{action}"),
            "application/json",
            b"{}",
        )?;
        if result.status != 200 {
            refused(&result);
            return Ok(false);
        }
        Ok(print_result(&result.body, dry_run))
    })())
}

fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

impl Service {
    /// The id of the job with this reference.
    fn job(&self, reference: &str) -> Result<String, NoAnswer> {
        let found = self.get(&format!(
            "/api/v1/jobs?reference={}&limit=1",
            encoded(reference)
        ))?;
        if found.status != 200 {
            refused(&found);
            return Err(NoAnswer("Der Dienst hat keine Antwort gegeben.".to_owned()));
        }
        let job = found.body["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|job| job["reference"].as_str() == Some(reference));
        job.and_then(|job| job["id"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                NoAnswer(format!(
                    "Einen Auftrag mit der Nummer {reference} gibt es nicht."
                ))
            })
    }
}

/// `fieldlink job result`: the result document of a job, as the service stored it.
pub fn result(
    reference: &str,
    visit: Option<&str>,
    server: &str,
    token_env: Option<&str>,
) -> ExitCode {
    stop((|| {
        let service = Service::connect(server, token_env)?;
        let id = service.job(reference)?;
        let route = visit.map_or_else(
            || "result".to_owned(),
            |visit| format!("results/{}", encoded(visit)),
        );
        let request = service
            .agent
            .get(format!("{}/api/v1/jobs/{id}/{route}", service.base))
            .header("authorization", format!("Bearer {}", service.token));
        let mut response = request.call().map_err(|_| unreachable(&service.base))?;
        let status = response.status().as_u16();
        if status == 200 {
            let bytes = response.body_mut().read_to_vec().map_err(|_| {
                NoAnswer("Das Ergebnis konnte nicht vollständig gelesen werden.".to_owned())
            })?;
            std::io::stdout().lock().write_all(&bytes).map_err(|_| {
                NoAnswer("Das Ergebnis konnte nicht geschrieben werden.".to_owned())
            })?;
            return Ok(true);
        }
        let body = json_of(&mut response);
        refused(&Answer { status, body });
        Ok(false)
    })())
}

/// `fieldlink job why`: the firm of a job and whether it may.
pub fn why(reference: &str, server: &str, token_env: Option<&str>) -> ExitCode {
    stop((|| {
        let service = Service::connect(server, token_env)?;
        let id = service.job(reference)?;
        let why = service.get(&format!("/api/v1/jobs/{id}/why"))?.body;
        println!(
            "{}",
            why["assignment"]["sentence"].as_str().unwrap_or_default()
        );
        let eligibility = &why["eligibility"];
        if eligibility.is_null() {
            return Ok(false);
        }
        let firm = why["assignment"]["firm_name"].as_str().unwrap_or_default();
        let on = eligibility["on"]
            .as_str()
            .and_then(|on| fieldlink_core::Date::parse(on).ok());
        let day = on.map(fieldlink_core::Date::german).unwrap_or_default();
        if eligibility["eligible"] == json!(true) {
            println!("Ja: {firm} darf die Arbeit am {day} ausführen.");
            return Ok(true);
        }
        println!("Nein: {firm} darf die Arbeit am {day} nicht ausführen.");
        for reason in eligibility["reasons"].as_array().into_iter().flatten() {
            println!("{}", reason["sentence"].as_str().unwrap_or_default());
        }
        Ok(false)
    })())
}
