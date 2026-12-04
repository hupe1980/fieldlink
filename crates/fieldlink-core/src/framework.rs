//! Frameworks: which firm does which job types in which postcodes, at what price.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use toml::de::DeValue;

use crate::catalog::{
    Canonical, Catalog, CompileCode, CompileError, Entry, Errors, SourceFile, Table, Version,
};
use crate::explain;
use crate::ids::Id;
use crate::job::is_postcode;
use crate::limits::MAX_ANSWER_WORKING_DAYS;
use crate::party::{self, Role};

/// A unit price: an exact, non-negative amount in euros with two fraction digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Price(Decimal);

impl Price {
    /// Parses digits with at most two after a dot: `38.50`, `12`. No sign, exponent
    /// or separator; a price is never a float.
    pub fn parse(text: &str) -> Option<Self> {
        let (euros, cents) = match text.split_once('.') {
            Some((euros, cents)) => (euros, Some(cents)),
            None => (text, None),
        };
        let digits = |part: &str, max: usize| {
            (1..=max).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
        };
        if !digits(euros, 9) || !cents.is_none_or(|cents| digits(cents, 2)) {
            return None;
        }
        let mut amount = Decimal::from_str(text).ok()?;
        amount.rescale(2);
        Some(Self(amount))
    }

    /// The amount in euros.
    pub fn amount(self) -> Decimal {
        self.0
    }

    /// `1.234,56 €`, as German text writes money.
    pub fn german(self) -> String {
        let plain = self.0.to_string();
        let (euros, cents) = plain.split_once('.').unwrap_or((&plain, "00"));
        let mut out = String::new();
        for (index, digit) in euros.chars().enumerate() {
            if index > 0 && (euros.len() - index) % 3 == 0 {
                out.push('.');
            }
            out.push(digit);
        }
        format!("{out},{cents} €")
    }
}

/// `38.50`.
impl fmt::Display for Price {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Serialize for Price {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Price {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a price"))
    }
}

/// What a framework version says about money and acceptance: stored per version, so a
/// job is priced as its package said even after the file changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkTerms {
    /// The framework's version.
    pub version: String,
    /// The firm.
    pub firm: Id,
    /// The unit price of each price item, by job type.
    pub prices: BTreeMap<Id, BTreeMap<Id, Price>>,
    /// Whose failed visits are paid.
    pub paid_failed_visits: Vec<crate::visit::Party>,
    /// Working days from submission until silence accepts.
    pub acceptance_working_days: u8,
    /// Working days the firm reads a statement after its week.
    pub review_working_days: u8,
    /// Calendar days from sealing to the due day.
    pub payment_days: u8,
    /// The share of submitted jobs a person is asked to look at, in percent.
    pub sample_percent: u8,
}

impl FrameworkTerms {
    /// The unit price of `item` of `job_type`, if these terms name one.
    pub fn price(&self, job_type: &Id, item: &Id) -> Option<Price> {
        self.prices.get(job_type)?.get(item).copied()
    }
}

/// One postcode, or every postcode from the first to the last inclusive.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct PostcodeRange {
    /// The first postcode.
    pub from: String,
    /// The last postcode.
    pub to: String,
}

impl PostcodeRange {
    /// Parses `48151` or `48143-48149`; the first must not come after the last.
    pub fn parse(text: &str) -> Option<Self> {
        let (from, to) = text.split_once('-').unwrap_or((text, text));
        (is_postcode(from) && is_postcode(to) && from <= to).then(|| Self {
            from: from.to_owned(),
            to: to.to_owned(),
        })
    }

    /// Whether the postcode lies in the range.
    pub fn covers(&self, postcode: &str) -> bool {
        // Five digits each: the order of the text is the order of the numbers.
        is_postcode(postcode) && self.from.as_str() <= postcode && postcode <= self.to.as_str()
    }
}

