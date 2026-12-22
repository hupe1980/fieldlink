//! The record: one job's three answers — allowed, done, owed — with their evidence, as
//! data and as a static page.
//!
//! Built from stored facts and an instant only, so equal facts give equal bytes. The
//! input has no field for the customer: what the record cannot hold, it cannot leak.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::date::Date;
use crate::explain;
use crate::keys;
use crate::settle::{LineState, MoneyLine};
use crate::week::Week;

/// A code with its German label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coded {
    /// The stable code.
    pub code: String,
    /// The German label.
    pub label: String,
}

impl Coded {
    /// A code and its label.
    pub fn new(code: &str, label: &str) -> Self {
        Self {
            code: code.to_owned(),
            label: label.to_owned(),
        }
    }
}

/// The job a record is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordJob {
    /// The job's id.
    pub id: String,
    /// The client's reference.
    pub reference: String,
    /// The job type.
    pub job_type: String,
    /// The job type's German name.
    pub job_type_label: String,
    /// The job's catalogue version.
    pub catalog_version: String,
    /// The firm.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The job's state.
    pub state: Coded,
}

/// A completion notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// The notice.
    pub id: String,
    /// The submitted visit.
    pub visit_id: String,
    /// The instant of submission, RFC 3339.
    pub submitted_at: String,
    /// The acceptance date.
    pub accept_by: Date,
    /// The firm.
    pub firm: String,
    /// The firm's name.
    pub firm_name: String,
    /// The notice's sentence.
    pub sentence: String,
}

/// The acceptance of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Acceptance {
    /// The acceptance date.
    pub accepted_on: Date,
    /// How: `lapsed`, `person` or `system`.
    pub how: Coded,
    /// The defects reserved.
    pub reserved: Vec<Coded>,
    /// `pass`, `coordinator` or `system`.
    pub by: String,
    /// When it was recorded, RFC 3339.
    pub recorded_at: String,
}

/// An objection that returned the job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Objection {
    /// The objection.
    pub id: String,
    /// The notice it ended.
    pub notice_id: String,
    /// When, RFC 3339.
    pub created_at: String,
    /// The defects.
    pub defects: Vec<Coded>,
    /// What a person wrote to it.
    pub note: Option<String>,
    /// `coordinator` or `system`.
    pub by: String,
}

/// A result document of a submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResultEntry {
    /// The document's shape.
    pub shape: String,
    /// `sha256:` and 64 hex digits over the stored bytes.
    pub digest: String,
    /// Its address.
    pub href: String,
    /// When it was stored, RFC 3339.
    pub created_at: String,
    /// The visit that produced it.
    pub visit_id: String,
}

/// A reason a person is asked to look at a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mark {
    /// `photo-kept` or `sample`.
    pub kind: String,
    /// The German label.
    pub label: String,
    /// The keep reason's text.
    pub detail: Option<String>,
    /// Whether a person marked it seen.
    pub seen: bool,
}

/// The statement holding the job's line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatementRef {
    /// The statement.
    pub id: String,
    /// Its week.
    pub week: Week,
    /// Its state.
    pub state: Coded,
    /// When it was sealed, RFC 3339.
    pub sealed_at: Option<String>,
    /// The digest of its document.
    pub digest: Option<String>,
    /// The fingerprint of the key that signed it.
    pub kid: Option<String>,
    /// Its due day.
    pub due_on: Date,
    /// Its paid day.
    pub paid_on: Option<Date>,
}

/// A visit as the service stored it.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordVisit {
    /// The visit.
    pub visit_id: String,
    /// Which visit of the job, from 1.
    pub attempt: u32,
    /// Its Berlin day.
    pub day: Date,
    /// `open`, `submitted`, `failed` or `abandoned`.
    pub state: String,
    /// The firm's name.
    pub firm_name: String,
    /// The person's name; none while open.
    pub person_name: Option<String>,
    /// „Darf er?" for firm and person as decided at submission or failure.
    pub eligibility: Option<Value>,
    /// The Nachweis records the decision was held against.
    pub nachweise: Vec<Value>,
    /// The visit as the interface shows it.
    pub view: Value,
    /// The label of a failed visit's outcome.
    pub outcome_label: Option<String>,
}

/// Everything a record is built from.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordInput {
    /// The job.
    pub job: RecordJob,
    /// The instant the record states, RFC 3339 UTC.
    pub as_of: String,
    /// The Berlin day of `as_of`.
    pub today: Date,
    /// The visits, in order.
    pub visits: Vec<RecordVisit>,
    /// The notices, oldest first.
    pub notices: Vec<Notice>,
    /// The acceptance.
    pub acceptance: Option<Acceptance>,
    /// The objections, oldest first.
    pub objections: Vec<Objection>,
    /// The results, oldest first.
    pub results: Vec<ResultEntry>,
    /// The marks.
    pub marks: Vec<Mark>,
    /// The money lines.
    pub lines: Vec<MoneyLine>,
    /// The statement holding the accepted line.
    pub statement: Option<StatementRef>,
    /// The fingerprint of the deployment's signing key.
    pub kid: String,
    /// Whether that key is the development key.
    pub development: bool,
}

