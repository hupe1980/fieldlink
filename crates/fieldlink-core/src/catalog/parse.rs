//! Compiling a catalogue's files into a [`Catalog`], or into every error at once.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize, Serializer};

use super::model::{
    Capture, CaptureKind, Catalog, Check, ChoiceOption, DEFAULT_ATTEMPTS, DEFAULT_SHARP_THRESHOLD,
    Fact, JobType, MAX_ATTEMPTS, MAX_SHARP_THRESHOLD, NachweisKind, Per, RESULT_SHAPES,
    Requirement, ResultField, Retention, Step, Subject,
};
use super::tree::{Entry, Errors, Placed, Table};
use super::version;
use toml::de::DeValue;

use crate::appointment::{AppointmentPolicy, MAX_LEAD_DAYS, MIN_LEAD_DAYS, Policy};
use crate::evidence::{Register, Unit};
use crate::explain;
use crate::golden;
use crate::ids::{Id, RuleId};
use crate::limits::{
    Limit, MAX_CAPTURES, MAX_FILE_BYTES, MAX_FILES, MAX_OPTIONS, MAX_REGISTERS, MAX_STEPS,
};
use crate::owed::PriceRoles;

/// One file of a catalogue or of a data directory: its path relative to that
/// directory, with `/` between the parts, and its text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFile {
    /// The path relative to the directory.
    pub path: String,
    /// The file's text.
    pub text: String,
}

/// What the value under a key must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A string.
    Text,
    /// A list.
    List,
    /// A table.
    Table,
    /// A date without a time.
    Date,
    /// `true` or `false`.
    Flag,
    /// A whole number.
    Whole,
}

/// The stable code of a [`CompileError`], of a catalogue or of a data directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "each variant is its code, spelled in `as_str`")]
pub enum CompileCode {
    TomlSyntax,
    UnknownKey,
    MissingKey,
    WrongType(Shape),
    InvalidId,
    DuplicateId,
    UnknownNachweis,
    WrongSubject,
    UnknownScope,
    UnknownCaptureKind,
    UnknownCheck,
    UnknownFact,
    UnknownPer,
    UnknownRetention,
    InvalidRuleId,
    Empty,
    UnexpectedFile,
    JobIdMismatch,
    UnknownJob,
    InvalidTest,
    InvalidText,
    InvalidRegister,
    InvalidEmail,
    UnknownBundesland,
    UnknownAnrede,
    InvalidValidity,
    OutOfRange,
    InvalidPostcodeRange,
    OverlappingLots,
    UnlistedJob,
    UnknownPriceItem,
    MissingPrice,
    InvalidPrice,
    UnknownFirm,
    UnknownResult,
    UnknownResultField,
    ResultFieldKind,
    ResultFieldTwice,
    ResultFieldMissing,
    InvalidValue,
    UnknownParty,
    Limit(Limit),
}

