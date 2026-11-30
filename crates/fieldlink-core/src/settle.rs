//! Statements: owed items priced in whole cents, one line each, rounded once per line;
//! the total is the sum of the lines. Also what a firm expects of each job's money.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::accept::How;
use crate::canonical;
use crate::date::Date;
use crate::explain;
use crate::framework::FrameworkTerms;
use crate::ids::Id;
use crate::money::Cents;
use crate::owed::{Cause, JobMoneyFacts, OwedItem, PriceRoles};
use crate::week::Week;
use crate::workdays;

/// The format of a statement document.
pub const FORMAT: &str = "fieldlink-statement/1";

/// One priced item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// The owed item's key.
    pub key: String,
    /// The job.
    pub job_id: String,
    /// The visit of a failed-visit line.
    pub visit_id: Option<String>,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: Id,
    /// The job type's German name.
    pub job_type_label: String,
    /// The price item.
    pub item: Id,
    /// Why it is owed.
    pub cause: Cause,
    /// The unit price.
    pub unit: Cents,
    /// How many: one in this release.
    pub quantity: u32,
    /// The unit price times the quantity, rounded once.
    pub amount: Cents,
    /// The framework version it is priced under.
    pub framework_version: String,
    /// The catalogue version of the job.
    pub catalog_version: String,
    /// The sealed week it was carried from.
    pub carried_from: Option<Week>,
}

impl Line {
    /// „Zählerwechsel Strom, Posten „Erledigt“: 1 × 38,50 € nach Rahmenvertrag
    /// sha256:3f2a…, weil abgenommen am 08.12.2026."
    pub fn why(&self) -> String {
        explain::line_why(
            &self.job_type_label,
            &item_label(&self.item),
            self.quantity,
            self.unit,
            &self.framework_version,
            &self.cause,
            self.carried_from,
        )
    }
}

/// One firm's lines of one week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Statement {
    /// `{firm}-{yyyy}-w{ww}`.
    pub id: String,
    /// The firm.
    pub firm: Id,
    /// The week.
    pub week: Week,
    /// The lines by date, reference and key.
    pub lines: Vec<Line>,
    /// The sum of the lines.
    pub total: Cents,
    /// The number of lines.
    pub count: usize,
}

/// The id of `firm`'s statement of `week`.
pub fn statement_id(firm: &Id, week: Week) -> String {
    format!("{}-{}", firm.as_str(), week.id())
}

/// What a statement is computed from.
#[derive(Debug, Clone)]
pub struct SettleInput {
    /// The firm.
    pub firm: Id,
    /// The week.
    pub week: Week,
    /// The items, each with the sealed week it was carried from.
    pub items: Vec<(OwedItem, Option<Week>)>,
    /// The stored terms by framework version.
    pub terms: BTreeMap<String, FrameworkTerms>,
}

/// Why a statement could not be computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleCode {
    /// The terms of the item's version lack its price.
    PriceMissing,
    /// The item's framework version is not stored.
    FrameworkUnknown,
    /// A line or the total exceeds the bound.
    AmountTooLarge,
}

impl SettleCode {
    /// Every code.
    pub const ALL: [Self; 3] = [
        Self::PriceMissing,
        Self::FrameworkUnknown,
        Self::AmountTooLarge,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PriceMissing => "price-missing",
            Self::FrameworkUnknown => "framework-unknown",
            Self::AmountTooLarge => "amount-too-large",
        }
    }
}

/// A refused computation, with its sentence and the item it stopped at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettleError {
    /// The code.
    pub code: SettleCode,
    /// The German sentence.
    pub sentence: String,
    /// The key of the item it stopped at, if one.
    pub key: Option<String>,
}

/// The label of a price item.
pub fn item_label(item: &Id) -> String {
    explain::item_label(item.as_str())
}

/// The price of `item` under its version, or why there is none.
pub fn price_of(
    item: &OwedItem,
    terms: &BTreeMap<String, FrameworkTerms>,
) -> Result<Cents, SettleError> {
    let Some(terms) = terms.get(&item.framework_version) else {
        return Err(SettleError {
            code: SettleCode::FrameworkUnknown,
            sentence: explain::framework_unknown(&item.framework_version),
            key: Some(item.key.clone()),
        });
    };
    terms
        .price(&item.job_type, &item.item)
        .map(Cents::from_price)
        .ok_or_else(|| SettleError {
            code: SettleCode::PriceMissing,
            sentence: explain::price_missing(&item.job_type_label, &item_label(&item.item)),
            key: Some(item.key.clone()),
        })
}