/// Who reads the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The Auftraggeber: everything.
    Client,
    /// The firm: no marks.
    Firm,
    /// The bundle: marks kept, every note a person typed left out.
    Bundle,
}

/// `yes`, `no` or `open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Answered yes.
    Yes,
    /// Answered no.
    No,
    /// Not answered yet; `until` says when it will be.
    Open,
}

/// One of the three answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The state.
    pub state: State,
    /// One German sentence.
    pub sentence: String,
    /// The day that will answer an open answer.
    pub until: Option<Date>,
}

/// The three answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answers {
    /// „Durfte er?"
    pub allowed: Answer,
    /// „Erledigt?"
    pub done: Answer,
    /// „Was ist geschuldet?"
    pub owed: Answer,
}

/// A visit under „Durfte er?".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AllowedVisit {
    /// The visit.
    pub visit_id: String,
    /// Which visit, from 1.
    pub attempt: u32,
    /// Its day.
    pub day: Date,
    /// The person.
    pub person_name: String,
    /// The decision for firm and person.
    pub eligibility: Value,
    /// The records it was held against.
    pub nachweise: Vec<Value>,
}

/// „Durfte er?"'s evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Allowed {
    /// The submitted and failed visits.
    pub visits: Vec<AllowedVisit>,
}

/// „Erledigt?"'s evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Done {
    /// The visits as the interface shows them.
    pub visits: Vec<Value>,
    /// The notices.
    pub notices: Vec<Notice>,
    /// The acceptance.
    pub acceptance: Option<Acceptance>,
    /// The objections.
    pub objections: Vec<Objection>,
    /// The results.
    pub results: Vec<ResultEntry>,
    /// The marks; empty for the firm.
    pub marks: Vec<Mark>,
}

/// „Was ist geschuldet?"'s evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Owed {
    /// The money lines.
    pub lines: Vec<MoneyLine>,
    /// The statement of the accepted line.
    pub statement: Option<StatementRef>,
}

/// The signing key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyView {
    /// The fingerprint.
    pub kid: String,
    /// The fingerprint in groups of four.
    pub fingerprint: String,
    /// Whether it is the development key.
    pub development: bool,
}

/// The record, the interface's `JobRecord`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobRecord {
    /// The job.
    pub job: RecordJob,
    /// The instant it states.
    pub as_of: String,
    /// Whether the development key signs for this deployment.
    pub development: bool,
    /// The three answers.
    pub answers: Answers,
    /// „Durfte er?"
    pub allowed: Allowed,
    /// „Erledigt?"
    pub done: Done,
    /// „Was ist geschuldet?"
    pub owed: Owed,
    /// The key.
    pub key: KeyView,
}

/// The record of `input` as `view` may read it.
pub fn build(input: &RecordInput, view: View) -> JobRecord {
    let mut visits: Vec<Value> = input
        .visits
        .iter()
        .map(|visit| visit.view.clone())
        .collect();
    let mut objections = input.objections.clone();
    let mut marks = input.marks.clone();
    match view {
        View::Client => {}
        View::Firm => {
            marks.clear();
            for visit in &mut visits {
                drop_dispute_note(visit);
            }
        }
        View::Bundle => {
            for visit in &mut visits {
                drop_notes(visit);
            }
            for objection in &mut objections {
                objection.note = None;
            }
            for mark in &mut marks {
                mark.detail = None;
            }
        }
    }
    let allowed_visits = input
        .visits
        .iter()
        .filter(|visit| matches!(visit.state.as_str(), "submitted" | "failed"))
        .map(|visit| AllowedVisit {
            visit_id: visit.visit_id.clone(),
            attempt: visit.attempt,
            day: visit.day,
            person_name: visit.person_name.clone().unwrap_or_default(),
            eligibility: visit.eligibility.clone().unwrap_or(Value::Null),
            nachweise: visit.nachweise.clone(),
        })
        .collect();
    JobRecord {
        job: input.job.clone(),
        as_of: input.as_of.clone(),
        development: input.development,
        answers: Answers {
            allowed: allowed(input),
            done: done(input),
            owed: owed(input),
        },
        allowed: Allowed {
            visits: allowed_visits,
        },
        done: Done {
            visits,
            notices: input.notices.clone(),
            acceptance: input.acceptance.clone(),
            objections,
            results: input.results.clone(),
            marks,
        },
        owed: Owed {
            lines: input.lines.clone(),
            statement: input.statement.clone(),
        },
        key: KeyView {
            kid: input.kid.clone(),
            fingerprint: keys::grouped(&input.kid),
            development: input.development,
        },
    }
}

/// Removes what a person typed from a visit's view: the Monteur's note and every
/// note to a kept photo.
/// The customer's words in a dispute are the Auftraggeber's to read.
fn drop_dispute_note(visit: &mut Value) {
    if let Some(note) = visit
        .get_mut("dispute")
        .and_then(|dispute| dispute.get_mut("note"))
    {
        *note = Value::Null;
    }
}

