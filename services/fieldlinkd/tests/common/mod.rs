//! Test harness: one fresh database per test, the schema applied by the owner role,
//! the service connected as the runtime role, exactly as it runs.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use fieldlink_service::auth::{digest, hex};
use fieldlink_service::{Config, db};
use fieldlinkd::{AppState, load};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPool};
use sqlx::{AssertSqlSafe, Executor};
use tower::ServiceExt;
use uuid::Uuid;

pub const COORDINATOR: &str = "test-coordinator-token-0123456789abcdef";
/// The client's system: an access token of the test issuer with scope
/// `fieldlink:system`, `sub` `client-system`, valid until 2100.
pub const SYSTEM: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6ImF0K2p3dCIsImtpZCI6ImZpZWxkbGluay10ZXN0In0.eyJpc3MiOiJodHRwczovL2lkcC5maWVsZGxpbmsudGVzdCIsImF1ZCI6ImZpZWxkbGluayIsInN1YiI6ImNsaWVudC1zeXN0ZW0iLCJzY29wZSI6ImZpZWxkbGluazpzeXN0ZW0iLCJleHAiOjQxMDI0NDQ4MDB9.xxxEhXs9zmQ0a8ia-9K-N7AEYhdODui4we8fBHDvb2j3qNJR-xUOzOSrfeC9W5CudAzDjnNi026lkgH41J-9CQ";
/// A reader of events: scope `fieldlink:subscriber`, `sub` `event-reader`.
pub const SUBSCRIBER: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6ImF0K2p3dCIsImtpZCI6ImZpZWxkbGluay10ZXN0In0.eyJpc3MiOiJodHRwczovL2lkcC5maWVsZGxpbmsudGVzdCIsImF1ZCI6ImZpZWxkbGluayIsInN1YiI6ImV2ZW50LXJlYWRlciIsInNjb3BlIjoiZmllbGRsaW5rOnN1YnNjcmliZXIiLCJleHAiOjQxMDI0NDQ4MDB9.LtiKQXj3N4nKqdyYzik8b6Bk1Qq_B6Xx5odfWTSnpmKGoXl3c6cSrDZ3MBdaIzNDuvwxe0pw-Wi9NBN0Sog_BQ";
/// The test issuer's public key, which signed both.
pub const JWKS: &str = r#"{"keys":[{"kty":"OKP","crv":"Ed25519","x":"pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o","kid":"fieldlink-test"}]}"#;

/// The test issuer's key set as a file beside the directory `dir`, for
/// `machines.jwks_file`.
pub fn jwks_file(dir: &std::path::Path) -> PathBuf {
    let path = PathBuf::from(format!("{}.jwks.json", dir.display()));
    std::fs::write(&path, JWKS).unwrap();
    path
}
/// The simulated start: Thursday 19 November 2026, 08:00 in Berlin.
pub const START: &str = "2026-11-19T08:00:00+01:00";
pub const PUBLIC_URL: &str = "https://fieldlink.test";

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn sample_dir() -> PathBuf {
    repo().join("examples/musterstadt")
}

/// The sample list with every due date before `today` (ISO) moved to two weeks after it:
/// production runs on the real clock, and the import refuses a deadline in the past.
pub fn due_from(list: &[u8], today: &str) -> Vec<u8> {
    // `dd.mm.yyyy` as `yyyy-mm-dd`, which orders as text.
    let iso = |field: &[u8]| match field {
        [d1, d2, b'.', m1, m2, b'.', y1, y2, y3, y4] => {
            let iso = [*y1, *y2, *y3, *y4, b'-', *m1, *m2, b'-', *d1, *d2];
            iso.iter()
                .all(|byte| byte.is_ascii_digit() || *byte == b'-')
                .then(|| String::from_utf8(iso.to_vec()).unwrap())
        }
        _ => None,
    };
    let later = time::Date::parse(today, &time::format_description::well_known::Iso8601::DATE)
        .unwrap()
        + time::Duration::days(14);
    let later = format!(
        "{:02}.{:02}.{}",
        later.day(),
        u8::from(later.month()),
        later.year()
    );
    let mut out = Vec::with_capacity(list.len());
    for field in list.split_inclusive(|byte| matches!(byte, b';' | b'\r' | b'\n')) {
        let (value, end) = field.split_at(
            field.len() - usize::from(matches!(field.last(), Some(b';' | b'\r' | b'\n'))),
        );
        match iso(value) {
            Some(due) if due.as_str() < today => out.extend_from_slice(later.as_bytes()),
            _ => out.extend_from_slice(value),
        }
        out.extend_from_slice(end);
    }
    out
}

