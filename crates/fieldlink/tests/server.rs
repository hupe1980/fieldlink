//! `fieldlink job` against a running service with a fresh database.
//!
//! Skipped with a message unless `FIELDLINK_TEST_DATABASE_URL` is set (`just test-db`).

#[path = "server/receiver.rs"]
mod receiver;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;

use fieldlink_service::auth::{digest, hex};
use fieldlink_service::{Config, db};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Executor};

const TOKEN: &str = "cli-test-coordinator-token-0123456789";
const SYSTEM: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6ImF0K2p3dCIsImtpZCI6ImZpZWxkbGluay10ZXN0In0.eyJpc3MiOiJodHRwczovL2lkcC5maWVsZGxpbmsudGVzdCIsImF1ZCI6ImZpZWxkbGluayIsInN1YiI6ImNsaWVudC1zeXN0ZW0iLCJzY29wZSI6ImZpZWxkbGluazpzeXN0ZW0iLCJleHAiOjQxMDI0NDQ4MDB9.xxxEhXs9zmQ0a8ia-9K-N7AEYhdODui4we8fBHDvb2j3qNJR-xUOzOSrfeC9W5CudAzDjnNi026lkgH41J-9CQ";
/// The test issuer's public key, which signed [`SYSTEM`].
const JWKS: &str = r#"{"keys":[{"kty":"OKP","crv":"Ed25519","x":"pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o","kid":"fieldlink-test"}]}"#;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Service {
    url: String,
    admin: sqlx::PgPool,
    name: String,
    runtime: tokio::runtime::Runtime,
}

/// A service on a free port over a fresh database, in development mode or not.
fn service(development: bool) -> Option<Service> {
    service_with(development, "examples/musterstadt", "catalog/example-msb")
}

fn service_with(development: bool, data: &str, catalogue: &str) -> Option<Service> {
    let Ok(url) = std::env::var("FIELDLINK_TEST_DATABASE_URL") else {
        eprintln!(
            "skipped: set FIELDLINK_TEST_DATABASE_URL (just test-db) to run the database tests"
        );
        return None;
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (admin, name, address) = runtime.block_on(async {
        let options = PgConnectOptions::from_str(&url).unwrap();
        let admin = db::connect_with(options.clone(), 1).await.unwrap();
        let name = format!("fieldlink_t_{}", uuid::Uuid::now_v7().simple());
        admin
            .execute(sqlx::raw_sql(AssertSqlSafe(format!(
                "CREATE DATABASE {name}"
            ))))
            .await
            .unwrap();
        let owner = db::connect_with(options.clone().database(&name), 2)
            .await
            .unwrap();
        let app = options
            .database(&name)
            .username("fieldlink_app")
            .password("fieldlink_app");
        let pool = db::connect_with(app, 4).await.unwrap();
        fieldlinkd::apply_schema(Some(&owner), &pool).await.unwrap();

        let mut env: BTreeMap<String, String> = BTreeMap::new();
        let mut set =
            |key: &str, value: &str| env.insert(format!("FIELDLINK_{key}"), value.to_owned());
        set("DATABASE_URL", "postgres://unused");
        set("DATA_DIR", repo().join(data).to_str().unwrap());
        set("CATALOG_DIR", repo().join(catalogue).to_str().unwrap());
        set("TOKENS_COORDINATOR", &hex(&digest(TOKEN)));
        set("MACHINES_ISSUER", "https://idp.fieldlink.test");
        set("MACHINES_AUDIENCE", "fieldlink");
        let jwks = std::env::temp_dir().join(format!("{name}-machines.jwks.json"));
        std::fs::write(&jwks, JWKS).unwrap();
        set("MACHINES_JWKS_FILE", jwks.to_str().unwrap());
        set("PUBLIC_URL", "https://fieldlink.test");
        // Development mode answers only under the address it says it listens on.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        set("LISTEN", &address.to_string());
        let blobs = std::env::temp_dir().join(format!("{name}-blobs"));
        set("BLOB_DIR", blobs.to_str().unwrap());
        if development {
            set("ENVIRONMENT", "development");
            set("CLOCK", "simulated:2026-11-19T08:00:00+01:00");
        } else {
            set("SMTP_URL", "smtp://mail.invalid");
            let key = std::env::temp_dir().join(format!("{name}-signing.key"));
            // The command a deployment uses.
            let made = std::process::Command::new(env!("CARGO_BIN_EXE_fieldlink"))
                .args(["record", "keygen", "--out", key.to_str().unwrap()])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
            set("RECORD_SIGNING_KEY_FILE", key.to_str().unwrap());
            set("RECORD_SIGNING_KEY_VALID_FROM", "2026-01-01");
            set("ACCEPTANCE_SAMPLE_KEY", &"5a".repeat(32));
        }
        let config = Config::from_parts(None, &env).unwrap();
        let loaded = fieldlinkd::load::load(&config.catalog_dir, &config.data_dir).unwrap();
        let state = fieldlinkd::with_pools(config, loaded, pool, Some(owner))
            .await
            .unwrap();
        let app = fieldlinkd::router(state);
        tokio::spawn(async move { axum::serve(listener, app).await });
        (admin, name, address)
    });
    Some(Service {
        url: format!("http://{address}"),
        admin,
        name,
        runtime,
    })
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("{}-blobs", self.name)));
        let _ =
            std::fs::remove_file(std::env::temp_dir().join(format!("{}-signing.key", self.name)));
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let _ = self
            .runtime
            .block_on(self.admin.execute(sqlx::raw_sql(AssertSqlSafe(drop))));
    }
}