impl CompileCode {
    /// Every code the compiler can report.
    pub const ALL: [Self; 55] = [
        Self::TomlSyntax,
        Self::UnknownKey,
        Self::MissingKey,
        Self::WrongType(Shape::Text),
        Self::WrongType(Shape::List),
        Self::WrongType(Shape::Table),
        Self::WrongType(Shape::Date),
        Self::WrongType(Shape::Flag),
        Self::WrongType(Shape::Whole),
        Self::InvalidId,
        Self::DuplicateId,
        Self::UnknownNachweis,
        Self::WrongSubject,
        Self::UnknownScope,
        Self::UnknownCaptureKind,
        Self::UnknownCheck,
        Self::UnknownFact,
        Self::UnknownPer,
        Self::UnknownRetention,
        Self::InvalidRuleId,
        Self::Empty,
        Self::UnexpectedFile,
        Self::JobIdMismatch,
        Self::UnknownJob,
        Self::InvalidTest,
        Self::InvalidText,
        Self::InvalidRegister,
        Self::InvalidEmail,
        Self::UnknownBundesland,
        Self::UnknownAnrede,
        Self::InvalidValidity,
        Self::OutOfRange,
        Self::InvalidPostcodeRange,
        Self::OverlappingLots,
        Self::UnlistedJob,
        Self::UnknownPriceItem,
        Self::MissingPrice,
        Self::InvalidPrice,
        Self::UnknownFirm,
        Self::UnknownResult,
        Self::UnknownResultField,
        Self::ResultFieldKind,
        Self::ResultFieldTwice,
        Self::ResultFieldMissing,
        Self::InvalidValue,
        Self::UnknownParty,
        Self::Limit(Limit::FileSize),
        Self::Limit(Limit::Files),
        Self::Limit(Limit::Steps),
        Self::Limit(Limit::Captures),
        Self::Limit(Limit::Options),
        Self::Limit(Limit::Label),
        Self::Limit(Limit::Records),
        Self::Limit(Limit::Registers),
        Self::Limit(Limit::Text),
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TomlSyntax => "toml-syntax",
            Self::UnknownKey => "unknown-key",
            Self::MissingKey => "missing-key",
            Self::WrongType(_) => "wrong-type",
            Self::InvalidId => "invalid-id",
            Self::DuplicateId => "duplicate-id",
            Self::UnknownNachweis => "unknown-nachweis",
            Self::WrongSubject => "wrong-subject",
            Self::UnknownScope => "unknown-scope",
            Self::UnknownCaptureKind => "unknown-capture-kind",
            Self::UnknownCheck => "unknown-check",
            Self::UnknownFact => "unknown-fact",
            Self::UnknownPer => "unknown-per",
            Self::UnknownRetention => "unknown-retention",
            Self::InvalidRuleId => "invalid-rule-id",
            Self::Empty => "empty",
            Self::UnexpectedFile => "unexpected-file",
            Self::JobIdMismatch => "job-id-mismatch",
            Self::UnknownJob => "unknown-job",
            Self::InvalidTest => "invalid-test",
            Self::InvalidText => "invalid-text",
            Self::InvalidRegister => "invalid-register",
            Self::InvalidEmail => "invalid-email",
            Self::UnknownBundesland => "unknown-bundesland",
            Self::UnknownAnrede => "unknown-anrede",
            Self::InvalidValidity => "invalid-validity",
            Self::OutOfRange => "out-of-range",
            Self::InvalidPostcodeRange => "invalid-postcode-range",
            Self::OverlappingLots => "overlapping-lots",
            Self::UnlistedJob => "unlisted-job",
            Self::UnknownPriceItem => "unknown-price-item",
            Self::MissingPrice => "missing-price",
            Self::InvalidPrice => "invalid-price",
            Self::UnknownFirm => "unknown-firm",
            Self::UnknownResult => "unknown-result",
            Self::UnknownResultField => "unknown-result-field",
            Self::ResultFieldKind => "result-field-kind",
            Self::ResultFieldTwice => "result-field-twice",
            Self::ResultFieldMissing => "result-field-missing",
            Self::InvalidValue => "invalid-value",
            Self::UnknownParty => "unknown-party",
            Self::Limit(l) => l.code(),
        }
    }
}

impl Serialize for CompileCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One mistake in a catalogue or a data directory, with its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompileError {
    /// The file's path relative to its directory.
    pub file: String,
    /// The line, counted from 1.
    pub line: usize,
    /// The column in characters, counted from 1.
    pub column: usize,
    /// The stable code.
    pub code: CompileCode,
    /// The German sentence.
    pub sentence: String,
}

/// `file:line:column: sentence`.
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.file, self.line, self.column, self.sentence
        )
    }
}

impl std::error::Error for CompileError {}

/// What a requirement is checked against: the kinds as written, valid or not, so one
/// mistake in a kind does not hide behind an error on every job type that uses it.
/// A part that could not be read is `None` and is not checked against.
struct Declared {
    subject: Option<Subject>,
    scopes: Option<BTreeSet<String>>,
}

enum Role<'a> {
    Catalog,
    Job(&'a str),
    Tests,
    Unexpected,
    Ignored,
}

fn classify(path: &str) -> Role<'_> {
    if path == "catalog.toml" {
        return Role::Catalog;
    }
    // Only TOML is catalogue content; a desktop's hidden files beside it are not.
    let is_toml = std::path::Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));
    if !is_toml {
        return Role::Ignored;
    }
    for (dir, is_job) in [("jobs/", true), ("tests/", false)] {
        if let Some(rest) = path.strip_prefix(dir) {
            return match rest.strip_suffix(".toml") {
                Some(stem) if !stem.is_empty() && !stem.contains('/') => {
                    if is_job {
                        Role::Job(stem)
                    } else {
                        Role::Tests
                    }
                }
                _ => Role::Unexpected,
            };
        }
    }
    Role::Unexpected
}