fn too_large(key: Option<String>) -> SettleError {
    SettleError {
        code: SettleCode::AmountTooLarge,
        sentence: explain::amount_too_large(),
        key,
    }
}

/// Prices every item: one line each, ordered by date, reference and key.
pub fn settle(input: &SettleInput) -> Result<Statement, SettleError> {
    let mut lines = Vec::with_capacity(input.items.len());
    for (item, carried_from) in &input.items {
        let unit = price_of(item, &input.terms)?;
        // One of each item: a unit price in cents needs no rounding.
        let quantity = 1_u32;
        let amount = unit
            .checked_mul(quantity)
            .ok_or_else(|| too_large(Some(item.key.clone())))?;
        lines.push(Line {
            key: item.key.clone(),
            job_id: item.job_id.clone(),
            visit_id: item.visit_id.clone(),
            reference: item.reference.clone(),
            job_type: item.job_type.clone(),
            job_type_label: item.job_type_label.clone(),
            item: item.item.clone(),
            cause: item.cause.clone(),
            unit,
            quantity,
            amount,
            framework_version: item.framework_version.clone(),
            catalog_version: item.catalog_version.clone(),
            carried_from: *carried_from,
        });
    }
    lines.sort_by(|a, b| {
        (a.cause.on(), &a.reference, &a.key).cmp(&(b.cause.on(), &b.reference, &b.key))
    });
    let mut total = Cents::ZERO;
    for line in &lines {
        total = total
            .checked_add(line.amount)
            .ok_or_else(|| too_large(None))?;
    }
    Ok(Statement {
        id: statement_id(&input.firm, input.week),
        firm: input.firm.clone(),
        week: input.week,
        count: lines.len(),
        lines,
        total,
    })
}

/// How a statement was sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealing {
    /// The instant, RFC 3339 UTC.
    pub sealed_at: String,
    /// The due day.
    pub due_on: Date,
    /// Whether the development key signs it.
    pub development: bool,
    /// The signing key's fingerprint.
    pub kid: String,
}

/// A line as the signed document and `statement-line.json` write it.
pub fn line_value(line: &Line) -> Value {
    json!({
        "key": line.key,
        "job_id": line.job_id,
        "reference": line.reference,
        "job_type": line.job_type.as_str(),
        "item": line.item.as_str(),
        "cause": cause_value(&line.cause),
        "unit_cents": line.unit.get(),
        "quantity": line.quantity,
        "amount_cents": line.amount.get(),
        "framework_version": line.framework_version,
        "catalog_version": line.catalog_version,
        "carried_from": line.carried_from.map(Week::id),
    })
}

fn cause_value(cause: &Cause) -> Value {
    match cause {
        Cause::Accepted { on } => json!({ "kind": "accepted", "on": on.iso() }),
        Cause::FailedVisit { attempt, on, party } => json!({
            "kind": "failed-visit", "attempt": attempt, "on": on.iso(), "party": party.as_str()
        }),
    }
}

/// The statement's canonical document: what is hashed and signed.
pub fn document(statement: &Statement, sealing: &Sealing) -> String {
    let lines: Vec<Value> = statement.lines.iter().map(line_value).collect();
    canonical::write(&json!({
        "format": FORMAT,
        "id": statement.id,
        "firm": statement.firm.as_str(),
        "week": {
            "id": statement.week.id(),
            "from": statement.week.from().iso(),
            "to": statement.week.to().iso(),
        },
        "lines": lines,
        "line_count": statement.count,
        "total_cents": statement.total.get(),
        "sealed_at": sealing.sealed_at,
        "due_on": sealing.due_on.iso(),
        "kid": sealing.kid,
        "development": sealing.development,
    }))
}

/// `sha256:` and 64 hex digits over `bytes`.
pub fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", crate::keys::hex(&Sha256::digest(bytes)))
}

/// What a statement's signature is over: the format line and the document.
pub fn signed_message(document: &str) -> Vec<u8> {
    let mut message = Vec::with_capacity(FORMAT.len() + 1 + document.len());
    message.extend_from_slice(FORMAT.as_bytes());
    message.push(b'\n');
    message.extend_from_slice(document.as_bytes());
    message
}

