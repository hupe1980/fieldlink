//! What is owed and the weekly statements: a firm's lines from submission to payment,
//! open statements computed on request, the pass that seals them, the paid date, the
//! CSV, and the firm's objections with their answers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::accept::How;
use fieldlink_core::framework::FrameworkTerms;
use fieldlink_core::keys::base64url;
use fieldlink_core::limits::{MAX_ANSWER_CHARS, MAX_LINE_OBJECTIONS, MAX_OBJECTION_NOTE_CHARS};
use fieldlink_core::money::Cents;
use fieldlink_core::owed::{self, Cause, FailedVisit, JobMoneyFacts, OwedItem, PriceRoles};
use fieldlink_core::settle::{self, ExpectContext, Line, Placement, Sealing, SettleInput};
use fieldlink_core::week::Week;
use fieldlink_core::{Date, FlagKind, HistoryCause, Id, JobState, Party, explain};
use fieldlink_service::auth::{Coordinator, CoordinatorOrSystem, Credential, FirmOffice, Role};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::{Fault, Problem, ProblemCode, tx};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiJson, ApiQuery};
use crate::jobs::{Change, Moving, move_jobs};
use crate::kinds;
use crate::state::{ApiResult, AppState, berlin_day, domain_day, end_of_day, rfc3339, sql_date};

// ── A job's money ────────────────────────────────────────────────────────────

/// A job's facts as the money needs them, with its price roles and terms.
pub struct JobBook {
    /// The facts.
    pub facts: JobMoneyFacts,
    /// The job type's price roles.
    pub roles: PriceRoles,
    /// The terms of the job's framework version, if stored.
    pub terms: Option<Arc<FrameworkTerms>>,
    /// The firm.
    pub firm: String,
}