/// Compiles a catalogue from its files; file order does not matter.
///
/// Every error found is returned, sorted by file, line and column: only a file that
/// is not TOML at all is not read further. A catalogue with any error yields no job
/// types.
///
/// ```
/// use fieldlink_core::{SourceFile, compile};
///
/// let catalog = compile(&[SourceFile {
///     path: "catalog.toml".to_owned(),
///     text: "[catalogue]\nname = \"Beispiel\"\n".to_owned(),
/// }])
/// .map_err(|errors| errors[0].to_string())?;
/// assert!(catalog.version().as_str().starts_with("sha256:"));
/// assert!(catalog.jobs().is_empty());
/// # Ok::<(), String>(())
/// ```
pub fn compile(files: &[SourceFile]) -> Result<Catalog, Vec<CompileError>> {
    if files.len() > MAX_FILES {
        return Err(vec![CompileError {
            file: ".".to_owned(),
            line: 1,
            column: 1,
            code: CompileCode::Limit(Limit::Files),
            sentence: explain::limit(Limit::Files),
        }]);
    }
    let mut ordered: Vec<&SourceFile> = files.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));

    let mut errors = Errors::default();
    let missing = SourceFile {
        path: "catalog.toml".to_owned(),
        text: String::new(),
    };
    // A missing catalog.toml reads as an empty one: its header is what is missing.
    let mut catalog_file = Some(&missing);
    let mut job_files = Vec::new();
    let mut test_files = Vec::new();
    let mut previous = None;
    for file in ordered.iter().copied() {
        if previous == Some(file.path.as_str()) {
            errors.push(&file.path, 0, CompileCode::UnexpectedFile, "");
            continue;
        }
        previous = Some(file.path.as_str());
        let role = classify(&file.path);
        let oversized = file.text.len() > MAX_FILE_BYTES;
        match role {
            Role::Ignored => {}
            Role::Unexpected => errors.push(&file.path, 0, CompileCode::UnexpectedFile, ""),
            _ if oversized => {
                errors.push(&file.path, 0, CompileCode::Limit(Limit::FileSize), "");
                if matches!(role, Role::Catalog) {
                    catalog_file = None;
                }
            }
            Role::Catalog => catalog_file = Some(file),
            Role::Job(stem) => job_files.push((file, stem)),
            Role::Tests => test_files.push(file),
        }
    }

    let tree = catalog_file.and_then(|file| errors.parse(file).map(|tree| (file, tree)));
    let (name, read, sharp_threshold) = match &tree {
        Some((file, tree)) => build_catalog(Table::root(&file.path, tree), &mut errors),
        None => (None, None, DEFAULT_SHARP_THRESHOLD),
    };
    // Requirements are checked against the kinds only if those could be read.
    let (kinds, declared) = match read {
        Some((kinds, declared)) => (kinds, Some(declared)),
        None => (BTreeMap::new(), None),
    };

    let mut jobs = BTreeMap::new();
    for (file, stem) in job_files {
        if let Some(tree) = errors.parse(file)
            && let Some(job) = build_job(
                stem,
                Table::root(&file.path, &tree),
                declared.as_ref(),
                &mut errors,
            )
        {
            jobs.insert(job.id.clone(), job);
        }
    }

    let catalogue_is_valid = errors.len() == 0;
    let mut names = BTreeSet::new();
    let mut tests = Vec::new();
    for file in test_files {
        tests.extend(golden::parse(
            file,
            catalogue_is_valid.then_some(&jobs),
            &mut names,
            &mut errors,
        ));
    }
    tests.sort_by(|a, b| a.name.cmp(&b.name));

    if errors.len() > 0 {
        ordered.push(&missing);
        return Err(errors.finish(&ordered));
    }
    // Without an error the name was read.
    let name = name.unwrap_or_default();
    let version = version::of(&name, &kinds, &jobs, sharp_threshold);
    Ok(Catalog {
        name,
        nachweis_kinds: kinds,
        jobs,
        sharp_threshold,
        golden: tests,
        version,
    })
}

type Kinds = (BTreeMap<Id, NachweisKind>, BTreeMap<String, Declared>);

/// A whole number under `key` within `min..=max`, or `default` when the key is absent.
fn ranged(t: Table<'_>, key: &str, min: u64, max: u64, default: u64, e: &mut Errors) -> u64 {
    let Some(entry) = t.get(key) else {
        return default;
    };
    match e.whole(entry) {
        Some(value) if (min..=max).contains(&value) => value,
        Some(_) => {
            let sentence = explain::invalid_value(key, min, max);
            e.push_sentence(t.file, entry.at(), CompileCode::InvalidValue, sentence);
            default
        }
        None => default,
    }
}

/// `[check.sharp] threshold`: the least measure of a sharp photo.
fn build_sharp_threshold(t: Table<'_>, e: &mut Errors) -> u32 {
    let sharp = t
        .get("check")
        .and_then(|entry| e.table(entry))
        .and_then(|check| {
            e.known(check, &["sharp"]);
            check.get("sharp")
        })
        .and_then(|entry| e.table(entry));
    let Some(sharp) = sharp else {
        return DEFAULT_SHARP_THRESHOLD;
    };
    e.known(sharp, &["threshold"]);
    let value = ranged(
        sharp,
        "threshold",
        1,
        u64::from(MAX_SHARP_THRESHOLD),
        u64::from(DEFAULT_SHARP_THRESHOLD),
        e,
    );
    u32::try_from(value).unwrap_or(DEFAULT_SHARP_THRESHOLD)
}

