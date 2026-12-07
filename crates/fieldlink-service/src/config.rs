//! Configuration: a TOML file, overridden by `FIELDLINK_*` variables, checked as a
//! whole so that a start is refused with every fault at once.

use std::collections::BTreeMap;
use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::auth::{Role, Tokens};

/// Where the service runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    /// Seed data, the development routes, a clock that can be set.
    Development,
    /// The default: every request needs a credential.
    Production,
}

/// Which clock the service reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockSetting {
    /// The system clock.
    Real,
    /// A clock that starts at this instant and can be set; development only.
    Simulated(OffsetDateTime),
}

/// The checked configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Development or production.
    pub environment: Environment,
    /// The address the service listens on.
    pub listen: SocketAddr,
    /// The address of the operations listener: probes and metrics.
    pub ops_listen: SocketAddr,
    /// The headers the operator's proxy names the signed-in person with.
    pub operator: Option<crate::auth::OperatorHeaders>,
    /// The address in links, without a trailing slash.
    pub public_url: String,
    /// The runtime role's database address.
    pub database_url: String,
    /// The owner role's database address; with it the schema is applied at start.
    pub migration_url: Option<String>,
    /// The data directory.
    pub data_dir: PathBuf,
    /// The catalogue directory.
    pub catalog_dir: PathBuf,
    /// The accepted static bearer tokens, as digests: the coordinator's, and in
    /// development mode the system's and the subscriber's.
    pub tokens: Tokens,
    /// The issuer whose access tokens admit machine callers.
    pub machines: Option<crate::machines::Machines>,
    /// The mail server; only development mode runs without one, and keeps its e-mail
    /// in the outbox.
    pub smtp_url: Option<String>,
    /// Whether development mode may listen beyond loopback.
    pub dev_public: bool,
    /// The clock.
    pub clock: ClockSetting,
    /// The directory of photos, one file per digest.
    pub blob_dir: PathBuf,
    /// The `host:port` pairs that may be subscription addresses although they are
    /// not public, also over `http`; lower case.
    pub webhook_allow_hosts: Vec<String>,
    /// The file of the signing key; required outside development mode.
    pub signing_key_file: Option<PathBuf>,
    /// The first day the signing key signs, `YYYY-MM-DD`; required outside development
    /// mode.
    pub signing_key_valid_from: Option<String>,
    /// Keys that signed before the current one, still published.
    pub retired_keys: Vec<RetiredKey>,
    /// The key of the framework's sample.
    pub sample_key: Option<SampleKey>,
}

/// A key that signed before the current one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredKey {
    /// The 32-byte public key, base64url without padding.
    pub public_key: String,
    /// Its first day, `YYYY-MM-DD`.
    pub valid_from: String,
    /// Its last day, `YYYY-MM-DD`.
    pub valid_until: String,
}

/// The sample's 32-byte key. Its `Debug` says nothing of it.
#[derive(Clone, PartialEq, Eq)]
pub struct SampleKey(pub [u8; 32]);

impl fmt::Debug for SampleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SampleKey(…)")
    }
}

/// The directory of photos in development mode, under the working directory.
pub const DEV_BLOB_DIR: &str = ".blobs";

impl Config {
    /// Whether the service runs in development mode.
    pub fn is_development(&self) -> bool {
        self.environment == Environment::Development
    }
}

