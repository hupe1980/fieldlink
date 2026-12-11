//! Spreadsheet rows: headers mapped to fields, and a row turned into a job document.
//!
//! The rows arrive as text. Decoding a file is the caller's work; what a cell means
//! is decided here, so that a row and a document sent over the interface meet the
//! same rules.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::catalog::{Canonical, CaptureKind, Catalog};
use crate::date::Date;
use crate::evidence::Unit;
use crate::explain;
use crate::ids::Id;
use crate::job::{Fault, FaultCode, JobDocument, ValidJob, validate};
use crate::limits::MAX_FAULT_VALUE_CHARS;

/// What a column of a spreadsheet can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(
    missing_docs,
    reason = "each variant is its field, spelled in `as_str`"
)]
pub enum Field {
    Reference,
    Type,
    Street,
    HouseNumber,
    StreetAndNumber,
    Addition,
    Postcode,
    Town,
    Customer,
    Serial,
    Registers,
    NotBefore,
    Due,
    Asset,
    SiteRef,
    Install,
}

impl Field {
    /// Every field.
    pub const ALL: [Self; 16] = [
        Self::Reference,
        Self::Type,
        Self::Street,
        Self::HouseNumber,
        Self::StreetAndNumber,
        Self::Addition,
        Self::Postcode,
        Self::Town,
        Self::Customer,
        Self::Serial,
        Self::Registers,
        Self::NotBefore,
        Self::Due,
        Self::Asset,
        Self::SiteRef,
        Self::Install,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Type => "type",
            Self::Street => "street",
            Self::HouseNumber => "house_number",
            Self::StreetAndNumber => "street_and_number",
            Self::Addition => "addition",
            Self::Postcode => "postcode",
            Self::Town => "town",
            Self::Customer => "customer",
            Self::Serial => "serial",
            Self::Registers => "registers",
            Self::NotBefore => "not_before",
            Self::Due => "due",
            Self::Asset => "asset",
            Self::SiteRef => "site_ref",
            Self::Install => "install",
        }
    }

    /// The field of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.as_str() == text)
    }

    /// The German label, as a person choosing the mapping reads it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Reference => "Auftragsnummer",
            Self::Type => "Auftragstyp",
            Self::Street => "Straße",
            Self::HouseNumber => "Hausnummer",
            Self::StreetAndNumber => "Straße und Hausnummer",
            Self::Addition => "Zusatz",
            Self::Postcode => "PLZ",
            Self::Town => "Ort",
            Self::Customer => "Kunde",
            Self::Serial => "Zählernummer",
            Self::Registers => "Zählwerke",
            Self::NotBefore => "Frühestens ab",
            Self::Due => "Fällig bis",
            Self::SiteRef => "Standortreferenz",
            Self::Install => "Einzubauen",
            Self::Asset => "Mess- oder Marktlokation",
        }
    }

    /// The normalised headers the field is recognised by.
    const fn headers(self) -> &'static [&'static str] {
        match self {
            Self::Reference => &[
                "auftragsnummer",
                "auftragsnr",
                "auftrag",
                "auftragsid",
                "bestellnummer",
                "referenz",
                "reference",
                "pmauftrag",
                "meldung",
            ],
            Self::Type => &["auftragstyp", "auftragsart", "typ", "art", "type"],
            Self::StreetAndNumber => &[
                "adresse",
                "anschrift",
                "strasseundhausnummer",
                "strassehausnummer",
                "strassenr",
            ],
            Self::Street => &["strasse", "str", "street"],
            Self::HouseNumber => &["hausnummer", "hausnr", "hnr", "nr"],
            Self::Addition => &["zusatz", "hausnummernzusatz", "hnrzusatz"],
            Self::Postcode => &["plz", "postleitzahl", "postcode", "zip"],
            Self::Town => &["ort", "stadt", "wohnort", "town", "city"],
            Self::Customer => &["kunde", "kundenname", "name", "anschlussnutzer", "customer"],
            Self::Serial => &[
                "zaehlernummer",
                "zaehlernr",
                "zaehler",
                "geraetenummer",
                "seriennummer",
                "serial",
            ],
            Self::Registers => &["zaehlwerke", "zaehlwerk", "obis", "register"],
            Self::NotBefore => &[
                "fruehestens",
                "fruehestensab",
                "nichtvor",
                "abdatum",
                "startdatum",
                "notbefore",
            ],
            Self::Due => &[
                "faellig",
                "faelligbis",
                "faelligkeit",
                "bis",
                "termin",
                "enddatum",
                "due",
            ],
            Self::SiteRef => &["standortreferenz", "siteref"],
            Self::Install => &["einzubauen", "einbau", "neuerzaehler", "install"],
            Self::Asset => &[
                "messlokation",
                "messodermarktlokation",
                "melo",
                "meloid",
                "marktlokation",
                "malo",
                "maloid",
                "asset",
            ],
        }
    }
}