/// `catalog.toml`: the name, the kinds and the photo threshold; no kinds if they
/// could not be read at all.
fn build_catalog(t: Table<'_>, e: &mut Errors) -> (Option<String>, Option<Kinds>, u32) {
    e.known(t, &["catalogue", "nachweis", "check"]);
    let sharp_threshold = build_sharp_threshold(t, e);
    let name = e
        .need(t, "catalogue")
        .and_then(|entry| e.table(entry))
        .and_then(|header| {
            e.known(header, &["name"]);
            e.need_text(header, "name")
        })
        .map(|name| e.label(name));
    let kinds = match t.get("nachweis") {
        Some(entry) => e.table(entry).map(|table| build_kinds(table, e)),
        None => Some(Kinds::default()),
    };
    (name, kinds, sharp_threshold)
}

fn build_kinds(table: Table<'_>, e: &mut Errors) -> Kinds {
    let (mut kinds, mut declared) = Kinds::default();
    for entry in table.entries() {
        let before = e.len();
        let id = e.id(entry.name());
        let Some(kind) = e.table(entry) else {
            let unread = Declared {
                subject: None,
                scopes: None,
            };
            declared.insert(entry.key.to_owned(), unread);
            continue;
        };
        e.known(kind, &["subject", "label", "scopes", "rule"]);
        let subject = e.need_text(kind, "subject").and_then(|raw| match raw.text {
            "firm" => Some(Subject::Firm),
            "person" => Some(Subject::Person),
            other => {
                e.push(raw.file, raw.at, CompileCode::WrongSubject, other);
                None
            }
        });
        let label = e.need_text(kind, "label").map(|raw| e.label(raw));
        let raw_scopes = match kind.get("scopes") {
            Some(entry) => e.texts(entry),
            None => Some(Vec::new()),
        };
        let scopes = unique_ids(raw_scopes.as_deref().unwrap_or_default(), e);
        let rule = e.opt_text(kind, "rule").and_then(|raw| {
            let rule = RuleId::parse(raw.text).ok();
            if rule.is_none() {
                e.push(raw.file, raw.at, CompileCode::InvalidRuleId, raw.text);
            }
            rule
        });
        declared.insert(
            entry.key.to_owned(),
            Declared {
                subject,
                scopes: raw_scopes.map(|list| list.iter().map(|s| s.text.to_owned()).collect()),
            },
        );
        if let (Some(id), Some(subject), Some(label), true) =
            (id, subject, label, e.len() == before)
        {
            kinds.insert(
                id.clone(),
                NachweisKind {
                    id,
                    subject,
                    label,
                    scopes,
                    rule,
                },
            );
        }
    }
    (kinds, declared)
}

