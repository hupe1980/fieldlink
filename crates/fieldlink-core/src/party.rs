//! The data directory: the Auftraggeber, the firms with their people and Nachweise,
//! and the frameworks, compiled from TOML into every error at once.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::catalog::{
    Catalog, CompileCode, CompileError, Entry, Errors, SourceFile, Subject, Table,
};
use crate::explain::{self, Refusal};
use crate::framework::{self, Framework, is_email};
use crate::golden;
use crate::ids::Id;
use crate::limits::{
    Limit, MAX_FILE_BYTES, MAX_NAME_CHARS, MAX_PERSON_ID_CHARS, MAX_RECORDS, MAX_TEXT_CHARS,
    exceeds_chars,
};
use crate::nachweis::{Holder, Nachweis};

/// A German federal state, by its two-letter code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[allow(missing_docs, reason = "each variant is its code")]
pub enum Bundesland {
    BW,
    BY,
    BE,
    BB,
    HB,
    HH,
    HE,
    MV,
    NI,
    NW,
    RP,
    SL,
    SN,
    ST,
    SH,
    TH,
}

impl Bundesland {
    /// The German name, as a sentence says it after „in".
    pub const fn name(self) -> &'static str {
        match self {
            Self::BW => "Baden-Württemberg",
            Self::BY => "Bayern",
            Self::BE => "Berlin",
            Self::BB => "Brandenburg",
            Self::HB => "Bremen",
            Self::HH => "Hamburg",
            Self::HE => "Hessen",
            Self::MV => "Mecklenburg-Vorpommern",
            Self::NI => "Niedersachsen",
            Self::NW => "Nordrhein-Westfalen",
            Self::RP => "Rheinland-Pfalz",
            Self::SL => "dem Saarland",
            Self::SN => "Sachsen",
            Self::ST => "Sachsen-Anhalt",
            Self::SH => "Schleswig-Holstein",
            Self::TH => "Thüringen",
        }
    }

    /// The sixteen states.
    pub const ALL: [Self; 16] = [
        Self::BW,
        Self::BY,
        Self::BE,
        Self::BB,
        Self::HB,
        Self::HH,
        Self::HE,
        Self::MV,
        Self::NI,
        Self::NW,
        Self::RP,
        Self::SL,
        Self::SN,
        Self::ST,
        Self::SH,
        Self::TH,
    ];

    /// The two-letter code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BW => "BW",
            Self::BY => "BY",
            Self::BE => "BE",
            Self::BB => "BB",
            Self::HB => "HB",
            Self::HH => "HH",
            Self::HE => "HE",
            Self::MV => "MV",
            Self::NI => "NI",
            Self::NW => "NW",
            Self::RP => "RP",
            Self::SL => "SL",
            Self::SN => "SN",
            Self::ST => "ST",
            Self::SH => "SH",
            Self::TH => "TH",
        }
    }

    /// The state of this code.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|land| land.as_str() == text)
    }
}

/// How customers are addressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Anrede {
    /// Formally.
    Sie,
    /// Informally.
    Du,
}

impl Anrede {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sie => "sie",
            Self::Du => "du",
        }
    }
}

/// The legal entity that gives work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Auftraggeber {
    /// The id.
    pub id: Id,
    /// The name.
    pub name: String,
    /// The state whose public holidays its working days follow.
    pub bundesland: Bundesland,
    /// The name its messages are sent under.
    pub sender_name: String,
    /// The address its messages are sent from.
    pub sender_email: String,
    /// How its customers are addressed.
    pub anrede: Anrede,
    /// The number a household calls, shown on its appointment page.
    pub phone: Option<String>,
}

/// A person who works for a firm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// The person's id, unique within the firm; what a visit and a result name.
    pub id: Id,
    /// The person's name and Nachweise.
    pub holder: Holder,
}

/// A partner firm with its people, from `firms/<id>.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmFile {
    /// The firm's id, the stem of its file.
    pub id: Id,
    /// The firm's name.
    pub name: String,
    /// The firm's Nachweise.
    pub nachweise: Vec<Nachweis>,
    /// The people who work for the firm, each with their Nachweise.
    pub people: Vec<Person>,
}

impl FirmFile {
    /// The firm as the holder [`eligible`](crate::eligible()) asks about.
    pub fn holder(&self) -> Holder {
        Holder {
            name: self.name.clone(),
            nachweise: self.nachweise.clone(),
        }
    }

    /// The person of this id.
    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|person| person.id.as_str() == id)
    }
}

/// A compiled data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    /// The Auftraggeber.
    pub auftraggeber: Auftraggeber,
    /// The firms, ordered by id.
    pub firms: Vec<FirmFile>,
    /// The frameworks, ordered by firm.
    pub frameworks: Vec<Framework>,
}