/// A header as headers are compared: lower case, `ä ö ü ß` written out, and without
/// spaces, dots, hyphens, underscores and slashes.
pub fn normalise_header(header: &str) -> String {
    let mut out = String::new();
    for c in header.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            '.' | '-' | '_' | '/' => {}
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

/// `sha256:<hex>` over the normalised headers in their order: the name a confirmed
/// mapping is remembered under.
pub fn headers_digest(headers: &[String]) -> String {
    let mut c = Canonical::default();
    c.text("fieldlink-headers-1");
    c.count(headers.len());
    for header in headers {
        c.text(&normalise_header(header));
    }
    c.finish().as_str().to_owned()
}

/// Which column holds which field: each field in at most one column.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(transparent)]
pub struct Mapping(BTreeMap<usize, Field>);

/// What a row lacks a column for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Defaults {
    /// The job type of every row that names none.
    pub job_type: Option<Id>,
}

impl Mapping {
    /// The mapping of these columns, counted from 0; a field in two columns is a
    /// `field-mapped-twice` fault whose `field` is the field's wire value.
    pub fn new(columns: BTreeMap<usize, Field>) -> Result<Self, Vec<Fault>> {
        let mut seen = BTreeSet::new();
        let mut twice = BTreeSet::new();
        for field in columns.values() {
            if !seen.insert(*field) {
                twice.insert(*field);
            }
        }
        if twice.is_empty() {
            return Ok(Self(columns));
        }
        Err(twice
            .into_iter()
            .map(|field| {
                let sentence = explain::field_mapped_twice(field.label());
                Fault::new(field.as_str(), FaultCode::FieldMappedTwice, sentence)
            })
            .collect())
    }

    /// The field of each mapped column.
    pub fn columns(&self) -> &BTreeMap<usize, Field> {
        &self.0
    }

    /// The column that holds `field`.
    pub fn column(&self, field: Field) -> Option<usize> {
        let found = self.0.iter().find(|(_, mapped)| **mapped == field);
        found.map(|(column, _)| *column)
    }