/// Every fault of a configuration, one sentence each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub Vec<String>);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, fault) in self.0.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "configuration: {fault}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    environment: Option<String>,
    listen: Option<String>,
    ops_listen: Option<String>,
    #[serde(default)]
    operator: FileOperator,
    public_url: Option<String>,
    database_url: Option<String>,
    migration_url: Option<String>,
    data_dir: Option<String>,
    catalog_dir: Option<String>,
    #[serde(default)]
    tokens: FileTokens,
    #[serde(default)]
    machines: FileMachines,
    #[serde(default)]
    smtp: FileSmtp,
    dev_public: Option<bool>,
    clock: Option<String>,
    blob_dir: Option<String>,
    #[serde(default)]
    webhooks: FileWebhooks,
    #[serde(default)]
    record: FileRecord,
    #[serde(default)]
    acceptance: FileAcceptance,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileOperator {
    header: Option<String>,
    name_header: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecord {
    signing_key_file: Option<String>,
    signing_key_valid_from: Option<String>,
    #[serde(default)]
    retired_keys: Vec<RetiredKey>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileAcceptance {
    sample_key: Option<String>,
}

impl fmt::Debug for FileAcceptance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileAcceptance(…)")
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileWebhooks {
    #[serde(default)]
    allow_hosts: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileTokens {
    coordinator: Option<String>,
    system: Option<String>,
    subscriber: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileMachines {
    issuer: Option<String>,
    audience: Option<String>,
    jwks_file: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSmtp {
    url: Option<String>,
}

/// The fewest characters of a bearer token. A digest does not show its token's
/// length, so the rule is kept where tokens are made.
pub const MIN_TOKEN_CHARS: usize = 32;

impl Config {
    /// Reads `path`, if given, and the process environment.
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let text = match path {
            Some(path) => Some(std::fs::read_to_string(path).map_err(|error| {
                ConfigError(vec![format!("cannot read {}: {error}", path.display())])
            })?),
            None => None,
        };
        let env: BTreeMap<String, String> = std::env::vars()
            .filter(|(key, _)| key.starts_with("FIELDLINK_"))
            .collect();
        let env = with_secret_files(env, |path| std::fs::read_to_string(path))?;
        Self::from_parts(text.as_deref(), &env)
    }

    /// Builds the configuration from the file's text and the `FIELDLINK_*` variables;
    /// a variable wins over the file.
    #[allow(
        clippy::too_many_lines,
        reason = "one pass over every key, so that every fault is found at once"
    )]
    pub fn from_parts(
        file: Option<&str>,
        env: &BTreeMap<String, String>,
    ) -> Result<Self, ConfigError> {
        let mut faults = Vec::new();
        let file: File = match file.map(toml::from_str) {
            Some(Ok(file)) => file,
            Some(Err(error)) => {
                faults.push(format!("the file is not valid: {}", error.message()));
                File::default()
            }
            None => File::default(),
        };
        let var = |name: &str, from_file: Option<String>| {
            env.get(&format!("FIELDLINK_{name}"))
                .cloned()
                .or(from_file)
                .filter(|value| !value.is_empty())
        };

        let environment = match var("ENVIRONMENT", file.environment).as_deref() {
            None | Some("production") => Environment::Production,
            Some("development") => Environment::Development,
            Some(_) => {
                faults.push("`environment` is `development` or `production`".to_owned());
                Environment::Production
            }
        };
        let development = environment == Environment::Development;

        let dev_public = match env.get("FIELDLINK_DEV_PUBLIC").map(String::as_str) {
            Some("true") => true,
            Some("false") => false,
            Some(_) => {
                faults.push("`dev_public` is `true` or `false`".to_owned());
                false
            }
            None => file.dev_public.unwrap_or(false),
        };

        let listen = var("LISTEN", file.listen).unwrap_or_else(|| "127.0.0.1:8080".to_owned());
        let listen = listen.parse::<SocketAddr>().unwrap_or_else(|_| {
            faults.push("`listen` is an address like 127.0.0.1:8080".to_owned());
            SocketAddr::from(([127, 0, 0, 1], 8080))
        });
        if development && !listen.ip().is_loopback() && !dev_public {
            faults.push(
                "development mode listens only on the loopback interface; set `listen` to \
                 127.0.0.1 or, to expose it on purpose, `dev_public = true`"
                    .to_owned(),
            );
        }

        let ops_listen =
            var("OPS_LISTEN", file.ops_listen).unwrap_or_else(|| "127.0.0.1:8081".to_owned());
        let ops_listen = ops_listen.parse::<SocketAddr>().unwrap_or_else(|_| {
            faults.push("`ops_listen` is an address like 127.0.0.1:8081".to_owned());
            SocketAddr::from(([127, 0, 0, 1], 8081))
        });
        if ops_listen == listen {
            faults.push(
                "`ops_listen` is another address than `listen`: probes and metrics stay off \
                 the public port"
                    .to_owned(),
            );
        }

        let header =
            |name: &str, key: &str, from_file: Option<String>, faults: &mut Vec<String>| {
                var(name, from_file).and_then(|text| {
                    let parsed = axum::http::HeaderName::from_bytes(text.trim().as_bytes()).ok();
                    if parsed.is_none() {
                        faults.push(format!("`{key}` is a header name like X-Forwarded-User"));
                    }
                    parsed
                })
            };
        let operator_id = header(
            "OPERATOR_HEADER",
            "operator.header",
            file.operator.header,
            &mut faults,
        );
        let operator_name = header(
            "OPERATOR_NAME_HEADER",
            "operator.name_header",
            file.operator.name_header,
            &mut faults,
        );
        if operator_name.is_some() && operator_id.is_none() {
            faults.push("`operator.name_header` needs `operator.header`".to_owned());
        }
        let operator = operator_id.map(|id| crate::auth::OperatorHeaders {
            id,
            name: operator_name,
        });

        let public_url = var("PUBLIC_URL", file.public_url)
            .or_else(|| development.then(|| format!("http://{listen}")));
        let public_url = check_public_url(public_url, development, &mut faults);

        let mut need = |name: &str, key: &str, from_file: Option<String>| {
            let value = var(name, from_file);
            if value.is_none() {
                faults.push(format!("`{key}` is missing"));
            }
            value.unwrap_or_default()
        };
        let database_url = need("DATABASE_URL", "database_url", file.database_url);
        let data_dir = PathBuf::from(need("DATA_DIR", "data_dir", file.data_dir));
        let catalog_dir = PathBuf::from(need("CATALOG_DIR", "catalog_dir", file.catalog_dir));
        let migration_url = var("MIGRATION_URL", file.migration_url);

        let mut tokens = Tokens::default();
        for (role, name, key, from_file) in [
            (
                Role::Coordinator,
                "TOKENS_COORDINATOR",
                "tokens.coordinator",
                file.tokens.coordinator,
            ),
            (
                Role::System,
                "TOKENS_SYSTEM",
                "tokens.system",
                file.tokens.system,
            ),
            (
                Role::Subscriber,
                "TOKENS_SUBSCRIBER",
                "tokens.subscriber",
                file.tokens.subscriber,
            ),
        ] {
            match var(name, from_file) {
                // A machine is no person: it brings its operator's access token.
                Some(_) if !development && role != Role::Coordinator => faults.push(format!(
                    "`{key}` is a static secret shared with a client system, which production \
                     does not accept: a client system authenticates with an access token of the \
                     operator's identity provider (`machines.issuer`, `machines.audience`, \
                     `machines.jwks_file`)"
                )),
                Some(digest) => {
                    if tokens.add_digest(role, &digest).is_err() {
                        faults.push(format!(
                            "`{key}` is the SHA-256 digest of a token of at least \
                             {MIN_TOKEN_CHARS} characters, written as 64 hex digits; \
                             `fieldlinkd token` prints a token and its digest"
                        ));
                    }
                }
                None if !development && role == Role::Coordinator => faults.push(format!(
                    "`{key}` is missing: outside development mode the coordinator's token is required"
                )),
                None => {}
            }
        }
        let machines = match (
            var("MACHINES_ISSUER", file.machines.issuer),
            var("MACHINES_AUDIENCE", file.machines.audience),
            var("MACHINES_JWKS_FILE", file.machines.jwks_file),
        ) {
            (None, None, None) => None,
            (Some(issuer), Some(audience), Some(jwks)) => {
                match crate::machines::Machines::load(&issuer, &audience, Path::new(&jwks)) {
                    Ok(machines) => Some(machines),
                    Err(fault) => {
                        faults.push(fault);
                        None
                    }
                }
            }
            _ => {
                faults.push(
                    "`machines.issuer`, `machines.audience` and `machines.jwks_file` go together"
                        .to_owned(),
                );
                None
            }
        };
        let clock = check_clock(
            var("CLOCK", file.clock).as_deref(),
            development,
            &mut faults,
        );

        // A call-off without a mail server would succeed and reach no firm.
        let smtp_url = var("SMTP_URL", file.smtp.url);
        if smtp_url.is_none() && !development {
            faults.push(
                "`smtp.url` is missing: outside development mode the offer e-mails need a \
                 mail server"
                    .to_owned(),
            );
        }

        let blob_dir =
            var("BLOB_DIR", file.blob_dir).or_else(|| development.then(|| DEV_BLOB_DIR.to_owned()));
        if blob_dir.is_none() {
            faults.push(
                "`blob_dir` is missing: outside development mode the directory of photos is \
                 stated"
                    .to_owned(),
            );
        }
        let blob_dir = PathBuf::from(blob_dir.unwrap_or_default());

        let allowed = match env.get("FIELDLINK_WEBHOOKS_ALLOW_HOSTS") {
            Some(list) => list
                .split(',')
                .map(|host| host.trim().to_owned())
                .filter(|host| !host.is_empty())
                .collect(),
            None => file.webhooks.allow_hosts,
        };
        let mut webhook_allow_hosts = Vec::new();
        for host in allowed {
            match host_port(&host) {
                Some(host) => webhook_allow_hosts.push(host),
                None => faults.push(
                    "`webhooks.allow_hosts` lists `host:port` pairs like adapter.internal:8443, \
                     without a scheme or a path"
                        .to_owned(),
                ),
            }
        }

        let signing_key_file =
            var("RECORD_SIGNING_KEY_FILE", file.record.signing_key_file).map(PathBuf::from);
        if signing_key_file.is_none() && !development {
            faults.push(
                "`record.signing_key_file` is missing: outside development mode bundles and \
                 statements are signed with the deployment's own key; `fieldlink record keygen` \
                 makes one"
                    .to_owned(),
            );
        }
        let signing_key_valid_from = var(
            "RECORD_SIGNING_KEY_VALID_FROM",
            file.record.signing_key_valid_from,
        );
        match &signing_key_valid_from {
            Some(day) if !is_day(day) => {
                faults.push("`record.signing_key_valid_from` is a day like 2027-01-01".to_owned());
            }
            None if !development => faults.push(
                "`record.signing_key_valid_from` is missing: the first day the key signs"
                    .to_owned(),
            ),
            _ => {}
        }
        for key in &file.record.retired_keys {
            if !is_public_key(&key.public_key)
                || !is_day(&key.valid_from)
                || !is_day(&key.valid_until)
                || key.valid_until < key.valid_from
            {
                faults.push(
                    "`record.retired_keys` lists { public_key = base64url of 32 bytes, \
                     valid_from = YYYY-MM-DD, valid_until = YYYY-MM-DD }"
                        .to_owned(),
                );
            }
        }
        let sample_key = match var("ACCEPTANCE_SAMPLE_KEY", file.acceptance.sample_key) {
            None => None,
            Some(text) => {
                let key = parse_key(&text);
                if key.is_none() {
                    faults.push("`acceptance.sample_key` is 64 hex digits".to_owned());
                }
                key.map(SampleKey)
            }
        };

        if !faults.is_empty() {
            return Err(ConfigError(faults));
        }
        Ok(Self {
            environment,
            listen,
            ops_listen,
            operator,
            public_url,
            database_url,
            migration_url,
            data_dir,
            catalog_dir,
            tokens,
            machines,
            smtp_url,
            dev_public,
            clock,
            blob_dir,
            webhook_allow_hosts,
            signing_key_file,
            signing_key_valid_from,
            retired_keys: file.record.retired_keys,
            sample_key,
        })
    }
}

/// Whether `text` is a day `YYYY-MM-DD` the calendar has.
/// The settings that may come from a file as `FIELDLINK_<NAME>_FILE`, as container
/// secrets are mounted.
pub const SECRET_FILES: [&str; 7] = [
    "DATABASE_URL",
    "MIGRATION_URL",
    "SMTP_URL",
    "ACCEPTANCE_SAMPLE_KEY",
    "TOKENS_COORDINATOR",
    "TOKENS_SYSTEM",
    "TOKENS_SUBSCRIBER",
];

/// `env` with each `FIELDLINK_<NAME>_FILE` of [`SECRET_FILES`] read into
/// `FIELDLINK_<NAME>`, less one trailing newline. A fault names the setting and the
/// path, never what the file holds.
fn with_secret_files(
    mut env: BTreeMap<String, String>,
    read: impl Fn(&Path) -> std::io::Result<String>,
) -> Result<BTreeMap<String, String>, ConfigError> {
    let mut faults = Vec::new();
    for name in SECRET_FILES {
        let (value, file) = (
            format!("FIELDLINK_{name}"),
            format!("FIELDLINK_{name}_FILE"),
        );
        let Some(path) = env.remove(&file) else {
            continue;
        };
        if env.contains_key(&value) {
            faults.push(format!("set `{value}` or `{file}`, not both"));
            continue;
        }
        match read(Path::new(&path)) {
            Ok(text) => {
                let text = text.strip_suffix('\n').unwrap_or(&text);
                let text = text.strip_suffix('\r').unwrap_or(text);
                env.insert(value, text.to_owned());
            }
            Err(error) => faults.push(format!("`{file}`: cannot read {path}: {}", error.kind())),
        }
    }
    if faults.is_empty() {
        Ok(env)
    } else {
        Err(ConfigError(faults))
    }
}

fn is_day(text: &str) -> bool {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    text.len() == 10 && time::Date::parse(text, &format).is_ok()
}

/// Whether `text` is 32 bytes in base64url without padding.
fn is_public_key(text: &str) -> bool {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .is_ok_and(|bytes| bytes.len() == 32)
}

/// 32 bytes written as 64 hex digits.
fn parse_key(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0_u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()?;
    }
    Some(key)
}

/// `host:port` in lower case; `None` for anything else. An IPv6 host stands in
/// brackets, as in an address.
fn host_port(text: &str) -> Option<String> {
    let (host, port) = text.rsplit_once(':')?;
    port.parse::<u16>().ok()?;
    let plain = |host: &str| {
        !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    };
    let bracketed = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .is_some_and(|inner| inner.parse::<std::net::Ipv6Addr>().is_ok());
    (plain(host) || bracketed).then(|| text.to_ascii_lowercase())
}

/// The public address as an origin without a trailing slash; `https` unless in
/// development.
fn check_public_url(url: Option<String>, development: bool, faults: &mut Vec<String>) -> String {
    let Some(url) = url else {
        faults.push("`public_url` is missing".to_owned());
        return String::new();
    };
    let url = url.trim_end_matches('/').to_owned();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let plain = |rest: &str| {
        !rest.is_empty()
            && !rest
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "/?#@".contains(c))
    };
    if !rest.is_some_and(plain) {
        faults.push(
            "`public_url` is an origin like https://fieldlink.example, without a path".to_owned(),
        );
    } else if !development && !url.starts_with("https://") {
        faults.push(
            "`public_url` must begin with https:// outside development mode: offer links are \
             built from it"
                .to_owned(),
        );
    }
    url
}

