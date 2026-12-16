//! Repository guards, run by `just purity`, `just guards` and CI.
//!
//! - `check-purity`: the domain crate reads no clock, file, environment, process,
//!   network or random source, has no hash-ordered collection, no `unsafe` and no
//!   float, and depends on nothing but its few parsing and hashing crates.
//! - `check-pointers`: no tracked file points into the local planning trees or cites a
//!   planning id, so a clone reads whole.
//! - `check-citations`: every legal rule id in the crates and the sample catalogue has
//!   a row in the citation index that names a primary-source URL.
//! - `check-queries`: the service's SQL reads no clock of the database and no query
//!   text is assembled, so a simulated clock moves every time and every value is bound.
//! - `check-event-literals`: an event type is spelled once, in the catalogue of the
//!   service kit; everything else names its constant.
//! - `check-anrede`: staff and firms are never addressed with the formal „Sie"; a
//!   line written for a customer or prescribed by a statute says so.
//! - `check-event-data`: an event schema lists only properties this file allows for
//!   its type, and none that would carry an address, a name, a serial, a reading, a
//!   note or a person.
//! - `check-person-view`: no route of the Auftraggeber's side answers or filters by
//!   who does a job, and the schema holds no view or table that groups visits by
//!   person.
//! - `check-boundary`: the published crates name no contract of the Open Utility
//!   Stack.
//! - `check-actions`: every action a workflow uses is pinned to a commit with its
//!   version beside it.
//! - `sample-photos`: writes the drawn sample photos of development mode.
//! - `measure <request.json>`: the photo measure, natively, for the parity run.
//! - `openapi [--check]`: writes the OpenAPI document the daemon generates, or fails
//!   when the committed one differs.
//! - `verifier-file [--check]`: writes the verifier page as one file with its module,
//!   or fails when the file states another module than the site's.
//! - `sample-record [--markup]`: writes the docs site's sample bundles.
//! - `check-pages`: the bundle's page runs no script and reaches nothing; the verifier
//!   and the playground run only their own origin's script.
//! - `first-job [--budget <seconds>]`: times the road from the sample list to a
//!   verified bundle through the interface.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use base64::Engine as _;

mod check_actions;
mod check_boundary;
mod first_job;
mod job_schema;
mod photos;
mod record;

fn main() -> ExitCode {
    let root = repo_root();
    let result = match std::env::args().nth(1).as_deref() {
        Some("check-purity") => check_purity(
            &root.join("crates/fieldlink-core/src"),
            &root.join("crates/fieldlink-core/Cargo.toml"),
        ),
        Some("check-pointers") => check_pointers(&root, &tracked_files(&root)),
        Some("check-citations") => check_citations(
            &[
                root.join("crates"),
                root.join("tools"),
                root.join("catalog"),
            ],
            &root.join("site/content/docs/sources.md"),
        ),
        Some("check-queries") => {
            check_queries(&[root.join("services"), root.join("crates/fieldlink-service")])
        }
        Some("check-event-literals") => check_event_literals(
            &[
                root.join("crates"),
                root.join("tools"),
                root.join("services"),
            ],
            &catalogs(&root),
        ),
        Some("check-anrede") => check_anrede(&[
            root.join("crates"),
            root.join("tools"),
            root.join("services"),
            root.join("web/src"),
        ]),
        Some("check-event-data") => check_event_data(&root.join("schemas/events/v1")),
        Some("check-person-view") => check_person_view(
            &root.join("services/fieldlinkd/openapi.json"),
            &root.join("services/fieldlinkd/schema.sql"),
        ),
        Some("check-boundary") => check_boundary::check(
            &[
                root.join("crates/fieldlink-core"),
                root.join("crates/fieldlink"),
                root.join("crates/fieldlink-events"),
                root.join("crates/fieldlink-service"),
            ],
            &check_boundary::contract_names(&root.join("schemas/contracts")),
        ),
        Some("check-actions") => check_actions::check(&root.join(".github/workflows")),
        Some("sample-photos") => photos::write(&root.join("examples/musterstadt/fotos")),
        Some("measure") => measure(std::env::args().nth(2).as_deref()),
        Some("job-schema") => {
            job_schema::run(&root, std::env::args().nth(2).as_deref() == Some("--check"))
        }
        Some("openapi") => {
            let check = std::env::args().nth(2).as_deref() == Some("--check");
            openapi(&root, check)
        }
        Some("verifier-file") => {
            if std::env::args().nth(2).as_deref() == Some("--check") {
                record::check_verifier_file(&root)
            } else {
                record::verifier_file(&root)
            }
        }
        Some("sample-record") => {
            match (std::env::args().nth(2).as_deref(), std::env::args().nth(3)) {
                (Some("--test"), Some(dir)) => record::test_bundles(&root, Path::new(&dir)),
                (Some("--parity"), Some(dir)) => record::parity_bundles(&root, Path::new(&dir)),
                (flag, _) => record::sample_record(&root, flag == Some("--markup")),
            }
        }
        Some("check-pages") => record::repository_pages(&root)
            .and_then(|(pages, templates)| record::check_pages(&pages, &templates)),
        Some("first-job") => {
            let budget = std::env::args()
                .skip_while(|arg| arg != "--budget")
                .nth(1)
                .and_then(|text| text.parse().ok())
                .unwrap_or(300);
            first_job::run(&root, budget)
        }
        _ => {
            eprintln!(
                "usage: cargo xtask <check-purity|check-pointers|check-citations|check-queries|check-event-literals|check-event-data|check-anrede|check-person-view|check-boundary|check-actions|check-pages|sample-photos|sample-record [--markup|--test <dir>|--parity <dir>]|verifier-file [--check]|first-job [--budget <seconds>]|measure <request.json>|job-schema [--check]|openapi [--check]>"
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for p in &problems {
                eprintln!("❌ {p}");
            }
            ExitCode::FAILURE
        }
    }
}

/// What reads the database's clock, in a statement, a default or a trigger.
const SQL_CLOCKS: [&str; 8] = [
    "now()",
    "current_timestamp",
    "current_date",
    "current_time",
    "localtimestamp",
    "clock_timestamp",
    "statement_timestamp",
    "transaction_timestamp",
];

/// The calls that take query text.
const QUERY_CALLS: [&str; 4] = ["query(", "query_as(", "query_scalar(", "raw_sql("];

/// Words that make a string query text.
const SQL_WORDS: [&str; 6] = [
    "SELECT ",
    "INSERT INTO",
    "UPDATE ",
    "DELETE FROM",
    "TRUNCATE ",
    " WHERE ",
];

/// Whether what follows the opening parenthesis of a query call is fixed text: a
/// string literal or a constant.
fn fixed_text(argument: &str) -> bool {
    let argument = argument.trim_start();
    let constant = argument
        .split(|c: char| !is_word(c))
        .next()
        .is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
        });
    argument.starts_with('"')
        || argument.starts_with("r#\"")
        || argument.starts_with("r\"")
        || constant
}