    /// The fields that still need a column, in the order of [`Field::ALL`]: the
    /// reference, the address, the customer and the due day; a job type unless
    /// `defaults` names one; and what that job type's captures need of a job, the
    /// registers only if the job type states none itself.
    pub fn missing_required(&self, catalog: &Catalog, defaults: &Defaults) -> Vec<Field> {
        let has = |field| self.column(field).is_some();
        let whole_address = has(Field::StreetAndNumber);
        let typed = has(Field::Type);
        // With a column for the job type the rows decide what they need.
        let job = defaults.job_type.as_ref().filter(|_| !typed);
        let job = job.and_then(|id| catalog.job(id));
        let captures = || {
            let steps = job.map(|job| &job.steps);
            steps.into_iter().flatten().flat_map(|step| &step.captures)
        };
        let has_default_registers = job.is_some_and(|job| !job.registers.is_empty());
        let profile = job.map(crate::JobType::profile);
        let postal =
            !typed && profile.is_none_or(|p| p.location == crate::catalog::LocationMode::Address);
        let required = |field| match field {
            Field::Reference | Field::Due => true,
            Field::Postcode | Field::Town => postal,
            Field::SiteRef => {
                profile.is_some_and(|p| p.location == crate::catalog::LocationMode::SiteRef)
            }
            Field::Customer => !typed && profile.is_none_or(|p| p.customer_required),
            Field::Asset => profile.is_some_and(|p| p.assets_required),
            Field::Street | Field::HouseNumber => postal && !whole_address,
            Field::Type => defaults.job_type.is_none(),
            Field::Serial => {
                captures().any(|c| matches!(c.kind, CaptureKind::Scan { expect: Some(_) }))
            }
            Field::Registers => {
                !has_default_registers
                    && captures().any(|c| matches!(c.kind, CaptureKind::Reading { .. }))
            }
            Field::StreetAndNumber | Field::Addition | Field::NotBefore | Field::Install => false,
        };
        let missing = Field::ALL.into_iter().filter(|field| !has(*field));
        missing.filter(|field| required(*field)).collect()
    }

    /// Refuses a mapping that lacks a required column, with one
    /// `unmapped-required-column` fault for each field of
    /// [`missing_required`](Self::missing_required).
    pub fn check(&self, catalog: &Catalog, defaults: &Defaults) -> Result<(), Vec<Fault>> {
        let missing = self.missing_required(catalog, defaults);
        if missing.is_empty() {
            return Ok(());
        }
        Err(missing
            .into_iter()
            .map(|field| {
                let sentence = explain::unmapped_required_column(field.label());
                Fault::new(field.as_str(), FaultCode::UnmappedRequiredColumn, sentence)
            })
            .collect())
    }
}

/// Maps each header that is recognised to its field; of two columns for one field
/// the first is taken.
pub fn propose_mapping(headers: &[String]) -> Mapping {
    let mut columns = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for (column, header) in headers.iter().enumerate() {
        let header = normalise_header(header);
        let field = Field::ALL
            .into_iter()
            .find(|field| field.headers().contains(&header.as_str()));
        if let Some(field) = field
            && taken.insert(field)
        {
            columns.insert(column, field);
        }
    }
    Mapping(columns)
}

/// One row of a spreadsheet below the header.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The row's number as the spreadsheet shows it; the header is row 1.
    pub number: u32,
    /// The cells as text, by column.
    pub cells: Vec<String>,
    /// The columns whose cell the file stored as a number. A spreadsheet drops the
    /// leading zeros of such a postcode, and only there are they put back.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub numeric: BTreeSet<usize>,
}

/// A fault of a row, with the column it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowFault {
    /// A JSON pointer into the job document the row becomes.
    pub field: String,
    /// The column the field was read from, counted from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    /// The column's header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// The cell's value, shortened to 60 characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The stable code.
    pub code: FaultCode,
    /// The German sentence.
    pub sentence: String,
}

impl RowFault {
    /// The fault as one line: `Zeile 12, Spalte „PLZ“: Die Postleitzahl hat fünf
    /// Ziffern. (4814)`.
    pub fn line(&self, row: u32) -> String {
        explain::row_fault(
            row,
            self.header.as_deref(),
            &self.sentence,
            self.value.as_deref(),
        )
    }
}

