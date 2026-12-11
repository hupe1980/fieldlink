//! The timed first job: from the sample list to a sealed statement and a verified
//! bundle, through the interface alone, with a fresh database and service.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The database of compose.yaml, as the owner role.
const OWNER: &str = "postgres://fieldlink_owner:fieldlink_owner@127.0.0.1";
/// The runtime role.
const APP: &str = "postgres://fieldlink_app:fieldlink_app@127.0.0.1";

/// Runs SQL against the `postgres` database of compose.yaml as the owner.
fn psql(root: &Path, sql: &str) -> bool {
    Command::new("docker")
        .args([
            "compose",
            "exec",
            "-T",
            "postgres",
            "psql",
            "-U",
            "fieldlink_owner",
            "-d",
            "postgres",
            "-qAtX",
            "-c",
            sql,
        ])
        .current_dir(root)
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// A port nobody listens on now.
fn free_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()?
        .local_addr()
        .ok()
        .map(|address| address.port())
}

/// What is cleaned up in every case: the service and the database.
struct Road {
    root: std::path::PathBuf,
    database: String,
    service: Option<Child>,
    scratch: std::path::PathBuf,
}

impl Drop for Road {
    fn drop(&mut self) {
        if let Some(mut child) = self.service.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = psql(
            &self.root,
            &format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.database),
        );
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn step(
    root: &Path,
    name: &str,
    args: &[&str],
    times: &mut Vec<(String, f64)>,
) -> Result<String, Vec<String>> {
    let started = Instant::now();
    let out = Command::new(root.join("target/debug/fieldlink"))
        .args(args)
        .current_dir(root)
        .env("FIELDLINK_TOKEN", "")
        .output()
        .map_err(|error| vec![format!("{name}: {error}")])?;
    times.push((name.to_owned(), started.elapsed().as_secs_f64()));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    // The sample list holds three rows that need a person on purpose: an import that
    // stored the others ends with 1.
    let imported =
        name == "import" && out.status.code() == Some(1) && stdout.contains("importiert");
    if !out.status.success() && !imported {
        return Err(vec![format!(
            "{name}: exit {:?}: {stdout}{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        )]);
    }
    Ok(stdout)
}

/// Runs the road and fails above `budget` seconds; cleans up in every case.
#[allow(
    clippy::too_many_lines,
    reason = "the road, step by step, with its clean-up"
)]
pub fn run(root: &Path, budget: u64) -> Result<String, Vec<String>> {
    let total = Instant::now();
    let postgres_port: u16 = std::env::var("FIELDLINK_POSTGRES_PORT")
        .unwrap_or_else(|_| "55433".to_owned())
        .parse()
        .map_err(|_| vec!["FIELDLINK_POSTGRES_PORT must be a port number".to_owned()])?;
    let built = Command::new("cargo")
        .args(["build", "-q", "-p", "fieldlinkd", "-p", "fieldlink"])
        .current_dir(root)
        .status()
        .is_ok_and(|status| status.success());
    if !built {
        return Err(vec!["the build failed".to_owned()]);
    }
    let suffix = format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let database = format!("fieldlink_firstjob_{suffix}");
    let scratch = std::env::temp_dir().join(&database);
    let mut road = Road {
        root: root.to_path_buf(),
        database: database.clone(),
        service: None,
        scratch: scratch.clone(),
    };
    if !psql(root, &format!("CREATE DATABASE {database}")) {
        return Err(vec![
            "the database could not be created: just db-up".to_owned(),
        ]);
    }
    let port = free_port().ok_or_else(|| vec!["no free port".to_owned()])?;
    let server = format!("http://127.0.0.1:{port}");
    let mut times = Vec::new();
    let started = Instant::now();
    let child = Command::new(root.join("target/debug/fieldlinkd"))
        .current_dir(root)
        .env("FIELDLINK_ENVIRONMENT", "development")
        .env(
            "FIELDLINK_DATABASE_URL",
            format!("{APP}:{postgres_port}/{database}"),
        )
        .env(
            "FIELDLINK_MIGRATION_URL",
            format!("{OWNER}:{postgres_port}/{database}"),
        )
        .env("FIELDLINK_DATA_DIR", "examples/field-work")
        .env("FIELDLINK_CATALOG_DIR", "catalog/example-field-work")
        .env("FIELDLINK_CLOCK", "simulated:2026-11-19T08:00:00+01:00")
        .env("FIELDLINK_BLOB_DIR", scratch.join("blobs"))
        .env("FIELDLINK_LISTEN", format!("127.0.0.1:{port}"))
        .env("FIELDLINK_OPS_LISTEN", "127.0.0.1:0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| vec![format!("fieldlinkd: {error}")])?;
    road.service = Some(child);
    // Ready when the probe answers.
    let ready = (0..300).any(|_| {
        let up = std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
        if !up {
            std::thread::sleep(Duration::from_millis(100));
        }
        up
    });
    if !ready {
        return Err(vec!["fieldlinkd did not start within 30 s".to_owned()]);
    }
    times.push(("start".to_owned(), started.elapsed().as_secs_f64()));
    let _ = std::fs::create_dir_all(&scratch);
    let bundle = scratch.join("record.zip");
    let bundle = bundle.to_string_lossy().into_owned();
    step(
        root,
        "import",
        &[
            "job",
            "import",
            "examples/field-work/liste.csv",
            "--server",
            &server,
        ],
        &mut times,
    )?;
    step(
        root,
        "play",
        &["play", "--until", "sealed", "--server", &server],
        &mut times,
    )?;
    step(
        root,
        "export",
        &[
            "record", "export", "--last", "--server", &server, "--out", &bundle,
        ],
        &mut times,
    )?;
    let verdict = step(root, "verify", &["record", "verify", &bundle], &mut times)?;
    if !verdict.contains("Entwicklungsschlüssel") {
        return Err(vec![format!(
            "verify: the development key is not named: {verdict}"
        )]);
    }
    drop(road);
    let seconds = total.elapsed().as_secs_f64();
    let lines: Vec<String> = times
        .iter()
        .map(|(name, time)| format!("  {name}: {time:.2} s"))
        .collect();
    let over = total.elapsed() > Duration::from_secs(budget);
    let report = format!(
        "⏱️ first job: {seconds:.2} s of {budget} s\n{}",
        lines.join("\n")
    );
    if over { Err(vec![report]) } else { Ok(report) }
}

/// Databases of a first job that are still there.
#[cfg(test)]
pub fn leftovers(root: &Path) -> String {
    let out = Command::new("docker")
        .args([
            "compose",
            "exec",
            "-T",
            "postgres",
            "psql",
            "-U",
            "fieldlink_owner",
            "-d",
            "postgres",
            "-qAtX",
            "-c",
            "SELECT datname FROM pg_database WHERE datname LIKE 'fieldlink_firstjob_%'",
        ])
        .current_dir(root)
        .output();
    out.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}