fn drop_notes(visit: &mut Value) {
    if let Some(note) = visit.get_mut("note") {
        *note = Value::Null;
    }
    drop_dispute_note(visit);
    let kept_notes = |photo: Option<&mut Value>| {
        if let Some(note) = photo
            .and_then(|photo| photo.get_mut("kept"))
            .and_then(|kept| kept.get_mut("note"))
        {
            *note = Value::Null;
        }
    };
    kept_notes(visit.get_mut("outcome_photo"));
    if let Some(captures) = visit.get_mut("captures").and_then(Value::as_array_mut) {
        for capture in captures {
            if let Some(photo) = capture.get_mut("photo")
                && let Some(note) = photo.get_mut("kept").and_then(|kept| kept.get_mut("note"))
            {
                *note = Value::Null;
            }
        }
    }
}

/// Whether firm and person were allowed, as decided, and the first reason if not.
fn decided(visit: &RecordVisit) -> Result<(), String> {
    let Some(eligibility) = &visit.eligibility else {
        return Err(visit.firm_name.clone());
    };
    for (subject, name) in [
        ("firm", visit.firm_name.as_str()),
        ("person", visit.person_name.as_deref().unwrap_or_default()),
    ] {
        let decision = &eligibility[subject];
        if decision["eligible"].as_bool() != Some(true) {
            let reason = decision["reasons"][0]["sentence"]
                .as_str()
                .unwrap_or_default()
                .trim_end_matches('.');
            return Err(format!("{name}\u{0}{reason}"));
        }
    }
    Ok(())
}

fn allowed(input: &RecordInput) -> Answer {
    let considered: Vec<&RecordVisit> = {
        let submitted: Vec<&RecordVisit> = input
            .visits
            .iter()
            .filter(|visit| visit.state == "submitted")
            .collect();
        if submitted.is_empty() {
            input
                .visits
                .iter()
                .filter(|visit| visit.state == "failed")
                .collect()
        } else {
            submitted
        }
    };
    let job_type = &input.job.job_type_label;
    for visit in considered.iter().rev() {
        if let Err(why) = decided(visit) {
            let (name, reason) = why.split_once('\u{0}').unwrap_or((&why, ""));
            return Answer {
                state: State::No,
                sentence: explain::allowed_no(name, visit.day, job_type, reason),
                until: None,
            };
        }
    }
    let clauses: Vec<(String, String, Date)> = considered
        .iter()
        .rev()
        .map(|visit| {
            (
                visit.firm_name.clone(),
                visit.person_name.clone().unwrap_or_default(),
                visit.day,
            )
        })
        .collect();
    Answer {
        state: if clauses.is_empty() {
            State::No
        } else {
            State::Yes
        },
        sentence: explain::allowed_yes(&clauses, job_type),
        until: None,
    }
}

fn done(input: &RecordInput) -> Answer {
    let latest_notice = input.notices.last();
    if let (Some(acceptance), Some(notice)) = (&input.acceptance, latest_notice) {
        let reserved: Vec<&str> = acceptance
            .reserved
            .iter()
            .map(|d| d.label.as_str())
            .collect();
        return Answer {
            state: State::Yes,
            sentence: explain::done_yes(
                notice_day(notice),
                acceptance.accepted_on,
                &acceptance.how.label,
                &reserved,
            ),
            until: None,
        };
    }
    match input.job.state.code.as_str() {
        "failed" => {
            let outcome = input
                .visits
                .iter()
                .rev()
                .find_map(|visit| visit.outcome_label.clone())
                .unwrap_or_default();
            return Answer {
                state: State::No,
                sentence: explain::done_failed(&outcome),
                until: None,
            };
        }
        "cancelled" => {
            return Answer {
                state: State::No,
                sentence: explain::done_cancelled(),
                until: None,
            };
        }
        _ => {}
    }
    let returned = input
        .objections
        .last()
        .filter(|objection| latest_notice.is_some_and(|notice| notice.id == objection.notice_id));
    if let Some(objection) = returned {
        let defects: Vec<&str> = objection.defects.iter().map(|d| d.label.as_str()).collect();
        let on = Date::parse(objection.created_at.get(..10).unwrap_or_default());
        return Answer {
            state: State::Open,
            sentence: explain::done_returned(on.unwrap_or(input.today), &defects),
            until: None,
        };
    }
    if let Some(notice) = latest_notice {
        Answer {
            state: State::Open,
            sentence: explain::done_waiting(notice_day(notice), notice.accept_by),
            until: Some(notice.accept_by),
        }
    } else {
        let failed = input
            .visits
            .iter()
            .rev()
            .find(|visit| visit.state == "failed");
        Answer {
            state: State::Open,
            sentence: explain::done_not_yet(failed.map(|visit| (visit.attempt, visit.day))),
            until: None,
        }
    }
}

/// The Berlin day of a notice's submission, which the notice's acceptance date
/// was counted from; its stored instant is UTC.
fn notice_day(notice: &Notice) -> Date {
    crate::job::Timestamp::parse(&notice.submitted_at).map_or(notice.accept_by, |at| at.day())
}