/// What a file of a data directory is, by its path.
pub(crate) enum Role<'a> {
    Auftraggeber,
    Firm(&'a str),
    Framework(&'a str),
    Unexpected,
    Ignored,
}

fn classify(path: &str) -> Role<'_> {
    if path == "auftraggeber.toml" {
        return Role::Auftraggeber;
    }
    // Only TOML is content; a desktop's hidden files beside it are not.
    let is_toml = std::path::Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));
    if !is_toml {
        return Role::Ignored;
    }
    let stem = |dir: &str| {
        let stem = path.strip_prefix(dir)?.strip_suffix(".toml")?;
        (!stem.is_empty() && !stem.contains('/')).then_some(stem)
    };
    match (stem("firms/"), stem("frameworks/")) {
        (Some(stem), _) => Role::Firm(stem),
        (_, Some(stem)) => Role::Framework(stem),
        _ => Role::Unexpected,
    }
}

pub(crate) fn unexpected(file: &SourceFile, e: &mut Errors) {
    let sentence = explain::unexpected_data_file();
    e.push_sentence(&file.path, 0, CompileCode::UnexpectedFile, sentence);
}

/// The files in path order with what each is. A path given twice and a file above
/// the size limit are reported and left out.
pub(crate) fn ordered<'a>(
    files: &'a [SourceFile],
    e: &mut Errors,
) -> Vec<(&'a SourceFile, Role<'a>)> {
    let mut sorted: Vec<&SourceFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = Vec::new();
    let mut previous = None;
    for file in sorted {
        if previous == Some(file.path.as_str()) {
            unexpected(file, e);
            continue;
        }
        previous = Some(file.path.as_str());
        let role = classify(&file.path);
        if !matches!(role, Role::Ignored | Role::Unexpected) && file.text.len() > MAX_FILE_BYTES {
            e.push(&file.path, 0, CompileCode::Limit(Limit::FileSize), "");
            continue;
        }
        out.push((file, role));
    }
    out
}

/// Compiles a data directory: `auftraggeber.toml`, `firms/<id>.toml` and
/// `frameworks/<id>.toml`, with paths relative to the directory.
///
/// Every error found is returned, sorted by file, line and column; only a file that
/// is not TOML at all is not read further. Nachweise are checked against the
/// catalogue as [`Holder::validate`] checks them, frameworks as
/// [`framework::compile`] does, and every framework belongs to a firm.
pub fn compile(catalog: &Catalog, files: &[SourceFile]) -> Result<Directory, Vec<CompileError>> {
    let mut errors = Errors::default();
    let missing = SourceFile {
        path: "auftraggeber.toml".to_owned(),
        text: String::new(),
    };
    // A missing auftraggeber.toml reads as an empty one: its keys are what is missing.
    let mut auftraggeber_file = &missing;
    let mut firm_files = Vec::new();
    let mut framework_files = Vec::new();
    for (file, role) in ordered(files, &mut errors) {
        match role {
            Role::Auftraggeber => auftraggeber_file = file,
            Role::Firm(stem) => firm_files.push((file, stem)),
            Role::Framework(stem) => framework_files.push((file, stem)),
            Role::Unexpected => unexpected(file, &mut errors),
            Role::Ignored => {}
        }
    }

    let auftraggeber = errors.parse(auftraggeber_file).and_then(|tree| {
        build_auftraggeber(Table::root(&auftraggeber_file.path, &tree), &mut errors)
    });
    let mut firms = Vec::new();
    for (file, stem) in &firm_files {
        if let Some(tree) = errors.parse(file) {
            let root = Table::root(&file.path, &tree);
            firms.extend(build_firm(catalog, stem, root, &mut errors));
        }
    }
    let frameworks = framework::build_all(catalog, &framework_files, &mut errors);
    // A firm whose own file has an error is still a firm that exists.
    let known: BTreeSet<&str> = firm_files.iter().map(|(_, stem)| *stem).collect();
    for (file, stem) in &framework_files {
        if !known.contains(stem) {
            errors.push(&file.path, 0, CompileCode::UnknownFirm, stem);
        }
    }

    match auftraggeber {
        Some(auftraggeber) if errors.len() == 0 => Ok(Directory {
            auftraggeber,
            firms,
            frameworks,
        }),
        _ => {
            let mut all: Vec<&SourceFile> = files.iter().collect();
            all.push(&missing);
            Err(errors.finish(&all))
        }
    }
}