/// `48151` or `48143-48149`.
impl fmt::Display for PostcodeRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.from == self.to {
            f.write_str(&self.from)
        } else {
            write!(f, "{}-{}", self.from, self.to)
        }
    }
}

/// A set of postcodes one firm works in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lot {
    /// The lot's id, unique in its framework.
    pub id: Id,
    /// The postcodes.
    pub postcodes: Vec<PostcodeRange>,
}

impl Lot {
    /// Whether the postcode lies in the lot.
    pub fn covers(&self, postcode: &str) -> bool {
        self.postcodes.iter().any(|range| range.covers(postcode))
    }
}

/// What one firm has agreed to do. Only [`compile`] and the data directory's compiler
/// build one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Framework {
    /// The firm, the stem of the framework's file.
    pub firm: Id,
    /// Where offers are sent.
    pub email: String,
    /// The job types the firm does.
    pub jobs: Vec<Id>,
    /// Where the firm works.
    pub lots: Vec<Lot>,
    /// The unit price of each price item, by job type.
    pub prices: BTreeMap<Id, BTreeMap<Id, Price>>,
    /// How many working days the firm has to answer an offer.
    pub answer_within_working_days: u8,
    /// Working days from submission until silence accepts, 1–15.
    pub acceptance_working_days: u8,
    /// The share of submitted jobs a person is asked to look at, in percent, 0–20.
    pub sample_percent: u8,
    /// Whose failed visits are paid.
    pub paid_failed_visits: Vec<crate::visit::Party>,
    /// Working days the firm reads a statement after its week, 1–10.
    pub review_working_days: u8,
    /// Calendar days from sealing to the due day, 1–30.
    pub payment_days: u8,
    /// The version derived from the content.
    pub version: Version,
}

impl Framework {
    /// „Zahlung 14 Tage nach der Wochenabrechnung", as an offer states it.
    pub fn payment_term_sentence(&self) -> String {
        explain::payment_term(self.payment_days)
    }

    /// What is stored per framework version.
    pub fn terms(&self) -> FrameworkTerms {
        FrameworkTerms {
            version: self.version.as_str().to_owned(),
            firm: self.firm.clone(),
            prices: self.prices.clone(),
            paid_failed_visits: self.paid_failed_visits.clone(),
            acceptance_working_days: self.acceptance_working_days,
            review_working_days: self.review_working_days,
            payment_days: self.payment_days,
            sample_percent: self.sample_percent,
        }
    }
}

/// Who does a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Assignment {
    /// A framework covers the job's postcode and job type.
    Covered {
        /// The firm.
        firm: Id,
        /// The lot the postcode lies in.
        lot: Id,
    },
    /// No framework does.
    Uncovered,
}

/// Finds the firm whose framework covers `postcode` for `job_type`.
pub fn assign(frameworks: &[Framework], job_type: &Id, postcode: &str) -> Assignment {
    frameworks
        .iter()
        .filter(|framework| framework.jobs.contains(job_type))
        .find_map(|framework| {
            let lot = framework.lots.iter().find(|lot| lot.covers(postcode))?;
            Some(Assignment::Covered {
                firm: framework.firm.clone(),
                lot: lot.id.clone(),
            })
        })
        .unwrap_or(Assignment::Uncovered)
}

/// Whether `text` can be the address of a mailbox: one `@`, a dotted domain, and
/// nothing a mail header could be split or extended with.
pub(crate) fn is_email(text: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && !part
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "<>(),;:\"\\@".contains(c))
    };
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let dotted = domain.contains('.') && domain.split('.').all(|label| !label.is_empty());
    text.len() <= 254 && plain(local) && plain(domain) && dotted
}