pub fn sample(name: &str) -> Vec<u8> {
    std::fs::read(sample_dir().join(name)).unwrap()
}

/// A copy of the sample data directory with one file's text changed.
pub fn data_dir_with(file: &str, change: impl Fn(&str) -> String) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fieldlink-test-{}", Uuid::now_v7().simple()));
    for sub in ["firms", "frameworks"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for name in [
        "auftraggeber.toml",
        "firms/elektro-meier.toml",
        "frameworks/elektro-meier.toml",
    ] {
        let text = std::fs::read_to_string(sample_dir().join(name)).unwrap();
        let text = if name == file { change(&text) } else { text };
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

/// How a test wants its service.
pub struct Options {
    pub development: bool,
    pub data_dir: PathBuf,
    pub catalog_dir: PathBuf,
    /// A directory of the test's own, removed when its service is closed.
    pub blob_dir: PathBuf,
    /// The `host:port` pairs a subscription may name although they are not public.
    pub allow_hosts: Vec<String>,
    /// Where the service says it listens.
    pub listen: Option<String>,
    /// The resolver of delivery addresses, in place of the system's.
    pub lookup: Option<Arc<dyn fieldlink_service::outbound::Lookup>>,
    /// Whether a sign-in proxy names the coordinator by `x-forwarded-user` and
    /// `x-forwarded-preferred-username`.
    pub operator: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            development: true,
            data_dir: sample_dir(),
            catalog_dir: repo().join("catalog/example-msb"),
            blob_dir: std::env::temp_dir()
                .join(format!("fieldlink-test-blobs-{}", Uuid::now_v7().simple())),
            allow_hosts: Vec::new(),
            listen: None,
            lookup: None,
            operator: false,
        }
    }
}

pub fn config(options: &Options, database_url: &str) -> Config {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut set = |key: &str, value: &str| env.insert(format!("FIELDLINK_{key}"), value.to_owned());
    set("DATABASE_URL", database_url);
    set("DATA_DIR", options.data_dir.to_str().unwrap());
    set("CATALOG_DIR", options.catalog_dir.to_str().unwrap());
    set("TOKENS_COORDINATOR", &hex(&digest(COORDINATOR)));
    set("MACHINES_ISSUER", "https://idp.fieldlink.test");
    set("MACHINES_AUDIENCE", "fieldlink");
    set(
        "MACHINES_JWKS_FILE",
        jwks_file(&options.blob_dir).to_str().unwrap(),
    );
    set("BLOB_DIR", options.blob_dir.to_str().unwrap());
    set("PUBLIC_URL", PUBLIC_URL);
    if !options.allow_hosts.is_empty() {
        set("WEBHOOKS_ALLOW_HOSTS", &options.allow_hosts.join(","));
    }
    if let Some(listen) = &options.listen {
        set("LISTEN", listen);
    }
    if options.operator {
        set("OPERATOR_HEADER", "x-forwarded-user");
        set("OPERATOR_NAME_HEADER", "x-forwarded-preferred-username");
    }
    if options.development {
        set("ENVIRONMENT", "development");
        set("CLOCK", &format!("simulated:{START}"));
    } else {
        set("SMTP_URL", "smtp://mail.invalid");
        set(
            "RECORD_SIGNING_KEY_FILE",
            signing_key(&options.blob_dir).to_str().unwrap(),
        );
        set("RECORD_SIGNING_KEY_VALID_FROM", "2026-01-01");
        set("ACCEPTANCE_SAMPLE_KEY", &"5a".repeat(32));
    }
    Config::from_parts(None, &env).unwrap()
}