fn build_auftraggeber(t: Table<'_>, e: &mut Errors) -> Option<Auftraggeber> {
    e.known(
        t,
        &[
            "id",
            "name",
            "bundesland",
            "sender_name",
            "sender_email",
            "anrede",
            "phone",
        ],
    );
    let id = e.need_text(t, "id").and_then(|raw| e.id(raw));
    let name = e.need_line(t, "name");
    let bundesland = e.need_text(t, "bundesland").and_then(|raw| {
        let land = Bundesland::parse(raw.text);
        if land.is_none() {
            e.push(raw.file, raw.at, CompileCode::UnknownBundesland, raw.text);
        }
        land
    });
    let sender_name = e.need_line(t, "sender_name");
    let sender_email = e.need_text(t, "sender_email").and_then(|raw| {
        if is_email(raw.text) {
            return Some(raw.text.to_owned());
        }
        e.push(raw.file, raw.at, CompileCode::InvalidEmail, raw.text);
        None
    });
    // Digits and the separators people write: `+49 2161 123-456`, `(02161) 123 456`.
    let phone = e.opt_text(t, "phone").and_then(|raw| {
        let plain = raw.text.trim();
        let allowed = |c: char| c.is_ascii_digit() || " +-/()".contains(c);
        let digits = plain.chars().filter(char::is_ascii_digit).count();
        if plain.chars().all(allowed) && (4..=20).contains(&digits) && plain.len() <= 40 {
            return Some(plain.to_owned());
        }
        e.push(raw.file, raw.at, CompileCode::InvalidValue, "phone");
        None
    });
    let anrede = match e.opt_text(t, "anrede") {
        None if t.get("anrede").is_some() => None,
        None => Some(Anrede::Sie),
        Some(raw) => match raw.text {
            "sie" => Some(Anrede::Sie),
            "du" => Some(Anrede::Du),
            other => {
                e.push(raw.file, raw.at, CompileCode::UnknownAnrede, other);
                None
            }
        },
    };
    Some(Auftraggeber {
        id: id?,
        name: name?,
        bundesland: bundesland?,
        sender_name: sender_name?,
        sender_email: sender_email?,
        anrede: anrede?,
        phone,
    })
}

/// The Nachweise under `nachweis`, each of a kind the catalogue declares for `subject`.
fn nachweise(catalog: &Catalog, t: Table<'_>, subject: Subject, e: &mut Errors) -> Vec<Nachweis> {
    let Some(entry) = t.get("nachweis") else {
        return Vec::new();
    };
    let tables = e.tables(entry).unwrap_or_default();
    if tables.len() > MAX_RECORDS {
        e.push(t.file, entry.at(), CompileCode::Limit(Limit::Records), "");
        return Vec::new();
    }
    let mut out = Vec::new();
    for r in tables {
        let before = e.len();
        let Some(record) = golden::record(e, r) else {
            continue;
        };
        let at = |key: &str| r.get(key).map_or(r.at, Entry::at);
        let texts = [
            Some(record.issuer.as_str()),
            record.number.as_deref(),
            record.review.as_ref().map(|review| review.by.as_str()),
        ];
        if texts
            .into_iter()
            .flatten()
            .any(|text| exceeds_chars(text, MAX_TEXT_CHARS))
        {
            e.push(r.file, r.at, CompileCode::Limit(Limit::Text), "");
        }
        match catalog.nachweis_kinds().get(&record.kind) {
            None => {
                let kind = record.kind.as_str();
                e.push(r.file, at("kind"), CompileCode::UnknownNachweis, kind);
            }
            Some(kind) => {
                if kind.subject != subject {
                    let sentence = Refusal::wrong_subject(&kind.label, subject).sentence;
                    e.push_sentence(r.file, at("kind"), CompileCode::WrongSubject, sentence);
                }
                if record
                    .valid_until
                    .is_some_and(|until| until < record.valid_from)
                {
                    let at = at("valid_until");
                    e.push(r.file, at, CompileCode::InvalidValidity, &kind.label);
                }
            }
        }
        if e.len() == before {
            out.push(record);
        }
    }
    out
}

fn build_firm(catalog: &Catalog, stem: &str, t: Table<'_>, e: &mut Errors) -> Option<FirmFile> {
    let before = e.len();
    e.known(t, &["name", "nachweis", "person"]);
    let id = Id::parse(stem)
        .map_err(|_| e.push(t.file, 0, CompileCode::InvalidId, stem))
        .ok();
    // A firm's name travels as the performer of a visit; receivers bound it.
    let name = e.need_text(t, "name").and_then(|raw| {
        if exceeds_chars(raw.text, MAX_NAME_CHARS) {
            e.push(raw.file, raw.at, CompileCode::Limit(Limit::Name), "");
            return None;
        }
        e.line(raw, "name")
    });
    let records = nachweise(catalog, t, Subject::Firm, e);
    let mut people: Vec<Person> = Vec::new();
    let persons = t.get("person").and_then(|entry| e.tables(entry));
    for person in persons.unwrap_or_default() {
        e.known(person, &["id", "name", "nachweis"]);
        let id = e.need_text(person, "id").and_then(|raw| {
            let id = e.id(raw)?;
            if exceeds_chars(raw.text, MAX_PERSON_ID_CHARS) {
                let sentence = explain::person_id_too_long();
                e.push_sentence(raw.file, raw.at, CompileCode::InvalidId, sentence);
                return None;
            }
            if people.iter().any(|known| known.id == id) {
                e.push(raw.file, raw.at, CompileCode::DuplicateId, raw.text);
                return None;
            }
            Some(id)
        });
        let name = e.need_line(person, "name");
        let nachweise = nachweise(catalog, person, Subject::Person, e);
        if let (Some(id), Some(name)) = (id, name) {
            let holder = Holder { name, nachweise };
            people.push(Person { id, holder });
        }
    }
    let firm = FirmFile {
        id: id?,
        name: name?,
        nachweise: records,
        people,
    };
    (e.len() == before).then_some(firm)
}