/// Scans the `.sql` files and the `src` trees below `dirs`: no statement, default or
/// trigger reads the database's clock, and no query text is assembled from parts.
pub fn check_queries(dirs: &[PathBuf]) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for dir in dirs {
        collect(
            dir,
            &|p| {
                let source = p.extension().is_some_and(|x| x == "rs")
                    && p.components().any(|part| part.as_os_str() == "src");
                source || p.extension().is_some_and(|x| x == "sql")
            },
            &mut files,
        );
    }
    let mut problems = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let rust = f.extension().is_some_and(|x| x == "rs");
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") || code.starts_with("--") {
                continue;
            }
            let at = format!("{}:{}", f.display(), n + 1);
            let lower = code.to_lowercase();
            for clock in SQL_CLOCKS {
                let found = lower.match_indices(clock).any(|(i, _)| {
                    let before = &lower[..i];
                    // `clock.now()` and `fn now()` are the service's clock, not SQL.
                    let rust =
                        before.ends_with('.') || before.ends_with(':') || before.ends_with("fn ");
                    !rust
                        && before.chars().next_back().is_none_or(|c| !is_word(c))
                        && lower[i + clock.len()..]
                            .chars()
                            .next()
                            .is_none_or(|c| !is_word(c))
                });
                if found {
                    problems.push(format!(
                        "{at}: `{clock}` reads the database's clock; bind the service's"
                    ));
                }
            }
            if !rust {
                continue;
            }
            if code.contains("AssertSqlSafe") {
                problems.push(format!("{at}: `AssertSqlSafe` passes assembled query text"));
            }
            let sql = SQL_WORDS.iter().any(|word| code.contains(word));
            let assembled = ["format!(", "concat!(", "\" +", "+ \"", "push_str("];
            if sql && let Some(how) = assembled.iter().find(|how| code.contains(**how)) {
                problems.push(format!("{at}: query text assembled with `{how}`"));
            }
            for call in QUERY_CALLS {
                for (i, _) in code.match_indices(call) {
                    if code[..i].chars().next_back().is_some_and(is_word) {
                        continue;
                    }
                    let after = &code[i + call.len()..];
                    // The text may begin on the next line.
                    let argument = if after.trim().is_empty() {
                        lines.get(n + 1).copied().unwrap_or("")
                    } else {
                        after
                    };
                    if !fixed_text(argument) {
                        problems.push(format!("{at}: `{call}` takes text that is not a literal"));
                    }
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "🧾 queries: {} files without the database's clock or assembled SQL",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

/// The namespace of every event type.
const EVENT_NAMESPACE: &str = "de.fieldlink.";

/// Scans the code lines of every `.rs` file below `dirs` but `catalog`: an event
/// type or a pattern of one is written out only in the catalogue.
pub fn check_event_literals(dirs: &[PathBuf], catalogs: &[PathBuf]) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for dir in dirs {
        collect(
            dir,
            &|p| p.extension().is_some_and(|x| x == "rs"),
            &mut files,
        );
    }
    files.retain(|file| !catalogs.contains(file));
    let mut problems = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if !code.starts_with("//") && code.contains(EVENT_NAMESPACE) {
                problems.push(format!(
                    "{}:{}: an event type is written out; name its constant in the catalogue",
                    f.display(),
                    n + 1
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "📣 events: {} files name event types by the catalogue's constants",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

/// Where event types are written out: the published catalogue, the daemon's
/// declarations of its role events, and the published command's copy of the two
/// types its receiver check reads.
fn catalogs(root: &Path) -> [PathBuf; 3] {
    [
        root.join("crates/fieldlink-events/src/lib.rs"),
        root.join("services/fieldlinkd/src/kinds.rs"),
        root.join("crates/fieldlink/src/posting/types.rs"),
    ]
}

/// What the `data` of each event type may hold, as paths of property names. A
/// property is added here on purpose or not at all: events leave the deployment.
const EVENT_DATA: [(&str, &[&str]); 19] = [
    (
        "de.fieldlink.work-order.changed",
        &[
            "lines",
            "lines.id",
            "lines.job_id",
            "lines.result",
            "lines.result.shape",
            "lines.result.href",
            "lines.result.digest",
        ],
    ),
    (
        "de.fieldlink.job.created",
        &["job_id", "client_reference", "job_type", "covered", "firm"],
    ),
    (
        "de.fieldlink.job.placed",
        &[
            "job_id",
            "client_reference",
            "firm",
            "firm_name",
            "package_id",
        ],
    ),
    (
        "de.fieldlink.job.unplaced",
        &[
            "job_id",
            "client_reference",
            "package_id",
            "reason",
            "reason.code",
            "reason.label",
        ],
    ),
    (
        "de.fieldlink.job.cancelled",
        &[
            "job_id",
            "client_reference",
            "reason",
            "cancelled_at",
            "cancelled_by",
            "appointment_called_off",
        ],
    ),
    (
        "de.fieldlink.job.submitted",
        &[
            "job_id",
            "visit_id",
            "attempt",
            "firm",
            "result",
            "result.shape",
            "result.href",
            "result.digest",
            "started_at",
            "ended_at",
            "held",
            "marks",
            "marks.code",
            "marks.label",
            "accept_by",
            "returns",
        ],
    ),
    (
        "de.fieldlink.job.accepted",
        &[
            "job_id",
            "client_reference",
            "accepted_on",
            "how",
            "how.code",
            "how.label",
            "reserved",
            "reserved.code",
            "reserved.label",
            "notice_id",
            "result",
            "result.shape",
            "result.href",
            "result.digest",
            "result.done_at",
        ],
    ),
    (
        "de.fieldlink.job.returned",
        &[
            "job_id",
            "client_reference",
            "notice_id",
            "defects",
            "defects.code",
            "defects.label",
            "returns",
            "firm",
        ],
    ),
    (
        "de.fieldlink.statement.sealed",
        &[
            "statement_id",
            "firm",
            "week",
            "week.id",
            "week.from",
            "week.to",
            "line_count",
            "sealed_at",
            "due_on",
            "digest",
            "href",
            "development",
        ],
    ),
    (
        "de.fieldlink.statement.paid",
        &["statement_id", "firm", "paid_on"],
    ),
    (
        "de.fieldlink.job.failed",
        &[
            "job_id",
            "client_reference",
            "failed_visits",
            "outcome",
            "outcome.code",
            "outcome.label",
            "responsible",
            "responsible.code",
            "responsible.label",
            "result",
            "result.shape",
            "result.href",
            "result.digest",
        ],
    ),
    (
        "de.fieldlink.visit.failed",
        &[
            "job_id",
            "visit_id",
            "attempt",
            "attempts_allowed",
            "firm",
            "outcome",
            "outcome.code",
            "outcome.label",
            "reason",
            "reason.code",
            "reason.label",
            "photo",
            "final",
            "ended_at",
        ],
    ),
    (
        "de.fieldlink.package.offered",
        &["package_id", "firm", "count", "answer_due"],
    ),
    (
        "de.fieldlink.package.taken",
        &["package_id", "firm", "count"],
    ),
    (
        "de.fieldlink.package.unplaced",
        &[
            "package_id",
            "firm",
            "count",
            "reason",
            "reason.code",
            "reason.label",
        ],
    ),
    (
        "de.fieldlink.visit.scheduled",
        &[
            "job_id",
            "firm",
            "basis",
            "alternative",
            "alternative.date",
            "alternative.from",
            "alternative.until",
            "alternative.half_day",
            "revision",
        ],
    ),
    ("de.fieldlink.visit.cancelled", &["job_id", "firm"]),
    ("de.fieldlink.erasure.confirmed", &[]),
    ("de.fieldlink.test.ping", &[]),
];

/// Words that make a property, by its name or its description, something no event
/// carries.
const EVENT_DATA_FORBIDDEN: [&str; 15] = [
    "address", "street", "postcode", "name", "customer", "serial", "reading", "readings", "note",
    "person", "monteur", "house", "amount", "total", "cents",
];

/// The properties that hold one of those words and are no such thing: a firm is no
/// person.
const EVENT_DATA_EXEMPT: [(&str, &str); 1] = [("de.fieldlink.job.placed", "firm_name")];

/// The properties below `schema` as `(path, description)`, through objects and lists.
fn schema_properties(schema: &serde_json::Value, prefix: &str, out: &mut Vec<(String, String)>) {
    let Some(properties) = schema.get("properties").and_then(|p| p.as_object()) else {
        return;
    };
    for (name, property) in properties {
        let path = format!("{prefix}{name}");
        let description = property
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or_default();
        out.push((path.clone(), description.to_owned()));
        let below = format!("{path}.");
        schema_properties(property, &below, out);
        if let Some(items) = property.get("items") {
            schema_properties(items, &below, out);
        }
    }
}

/// What names who does a job: the firm's own matter.
const PERSON_NAMES: [&str; 3] = ["assignment", "monteur", "person"];
/// Where the Auftraggeber's side names a person: who did a closed visit, and
/// whether that person was allowed to. `Why.assignment` is the firm a framework
/// gives a job to, not a person.
const PERSON_ALLOWED: [(&str, &str); 3] = [
    ("VisitView", "person"),
    ("VisitEligibility", "person"),
    ("Why", "assignment"),
];
/// The tables that are about a person by their purpose.
const PERSON_TABLES: [&str; 4] = ["monteur", "monteur_link", "assignment", "visit"];

/// Whether a path is the firm's, the Monteur's or development mode's: every other
/// path is of the coordinator, the system or a subscriber.
fn is_firms_own(path: &str) -> bool {
    let under = |prefix: &str| path == prefix || path.starts_with(&format!("{prefix}/"));
    under("/api/v1/firm") || under("/api/v1/field") || under("/api/v1/dev")
}

/// Every schema name a value refers to.
fn refs(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                match value.as_str().filter(|_| key == "$ref") {
                    Some(target) => {
                        let name = target.rsplit('/').next().unwrap_or(target);
                        out.push(name.to_owned());
                    }
                    None => refs(value, out),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| refs(item, out)),
        _ => {}
    }
}

/// The property names a schema states, at any depth below it.
fn stated_properties(schema: &serde_json::Value, out: &mut Vec<String>) {
    match schema {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                if let Some(properties) = value.as_object().filter(|_| key == "properties") {
                    out.extend(properties.keys().cloned());
                }
                stated_properties(value, out);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                stated_properties(item, out);
            }
        }
        _ => {}
    }
}

/// Checks that nothing on the Auftraggeber's side tells who does a job: no schema a
/// coordinator's, system's or subscriber's route reaches has a property named in
/// [`PERSON_NAMES`] except [`PERSON_ALLOWED`], no such route takes a parameter of
/// those names, and the database schema has no view and no further table with a
/// person in it.
pub fn check_person_view(document: &Path, schema: &Path) -> Result<String, Vec<String>> {
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| vec![format!("{}: {e}", path.display())])
    };
    let api: serde_json::Value = serde_json::from_str(&read(document)?)
        .map_err(|e| vec![format!("{}: {e}", document.display())])?;
    let schemas = &api["components"]["schemas"];
    let mut problems = Vec::new();
    let mut routes = 0;
    let mut reached: Vec<String> = Vec::new();
    for (path, item) in api["paths"].as_object().into_iter().flatten() {
        if is_firms_own(path) {
            continue;
        }
        for (method, operation) in item.as_object().into_iter().flatten() {
            routes += 1;
            for parameter in operation["parameters"].as_array().into_iter().flatten() {
                let name = parameter["name"].as_str().unwrap_or_default();
                let query = parameter["in"] == "query";
                if query && PERSON_NAMES.contains(&name) {
                    problems.push(format!(
                        "{} {path}: the parameter `{name}` filters by who does a job",
                        method.to_uppercase()
                    ));
                }
            }
            refs(operation, &mut reached);
        }
    }
    // Everything the reached schemas reach in turn.
    let mut at = 0;
    while at < reached.len() {
        let mut more = Vec::new();
        refs(&schemas[&reached[at]], &mut more);
        for name in more {
            if !reached.contains(&name) {
                reached.push(name);
            }
        }
        at += 1;
    }
    reached.sort();
    reached.dedup();
    for name in &reached {
        let mut properties = Vec::new();
        stated_properties(&schemas[name], &mut properties);
        for property in properties {
            let allowed = PERSON_ALLOWED.contains(&(name.as_str(), property.as_str()));
            if PERSON_NAMES.contains(&property.as_str()) && !allowed {
                problems.push(format!(
                    "{}: the schema `{name}` of a coordinator's route has the property `{property}`",
                    document.display()
                ));
            }
        }
    }
    let sql = read(schema)?;
    let mut table: Option<String> = None;
    for (n, line) in sql.lines().enumerate() {
        let code = line.trim();
        let lower = code.to_lowercase();
        if code.starts_with("--") {
            continue;
        }
        let at = format!("{}:{}", schema.display(), n + 1);
        if lower.starts_with("create") && lower.contains(" view ") {
            problems.push(format!("{at}: a view; visits are read through their job"));
        }
        if let Some(rest) = lower.strip_prefix("create table ") {
            let name = rest.split(|c: char| !is_word(c)).next().unwrap_or_default();
            table = Some(name.to_owned());
        } else if code.starts_with(')') {
            table = None;
        } else if let Some(name) = table
            .as_deref()
            .filter(|name| !PERSON_TABLES.contains(name))
        {
            let column = lower.split_whitespace().next().unwrap_or_default();
            if ["person", "monteur_id", "monteur"].contains(&column) {
                problems.push(format!(
                    "{at}: the table `{name}` has the column `{column}`"
                ));
            }
        }
    }
    if problems.is_empty() && routes > 0 {
        Ok(format!(
            "👤 person view: {routes} routes of the Auftraggeber's side, {} schemas, none tells who does a job",
            reached.len()
        ))
    } else if problems.is_empty() {
        Err(vec![format!("{}: no route found", document.display())])
    } else {
        Err(problems)
    }
}