/// Compiles the frameworks of a data directory, the files `frameworks/<firm>.toml`.
///
/// Every error found is returned, sorted by file, line and column. Every job type a
/// framework lists exists in the catalogue and has a price for each of its price
/// items, and no postcode lies in two lots.
pub fn compile(
    catalog: &Catalog,
    files: &[SourceFile],
) -> Result<Vec<Framework>, Vec<CompileError>> {
    let mut errors = Errors::default();
    let ordered = party::ordered(files, &mut errors);
    let mut named = Vec::new();
    for (file, role) in &ordered {
        match role {
            Role::Framework(stem) => named.push((*file, *stem)),
            Role::Ignored => {}
            _ => party::unexpected(file, &mut errors),
        }
    }
    let frameworks = build_all(catalog, &named, &mut errors);
    if errors.len() > 0 {
        let files: Vec<&SourceFile> = files.iter().collect();
        return Err(errors.finish(&files));
    }
    Ok(frameworks)
}

/// A range as written, with its place and its owner.
struct Claim {
    range: PostcodeRange,
    file: String,
    at: usize,
    lot: Id,
    firm: String,
}

/// Builds every framework and checks the lots against each other.
pub(crate) fn build_all(
    catalog: &Catalog,
    files: &[(&SourceFile, &str)],
    e: &mut Errors,
) -> Vec<Framework> {
    let mut frameworks = Vec::new();
    let mut claims = Vec::new();
    for (file, stem) in files {
        if let Some(tree) = e.parse(file)
            && let Some(framework) = build(
                catalog,
                stem,
                Table::root(&file.path, &tree),
                &mut claims,
                e,
            )
        {
            frameworks.push(framework);
        }
    }
    // Sorted by their first postcode, a range overlaps an earlier one exactly when
    // it begins before the furthest end seen so far.
    claims.sort_by(|a, b| (&a.range, &a.file, a.at).cmp(&(&b.range, &b.file, b.at)));
    let mut furthest: Option<&Claim> = None;
    for claim in &claims {
        match furthest {
            Some(owner) if claim.range.from <= owner.range.to => {
                let sentence = explain::overlapping_lots(
                    &claim.range.to_string(),
                    owner.lot.as_str(),
                    &owner.firm,
                );
                e.push_sentence(
                    &claim.file,
                    claim.at,
                    CompileCode::OverlappingLots,
                    sentence,
                );
                if claim.range.to > owner.range.to {
                    furthest = Some(claim);
                }
            }
            _ => furthest = Some(claim),
        }
    }
    frameworks
}

/// A price written as text or as a number; a number's digits are read as written.
fn price(e: &mut Errors, entry: Entry<'_>) -> Option<Price> {
    let text: &str = match entry.value() {
        DeValue::String(text) => text,
        DeValue::Integer(integer) if integer.radix() == 10 => integer.as_str(),
        DeValue::Float(float) => float.as_str(),
        _ => "",
    };
    let price = Price::parse(text);
    if price.is_none() {
        let shown = if text.is_empty() { entry.key } else { text };
        e.push(entry.file, entry.at(), CompileCode::InvalidPrice, shown);
    }
    price
}

fn lots(t: Table<'_>, firm: &str, claims: &mut Vec<Claim>, e: &mut Errors) -> Vec<Lot> {
    let entry = t.get("lot");
    let tables = match entry {
        Some(entry) => e.tables(entry).unwrap_or_default(),
        None => Vec::new(),
    };
    if tables.is_empty() {
        e.push(
            t.file,
            entry.map_or(t.at, Entry::at),
            CompileCode::Empty,
            "lot",
        );
    }
    let mut lots: Vec<Lot> = Vec::new();
    for lot in tables {
        e.known(lot, &["id", "postcodes"]);
        let id = e.need_text(lot, "id").and_then(|raw| {
            let id = e.id(raw)?;
            if lots.iter().any(|lot| lot.id == id) {
                e.push(raw.file, raw.at, CompileCode::DuplicateId, id.as_str());
                return None;
            }
            Some(id)
        });
        let mut postcodes = Vec::new();
        if let Some(entry) = e.need(lot, "postcodes") {
            let raw = e.texts(entry).unwrap_or_default();
            if raw.is_empty() {
                e.push(lot.file, entry.at(), CompileCode::Empty, "postcodes");
            }
            for item in raw {
                match PostcodeRange::parse(item.text) {
                    Some(range) => postcodes.push((range, item.at)),
                    None => e.push(
                        item.file,
                        item.at,
                        CompileCode::InvalidPostcodeRange,
                        item.text,
                    ),
                }
            }
        }
        if let Some(id) = id {
            for (range, at) in &postcodes {
                claims.push(Claim {
                    range: range.clone(),
                    file: lot.file.to_owned(),
                    at: *at,
                    lot: id.clone(),
                    firm: firm.to_owned(),
                });
            }
            lots.push(Lot {
                id,
                postcodes: postcodes.into_iter().map(|(range, _)| range).collect(),
            });
        }
    }
    lots
}