fn owed(input: &RecordInput) -> Answer {
    let payable: Vec<&MoneyLine> = input
        .lines
        .iter()
        .filter(|line| !matches!(line.state, LineState::NotPaid))
        .collect();
    if payable.is_empty() {
        let ended = matches!(input.job.state.code.as_str(), "failed" | "cancelled");
        return if ended {
            Answer {
                state: State::No,
                sentence: explain::owed_nothing(),
                until: None,
            }
        } else {
            Answer {
                state: State::Open,
                sentence: explain::owed_not_submitted(),
                until: None,
            }
        };
    }
    if let Some(refused) = payable.iter().find(|line| line.state == LineState::Refused) {
        return Answer {
            state: State::Open,
            sentence: refused.sentence.clone(),
            until: None,
        };
    }
    let mut total = crate::money::Cents::ZERO;
    for line in &payable {
        total = total.checked_add(line.amount).unwrap_or(total);
    }
    // The least advanced line decides the answer and its dates.
    let decisive = payable
        .iter()
        .min_by_key(|line| (line.state, line.seal_on))
        .copied();
    let Some(line) = decisive else {
        return Answer {
            state: State::Open,
            sentence: explain::owed_not_submitted(),
            until: None,
        };
    };
    match line.state {
        LineState::Expected => Answer {
            state: State::Open,
            sentence: explain::owed_expected(total, line.week, line.due_on),
            until: line.accept_by,
        },
        LineState::Owed => Answer {
            state: State::Open,
            sentence: explain::owed_owed(total, line.week, line.seal_on),
            until: Some(line.seal_on),
        },
        _ => {
            let latest = payable
                .iter()
                .max_by_key(|line| line.seal_on)
                .copied()
                .unwrap_or(line);
            Answer {
                state: State::Yes,
                sentence: explain::owed_yes(
                    total,
                    latest.week,
                    latest.seal_on,
                    latest.due_on,
                    payable
                        .iter()
                        .all(|l| l.paid_on.is_some())
                        .then_some(())
                        .and(latest.paid_on),
                ),
                until: None,
            }
        }
    }
}