/// A signing key file of production's form beside the test's blob directory: the
/// deployment's own, readable by its owner alone.
pub fn signing_key(blobs: &std::path::Path) -> PathBuf {
    let path = blobs.with_extension("signing.key");
    if !path.exists() {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        // As `fieldlink record keygen` writes it: 64 hex digits, mode 0600.
        let seed: [u8; 32] = std::array::from_fn(|n| u8::try_from(n).unwrap_or(0) ^ 0xa5);
        std::fs::write(&path, format!("{}\n", fieldlink_core::keys::hex(&seed))).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    path
}

pub struct Ctx {
    pub app: Router,
    pub state: AppState,
    /// The runtime role.
    pub pool: PgPool,
    /// The owner role.
    pub owner: PgPool,
    pub admin: PgPool,
    pub name: String,
    /// Public so that a test may restart the service over the same database.
    pub cleanup: Cleanup,
}

/// Drops a test's database and blob directory when the test ends without
/// [`Ctx::close`]: by a panic, or by a test that never closes.
pub struct Cleanup {
    admin: PgConnectOptions,
    name: String,
    blobs: PathBuf,
    armed: bool,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.blobs);
        let _ = std::fs::remove_file(self.blobs.with_extension("signing.key"));
        let (admin, drop) = (
            self.admin.clone(),
            format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name),
        );
        // The test's own runtime may be the one unwinding: this one is the guard's.
        let dropped = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?;
            runtime.block_on(async {
                let admin = db::connect_with(admin, 1).await.ok()?;
                admin.execute(sqlx::raw_sql(AssertSqlSafe(drop))).await.ok()
            })
        })
        .join();
        if !matches!(dropped, Ok(Some(_))) {
            eprintln!(
                "the test database {} was not dropped: just db-clean",
                self.name
            );
        }
    }
}

/// An answer: status, headers and body.
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// A fresh database and a service over it, or `None` (and a message) when no test
/// database is configured.
pub async fn ctx_with(options: Options) -> Option<Ctx> {
    let Ok(url) = std::env::var("FIELDLINK_TEST_DATABASE_URL") else {
        eprintln!(
            "skipped: set FIELDLINK_TEST_DATABASE_URL (just test-db) to run the database tests"
        );
        return None;
    };
    let admin_options = PgConnectOptions::from_str(&url).expect("FIELDLINK_TEST_DATABASE_URL");
    let admin = db::connect_with(admin_options.clone(), 1)
        .await
        .expect("admin connection");
    let name = format!("fieldlink_t_{}", Uuid::now_v7().simple());
    admin
        .execute(sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE {name}"
        ))))
        .await
        .expect("create database");
    let cleanup = Cleanup {
        admin: admin_options.clone(),
        name: name.clone(),
        blobs: options.blob_dir.clone(),
        armed: true,
    };
    let owner = db::connect_with(admin_options.clone().database(&name), 2)
        .await
        .expect("owner");
    let runtime = admin_options
        .database(&name)
        .username("fieldlink_app")
        .password("fieldlink_app");
    let pool = db::connect_with(runtime, 8)
        .await
        .expect("runtime connection");
    fieldlinkd::apply_schema(Some(&owner), &pool)
        .await
        .expect("schema");
    let config = config(&options, "postgres://unused");
    let loaded = load::load(&config.catalog_dir, &config.data_dir).expect("sample data");
    let lookup = options
        .lookup
        .clone()
        .unwrap_or_else(|| Arc::new(fieldlink_service::outbound::System));
    let migrations = Some(owner.clone());
    let state = fieldlinkd::with_lookup(config, loaded, pool.clone(), migrations, lookup)
        .await
        .expect("state");
    Some(Ctx {
        app: fieldlinkd::router(state.clone()),
        state,
        pool,
        owner,
        admin,
        name,
        cleanup,
    })
}

pub async fn ctx() -> Option<Ctx> {
    ctx_with(Options::default()).await
}

pub fn bearer(token: &str) -> (&'static str, String) {
    ("authorization", format!("Bearer {token}"))
}

impl Ctx {
    /// Drops the test's database.
    pub async fn close(mut self) {
        self.pool.close().await;
        self.owner.close().await;
        self.state.pool.close().await;
        let _ = std::fs::remove_dir_all(&self.state.config.blob_dir);
        let _ = std::fs::remove_file(self.state.config.blob_dir.with_extension("signing.key"));
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        if self
            .admin
            .execute(sqlx::raw_sql(AssertSqlSafe(drop)))
            .await
            .is_ok()
        {
            self.cleanup.armed = false;
        }
    }