/// The job types a framework lists, each one of the catalogue and named once.
fn jobs(catalog: &Catalog, t: Table<'_>, e: &mut Errors) -> Vec<Id> {
    let mut jobs = Vec::new();
    let Some(entry) = e.need(t, "jobs") else {
        return jobs;
    };
    let raw = e.texts(entry).unwrap_or_default();
    if raw.is_empty() {
        e.push(t.file, entry.at(), CompileCode::Empty, "jobs");
    }
    for item in raw {
        let Some(id) = e.id(item) else { continue };
        if catalog.job(&id).is_none() {
            e.push(item.file, item.at, CompileCode::UnknownJob, id.as_str());
        } else if jobs.contains(&id) {
            e.push(item.file, item.at, CompileCode::DuplicateId, id.as_str());
        } else {
            jobs.push(id);
        }
    }
    jobs
}

/// The prices by job type: only of listed job types, only their price items, and
/// every one of those.
fn prices(
    catalog: &Catalog,
    listed: &[Id],
    t: Table<'_>,
    e: &mut Errors,
) -> BTreeMap<Id, BTreeMap<Id, Price>> {
    let mut prices = BTreeMap::new();
    // A price that is written but wrong is that error, not also a missing one.
    let mut written = BTreeSet::new();
    let entry = e.need(t, "prices");
    let table = entry.and_then(|entry| e.table(entry));
    for by_job in table.into_iter().flat_map(Table::entries) {
        let Some(job) = e.id(by_job.name()) else {
            continue;
        };
        let items = e.table(by_job);
        let job_type = catalog.job(&job).filter(|_| listed.contains(&job));
        let Some(job_type) = job_type else {
            let at = by_job.key_at;
            e.push(by_job.file, at, CompileCode::UnlistedJob, job.as_str());
            continue;
        };
        let mut of_job = BTreeMap::new();
        for item in items.into_iter().flat_map(Table::entries) {
            let Some(id) = e.id(item.name()) else {
                continue;
            };
            if job_type.prices.contains(&id) {
                written.insert((job.clone(), id.clone()));
                of_job.extend(price(e, item).map(|price| (id, price)));
            } else {
                let at = item.key_at;
                e.push(item.file, at, CompileCode::UnknownPriceItem, id.as_str());
            }
        }
        prices.insert(job, of_job);
    }
    // Reported once the table could be read: its absence is an error of its own.
    if let Some(table) = table {
        for job in listed {
            let at = table.get(job.as_str()).map_or(table.at, Entry::at);
            let items = catalog.job(job).map(|job_type| job_type.prices.as_slice());
            for item in items.unwrap_or_default() {
                if !written.contains(&(job.clone(), item.clone())) {
                    let sentence = explain::missing_price(job.as_str(), item.as_str());
                    e.push_sentence(t.file, at, CompileCode::MissingPrice, sentence);
                }
            }
        }
    }
    prices
}