async fn job_books(
    state: &AppState,
    conn: &mut PgConnection,
    rows: &[PgRow],
) -> ApiResult<Vec<JobBook>> {
    let ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get::<Uuid, _>("id"))
        .collect::<Result<_, _>>()?;
    let visits = sqlx::query(
        "SELECT job_id, id, attempt, ended_at, party, round FROM (
             SELECT job_id, id, attempt, ended_at, settled_party(id, party) AS party, round
             FROM visit WHERE job_id = ANY($1) AND state = 'failed'
         ) failed
         -- An open dispute owes nothing until it is resolved.
         WHERE party IS NOT NULL ORDER BY job_id, attempt",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut failed: BTreeMap<Uuid, Vec<FailedVisit>> = BTreeMap::new();
    for visit in &visits {
        let ended: OffsetDateTime = visit.try_get("ended_at")?;
        let party: String = visit.try_get("party")?;
        failed
            .entry(visit.try_get("job_id")?)
            .or_default()
            .push(FailedVisit {
                visit_id: visit.try_get::<Uuid, _>("id")?.to_string(),
                attempt: u32::try_from(visit.try_get::<i16, _>("attempt")?).unwrap_or(0),
                on: berlin_day(ended),
                party: Party::parse(&party).ok_or_else(Problem::internal)?,
                // Every visit after a return is rework: before the first submission
                // the job had none.
                before_first_submission: visit.try_get::<i16, _>("round")? == 0,
            });
    }
    let submitted: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.try_get::<String, _>("state").ok().as_deref() == Some("submitted"))
        .filter_map(|row| row.try_get("id").ok())
        .collect();
    let notices = sqlx::query(
        "SELECT DISTINCT ON (job_id) job_id, accept_by FROM notice WHERE job_id = ANY($1)
         ORDER BY job_id, created_at DESC, id DESC",
    )
    .bind(&submitted)
    .fetch_all(&mut *conn)
    .await?;
    let mut accept_by: BTreeMap<Uuid, Date> = BTreeMap::new();
    for row in &notices {
        accept_by.insert(
            row.try_get("job_id")?,
            domain_day(row.try_get("accept_by")?),
        );
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let job_type: String = row.try_get("job_type")?;
        let catalog_version: String = row.try_get("catalog_version")?;
        let framework_version: String = row.try_get("framework_version")?;
        let catalog = state.catalog_at(&catalog_version).await?;
        let job_type_id = Id::parse(&job_type).map_err(|_| Problem::internal())?;
        let found = catalog.job(&job_type_id).ok_or_else(Problem::internal)?;
        let how: Option<String> = row.try_get("how")?;
        out.push(JobBook {
            facts: JobMoneyFacts {
                job_id: id.to_string(),
                reference: row.try_get("reference")?,
                job_type: job_type_id.clone(),
                job_type_label: found.name.clone(),
                framework_version: framework_version.clone(),
                catalog_version,
                accept_by: accept_by.get(&id).copied(),
                accepted_on: row
                    .try_get::<Option<time::Date>, _>("accepted_on")?
                    .map(domain_day),
                how: how.as_deref().and_then(How::parse),
                failed_visits: failed.remove(&id).unwrap_or_default(),
            },
            roles: found.price_for.clone(),
            terms: state.terms_at(&framework_version).await?,
            firm: row
                .try_get::<Option<String>, _>("firm")?
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

/// The book of one job; `None` for a job no firm has taken.
pub async fn job_book(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Option<JobBook>> {
    let rows = sqlx::query(
        "SELECT j.id, j.reference, j.job_type, j.catalog_version, j.firm, j.state,
                p.framework_version, a.accepted_on, a.how
         FROM job j JOIN package p ON p.id = j.package_id
         LEFT JOIN acceptance a ON a.job_id = j.id
         WHERE j.id = $1 AND j.firm IS NOT NULL AND p.state = 'taken'",
    )
    .bind(job)
    .fetch_all(&mut *conn)
    .await?;
    Ok(job_books(state, conn, &rows).await?.pop())
}

/// The newest terms of a firm, or the newest stored by the end of `week`.
async fn firm_terms(
    conn: &mut PgConnection,
    firm: &str,
    week: Option<Week>,
) -> ApiResult<Option<FrameworkTerms>> {
    let until = week.map(|week| end_of_day(week.to()));
    let terms: Option<Value> = sqlx::query_scalar(
        "SELECT terms FROM framework_version WHERE firm = $1
           AND ($2::timestamptz IS NULL OR first_seen_at < $2)
         ORDER BY first_seen_at DESC, version DESC LIMIT 1",
    )
    .bind(firm)
    .bind(until)
    .fetch_optional(&mut *conn)
    .await?;
    // Nothing stored by the end of the week: the newest terms.
    let terms = if terms.is_none() && until.is_some() {
        sqlx::query_scalar(
            "SELECT terms FROM framework_version WHERE firm = $1
             ORDER BY first_seen_at DESC, version DESC LIMIT 1",
        )
        .bind(firm)
        .fetch_optional(&mut *conn)
        .await?
    } else {
        terms
    };
    // Terms that no longer read are as good as missing: the days fall back to the
    // defaults, and the computation that needs the prices refuses.
    Ok(terms.and_then(|terms| serde_json::from_value(terms).ok()))
}

/// The firm's sealed weeks.
async fn sealed_weeks(conn: &mut PgConnection, firm: &str) -> ApiResult<BTreeSet<Week>> {
    let days: Vec<time::Date> =
        sqlx::query_scalar("SELECT week_from FROM statement WHERE firm = $1")
            .bind(firm)
            .fetch_all(conn)
            .await?;
    Ok(days
        .into_iter()
        .map(|day| Week::of(domain_day(day)))
        .collect())
}

/// The review and payment days of a week's statement: those of the firm's newest
/// framework version stored when the week ended.
async fn week_days(conn: &mut PgConnection, firm: &str, week: Week) -> ApiResult<(u8, u8)> {
    let terms = firm_terms(conn, firm, Some(week)).await?;
    Ok(terms.map_or((4, 14), |terms| {
        (terms.review_working_days, terms.payment_days)
    }))
}

fn money_view(line: &settle::MoneyLine) -> ApiResult<api::MoneyLine> {
    let value = serde_json::to_value(line).map_err(|_| Problem::internal())?;
    serde_json::from_value(value).map_err(|_| Problem::internal())
}

/// A job's money lines: what it is expected to earn, owes, was settled and paid.
pub async fn job_money(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Vec<settle::MoneyLine>> {
    let Some(book) = job_book(state, conn, job).await? else {
        return Ok(Vec::new());
    };
    let rows = sqlx::query(
        "SELECT l.key, l.amount_cents, s.id, s.week_from, s.sealed_at, s.due_on, p.paid_on
         FROM statement_line l JOIN statement s ON s.id = l.statement_id
         LEFT JOIN statement_payment p ON p.statement_id = s.id
         WHERE l.job_id = $1",
    )
    .bind(job)
    .fetch_all(&mut *conn)
    .await?;
    let mut placed = BTreeMap::new();
    for row in &rows {
        placed.insert(
            row.try_get::<String, _>("key")?,
            Placement {
                statement_id: row.try_get("id")?,
                week: Week::of(domain_day(row.try_get("week_from")?)),
                sealed_on: berlin_day(row.try_get("sealed_at")?),
                due_on: domain_day(row.try_get("due_on")?),
                paid_on: row
                    .try_get::<Option<time::Date>, _>("paid_on")?
                    .map(domain_day),
                amount: Cents::new(row.try_get("amount_cents")?).ok_or_else(Problem::internal)?,
            },
        );
    }
    let sealed = sealed_weeks(conn, &book.firm).await?;
    let (review, payment) = match firm_terms(conn, &book.firm, None).await? {
        Some(terms) => (terms.review_working_days, terms.payment_days),
        None => (4, 14),
    };
    let firm = Id::parse(&book.firm).map_err(|_| Problem::internal())?;
    let holiday = |day: Date| state.is_holiday(day);
    let ctx = ExpectContext {
        firm: &firm,
        review_working_days: review,
        payment_days: payment,
        placed: &placed,
        sealed_weeks: &sealed,
        today: state.today(),
        is_holiday: &holiday,
    };
    Ok(settle::expect(
        &book.facts,
        &book.roles,
        book.terms.as_deref(),
        &ctx,
    ))
}

/// A job's money in the interface's shape.
pub async fn job_money_view(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<api::JobMoney> {
    let lines = job_money(state, conn, job).await?;
    Ok(api::JobMoney {
        lines: lines.iter().map(money_view).collect::<ApiResult<_>>()?,
    })
}

/// A job's accepted-job line, expected or later.
pub async fn accepted_line(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
) -> ApiResult<Option<api::MoneyLine>> {
    let lines = job_money(state, conn, job).await?;
    lines
        .iter()
        .find(|line| line.kind == "accepted")
        .map(money_view)
        .transpose()
}

// ── Open statements ──────────────────────────────────────────────────────────

/// What a firm is owed and no line holds yet, each with the sealed week it was carried
/// from, by the week of the statement it goes on.
async fn drafts(
    state: &AppState,
    conn: &mut PgConnection,
    firm: &str,
) -> ApiResult<BTreeMap<Week, Vec<(OwedItem, Option<Week>)>>> {
    // A failed visit only of a party the job's framework version pays for: an unpaid
    // one is owed nothing and is never read again.
    let rows = sqlx::query(
        "WITH owing AS (
             SELECT j.id FROM job j WHERE j.firm = $1 AND j.state = 'accepted'
             UNION
             SELECT v.job_id FROM visit v
             JOIN job j ON j.id = v.job_id AND j.firm = $1
             JOIN package p ON p.id = j.package_id
             WHERE v.state = 'failed' AND v.round = 0
               AND settled_party(v.id, v.party) IN (SELECT jsonb_array_elements_text(fv.terms -> 'paid_failed_visits')
                               FROM framework_version fv
                               WHERE fv.version = p.framework_version)
               AND NOT EXISTS (SELECT 1 FROM statement_line l WHERE l.visit_id = v.id)
         )
         SELECT j.id, j.reference, j.job_type, j.catalog_version, j.firm, j.state,
                p.framework_version, a.accepted_on, a.how
         FROM owing o JOIN job j ON j.id = o.id JOIN package p ON p.id = j.package_id
         LEFT JOIN acceptance a ON a.job_id = j.id
         ORDER BY j.id",
    )
    .bind(firm)
    .fetch_all(&mut *conn)
    .await?;
    let books = job_books(state, conn, &rows).await?;
    let ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let on_lines: BTreeSet<String> =
        sqlx::query_scalar::<_, String>("SELECT key FROM statement_line WHERE job_id = ANY($1)")
            .bind(&ids)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    let sealed = sealed_weeks(conn, firm).await?;
    let current = Week::of(state.today());
    let mut out: BTreeMap<Week, Vec<(OwedItem, Option<Week>)>> = BTreeMap::new();
    for book in books {
        let items = match &book.terms {
            Some(terms) => owed::of_job(&book.facts, &book.roles, terms),
            // Unknown terms price nothing; the accepted job is still owed and refused.
            None => book
                .facts
                .accepted_on
                .map(|on| vec![book.facts.accepted_item(&book.roles, on)])
                .unwrap_or_default(),
        };
        for item in items {
            if on_lines.contains(&item.key) {
                continue;
            }
            let own = Week::of(item.date());
            let (week, carried) = if sealed.contains(&own) {
                (current.max(own), Some(own))
            } else {
                (own, None)
            };
            out.entry(week).or_default().push((item, carried));
        }
    }
    Ok(out)
}

/// The stored terms of every version the items name, read fresh: a pass that seals
/// prices from what is stored now.
async fn fresh_terms(
    conn: &mut PgConnection,
    items: &[(OwedItem, Option<Week>)],
) -> ApiResult<BTreeMap<String, FrameworkTerms>> {
    let versions: Vec<String> = items
        .iter()
        .map(|(item, _)| item.framework_version.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let rows = sqlx::query("SELECT version, terms FROM framework_version WHERE version = ANY($1)")
        .bind(&versions)
        .fetch_all(conn)
        .await?;
    let mut out = BTreeMap::new();
    for row in &rows {
        // Terms that no longer read are as good as missing: the computation refuses.
        if let Ok(terms) = serde_json::from_value::<FrameworkTerms>(row.try_get("terms")?) {
            out.insert(row.try_get::<String, _>("version")?, terms);
        }
    }
    Ok(out)
}

// ── A statement, sealed or open ──────────────────────────────────────────────

/// What a sealed statement adds to its lines.
struct Sealed {
    at: OffsetDateTime,
    digest: String,
    kid: String,
    development: bool,
    paid_on: Option<Date>,
}

/// A statement as every route reads it.
struct Book {
    id: String,
    firm: String,
    week: Week,
    lines: Vec<Line>,
    total: Cents,
    seal_on: Date,
    due_on: Date,
    sealed: Option<Sealed>,
}

/// `{firm}-{yyyy}-w{ww}` read back.
fn parse_id(id: &str) -> Option<(String, Week)> {
    let split = id.len().checked_sub(9)?;
    let (firm, rest) = (id.get(..split)?, id.get(split..)?);
    let week = Week::parse(rest.strip_prefix('-')?)?;
    Id::parse(firm).ok()?;
    Some((firm.to_owned(), week))
}

/// The lines of a sealed statement, from its document.
async fn lines_of(state: &AppState, document: &Value) -> ApiResult<Vec<Line>> {
    let cents = |value: &Value| {
        value
            .as_i64()
            .and_then(Cents::new)
            .ok_or_else(Problem::internal)
    };
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(Problem::internal)
    };
    let day = |value: &Value| {
        value
            .as_str()
            .and_then(|day| Date::parse(day).ok())
            .ok_or_else(Problem::internal)
    };
    let mut out = Vec::new();
    for line in document["lines"].as_array().into_iter().flatten() {
        let cause = &line["cause"];
        let on = day(&cause["on"])?;
        let cause = if cause["kind"] == "accepted" {
            Cause::Accepted { on }
        } else {
            Cause::FailedVisit {
                attempt: u32::try_from(cause["attempt"].as_u64().unwrap_or(0)).unwrap_or(0),
                on,
                party: cause["party"]
                    .as_str()
                    .and_then(Party::parse)
                    .ok_or_else(Problem::internal)?,
            }
        };
        let job_type = text(&line["job_type"])?;
        let catalog_version = text(&line["catalog_version"])?;
        let key = text(&line["key"])?;
        out.push(Line {
            visit_id: key
                .strip_prefix("visit:")
                .and_then(|rest| rest.strip_suffix(":failed-visit"))
                .map(str::to_owned),
            key,
            job_id: text(&line["job_id"])?,
            reference: text(&line["reference"])?,
            job_type_label: state.job_type_name_at(&catalog_version, &job_type).await?,
            job_type: Id::parse(&job_type).map_err(|_| Problem::internal())?,
            item: Id::parse(&text(&line["item"])?).map_err(|_| Problem::internal())?,
            cause,
            unit: cents(&line["unit_cents"])?,
            quantity: u32::try_from(line["quantity"].as_u64().unwrap_or(1)).unwrap_or(1),
            amount: cents(&line["amount_cents"])?,
            framework_version: text(&line["framework_version"])?,
            catalog_version,
            carried_from: line["carried_from"].as_str().and_then(Week::parse),
        });
    }
    Ok(out)
}

/// A sealed statement whose stored document still hashes to its digest; one that
/// does not is not served, and its id is logged. Every value shown comes from that
/// document: its columns serve the lists alone.
async fn sealed_book(
    state: &AppState,
    conn: &mut PgConnection,
    id: &str,
) -> ApiResult<Option<Book>> {
    let row = sqlx::query(
        "SELECT s.document, s.digest, p.paid_on
         FROM statement s LEFT JOIN statement_payment p ON p.statement_id = s.id
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let document: String = row.try_get("document")?;
    let digest: String = row.try_get("digest")?;
    let damaged = || {
        tracing::error!(
            statement_id = id,
            "a sealed statement does not hash to its digest or does not read"
        );
        Problem::internal()
    };
    if settle::digest(document.as_bytes()) != digest {
        return Err(damaged());
    }
    let parsed: Value = serde_json::from_str(&document).map_err(|_| damaged())?;
    let text = |key: &str| parsed[key].as_str().map(str::to_owned).ok_or_else(damaged);
    if text("id")? != id {
        return Err(damaged());
    }
    let sealed_at = OffsetDateTime::parse(
        &text("sealed_at")?,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|_| damaged())?;
    let week = parsed["week"]["id"]
        .as_str()
        .and_then(Week::parse)
        .ok_or_else(damaged)?;
    let total = parsed["total_cents"]
        .as_i64()
        .and_then(Cents::new)
        .ok_or_else(damaged)?;
    let due_on = Date::parse(&text("due_on")?).map_err(|_| damaged())?;
    let lines = lines_of(state, &parsed).await?;
    Ok(Some(Book {
        id: id.to_owned(),
        firm: text("firm")?,
        week,
        lines,
        total,
        seal_on: berlin_day(sealed_at),
        due_on,
        sealed: Some(Sealed {
            at: sealed_at,
            digest,
            kid: text("kid")?,
            development: parsed["development"].as_bool().ok_or_else(damaged)?,
            paid_on: row
                .try_get::<Option<time::Date>, _>("paid_on")?
                .map(domain_day),
        }),
    }))
}

/// An open statement of `firm` and `week`, computed; `None` without lines.
async fn draft_book(
    state: &AppState,
    conn: &mut PgConnection,
    firm: &str,
    week: Week,
    drafts: &BTreeMap<Week, Vec<(OwedItem, Option<Week>)>>,
) -> ApiResult<Option<Book>> {
    let Some(items) = drafts.get(&week).filter(|items| !items.is_empty()) else {
        return Ok(None);
    };
    let terms = fresh_terms(conn, items).await?;
    let firm_id = Id::parse(firm).map_err(|_| Problem::internal())?;
    let input = SettleInput {
        firm: firm_id,
        week,
        items: items.clone(),
        terms,
    };
    // A computation that is refused has no lines to show; Eingang says why.
    let Ok(statement) = settle::settle(&input) else {
        return Ok(None);
    };
    let (review, payment) = week_days(conn, firm, week).await?;
    let seal_on = settle::seal_on(week, review, |day| state.is_holiday(day));
    Ok(Some(Book {
        id: statement.id,
        firm: firm.to_owned(),
        week,
        total: statement.total,
        lines: statement.lines,
        seal_on,
        due_on: settle::due_on(seal_on, payment),
        sealed: None,
    }))
}

/// The statement of this id, sealed or open; `None` if there is neither.
async fn book(state: &AppState, conn: &mut PgConnection, id: &str) -> ApiResult<Option<Book>> {
    if let Some(book) = sealed_book(state, conn, id).await? {
        return Ok(Some(book));
    }
    let Some((firm, week)) = parse_id(id) else {
        return Ok(None);
    };
    if state.firm(&firm).is_none() {
        return Ok(None);
    }
    let drafts = drafts(state, conn, &firm).await?;
    draft_book(state, conn, &firm, week, &drafts).await
}

fn statement_state(state: &AppState, book: &Book) -> api::StatementState {
    Entry::of(state, book).code(state)
}

fn state_code(code: api::StatementState) -> &'static str {
    match code {
        api::StatementState::Open => "open",
        api::StatementState::Review => "review",
        api::StatementState::Sealed => "sealed",
        api::StatementState::Paid => "paid",
    }
}

fn money(cents: Cents) -> api::Money {
    api::Money {
        cents: cents.get(),
        text: cents.german(),
    }
}

fn week_view(week: Week) -> api::Week {
    api::Week {
        id: week.id(),
        label: week.label(),
        from: week.from().iso(),
        to: week.to().iso(),
    }
}

async fn objections_open(conn: &mut PgConnection, id: &str, firm: &str) -> ApiResult<u32> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM line_objection o WHERE o.statement_id = $1 AND o.firm = $2
           AND NOT EXISTS (SELECT 1 FROM objection_answer a WHERE a.objection_id = o.id)",
    )
    .bind(id)
    .bind(firm)
    .fetch_one(conn)
    .await?;
    Ok(u32::try_from(count).unwrap_or(0))
}

/// A statement as a list shows it.
struct Entry {
    id: String,
    firm: String,
    week: Week,
    line_count: u32,
    total: Cents,
    seal_on: Date,
    due_on: Date,
    sealed_at: Option<OffsetDateTime>,
    paid_on: Option<Date>,
    development: bool,
}

impl Entry {
    fn of(state: &AppState, book: &Book) -> Self {
        Self {
            id: book.id.clone(),
            firm: book.firm.clone(),
            week: book.week,
            line_count: u32::try_from(book.lines.len()).unwrap_or(u32::MAX),
            total: book.total,
            seal_on: book.seal_on,
            due_on: book.due_on,
            sealed_at: book.sealed.as_ref().map(|sealed| sealed.at),
            paid_on: book.sealed.as_ref().and_then(|sealed| sealed.paid_on),
            development: book
                .sealed
                .as_ref()
                .map_or(state.signer.is_development(), |sealed| sealed.development),
        }
    }

    fn code(&self, state: &AppState) -> api::StatementState {
        match (self.sealed_at, self.paid_on) {
            (Some(_), Some(_)) => api::StatementState::Paid,
            (Some(_), None) => api::StatementState::Sealed,
            (None, _) if state.today() <= self.week.to() => api::StatementState::Open,
            (None, _) => api::StatementState::Review,
        }
    }
}

async fn summary_of(
    state: &AppState,
    conn: &mut PgConnection,
    entry: &Entry,
) -> ApiResult<api::StatementSummary> {
    let code = entry.code(state);
    Ok(api::StatementSummary {
        id: entry.id.clone(),
        firm: entry.firm.clone(),
        firm_name: state.firm_name(&entry.firm),
        week: week_view(entry.week),
        state: code,
        state_label: explain::statement_state(state_code(code)).to_owned(),
        line_count: entry.line_count,
        total: money(entry.total),
        seal_on: entry.seal_on.iso(),
        sealed_at: entry.sealed_at.map(rfc3339),
        due_on: entry.due_on.iso(),
        paid_on: entry.paid_on.map(Date::iso),
        objections_open: objections_open(conn, &entry.id, &entry.firm).await?,
        development: entry.development,
    })
}

async fn summary(
    state: &AppState,
    conn: &mut PgConnection,
    book: &Book,
) -> ApiResult<api::StatementSummary> {
    summary_of(state, conn, &Entry::of(state, book)).await
}

async fn line_objections(
    conn: &mut PgConnection,
    book: &Book,
) -> ApiResult<Vec<api::LineObjection>> {
    let rows = sqlx::query(
        "SELECT o.id, o.statement_id, o.line_key, o.reason, o.note, o.created_at,
                a.text AS answer, a.created_at AS answered_at
         FROM line_objection o LEFT JOIN objection_answer a ON a.objection_id = o.id
         WHERE o.statement_id = $1 AND o.firm = $2 ORDER BY o.created_at, o.id",
    )
    .bind(&book.id)
    .bind(&book.firm)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let key: Option<String> = row.try_get("line_key")?;
            let reason: String = row.try_get("reason")?;
            let answer: Option<String> = row.try_get("answer")?;
            Ok(api::LineObjection {
                id: row.try_get("id")?,
                statement_id: row.try_get("statement_id")?,
                reference: key.as_ref().and_then(|key| {
                    book.lines
                        .iter()
                        .find(|line| &line.key == key)
                        .map(|line| line.reference.clone())
                }),
                line_key: key,
                reason: api::Label {
                    label: explain::line_objection_reason(&reason).to_owned(),
                    code: reason,
                },
                note: row.try_get("note")?,
                created_at: rfc3339(row.try_get("created_at")?),
                answer: answer
                    .map(|text| {
                        Ok::<_, sqlx::Error>(api::ObjectionAnswer {
                            text,
                            created_at: rfc3339(row.try_get("answered_at")?),
                        })
                    })
                    .transpose()?,
            })
        })
        .collect()
}

async fn statement_view(
    state: &AppState,
    conn: &mut PgConnection,
    book: &Book,
) -> ApiResult<api::Statement> {
    let summary = summary(state, conn, book).await?;
    let sentence = match &book.sealed {
        Some(sealed) => explain::statement_sealed(
            berlin_day(sealed.at),
            book.lines.len(),
            book.total,
            book.due_on,
            sealed.paid_on,
        ),
        None => explain::statement_open(book.lines.len(), book.total, book.seal_on),
    };
    Ok(api::Statement {
        summary,
        digest: book.sealed.as_ref().map(|sealed| sealed.digest.clone()),
        kid: book.sealed.as_ref().map(|sealed| sealed.kid.clone()),
        key_fingerprint: book
            .sealed
            .as_ref()
            .map(|sealed| fieldlink_core::keys::grouped(&sealed.kid)),
        notice: explain::statement_notice(&state.directory.auftraggeber.name),
        objections: line_objections(conn, book).await?,
        sentence,
    })
}

async fn objected_days(conn: &mut PgConnection, book: &Book) -> ApiResult<BTreeMap<String, Date>> {
    let rows = sqlx::query(
        "SELECT line_key, MIN(created_at) AS first FROM line_objection
         WHERE statement_id = $1 AND firm = $2 AND line_key IS NOT NULL GROUP BY line_key",
    )
    .bind(&book.id)
    .bind(&book.firm)
    .fetch_all(conn)
    .await?;
    let mut out = BTreeMap::new();
    for row in &rows {
        out.insert(
            row.try_get::<String, _>("line_key")?,
            berlin_day(row.try_get("first")?),
        );
    }
    Ok(out)
}

fn line_view(line: &Line, objected: &BTreeMap<String, Date>) -> ApiResult<api::StatementLine> {
    let (attempt, party) = match &line.cause {
        Cause::Accepted { .. } => (None, None),
        Cause::FailedVisit { attempt, party, .. } => (
            Some(*attempt),
            Some(api::Label {
                code: party.as_str().to_owned(),
                label: party.label().to_owned(),
            }),
        ),
    };
    Ok(api::StatementLine {
        key: line.key.clone(),
        job_id: Uuid::parse_str(&line.job_id).map_err(|_| Problem::internal())?,
        reference: line.reference.clone(),
        job_type: line.job_type.as_str().to_owned(),
        job_type_label: line.job_type_label.clone(),
        item: line.item.as_str().to_owned(),
        item_label: settle::item_label(&line.item),
        cause: api::LineCause {
            kind: if matches!(line.cause, Cause::Accepted { .. }) {
                api::LineKind::Accepted
            } else {
                api::LineKind::FailedVisit
            },
            on: line.cause.on().iso(),
            attempt,
            party,
            sentence: line.cause.sentence(),
        },
        unit: money(line.unit),
        quantity: line.quantity,
        amount: money(line.amount),
        framework_version: line.framework_version.clone(),
        catalog_version: line.catalog_version.clone(),
        carried_from: line.carried_from.map(week_view),
        objected_on: objected.get(&line.key).map(|day| day.iso()),
        why: line.why(),
    })
}

/// The open statements of `firm`, or of every firm, in `wanted` state if one is named:
/// one computation of the drafts per firm, newest week first.
async fn open_entries(
    state: &AppState,
    conn: &mut PgConnection,
    firm: Option<&str>,
    wanted: Option<&str>,
) -> ApiResult<Vec<Entry>> {
    let mut open = Vec::new();
    if wanted.is_some_and(|wanted| !matches!(wanted, "open" | "review")) {
        return Ok(open);
    }
    let firms: Vec<String> = match firm {
        Some(firm) => vec![firm.to_owned()],
        None => state
            .directory
            .frameworks
            .iter()
            .map(|framework| framework.firm.as_str().to_owned())
            .collect(),
    };
    for firm in firms {
        let drafts = drafts(state, conn, &firm).await?;
        for week in drafts.keys() {
            if let Some(book) = draft_book(state, conn, &firm, *week, &drafts).await? {
                let entry = Entry::of(state, &book);
                if wanted.is_none_or(|wanted| wanted == state_code(entry.code(state))) {
                    open.push(entry);
                }
            }
        }
    }
    open.sort_by(|a, b| b.week.cmp(&a.week).then_with(|| a.id.cmp(&b.id)));
    Ok(open)
}

/// A page of statements, newest week first: the sealed ones from their columns, paged
/// in SQL, and each firm's open ones from one computation of its drafts. `state`
/// narrows to `open`, `review`, `sealed` or `paid`; `page` is offset and limit, or
/// `None` for all. The total comes along.
#[allow(
    clippy::too_many_lines,
    reason = "the sealed window, then each entry's rank"
)]
async fn statement_page(
    state: &AppState,
    conn: &mut PgConnection,
    firm: Option<&str>,
    wanted: Option<&str>,
    page: Option<(usize, usize)>,
) -> ApiResult<(Vec<api::StatementSummary>, usize)> {
    let open = open_entries(state, conn, firm, wanted).await?;
    // Sealed ones only for `sealed`, `paid` or no state; `$2` is then that state.
    let sealed_state = match wanted {
        None => Some(None),
        Some(code @ ("sealed" | "paid")) => Some(Some(code)),
        Some(_) => None,
    };
    let mut sealed = Vec::new();
    let mut sealed_total = 0_usize;
    let mut skipped = 0_usize;
    if let Some(code) = sealed_state {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM statement s
             LEFT JOIN statement_payment p ON p.statement_id = s.id
             WHERE ($1::text IS NULL OR s.firm = $1)
               AND ($2::text IS NULL OR ($2 = 'paid') = (p.statement_id IS NOT NULL))",
        )
        .bind(firm)
        .bind(code)
        .fetch_one(&mut *conn)
        .await?;
        sealed_total = usize::try_from(count).unwrap_or(0);
        // A sealed row's rank is its index among the sealed plus the open ones before
        // it: the rows of ranks `offset..offset + limit` lie within these.
        let (from, take) = match page {
            Some((offset, limit)) => {
                let from = offset.saturating_sub(open.len());
                (from, offset.saturating_add(limit) - from)
            }
            None => (0, sealed_total),
        };
        skipped = from;
        let rows = sqlx::query(
            "SELECT s.id, s.firm, s.week_from, s.line_count, s.total_cents, s.sealed_at,
                    s.due_on, s.development, p.paid_on
             FROM statement s LEFT JOIN statement_payment p ON p.statement_id = s.id
             WHERE ($1::text IS NULL OR s.firm = $1)
               AND ($2::text IS NULL OR ($2 = 'paid') = (p.statement_id IS NOT NULL))
             ORDER BY s.week_from DESC, s.id OFFSET $3 LIMIT $4",
        )
        .bind(firm)
        .bind(code)
        .bind(i64::try_from(from).unwrap_or(i64::MAX))
        .bind(i64::try_from(take).unwrap_or(i64::MAX))
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            let sealed_at: OffsetDateTime = row.try_get("sealed_at")?;
            sealed.push(Entry {
                id: row.try_get("id")?,
                firm: row.try_get("firm")?,
                week: Week::of(domain_day(row.try_get("week_from")?)),
                line_count: u32::try_from(row.try_get::<i32, _>("line_count")?).unwrap_or(0),
                total: Cents::new(row.try_get("total_cents")?).ok_or_else(Problem::internal)?,
                seal_on: berlin_day(sealed_at),
                due_on: domain_day(row.try_get("due_on")?),
                sealed_at: Some(sealed_at),
                paid_on: row
                    .try_get::<Option<time::Date>, _>("paid_on")?
                    .map(domain_day),
                development: row.try_get("development")?,
            });
        }
    }
    let total = sealed_total + open.len();
    let before = |a: &Entry, b: &Entry| a.week > b.week || (a.week == b.week && a.id < b.id);
    let mut placed: Vec<(usize, &Entry)> = Vec::with_capacity(sealed.len() + open.len());
    for (n, entry) in sealed.iter().enumerate() {
        let open_before = open.iter().filter(|other| before(other, entry)).count();
        placed.push((skipped + n + open_before, entry));
    }
    for entry in &open {
        let open_before = open.iter().filter(|other| before(other, entry)).count();
        let sealed_before: i64 = match sealed_state {
            Some(code) => {
                sqlx::query_scalar(
                    "SELECT COUNT(*) FROM statement s
                     LEFT JOIN statement_payment p ON p.statement_id = s.id
                     WHERE ($1::text IS NULL OR s.firm = $1)
                       AND ($2::text IS NULL OR ($2 = 'paid') = (p.statement_id IS NOT NULL))
                       AND (s.week_from > $3 OR (s.week_from = $3 AND s.id < $4))",
                )
                .bind(firm)
                .bind(code)
                .bind(sql_date(entry.week.from()))
                .bind(&entry.id)
                .fetch_one(&mut *conn)
                .await?
            }
            None => 0,
        };
        placed.push((
            usize::try_from(sealed_before).unwrap_or(0) + open_before,
            entry,
        ));
    }
    placed.sort_by_key(|(rank, _)| *rank);
    let (offset, limit) = page.unwrap_or((0, usize::MAX));
    let mut items = Vec::new();
    for (rank, entry) in placed {
        if rank >= offset && rank < offset.saturating_add(limit) {
            items.push(summary_of(state, conn, entry).await?);
        }
    }
    Ok((items, total))
}