fn check_clock(setting: Option<&str>, development: bool, faults: &mut Vec<String>) -> ClockSetting {
    let Some(other) = setting.filter(|setting| *setting != "real") else {
        return ClockSetting::Real;
    };
    let at = other
        .strip_prefix("simulated:")
        .and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok());
    match at {
        Some(at) if development => return ClockSetting::Simulated(at),
        Some(_) => faults.push("a simulated `clock` exists only in development mode".to_owned()),
        None => faults.push("`clock` is `real` or `simulated:<RFC 3339 instant>`".to_owned()),
    }
    ClockSetting::Real
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (format!("FIELDLINK_{key}"), (*value).to_owned()))
            .collect()
    }

    fn production() -> Vec<(&'static str, &'static str)> {
        vec![
            ("PUBLIC_URL", "https://fieldlink.example"),
            ("DATABASE_URL", "postgres://app@db/fieldlink"),
            ("DATA_DIR", "data"),
            ("CATALOG_DIR", "catalog"),
            ("TOKENS_COORDINATOR", DIGEST),
            ("SMTP_URL", "smtps://mail.example"),
            ("BLOB_DIR", "/var/lib/fieldlink/blobs"),
            ("RECORD_SIGNING_KEY_FILE", "/etc/fieldlink/signing.key"),
            ("RECORD_SIGNING_KEY_VALID_FROM", "2027-01-01"),
        ]
    }

    #[test]
    fn production_names_the_signing_key_and_its_first_day() {
        let without: Vec<(&str, &str)> = production()
            .into_iter()
            .filter(|(key, _)| !key.starts_with("RECORD_"))
            .collect();
        let found = faults(&without);
        assert!(
            found.iter().any(|f| f.contains("record.signing_key_file")),
            "{found:?}"
        );
        assert!(
            found
                .iter()
                .any(|f| f.contains("record.signing_key_valid_from")),
            "{found:?}"
        );
        let mut bad = production();
        bad.push(("RECORD_SIGNING_KEY_VALID_FROM", "01.01.2027"));
        bad.push(("ACCEPTANCE_SAMPLE_KEY", "zz"));
        let found = faults(&bad);
        assert!(found.iter().any(|f| f.contains("2027-01-01")), "{found:?}");
        assert!(
            found.iter().any(|f| f.contains("acceptance.sample_key")),
            "{found:?}"
        );
        // Development mode signs with the development key and needs neither.
        let config = Config::from_parts(
            None,
            &env(&[
                ("ENVIRONMENT", "development"),
                ("DATABASE_URL", "postgres://app@db/fieldlink"),
                ("DATA_DIR", "data"),
                ("CATALOG_DIR", "catalog"),
            ]),
        )
        .unwrap();
        assert!(config.signing_key_file.is_none() && config.sample_key.is_none());
    }

    #[test]
    fn the_sample_key_never_shows() {
        use base64::Engine as _;
        let key = "5a".repeat(32);
        let mut pairs = production();
        pairs.push(("ACCEPTANCE_SAMPLE_KEY", &key));
        let config = Config::from_parts(
            Some("[record]\nretired_keys = [{ public_key = \"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\", valid_from = \"2026-01-01\", valid_until = \"2026-12-31\" }]\n"),
            &env(&pairs),
        )
        .unwrap();
        assert_eq!(config.sample_key.as_ref().unwrap().0, [0x5a; 32]);
        assert_eq!(config.retired_keys.len(), 1);
        let shown = format!("{config:?}");
        assert!(!shown.contains(&key) && !shown.contains(&key.to_uppercase()));
        assert!(!shown.contains(&base64::engine::general_purpose::STANDARD.encode([0x5a_u8; 32])));
    }

    fn faults(pairs: &[(&str, &str)]) -> Vec<String> {
        Config::from_parts(None, &env(pairs)).unwrap_err().0
    }

    fn with(key: &'static str, value: &'static str) -> Vec<(&'static str, &'static str)> {
        let mut pairs: Vec<_> = production()
            .into_iter()
            .filter(|(k, _)| *k != key)
            .collect();
        if !value.is_empty() {
            pairs.push((key, value));
        }
        pairs
    }

    #[test]
    fn production_is_the_default_and_starts_with_everything_stated() {
        let config = Config::from_parts(None, &env(&production())).unwrap();
        assert_eq!(config.environment, Environment::Production);
        assert_eq!(config.listen.to_string(), "127.0.0.1:8080");
        assert_eq!(config.clock, ClockSetting::Real);
        assert!(config.migration_url.is_none());
        assert_eq!(config.smtp_url.as_deref(), Some("smtps://mail.example"));
    }

    #[test]
    fn production_refuses_to_start_without_a_mail_server() {
        let found = faults(&with("SMTP_URL", ""));
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("`smtp.url` is missing"), "{found:?}");
    }

    #[test]
    fn production_refuses_missing_tokens_and_names_each() {
        let found = faults(&with("TOKENS_COORDINATOR", ""));
        assert_eq!(found.len(), 1);
        assert!(
            found[0].starts_with("`tokens.coordinator` is missing"),
            "{found:?}"
        );
    }

    #[test]
    fn production_refuses_a_static_secret_for_a_machine() {
        for key in ["TOKENS_SYSTEM", "TOKENS_SUBSCRIBER"] {
            let mut pairs = production();
            pairs.push((key, DIGEST));
            let found = faults(&pairs);
            assert_eq!(found.len(), 1, "{key}");
            assert!(found[0].contains("static secret") && found[0].contains("machines.issuer"));
        }
    }

    #[test]
    fn machine_callers_need_issuer_audience_and_keys_together() {
        let mut pairs = production();
        pairs.push(("MACHINES_ISSUER", "https://idp.example"));
        assert!(faults(&pairs)[0].contains("go together"));
        let dir = std::env::temp_dir().join(format!("fieldlink-jwks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jwks = dir.join("jwks.json");
        std::fs::write(
            &jwks,
            r#"{"keys":[{"kty":"OKP","crv":"Ed25519","x":"pa4XTIhYXXL4aPiMeoLOffrbxlUV_i0Dctk6gX5_07o","kid":"k1"}]}"#,
        )
        .unwrap();
        pairs.push(("MACHINES_AUDIENCE", "fieldlink"));
        pairs.push(("MACHINES_JWKS_FILE", jwks.to_str().unwrap()));
        let config = Config::from_parts(None, &env(&pairs)).unwrap();
        assert!(config.machines.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_token_digest_is_64_hex_digits() {
        for bad in [
            "dev-token-0123456789",
            &DIGEST[..63],
            &format!("{DIGEST}0"),
            &DIGEST.replace('9', "g"),
        ] {
            let pairs = with("TOKENS_COORDINATOR", "");
            let mut env = env(&pairs);
            env.insert("FIELDLINK_TOKENS_COORDINATOR".to_owned(), bad.to_owned());
            let found = Config::from_parts(None, &env).unwrap_err().0;
            assert_eq!(found.len(), 1, "{bad}");
            assert!(found[0].contains("at least 32 characters"), "{found:?}");
            // The refusal never repeats what was configured.
            assert!(!found[0].contains(bad));
        }
    }

    #[test]
    fn production_refuses_a_plain_public_address_and_a_simulated_clock() {
        let found = faults(&with("PUBLIC_URL", "http://fieldlink.example"));
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("`public_url` must begin with https://"));
        assert!(faults(&with("PUBLIC_URL", ""))[0].contains("`public_url` is missing"));
        assert!(faults(&with("PUBLIC_URL", "https://x.example/app"))[0].contains("origin"));

        let mut pairs = production();
        pairs.push(("CLOCK", "simulated:2026-11-19T08:00:00+01:00"));
        assert!(faults(&pairs)[0].contains("only in development mode"));
    }

    #[test]
    fn development_stays_on_loopback_unless_told_twice() {
        let dev = |listen: &'static str, public: bool| {
            let mut pairs = vec![
                ("ENVIRONMENT", "development"),
                ("LISTEN", listen),
                ("DATABASE_URL", "postgres://app@db/fieldlink"),
                ("DATA_DIR", "data"),
                ("CATALOG_DIR", "catalog"),
                ("CLOCK", "simulated:2026-11-19T08:00:00+01:00"),
            ];
            if public {
                pairs.push(("DEV_PUBLIC", "true"));
            }
            Config::from_parts(None, &env(&pairs))
        };
        let config = dev("127.0.0.1:8080", false).unwrap();
        assert!(config.is_development());
        assert_eq!(config.public_url, "http://127.0.0.1:8080");
        assert!(matches!(config.clock, ClockSetting::Simulated(_)));
        assert!(dev("[::1]:8080", false).is_ok());
        let refused = dev("0.0.0.0:8080", false).unwrap_err().0;
        assert_eq!(refused.len(), 1);
        assert!(refused[0].contains("loopback") && refused[0].contains("dev_public"));
        assert!(dev("0.0.0.0:8080", true).is_ok());
    }

    #[test]
    fn a_file_is_read_strictly_and_the_environment_wins() {
        let file = format!(
            "environment = \"production\"\nlisten = \"127.0.0.1:9000\"\n\
             public_url = \"https://a.example/\"\ndatabase_url = \"postgres://file\"\n\
             data_dir = \"d\"\ncatalog_dir = \"c\"\nblob_dir = \"blobs\"\n[tokens]\n\
             coordinator = \"{DIGEST}\"\n\
             [smtp]\nurl = \"smtp://mail.example\"\n[webhooks]\n\
             allow_hosts = [\"Adapter.internal:8443\", \"127.0.0.1:9000\"]\n\
             [record]\nsigning_key_file = \"signing.key\"\nsigning_key_valid_from = \"2027-01-01\"\n"
        );
        let config =
            Config::from_parts(Some(&file), &env(&[("DATABASE_URL", "postgres://env")])).unwrap();
        assert_eq!(config.listen.port(), 9000);
        assert_eq!(config.public_url, "https://a.example");
        assert_eq!(config.database_url, "postgres://env");
        assert_eq!(config.smtp_url.as_deref(), Some("smtp://mail.example"));
        assert_eq!(config.blob_dir, PathBuf::from("blobs"));
        assert_eq!(
            config.webhook_allow_hosts,
            ["adapter.internal:8443", "127.0.0.1:9000"]
        );
        assert_eq!(
            config.tokens.role_of(&"x".repeat(40)),
            None,
            "a digest is no token"
        );

        let typo = Config::from_parts(Some("enviroment = \"development\"\n"), &env(&production()));
        assert!(typo.unwrap_err().0[0].starts_with("the file is not valid"));
    }

    #[test]
    fn photos_need_a_stated_directory_outside_development() {
        let found = faults(&with("BLOB_DIR", ""));
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("`blob_dir` is missing"), "{found:?}");
        let dev = Config::from_parts(
            None,
            &env(&[
                ("ENVIRONMENT", "development"),
                ("DATABASE_URL", "postgres://app@db/fieldlink"),
                ("DATA_DIR", "data"),
                ("CATALOG_DIR", "catalog"),
            ]),
        )
        .unwrap();
        assert_eq!(dev.blob_dir, PathBuf::from(".blobs"));
        assert!(dev.webhook_allow_hosts.is_empty());
    }

    #[test]
    fn development_keeps_its_own_static_tokens_for_the_system() {
        let config = Config::from_parts(
            None,
            &env(&[
                ("ENVIRONMENT", "development"),
                ("DATABASE_URL", "postgres://app@db/fieldlink"),
                ("DATA_DIR", "data"),
                ("CATALOG_DIR", "catalog"),
                ("TOKENS_SYSTEM", DIGEST),
                ("TOKENS_SUBSCRIBER", DIGEST),
            ]),
        )
        .unwrap();
        assert!(format!("{:?}", config.tokens).contains("subscriber"));
    }

    #[test]
    fn allowed_hosts_are_host_and_port_and_nothing_else() {
        let allow = |list: &'static str| {
            let mut pairs = production();
            pairs.push(("WEBHOOKS_ALLOW_HOSTS", list));
            Config::from_parts(None, &env(&pairs))
        };
        let config = allow("127.0.0.1:9000, Adapter.Internal:8443,[::1]:8080").unwrap();
        assert_eq!(
            config.webhook_allow_hosts,
            ["127.0.0.1:9000", "adapter.internal:8443", "[::1]:8080"]
        );
        assert!(allow("").unwrap().webhook_allow_hosts.is_empty());
        for bad in [
            "adapter.internal",
            "http://adapter.internal:8443",
            "adapter.internal:8443/hook",
            "adapter.internal:99999",
            ":8443",
            "user@adapter.internal:8443",
            "::1:8080",
            "[fe80::zz]:1",
            "*:443",
        ] {
            let found = allow(bad).unwrap_err().0;
            assert_eq!(found.len(), 1, "{bad}");
            assert!(found[0].starts_with("`webhooks.allow_hosts`"), "{found:?}");
        }
    }

    #[test]
    fn a_secret_comes_from_its_file_and_never_shows_in_a_fault() {
        let read = |path: &Path| match path.to_str() {
            Some("/run/secrets/db") => Ok("postgres://app:geheim@db/fieldlink\n".to_owned()),
            _ => Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        };
        let read_in =
            with_secret_files(env(&[("DATABASE_URL_FILE", "/run/secrets/db")]), read).unwrap();
        assert_eq!(
            read_in["FIELDLINK_DATABASE_URL"],
            "postgres://app:geheim@db/fieldlink"
        );
        assert!(!read_in.contains_key("FIELDLINK_DATABASE_URL_FILE"));
        // Only one newline goes: a value may end in whitespace on purpose.
        let kept = with_secret_files(env(&[("SMTP_URL_FILE", "/x")]), |_| {
            Ok("smtp://a \n\n".to_owned())
        })
        .unwrap();
        assert_eq!(kept["FIELDLINK_SMTP_URL"], "smtp://a \n");

        let ConfigError(faults) = with_secret_files(
            env(&[
                ("DATABASE_URL", "postgres://env"),
                ("DATABASE_URL_FILE", "/run/secrets/db"),
                ("TOKENS_SYSTEM_FILE", "/run/secrets/missing"),
            ]),
            read,
        )
        .unwrap_err();
        assert_eq!(
            faults,
            [
                "set `FIELDLINK_DATABASE_URL` or `FIELDLINK_DATABASE_URL_FILE`, not both",
                "`FIELDLINK_TOKENS_SYSTEM_FILE`: cannot read /run/secrets/missing: entity not found",
            ]
        );
        assert!(!faults.concat().contains("geheim"));
        // A path setting of its own is not a secret file.
        let paths = with_secret_files(env(&[("RECORD_SIGNING_KEY_FILE", "/k")]), read).unwrap();
        assert_eq!(paths["FIELDLINK_RECORD_SIGNING_KEY_FILE"], "/k");
    }

    #[test]
    fn every_fault_is_reported_at_once() {
        let found = faults(&[("ENVIRONMENT", "staging"), ("LISTEN", "everywhere")]);
        assert!(found.len() >= 8, "{found:?}");
        let text = ConfigError(found).to_string();
        assert!(text.lines().all(|line| line.starts_with("configuration: ")));
    }
}