fn build(
    catalog: &Catalog,
    stem: &str,
    t: Table<'_>,
    claims: &mut Vec<Claim>,
    e: &mut Errors,
) -> Option<Framework> {
    let before = e.len();
    e.known(
        t,
        &[
            "email",
            "jobs",
            "answer_within_working_days",
            "acceptance_working_days",
            "sample_percent",
            "paid_failed_visits",
            "statement",
            "review_working_days",
            "payment_days",
            "lot",
            "prices",
        ],
    );
    let firm = Id::parse(stem)
        .map_err(|_| e.push(t.file, 0, CompileCode::InvalidId, stem))
        .ok();
    let email = e.need_text(t, "email").and_then(|raw| {
        if is_email(raw.text) {
            return Some(raw.text.to_owned());
        }
        e.push(raw.file, raw.at, CompileCode::InvalidEmail, raw.text);
        None
    });
    let jobs = jobs(catalog, t, e);
    let key = "answer_within_working_days";
    let days = e.need(t, key).and_then(|entry| {
        let days = u8::try_from(e.whole(entry)?).ok();
        let days = days.filter(|days| (1..=MAX_ANSWER_WORKING_DAYS).contains(days));
        if days.is_none() {
            e.push(entry.file, entry.at(), CompileCode::OutOfRange, key);
        }
        days
    });
    let acceptance = e.need(t, "acceptance_working_days").and_then(|entry| {
        let days = e.whole(entry)?;
        let days = u8::try_from(days)
            .ok()
            .filter(|days| (1..=15).contains(days));
        if days.is_none() {
            let sentence = explain::acceptance_window_out_of_range();
            e.push_sentence(entry.file, entry.at(), CompileCode::OutOfRange, sentence);
        }
        days
    });
    let sample = match t.get("sample_percent") {
        None => Some(0),
        Some(entry) => in_range(e, entry, "sample_percent", 0, 20),
    };
    let review = e
        .need(t, "review_working_days")
        .and_then(|entry| in_range(e, entry, "review_working_days", 1, 10));
    let payment_days = e
        .need(t, "payment_days")
        .and_then(|entry| in_range(e, entry, "payment_days", 1, 30));
    let statement = e.need_text(t, "statement").and_then(|raw| {
        if raw.text == "weekly" {
            return Some(());
        }
        let sentence = explain::statement_rhythm();
        e.push_sentence(raw.file, raw.at, CompileCode::InvalidValue, sentence);
        None
    });
    let paid = paid_failed_visits(t, e);
    let lots = lots(t, stem, claims, e);
    let prices = prices(catalog, &jobs, t, e);
    let mut framework = Framework {
        firm: firm?,
        email: email?,
        jobs,
        lots,
        prices,
        answer_within_working_days: days?,
        acceptance_working_days: acceptance?,
        sample_percent: sample?,
        paid_failed_visits: paid?,
        review_working_days: review?,
        payment_days: payment_days?,
        version: Version(String::new()),
    };
    let () = statement?;
    framework.version = version(&framework);
    (e.len() == before).then_some(framework)
}

/// A whole number under `key` within `min..=max`.
fn in_range(e: &mut Errors, entry: Entry<'_>, key: &str, min: u8, max: u8) -> Option<u8> {
    let value = e.whole(entry)?;
    let value = u8::try_from(value).ok().filter(|v| (min..=max).contains(v));
    if value.is_none() {
        let sentence = explain::invalid_value(key, u64::from(min), u64::from(max));
        e.push_sentence(entry.file, entry.at(), CompileCode::OutOfRange, sentence);
    }
    value
}

/// `paid_failed_visits`: parties, each once; the list may be empty.
fn paid_failed_visits(t: Table<'_>, e: &mut Errors) -> Option<Vec<crate::visit::Party>> {
    let entry = e.need(t, "paid_failed_visits")?;
    let raw = e.texts(entry)?;
    let mut parties = Vec::new();
    let mut good = true;
    for item in raw {
        match crate::visit::Party::parse(item.text) {
            None => {
                e.push(item.file, item.at, CompileCode::UnknownParty, item.text);
                good = false;
            }
            Some(party) if parties.contains(&party) => {
                e.push(item.file, item.at, CompileCode::DuplicateId, item.text);
                good = false;
            }
            Some(party) => parties.push(party),
        }
    }
    good.then_some(parties)
}