/// The day a week's statement is sealed: the day after its review days.
pub fn seal_on(week: Week, review_working_days: u8, is_holiday: impl Fn(Date) -> bool) -> Date {
    let last = workdays::add(week.to(), review_working_days, is_holiday);
    last.next().unwrap_or(last)
}

/// The due day: `payment_days` calendar days after the sealing day.
pub fn due_on(sealed_on: Date, payment_days: u8) -> Date {
    let mut day = sealed_on;
    for _ in 0..payment_days {
        day = day.next().unwrap_or(day);
    }
    day
}

/// The statement's lines as a spreadsheet reads them: UTF-8 with BOM, `;`, CRLF, a
/// decimal comma, every text cell quoted and a cell that begins like a formula made
/// inert. `objected` gives the day of the firm's first objection by line key.
pub fn csv(statement: &Statement, objected: &BTreeMap<String, Date>) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str(
        "Referenz;Auftragsart;Posten;Grund;Datum;Einzelpreis;Menge;Betrag;Rahmenvertrag;Katalog;Widerspruch\r\n",
    );
    for line in &statement.lines {
        let cells = [
            text_cell(&line.reference),
            text_cell(&line.job_type_label),
            text_cell(&item_label(&line.item)),
            text_cell(&line.cause.sentence()),
            text_cell(&line.cause.on().german()),
            line.unit.decimal_comma(),
            line.quantity.to_string(),
            line.amount.decimal_comma(),
            text_cell(&line.framework_version),
            text_cell(&line.catalog_version),
            text_cell(
                &objected
                    .get(&line.key)
                    .map(|day| day.german())
                    .unwrap_or_default(),
            ),
        ];
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    }
    out
}

/// A quoted cell; text that a spreadsheet would take as a formula gets an apostrophe.
fn text_cell(text: &str) -> String {
    let inert = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    format!("\"{}\"", inert.replace('"', "\"\""))
}

/// The state of a job's money line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineState {
    /// Submitted, not accepted.
    Expected,
    /// Owed, its week not sealed.
    Owed,
    /// On a sealed statement.
    Sealed,
    /// Its statement has a paid date.
    Paid,
    /// A failed visit the framework does not pay.
    NotPaid,
    /// The stored terms lack its price.
    Refused,
}

impl LineState {
    /// Every state.
    pub const ALL: [Self; 6] = [
        Self::Expected,
        Self::Owed,
        Self::Sealed,
        Self::Paid,
        Self::NotPaid,
        Self::Refused,
    ];

    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Expected => "expected",
            Self::Owed => "owed",
            Self::Sealed => "sealed",
            Self::Paid => "paid",
            Self::NotPaid => "not-paid",
            Self::Refused => "refused",
        }
    }

    /// The German label.
    pub const fn label(self) -> &'static str {
        explain::line_state(self)
    }
}

/// A job's line of money, from submission to payment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MoneyLine {
    /// The owed item's key.
    pub key: String,
    /// `accepted` or `failed-visit`.
    pub kind: &'static str,
    /// The price item.
    pub item: String,
    /// Its German label.
    pub item_label: String,
    /// The amount; zero when not paid or refused.
    pub amount: Cents,
    /// The state.
    pub state: LineState,
    /// The state's label.
    pub state_label: &'static str,
    /// One sentence a person reads.
    pub sentence: String,
    /// The acceptance date while expected.
    pub accept_by: Option<Date>,
    /// The acceptance date once accepted.
    pub accepted_on: Option<Date>,
    /// The week of its statement.
    pub week: Week,
    /// The statement holding it, if one does.
    pub statement_id: Option<String>,
    /// The day its statement is or was sealed.
    pub seal_on: Date,
    /// The due day.
    pub due_on: Date,
    /// The paid day.
    pub paid_on: Option<Date>,
}

/// A line already on a sealed statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The statement.
    pub statement_id: String,
    /// Its week.
    pub week: Week,
    /// The Berlin day it was sealed.
    pub sealed_on: Date,
    /// Its due day.
    pub due_on: Date,
    /// Its paid day.
    pub paid_on: Option<Date>,
    /// The line's amount as sealed.
    pub amount: Cents,
}