/// The field a pointer into a job document was read from, as the mapping has it.
fn source(field: &str, mapping: &Mapping) -> Option<Field> {
    let or_whole = |part: Field| {
        let mapped = mapping.column(part).is_some();
        if mapped { part } else { Field::StreetAndNumber }
    };
    let mut parts = field.split('/').skip(1);
    Some(match (parts.next()?, parts.next()) {
        ("type", _) => Field::Type,
        ("reference", _) => Field::Reference,
        ("assets", _) => Field::Asset,
        ("site_ref", _) => Field::SiteRef,
        ("install", _) => Field::Install,
        ("not_before", _) => Field::NotBefore,
        ("due", _) => Field::Due,
        ("site", Some("street")) => or_whole(Field::Street),
        ("site", Some("house_number")) => or_whole(Field::HouseNumber),
        ("site", Some("addition")) => Field::Addition,
        ("site", Some("postcode")) => Field::Postcode,
        ("site", Some("town")) => Field::Town,
        ("customer", _) => Field::Customer,
        ("device", _) => Field::Serial,
        ("registers", _) => Field::Registers,
        _ => return None,
    })
}

fn cell(row: &Row, column: usize) -> Option<&str> {
    let text = row.cells.get(column)?.trim();
    (!text.is_empty()).then_some(text)
}

/// Says which column of `row` a fault of its document comes from.
pub fn place(fault: Fault, row: &Row, headers: &[String], mapping: &Mapping) -> RowFault {
    let column = source(&fault.field, mapping).and_then(|field| mapping.column(field));
    let value = column.and_then(|column| cell(row, column)).map(|text| {
        if text.chars().nth(MAX_FAULT_VALUE_CHARS).is_none() {
            return text.to_owned();
        }
        let mut short: String = text.chars().take(MAX_FAULT_VALUE_CHARS - 1).collect();
        short.push('…');
        short
    });
    RowFault {
        field: fault.field,
        column,
        header: column.and_then(|column| headers.get(column).cloned()),
        value,
        code: fault.code,
        sentence: fault.sentence,
    }
}

/// `1,23E+13`: what a spreadsheet makes of a long number it was not told is text.
fn is_scientific(text: &str) -> bool {
    let Some((mantissa, exponent)) = text.split_once(['e', 'E']) else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let (whole, fraction) = match mantissa.split_once(['.', ',']) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let signed = exponent.strip_prefix(['+', '-']);
    digits(whole) && fraction.is_none_or(digits) && signed.is_some_and(digits)
}

/// `31.01.2027` or `31.1.27` as `2027-01-31`; anything else, and a day the calendar
/// lacks, stays as written for the document's own check.
fn date(text: &str) -> String {
    let german = || {
        let mut parts = text.split('.');
        let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
        let number = |part: &str, lengths: &[usize]| {
            let digits = lengths.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse::<u16>().ok()).flatten()
        };
        let (day, month) = (number(day, &[1, 2])?, number(month, &[1, 2])?);
        let short = year.len() == 2;
        let year = number(year, &[2, 4])?;
        let year = if short { year + 2000 } else { year };
        let day = Date::from_ymd(year, u8::try_from(month).ok()?, u8::try_from(day).ok()?)?;
        parts.next().is_none().then(|| day.iso())
    };
    german().unwrap_or_else(|| text.to_owned())
}

/// A street and what follows it, split at the last space before a digit: `Straße des
/// 17. Juni 135` is that street and `135`, `Hauptstraße 12 a` has the number `12 a`.
fn split_address(text: &str) -> (&str, Option<&str>) {
    let mut at = None;
    let mut previous = None;
    for (index, c) in text.char_indices() {
        if c.is_ascii_digit() && previous.is_some_and(char::is_whitespace) {
            at = Some(index);
        }
        previous = Some(c);
    }
    match at {
        Some(at) if !text[..at].trim().is_empty() => (text[..at].trim_end(), Some(&text[at..])),
        _ => (text, None),
    }
}