/// Checks every event schema in `dir` against [`EVENT_DATA`].
pub fn check_event_data(dir: &Path) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    collect(
        dir,
        &|p| p.extension().is_some_and(|x| x == "json"),
        &mut files,
    );
    let mut problems = Vec::new();
    let mut checked = 0;
    for file in &files {
        let kind = file
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let schema = std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        let Some(schema) = schema else {
            problems.push(format!("{}: not a JSON schema", file.display()));
            continue;
        };
        let Some((_, allowed)) = EVENT_DATA.iter().find(|(known, _)| *known == kind) else {
            problems.push(format!(
                "{kind}: the type has no list of allowed properties in xtask"
            ));
            continue;
        };
        let mut properties = Vec::new();
        schema_properties(&schema, "", &mut properties);
        for (path, description) in properties {
            checked += 1;
            if !allowed.contains(&path.as_str()) {
                problems.push(format!("{kind}: `{path}` is not an allowed property"));
            }
            if EVENT_DATA_EXEMPT.contains(&(kind.as_str(), path.as_str())) {
                continue;
            }
            let leaf = path.rsplit('.').next().unwrap_or(&path);
            let lower = description.to_lowercase();
            let words = |text: &str| -> Vec<String> {
                text.split(|c: char| !c.is_ascii_alphabetic())
                    .map(str::to_owned)
                    .collect()
            };
            for word in EVENT_DATA_FORBIDDEN {
                if words(leaf).iter().any(|part| part == word) {
                    problems.push(format!("{kind}: `{path}` is named as a {word}"));
                }
                // A description may say where a value comes from; it may not say
                // that the value is one of these.
                let described =
                    !matches!(word, "address" | "street" | "postcode" | "name" | "house");
                if described && words(&lower).iter().any(|part| part == word) {
                    problems.push(format!("{kind}: `{path}` is described as a {word}"));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "📦 event data: {checked} properties of {} schemas are allowed ones",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

/// Measures the luminance picture of a parity request natively and prints what the
/// WebAssembly module answers for the same request.
fn measure(path: Option<&str>) -> Result<String, Vec<String>> {
    let fault = |text: &str| vec![text.to_owned()];
    let path = path.ok_or_else(|| fault("usage: cargo xtask measure <request.json>"))?;
    let text = std::fs::read_to_string(path).map_err(|error| vec![format!("{path}: {error}")])?;
    let request: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| vec![format!("{path}: {error}")])?;
    let side = |key: &str| {
        request[key]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| fault("`width` and `height` are whole numbers"))
    };
    let luma = base64::engine::general_purpose::STANDARD
        .decode(request["luma"].as_str().unwrap_or_default())
        .map_err(|_| fault("`luma` is base64"))?;
    let answer = match fieldlink_core::photo::measure(&luma, side("width")?, side("height")?) {
        Ok(measure) => serde_json::to_string(&measure),
        Err(refused) => serde_json::to_string(&serde_json::json!({ "refused": refused })),
    };
    answer.map_err(|error| vec![error.to_string()])
}

/// The words of the formal address. „Ihr" is left out: it also opens a sentence
/// to a firm („Ihr nehmt … an").
const FORMAL: [&str; 7] = ["Sie", "Ihnen", "Ihre", "Ihrer", "Ihren", "Ihrem", "Ihres"];

/// What a line carries when it is written for a customer addressed formally, or
/// quotes a text a statute prescribes.
const FORMAL_ALLOWED: &str = "anrede: sie";

/// Scans the quoted text of every `.rs`, `.ts` and `.tsx` file below `dirs` but the
/// English translation: no word of the formal address outside a marked line.
pub fn check_anrede(dirs: &[PathBuf]) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for dir in dirs {
        collect(
            dir,
            &|p| {
                p.extension()
                    .is_some_and(|x| x == "rs" || x == "ts" || x == "tsx")
                    && p.file_name().is_some_and(|n| n != "en.ts")
                    && !p.components().any(|c| c.as_os_str() == "node_modules")
            },
            &mut files,
        );
    }
    let mut problems = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") || code.starts_with('*') || line.contains(FORMAL_ALLOWED) {
                continue;
            }
            // Only what is written between quotes is text; `Anrede::Sie` is a name.
            let formal = line
                .split('"')
                .skip(1)
                .step_by(2)
                .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
                .any(|word| FORMAL.contains(&word));
            if formal {
                problems.push(format!(
                    "{}:{}: the formal address; staff are „du“, a firm is „ihr“ (a customer's \
                     line is marked `{FORMAL_ALLOWED}`)",
                    f.display(),
                    n + 1
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "🗣️ anrede: {} files address nobody formally",
            files.len()
        ))
    } else {
        Err(problems)
    }
}