/// What a firm's lines are judged against.
pub struct ExpectContext<'a> {
    /// The firm.
    pub firm: &'a Id,
    /// The review days of the firm's newest framework version.
    pub review_working_days: u8,
    /// The payment days of the firm's newest framework version.
    pub payment_days: u8,
    /// Lines on sealed statements, by key.
    pub placed: &'a BTreeMap<String, Placement>,
    /// The firm's sealed weeks.
    pub sealed_weeks: &'a BTreeSet<Week>,
    /// Today in Berlin.
    pub today: Date,
    /// The Auftraggeber's holidays.
    pub is_holiday: &'a dyn Fn(Date) -> bool,
}

impl ExpectContext<'_> {
    /// The week a line of `day` goes on: its own, or the current one when that is sealed.
    pub fn week_for(&self, day: Date) -> (Week, Option<Week>) {
        let own = Week::of(day);
        if self.sealed_weeks.contains(&own) {
            let current = Week::of(self.today);
            (current.max(own), Some(own))
        } else {
            (own, None)
        }
    }

    fn dates(&self, week: Week) -> (Date, Date) {
        let seal = seal_on(week, self.review_working_days, self.is_holiday);
        (seal, due_on(seal, self.payment_days))
    }
}

/// Every money line of a job: its failed visits in order, then the accepted job or
/// the one it expects. `terms` are the job's own framework version's, if stored.
#[allow(
    clippy::too_many_lines,
    reason = "each line from its facts, failed visits first"
)]
pub fn expect(
    facts: &JobMoneyFacts,
    roles: &PriceRoles,
    terms: Option<&FrameworkTerms>,
    ctx: &ExpectContext<'_>,
) -> Vec<MoneyLine> {
    let mut lines = Vec::new();
    let price = |item: &Id| terms.and_then(|terms| terms.price(&facts.job_type, item));
    for visit in &facts.failed_visits {
        let (week, _) = ctx.week_for(visit.on);
        let (seal, due) = ctx.dates(week);
        let cause = Cause::FailedVisit {
            attempt: visit.attempt,
            on: visit.on,
            party: visit.party,
        };
        let paid = terms.and_then(|terms| facts.failed_item(visit, roles, terms));
        let item = roles
            .failed_visit
            .clone()
            .unwrap_or_else(|| roles.accepted.clone());
        let mut line = MoneyLine {
            key: format!("visit:{}:failed-visit", visit.visit_id),
            kind: "failed-visit",
            item_label: item_label(&item),
            item: item.as_str().to_owned(),
            amount: Cents::ZERO,
            state: LineState::NotPaid,
            state_label: LineState::NotPaid.label(),
            sentence: explain::line_not_paid(&cause, visit.before_first_submission),
            accept_by: None,
            accepted_on: None,
            week,
            statement_id: None,
            seal_on: seal,
            due_on: due,
            paid_on: None,
        };
        if let Some(placed) = ctx.placed.get(&line.key) {
            // A sealed line keeps the amount it was sealed with, whatever the terms say now.
            line.amount = placed.amount;
            place(&mut line, ctx, &cause);
        } else if paid.is_some() {
            match price(&item) {
                Some(unit) => {
                    line.amount = Cents::from_price(unit);
                    place(&mut line, ctx, &cause);
                }
                None => refuse(&mut line, facts),
            }
        } else if terms.is_none() {
            refuse(&mut line, facts);
        }
        lines.push(line);
    }
    let accepted_on = facts.accepted_on;
    if accepted_on.is_some() || facts.accept_by.is_some() {
        let item = roles.accepted.clone();
        let day = accepted_on.or(facts.accept_by).unwrap_or(ctx.today);
        let (week, _) = ctx.week_for(day);
        let (seal, due) = ctx.dates(week);
        let mut line = MoneyLine {
            key: facts.accepted_key(),
            kind: "accepted",
            item_label: item_label(&item),
            item: item.as_str().to_owned(),
            amount: Cents::ZERO,
            state: LineState::Expected,
            state_label: LineState::Expected.label(),
            sentence: String::new(),
            accept_by: if accepted_on.is_none() {
                facts.accept_by
            } else {
                None
            },
            accepted_on,
            week,
            statement_id: None,
            seal_on: seal,
            due_on: due,
            paid_on: None,
        };
        let placed = ctx.placed.get(&line.key).filter(|_| accepted_on.is_some());
        match (price(&item), placed) {
            (_, Some(placed)) => {
                line.amount = placed.amount;
                let on = accepted_on.unwrap_or(day);
                place(&mut line, ctx, &Cause::Accepted { on });
            }
            (None, None) => refuse(&mut line, facts),
            (Some(unit), None) => {
                line.amount = Cents::from_price(unit);
                match accepted_on {
                    Some(on) => {
                        let how = facts.how.unwrap_or(How::Lapsed);
                        place(&mut line, ctx, &Cause::Accepted { on });
                        if line.state == LineState::Owed {
                            line.sentence =
                                explain::line_owed_accepted(line.amount, on, how, week, seal);
                        }
                    }
                    None => {
                        line.sentence = explain::line_expected(
                            line.amount,
                            facts.accept_by.unwrap_or(day),
                            week,
                            due,
                        );
                    }
                }
            }
        }
        lines.push(line);
    }
    lines
}