/// `sha256:<hex>` over everything a framework states.
fn version(framework: &Framework) -> Version {
    let mut c = Canonical::default();
    c.text("fieldlink-framework-1");
    c.text(framework.firm.as_str());
    c.text(&framework.email);
    c.ids(&framework.jobs);
    c.count(framework.lots.len());
    for lot in &framework.lots {
        c.text(lot.id.as_str());
        c.count(lot.postcodes.len());
        for range in &lot.postcodes {
            c.text(&range.from);
            c.text(&range.to);
        }
    }
    c.count(framework.prices.len());
    for (job, items) in &framework.prices {
        c.text(job.as_str());
        c.count(items.len());
        for (item, price) in items {
            c.text(item.as_str());
            c.text(&price.to_string());
        }
    }
    c.count(usize::from(framework.answer_within_working_days));
    c.count(usize::from(framework.acceptance_working_days));
    c.count(usize::from(framework.sample_percent));
    c.count(framework.paid_failed_visits.len());
    for party in &framework.paid_failed_visits {
        c.text(party.as_str());
    }
    c.text("weekly");
    c.count(usize::from(framework.review_working_days));
    c.count(usize::from(framework.payment_days));
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_an_exact_amount_with_two_fraction_digits() {
        let german = |text: &str| Price::parse(text).map(Price::german);
        assert_eq!(german("38.50").as_deref(), Some("38,50 €"));
        assert_eq!(german("12").as_deref(), Some("12,00 €"));
        assert_eq!(german("0.5").as_deref(), Some("0,50 €"));
        assert_eq!(german("1234.56").as_deref(), Some("1.234,56 €"));
        assert_eq!(german("123456789").as_deref(), Some("123.456.789,00 €"));
        assert_eq!(Price::parse("38.5").unwrap().to_string(), "38.50");
        assert_eq!(Price::parse("38.5"), Price::parse("38.50"));
        assert_eq!(
            serde_json::to_string(&Price::parse("12").unwrap()).unwrap(),
            "\"12.00\""
        );
        for bad in [
            "",
            ".",
            "38,50",
            "-1",
            "+1",
            "1e3",
            "38.505",
            "38.",
            ".5",
            "1 000",
            "abc",
            "1234567890",
            "３８",
        ] {
            assert!(Price::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_range_is_one_postcode_or_from_to_inclusive() {
        let range = PostcodeRange::parse("48143-48149").unwrap();
        assert!(range.covers("48143") && range.covers("48149") && range.covers("48145"));
        assert!(!range.covers("48142") && !range.covers("48150") && !range.covers("4814"));
        assert_eq!(range.to_string(), "48143-48149");
        let one = PostcodeRange::parse("01067").unwrap();
        assert!(one.covers("01067") && !one.covers("1067"));
        assert_eq!(one.to_string(), "01067");
        for bad in [
            "",
            "4814",
            "48143-",
            "48149-48143",
            "48143-48149-48151",
            "abcde",
            "48143 ",
        ] {
            assert!(PostcodeRange::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn an_address_that_could_split_a_header_is_no_email() {
        for ok in ["auftrag@elektro-meier.example", "a.b+c@x.y.de"] {
            assert!(is_email(ok), "{ok}");
        }
        for bad in [
            "",
            "meier",
            "@x.de",
            "a@",
            "a@x",
            "a@x..de",
            "a@.de",
            "a b@x.de",
            "a@x.de\nBcc: b@y.de",
            "a@x.de,b@y.de",
            "Meier <a@x.de>",
            "a@b@x.de",
        ] {
            assert!(!is_email(bad), "{bad}");
        }
    }
}