    pub async fn send(&self, request: Request<Body>) -> Answer {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        Answer {
            status,
            headers,
            bytes,
        }
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<Value>,
    ) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let request = match body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        };
        self.send(request.unwrap()).await
    }

    /// A request as the coordinator, named as a sign-in proxy would name her; the
    /// name is read only where the service is told to.
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let headers = [
            bearer(COORDINATOR),
            ("x-forwarded-user", "u-test".to_owned()),
        ];
        let answer = self.request(method, path, &headers, body).await;
        (answer.status, answer.json())
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, body) = self.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "GET {path}: {body}");
        body
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        let (status, answer) = self.call("POST", path, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "POST {path}: {answer}");
        answer
    }

    /// Uploads a spreadsheet as the coordinator.
    pub async fn upload(&self, file_name: &str, bytes: &[u8]) -> Answer {
        let boundary = "fieldlink-test-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/arrivals")
            .header("authorization", format!("Bearer {COORDINATOR}"))
            .header("x-forwarded-user", "u-test")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        self.send(request).await
    }

    /// Uploads and commits a spreadsheet; the result of the commit.
    pub async fn import(&self, file_name: &str, bytes: &[u8]) -> Value {
        let upload = self.upload(file_name, bytes).await;
        assert_eq!(upload.status, StatusCode::OK, "{}", upload.text());
        let id = upload.json()["id"].as_str().unwrap().to_owned();
        self.post(&format!("/api/v1/arrivals/{id}/commit"), json!({}))
            .await
    }

    /// Imports the sample list and calls its package off; the package's id and the key
    /// of the link in the e-mail.
    pub async fn called_off_sample(&self) -> (String, String) {
        let result = self.import("liste.csv", &sample("liste.csv")).await;
        let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
        self.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
            .await;
        (package, self.offer_key().await)
    }

    /// The key of the link in the newest e-mail.
    pub async fn offer_key(&self) -> String {
        let text: String = sqlx::query_scalar("SELECT text FROM mail ORDER BY id DESC LIMIT 1")
            .fetch_one(&self.pool)
            .await
            .unwrap();
        let link = text
            .split_whitespace()
            .find(|word| word.starts_with(PUBLIC_URL))
            .unwrap();
        link.rsplit('/').next().unwrap().to_owned()
    }

    /// The key of the workspace link in the newest e-mail that carries one.
    pub async fn mailed_firm_key(&self) -> String {
        let text: String = sqlx::query_scalar(
            "SELECT text FROM mail WHERE firm_link_id IS NOT NULL ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let link = text
            .split_whitespace()
            .find(|word| word.starts_with(PUBLIC_URL))
            .unwrap();
        link.rsplit('#').next().unwrap().to_owned()
    }

    /// Calls a package off and takes it as its firm.
    pub async fn take(&self, package: &str) {
        self.post(&format!("/api/v1/packages/{package}/call-off"), json!({}))
            .await;
        let key = self.offer_key().await;
        let taken = self
            .request(
                "POST",
                &format!("/api/v1/offers/{key}/take"),
                &[("origin", PUBLIC_URL.to_owned())],
                Some(json!({})),
            )
            .await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.text());
    }

    /// Imports the sample list and has its firm take the package: 40 placed jobs of
    /// `elektro-meier`. The package's id.
    pub async fn taken_sample(&self) -> String {
        let list = due_from(&sample("liste.csv"), &self.state.today().iso());
        let result = self.import("liste.csv", &list).await;
        let package = result["packages"][0]["id"].as_str().unwrap().to_owned();
        self.take(&package).await;
        package
    }

    /// A request with a link key, or any other token, as its credential.
    pub async fn with(&self, key: &str, method: &str, path: &str, body: Option<Value>) -> Answer {
        self.request(method, path, &[bearer(key)], body).await
    }

    /// The ids of the placed jobs of a street, by house number.
    pub async fn street_jobs(&self, street: &str) -> Vec<Uuid> {
        sqlx::query_scalar(
            "SELECT id FROM job WHERE street = $1 AND state = 'placed'
             ORDER BY lpad(substring(house_number from '^[0-9]*'), 20, '0'), house_number, id",
        )
        .bind(street)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// Gives jobs to a Monteur for a day, as the firm's workspace stores it.
    pub async fn assign(&self, monteur: Uuid, jobs: &[Uuid], day: &str) {
        let day = fieldlinkd::state::sql_date(fieldlink_core::Date::parse(day).unwrap());
        sqlx::query(
            "INSERT INTO assignment (job_id, monteur_id, day, assigned_at)
             SELECT job_id, $2, $3, $4 FROM unnest($1::uuid[]) AS job_id
             ON CONFLICT (job_id) DO UPDATE SET monteur_id = EXCLUDED.monteur_id, day = EXCLUDED.day",
        )
        .bind(jobs)
        .bind(monteur)
        .bind(day)
        .bind(self.state.clock.now())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// Begins a visit with a Monteur's key; the visit's id.
    pub async fn start(&self, key: &str, job: Uuid) -> Uuid {
        let path = format!("/api/v1/field/jobs/{job}/visit");
        let answer = self.with(key, "POST", &path, Some(json!({}))).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text());
        answer.json()["id"].as_str().unwrap().parse().unwrap()
    }

    /// Uploads bytes as the photo of a capture.
    pub async fn put_photo(&self, key: &str, visit: Uuid, capture: &str, bytes: Vec<u8>) -> Answer {
        let request = Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/field/visits/{visit}/photos/{capture}"))
            .header("authorization", format!("Bearer {key}"))
            .header(header::CONTENT_TYPE, "image/jpeg")
            .body(Body::from(bytes))
            .unwrap();
        self.send(request).await
    }

    /// Uploads a sample photo for a capture; the digest of what was stored.
    pub async fn stored_photo(&self, key: &str, visit: Uuid, capture: &str, name: &str) -> String {
        let answer = self.put_photo(key, visit, capture, photo(name)).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text());
        answer.json()["digest"].as_str().unwrap().to_owned()
    }

    /// A live workspace link of `firm`, stored as the service stores one; its key.
    pub async fn firm_key(&self, firm: &str) -> String {
        let (key, digest) = fieldlink_service::links::mint(fieldlink_service::links::Kind::Firm)
            .expect("random bytes");
        let now = self.state.clock.now();
        sqlx::query(
            "INSERT INTO firm_link (id, key_digest, firm, created_at, expires_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(Uuid::now_v7())
        .bind(digest)
        .bind(firm)
        .bind(now)
        .bind(now + time::Duration::days(90))
        .execute(&self.pool)
        .await
        .unwrap();
        key
    }

    /// A Monteur for `person` of `firm` with a live link; his key, his id and the
    /// link's id.
    pub async fn monteur_key(&self, firm: &str, person: &str) -> (String, Uuid, Uuid) {
        let (key, digest) = fieldlink_service::links::mint(fieldlink_service::links::Kind::Monteur)
            .expect("random bytes");
        let now = self.state.clock.now();
        let monteur: Uuid = sqlx::query_scalar(
            "INSERT INTO monteur (id, firm, person, name, created_at) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (firm, person) DO UPDATE SET name = EXCLUDED.name RETURNING id",
        )
        .bind(Uuid::now_v7())
        .bind(firm)
        .bind(person)
        .bind(person)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE monteur_link SET ended_at = $2 WHERE monteur_id = $1 AND ended_at IS NULL",
        )
        .bind(monteur)
        .bind(now)
        .execute(&self.pool)
        .await
        .unwrap();
        let link = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO monteur_link (id, key_digest, monteur_id, created_at, expires_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(link)
        .bind(digest)
        .bind(monteur)
        .bind(now)
        .bind(now + time::Duration::days(30))
        .execute(&self.pool)
        .await
        .unwrap();
        (key, monteur, link)
    }

    /// Starts and submits a visit of `job` with the sample photos and the job's serial;
    /// the visit's id.
    pub async fn submit(&self, key: &str, job: Uuid) -> Uuid {
        let visit = self.start(key, job).await;
        let old = self
            .stored_photo(key, visit, "old-photo", "alt-zaehler.jpg")
            .await;
        let new = self
            .stored_photo(key, visit, "new-photo", "neu-zaehler.jpg")
            .await;
        let (serial, document): (Option<String>, Value) =
            sqlx::query_as("SELECT serial, document FROM job WHERE id = $1")
                .bind(job)
                .fetch_one(&self.pool)
                .await
                .unwrap();
        let mut registers: Vec<String> = document["registers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|register| register["code"].as_str().map(str::to_owned))
            .collect();
        if registers.is_empty() {
            registers.push("1.8.0".to_owned());
        }
        let mut body = submission(&serial.unwrap_or_default(), &old, &new);
        for (capture, value) in [("old-reading", "45210.5"), ("new-reading", "0")] {
            let values: serde_json::Map<String, Value> = registers
                .iter()
                .map(|code| (code.clone(), json!(value)))
                .collect();
            body["captures"][capture]["values"] = Value::Object(values);
        }
        let path = format!("/api/v1/field/visits/{visit}/submit");
        let answer = self.with(key, "POST", &path, Some(body)).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        visit
    }

    /// Ends a visit of `job` with an outcome whose responsible party is `party`
    /// (`nobody-home` → nobody, `no-access`/`room-locked` → customer); the visit's id.
    /// A `photo` of `"sample"` is replaced by the sample photo of a door, uploaded.
    pub async fn fail(&self, key: &str, job: Uuid, mut outcome: Value) -> Uuid {
        let visit = self.start(key, job).await;
        if outcome["photo"] == "sample" {
            let digest = self.stored_photo(key, visit, "outcome", "tuer.jpg").await;
            outcome["photo"] = json!(digest);
        }
        let path = format!("/api/v1/field/visits/{visit}/outcome");
        let answer = self.with(key, "POST", &path, Some(outcome)).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        visit
    }

    /// The sample taken by its firm and Jonas Keller's key with PM-4712 and the
    /// other jobs of its building assigned to him for today.
    pub async fn road(&self) -> Road {
        self.taken_sample().await;
        let (key, monteur, _) = self.monteur_key("elektro-meier", "jonas-keller").await;
        let jobs: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM job WHERE state = 'placed' ORDER BY reference")
                .fetch_all(&self.pool)
                .await
                .unwrap();
        let today = self.state.today().iso();
        self.assign(monteur, &jobs, &today).await;
        let job = self.job_of("PM-4712").await;
        Road { key, monteur, job }
    }

    /// Runs `sql` as an operator would change an insert-only table: as the owner, with
    /// the tables' triggers disabled for the transaction.
    pub async fn operator(&self, sql: &str) {
        const TABLES: [&str; 9] = [
            "framework_version",
            "notice",
            "acceptance",
            "objection",
            "statement",
            "statement_line",
            "statement_payment",
            "line_objection",
            "objection_answer",
        ];
        let toggle = |what: &str| {
            TABLES.iter().fold(String::new(), |mut out, table| {
                use std::fmt::Write as _;
                let _ = write!(out, "ALTER TABLE {table} {what} TRIGGER USER; ");
                out
            })
        };
        let (off, on) = (toggle("DISABLE"), toggle("ENABLE"));
        let script = format!("BEGIN; {off}{sql}; {on}COMMIT;");
        self.owner
            .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(script)))
            .await
            .unwrap();
    }

    /// The id of the job of a reference.
    pub async fn job_of(&self, reference: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM job WHERE reference = $1")
            .bind(reference)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// Sets the simulated clock and runs the passes, as the development route does.
    pub async fn clock_to(&self, at: &str) {
        let at = time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339)
            .unwrap();
        self.state.clock.set(&self.pool, at).await.unwrap();
        fieldlinkd::passes::run(&self.state).await;
    }

    pub async fn count(&self, table: &'static str) -> i64 {
        let query = match table {
            "job" => "SELECT COUNT(*) FROM job",
            "result" => "SELECT COUNT(*) FROM result",
            "catalog_version" => "SELECT COUNT(*) FROM catalog_version",
            "package" => "SELECT COUNT(*) FROM package",
            "event" => "SELECT COUNT(*) FROM event",
            "work_order" => "SELECT COUNT(*) FROM work_order",
            "job_history" => "SELECT COUNT(*) FROM job_history",
            "mail" => "SELECT COUNT(*) FROM mail",
            "offer_link" => "SELECT COUNT(*) FROM offer_link",
            "arrival" => "SELECT COUNT(*) FROM arrival",
            "idempotency_key" => "SELECT COUNT(*) FROM idempotency_key",
            "erasure" => "SELECT COUNT(*) FROM erasure",
            "day_request" => "SELECT COUNT(*) FROM day_request",
            other => panic!("no count for {other}"),
        };
        sqlx::query_scalar(query)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

/// The sample's road: Jonas Keller's key, his id and PM-4712.
pub struct Road {
    pub key: String,
    pub monteur: Uuid,
    pub job: Uuid,
}

/// A copy of the example catalogue with another threshold for the check `sharp`.
pub fn catalog_with_threshold(threshold: u32) -> PathBuf {
    let from = repo().join("catalog/example-msb");
    let dir = std::env::temp_dir().join(format!("fieldlink-test-cat-{}", Uuid::now_v7().simple()));
    for sub in ["jobs", "tests"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for name in [
        "catalog.toml",
        "jobs/zaehlerwechsel.toml",
        "tests/eligibility.toml",
        "tests/completeness.toml",
    ] {
        let text = std::fs::read_to_string(from.join(name)).unwrap();
        let text = text.replace("threshold = 100", &format!("threshold = {threshold}"));
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

/// A sample photo of `examples/musterstadt/fotos`.
pub fn photo(name: &str) -> Vec<u8> {
    sample(&format!("fotos/{name}"))
}

/// A complete submission for the sample job type: the old meter's serial as typed,
/// two registers and the two photos by their digests.
pub fn submission(old_serial: &str, old_photo: &str, new_photo: &str) -> Value {
    json!({
        "captures": {
            "old-serial": { "kind": "scan", "value": old_serial, "entered": "typed" },
            "old-reading": { "kind": "reading", "values": { "1.8.1": "45210.5", "1.8.2": "1200" } },
            "old-photo": { "kind": "photo", "digest": old_photo, "kept": null },
            "new-serial": { "kind": "scan", "value": "{V1\r\nAA1ESY1160777001\r\n}", "entered": "scanned" },
            "new-reading": { "kind": "reading", "values": { "1.8.1": "0", "1.8.2": "0" } },
            "new-photo": { "kind": "photo", "digest": new_photo, "kept": null },
            "marks": { "kind": "choice", "option": "intact" }
        }
    })
}

/// A drawn picture without an edge: never sharp, and another picture for every shade.
pub fn blurred(shade: u8) -> Vec<u8> {
    let (width, height) = (640_u16, 480_u16);
    let pixels = vec![shade; usize::from(width) * usize::from(height)];
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 80)
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Luma)
        .unwrap();
    out
}

/// The contract's job document with another reference.
pub fn document(reference: &str) -> Value {
    json!({
        "type": "zaehlerwechsel",
        "reference": reference,
        "assets": ["DE0005620000000000000000000012345"],
        "not_before": "2026-12-01",
        "due": "2027-01-31",
        "site": { "street": "Hauptstraße", "house_number": "12", "addition": "a",
                  "postcode": "48143", "town": "Musterstadt" },
        "customer": { "name": "E. Beispiel" },
        "device": { "serial": "1ESY1160123456" },
        "registers": [{ "code": "1.8.1", "unit": "kWh" }, { "code": "1.8.2", "unit": "kWh" }],
        "facts": []
    })
}

/// Collects what the service logs while the guard lives. The tests run on one
/// thread each, so the thread's default subscriber sees every line.
pub struct Logs {
    buffer: Arc<Mutex<Vec<u8>>>,
    _guard: tracing::subscriber::DefaultGuard,
}

#[derive(Clone)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn capture_logs() -> Logs {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let sink = Sink(buffer.clone());
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .finish();
    Logs {
        buffer,
        _guard: tracing::subscriber::set_default(subscriber),
    }
}

impl Logs {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.buffer.lock().unwrap()).into_owned()
    }
}