/// The registers of one cell: codes separated by `;`, `,` or spaces, each optionally
/// followed by its unit; without one a register counts kilowatt hours. `None` if a
/// unit stands where no register can take it.
fn registers(text: &str) -> Option<Vec<Value>> {
    let unit = |token: &str| match token.to_lowercase().as_str() {
        "kwh" => Some(Unit::KWh),
        "m3" | "m³" => Some(Unit::M3),
        _ => None,
    };
    let mut out: Vec<(&str, Option<Unit>)> = Vec::new();
    let tokens = text.split(|c: char| c == ';' || c == ',' || c.is_whitespace());
    for token in tokens.filter(|token| !token.is_empty()) {
        match (unit(token), out.last_mut()) {
            (None, _) => out.push((token, None)),
            (Some(unit), Some((_, stated @ None))) => *stated = Some(unit),
            (Some(_), _) => return None,
        }
    }
    let register = |(code, unit): (&str, Option<Unit>)| {
        let mut map = Map::new();
        map.insert("code".to_owned(), Value::String(code.to_owned()));
        let unit = unit.unwrap_or(Unit::KWh).as_str();
        map.insert("unit".to_owned(), Value::String(unit.to_owned()));
        Value::Object(map)
    };
    Some(out.into_iter().map(register).collect())
}

/// The document a row says, and what could not be taken from a cell.
fn convert(
    row: &Row,
    headers: &[String],
    mapping: &Mapping,
    defaults: &Defaults,
) -> (Map<String, Value>, Vec<RowFault>) {
    let mut faults = Vec::new();
    let read = |field: Field| mapping.column(field).and_then(|column| cell(row, column));
    let text = |text: &str| Value::String(text.to_owned());
    let mut fault = |pointer: &str, code: FaultCode, sentence: String| {
        faults.push(place(
            Fault::new(pointer, code, sentence),
            row,
            headers,
            mapping,
        ));
    };
    // A long number that became `1,23E+13` has lost its digits; nothing can be read from it.
    let mut exact = |field: Field, pointer: &str| {
        let value = read(field)?;
        if is_scientific(value) {
            let sentence = explain::scientific_notation(pointer);
            fault(pointer, FaultCode::ScientificNotation, sentence);
            return None;
        }
        Some(value)
    };

    let mut root = Map::new();
    let job_type = read(Field::Type).or(defaults.job_type.as_ref().map(Id::as_str));
    if let Some(job_type) = job_type {
        root.insert("type".to_owned(), text(job_type));
    }
    if let Some(reference) = exact(Field::Reference, "/reference") {
        root.insert("reference".to_owned(), text(reference));
    }
    if let Some(asset) = exact(Field::Asset, "/assets/0") {
        root.insert("assets".to_owned(), Value::Array(vec![text(asset)]));
    }
    if let Some(site_ref) = exact(Field::SiteRef, "/site_ref") {
        root.insert("site_ref".to_owned(), text(site_ref));
    }
    let serial = exact(Field::Serial, "/device/serial");
    if let Some(install) = read(Field::Install) {
        root.insert("install".to_owned(), text(install));
    }
    if let Some(not_before) = read(Field::NotBefore) {
        root.insert("not_before".to_owned(), Value::String(date(not_before)));
    }
    if let Some(due) = read(Field::Due) {
        root.insert("due".to_owned(), Value::String(date(due)));
    }

    let (whole_street, whole_number) = read(Field::StreetAndNumber)
        .map(split_address)
        .map_or((None, None), |(street, number)| (Some(street), number));
    let mut site = Map::new();
    if let Some(street) = read(Field::Street).or(whole_street) {
        site.insert("street".to_owned(), text(street));
    }
    if let Some(number) = read(Field::HouseNumber).or(whole_number) {
        site.insert("house_number".to_owned(), text(number));
    }
    if let Some(addition) = read(Field::Addition) {
        site.insert("addition".to_owned(), text(addition));
    }
    if let Some(postcode) = read(Field::Postcode) {
        let numeric = mapping
            .column(Field::Postcode)
            .is_some_and(|column| row.numeric.contains(&column));
        let digits = postcode.len() < 5 && postcode.bytes().all(|b| b.is_ascii_digit());
        let postcode = if numeric && digits {
            format!("{postcode:0>5}")
        } else {
            postcode.to_owned()
        };
        site.insert("postcode".to_owned(), Value::String(postcode));
    }
    if let Some(town) = read(Field::Town) {
        site.insert("town".to_owned(), text(town));
    }
    if !site.is_empty() {
        root.insert("site".to_owned(), Value::Object(site));
    }

    let mut customer = Map::new();
    if let Some(name) = read(Field::Customer) {
        customer.insert("name".to_owned(), text(name));
    }
    if !customer.is_empty() {
        root.insert("customer".to_owned(), Value::Object(customer));
    }
    if let Some(serial) = serial {
        let mut device = Map::new();
        device.insert("serial".to_owned(), text(serial));
        root.insert("device".to_owned(), Value::Object(device));
    }
    if let Some(cell) = read(Field::Registers) {
        if let Some(registers) = registers(cell) {
            root.insert("registers".to_owned(), Value::Array(registers));
        } else {
            let sentence = explain::invalid_register_unit();
            fault("/registers", FaultCode::InvalidRegister, sentence);
        }
    }
    (root, faults)
}