/// The ids of a list, each valid and named once.
fn unique_ids(raw: &[Placed<'_>], e: &mut Errors) -> Vec<Id> {
    let mut out = Vec::new();
    for item in raw {
        if let Some(id) = e.id(*item) {
            if out.contains(&id) {
                e.push(item.file, item.at, CompileCode::DuplicateId, id.as_str());
            } else {
                out.push(id);
            }
        }
    }
    out
}

fn build_job(
    stem: &str,
    t: Table<'_>,
    declared: Option<&BTreeMap<String, Declared>>,
    e: &mut Errors,
) -> Option<JobType> {
    let before = e.len();
    e.known(
        t,
        &[
            "id",
            "name",
            "result",
            "profile",
            "attempts",
            "prices",
            "price_for",
            "retention",
            "requires",
            "step",
            "register",
            "appointment",
        ],
    );
    let id = Id::parse(stem)
        .map_err(|_| e.push(t.file, 0, CompileCode::InvalidId, stem))
        .ok();
    if let Some(given) = e.opt_text(t, "id")
        && given.text != stem
    {
        e.push(t.file, given.at, CompileCode::JobIdMismatch, given.text);
    }
    let name = e.need_text(t, "name").map(|raw| e.label(raw));
    let result = e.need_text(t, "result").and_then(|raw| {
        if RESULT_SHAPES.contains(&raw.text) {
            return Some(raw.text.to_owned());
        }
        e.push(t.file, raw.at, CompileCode::UnknownResult, raw.text);
        None
    });
    let attempts = ranged(
        t,
        "attempts",
        1,
        u64::from(MAX_ATTEMPTS),
        u64::from(DEFAULT_ATTEMPTS),
        e,
    );
    let prices = e.need(t, "prices").and_then(|entry| {
        let raw = e.texts(entry)?;
        if raw.is_empty() {
            e.push(t.file, entry.at(), CompileCode::Empty, "prices");
        }
        Some(unique_ids(&raw, e))
    });
    // Without price items there is nothing to name; that is its own error.
    let price_for = prices
        .as_ref()
        .filter(|prices| !prices.is_empty())
        .and_then(|prices| price_roles(t, prices, e));
    let retention = e.need_text(t, "retention").and_then(|raw| match raw.text {
        "messgeraet-5" => Some(Retention::Messgeraet5),
        "werk-2" => Some(Retention::Werk2),
        "bauwerk-5" => Some(Retention::Bauwerk5),
        other => {
            e.push(t.file, raw.at, CompileCode::UnknownRetention, other);
            None
        }
    });
    let requires = t.get("requires").and_then(|entry| e.table(entry));
    if let Some(requires) = requires {
        e.known(requires, &["firm", "person"]);
    }
    let requires_firm = requirements(requires, Subject::Firm, declared, e);
    let requires_person = requirements(requires, Subject::Person, declared, e);
    let profile = build_profile(t, result.as_deref(), e);
    let meter_fields = profile.is_none_or(|p| p.meter_fields);
    let steps = build_steps(t, result.as_deref().unwrap_or_default(), meter_fields, e);
    let registers = build_registers(t, e);
    let appointment = build_appointment(t, e);
    if profile.is_some_and(|p| !p.meter_fields) && !registers.is_empty() {
        e.push(t.file, t.at, CompileCode::UnknownKey, "register");
    }
    let job = JobType {
        id: id?,
        name: name?,
        requires_firm,
        requires_person,
        steps,
        result: result?,
        profile: profile?,
        attempts: u8::try_from(attempts).unwrap_or(DEFAULT_ATTEMPTS),
        prices: prices?,
        price_for: price_for?,
        retention: retention?,
        registers,
        appointment: appointment?,
    };
    (e.len() == before).then_some(job)
}

/// `[appointment]`: `policy`, with `window` for `agreed` and `client`, and `lead_days` for `notice`, and
/// an optional `rule`.
fn build_appointment(t: Table<'_>, e: &mut Errors) -> Option<AppointmentPolicy> {
    let table = e.need(t, "appointment").and_then(|entry| e.table(entry))?;
    let raw = e.need_text(table, "policy")?;
    let policy = match raw.text {
        "none" => {
            e.known(table, &["policy", "rule"]);
            Policy::None
        }
        "agreed" | "client" => {
            e.known(table, &["policy", "window", "rule"]);
            let window = match table.get("window") {
                None => false,
                Some(entry) => {
                    if let DeValue::Boolean(flag) = entry.value() {
                        *flag
                    } else {
                        e.wrong(entry, Shape::Flag);
                        false
                    }
                }
            };
            if raw.text == "client" {
                Policy::Client { window }
            } else {
                Policy::Agreed { window }
            }
        }
        "notice" => {
            e.known(table, &["policy", "lead_days", "rule"]);
            let lead = table
                .get("lead_days")
                .map_or(Some(u64::from(MIN_LEAD_DAYS)), |entry| {
                    let value = e.whole(entry)?;
                    let range = u64::from(MIN_LEAD_DAYS)..=u64::from(MAX_LEAD_DAYS);
                    if !range.contains(&value) {
                        e.push_sentence(
                            t.file,
                            entry.at(),
                            CompileCode::InvalidValue,
                            explain::lead_days(MIN_LEAD_DAYS, MAX_LEAD_DAYS),
                        );
                        return None;
                    }
                    Some(value)
                })?;
            Policy::Notice {
                lead_days: u16::try_from(lead).unwrap_or(MIN_LEAD_DAYS),
            }
        }
        other => {
            e.push_sentence(
                raw.file,
                raw.at,
                CompileCode::InvalidValue,
                explain::unknown_policy(other),
            );
            return None;
        }
    };
    let rule = match e.opt_text(table, "rule") {
        None => None,
        Some(raw) => {
            let rule = RuleId::parse(raw.text).ok();
            if rule.is_none() {
                e.push(raw.file, raw.at, CompileCode::InvalidRuleId, raw.text);
                return None;
            }
            rule
        }
    };
    Some(AppointmentPolicy { policy, rule })
}

fn build_profile(
    t: Table<'_>,
    shape: Option<&str>,
    e: &mut Errors,
) -> Option<&'static super::JobProfile> {
    let profile = match e.opt_text(t, "profile") {
        Some(raw) => super::profile::input_policy(raw.text).or_else(|| {
            e.push_sentence(
                t.file,
                raw.at,
                CompileCode::UnknownResult,
                "Das Eingabeprofil ist nicht im Katalog der unterstützten Profile enthalten."
                    .to_owned(),
            );
            None
        }),
        None => Some(&super::profile::LEGACY),
    };
    if let (Some(shape), Some(profile)) = (shape, profile)
        && (shape == super::DEVICE_CHANGE_V1 && !profile.meter_fields
            || shape != super::DEVICE_CHANGE_V1 && profile.id == super::profile::LEGACY.id)
    {
        e.push_sentence(
            t.file,
            t.at,
            CompileCode::UnknownResult,
            "Eingabeprofil und Ergebnisformat passen nicht zusammen.".to_owned(),
        );
    }
    profile
}