/// What a test receiver got.
#[derive(Debug, Clone)]
pub struct Got {
    pub path: String,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Got {
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// How a test receiver answers: a status and headers.
pub type Reply = (u16, Vec<(&'static str, String)>);

/// A receiver on the loopback interface that keeps what it gets and answers `204`,
/// or what the test queued for it.
#[derive(Clone)]
pub struct Receiver {
    pub addr: std::net::SocketAddr,
    got: Arc<Mutex<Vec<Got>>>,
    replies: Arc<Mutex<std::collections::VecDeque<Reply>>>,
    always: Arc<Mutex<Option<Reply>>>,
}

impl Receiver {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let receiver = Self {
            addr: listener.local_addr().unwrap(),
            got: Arc::default(),
            replies: Arc::default(),
            always: Arc::default(),
        };
        let own = receiver.clone();
        let app = Router::new().fallback(move |request: Request<Body>| {
            let own = own.clone();
            async move {
                let (parts, body) = request.into_parts();
                let body = body.collect().await.unwrap().to_bytes().to_vec();
                own.got.lock().unwrap().push(Got {
                    path: parts.uri.to_string(),
                    headers: parts.headers,
                    body,
                });
                let queued = own.replies.lock().unwrap().pop_front();
                let (status, headers) = queued
                    .or_else(|| own.always.lock().unwrap().clone())
                    .unwrap_or((204, Vec::new()));
                let mut response = axum::response::Response::builder().status(status);
                for (name, value) in headers {
                    response = response.header(name, value);
                }
                response.body(Body::from("not kept")).unwrap()
            }
        });
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        receiver
    }

    /// `127.0.0.1:port`, as `webhooks.allow_hosts` lists it.
    pub fn host(&self) -> String {
        self.addr.to_string()
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// Answers the next request with this.
    pub fn next(&self, status: u16, headers: Vec<(&'static str, String)>) {
        self.replies.lock().unwrap().push_back((status, headers));
    }

    /// Answers every request with this status from now on.
    pub fn always(&self, status: u16) {
        *self.always.lock().unwrap() = Some((status, Vec::new()));
    }

    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

/// A resolver that answers from a table: for each name its answers in turn, the
/// last one for good. A name that is not in the table does not resolve.
#[derive(Debug, Default)]
pub struct Names(pub Mutex<BTreeMap<String, Vec<Vec<std::net::IpAddr>>>>);

impl Names {
    pub fn with(names: &[(&str, &[&[&str]])]) -> Arc<Self> {
        let table = names.iter().map(|(name, answers)| {
            let answers = answers
                .iter()
                .map(|answer| answer.iter().map(|ip| ip.parse().unwrap()).collect());
            ((*name).to_owned(), answers.collect())
        });
        Arc::new(Self(Mutex::new(table.collect())))
    }
}

impl fieldlink_service::outbound::Lookup for Names {
    fn lookup<'a>(
        &'a self,
        host: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = std::io::Result<Vec<std::net::IpAddr>>> + Send + 'a>>
    {
        let mut table = self.0.lock().unwrap();
        let answer = table.get_mut(host).map(|answers| {
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            }
        });
        Box::pin(async move {
            answer.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such name"))
        })
    }
}

/// A subscription made by the coordinator; its id and its secret.
pub async fn subscribe(ctx: &Ctx, name: &str, url: &str, areas: &[&str]) -> (String, String) {
    let body = json!({ "name": name, "url": url, "filters": filter::list(areas) });
    let (status, made) = ctx.call("POST", "/api/v1/subscriptions", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id = made["subscription"]["id"].as_str().unwrap().to_owned();
    (id, made["secret"].as_str().unwrap().to_owned())
}

/// The event types as text, as the tests compare them with JSON.
#[allow(dead_code, reason = "each test uses some")]
pub mod catalog {
    use fieldlinkd::kinds as k;

    pub const JOB_CREATED: &str = k::JOB_CREATED.as_str();
    pub const JOB_PLACED: &str = k::JOB_PLACED.as_str();
    pub const JOB_UNPLACED: &str = k::JOB_UNPLACED.as_str();
    pub const JOB_CANCELLED: &str = k::JOB_CANCELLED.as_str();
    pub const JOB_SUBMITTED: &str = k::JOB_SUBMITTED.as_str();
    pub const JOB_FAILED: &str = k::JOB_FAILED.as_str();
    pub const JOB_ACCEPTED: &str = k::JOB_ACCEPTED.as_str();
    pub const JOB_RETURNED: &str = k::JOB_RETURNED.as_str();
    pub const STATEMENT_SEALED: &str = k::STATEMENT_SEALED.as_str();
    pub const STATEMENT_PAID: &str = k::STATEMENT_PAID.as_str();
    pub const VISIT_FAILED: &str = k::VISIT_FAILED.as_str();
    pub const VISIT_SCHEDULED: &str = k::VISIT_SCHEDULED.as_str();
    pub const VISIT_CANCELLED: &str = k::VISIT_CANCELLED.as_str();
    pub const PACKAGE_OFFERED: &str = k::PACKAGE_OFFERED.as_str();
    pub const PACKAGE_TAKEN: &str = k::PACKAGE_TAKEN.as_str();
    pub const PACKAGE_UNPLACED: &str = k::PACKAGE_UNPLACED.as_str();
    pub const ERASURE_CONFIRMED: &str = k::ERASURE_CONFIRMED.as_str();
    pub const TEST_PING: &str = k::TEST_PING.as_str();
    pub const WORK_ORDER_CHANGED: &str = k::WORK_ORDER_CHANGED.as_str();
    /// Every type the service sends.
    pub fn all() -> impl Iterator<Item = &'static str> {
        k::all().map(fieldlink_events::EventType::as_str)
    }

    pub const APPOINTMENT: &str = k::APPOINTMENT;
    pub const ERASURE: &str = k::ERASURE;
    pub const WORK_REQUEST: &str = k::WORK_REQUEST;
    pub const ERASURE_CONFIRMATION: &str = k::ERASURE_CONFIRMATION;
}

/// Subscription filters by area: the aggregate in the type, `ALL` for every event.
#[allow(dead_code, reason = "each test uses some")]
pub mod filter {
    use serde_json::{Value, json};

    pub const ALL: &str = "";
    pub const JOB: &str = "job";
    pub const VISIT: &str = "visit";
    pub const STATEMENT: &str = "statement";

    /// The filter of one area: a prefix of the type.
    pub fn of(area: &str) -> Value {
        let prefix = if area.is_empty() {
            fieldlink_events::PREFIX.to_owned()
        } else {
            format!("{}{area}.", fieldlink_events::PREFIX)
        };
        json!({ "prefix": { "type": prefix } })
    }

    /// The filters of these areas, as the Desk makes them: one alone, several in `any`.
    pub fn list(areas: &[&str]) -> Value {
        match areas {
            [area] => json!([of(area)]),
            _ => json!([{ "any": areas.iter().map(|area| of(area)).collect::<Vec<_>>() }]),
        }
    }
}