fn offset_of(cursor: Option<&str>) -> ApiResult<usize> {
    match cursor {
        None => Ok(0),
        Some(cursor) => cursor
            .parse()
            .map_err(|_| Problem::invalid(explain::unreadable_query())),
    }
}

/// Lists the statements: open drafts and sealed ones, newest week first.
#[utoipa::path(
    get, path = "/api/v1/statements", operation_id = "statements_list", tag = "statements",
    params(api::StatementQuery),
    responses(
        (status = 200, description = "A page of statements.", body = api::StatementList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statements_list(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiQuery(query): ApiQuery<api::StatementQuery>,
) -> ApiResult<Json<api::StatementList>> {
    let limit = usize::try_from(query.limit.unwrap_or(50)).unwrap_or(0);
    if !(1..=200).contains(&limit) {
        return Err(Problem::invalid(explain::unreadable_query()));
    }
    let offset = offset_of(query.cursor.as_deref())?;
    let mut conn = state.pool.acquire().await?;
    let (items, total) = statement_page(
        &state,
        &mut conn,
        query.firm.as_deref(),
        query.state.as_deref(),
        Some((offset, limit)),
    )
    .await?;
    let next_cursor = (offset + items.len() < total).then(|| (offset + items.len()).to_string());
    Ok(Json(api::StatementList { items, next_cursor }))
}

/// Reads a statement with its facts, notice and the firm's objections.
#[utoipa::path(
    get, path = "/api/v1/statements/{id}", operation_id = "statement_read", tag = "statements",
    params(("id" = String, Path, description = "The statement: `{firm}-{yyyy}-w{ww}`.")),
    responses(
        (status = 200, description = "The statement. `not-found` for an id that is neither sealed nor an open statement with lines.", body = api::Statement),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statement_read(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Json<api::Statement>> {
    let mut conn = state.pool.acquire().await?;
    let book = book(&state, &mut conn, &id)
        .await?
        .ok_or_else(Problem::not_found)?;
    Ok(Json(statement_view(&state, &mut conn, &book).await?))
}

fn page_of_lines(
    book: &Book,
    objected: &BTreeMap<String, Date>,
    query: &api::LinesQuery,
) -> ApiResult<api::StatementLines> {
    let limit = usize::try_from(query.limit.unwrap_or(100)).unwrap_or(0);
    if !(1..=500).contains(&limit) {
        return Err(Problem::invalid(explain::page_too_large()));
    }
    let offset = offset_of(query.cursor.as_deref())?;
    let items = book
        .lines
        .iter()
        .skip(offset)
        .take(limit)
        .map(|line| line_view(line, objected))
        .collect::<ApiResult<Vec<_>>>()?;
    let next = offset + items.len();
    Ok(api::StatementLines {
        next_cursor: (next < book.lines.len()).then(|| next.to_string()),
        items,
    })
}

/// Lists a statement's lines in its order, with their trace.
#[utoipa::path(
    get, path = "/api/v1/statements/{id}/lines", operation_id = "statement_lines", tag = "statements",
    params(("id" = String, Path, description = "The statement."), api::LinesQuery),
    responses(
        (status = 200, description = "A page of lines.", body = api::StatementLines),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statement_lines(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    axum::extract::Path(id): axum::extract::Path<String>,
    ApiQuery(query): ApiQuery<api::LinesQuery>,
) -> ApiResult<Json<api::StatementLines>> {
    let mut conn = state.pool.acquire().await?;
    let book = book(&state, &mut conn, &id)
        .await?
        .ok_or_else(Problem::not_found)?;
    let objected = objected_days(&mut conn, &book).await?;
    Ok(Json(page_of_lines(&book, &objected, &query)?))
}

/// Downloads a statement's lines as CSV.
#[utoipa::path(
    get, path = "/api/v1/statements/{id}/csv", operation_id = "statement_csv", tag = "statements",
    params(("id" = String, Path, description = "The statement.")),
    responses(
        (status = 200, description = "UTF-8 with BOM, `;`, CRLF, a decimal comma; every text cell quoted, a cell that begins like a formula prefixed with an apostrophe. An attachment `abrechnung-{id}.csv`.", body = String, content_type = "text/csv"),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statement_csv(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let book = book(&state, &mut conn, &id)
        .await?
        .ok_or_else(Problem::not_found)?;
    let objected = objected_days(&mut conn, &book).await?;
    let statement = settle::Statement {
        id: book.id.clone(),
        firm: Id::parse(&book.firm).map_err(|_| Problem::internal())?,
        week: book.week,
        count: book.lines.len(),
        total: book.total,
        lines: book.lines,
    };
    let text = settle::csv(&statement, &objected);
    let mut response = text.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    // The id holds only the firm's id and the week, both of a closed alphabet.
    if let Ok(value) = HeaderValue::from_str(&format!(
        "attachment; filename=\"abrechnung-{}.csv\"",
        statement.id
    )) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

fn role_actor(role: Role) -> &'static str {
    if role == Role::System {
        "system"
    } else {
        "coordinator"
    }
}

/// Records the day a sealed statement was paid.
#[utoipa::path(
    post, path = "/api/v1/statements/{id}/paid", operation_id = "statement_paid", tag = "statements",
    params(("id" = String, Path, description = "The statement.")),
    request_body = api::PaidInput,
    responses(
        (status = 200, description = "The statement with its paid day; the same day again answers the same. `wrong-state` for a statement that is not sealed or has another paid day; `invalid-input` with `/paid_on` `before-sealing` or `in-the-future`.", body = api::Statement),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statement_paid(
    State(state): State<AppState>,
    CoordinatorOrSystem(role): CoordinatorOrSystem,
    Credential(credential): Credential,
    by: Command,
    axum::extract::Path(id): axum::extract::Path<String>,
    ApiJson(request): ApiJson<api::PaidInput>,
) -> ApiResult<Json<api::Statement>> {
    let fault = |code: &str, sentence: String| {
        Problem::invalid(explain::paid_refused()).faults(vec![Fault {
            field: "/paid_on".to_owned(),
            code: code.to_owned(),
            sentence,
        }])
    };
    let paid_on =
        Date::parse(&request.paid_on).map_err(|_| fault("invalid-date", explain::not_a_day()))?;
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(statement_lock("paid", &id))
        .execute(&mut *tx)
        .await?;
    let sealed = sealed_book(&state, &mut tx, &id).await?;
    let Some(Book {
        firm,
        sealed: Some(sealed),
        ..
    }) = sealed
    else {
        drop(tx);
        let mut conn = state.pool.acquire().await?;
        return Err(match book(&state, &mut conn, &id).await? {
            Some(_) => Problem::new(ProblemCode::WrongState, explain::statement_not_sealed()),
            None => Problem::not_found(),
        });
    };
    // The seal time of the signed document, which its digest holds.
    let sealed_on = berlin_day(sealed.at);
    if let Some(paid) = sealed.paid_on {
        if paid != paid_on {
            return Err(Problem::new(
                ProblemCode::WrongState,
                explain::paid_already(paid),
            ));
        }
    } else {
        if paid_on < sealed_on {
            return Err(fault(
                "before-sealing",
                explain::paid_before_sealing(sealed_on),
            ));
        }
        if paid_on > state.today() {
            return Err(fault("in-the-future", explain::paid_in_future()));
        }
        let now = state.clock.now();
        sqlx::query(
            "INSERT INTO statement_payment (statement_id, paid_on, actor, credential, recorded_at,
                                            operator_id, operator_name)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(&id)
        .bind(sql_date(paid_on))
        .bind(role_actor(role))
        .bind(&credential)
        .bind(now)
        .bind(by.actor.operator().map(|operator| &operator.id))
        .bind(by.actor.operator().map(|operator| &operator.name))
        .execute(&mut *tx)
        .await?;
        let event = NewEvent {
            job_id: None,
            kind: kinds::STATEMENT_PAID,
            subject: id.clone(),
            data: json!({ "statement_id": id, "firm": firm, "paid_on": paid_on.iso() }),
        };
        events::append(&mut tx, &state.source(), now, &by, &[event]).await?;
    }
    tx.commit().await?;
    crate::delivery::wake(&state);
    let mut conn = state.pool.acquire().await?;
    let book = book(&state, &mut conn, &id)
        .await?
        .ok_or_else(Problem::internal)?;
    Ok(Json(statement_view(&state, &mut conn, &book).await?))
}

/// Answers a firm's objection, once.
#[utoipa::path(
    post, path = "/api/v1/statements/{id}/objections/{objection_id}/answer", operation_id = "statement_objection_answer", tag = "statements",
    params(("id" = String, Path, description = "The statement."), ("objection_id" = Uuid, Path, description = "The objection.")),
    request_body = api::AnswerInput,
    responses(
        (status = 200, description = "The objection with its answer. `wrong-state` when it is answered.", body = api::LineObjection),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn statement_objection_answer(
    State(state): State<AppState>,
    _: Coordinator,
    Credential(credential): Credential,
    by: Command,
    axum::extract::Path((id, objection)): axum::extract::Path<(String, String)>,
    ApiJson(request): ApiJson<api::AnswerInput>,
) -> ApiResult<Json<api::LineObjection>> {
    let objection = Uuid::parse_str(&objection).map_err(|_| Problem::not_found())?;
    let text = request.text.trim();
    if text.is_empty() || text.chars().count() > MAX_ANSWER_CHARS {
        return Err(
            Problem::invalid(explain::answer_invalid()).faults(vec![Fault {
                field: "/text".to_owned(),
                code: if text.is_empty() {
                    "missing"
                } else {
                    "too-long"
                }
                .to_owned(),
                sentence: explain::answer_invalid(),
            }]),
        );
    }
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(statement_lock("answer", &objection.to_string()))
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query("SELECT firm FROM line_objection WHERE id = $1 AND statement_id = $2")
        .bind(objection)
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Problem::not_found)?;
    let firm: String = row.try_get("firm")?;
    let answered: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM objection_answer WHERE objection_id = $1)",
    )
    .bind(objection)
    .fetch_one(&mut *tx)
    .await?;
    if answered {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::answered_already(),
        ));
    }
    sqlx::query(
        "INSERT INTO objection_answer (objection_id, text, actor, credential, created_at,
                                       operator_id, operator_name)
         VALUES ($1, $2, 'coordinator', $3, $4, $5, $6)",
    )
    .bind(objection)
    .bind(text)
    .bind(&credential)
    .bind(state.clock.now())
    .bind(by.actor.operator().map(|operator| &operator.id))
    .bind(by.actor.operator().map(|operator| &operator.name))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut conn = state.pool.acquire().await?;
    let book = match book(&state, &mut conn, &id).await? {
        Some(book) => book,
        None => Book {
            id: id.clone(),
            firm,
            week: parse_id(&id).map_or_else(|| Week::of(state.today()), |(_, week)| week),
            lines: Vec::new(),
            total: Cents::ZERO,
            seal_on: state.today(),
            due_on: state.today(),
            sealed: None,
        },
    };
    let all = line_objections(&mut conn, &book).await?;
    all.into_iter()
        .find(|item| item.id == objection)
        .map(Json)
        .ok_or_else(Problem::internal)
}

// ── The firm's statements ────────────────────────────────────────────────────

async fn firm_book(
    state: &AppState,
    conn: &mut PgConnection,
    firm: &str,
    id: &str,
) -> ApiResult<Book> {
    // Another firm's statement answers exactly as one that does not exist.
    match book(state, conn, id).await? {
        Some(book) if book.firm == firm => Ok(book),
        _ => Err(Problem::not_found()),
    }
}

/// Lists the firm's statements, newest week first.
#[utoipa::path(
    get, path = "/api/v1/firm/statements", operation_id = "firm_statements", tag = "firm",
    responses(
        (status = 200, description = "The firm's statements, open and sealed.", body = api::FirmStatementList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_statements(
    State(state): State<AppState>,
    office: FirmOffice,
) -> ApiResult<Json<api::FirmStatementList>> {
    let mut conn = state.pool.acquire().await?;
    let (items, _) = statement_page(&state, &mut conn, Some(&office.firm), None, None).await?;
    Ok(Json(api::FirmStatementList { items }))
}

/// Reads one of the firm's statements.
#[utoipa::path(
    get, path = "/api/v1/firm/statements/{id}", operation_id = "firm_statement", tag = "firm",
    params(("id" = String, Path, description = "The statement.")),
    responses(
        (status = 200, description = "The statement; another firm's answers as unknown.", body = api::Statement),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_statement(
    State(state): State<AppState>,
    office: FirmOffice,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<Json<api::Statement>> {
    let mut conn = state.pool.acquire().await?;
    let book = firm_book(&state, &mut conn, &office.firm, &id).await?;
    Ok(Json(statement_view(&state, &mut conn, &book).await?))
}

/// Lists the lines of one of the firm's statements.
#[utoipa::path(
    get, path = "/api/v1/firm/statements/{id}/lines", operation_id = "firm_statement_lines", tag = "firm",
    params(("id" = String, Path, description = "The statement."), api::LinesQuery),
    responses(
        (status = 200, description = "A page of lines.", body = api::StatementLines),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn firm_statement_lines(
    State(state): State<AppState>,
    office: FirmOffice,
    axum::extract::Path(id): axum::extract::Path<String>,
    ApiQuery(query): ApiQuery<api::LinesQuery>,
) -> ApiResult<Json<api::StatementLines>> {
    let mut conn = state.pool.acquire().await?;
    let book = firm_book(&state, &mut conn, &office.firm, &id).await?;
    let objected = objected_days(&mut conn, &book).await?;
    Ok(Json(page_of_lines(&book, &objected, &query)?))
}

/// An advisory lock of one statement's rows of `what`: insert-only tables cannot be
/// locked by row for the runtime role, which may not update them.
fn statement_lock(what: &str, id: &str) -> i64 {
    let digest = fieldlink_service::auth::digest(&format!("{what}:{id}"));
    i64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Objects to a line of one of the firm's statements, or to the statement for a
/// missing line, before or after sealing.
#[utoipa::path(
    post, path = "/api/v1/firm/statements/{id}/objections", operation_id = "firm_statement_objection", tag = "firm",
    params(("id" = String, Path, description = "The statement.")),
    request_body = api::LineObjectionInput,
    responses(
        (status = 201, description = "The objection, kept with the statement and outside its signed document. `invalid-input` with `/reason` `not-a-reason`, `/line_key` `unknown-line`, `/note` `missing` or `too-long`; `limit` beyond 20 objections of the firm on this statement.", body = api::LineObjection),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
#[allow(
    clippy::too_many_lines,
    reason = "the checks in the order they answer, then one transaction"
)]
pub async fn firm_statement_objection(
    State(state): State<AppState>,
    office: FirmOffice,
    by: Command,
    axum::extract::Path(id): axum::extract::Path<String>,
    ApiJson(request): ApiJson<api::LineObjectionInput>,
) -> ApiResult<(StatusCode, Json<api::LineObjection>)> {
    let mut conn = state.pool.acquire().await?;
    let book = firm_book(&state, &mut conn, &office.firm, &id).await?;
    drop(conn);
    let mut faults = Vec::new();
    let reason = request.reason.as_str();
    let known = ["price-wrong", "party-wrong", "missing-line", "other"].contains(&reason);
    if !known {
        faults.push(Fault {
            field: "/reason".to_owned(),
            code: "not-a-reason".to_owned(),
            sentence: explain::line_objection_not_a_reason(),
        });
    }
    let line = match (&request.line_key, reason) {
        (None, "missing-line") => None,
        (Some(key), r) if r != "missing-line" => {
            let found = book.lines.iter().find(|line| &line.key == key);
            if found.is_none() {
                faults.push(Fault {
                    field: "/line_key".to_owned(),
                    code: "unknown-line".to_owned(),
                    sentence: explain::unknown_line(),
                });
            }
            found
        }
        _ => {
            if known {
                faults.push(Fault {
                    field: "/line_key".to_owned(),
                    code: "unknown-line".to_owned(),
                    sentence: explain::unknown_line(),
                });
            }
            None
        }
    };
    let note = request
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    match note {
        None if matches!(reason, "missing-line" | "other") => faults.push(Fault {
            field: "/note".to_owned(),
            code: "missing".to_owned(),
            sentence: explain::line_objection_note_needed(),
        }),
        Some(note) if note.chars().count() > MAX_OBJECTION_NOTE_CHARS => faults.push(Fault {
            field: "/note".to_owned(),
            code: "too-long".to_owned(),
            sentence: explain::note_too_long(MAX_OBJECTION_NOTE_CHARS),
        }),
        _ => {}
    }
    if !faults.is_empty() {
        return Err(Problem::invalid(explain::line_objection_refused()).faults(faults));
    }
    let mut tx = tx::begin(&state.pool).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(statement_lock("line-objection", &id))
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM line_objection WHERE statement_id = $1 AND firm = $2",
    )
    .bind(&id)
    .bind(&office.firm)
    .fetch_one(&mut *tx)
    .await?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_LINE_OBJECTIONS {
        return Err(Problem::new(
            ProblemCode::Limit,
            explain::line_objection_limit(),
        ));
    }
    let now = state.clock.now();
    let objection = Uuid::now_v7();
    let job = line.and_then(|line| Uuid::parse_str(&line.job_id).ok());
    sqlx::query(
        "INSERT INTO line_objection (id, statement_id, firm, line_key, job_id, reason, note, actor,
                                     credential, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'firm', $8, $9)",
    )
    .bind(objection)
    .bind(&id)
    .bind(&office.firm)
    .bind(line.map(|line| line.key.as_str()))
    .bind(job)
    .bind(reason)
    .bind(note)
    .bind(office.link_id.to_string())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let detail = json!({
        "statement_id": id,
        "firm": office.firm,
        "week": book.week.id(),
        "reason": reason,
        "line_key": line.map(|line| line.key.as_str()),
    });
    crate::visits::flag(&mut tx, job, FlagKind::LineObjected, &detail, now).await?;
    if let Some(job) = job {
        let state_now: String =
            sqlx::query_scalar("SELECT state FROM job WHERE id = $1 FOR UPDATE")
                .bind(job)
                .fetch_one(&mut *tx)
                .await?;
        let job_state = JobState::parse(&state_now).ok_or_else(Problem::internal)?;
        crate::visits::history(
            &mut tx,
            job,
            now,
            job_state,
            HistoryCause::LineObjected,
            &json!({ "statement_id": id, "reason": reason }),
            &by,
        )
        .await?;
    }
    tx.commit().await?;
    tracing::info!(statement_id = %id, firm = %office.firm, reason, "a firm objected");
    let mut conn = state.pool.acquire().await?;
    let all = line_objections(&mut conn, &book).await?;
    let created = all
        .into_iter()
        .find(|item| item.id == objection)
        .ok_or_else(Problem::internal)?;
    Ok((StatusCode::CREATED, Json(created)))
}

// ── Sealing ──────────────────────────────────────────────────────────────────

/// The advisory lock of the seal pass.
const SEAL_LOCK: i64 = 0x0f1e_1d00_5ea1;

/// Seals `week` of `firm`, in the caller's transaction, if its computation holds:
/// the statement, its lines, document, digest and signature, each settled job, its
/// history, the event. A refused computation writes one Eingang row and seals nothing.
#[allow(
    clippy::too_many_lines,
    reason = "one transaction, from the computation to the event"
)]
async fn seal_week(
    state: &AppState,
    conn: &mut PgConnection,
    firm: &str,
    week: Week,
    items: &[(OwedItem, Option<Week>)],
) -> ApiResult<bool> {
    let terms = fresh_terms(conn, items).await?;
    let firm_id = Id::parse(firm).map_err(|_| Problem::internal())?;
    let input = SettleInput {
        firm: firm_id,
        week,
        items: items.to_vec(),
        terms,
    };
    let id = settle::statement_id(&input.firm, week);
    let statement = match settle::settle(&input) {
        Ok(statement) => statement,
        Err(error) => {
            // One unseen row per statement and reason: a seen one, or another reason,
            // is told again.
            let flagged: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM job_flag WHERE kind = 'statement-refused'
                                AND seen_at IS NULL
                                AND detail ->> 'statement_id' = $1
                                AND detail ->> 'code' = $2)",
            )
            .bind(&id)
            .bind(error.code.as_str())
            .fetch_one(&mut *conn)
            .await?;
            if !flagged {
                let detail = json!({
                    "statement_id": id,
                    "firm": firm,
                    "week": week.id(),
                    "code": error.code.as_str(),
                    "sentence": error.sentence,
                });
                crate::visits::flag(
                    conn,
                    None,
                    FlagKind::StatementRefused,
                    &detail,
                    state.clock.now(),
                )
                .await?;
            }
            tracing::warn!(statement_id = %id, code = error.code.as_str(), "a statement could not be computed");
            return Ok(false);
        }
    };
    let now = state.clock.now();
    let today = state.today();
    let (_, payment) = week_days(conn, firm, week).await?;
    let due = settle::due_on(today, payment);
    let sealing = Sealing {
        sealed_at: rfc3339(now),
        due_on: due,
        development: state.signer.is_development(),
        kid: state.signer.kid().to_owned(),
    };
    let document = settle::document(&statement, &sealing);
    let digest = settle::digest(document.as_bytes());
    let signature = base64url::encode(&state.signer.sign(&settle::signed_message(&document)));
    sqlx::query(
        "INSERT INTO statement (id, firm, week_from, week_to, line_count, total_cents, sealed_at,
                                due_on, document, digest, signature, kid, development, actor)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 'pass')",
    )
    .bind(&statement.id)
    .bind(firm)
    .bind(sql_date(week.from()))
    .bind(sql_date(week.to()))
    .bind(i32::try_from(statement.count).unwrap_or(i32::MAX))
    .bind(statement.total.get())
    .bind(now)
    .bind(sql_date(due))
    .bind(&document)
    .bind(&digest)
    .bind(&signature)
    .bind(state.signer.kid())
    .bind(state.signer.is_development())
    .execute(&mut *conn)
    .await?;
    // Sealed: what the Eingang said of its refusal is done.
    sqlx::query(
        "UPDATE job_flag SET seen_at = $2
         WHERE kind = 'statement-refused' AND seen_at IS NULL AND detail ->> 'statement_id' = $1",
    )
    .bind(&statement.id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    // One statement for every line: a week may hold thousands.
    let mut keys = Vec::with_capacity(statement.lines.len());
    let mut jobs = Vec::with_capacity(statement.lines.len());
    let mut visits = Vec::with_capacity(statement.lines.len());
    let mut items = Vec::with_capacity(statement.lines.len());
    let mut days = Vec::with_capacity(statement.lines.len());
    let mut units = Vec::with_capacity(statement.lines.len());
    let mut quantities = Vec::with_capacity(statement.lines.len());
    let mut amounts = Vec::with_capacity(statement.lines.len());
    let mut causes = Vec::with_capacity(statement.lines.len());
    let mut frameworks = Vec::with_capacity(statement.lines.len());
    let mut catalogs = Vec::with_capacity(statement.lines.len());
    let mut carried = Vec::with_capacity(statement.lines.len());
    let mut settled = Vec::new();
    for line in &statement.lines {
        let job = Uuid::parse_str(&line.job_id).map_err(|_| Problem::internal())?;
        let visit = line
            .visit_id
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|_| Problem::internal())?;
        keys.push(line.key.clone());
        jobs.push(job);
        visits.push(visit);
        items.push(line.item.as_str().to_owned());
        days.push(sql_date(line.cause.on()));
        units.push(line.unit.get());
        quantities.push(i32::try_from(line.quantity).unwrap_or(1));
        amounts.push(line.amount.get());
        causes.push(serde_json::to_value(&line.cause).map_err(|_| Problem::internal())?);
        frameworks.push(line.framework_version.clone());
        catalogs.push(line.catalog_version.clone());
        carried.push(line.carried_from.map(Week::id));
        if matches!(line.cause, Cause::Accepted { .. }) {
            settled.push(job);
        }
    }
    sqlx::query(
        "INSERT INTO statement_line (key, statement_id, job_id, visit_id, item, on_day,
                                     unit_cents, quantity, amount_cents, cause,
                                     framework_version, catalog_version, carried_from, actor,
                                     recorded_at)
         SELECT u.key, $1, u.job_id, u.visit_id, u.item, u.on_day, u.unit_cents, u.quantity,
                u.amount_cents, u.cause, u.framework_version, u.catalog_version, u.carried_from,
                'pass', $14
         FROM UNNEST($2::text[], $3::uuid[], $4::uuid[], $5::text[], $6::date[], $7::bigint[],
                     $8::int[], $9::bigint[], $10::jsonb[], $11::text[], $12::text[],
                     $13::text[])
              AS u(key, job_id, visit_id, item, on_day, unit_cents, quantity, amount_cents,
                   cause, framework_version, catalog_version, carried_from)",
    )
    .bind(&statement.id)
    .bind(&keys)
    .bind(&jobs)
    .bind(&visits)
    .bind(&items)
    .bind(&days)
    .bind(&units)
    .bind(&quantities)
    .bind(&amounts)
    .bind(&causes)
    .bind(&frameworks)
    .bind(&catalogs)
    .bind(&carried)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    settled.sort();
    let rows = sqlx::query(
        "SELECT id, reference, state FROM job WHERE id = ANY($1) AND state = 'accepted'
         ORDER BY id FOR UPDATE",
    )
    .bind(&settled)
    .fetch_all(&mut *conn)
    .await?;
    let moving = rows
        .iter()
        .map(|row| {
            Ok(Moving {
                id: row.try_get("id")?,
                reference: row.try_get("reference")?,
                from: JobState::Accepted,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let detail = json!({ "statement_id": statement.id });
    let pass = Command::pass();
    let change = Change {
        to: JobState::Settled,
        cause: HistoryCause::Settled,
        detail: &detail,
        by: &pass,
    };
    move_jobs(conn, state, now, &moving, &change, None).await?;
    let event = NewEvent {
        job_id: None,
        kind: kinds::STATEMENT_SEALED,
        subject: statement.id.clone(),
        data: json!({
            "statement_id": statement.id,
            "firm": firm,
            "week": { "id": week.id(), "from": week.from().iso(), "to": week.to().iso() },
            "line_count": statement.count,
            "sealed_at": rfc3339(now),
            "due_on": due.iso(),
            "digest": digest,
            "href": format!("{}/api/v1/statements/{}", state.config.public_url, statement.id),
            "development": state.signer.is_development(),
        }),
    };
    events::append(conn, &state.source(), now, &pass, &[event]).await?;
    tracing::info!(statement_id = %statement.id, lines = statement.count, "statement sealed");
    Ok(true)
}

/// The pass that seals every week whose review days have ended: never early, whatever
/// anybody did or objected; a week whose computation is refused is tried again on the
/// next pass. One transaction per statement.
pub async fn seal(state: &AppState) -> ApiResult<u64> {
    let today = state.today();
    let mut sealed = 0;
    let firms: Vec<String> = state
        .directory
        .frameworks
        .iter()
        .map(|framework| framework.firm.as_str().to_owned())
        .collect();
    for firm in firms {
        let mut refused = BTreeSet::new();
        loop {
            let mut tx = tx::begin(&state.pool).await?;
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(SEAL_LOCK)
                .execute(&mut *tx)
                .await?;
            let drafts = drafts(state, &mut tx, &firm).await?;
            let mut due = None;
            for (week, items) in &drafts {
                if refused.contains(week) || items.is_empty() {
                    continue;
                }
                let (review, _) = week_days(&mut tx, &firm, *week).await?;
                if today >= settle::seal_on(*week, review, |day| state.is_holiday(day)) {
                    due = Some((*week, items.clone()));
                    break;
                }
            }
            let Some((week, items)) = due else {
                tx.commit().await?;
                break;
            };
            if seal_week(state, &mut tx, &firm, week, &items).await? {
                sealed += 1;
            } else {
                refused.insert(week);
            }
            tx.commit().await?;
        }
    }
    if sealed > 0 {
        crate::delivery::wake(state);
    }
    Ok(sealed)
}

/// The statement holding a job's accepted line, for its record: its id, week, state,
/// sealing, digest, key and days. A sealed one is checked against its digest.
pub async fn record_statement(
    state: &AppState,
    conn: &mut PgConnection,
    line: &settle::MoneyLine,
) -> ApiResult<Option<fieldlink_core::record::StatementRef>> {
    let Some(id) = &line.statement_id else {
        return Ok(None);
    };
    let book = book(state, conn, id).await?;
    let Some(book) = book else {
        return Ok(None);
    };
    let code = statement_state(state, &book);
    let code_text = state_code(code);
    Ok(Some(fieldlink_core::record::StatementRef {
        id: book.id.clone(),
        week: book.week,
        state: fieldlink_core::record::Coded::new(code_text, explain::statement_state(code_text)),
        sealed_at: book.sealed.as_ref().map(|sealed| rfc3339(sealed.at)),
        digest: book.sealed.as_ref().map(|sealed| sealed.digest.clone()),
        kid: book.sealed.as_ref().map(|sealed| sealed.kid.clone()),
        due_on: book.due_on,
        paid_on: book.sealed.as_ref().and_then(|sealed| sealed.paid_on),
    }))
}

/// `statement-line.json` of a bundle: the job's lines and its statement's id, digest
/// and signature once sealed. A sealed statement whose document no longer hashes to
/// its digest enters no bundle.
pub async fn line_file(
    state: &AppState,
    conn: &mut PgConnection,
    lines: &[settle::MoneyLine],
) -> ApiResult<Value> {
    let mut statement = Value::Null;
    if let Some(id) = lines.iter().find_map(|line| line.statement_id.as_ref()) {
        sealed_book(state, conn, id).await?;
        let row = sqlx::query(
            "SELECT id, digest, signature, kid, development FROM statement WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = row {
            statement = json!({
                "id": row.try_get::<String, _>("id")?,
                "digest": row.try_get::<String, _>("digest")?,
                "signature": row.try_get::<String, _>("signature")?,
                "kid": row.try_get::<String, _>("kid")?,
                "development": row.try_get::<bool, _>("development")?,
            });
        }
    }
    let lines = serde_json::to_value(lines).map_err(|_| Problem::internal())?;
    Ok(json!({ "lines": lines, "statement": statement }))
}