/// Compares the committed OpenAPI document with the generated one.
pub fn check_openapi(committed: Option<&str>, generated: &str) -> Result<String, Vec<String>> {
    let mut problems = Vec::new();
    if !generated.contains("\"openapi\": \"3.1.") {
        problems.push("the generated document is not OpenAPI 3.1".to_owned());
    }
    let operations = generated.matches("\"operationId\"").count();
    match committed {
        None => problems
            .push("services/fieldlinkd/openapi.json is missing; run `just openapi`".to_owned()),
        Some(committed) if committed != generated => {
            let line = committed
                .lines()
                .zip(generated.lines())
                .position(|(a, b)| a != b)
                .map_or_else(
                    || committed.lines().count().min(generated.lines().count()) + 1,
                    |n| n + 1,
                );
            problems.push(format!(
                "services/fieldlinkd/openapi.json differs from the service at line {line}; run `just openapi` and commit the file"
            ));
        }
        Some(_) => {}
    }
    if problems.is_empty() {
        Ok(format!(
            "📜 openapi: the committed document is the service's, {operations} operations"
        ))
    } else {
        Err(problems)
    }
}

/// Generates the document with the daemon itself, then writes or compares it.
fn openapi(root: &Path, check: bool) -> Result<String, Vec<String>> {
    let output = Command::new(env!("CARGO"))
        .args(["run", "-q", "-p", "fieldlinkd", "--", "openapi"])
        .current_dir(root)
        .output()
        .map_err(|error| vec![format!("cannot run fieldlinkd: {error}")])?;
    if !output.status.success() {
        return Err(vec![format!(
            "fieldlinkd openapi failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )]);
    }
    let generated = String::from_utf8_lossy(&output.stdout).into_owned();
    let path = root.join("services/fieldlinkd/openapi.json");
    if check {
        let committed = std::fs::read_to_string(&path).ok();
        return check_openapi(committed.as_deref(), &generated);
    }
    std::fs::write(&path, &generated)
        .map_err(|error| vec![format!("{}: {error}", path.display())])?;
    check_openapi(Some(&generated), &generated).map(|message| format!("{message} (written)"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn has_word(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(i, _)| {
        line[..i].chars().next_back().is_none_or(|c| !is_word(c))
            && line[i + word.len()..]
                .chars()
                .next()
                .is_none_or(|c| !is_word(c))
    })
}

fn collect(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "target") {
                collect(&p, keep, out);
            }
        } else if keep(&p) {
            out.push(p);
        }
    }
    out.sort();
}

/// Ambient state, hash order and randomness the domain crate must not touch.
const IMPURE: [&str; 12] = [
    "SystemTime",
    "Instant::now",
    "now_utc",
    "now_local",
    "std::fs",
    "std::env",
    "std::process",
    "std::net",
    "thread_rng",
    "getrandom",
    "HashMap",
    "HashSet",
];

/// Whole words the domain crate must not contain.
const FORBIDDEN_WORDS: [&str; 3] = ["unsafe", "f32", "f64"];

/// Everything the domain crate may depend on: no binding, I/O, network or runtime crate.
const ALLOWED_DEPENDENCIES: [&str; 9] = [
    "serde",
    "serde_json",
    "toml",
    "time",
    "rust_decimal",
    "sha2",
    "base64",
    // The sample's keyed hash: pure computation over its inputs.
    "hmac",
    // Signing from a seed and verifying, without default features: no random source.
    "ed25519-dalek",
];

/// Scans the non-comment lines of every `.rs` file in `src` and the `[dependencies]`
/// of `manifest`.
pub fn check_purity(src: &Path, manifest: &Path) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    collect(
        src,
        &|p| p.extension().is_some_and(|x| x == "rs"),
        &mut files,
    );
    let mut problems = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            let at = format!("{}:{}", f.display(), n + 1);
            for token in IMPURE {
                if code.contains(token) {
                    problems.push(format!("{at}: `{token}` in the domain crate"));
                }
            }
            // A wire value may be any word; only code can be unsafe or a float.
            let unquoted = outside_quotes(code);
            for word in FORBIDDEN_WORDS {
                if has_word(&unquoted, word) {
                    problems.push(format!("{at}: `{word}` in the domain crate"));
                }
            }
        }
    }
    let dependencies = if let Ok(text) = std::fs::read_to_string(manifest) {
        dependencies(&text)
    } else {
        problems.push(format!("{}: manifest not found", manifest.display()));
        Vec::new()
    };
    for name in &dependencies {
        if !ALLOWED_DEPENDENCIES.contains(&name.as_str()) {
            problems.push(format!(
                "{}: dependency `{name}` is not allowed in the domain crate",
                manifest.display()
            ));
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "🧊 pure: {} files without clock, I/O, hash order, unsafe or floats; {} dependencies",
            files.len(),
            dependencies.len()
        ))
    } else {
        Err(problems)
    }
}