fn run(args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fieldlink"));
    command.args(args).current_dir(repo());
    for (name, value) in env {
        command.env(name, value);
    }
    let out = command.output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn a_list_is_checked_then_imported_and_a_job_says_why() {
    let Some(service) = service(true) else { return };
    let list = "examples/musterstadt/liste.csv";
    let dry = ["job", "import", list, "--server", &service.url, "--dry-run"];
    let (code, stdout, stderr) = run(&dry, &[]);
    assert_eq!(
        stdout,
        "37 von 40 Zeilen sind bereit. 3 Zeilen brauchen dich.\n\
         Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf Ziffern. (4814)\n\
         Zeile 23, Spalte „Fällig bis“: Das Fälligkeitsdatum ist kein Kalendertag. (31.02.2027)\n\
         Zeile 31, Spalte „Auftragsnr.“: Die Auftragsnummer fehlt.\n\
         1 Auftrag liegt in 48231; dafür gibt es keinen Rahmenvertrag. Er landet im Eingang.\n"
    );
    assert_eq!((code, stderr.as_str()), (1, ""));
    // The workbook says the same, and a dry run can be repeated.
    let (code, again, _) = run(
        &[
            "job",
            "import",
            "examples/musterstadt/liste.xlsx",
            "--server",
            &service.url,
            "--dry-run",
        ],
        &[],
    );
    assert_eq!((code, again), (1, stdout));

    let (code, stdout, _) = run(&["job", "import", list, "--server", &service.url], &[]);
    assert_eq!(code, 1);
    assert!(
        stdout
            .starts_with("37 Aufträge importiert. 3 Zeilen brauchen dich.\nZeile 12, Spalte „PLZ“"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("Paket vorgeschlagen: 36 Zählerwechsel Strom · Elektro Meier GmbH\n"),
        "{stdout}"
    );
    // Again, with the token from the environment: nothing new.
    let (code, stdout, _) = run(
        &[
            "job",
            "import",
            list,
            "--server",
            &service.url,
            "--token-env",
            "FIELDLINK_TOKEN",
        ],
        &[("FIELDLINK_TOKEN", TOKEN)],
    );
    assert_eq!(code, 1);
    assert!(
        stdout.starts_with(
            "0 Aufträge importiert. 3 Zeilen brauchen dich.\n37 sind schon vorhanden.\n"
        ),
        "{stdout}"
    );

    let (code, stdout, stderr) = run(&["job", "why", "PM-4711", "--server", &service.url], &[]);
    assert_eq!(
        stdout,
        "Der Rahmenvertrag mit Elektro Meier GmbH deckt 48143 im Los ‚innenstadt‘ ab.\n\
         Ja: Elektro Meier GmbH darf die Arbeit am 15.12.2026 ausführen.\n"
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    let (code, stdout, _) = run(&["job", "why", "PM-4747", "--server", &service.url], &[]);
    assert_eq!(
        (code, stdout.as_str()),
        (1, "Kein Rahmenvertrag deckt 48231 ab.\n")
    );
    let (code, stdout, stderr) = run(&["job", "why", "PM-47", "--server", &service.url], &[]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert_eq!(
        stderr,
        "Einen Auftrag mit der Nummer PM-47 gibt es nicht.\n"
    );

    // A job without a result says so; one with a result prints its bytes.
    let result =
        |reference: &str| run(&["job", "result", reference, "--server", &service.url], &[]);
    let (code, stdout, stderr) = result("PM-4712");
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(stderr, "Für diesen Auftrag gibt es noch kein Ergebnis.\n");
    let (code, _, stderr) = result("PM-47");
    assert_eq!(code, 2);
    assert_eq!(
        stderr,
        "Einen Auftrag mit der Nummer PM-47 gibt es nicht.\n"
    );
    let document = r#"{"shape":"device-change.v1","outcome":"done","job":{"reference":"PM-4712"}}"#;
    service
        .runtime
        .block_on(store_result(&service.name, "PM-4712", document));
    let (code, stdout, stderr) = result("PM-4712");
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert_eq!(stdout, document);
    let help = run(&["job", "result", "--help"], &[]).1;
    assert!(help.contains("1  the job has no result yet"), "{help}");
}

/// Stores a result for a job as the owner, with the visit it belongs to.
async fn store_result(database: &str, reference: &str, document: &str) {
    let url = std::env::var("FIELDLINK_TEST_DATABASE_URL").unwrap();
    let options = PgConnectOptions::from_str(&url).unwrap().database(database);
    let owner = db::connect_with(options, 1).await.unwrap();
    let (monteur, link, visit) = (
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
    );
    let statements = [
        "INSERT INTO monteur (id, firm, person, name, created_at)
         VALUES ($1, 'elektro-meier', 'jonas-keller', 'Jonas Keller', '2026-11-19T07:00:00Z')",
        "INSERT INTO monteur_link (id, key_digest, monteur_id, created_at, expires_at)
         VALUES ($2, 'digest', $1, '2026-11-19T07:00:00Z', '2026-12-19T07:00:00Z')",
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link, state,
                            started_at, ended_at, catalog_version, captures, end_digest,
                            eligibility)
         SELECT $3, id, 1, $1, 'elektro-meier', 'jonas-keller', $2, 'submitted',
                '2026-11-19T07:00:00Z', '2026-11-19T07:20:00Z', catalog_version, '{}',
                'sha256:00', '{}'
         FROM job WHERE reference = $4",
        "INSERT INTO result (job_id, visit_id, shape, document, digest, created_at)
         SELECT id, $3, 'device-change.v1', $5, $6, '2026-11-19T07:20:00Z'
         FROM job WHERE reference = $4",
    ];
    for statement in statements {
        sqlx::query(statement)
            .bind(monteur)
            .bind(link)
            .bind(visit)
            .bind(reference)
            .bind(document)
            .bind(fieldlink_service::blobs::digest_of(document.as_bytes()))
            .execute(&owner)
            .await
            .unwrap();
    }
    owner.close().await;
}

#[test]
fn a_list_without_faults_exits_0_and_what_the_service_refuses_exits_1() {
    let Some(service) = service(true) else { return };
    let dir = std::env::temp_dir().join(format!("fieldlink-{}", uuid::Uuid::now_v7().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("gut.csv");
    std::fs::write(
        &good,
        "Auftragsnr.;Straße;Hausnr.;PLZ;Ort;Kunde;Zählernummer;Fällig bis\r\n\
         PM-1;Hauptstraße;12;48143;Musterstadt;E. Beispiel;1ESY1160123456;31.01.2027\r\n",
    )
    .unwrap();
    let good = good.to_str().unwrap();
    let (code, stdout, _) = run(
        &["job", "import", good, "--server", &service.url, "--dry-run"],
        &[],
    );
    assert_eq!((code, stdout.as_str()), (0, "1 von 1 Zeile ist bereit.\n"));
    let (code, stdout, _) = run(&["job", "import", good, "--server", &service.url], &[]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "1 Auftrag importiert.\nPaket vorgeschlagen: 1 Zählerwechsel Strom · Elektro Meier GmbH\n"
    );

    let picture = dir.join("bild.png");
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\x00\x00").unwrap();
    let (code, stdout, stderr) = run(
        &[
            "job",
            "import",
            picture.to_str().unwrap(),
            "--server",
            &service.url,
        ],
        &[],
    );
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "Die Datei ist keine Tabelle. Angenommen werden CSV aus Excel und XLSX.\n"
    );

    // No answer: a file that is not there, a service that is not there.
    let (code, _, stderr) = run(
        &["job", "import", "nirgends.csv", "--server", &service.url],
        &[],
    );
    assert_eq!(
        (code, stderr.as_str()),
        (2, "Die Datei nirgends.csv ist nicht lesbar.\n")
    );
    let (code, _, stderr) = run(
        &["job", "import", good, "--server", "http://127.0.0.1:9"],
        &[],
    );
    assert_eq!(
        (code, stderr.as_str()),
        (
            2,
            "Der Dienst unter http://127.0.0.1:9 ist nicht erreichbar.\n"
        )
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn outside_development_mode_the_token_comes_from_the_environment() {
    let Some(service) = service(false) else {
        return;
    };
    let list = "examples/musterstadt/liste.csv";
    let (code, stdout, stderr) = run(
        &["job", "import", list, "--server", &service.url, "--dry-run"],
        &[],
    );
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.contains("--token-env"), "{stderr}");
    let args = [
        "job",
        "import",
        list,
        "--server",
        &service.url,
        "--dry-run",
        "--token-env",
        "T",
    ];
    let (code, _, stderr) = run(&args, &[("T", "not-the-token-0123456789abcdefghijklmn")]);
    assert_eq!(code, 1);
    assert!(
        stderr.starts_with("Die Anfrage braucht ein gültiges Zugangstoken"),
        "{stderr}"
    );
    assert!(!stderr.contains("not-the-token"));
    // The sample list's due days lie in the future of the real clock or they do not;
    // either way the service answers and the command reports rows.
    let (code, stdout, _) = run(&args, &[("T", TOKEN)]);
    assert!(code == 1 && stdout.contains("von 40 Zeilen"), "{stdout}");
    let (code, _, stderr) = run(&args[..7], &[]);
    assert_eq!(code, 2);
    assert!(stderr.is_empty() || stderr.contains("error"), "{stderr}");
}

#[test]
fn play_prints_each_step_and_a_production_service_is_no_playground() {
    let Some(road) = service(true) else { return };
    let (code, out, err) = run(&["play", "--until", "sealed", "--server", &road.url], &[]);
    assert_eq!(code, 0, "{err}");
    for line in [
        "── Paket vergeben · ",
        "── Eingereicht · ",
        "Abnahme bis 03.12.2026: 10 Arbeitstage in Nordrhein-Westfalen.",
        "── Abnahme abgewartet · ",
        "── Abrechnung abgeschlossen · ",
        "Abrechnung: elektro-meier-2026-w49",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let (code, latest, err) = run(&["job", "result", "PM-4712", "--server", &road.url], &[]);
    assert_eq!(code, 0, "{err}");
    let document: serde_json::Value = serde_json::from_str(&latest).unwrap();
    let visit = document["visit"]["id"].as_str().unwrap();
    let job = document["job"]["id"].as_str().unwrap();
    let (code, immutable, err) = run(
        &[
            "job", "result", "PM-4712", "--visit", visit, "--server", &road.url,
        ],
        &[],
    );
    assert_eq!(code, 0, "{err}");
    let response = ureq::get(format!("{}/api/v1/jobs/{job}/results/{visit}", road.url))
        .header("Authorization", format!("Bearer {TOKEN}"))
        .call()
        .unwrap();
    assert_eq!(
        response.headers()["etag"],
        format!(
            "\"{}\"",
            fieldlink_service::blobs::digest_of(immutable.as_bytes())
        )
    );
    assert_eq!(immutable, latest);
    // The bundle of the road, exported and verified.
    let dir = std::env::temp_dir().join(format!("{}-out", road.name));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("record.zip");
    let file = file.to_str().unwrap();
    let (code, _, err) = run(
        &[
            "record", "export", "--last", "--server", &road.url, "--out", file,
        ],
        &[("FIELDLINK_TOKEN", "")],
    );
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(
        &[
            "record", "export", "PM-4712", "--server", &road.url, "--out", file,
        ],
        &[("FIELDLINK_TOKEN", "")],
    );
    assert_eq!(code, 1);
    assert!(err.contains("gibt es schon"), "{err}");
    let (code, out, _) = run(&["record", "verify", file], &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Entwicklungsschlüssel"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);

    drop(road);
    let Some(production) = self::service(false) else {
        return;
    };
    let (code, _, err) = run(
        &["play", "--until", "sealed", "--server", &production.url],
        &[],
    );
    assert_eq!(code, 2);
    assert_eq!(err.trim(), "Dieser Dienst ist nicht im Entwicklungsmodus.");
}