/// The photos a bundle holds, by digest: those of the visit of the latest result and
/// of failed visits. Read from the record's data, so a verifier needs nothing else.
pub fn bundled_photos(record: &Value) -> Vec<String> {
    let latest = record["done"]["results"]
        .as_array()
        .and_then(|results| results.last())
        .and_then(|result| result["visit_id"].as_str());
    let mut out = Vec::new();
    for visit in record["done"]["visits"].as_array().into_iter().flatten() {
        let held = visit["state"] == "failed" || latest.is_some_and(|id| visit["id"] == id);
        if !held {
            continue;
        }
        if let Some(digest) = visit["outcome_photo"]["digest"].as_str() {
            out.push(digest.to_owned());
        }
        for capture in visit["captures"].as_array().into_iter().flatten() {
            if let Some(digest) = capture["photo"]["digest"].as_str() {
                out.push(digest.to_owned());
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The path of a photo in a bundle: `photos/sha256-{hex}.jpg`.
pub fn photo_path(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then(|| format!("photos/sha256-{hex}.jpg"))
}

/// The policy of the record's page: no script, no plugin, no base, no form. No
/// `default-src`: a page opened from disk has no origin its photos could match.
pub const PAGE_POLICY: &str =
    "script-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";

/// Text for the page. Besides the five HTML characters `=`, `:` and `/` are written as
/// references too, so no text can read as an attribute, a scheme or an address.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '=' => out.push_str("&#61;"),
            ':' => out.push_str("&#58;"),
            '/' => out.push_str("&#47;"),
            c if c.is_control() && c != '\n' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

// The screens' light colours and type: the Akte is a document a person keeps and
// prints, read in any program.
const STYLE: &str = "body{font-family:system-ui,-apple-system,\"Segoe UI\",Roboto,\"Helvetica Neue\",sans-serif;\
max-width:52rem;margin:1.5rem auto;padding:0 1rem;color:#1d1d1f;background:#fff;font-size:15px;line-height:1.45;\
font-variant-numeric:tabular-nums}\
h1{font-size:26px;line-height:32px;font-weight:600}h2{font-size:17px;line-height:22px;font-weight:600;\
margin-top:1.8rem;padding-bottom:.25rem;border-bottom:1px solid rgb(0 0 0/.09)}\
dl.answers{display:grid;grid-template-columns:auto 1fr;gap:.4rem 1rem}\
dl.answers dt{font-weight:600}.yes{color:#135d26}.no{color:#a50016}.open{color:#5e5e63}\
table{border-collapse:collapse;width:100%;font-size:13px}td,th{border:1px solid rgb(0 0 0/.18);\
padding:.25rem .4rem;text-align:left;vertical-align:top}th{color:#5e5e63;font-weight:600}\
code{font-family:ui-monospace,\"SF Mono\",Menlo,Consolas,monospace;font-size:12px;word-break:break-all}\
img{max-width:12rem;max-height:12rem;display:block}\
@media print{@page{size:A4;margin:15mm}body{margin:0;max-width:none}img{max-width:5cm}}";

/// The record as one static page: the three answers first, then the evidence.
#[allow(clippy::too_many_lines, reason = "one page written top to bottom")]
pub fn html(record: &JobRecord) -> String {
    let data = serde_json::to_value(record).unwrap_or(Value::Null);
    let held = bundled_photos(&data);
    let mut p = String::new();
    let _ = write!(
        p,
        "<!doctype html>\n<html lang=\"de\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{PAGE_POLICY}\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Akte {}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n",
        esc(&record.job.reference)
    );
    let _ = write!(
        p,
        "<h1>Akte {} · {}</h1>\n<p>{} · Stand {} · Schlüssel <code>{}</code>{}</p>\n",
        esc(&record.job.reference),
        esc(&record.job.job_type_label),
        esc(&record.job.firm_name),
        esc(&record.as_of),
        esc(&record.key.fingerprint),
        if record.development {
            " · Entwicklungsschlüssel: nur zum Ausprobieren"
        } else {
            ""
        }
    );
    p.push_str("<dl class=\"answers\">\n");
    for (question, answer) in [
        ("Durfte er?", &record.answers.allowed),
        ("Erledigt?", &record.answers.done),
        ("Was ist geschuldet?", &record.answers.owed),
    ] {
        let (class, mark) = match answer.state {
            State::Yes => ("yes", "✓"),
            State::No => ("no", "✗"),
            State::Open => ("open", "…"),
        };
        let _ = writeln!(
            p,
            "<dt>{question}</dt><dd class=\"{class}\">{mark} {}</dd>",
            esc(&answer.sentence)
        );
    }
    p.push_str("</dl>\n");

    p.push_str("<h2>Durfte er?</h2>\n<table><tr><th>Besuch</th><th>Tag</th><th>Person</th><th>Nachweise</th></tr>\n");
    for visit in &record.allowed.visits {
        let mut cells = String::new();
        for nachweis in &visit.nachweise {
            let text = [
                nachweis["label"].as_str(),
                nachweis["holder"].as_str(),
                nachweis["valid_until"].as_str(),
                nachweis["rule"].as_str(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let _ = write!(cells, "{}<br>", esc(&text));
        }
        let _ = writeln!(
            p,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{cells}</td></tr>",
            visit.attempt,
            visit.day.german(),
            esc(&visit.person_name)
        );
    }
    p.push_str("</table>\n");

    p.push_str("<h2>Erledigt?</h2>\n");
    for visit in &record.done.visits {
        let _ = writeln!(
            p,
            "<h3>Besuch {} · {} · {}</h3>",
            visit["attempt"].as_u64().unwrap_or_default(),
            esc(visit["state"].as_str().unwrap_or_default()),
            esc(visit["started_at"].as_str().unwrap_or_default())
        );
        if let Some(outcome) = visit["outcome"]["label"].as_str() {
            let _ = writeln!(p, "<p>Ergebnis: {}</p>", esc(outcome));
        }
        p.push_str("<table>\n");
        let mut photos: Vec<(&str, &Value)> = Vec::new();
        if !visit["outcome_photo"].is_null() {
            photos.push(("Foto", &visit["outcome_photo"]));
        }
        for capture in visit["captures"].as_array().into_iter().flatten() {
            let label = capture["label"].as_str().unwrap_or_default();
            let value = if let Some(scan) = capture["scan"]["serial"].as_str() {
                esc(scan)
            } else if let Some(readings) = capture["readings"].as_array() {
                readings
                    .iter()
                    .map(|r| {
                        esc(&format!(
                            "{} {} {}",
                            r["register"].as_str().unwrap_or_default(),
                            r["value"].as_str().unwrap_or_default(),
                            r["unit"].as_str().unwrap_or_default()
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join("<br>")
            } else if let Some(text) = capture["text"].as_str() {
                esc(text)
            } else if capture["kind"] == "opaque" {
                "Geräteprotokoll erfasst".to_owned()
            } else if let Some(choice) = capture["choice"]["label"].as_str() {
                esc(choice)
            } else {
                String::new()
            };
            if capture["photo"].is_object() {
                photos.push((label, &capture["photo"]));
            } else {
                let _ = writeln!(p, "<tr><th>{}</th><td>{value}</td></tr>", esc(label));
            }
        }
        for (label, photo) in photos {
            let digest = photo["digest"].as_str().unwrap_or_default();
            let image = match photo_path(digest) {
                Some(path) if held.iter().any(|held| held == digest) => {
                    format!("<img src=\"{path}\" alt=\"{}\">", esc(label))
                }
                _ => String::new(),
            };
            let _ = writeln!(
                p,
                "<tr><th>{}</th><td>{image}<code>{}</code></td></tr>",
                esc(label),
                esc(digest)
            );
        }
        p.push_str("</table>\n");
    }
    for notice in &record.done.notices {
        let _ = writeln!(p, "<p>{}</p>", esc(&notice.sentence));
    }
    for objection in &record.done.objections {
        let defects: Vec<&str> = objection.defects.iter().map(|d| d.label.as_str()).collect();
        let _ = writeln!(
            p,
            "<p>Mangel gemeldet am {}: {}{}</p>",
            esc(&objection.created_at),
            esc(&defects.join(", ")),
            objection
                .note
                .as_deref()
                .map(|note| format!(" · {}", esc(note)))
                .unwrap_or_default()
        );
    }
    if let Some(acceptance) = &record.done.acceptance {
        let _ = writeln!(
            p,
            "<p>Abgenommen am {} ({}).</p>",
            acceptance.accepted_on.german(),
            esc(&acceptance.how.label)
        );
    }
    for result in &record.done.results {
        let _ = writeln!(
            p,
            "<p>Ergebnis {} · <code>{}</code></p>",
            esc(&result.shape),
            esc(&result.digest)
        );
    }
    for mark in &record.done.marks {
        let _ = writeln!(p, "<p>Hinweis: {}</p>", esc(&mark.label));
    }

    p.push_str("<h2>Was ist geschuldet?</h2>\n<table><tr><th>Posten</th><th>Stand</th><th>Betrag</th></tr>\n");
    for line in &record.owed.lines {
        let _ = writeln!(
            p,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&line.sentence),
            esc(line.state_label),
            esc(&line.amount.german())
        );
    }
    p.push_str("</table>\n");
    if let Some(statement) = &record.owed.statement {
        let _ = writeln!(
            p,
            "<p>Abrechnung {} · {} · zahlbar bis {}{} · <code>{}</code></p>",
            esc(&statement.week.label()),
            esc(&statement.state.label),
            statement.due_on.german(),
            statement
                .paid_on
                .map(|day| format!(" · bezahlt am {}", day.german()))
                .unwrap_or_default(),
            esc(statement.digest.as_deref().unwrap_or_default())
        );
    }
    p.push_str("</body>\n</html>\n");
    p
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::money::Cents;
    use serde_json::json;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn eligible(yes: bool) -> Value {
        json!({ "eligible": yes, "reasons": if yes { json!([]) } else {
            json!([{ "sentence": "Der Nachweis \u{201A}Eintrag\u{2018} ist am 31.10.2026 abgelaufen." }]) } })
    }

    pub(crate) fn input(state: &str) -> RecordInput {
        let photo = "sha256:".to_owned() + &"ab".repeat(32);
        RecordInput {
            job: RecordJob {
                id: "0193-job".to_owned(),
                reference: "PM-4712".to_owned(),
                job_type: "zaehlerwechsel".to_owned(),
                job_type_label: "Zählerwechsel Strom".to_owned(),
                catalog_version: "sha256:c1".to_owned(),
                firm: "elektro-meier".to_owned(),
                firm_name: "Elektro Meier GmbH".to_owned(),
                state: Coded::new(state, "Eingereicht"),
            },
            as_of: "2026-12-18T09:00:00Z".to_owned(),
            today: day("2026-12-18"),
            visits: vec![RecordVisit {
                visit_id: "v1".to_owned(),
                attempt: 1,
                day: day("2026-11-24"),
                state: "submitted".to_owned(),
                firm_name: "Elektro Meier GmbH".to_owned(),
                person_name: Some("Jonas Keller".to_owned()),
                eligibility: Some(json!({ "firm": eligible(true), "person": eligible(true) })),
                nachweise: vec![
                    json!({ "subject": "firm", "kind": "handwerksrolle", "label": "Eintrag in die Handwerksrolle", "holder": "Elektro Meier GmbH", "scope": null, "valid_from": null, "valid_until": null, "rule": "DE-HwO-1-1" }),
                ],
                view: json!({ "id": "v1", "attempt": 1, "state": "submitted", "started_at": "2026-11-24T08:00:00Z",
                    "note": "Hund im Hof", "outcome": null, "outcome_photo": null,
                    "captures": [
                        { "label": "Zählernummer", "scan": { "serial": "1ESY1160000001" }, "readings": null, "photo": null, "choice": null },
                        { "label": "Foto", "scan": null, "readings": null, "choice": null,
                          "photo": { "digest": photo, "kept": { "reason": { "code": "too-dark", "label": "Zu dunkel im Raum" }, "note": "Keller ohne Licht" } } }
                    ] }),
                outcome_label: None,
            }],
            notices: vec![Notice {
                id: "n1".to_owned(),
                visit_id: "v1".to_owned(),
                submitted_at: "2026-11-24T08:30:00Z".to_owned(),
                accept_by: day("2026-12-08"),
                firm: "elektro-meier".to_owned(),
                firm_name: "Elektro Meier GmbH".to_owned(),
                sentence: crate::accept::notice_sentence(
                    "Elektro Meier GmbH",
                    "PM-4712",
                    day("2026-12-08"),
                ),
            }],
            acceptance: None,
            objections: Vec::new(),
            results: vec![ResultEntry {
                shape: "device-change.v1".to_owned(),
                digest: "sha256:".to_owned() + &"cd".repeat(32),
                href: "https://dienst.example/api/v1/jobs/0193-job/results/v1".to_owned(),
                created_at: "2026-11-24T08:30:00Z".to_owned(),
                visit_id: "v1".to_owned(),
            }],
            marks: vec![Mark {
                kind: "photo-kept".to_owned(),
                label: explain::photo_kept_label().to_owned(),
                detail: Some("Zu dunkel im Raum: Keller ohne Licht".to_owned()),
                seen: false,
            }],
            lines: vec![MoneyLine {
                key: "job:0193-job:accepted".to_owned(),
                kind: "accepted",
                item: "done".to_owned(),
                item_label: "Erledigt".to_owned(),
                amount: Cents::new(3850).unwrap(),
                state: LineState::Expected,
                state_label: LineState::Expected.label(),
                sentence: "38,50 € · Abnahme bis 08.12.2026".to_owned(),
                accept_by: Some(day("2026-12-08")),
                accepted_on: None,
                week: Week::of(day("2026-12-08")),
                statement_id: None,
                seal_on: day("2026-12-18"),
                due_on: day("2027-01-01"),
                paid_on: None,
            }],
            statement: None,
            kid: crate::keys::DEVELOPMENT_KID.to_owned(),
            development: true,
        }
    }

    pub(crate) fn sealed(mut input: RecordInput) -> RecordInput {
        input.job.state = Coded::new("settled", "Abgerechnet");
        input.acceptance = Some(Acceptance {
            accepted_on: day("2026-12-08"),
            how: Coded::new("lapsed", "Frist abgelaufen"),
            reserved: Vec::new(),
            by: "pass".to_owned(),
            recorded_at: "2026-12-09T00:05:00Z".to_owned(),
        });
        let line = &mut input.lines[0];
        line.state = LineState::Sealed;
        line.state_label = LineState::Sealed.label();
        line.accept_by = None;
        line.accepted_on = Some(day("2026-12-08"));
        line.statement_id = Some("elektro-meier-2026-w50".to_owned());
        input.statement = Some(StatementRef {
            id: "elektro-meier-2026-w50".to_owned(),
            week: Week::of(day("2026-12-08")),
            state: Coded::new("sealed", "abgeschlossen"),
            sealed_at: Some("2026-12-18T00:00:30Z".to_owned()),
            digest: Some("sha256:".to_owned() + &"ef".repeat(32)),
            kid: Some(crate::keys::DEVELOPMENT_KID.to_owned()),
            due_on: day("2027-01-01"),
            paid_on: None,
        });
        input
    }

    #[test]
    fn a_sealed_job_answers_yes_three_times() {
        let record = build(&sealed(input("settled")), View::Client);
        let a = &record.answers;
        assert_eq!(a.allowed.state, State::Yes);
        assert_eq!(
            a.allowed.sentence,
            "Ja: Elektro Meier GmbH und Jonas Keller durften am 24.11.2026 Zählerwechsel Strom ausführen."
        );
        assert_eq!(a.done.state, State::Yes);
        assert_eq!(
            a.done.sentence,
            "Ja: eingereicht am 24.11.2026, abgenommen am 08.12.2026 (Frist abgelaufen)."
        );
        assert_eq!(a.owed.state, State::Yes);
        assert_eq!(
            a.owed.sentence,
            "38,50 €, Abrechnung KW 50/2026, abgeschlossen am 18.12.2026, zahlbar bis 01.01.2027."
        );
        assert_eq!(
            record.key.fingerprint,
            crate::keys::grouped(crate::keys::DEVELOPMENT_KID)
        );
    }

    #[test]
    fn each_answer_state_has_its_sentence() {
        // Submitted, waiting.
        let record = build(&input("submitted"), View::Client);
        assert_eq!(record.answers.done.state, State::Open);
        assert_eq!(
            record.answers.done.sentence,
            "Noch offen: eingereicht am 24.11.2026; ohne Einwand gilt er am 08.12.2026 als abgenommen."
        );
        assert_eq!(record.answers.done.until, Some(day("2026-12-08")));
        assert_eq!(record.answers.owed.state, State::Open);
        assert_eq!(
            record.answers.owed.sentence,
            "Noch offen: 38,50 € nach Abnahme, voraussichtlich Abrechnung KW 50/2026, zahlbar bis 01.01.2027."
        );
        assert_eq!(record.answers.owed.until, Some(day("2026-12-08")));

        // Accepted, not sealed; with a reserved defect.
        let mut accepted = sealed(input("accepted"));
        accepted.job.state = Coded::new("accepted", "Abgenommen");
        accepted.statement = None;
        accepted.lines[0].state = LineState::Owed;
        accepted.acceptance.as_mut().unwrap().reserved = vec![Coded::new(
            "seals-damaged",
            "Eichmarken oder Plomben beschädigt",
        )];
        let record = build(&accepted, View::Client);
        assert_eq!(
            record.answers.done.sentence,
            "Ja: eingereicht am 24.11.2026, abgenommen am 08.12.2026 (Frist abgelaufen), unter Vorbehalt: Eichmarken oder Plomben beschädigt."
        );
        assert_eq!(
            record.answers.owed.sentence,
            "38,50 €, Abrechnung KW 50/2026 wird am 18.12.2026 abgeschlossen."
        );
        assert_eq!(record.answers.owed.until, Some(day("2026-12-18")));

        // Paid.
        let mut paid = sealed(input("settled"));
        paid.lines[0].state = LineState::Paid;
        paid.lines[0].paid_on = Some(day("2027-01-02"));
        assert!(
            build(&paid, View::Client)
                .answers
                .owed
                .sentence
                .ends_with(", bezahlt am 02.01.2027.")
        );

        // Returned.
        let mut returned = input("placed");
        returned.objections.push(Objection {
            id: "o1".to_owned(),
            notice_id: "n1".to_owned(),
            created_at: "2026-11-30T10:00:00Z".to_owned(),
            defects: vec![Coded::new("serial-mismatch", "Zählernummer stimmt nicht")],
            note: Some("Alte Nummer auf dem Foto".to_owned()),
            by: "coordinator".to_owned(),
        });
        let record = build(&returned, View::Client);
        assert_eq!(
            record.answers.done.sentence,
            "Noch offen: zurückgegeben am 30.11.2026 wegen Zählernummer stimmt nicht; Nacharbeit steht aus."
        );

        // Failed, nothing paid.
        let mut failed = input("failed");
        failed.notices.clear();
        failed.results.clear();
        failed.visits[0].state = "failed".to_owned();
        failed.visits[0].outcome_label = Some("Kein Zugang".to_owned());
        failed.lines[0].state = LineState::NotPaid;
        let record = build(&failed, View::Client);
        assert_eq!(record.answers.done.state, State::No);
        assert_eq!(
            record.answers.done.sentence,
            "Nein: Der Auftrag ist gescheitert: Kein Zugang."
        );
        assert_eq!(record.answers.owed.state, State::No);
        assert!(record.answers.owed.sentence.starts_with("Nichts: "));

        // Not allowed.
        let mut refused = input("submitted");
        refused.visits[0].eligibility =
            Some(json!({ "firm": eligible(false), "person": eligible(true) }));
        let record = build(&refused, View::Client);
        assert_eq!(record.answers.allowed.state, State::No);
        assert_eq!(
            record.answers.allowed.sentence,
            "Nein: Elektro Meier GmbH durfte am 24.11.2026 Zählerwechsel Strom nicht ausführen: Der Nachweis \u{201A}Eintrag\u{2018} ist am 31.10.2026 abgelaufen."
        );
    }

    #[test]
    fn the_firm_view_drops_marks_and_the_bundle_view_drops_typed_notes() {
        let mut facts = input("submitted");
        facts.objections.push(Objection {
            id: "o1".to_owned(),
            notice_id: "n0".to_owned(),
            created_at: "2026-11-20T10:00:00Z".to_owned(),
            defects: vec![Coded::new("other", "Anderer Mangel")],
            note: Some("Notiz der Koordination".to_owned()),
            by: "coordinator".to_owned(),
        });
        let client = build(&facts, View::Client);
        let firm = build(&facts, View::Firm);
        assert_eq!(client.done.marks.len(), 1);
        assert!(firm.done.marks.is_empty());
        assert_eq!(client.answers, firm.answers);
        assert_eq!(
            firm.done.objections[0].note.as_deref(),
            Some("Notiz der Koordination")
        );

        let bundle = build(&facts, View::Bundle);
        assert_eq!(bundle.done.marks.len(), 1);
        let text = serde_json::to_string(&bundle).unwrap();
        for typed in ["Hund im Hof", "Keller ohne Licht", "Notiz der Koordination"] {
            assert!(!text.contains(typed), "{typed}");
            assert!(
                serde_json::to_string(&client).unwrap().contains(typed),
                "{typed}"
            );
        }
        assert!(text.contains("Zu dunkel im Raum"));
    }

    #[test]
    fn the_page_escapes_every_value_and_runs_nothing() {
        let mut facts = input("submitted");
        let markup = "<script>alert(1)</script><img src=x onerror=alert(2)> javascript:alert(3) https://evil.example/";
        facts.job.reference = markup.to_owned();
        facts.job.firm_name = markup.to_owned();
        facts.notices[0].sentence = markup.to_owned();
        facts.objections.push(Objection {
            id: "o1".to_owned(),
            notice_id: "n0".to_owned(),
            created_at: "2026-11-20T10:00:00Z".to_owned(),
            defects: vec![Coded::new("other", markup)],
            note: Some(markup.to_owned()),
            by: "coordinator".to_owned(),
        });
        let page = html(&build(&facts, View::Client));
        assert!(!page.contains("<script"));
        assert!(!page.contains("<img src=x"));
        assert!(!page.contains("javascript:"));
        assert!(!page.contains("https://") && !page.contains("http://") && !page.contains("//"));
        let lower = page.to_ascii_lowercase();
        let mut rest = lower.as_str();
        while let Some(at) = rest.find(" on") {
            let after = &rest[at + 3..];
            let word: String = after
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .collect();
            assert!(!after[word.len()..].starts_with('='), "on{word}=");
            rest = after;
        }
        assert!(page.contains(PAGE_POLICY));
        assert!(page.contains("lang=\"de\""));
        assert!(page.contains("&lt;script&gt;"));
        let photo = "photos/sha256-".to_owned() + &"ab".repeat(32) + ".jpg";
        assert!(page.contains(&format!("<img src=\"{photo}\"")));
        // The three answers come first.
        let allowed = page.find("Durfte er?").unwrap();
        assert!(allowed < page.find("<h2>").unwrap());
    }

    #[test]
    fn a_bundle_holds_the_photos_of_the_latest_result_and_failed_visits() {
        let record = serde_json::to_value(build(&input("submitted"), View::Bundle)).unwrap();
        let photos = bundled_photos(&record);
        assert_eq!(photos.len(), 1);
        assert_eq!(
            photo_path(&photos[0]).unwrap().len(),
            "photos/sha256-.jpg".len() + 64
        );
        assert_eq!(photo_path("sha256:xyz"), None);
    }
}