/// `[price_for]`: the item an accepted job earns, required, and the item a paid failed
/// visit earns, optional and another one; each one of `prices`.
fn price_roles(t: Table<'_>, prices: &[Id], e: &mut Errors) -> Option<PriceRoles> {
    let table = e.need(t, "price_for").and_then(|entry| e.table(entry))?;
    e.known(table, &["accepted", "failed-visit"]);
    let mut item = |key: &str, required: bool| -> Option<Option<Id>> {
        let raw = if required {
            e.need_text(table, key)?
        } else {
            match e.opt_text(table, key) {
                Some(raw) => raw,
                None => return Some(None),
            }
        };
        let id = e.id(raw)?;
        if !prices.contains(&id) {
            e.push(raw.file, raw.at, CompileCode::UnknownPriceItem, id.as_str());
            return None;
        }
        Some(Some(id))
    };
    let accepted = item("accepted", true)??;
    let failed_visit = item("failed-visit", false)?;
    if failed_visit.as_ref() == Some(&accepted) {
        let at = table.get("failed-visit").map_or(table.at, Entry::at);
        e.push(table.file, at, CompileCode::DuplicateId, accepted.as_str());
        return None;
    }
    Some(PriceRoles {
        accepted,
        failed_visit,
    })
}

/// The registers under `register`: what a job of this type has when it names none.
fn build_registers(t: Table<'_>, e: &mut Errors) -> Vec<Register> {
    let Some(entry) = t.get("register") else {
        return Vec::new();
    };
    let tables = e.tables(entry).unwrap_or_default();
    if tables.len() > MAX_REGISTERS {
        let code = CompileCode::Limit(Limit::Registers);
        e.push(t.file, entry.at(), code, "");
        return Vec::new();
    }
    let mut registers: Vec<Register> = Vec::new();
    for r in tables {
        e.known(r, &["code", "unit"]);
        let code = e.need_text(r, "code").and_then(|raw| {
            if !Register::is_code(raw.text) {
                e.push(raw.file, raw.at, CompileCode::InvalidRegister, raw.text);
                return None;
            }
            if registers.iter().any(|known| known.code == raw.text) {
                e.push(raw.file, raw.at, CompileCode::DuplicateId, raw.text);
                return None;
            }
            Some(raw.text.to_owned())
        });
        let unit = e.need_text(r, "unit").and_then(|raw| {
            let unit = Unit::parse(raw.text);
            if unit.is_none() {
                e.push(raw.file, raw.at, CompileCode::InvalidRegister, raw.text);
            }
            unit
        });
        if let (Some(code), Some(unit)) = (code, unit) {
            registers.push(Register { code, unit });
        }
    }
    registers
}

/// What `requires` asks of `subject`.
fn requirements(
    requires: Option<Table<'_>>,
    subject: Subject,
    declared: Option<&BTreeMap<String, Declared>>,
    e: &mut Errors,
) -> Vec<Requirement> {
    let raw = requires
        .and_then(|requires| requires.get(subject.as_str()))
        .and_then(|entry| e.tables(entry))
        .unwrap_or_default();
    let mut out = Vec::new();
    for r in raw {
        e.known(r, &["nachweis", "scope"]);
        let raw_scope = e.opt_text(r, "scope");
        let scope = raw_scope.and_then(|raw| e.id(raw));
        let Some(raw) = e.need_text(r, "nachweis") else {
            continue;
        };
        let nachweis = e.id(raw);
        match declared.map(|d| d.get(raw.text)) {
            // The kinds themselves could not be read; that error stands alone.
            None => {}
            Some(None) => {
                if nachweis.is_some() {
                    e.push(r.file, raw.at, CompileCode::UnknownNachweis, raw.text);
                }
            }
            Some(Some(kind)) => {
                if kind.subject.is_some_and(|s| s != subject) {
                    let sentence = explain::wrong_subject_required(raw.text, subject);
                    e.push_sentence(r.file, raw.at, CompileCode::WrongSubject, sentence);
                }
                if let (Some(raw_scope), Some(_), Some(scopes)) = (raw_scope, &scope, &kind.scopes)
                    && !scopes.contains(raw_scope.text)
                {
                    e.push(
                        r.file,
                        raw_scope.at,
                        CompileCode::UnknownScope,
                        raw_scope.text,
                    );
                }
            }
        }
        if let Some(nachweis) = nachweis {
            out.push(Requirement { nachweis, scope });
        }
    }
    out
}

/// The tables of the list under `key`, which needs at least `min` of them: `None`
/// after reporting a list that is absent, too short or not a list of tables.
fn at_least<'t>(
    table: Table<'t>,
    key: &str,
    min: usize,
    absent_at: usize,
    e: &mut Errors,
) -> Option<Vec<Table<'t>>> {
    let entry = table.get(key);
    let list = match entry {
        Some(entry) => e.tables(entry)?,
        None => Vec::new(),
    };
    if list.len() < min {
        let at = entry.map_or(absent_at, Entry::at);
        e.push(table.file, at, CompileCode::Empty, key);
        return None;
    }
    Some(list)
}