/// Turns a row into a job document: surrounding spaces removed, German dates written
/// as `YYYY-MM-DD`, the leading zeros of a numeric postcode put back, a combined
/// address split, the registers of one cell read.
///
/// An explicit street or house number column wins over the combined one. A cell that
/// is not a date stays as written, so [`validate`] names it; a reference, serial or
/// asset in scientific notation is a fault here.
pub fn to_document(
    row: &Row,
    headers: &[String],
    mapping: &Mapping,
    defaults: &Defaults,
) -> Result<JobDocument, Vec<RowFault>> {
    let (root, faults) = convert(row, headers, mapping, defaults);
    if faults.is_empty() {
        Ok(JobDocument::from_value(Value::Object(root)))
    } else {
        Err(faults)
    }
}

/// Reads and validates a row in one step: the job, or every fault of the row with its
/// column, those of its cells first.
pub fn check_row(
    catalog: &Catalog,
    row: &Row,
    headers: &[String],
    mapping: &Mapping,
    defaults: &Defaults,
    today: Date,
) -> Result<ValidJob, Vec<RowFault>> {
    let (mut root, mut faults) = convert(row, headers, mapping, defaults);
    let profile = root
        .get("type")
        .and_then(Value::as_str)
        .and_then(|id| Id::parse(id).ok())
        .and_then(|id| catalog.job(&id))
        .map(crate::JobType::profile);
    // Empty required groups give a separate, mappable fault for each missing cell.
    if let Some(profile) = profile {
        if profile.location == crate::catalog::LocationMode::Address {
            root.entry("site")
                .or_insert_with(|| Value::Object(Map::new()));
        }
        if profile.customer_required {
            root.entry("customer")
                .or_insert_with(|| Value::Object(Map::new()));
        }
    }
    match validate(
        catalog,
        &JobDocument::from_value(Value::Object(root)),
        today,
    ) {
        Ok(job) if faults.is_empty() => Ok(job),
        Ok(_) => Err(faults),
        Err(found) => {
            // A cell that could not be read is not also reported as missing.
            let unread: BTreeSet<String> = faults.iter().map(|f| f.field.clone()).collect();
            let from_cell = |fault: &Fault| {
                let covers = |field: &String| {
                    let (inner, outer) = (fault.field.as_str(), field.as_str());
                    inner == outer || outer.starts_with(&format!("{inner}/"))
                };
                unread.iter().any(covers)
            };
            let found = found.into_iter().filter(|fault| !from_cell(fault));
            faults.extend(found.map(|fault| place(fault, row, headers, mapping)));
            Err(faults)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_compared_without_case_marks_and_umlauts() {
        for (header, normalised) in [
            ("Fällig bis", "faelligbis"),
            ("Straße/Hausnummer", "strassehausnummer"),
            ("Zähler-Nr.", "zaehlernr"),
            (" PLZ ", "plz"),
            ("AUFTRAGS_NUMMER", "auftragsnummer"),
            ("Geräte\u{a0}Nummer", "geraetenummer"),
            ("ÄÖÜ", "aeoeue"),
        ] {
            assert_eq!(normalise_header(header), normalised);
        }
    }

    #[test]
    fn no_header_is_recognised_as_two_fields() {
        let mut seen = BTreeSet::new();
        for field in Field::ALL {
            assert_eq!(Field::parse(field.as_str()), Some(field));
            for header in field.headers() {
                assert_eq!(normalise_header(header), *header);
                assert!(seen.insert(*header), "{header}");
            }
        }
        assert_eq!(
            serde_json::to_string(&Field::StreetAndNumber).unwrap(),
            "\"street_and_number\""
        );
        assert_eq!(
            serde_json::from_str::<Field>("\"not_before\"").unwrap(),
            Field::NotBefore
        );
    }

    #[test]
    fn scientific_notation_is_told_from_a_serial() {
        for yes in ["1,23E+13", "1.23E+13", "1E+13", "4e-05", "123456E+7"] {
            assert!(is_scientific(yes), "{yes}");
        }
        for no in [
            "1ESY1160123456",
            "PM-4711",
            "1E13",
            "E+13",
            "1,2,3E+4",
            "1,23E+",
            "",
            "12E+3a",
        ] {
            assert!(!is_scientific(no), "{no}");
        }
    }

    #[test]
    fn german_dates_become_iso_and_everything_else_stays() {
        for (written, read) in [
            ("31.01.2027", "2027-01-31"),
            ("31.1.27", "2027-01-31"),
            ("1.2.2027", "2027-02-01"),
            ("2027-01-31", "2027-01-31"),
            ("31.02.2027", "31.02.2027"),
            ("31.01.", "31.01."),
            ("31.01.2027.", "31.01.2027."),
            ("31.01.027", "31.01.027"),
            ("bald", "bald"),
            ("2027-01-31T16:00:00+01:00", "2027-01-31T16:00:00+01:00"),
        ] {
            assert_eq!(date(written), read);
        }
    }

    #[test]
    fn an_address_is_split_at_the_last_space_before_a_digit() {
        for (address, street, number) in [
            ("Hauptstraße 12", "Hauptstraße", Some("12")),
            ("Hauptstraße 12 a", "Hauptstraße", Some("12 a")),
            ("Hauptstraße 12-14", "Hauptstraße", Some("12-14")),
            ("Hauptstraße 12/1", "Hauptstraße", Some("12/1")),
            (
                "Straße des 17. Juni 135",
                "Straße des 17. Juni",
                Some("135"),
            ),
            ("Am Markt  7", "Am Markt", Some("7")),
            ("Hauptstraße", "Hauptstraße", None),
            ("Hauptstraße12", "Hauptstraße12", None),
            ("12", "12", None),
        ] {
            assert_eq!(split_address(address), (street, number), "{address}");
        }
    }

    #[test]
    fn registers_of_one_cell_take_kilowatt_hours_unless_they_say_otherwise() {
        let read = |cell: &str| registers(cell).map(|list| Value::Array(list).to_string());
        let both = r#"[{"code":"1.8.1","unit":"kWh"},{"code":"1.8.2","unit":"kWh"}]"#;
        for cell in [
            "1.8.1;1.8.2",
            "1.8.1, 1.8.2",
            "1.8.1 1.8.2",
            "1.8.1 kWh; 1.8.2 KWH",
        ] {
            assert_eq!(read(cell).as_deref(), Some(both), "{cell}");
        }
        assert_eq!(
            read("7-0:3.0.0 m³").as_deref(),
            Some(r#"[{"code":"7-0:3.0.0","unit":"m3"}]"#)
        );
        assert_eq!(
            read("Tarif").as_deref(),
            Some(r#"[{"code":"Tarif","unit":"kWh"}]"#)
        );
        assert_eq!(read("kWh 1.8.1"), None);
        assert_eq!(read("1.8.1 kWh m3"), None);
    }
}