/// The line without what stands between double quotes.
fn outside_quotes(line: &str) -> String {
    line.split('"').step_by(2).collect::<Vec<_>>().join(" ")
}

/// The keys of a manifest's `[dependencies]` table, written inline or as sub-tables.
fn dependencies(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']');
            inside = header == "dependencies";
            if let Some(name) = header.strip_prefix("dependencies.") {
                out.push(name.to_owned());
            }
        } else if inside
            && !line.starts_with('#')
            && let Some((key, _)) = line.split_once('=')
        {
            out.push(key.trim().trim_matches('"').to_owned());
        }
    }
    out
}

/// Tracked files plus untracked files git does not ignore.
fn tracked_files(root: &Path) -> Vec<PathBuf> {
    let out = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| root.join(l))
            .collect(),
        _ => Vec::new(),
    }
}

/// The local trees, which a clone does not have.
const LOCAL_TREES: [&str; 4] = [".specify/", ".claude/", "concepts/", "specs/"];
const POINTER_PATHS: [&str; 2] = ["concepts/", "specs/"];
/// Planning id prefixes with the least number of digits that makes one.
const POINTER_IDS: [(&str, usize); 4] = [("ADR-", 1), ("FR-", 3), ("SR-", 3), ("SC-", 3)];

/// Finds pointers into the planning trees in `files` (paths below `root`).
pub fn check_pointers(root: &Path, files: &[PathBuf]) -> Result<String, Vec<String>> {
    let mut problems = Vec::new();
    let mut scanned = 0;
    for f in files {
        let rel = f
            .strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        // The ignore file names the trees; the guard and its fixtures name the ids.
        if rel == ".gitignore"
            || rel == "xtask/src/main.rs"
            || rel.starts_with("xtask/tests/fixtures/pointers/")
            || LOCAL_TREES.iter().any(|tree| rel.starts_with(tree))
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        scanned += 1;
        for (n, line) in text.lines().enumerate() {
            for p in POINTER_PATHS {
                if starts_a_word(line, p) {
                    problems.push(format!("{rel}:{}: points into {p}", n + 1));
                }
            }
            for (id, digits) in POINTER_IDS {
                if has_id(line, id, digits) {
                    problems.push(format!("{rel}:{}: cites a planning id ({id}…)", n + 1));
                }
            }
            if has_task_id(line) {
                problems.push(format!("{rel}:{}: cites a task id (T###)", n + 1));
            }
        }
    }
    if problems.is_empty() {
        Ok(format!("🔗 pointers: {scanned} files stand alone"))
    } else {
        Err(problems)
    }
}