/// Owed, sealed or paid, as the placements say; the sentence of a failed visit.
fn place(line: &mut MoneyLine, ctx: &ExpectContext<'_>, cause: &Cause) {
    if let Some(placed) = ctx.placed.get(&line.key) {
        line.week = placed.week;
        line.statement_id = Some(placed.statement_id.clone());
        line.seal_on = placed.sealed_on;
        line.due_on = placed.due_on;
        line.paid_on = placed.paid_on;
        line.state = if placed.paid_on.is_some() {
            LineState::Paid
        } else {
            LineState::Sealed
        };
        line.sentence = explain::line_sealed(
            line.amount,
            placed.week,
            placed.sealed_on,
            placed.due_on,
            placed.paid_on,
        );
    } else {
        line.state = LineState::Owed;
        line.statement_id = Some(statement_id(ctx.firm, line.week));
        line.sentence = String::new();
    }
    line.state_label = line.state.label();
    if let Cause::FailedVisit { .. } = cause {
        let prefix = explain::line_failed_visit(line.amount, &line.item_label, cause);
        line.sentence = if line.state == LineState::Owed {
            prefix
        } else {
            format!("{prefix} {}", line.sentence)
        };
    }
}

fn refuse(line: &mut MoneyLine, facts: &JobMoneyFacts) {
    line.state = LineState::Refused;
    line.state_label = LineState::Refused.label();
    line.amount = Cents::ZERO;
    line.statement_id = None;
    line.sentence = explain::price_missing(&facts.job_type_label, &line.item_label);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::owed::tests::{day, facts, id, roles, terms};
    use crate::owed::{FailedVisit, of_job};
    use crate::visit::Party;
    use proptest::prelude::*;

    fn input(items: Vec<OwedItem>, week: Week) -> SettleInput {
        let mut all = BTreeMap::new();
        all.insert("sha256:f1".to_owned(), terms("sha256:f1"));
        SettleInput {
            firm: id("elektro-meier"),
            week,
            items: items.into_iter().map(|item| (item, None)).collect(),
            terms: all,
        }
    }

    fn accepted(job: &str, on: &str) -> OwedItem {
        let mut f = facts(job);
        f.accepted_on = Some(day(on));
        of_job(&f, &roles(), &terms("sha256:f1")).remove(0)
    }

    fn failed(job: &str, party: Party) -> Vec<OwedItem> {
        let mut f = facts(job);
        f.failed_visits = vec![FailedVisit {
            visit_id: format!("{job}-v1"),
            attempt: 1,
            on: day("2026-12-09"),
            party,
            before_first_submission: true,
        }];
        of_job(&f, &roles(), &terms("sha256:f1"))
    }

    #[test]
    fn three_accepted_jobs_and_a_paid_failed_visit_make_127_50() {
        let week = Week::of(day("2026-12-08"));
        let mut items = vec![
            accepted("a", "2026-12-08"),
            accepted("b", "2026-12-08"),
            accepted("c", "2026-12-10"),
        ];
        items.extend(failed("d", Party::Customer));
        let statement = settle(&input(items, week)).unwrap();
        let amounts: Vec<String> = statement.lines.iter().map(|l| l.amount.german()).collect();
        assert_eq!(amounts, ["38,50 €", "38,50 €", "12,00 €", "38,50 €"]);
        assert_eq!(statement.total.german(), "127,50 €");
        assert_eq!(statement.count, 4);
        assert_eq!(statement.id, "elektro-meier-2026-w50");
    }

    #[test]
    fn a_failed_visit_of_an_unpaid_party_owes_nothing() {
        assert!(failed("e", Party::Nobody).is_empty());
        assert!(failed("f", Party::Firm).is_empty());
        assert_eq!(failed("g", Party::Client).len(), 1);
    }

    #[test]
    fn a_missing_price_an_unknown_version_and_a_total_above_the_bound_are_refused() {
        let week = Week::of(day("2026-12-08"));
        let mut damaged = input(vec![accepted("a", "2026-12-08")], week);
        damaged
            .terms
            .get_mut("sha256:f1")
            .unwrap()
            .prices
            .get_mut(&id("zaehlerwechsel"))
            .unwrap()
            .remove(&id("done"));
        let error = settle(&damaged).unwrap_err();
        assert_eq!(error.code, SettleCode::PriceMissing);
        assert_eq!(
            error.sentence,
            "Für Zählerwechsel Strom fehlt der Preis für \u{201A}Erledigt\u{2018}. Die Auftraggeber klären das."
        );
        assert_eq!(error.key.as_deref(), Some("job:a:accepted"));

        let mut unknown = input(vec![accepted("a", "2026-12-08")], week);
        unknown.terms.clear();
        let error = settle(&unknown).unwrap_err();
        assert_eq!(error.code, SettleCode::FrameworkUnknown);
        assert!(error.sentence.contains("sha256:f1"));

        let mut huge = input(Vec::new(), week);
        let terms = huge.terms.get_mut("sha256:f1").unwrap();
        terms.prices.get_mut(&id("zaehlerwechsel")).unwrap().insert(
            id("done"),
            crate::framework::Price::parse("999999999.99").unwrap(),
        );
        huge.items = (0..101)
            .map(|n| (accepted(&format!("j{n}"), "2026-12-08"), None))
            .collect();
        let error = settle(&huge).unwrap_err();
        assert_eq!(error.code, SettleCode::AmountTooLarge);
        assert_eq!(
            error.sentence,
            "Der Betrag ist größer als 99.999.999.999,99 €."
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]
        #[test]
        fn settling_is_deterministic_conserves_and_lists_every_item_once(
            jobs in proptest::collection::vec((0_u32..40, 0_u8..3, 1_u32..200_000), 0..60)
        ) {
            let week = Week::of(day("2026-12-08"));
            let mut base = input(Vec::new(), week);
            let terms = base.terms.get_mut("sha256:f1").unwrap();
            let mut items = Vec::new();
            for (index, (offset, kind, cents)) in jobs.iter().enumerate() {
                let job = format!("j{index}");
                let price = crate::framework::Price::parse(&format!("{}.{:02}", cents / 100, cents % 100)).unwrap();
                let job_type = id(&format!("t{}", offset % 3));
                terms.prices.entry(job_type.clone()).or_default().insert(id("done"), price);
                terms.prices.entry(job_type.clone()).or_default().insert(id("wasted-trip"), price);
                let mut item = if *kind == 0 {
                    accepted(&job, "2026-12-07")
                } else {
                    failed(&job, Party::Customer).remove(0)
                };
                item.job_type = job_type;
                if let Cause::Accepted { on } = &mut item.cause {
                    *on = day("2026-12-07");
                    for _ in 0..(offset % 7) { *on = on.next().unwrap(); }
                }
                items.push((item, None));
            }
            base.items = items.clone();
            let a = settle(&base).unwrap();
            base.items.reverse();
            let b = settle(&base).unwrap();
            let sealing = Sealing { sealed_at: "2026-12-18T00:00:30Z".to_owned(), due_on: day("2027-01-01"), development: true, kid: "k".to_owned() };
            prop_assert_eq!(document(&a, &sealing), document(&b, &sealing));
            prop_assert_eq!(a.lines.len(), items.len());
            let keys: BTreeSet<&str> = a.lines.iter().map(|l| l.key.as_str()).collect();
            prop_assert_eq!(keys.len(), items.len());
            let sum: i64 = a.lines.iter().map(|l| l.amount.get()).sum();
            prop_assert_eq!(sum, a.total.get());
        }
    }

    #[test]
    fn the_csv_quotes_text_and_makes_formulas_inert() {
        let week = Week::of(day("2026-12-08"));
        let mut items = Vec::new();
        for (n, reference) in ["=HYPERLINK(1)", "+1", "-1", "@a", "PM-\"7\""]
            .into_iter()
            .enumerate()
        {
            let mut item = accepted(&format!("j{n}"), "2026-12-08");
            item.reference = reference.to_owned();
            items.push(item);
        }
        let statement = settle(&input(items, week)).unwrap();
        let mut objected = BTreeMap::new();
        objected.insert("job:j0:accepted".to_owned(), day("2026-12-09"));
        let text = csv(&statement, &objected);
        assert!(text.starts_with("\u{feff}Referenz;Auftragsart;Posten;Grund;Datum;Einzelpreis;Menge;Betrag;Rahmenvertrag;Katalog;Widerspruch\r\n"));
        for cell in [
            "\"'=HYPERLINK(1)\"",
            "\"'+1\"",
            "\"'-1\"",
            "\"'@a\"",
            "\"PM-\"\"7\"\"\"",
        ] {
            assert!(text.contains(&format!("\r\n{cell};")), "{cell}");
        }
        assert!(text.contains(";38,50;1;38,50;"));
        assert!(text.contains("\"09.12.2026\"\r\n"));
        assert_eq!(text.matches("\r\n").count(), 6);
    }

    #[test]
    fn the_document_is_canonical_and_carries_no_text_of_a_person() {
        let week = Week::of(day("2026-12-08"));
        let statement = settle(&input(vec![accepted("a", "2026-12-08")], week)).unwrap();
        let sealing = Sealing {
            sealed_at: "2026-12-18T00:00:30Z".to_owned(),
            due_on: day("2027-01-01"),
            development: false,
            kid: "3f2a".to_owned(),
        };
        let doc = document(&statement, &sealing);
        assert_eq!(doc, canonical::write(&serde_json::from_str(&doc).unwrap()));
        assert!(doc.starts_with("{\"development\":false,\"due_on\":\"2027-01-01\",\"firm\":\"elektro-meier\",\"format\":\"fieldlink-statement/1\",\"id\":\"elektro-meier-2026-w50\""));
        assert!(doc.contains("\"amount_cents\":3850"));
        assert!(digest(doc.as_bytes()).starts_with("sha256:"));
        assert!(signed_message(&doc).starts_with(b"fieldlink-statement/1\n{"));
    }

    fn nw(date: Date) -> bool {
        ["2026-12-25", "2026-12-26", "2027-01-01"]
            .into_iter()
            .any(|d| day(d) == date)
    }

    #[test]
    fn the_sample_s_dates_are_those_of_the_road() {
        // Submitted Thursday 19.11.2026, accepted by lapse on 03.12.2026: KW 49.
        let week = Week::of(day("2026-12-03"));
        assert_eq!(week.label(), "KW 49/2026");
        assert_eq!(seal_on(week, 4, nw), day("2026-12-11"));
        assert_eq!(due_on(day("2026-12-11"), 14), day("2026-12-25"));
        let w50 = Week::of(day("2026-12-08"));
        assert_eq!(seal_on(w50, 4, nw), day("2026-12-18"));
        assert_eq!(due_on(day("2026-12-18"), 14), day("2027-01-01"));

        let placed = BTreeMap::new();
        let sealed = BTreeSet::new();
        let firm = id("elektro-meier");
        let ctx = ExpectContext {
            firm: &firm,
            review_working_days: 4,
            payment_days: 14,
            placed: &placed,
            sealed_weeks: &sealed,
            today: day("2026-11-19"),
            is_holiday: &nw,
        };
        let mut job = facts("a");
        job.accept_by = Some(day("2026-12-03"));
        let lines = expect(&job, &roles(), Some(&terms("sha256:f1")), &ctx);
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line.state, LineState::Expected);
        assert_eq!(line.amount.german(), "38,50 €");
        assert_eq!(line.week.label(), "KW 49/2026");
        assert_eq!(line.seal_on, day("2026-12-11"));
        assert_eq!(line.due_on, day("2026-12-25"));
        assert_eq!(line.statement_id, None);
        assert_eq!(
            line.sentence,
            "38,50 € · Abnahme bis 03.12.2026 · Abrechnung KW 49/2026 · zahlbar bis 25.12.2026."
        );

        job.accept_by = None;
        job.accepted_on = Some(day("2026-12-03"));
        job.how = Some(How::Lapsed);
        let line = &expect(&job, &roles(), Some(&terms("sha256:f1")), &ctx)[0];
        assert_eq!(line.state, LineState::Owed);
        assert_eq!(line.statement_id.as_deref(), Some("elektro-meier-2026-w49"));
        assert_eq!(
            line.sentence,
            "38,50 € · abgenommen am 03.12.2026 (Frist abgelaufen) · Abrechnung KW 49/2026 wird am 11.12.2026 abgeschlossen."
        );

        let mut placed = BTreeMap::new();
        placed.insert(
            job.accepted_key(),
            Placement {
                statement_id: "elektro-meier-2026-w49".to_owned(),
                week,
                sealed_on: day("2026-12-11"),
                due_on: day("2026-12-25"),
                paid_on: Some(day("2026-12-20")),
                amount: Cents::new(3_600).unwrap(),
            },
        );
        let ctx = ExpectContext {
            placed: &placed,
            ..ctx
        };
        let line = &expect(&job, &roles(), Some(&terms("sha256:f1")), &ctx)[0];
        assert_eq!(line.state, LineState::Paid);
        assert_eq!(line.paid_on, Some(day("2026-12-20")));
        // The sealed amount, not today's price; and still without any terms.
        assert_eq!(line.amount, Cents::new(3_600).unwrap());
        let line = &expect(&job, &roles(), None, &ctx)[0];
        assert_eq!(line.state, LineState::Paid);
        assert_eq!(line.amount, Cents::new(3_600).unwrap());
        assert!(
            line.sentence.contains("bezahlt am 20.12.2026"),
            "{}",
            line.sentence
        );
    }

    #[test]
    fn failed_visits_show_paid_and_not_paid_lines_and_a_missing_price_is_refused() {
        let placed = BTreeMap::new();
        let none = BTreeSet::new();
        let firm = id("elektro-meier");
        let ctx = ExpectContext {
            firm: &firm,
            review_working_days: 4,
            payment_days: 14,
            placed: &placed,
            sealed_weeks: &none,
            today: day("2026-11-25"),
            is_holiday: &nw,
        };
        let mut job = facts("a");
        for (n, party) in [(1, Party::Customer), (2, Party::Nobody)] {
            job.failed_visits.push(FailedVisit {
                visit_id: format!("v{n}"),
                attempt: n,
                on: day("2026-11-24"),
                party,
                before_first_submission: true,
            });
        }
        let lines = expect(&job, &roles(), Some(&terms("sha256:f1")), &ctx);
        assert_eq!(lines[0].state, LineState::Owed);
        assert_eq!(
            lines[0].sentence,
            "12,00 € Fehlfahrt · Besuch 1 am 24.11.2026 gescheitert, verantwortlich: Kunde."
        );
        assert_eq!(lines[1].state, LineState::NotPaid);
        assert_eq!(lines[1].amount, Cents::ZERO);
        assert_eq!(lines[1].statement_id, None);
        assert_eq!(
            lines[1].sentence,
            "Nicht vergütet: Besuch 2 am 24.11.2026 gescheitert, verantwortlich: niemand."
        );
        assert_eq!(lines[1].state_label, "nicht vergütet");

        // A line whose week is sealed goes on the current week.
        let mut sealed = BTreeSet::new();
        sealed.insert(Week::of(day("2026-11-24")));
        let late = ExpectContext {
            sealed_weeks: &sealed,
            today: day("2026-12-02"),
            ..ctx
        };
        let lines = expect(&job, &roles(), Some(&terms("sha256:f1")), &late);
        assert_eq!(lines[0].week, Week::of(day("2026-12-02")));

        let mut damaged = terms("sha256:f1");
        damaged.prices.clear();
        job.accept_by = Some(day("2026-12-03"));
        let lines = expect(&job, &roles(), Some(&damaged), &ctx);
        assert_eq!(lines[2].state, LineState::Refused);
        assert_eq!(lines[2].state_label, "Preis fehlt");
        assert_eq!(lines[2].amount, Cents::ZERO);
    }

    #[test]
    fn the_trace_names_item_unit_version_and_cause() {
        let mut line = settle(&input(
            vec![accepted("a", "2026-12-08")],
            Week::of(day("2026-12-08")),
        ))
        .unwrap()
        .lines
        .remove(0);
        assert_eq!(
            line.why(),
            "Zählerwechsel Strom, Posten \u{201E}Erledigt\u{201C}: 1 × 38,50 € nach Rahmenvertrag sha256:f1, weil abgenommen am 08.12.2026."
        );
        line.carried_from = Some(Week::of(day("2026-12-01")));
        assert!(
            line.why().ends_with("(nachgetragen aus KW 49/2026)."),
            "{}",
            line.why()
        );
    }
}