fn build_steps(t: Table<'_>, shape: &str, meter_fields: bool, e: &mut Errors) -> Vec<Step> {
    let Some(raw) = at_least(t, "step", 1, t.at, e) else {
        return Vec::new();
    };
    if let Some(extra) = raw.get(MAX_STEPS) {
        e.push(t.file, extra.at, CompileCode::Limit(Limit::Steps), "");
        return Vec::new();
    }
    let mut step_ids = BTreeSet::new();
    let mut capture_ids = BTreeSet::new();
    let mut filled = BTreeSet::new();
    let mut read_any = false;
    let mut observations = 0;
    let mut steps = Vec::new();
    for s in raw {
        e.known(s, &["id", "label", "capture"]);
        let id = e.need_text(s, "id").and_then(|raw| {
            let id = e.id(raw)?;
            if !step_ids.insert(id.clone()) {
                e.push(s.file, raw.at, CompileCode::DuplicateId, id.as_str());
            }
            Some(id)
        });
        let label = e.need_text(s, "label").map(|raw| e.label(raw));
        let mut captures = Vec::new();
        let raw = at_least(s, "capture", 1, s.at, e).unwrap_or_default();
        if let Some(extra) = raw.get(MAX_CAPTURES) {
            e.push(s.file, extra.at, CompileCode::Limit(Limit::Captures), "");
        } else {
            for capture in raw {
                if let Some(parsed) = build_capture(capture, &mut capture_ids, &mut filled, e) {
                    check_binding(shape, meter_fields, &parsed, capture, e);
                    if parsed.fills == Some(ResultField::Observation) {
                        observations += 1;
                        if observations == super::profile::MAX_OBSERVATIONS + 1 {
                            e.push_sentence(
                                capture.file,
                                capture.at,
                                CompileCode::ResultFieldTwice,
                                "Ein Arbeitsbericht darf höchstens 32 Erfassungen enthalten."
                                    .to_owned(),
                            );
                        }
                    }
                    captures.push(parsed);
                }
                read_any = true;
            }
        }
        if let (Some(id), Some(label)) = (id, label) {
            steps.push(Step {
                id,
                label,
                captures,
            });
        }
    }
    // A job type without a readable capture reports that alone.
    if read_any {
        for field in super::profile::fields(shape).1 {
            if !filled.contains(field) {
                let code = CompileCode::ResultFieldMissing;
                e.push(t.file, t.at, code, field.as_str());
            }
        }
    }
    steps
}

fn check_binding(
    shape: &str,
    meter_fields: bool,
    parsed: &Capture,
    capture: Table<'_>,
    e: &mut Errors,
) {
    if let Some(field) = parsed.fills
        && !super::profile::fields(shape).0.contains(&field)
    {
        e.push(
            capture.file,
            capture.at,
            CompileCode::UnknownResultField,
            field.as_str(),
        );
    }
    if let Some(field) = parsed.fills
        && let CaptureKind::Choice { options } = &parsed.kind
        && let Some(projection) =
            super::projections(shape).and_then(|fields| fields.iter().find(|p| p.field == field))
        && let super::ProjectionOp::Choice(allowed) = projection.op
        && options.iter().any(|o| !allowed.contains(&o.id.as_str()))
    {
        e.push_sentence(
            capture.file,
            capture.at,
            CompileCode::UnknownResultField,
            "Die Auswahl enthält ein für das Ergebnisformat unbekanntes Prüfergebnis.".to_owned(),
        );
    }
    if !meter_fields
        && !shape.is_empty()
        && matches!(
            parsed.kind,
            CaptureKind::Scan { expect: Some(_) }
                | CaptureKind::Reading { .. }
                | CaptureKind::Signature { unless: Some(_) }
        )
    {
        e.push_sentence(
            capture.file,
            capture.at,
            CompileCode::UnknownCaptureKind,
            "Für diese Erfassung fehlen die Angaben im Eingabeprofil.".to_owned(),
        );
    }
}

/// Checks the result binding and reserves scalar targets against duplicates.
fn build_fills(
    c: Table<'_>,
    kind: Option<&str>,
    filled: &mut BTreeSet<ResultField>,
    e: &mut Errors,
) -> Option<ResultField> {
    let raw = e.opt_text(c, "fills")?;
    let Some(field) = ResultField::parse(raw.text) else {
        e.push(c.file, raw.at, CompileCode::UnknownResultField, raw.text);
        return None;
    };
    // A field named twice is filled, whatever else is wrong with its capture.
    if !filled.insert(field) && field != ResultField::Observation {
        e.push(c.file, raw.at, CompileCode::ResultFieldTwice, raw.text);
    }
    if kind.is_some_and(|kind| !field.accepts(kind)) {
        let sentence = explain::result_field_kind(field);
        e.push_sentence(c.file, raw.at, CompileCode::ResultFieldKind, sentence);
    }
    Some(field)
}