/// `needle` in `line`, not preceded by a letter, digit or underscore.
fn starts_a_word(line: &str, needle: &str) -> bool {
    line.match_indices(needle)
        .any(|(i, _)| line[..i].chars().next_back().is_none_or(|c| !is_word(c)))
}

/// `prefix` at the start of a word, followed by at least `digits` digits.
fn has_id(line: &str, prefix: &str, digits: usize) -> bool {
    line.match_indices(prefix).any(|(i, _)| {
        line[..i].chars().next_back().is_none_or(|c| !is_word(c))
            && line[i + prefix.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .count()
                >= digits
    })
}

/// `T` and exactly three digits as a word of its own.
fn has_task_id(line: &str) -> bool {
    let b = line.as_bytes();
    (0..b.len()).any(|i| {
        b[i] == b'T'
            && i + 4 <= b.len()
            && b[i + 1..i + 4].iter().all(u8::is_ascii_digit)
            && (i == 0 || !is_word(char::from(b[i - 1])))
            && (i + 4 == b.len() || !is_word(char::from(b[i + 4])))
    })
}

/// Every rule id in the text files below `dirs` has a row in `index` with a URL.
pub fn check_citations(dirs: &[PathBuf], index: &Path) -> Result<String, Vec<String>> {
    let Ok(index_text) = std::fs::read_to_string(index) else {
        return Err(vec![format!(
            "{}: the citation index is missing",
            index.display()
        )]);
    };
    let mut problems = Vec::new();
    let mut indexed = Vec::new();
    for row in index_text
        .lines()
        .filter(|l| l.trim_start().starts_with('|'))
    {
        for id in rule_ids(row) {
            if row.contains("https://") {
                indexed.push(id);
            } else {
                problems.push(format!("rule {id} has no primary-source URL"));
            }
        }
    }
    let mut files = Vec::new();
    for dir in dirs {
        collect(dir, &|_| true, &mut files);
    }
    let mut cited = 0;
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            for id in rule_ids(line) {
                cited += 1;
                if !indexed.contains(&id) {
                    problems.push(format!(
                        "{}:{}: rule id {id} is not in the citation index",
                        f.display(),
                        n + 1
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "📜 citations: {} rules indexed, {cited} citations resolve",
            indexed.len()
        ))
    } else {
        Err(problems)
    }
}

/// The rule ids in a line: `DE` or `EU`, then at least two alphanumeric segments,
/// joined by hyphens.
fn rule_ids(line: &str) -> Vec<String> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|token| {
            let mut segments = token.split('-');
            matches!(segments.next(), Some("DE" | "EU"))
                && segments.clone().count() >= 2
                && segments.all(|s| !s.is_empty())
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    #[test]
    fn purity_guard_fails_on_its_fixture() {
        let dir = fixtures().join("purity");
        let problems = check_purity(&dir, &dir.join("bad-manifest.toml")).unwrap_err();
        for needle in [
            "std::fs",
            "HashMap",
            "SystemTime",
            "now_utc",
            "`f64`",
            "`unsafe`",
            "`wasm-bindgen`",
            "`tokio`",
            "`reqwest`",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:?}"
            );
        }
        assert!(
            !problems.iter().any(|p| p.contains("bad.rs:1:")),
            "a comment was flagged"
        );
        assert!(
            !problems
                .iter()
                .any(|p| p.contains("`serde`") || p.contains("`proptest`")),
            "an allowed or a dev dependency was flagged"
        );
    }

    #[test]
    fn purity_guard_passes_the_real_crate() {
        let root = repo_root();
        let result = check_purity(
            &root.join("crates/fieldlink-core/src"),
            &root.join("crates/fieldlink-core/Cargo.toml"),
        );
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn pointers_guard_fails_on_its_fixture() {
        // Below the repository root the fixture is exempt; read through its own
        // directory as the root it is an ordinary file.
        let root = repo_root();
        let fixture = root.join("xtask/tests/fixtures/pointers/bad.md");
        assert!(check_pointers(&root, std::slice::from_ref(&fixture)).is_ok());
        let problems = check_pointers(&fixtures().join("pointers"), &[fixture]).unwrap_err();
        for needle in [
            "points into concepts/",
            "points into specs/",
            "ADR-",
            "FR-",
            "SR-",
            "SC-",
            "task id",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:?}"
            );
        }
        assert_eq!(problems.len(), 7, "{problems:?}");
    }

    #[test]
    fn pointers_guard_passes_clean_text() {
        let root = fixtures().join("pointers");
        let result = check_pointers(&root, &[root.join("good.md")]);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn citations_guard_fails_on_its_fixture() {
        let dir = fixtures().join("citations");
        let problems =
            check_citations(&[dir.join("catalog")], &dir.join("sources.md")).unwrap_err();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("DE-XYZ-99-1") && p.contains("catalog.toml:8")),
            "{problems:?}"
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("DE-HwO-1-1") && p.contains("no primary-source URL")),
            "{problems:?}"
        );
        assert!(
            !problems.iter().any(|p| p.contains("DE-NAV-13-2")),
            "an indexed rule was flagged: {problems:?}"
        );
    }

    #[test]
    fn citations_guard_fails_without_an_index() {
        let dir = fixtures().join("citations");
        assert!(check_citations(&[dir.join("catalog")], &dir.join("missing.md")).is_err());
    }

    #[test]
    fn queries_guard_fails_on_its_fixture() {
        let problems = check_queries(&[fixtures().join("queries")]).unwrap_err();
        for needle in [
            "bad.rs:3: query text assembled with `format!(`",
            "bad.rs:3: `query(` takes text that is not a literal",
            "bad.rs:4: query text assembled with `+ \"`",
            "bad.rs:5: `AssertSqlSafe`",
            "bad.rs:6: query text assembled with `concat!(`",
            "bad.rs:7: `now()`",
            "bad.rs:8: `query(` takes text that is not a literal",
            "bad.rs:14: `current_date`",
            "bad.sql:4: `current_timestamp`",
            "bad.sql:5: `current_date`",
            "bad.sql:8: `clock_timestamp`",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:#?}"
            );
        }
        // A comment, a literal and a constant are not flagged.
        assert!(
            !problems
                .iter()
                .any(|p| p.contains("bad.rs:1:") || p.contains("bad.rs:13:"))
        );
        assert!(!problems.iter().any(|p| p.contains("bad.sql:1:")));
    }

    #[test]
    fn queries_guard_passes_the_service() {
        let root = repo_root();
        let result = check_queries(&[root.join("services"), root.join("crates/fieldlink-service")]);
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn event_literals_guard_fails_on_its_fixture() {
        let dir = fixtures().join("event-literals");
        let problems =
            check_event_literals(std::slice::from_ref(&dir), &[dir.join("src/catalog.rs")])
                .unwrap_err();
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(problems[0].contains("bad.rs:4:") && problems[1].contains("bad.rs:6:"));
        // The catalogue itself is where the types are written.
        assert!(
            check_event_literals(std::slice::from_ref(&dir), &[dir.join("src/bad.rs")]).is_ok()
        );
    }

    #[test]
    fn event_literals_guard_passes_the_workspace() {
        let root = repo_root();
        let result = check_event_literals(
            &[
                root.join("crates"),
                root.join("tools"),
                root.join("services"),
            ],
            &catalogs(&root),
        );
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn person_view_guard_fails_on_its_fixture() {
        let dir = fixtures().join("person-view");
        let problems =
            check_person_view(&dir.join("openapi.json"), &dir.join("schema.sql")).unwrap_err();
        for needle in [
            "GET /api/v1/jobs: the parameter `person`",
            "the schema `JobListItem` of a coordinator's route has the property `monteur`",
            "the schema `Job` of a coordinator's route has the property `assignment`",
            "schema.sql:7: the table `visit_count` has the column `person`",
            "schema.sql:10: a view",
            "schema.sql:11: a view",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:#?}"
            );
        }
        // The firm's own routes and schemas may name a person; so may a closed visit,
        // and the table of visits itself.
        assert!(!problems.iter().any(|p| p.contains("FirmJob")));
        assert!(!problems.iter().any(|p| p.contains("/api/v1/firm/jobs")));
        assert!(!problems.iter().any(|p| p.contains("schema.sql:4:")));
        assert!(!problems.iter().any(|p| p.contains("VisitView")));
        assert_eq!(problems.len(), 6, "{problems:#?}");
    }

    #[test]
    fn person_view_guard_passes_the_service() {
        let root = repo_root();
        let result = check_person_view(
            &root.join("services/fieldlinkd/openapi.json"),
            &root.join("services/fieldlinkd/schema.sql"),
        );
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn event_data_guard_fails_on_its_fixture() {
        let problems = check_event_data(&fixtures().join("event-data")).unwrap_err();
        for needle in [
            "de.fieldlink.job.submitted: `serial` is not an allowed property",
            "de.fieldlink.job.submitted: `serial` is named as a serial",
            "de.fieldlink.job.submitted: `result.document` is not an allowed property",
            "de.fieldlink.job.submitted: `result.document` is described as a reading",
            "de.fieldlink.job.submitted: `marks.capture` is not an allowed property",
            "de.fieldlink.job.submitted: `held` is described as a person",
            "de.fieldlink.job.moved: the type has no list of allowed properties",
            "de.fieldlink.statement.sealed: `total` is not an allowed property",
            "de.fieldlink.statement.sealed: `total` is named as a total",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:#?}"
            );
        }
        // An allowed property with a plain description is not flagged.
        assert!(!problems.iter().any(|p| p.contains("`job_id`")));
        assert!(!problems.iter().any(|p| p.contains("`firm`")));
    }

    #[test]
    fn event_data_guard_passes_the_schemas() {
        let result = check_event_data(&repo_root().join("schemas/events/v1"));
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn anrede_guard_fails_on_its_fixture() {
        let problems = check_anrede(&[fixtures().join("anrede")]).unwrap_err();
        // The quoted comment and the marked letter pass; a pronoun that opens a
        // clause is flagged too, and is reworded or marked.
        assert_eq!(problems.len(), 3, "{problems:#?}");
        assert!(problems[0].contains("bad.rs:3:") && problems[1].contains("bad.rs:6:"));
        assert!(problems[2].contains("bad.rs:7:"));
    }

    #[test]
    fn anrede_guard_passes_the_workspace() {
        let root = repo_root();
        let result = check_anrede(&[
            root.join("crates"),
            root.join("tools"),
            root.join("services"),
            root.join("web/src"),
        ]);
        assert!(result.is_ok(), "{result:#?}");
    }

    #[test]
    fn openapi_guard_fails_on_its_fixture() {
        let dir = fixtures().join("openapi");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let (committed, generated) = (read("committed.json"), read("generated.json"));
        let problems = check_openapi(Some(&committed), &generated).unwrap_err();
        assert!(
            problems[0].contains("differs from the service at line 3"),
            "{problems:?}"
        );
        assert!(check_openapi(None, &generated).unwrap_err()[0].contains("is missing"));
        assert!(check_openapi(Some(&generated), &generated).is_ok());
        let old = generated.replace("3.1.0", "3.0.3");
        assert!(check_openapi(Some(&old), &old).unwrap_err()[0].contains("not OpenAPI 3.1"));
    }

    #[test]
    fn the_lock_file_holds_an_ed25519_unaffected_by_the_double_key_oracle() {
        let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).unwrap();
        let versions = record::locked_versions(&lock, "ed25519-dalek");
        assert!(!versions.is_empty());
        for version in versions {
            let major: u32 = version.split('.').next().unwrap().parse().unwrap();
            assert!(major >= 2, "ed25519-dalek {version}");
        }
        // The lock file merges normal and development dependencies; cargo tells them apart.
        let tree = Command::new("cargo")
            .args([
                "tree",
                "-q",
                "-p",
                "fieldlink-core",
                "-e",
                "normal",
                "--prefix",
                "none",
                "--offline",
            ])
            .current_dir(repo_root())
            .output()
            .unwrap();
        let tree = String::from_utf8(tree.stdout).unwrap();
        assert!(tree.contains("ed25519-dalek"), "{tree}");
        for random in ["getrandom", "rand_core"] {
            assert!(
                !tree.lines().any(|line| line.starts_with(random)),
                "{random}: {tree}"
            );
        }
    }

    #[test]
    fn page_guard_passes_the_repository_and_fails_on_its_fixtures() {
        let (pages, templates) = record::repository_pages(&repo_root()).unwrap();
        assert!(record::check_pages(&pages, &templates).is_ok());
        let fixture = |name: &str| {
            (
                name.to_owned(),
                std::fs::read_to_string(fixtures().join("pages").join(name)).unwrap(),
            )
        };
        let problems =
            record::check_pages(&[fixture("record.html")], &[fixture("verify.html")]).unwrap_err();
        for needle in [
            "record.html: an event handler onerror=",
            "record.html: an absolute address (https://)",
            "verify.html: script-src allows 'unsafe-inline'",
            "verify.html: an inline script",
        ] {
            assert!(
                problems.iter().any(|p| p == needle),
                "{needle}: {problems:#?}"
            );
        }
    }

    #[test]
    fn the_sample_bundle_is_valid_and_its_changed_copy_names_the_photo() {
        let (good, changed) = record::sample_bundles(&repo_root()).unwrap();
        let none = fieldlink_core::keys::Keys::none();
        assert!(fieldlink_core::bundle::verify(&good, &none).valid);
        let verdict = fieldlink_core::bundle::verify(&changed, &none);
        assert!(!verdict.valid);
        assert!(
            verdict.sentence.contains("photos/sha256-"),
            "{}",
            verdict.sentence
        );
        // Equal facts and instant: equal bytes on every build.
        assert_eq!(record::sample_bundles(&repo_root()).unwrap().0, good);
    }

    #[test]
    fn a_first_job_above_its_budget_fails_and_leaves_nothing() {
        if std::env::var("FIELDLINK_TEST_DATABASE_URL").is_err() {
            eprintln!("skipped: set FIELDLINK_TEST_DATABASE_URL (just test-db) to run the road");
            return;
        }
        let root = repo_root();
        let before = first_job::leftovers(&root);
        let failed = first_job::run(&root, 1).unwrap_err();
        assert!(failed[0].starts_with("⏱️ first job: "), "{failed:?}");
        assert!(failed[0].contains("of 1 s"));
        assert_eq!(first_job::leftovers(&root), before);
    }

    #[test]
    fn rule_ids_are_found_by_their_grammar() {
        assert_eq!(
            rule_ids("rule = \"DE-NAV-13-2\" # and (`EU-MID-2014-32`), DE-DGUV-V3-3."),
            ["DE-NAV-13-2", "EU-MID-2014-32", "DE-DGUV-V3-3"]
        );
        assert!(rule_ids("DE-NAV DE- XDE-NAV-13-2 DE--13 DE-NAV-13- de-nav-13-2").is_empty());
    }
}