/// Each capture kind with the one key of its own.
const KIND_KEYS: [(&str, &str); 7] = [
    ("scan", "expect"),
    ("reading", "per"),
    ("photo", "checks"),
    ("signature", "unless"),
    ("choice", "options"),
    ("text", ""),
    ("opaque", ""),
];

fn build_capture(
    c: Table<'_>,
    capture_ids: &mut BTreeSet<Id>,
    filled: &mut BTreeSet<ResultField>,
    e: &mut Errors,
) -> Option<Capture> {
    let before = e.len();
    let id = e.need_text(c, "id").and_then(|raw| {
        let id = e.id(raw)?;
        if !capture_ids.insert(id.clone()) {
            e.push(c.file, raw.at, CompileCode::DuplicateId, id.as_str());
        }
        Some(id)
    });
    let label = e.need_text(c, "label").map(|raw| e.label(raw));
    let kind = e.need_text(c, "kind");
    let own_key = kind.and_then(|kind| {
        let known = KIND_KEYS.iter().find(|(name, _)| *name == kind.text);
        if known.is_none() {
            e.push(c.file, kind.at, CompileCode::UnknownCaptureKind, kind.text);
        }
        known.map(|(_, key)| *key)
    });
    match own_key {
        // The key of another kind is as unknown as a misspelled one.
        Some("") => e.known(c, &["id", "kind", "label", "fills"]),
        Some(key) => e.known(c, &["id", "kind", "label", "fills", key]),
        None => e.known(
            c,
            &[
                "id", "kind", "label", "fills", "expect", "per", "checks", "unless", "options",
            ],
        ),
    }
    let known_kind = own_key.and(kind).map(|kind| kind.text);
    let fills = build_fills(c, known_kind, filled, e);
    let kind = match own_key? {
        "" if known_kind == Some("text") => CaptureKind::Text,
        "" => CaptureKind::Opaque,
        "expect" => CaptureKind::Scan {
            expect: e.opt_text(c, "expect").and_then(|fact| {
                if fact.text == Fact::DeviceSerial.as_str() {
                    Some(Fact::DeviceSerial)
                } else {
                    e.push(c.file, fact.at, CompileCode::UnknownFact, fact.text);
                    None
                }
            }),
        },
        "per" => {
            if let Some(per) = e.need_text(c, "per")
                && per.text != Per::Register.as_str()
            {
                e.push(c.file, per.at, CompileCode::UnknownPer, per.text);
            }
            CaptureKind::Reading { per: Per::Register }
        }
        "checks" => {
            let raw = c.get("checks").and_then(|entry| e.texts(entry));
            let mut checks = Vec::new();
            for check in raw.unwrap_or_default() {
                if check.text != Check::Sharp.as_str() {
                    e.push(c.file, check.at, CompileCode::UnknownCheck, check.text);
                } else if checks.contains(&Check::Sharp) {
                    e.push(c.file, check.at, CompileCode::DuplicateId, check.text);
                } else {
                    checks.push(Check::Sharp);
                }
            }
            CaptureKind::Photo { checks }
        }
        "unless" => CaptureKind::Signature {
            unless: e.opt_text(c, "unless").and_then(|fact| e.id(fact)),
        },
        _ => CaptureKind::Choice {
            options: build_options(c, kind.map_or(c.at, |kind| kind.at), e),
        },
    };
    let capture = Capture {
        id: id?,
        label: label?,
        kind,
        fills,
    };
    (e.len() == before).then_some(capture)
}

fn build_options(c: Table<'_>, kind_at: usize, e: &mut Errors) -> Vec<ChoiceOption> {
    let Some(raw) = at_least(c, "options", 2, kind_at, e) else {
        return Vec::new();
    };
    if let Some(extra) = raw.get(MAX_OPTIONS) {
        e.push(c.file, extra.at, CompileCode::Limit(Limit::Options), "");
        return Vec::new();
    }
    let mut options: Vec<ChoiceOption> = Vec::new();
    for o in raw {
        e.known(o, &["id", "label"]);
        let label = e.need_text(o, "label").map(|raw| e.label(raw));
        let Some(raw) = e.need_text(o, "id") else {
            continue;
        };
        if let (Some(id), Some(label)) = (e.id(raw), label) {
            if options.iter().any(|option| option.id == id) {
                e.push(c.file, raw.at, CompileCode::DuplicateId, id.as_str());
            } else {
                options.push(ChoiceOption { id, label });
            }
        }
    }
    options
}
