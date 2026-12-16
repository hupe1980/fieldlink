//! Jobs: how they arrive, how they change state, and how they are read.
//!
//! Every change of a job's state goes through [`move_jobs`] or the arrival, which
//! write the state, the history row and the event with one connection inside the
//! caller's transaction.

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use fieldlink_core::framework::assign;
use fieldlink_core::job::validate;
use fieldlink_core::limits::{
    MAX_DOCUMENTS, MAX_FAULT_VALUE_CHARS, MAX_RESULT_ROWS, PAGE_DEFAULT, PAGE_MAX,
};
use fieldlink_core::{
    Assignment, Fault, FlagKind, HistoryCause, Id, JobDocument, JobState, Outcome, ValidJob,
    eligible, explain, package,
};
use fieldlink_service::auth::{Actor, Coordinator, CoordinatorOrSystem, EventReader};
use fieldlink_service::events::{self, Command, NewEvent};
use fieldlink_service::tx::{self, Tx};
use fieldlink_service::{Problem, ProblemCode};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson, ApiQuery};
use crate::appointment::{Appointment, Slot, Status};
use crate::kinds;
use crate::packages;
use crate::site_authority;
pub(crate) use crate::site_authority::check as check_site_authority;
use crate::state::{ApiResult, AppState, local_time, rfc3339, sql_date};

/// A document or a row on its way in.
#[derive(Debug)]
pub struct Candidate {
    /// The row as the spreadsheet numbers it.
    pub row: Option<u32>,
    /// The position among the documents of a request.
    pub index: Option<usize>,
    /// The reference as written, for the report of a document that is refused.
    pub reference: Option<String>,
    /// The column and header the reference was read from.
    pub reference_cell: Option<(usize, String)>,
    /// The job, or its faults.
    pub checked: Result<ValidJob, Vec<api::RowFault>>,
}

/// A fault of a document as the interface states it.
pub fn document_fault(fault: &Fault) -> api::RowFault {
    api::RowFault {
        field: fault.field.clone(),
        column: None,
        header: None,
        value: None,
        code: fault.code.as_str().to_owned(),
        sentence: fault.sentence.clone(),
    }
}

/// A value as a fault shows it: at most 60 characters.
pub fn clipped(text: &str) -> String {
    if text.chars().nth(MAX_FAULT_VALUE_CHARS).is_none() {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(MAX_FAULT_VALUE_CHARS - 1).collect();
    short.push('…');
    short
}

struct Entry {
    row: Option<u32>,
    index: Option<usize>,
    reference: Option<String>,
    outcome: api::Outcome,
    covered: bool,
    /// The postcode of a valid job, for the count of what no framework covers.
    postcode: Option<String>,
    faults: Vec<api::RowFault>,
    authority: Option<(String, String)>,
    routing_refusal: Option<&'static str>,
    job: Option<(ValidJob, Assignment, String)>,
}

/// A job that arrived, as its package is formed from it.
#[derive(Debug)]
pub struct Created {
    /// The job's id.
    pub id: Uuid,
    /// The job.
    pub job: ValidJob,
    /// The firm whose framework covers it, and the lot.
    pub firm: Option<(String, String)>,
}

/// Where an arrival is stored.
#[derive(Debug)]
pub struct Store<'a> {
    /// The transaction.
    pub tx: &'a mut Tx,
    /// The arrival.
    pub arrival: Uuid,
    /// The plan of the client the jobs belong to: its jobs of a month share packages.
    pub plan: Option<&'a str>,
}

/// Classifies the candidates and, with a transaction, stores the new jobs with their
/// history, their events and the proposed packages. Without one nothing is written.
pub async fn arrive(
    state: &AppState,
    mut store: Option<Store<'_>>,
    candidates: Vec<Candidate>,
    listed: usize,
    by: &Command,
) -> ApiResult<api::ArrivalResult> {
    let mut entries = Vec::with_capacity(candidates.len());
    let mut seen = BTreeSet::new();
    let grants = if candidates.iter().any(|candidate| {
        candidate
            .checked
            .as_ref()
            .is_ok_and(|job| job.site_ref.is_some())
    }) {
        site_authority::current(state).await?
    } else {
        Vec::new()
    };
    for candidate in candidates {
        let Candidate {
            row,
            index,
            reference,
            reference_cell,
            checked,
        } = candidate;
        let mut entry = Entry {
            row,
            index,
            reference,
            outcome: api::Outcome::Refused,
            covered: false,
            authority: None,
            routing_refusal: None,
            postcode: None,
            faults: Vec::new(),
            job: None,
        };
        match checked {
            Err(faults) => entry.faults = faults,
            // The first of two documents with one reference is the job.
            Ok(job) if !seen.insert(job.reference.clone()) => {
                let mut fault = document_fault(&Fault::duplicate_reference_in_file());
                if let Some((column, header)) = reference_cell {
                    fault.column = Some(column);
                    fault.header = Some(header);
                    fault.value = Some(clipped(&job.reference));
                }
                entry.faults = vec![fault];
            }
            Ok(job) => {
                let assignment = if let Some(site) = &job.site {
                    entry.postcode = Some(site.postcode.clone());
                    assign(&state.directory.frameworks, &job.job_type, &site.postcode)
                } else {
                    match site_authority::resolve(
                        &grants,
                        &state.directory,
                        &state.catalog,
                        &job.job_type,
                        job.site_ref.as_deref().ok_or_else(Problem::internal)?,
                        &job.assets,
                        state.today(),
                    ) {
                        Ok(grant) => {
                            entry.authority = Some((grant.digest(), grant.location_label.clone()));
                            grant.assignment()
                        }
                        Err(reason) => {
                            entry.routing_refusal = Some(reason);
                            Assignment::Uncovered
                        }
                    }
                };
                entry.outcome = api::Outcome::Ready;
                entry.covered = matches!(assignment, Assignment::Covered { .. });
                entry.reference = Some(job.reference.clone());
                let digest = job.digest();
                entry.job = Some((job, assignment, digest));
            }
        }
        entries.push(entry);
    }

    let arrival_id = store.as_ref().map(|into| into.arrival);
    let plan = store.as_ref().and_then(|into| into.plan);
    let mut pooled = None;
    let conn: &mut PgConnection = if let Some(into) = &mut store {
        into.tx
    } else {
        let acquired: &mut sqlx::pool::PoolConnection<sqlx::Postgres> =
            pooled.insert(state.pool.acquire().await?);
        acquired
    };
    known(conn, &mut entries).await?;
    let mut packages = None;
    if let Some(arrival_id) = arrival_id {
        let created = insert(conn, state, arrival_id, &mut entries, by).await?;
        packages = Some(packages::propose(conn, state, arrival_id, plan, &created).await?);
    }
    Ok(result(arrival_id, entries, packages, listed))
}

/// Marks the ready entries whose reference is stored: `existing` with the same
/// content, `conflict` with other content.
async fn known(conn: &mut PgConnection, entries: &mut [Entry]) -> ApiResult<()> {
    let references: Vec<&str> = entries
        .iter()
        .filter(|entry| entry.outcome == api::Outcome::Ready)
        .filter_map(|entry| entry.reference.as_deref())
        .collect();
    if references.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query("SELECT reference, document_digest FROM job WHERE reference = ANY($1)")
        .bind(&references)
        .fetch_all(conn)
        .await?;
    let mut stored = BTreeMap::new();
    for row in rows {
        stored.insert(
            row.try_get::<String, _>("reference")?,
            row.try_get::<String, _>("document_digest")?,
        );
    }
    for entry in entries
        .iter_mut()
        .filter(|entry| entry.outcome == api::Outcome::Ready)
    {
        let Some((job, _, digest)) = &entry.job else {
            continue;
        };
        match stored.get(&job.reference) {
            Some(known) if known == digest => entry.outcome = api::Outcome::Existing,
            Some(_) => {
                entry.outcome = api::Outcome::Conflict;
                entry.faults = vec![api::RowFault {
                    field: "/reference".to_owned(),
                    column: None,
                    header: None,
                    value: None,
                    code: "conflict".to_owned(),
                    sentence: explain::reference_conflict(),
                }];
            }
            None => {}
        }
        if entry.outcome != api::Outcome::Ready {
            entry.job = None;
        }
    }
    Ok(())
}

/// Stores the ready entries in one statement. A reference another transaction
/// stored first is not overwritten: it is read again and reported as it is. The rows
/// go in by reference, so two arrivals that share references wait for each other in
/// one order and neither is stopped as a deadlock.
#[allow(
    clippy::too_many_lines,
    reason = "one statement with one array per column"
)]
async fn insert(
    conn: &mut PgConnection,
    state: &AppState,
    arrival_id: Uuid,
    entries: &mut [Entry],
    by: &Command,
) -> ApiResult<Vec<Created>> {
    let now = state.clock.now();
    let ready: Vec<&Entry> = entries.iter().filter(|entry| entry.job.is_some()).collect();
    if ready.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = ready.iter().map(|_| Uuid::now_v7()).collect();
    let jobs: Vec<&(ValidJob, Assignment, String)> =
        ready.iter().filter_map(|e| e.job.as_ref()).collect();
    let text = |pick: fn(&ValidJob) -> &str| -> Vec<&str> {
        jobs.iter().map(|(job, _, _)| pick(job)).collect()
    };
    let documents: Vec<Value> = jobs
        .iter()
        .map(|(job, _, _)| job.document().as_value().clone())
        .collect();
    let digests: Vec<&str> = jobs.iter().map(|(_, _, digest)| digest.as_str()).collect();
    let optional_text = |pick: fn(&ValidJob) -> Option<&str>| -> Vec<Option<&str>> {
        jobs.iter().map(|(job, _, _)| pick(job)).collect()
    };
    let additions: Vec<Option<&str>> = jobs
        .iter()
        .map(|(job, _, _)| job.site.as_ref().and_then(|s| s.addition.as_deref()))
        .collect();
    let serials: Vec<Option<&str>> = jobs
        .iter()
        .map(|(job, _, _)| job.device.as_ref().map(|d| d.serial.as_str()))
        .collect();
    let not_before: Vec<Option<String>> = jobs
        .iter()
        .map(|(job, _, _)| job.not_before.as_ref().map(ToString::to_string))
        .collect();
    let due: Vec<String> = jobs.iter().map(|(job, _, _)| job.due.to_string()).collect();
    let due_days: Vec<time::Date> = jobs
        .iter()
        .map(|(job, _, _)| sql_date(job.due_day()))
        .collect();
    let covered =
        |pick: fn(&fieldlink_core::Id, &fieldlink_core::Id) -> String| -> Vec<Option<String>> {
            jobs.iter()
                .map(|(_, assignment, _)| match assignment {
                    Assignment::Covered { firm, lot } => Some(pick(firm, lot)),
                    Assignment::Uncovered => None,
                })
                .collect()
        };
    let firms = covered(|firm, _| firm.as_str().to_owned());
    let lots = covered(|_, lot| lot.as_str().to_owned());

    let stored: Vec<String> = sqlx::query_scalar(
        "INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                          postcode, street, house_number, addition, town, customer_name, serial,
                          not_before, due, due_day, firm, lot, state, arrival_id, created_at, site_authority, location_label, routing_refusal)
         SELECT u.id, u.reference, u.job_type, $1, u.document, u.digest, u.postcode, u.street,
                u.house_number, u.addition, u.town, u.customer_name, u.serial, u.not_before,
                u.due, u.due_day, u.firm, u.lot, 'created', $2, $3, u.authority, u.label, u.refusal
         FROM UNNEST($4::uuid[], $5::text[], $6::text[], $7::jsonb[], $8::text[], $9::text[],
                     $10::text[], $11::text[], $12::text[], $13::text[], $14::text[], $15::text[],
                     $16::text[], $17::text[], $18::date[], $19::text[], $20::text[], $21::text[], $22::text[], $23::text[])
              AS u(id, reference, job_type, document, digest, postcode, street, house_number,
                   addition, town, customer_name, serial, not_before, due, due_day, firm, lot, authority, label, refusal)
         ORDER BY u.reference
         ON CONFLICT (reference) DO NOTHING
         RETURNING reference",
    )
    .bind(state.catalog.version().as_str())
    .bind(arrival_id)
    .bind(now)
    .bind(&ids)
    .bind(text(|job| &job.reference))
    .bind(text(|job| job.job_type.as_str()))
    .bind(&documents)
    .bind(&digests)
    .bind(optional_text(|job| job.site.as_ref().map(|s| s.postcode.as_str())))
    .bind(optional_text(|job| job.site.as_ref().map(|s| s.street.as_str())))
    .bind(optional_text(|job| job.site.as_ref().map(|s| s.house_number.as_str())))
    .bind(&additions)
    .bind(optional_text(|job| job.site.as_ref().map(|s| s.town.as_str())))
    .bind(optional_text(|job| job.customer.as_ref().map(|c| c.name.as_str())))
    .bind(&serials)
    .bind(&not_before)
    .bind(&due)
    .bind(&due_days)
    .bind(&firms)
    .bind(&lots)
    .bind(ready.iter().map(|e| e.authority.as_ref().map(|(v, _)| v.as_str())).collect::<Vec<_>>())
    .bind(ready.iter().map(|e| e.authority.as_ref().map(|(_, l)| l.as_str())).collect::<Vec<_>>())
    .bind(ready.iter().map(|e| e.routing_refusal).collect::<Vec<_>>())
    .fetch_all(&mut *conn)
    .await?;
    let stored: BTreeSet<String> = stored.into_iter().collect();

    let mut created = Vec::new();
    let mut ready_ids = ids.into_iter();
    for entry in entries.iter_mut().filter(|entry| entry.job.is_some()) {
        let id = ready_ids.next().unwrap_or_else(Uuid::now_v7);
        let was_stored = entry
            .job
            .as_ref()
            .is_some_and(|(job, _, _)| stored.contains(&job.reference));
        if !was_stored {
            // Left ready: `known` reads what the other transaction stored.
            continue;
        }
        entry.outcome = api::Outcome::Created;
        if let Some((job, assignment, _)) = entry.job.take() {
            let firm = match assignment {
                Assignment::Covered { firm, lot } => {
                    Some((firm.as_str().to_owned(), lot.as_str().to_owned()))
                }
                Assignment::Uncovered => None,
            };
            created.push(Created { id, job, firm });
        }
    }
    known(conn, entries).await?;

    let created_ids: Vec<Uuid> = created.iter().map(|job| job.id).collect();
    let history_ids: Vec<Uuid> = created.iter().map(|_| Uuid::now_v7()).collect();
    sqlx::query(
        "INSERT INTO job_history (id, job_id, seq, at, from_state, to_state, cause, detail, actor)
         SELECT u.id, u.job_id, 1, $1, NULL, 'created', $2, '{}'::jsonb, $5
         FROM UNNEST($3::uuid[], $4::uuid[]) AS u(id, job_id)",
    )
    .bind(now)
    .bind(HistoryCause::Arrived.as_str())
    .bind(&history_ids)
    .bind(&created_ids)
    .bind(by.actor.record())
    .execute(&mut *conn)
    .await?;
    let arrived: Vec<NewEvent> = created
        .iter()
        .map(|c| {
            let mut data = json!({
                "job_id": c.id,
                "job_type": c.job.job_type.as_str(),
                "covered": c.firm.is_some(),
            });
            if let Some((firm, _)) = &c.firm {
                data["firm"] = json!(firm);
            }
            NewEvent {
                job_id: Some(c.id),
                kind: kinds::JOB_CREATED,
                subject: c.job.reference.clone(),
                data,
            }
        })
        .collect();
    events::append(conn, &state.source(), now, by, &arrived).await?;
    Ok(created)
}

fn result(
    arrival_id: Option<Uuid>,
    entries: Vec<Entry>,
    packages: Option<Vec<api::Package>>,
    listed: usize,
) -> api::ArrivalResult {
    let mut summary = api::ArrivalSummary::default();
    let mut uncovered: BTreeMap<(Option<String>, Option<&str>), usize> = BTreeMap::new();
    let mut rows = Vec::new();
    let mut attention = 0_usize;
    for entry in entries {
        let fine = match entry.outcome {
            api::Outcome::Ready => {
                summary.ready += 1;
                true
            }
            api::Outcome::Created => {
                summary.created += 1;
                true
            }
            api::Outcome::Existing => {
                summary.existing += 1;
                false
            }
            api::Outcome::Conflict => {
                summary.conflict += 1;
                false
            }
            api::Outcome::Refused => {
                summary.refused += 1;
                false
            }
        };
        if fine {
            if !entry.covered {
                summary.uncovered += 1;
                *uncovered
                    .entry((entry.postcode, entry.routing_refusal))
                    .or_default() += 1;
            }
            continue;
        }
        attention += 1;
        if rows.len() < listed {
            rows.push(api::RowResult {
                row: entry.row,
                index: entry.index,
                reference: entry.reference,
                outcome: entry.outcome,
                covered: entry.covered,
                faults: entry.faults,
            });
        }
    }
    api::ArrivalResult {
        arrival_id,
        dry_run: packages.is_none(),
        summary,
        rows,
        truncated: (attention > listed).then_some(true),
        uncovered: uncovered
            .into_iter()
            .map(|((postcode, refusal), count)| api::UncoveredPostcode {
                sentence: postcode.as_deref().map_or_else(
                    || {
                        refusal
                            .unwrap_or("Für diesen Standort fehlt eine gültige Freigabe.")
                            .to_owned()
                    },
                    explain::uncovered,
                ),
                postcode,
                count,
            })
            .collect(),
        packages,
    }
}

// ── Changing state ───────────────────────────────────────────────────────────

/// A job about to change state.
#[derive(Debug, Clone)]
pub struct Moving {
    /// The job.
    pub id: Uuid,
    /// Its reference, the subject of its events.
    pub reference: String,
    /// The state it is in.
    pub from: JobState,
}

/// The jobs of a package that are in one of `states`, locked until the transaction ends.
pub async fn lock_jobs(
    conn: &mut PgConnection,
    package_id: Uuid,
    states: &[JobState],
) -> ApiResult<Vec<Moving>> {
    let states: Vec<&str> = states.iter().map(|state| state.as_str()).collect();
    let rows = sqlx::query(
        "SELECT id, reference, state FROM job WHERE package_id = $1 AND state = ANY($2)
         ORDER BY id FOR UPDATE",
    )
    .bind(package_id)
    .bind(&states)
    .fetch_all(conn)
    .await?;
    rows.iter().map(moving).collect()
}

pub fn moving(row: &PgRow) -> ApiResult<Moving> {
    let state: String = row.try_get("state")?;
    Ok(Moving {
        id: row.try_get("id")?,
        reference: row.try_get("reference")?,
        from: JobState::parse(&state).ok_or_else(Problem::internal)?,
    })
}

/// Where jobs go, why, and what their history keeps of it.
#[derive(Debug, Clone, Copy)]
pub struct Change<'a> {
    /// The state after.
    pub to: JobState,
    /// What changes it.
    pub cause: HistoryCause,
    /// What the history row keeps.
    pub detail: &'a Value,
    /// Who and in which chain.
    pub by: &'a Command,
}

/// Moves `jobs` to the state `to`: the state, one history row per job and the
/// events, with the caller's connection and so in the caller's transaction. An
/// event per job comes from `event`; a change without one has its package's event.
pub async fn move_jobs(
    conn: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    jobs: &[Moving],
    change: &Change<'_>,
    event: Option<&(dyn Fn(&Moving) -> NewEvent + Sync)>,
) -> ApiResult<()> {
    let Change {
        to,
        cause,
        detail,
        by,
    } = *change;
    if jobs.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = jobs.iter().map(|job| job.id).collect();
    let history_ids: Vec<Uuid> = jobs.iter().map(|_| Uuid::now_v7()).collect();
    let from: Vec<&str> = jobs.iter().map(|job| job.from.as_str()).collect();
    let ends = matches!(
        to,
        JobState::Cancelled | JobState::Submitted | JobState::Failed
    );
    // Acceptance and settling keep the day the work ended; any other move sets or
    // clears it, so a job back with its firm for rework has none.
    let keeps = matches!(to, JobState::Accepted | JobState::Settled);
    sqlx::query(
        "UPDATE job SET state = $1, ended_at = CASE WHEN $4 THEN ended_at ELSE $3 END
         WHERE id = ANY($2)",
    )
    .bind(to.as_str())
    .bind(&ids)
    .bind(ends.then_some(now))
    .bind(keeps)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO job_history (id, job_id, seq, at, from_state, to_state, cause, detail, actor)
         SELECT u.id, u.job_id,
                (SELECT COALESCE(MAX(h.seq), 0) + 1 FROM job_history h WHERE h.job_id = u.job_id),
                $1, u.from_state, $2, $3, $4, $8
         FROM UNNEST($5::uuid[], $6::uuid[], $7::text[]) AS u(id, job_id, from_state)",
    )
    .bind(now)
    .bind(to.as_str())
    .bind(cause.as_str())
    .bind(detail)
    .bind(&history_ids)
    .bind(&ids)
    .bind(&from)
    .bind(by.actor.record())
    .execute(&mut *conn)
    .await?;
    if let Some(event) = event {
        let events: Vec<NewEvent> = jobs.iter().map(event).collect();
        events::append(conn, &state.source(), now, by, &events).await?;
    }
    crate::work_orders::moved(conn, state, now, &ids, by).await
}

// ── Reading ──────────────────────────────────────────────────────────────────

async fn item(state: &AppState, row: &PgRow) -> ApiResult<api::JobListItem> {
    let job_type: String = row.try_get("job_type")?;
    let job_state: String = row.try_get("state")?;
    let firm: Option<String> = row.try_get("firm")?;
    let accept_by: Option<time::Date> = row.try_get("accept_by")?;
    Ok(api::JobListItem {
        accept_by: accept_by.map(|day| crate::state::domain_day(day).iso()),
        marked: row.try_get("marked")?,
        id: row.try_get("id")?,
        reference: row.try_get("reference")?,
        job_type_name: state
            .job_type_name_at(row.try_get("catalog_version")?, &job_type)
            .await?,
        job_type,
        state_label: JobState::parse(&job_state)
            .map_or("", JobState::label)
            .to_owned(),
        state: job_state,
        street: row.try_get("street")?,
        house_number: row.try_get("house_number")?,
        postcode: row.try_get("postcode")?,
        town: row.try_get("town")?,
        customer_name: row.try_get("customer_name")?,
        location_label: row.try_get("location_label")?,
        serial: row.try_get("serial")?,
        due: row.try_get("due")?,
        firm_name: firm.as_deref().map(|firm| state.firm_name(firm)),
        covered: firm.is_some(),
        firm,
        package_id: row.try_get("package_id")?,
        visit_open: row.try_get("visit_open")?,
        failed_visits: u32::try_from(row.try_get::<i16, _>("failed_visits")?).unwrap_or(0),
        erased_at: row
            .try_get::<Option<OffsetDateTime>, _>("erased_at")?
            .map(rfc3339),
    })
}

/// The page size asked for; beyond the largest is refused, naming it.
pub fn page_size(limit: Option<i64>) -> ApiResult<i64> {
    let max = i64::try_from(PAGE_MAX).unwrap_or(i64::MAX);
    match limit {
        None => Ok(i64::try_from(PAGE_DEFAULT).unwrap_or(max)),
        Some(limit) if (1..=max).contains(&limit) => Ok(limit),
        Some(_) => Err(Problem::invalid(explain::page_too_large())),
    }
}

/// `term%` for `LIKE`, with the term's own wildcards taken literally.
fn prefix_pattern(term: &str) -> String {
    let mut pattern = String::new();
    for c in term.trim().to_lowercase().chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// Sends job documents, as a dry run or for real.
#[utoipa::path(
    post, path = "/api/v1/jobs", operation_id = "jobs_create", tag = "jobs",
    params(api::DryRun, ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer and creates nothing twice.")),
    request_body = api::JobsRequest,
    responses(
        (status = 200, description = "What became of each document. Documents with faults are reported in `rows`; the others are ready or created.", body = api::ArrivalResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn create(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    ApiQuery(query): ApiQuery<api::DryRun>,
    ApiJson(request): ApiJson<api::JobsRequest>,
) -> ApiResult<Json<api::ArrivalResult>> {
    if request.documents.len() > MAX_DOCUMENTS {
        return Err(Problem::new(
            ProblemCode::Limit,
            explain::too_many_documents(),
        ));
    }
    let today = state.today();
    let count = request.documents.len();
    let candidates: Vec<Candidate> = request
        .documents
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let reference = value.get("reference").and_then(Value::as_str).map(clipped);
            let document = JobDocument::from_value(value);
            let checked = validate(&state.catalog, &document, today)
                .map_err(|faults| faults.iter().map(document_fault).collect());
            Candidate {
                row: None,
                index: Some(index),
                reference,
                reference_cell: None,
                checked,
            }
        })
        .collect();
    if query.dry_run {
        return Ok(Json(
            arrive(&state, None, candidates, MAX_RESULT_ROWS, &by).await?,
        ));
    }
    let mut tx = tx::begin(&state.pool).await?;
    let arrival_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO arrival (id, source, row_count, state, created_at)
         VALUES ($1, 'rest', $2, 'committed', $3)",
    )
    .bind(arrival_id)
    .bind(i32::try_from(count).unwrap_or(i32::MAX))
    .bind(state.clock.now())
    .execute(&mut *tx)
    .await?;
    let result = arrive(
        &state,
        Some(Store {
            tx: &mut tx,
            arrival: arrival_id,
            plan: None,
        }),
        candidates,
        MAX_RESULT_ROWS,
        &by,
    )
    .await?;
    sqlx::query("UPDATE arrival SET summary = $2 WHERE id = $1")
        .bind(arrival_id)
        .bind(crate::arrivals::kept(&result))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(%arrival_id, created = result.summary.created, refused = result.summary.refused, "documents arrived");
    Ok(Json(result))
}

/// Lists jobs, oldest first.
#[utoipa::path(
    get, path = "/api/v1/jobs", operation_id = "jobs_list", tag = "jobs",
    params(api::JobQuery),
    responses(
        (status = 200, description = "A page of jobs.", body = api::JobList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn list(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiQuery(query): ApiQuery<api::JobQuery>,
) -> ApiResult<Json<api::JobList>> {
    let limit = page_size(query.limit)?;
    if query
        .state
        .as_deref()
        .is_some_and(|s| JobState::parse(s).is_none())
    {
        return Err(Problem::invalid(explain::unreadable_query()));
    }
    let after = match query.cursor.as_deref() {
        None => None,
        Some(cursor) => Some(
            Uuid::parse_str(cursor).map_err(|_| Problem::invalid(explain::unreadable_query()))?,
        ),
    };
    let pattern = query
        .q
        .as_deref()
        .filter(|q| !q.trim().is_empty())
        .map(prefix_pattern);
    let rows = sqlx::query(
        "SELECT id, reference, job_type, catalog_version, state, street, house_number, postcode, town, location_label,
                customer_name, serial, due, firm, package_id, failed_visits, erased_at,
                EXISTS (SELECT 1 FROM visit v WHERE v.job_id = job.id AND v.state = 'open')
                    AS visit_open,
                (SELECT n.accept_by FROM notice n WHERE n.job_id = job.id AND job.state = 'submitted'
                 ORDER BY n.created_at DESC, n.id DESC LIMIT 1) AS accept_by,
                EXISTS (SELECT 1 FROM job_flag f WHERE f.job_id = job.id AND f.seen_at IS NULL
                        AND f.kind IN ('photo-kept', 'sample')) AS marked
         FROM job
         WHERE ($1::text IS NULL OR lower(reference) LIKE $1 OR lower(serial) LIKE $1
                OR lower(street) LIKE $1 OR postcode LIKE $1 OR lower(customer_name) LIKE $1)
           AND ($2::text IS NULL OR state = $2)
           AND ($3::uuid IS NULL OR package_id = $3)
           AND ($4::boolean IS NULL OR (firm IS NOT NULL) = $4)
           AND ($5::uuid IS NULL OR id > $5)
           AND ($7::boolean IS NULL OR EXISTS (SELECT 1 FROM job_flag f WHERE f.job_id = job.id
                    AND f.seen_at IS NULL AND f.kind IN ('photo-kept', 'sample')) = $7)
           AND ($8::text IS NULL OR reference = $8)
           AND (NOT $9 OR EXISTS (SELECT 1 FROM notice n WHERE n.job_id = job.id))
         ORDER BY CASE WHEN $9 THEN (SELECT MAX(n.created_at) FROM notice n
                                     WHERE n.job_id = job.id) END DESC NULLS LAST,
                  id
         LIMIT $6",
    )
    .bind(pattern)
    .bind(query.state)
    .bind(query.package)
    .bind(query.covered)
    .bind(after.filter(|_| query.noticed != Some(true)))
    .bind(limit + 1)
    .bind(query.marked)
    .bind(query.reference)
    .bind(query.noticed == Some(true))
    .fetch_all(&state.pool)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        items.push(item(&state, row).await?);
    }
    let more = items.len() > usize::try_from(limit).unwrap_or(usize::MAX);
    items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next_cursor = more
        .then(|| items.last().map(|item| item.id.to_string()))
        .flatten();
    Ok(Json(api::JobList { items, next_cursor }))
}

/// Who did something, from the actor a record keeps.
pub fn by(state: &AppState, actor: &serde_json::Value) -> api::By {
    let text = |key: &str| actor[key].as_str().map(str::to_owned);
    match actor["kind"].as_str() {
        Some("coordinator") => api::By {
            kind: api::ByKind::Coordinator,
            name: text("name"),
            firm: None,
        },
        Some("system") => api::By {
            kind: api::ByKind::System,
            name: None,
            firm: None,
        },
        Some("firm") => api::By {
            kind: api::ByKind::Firm,
            name: text("firm").map(|firm| state.firm_name(&firm)),
            firm: text("firm"),
        },
        Some("household") => api::By {
            kind: api::ByKind::Household,
            name: None,
            firm: None,
        },
        _ => api::By {
            kind: api::ByKind::Pass,
            name: None,
            firm: None,
        },
    }
}

/// A job with everything its page shows.
pub async fn load(state: &AppState, conn: &mut PgConnection, id: Uuid) -> ApiResult<api::Job> {
    let row = sqlx::query(
        "SELECT id, reference, job_type, catalog_version, state, street, house_number, postcode, town, location_label,
                customer_name, serial, due, firm, package_id, document, erased_at,
                not_before, created_at, failed_visits, returns, agreed_on, agreed_from, agreed_until, agreed_half,
                agreed_basis, agreed_revision, took_alternative, alt_day, alt_from, alt_until, alt_half,
                EXISTS (SELECT 1 FROM visit v WHERE v.job_id = job.id AND v.state = 'open')
                    AS visit_open,
                (SELECT n.accept_by FROM notice n WHERE n.job_id = job.id AND job.state = 'submitted'
                 ORDER BY n.created_at DESC, n.id DESC LIMIT 1) AS accept_by,
                EXISTS (SELECT 1 FROM job_flag f WHERE f.job_id = job.id AND f.seen_at IS NULL
                        AND f.kind IN ('photo-kept', 'sample')) AS marked
         FROM job
         LEFT JOIN LATERAL (SELECT a.day AS alt_day, a.from_time AS alt_from,
                                   a.until_time AS alt_until, a.half AS alt_half
                            FROM alternative a WHERE a.id = job.alternative_id) alt ON true
         WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(Problem::not_found)?;
    let history = sqlx::query(
        "SELECT seq, at, from_state, to_state, cause, actor,
                CASE WHEN cause = 'cancelled' THEN detail ->> 'reason' END AS reason
         FROM job_history WHERE job_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let history = history
        .iter()
        .map(|entry| {
            let cause: String = entry.try_get("cause")?;
            Ok(api::HistoryEntry {
                seq: entry.try_get("seq")?,
                at: rfc3339(entry.try_get("at")?),
                from: entry.try_get("from_state")?,
                to: entry.try_get("to_state")?,
                label: HistoryCause::parse(&cause)
                    .map_or("", HistoryCause::label)
                    .to_owned(),
                cause,
                reason: entry.try_get("reason")?,
                by: by(state, &entry.try_get("actor")?),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let item = item(state, &row).await?;
    let catalog_version: String = row.try_get("catalog_version")?;
    // The attempts are those of the version the job was created under.
    let catalog = state.catalog_at(&catalog_version).await?;
    let job_type = Id::parse(&item.job_type)
        .ok()
        .and_then(|id| catalog.job(&id))
        .ok_or_else(Problem::internal)?;
    let attempts_allowed = u32::from(job_type.attempts);
    let policy = crate::firm::policy_view(state, job_type.appointment.policy);
    let notices = crate::acceptance::notices(state, conn, id).await?;
    let working_days_left = match (&item.accept_by, item.state.as_str()) {
        (Some(day), "submitted") => fieldlink_core::Date::parse(day)
            .ok()
            .map(|until| crate::acceptance::working_days_left(state, state.today(), until)),
        _ => None,
    };
    Ok(api::Job {
        item,
        document: row.try_get("document")?,
        catalog_version,
        not_before: row.try_get("not_before")?,
        policy,
        agreed: crate::firm::agreed_of(&row)?,
        day_request: crate::household::open_request(conn, id).await?,
        work_order: crate::work_orders::of_job(conn, id).await?,
        household_link_at: crate::household::live_link_at(conn, id).await?,
        created_at: rfc3339(row.try_get("created_at")?),
        history,
        attempts_allowed,
        visits: crate::visits::views(state, conn, id).await?,
        result: crate::results::named(state, conn, id).await?,
        flags: flags(conn, id).await?,
        notice: notices.last().cloned(),
        notices,
        acceptance: crate::acceptance::acceptance(conn, id).await?,
        objections: crate::acceptance::objections(conn, id).await?,
        marks: crate::acceptance::marks(conn, id).await?,
        returns: u32::try_from(row.try_get::<i16, _>("returns")?).unwrap_or(0),
        working_days_left,
        results: crate::results::entries(state, conn, id).await?,
        money: crate::statements::job_money_view(state, conn, id).await?,
    })
}

/// A job's flags, oldest first, each with its sentence.
async fn flags(conn: &mut PgConnection, job: Uuid) -> ApiResult<Vec<api::Flag>> {
    let rows = sqlx::query(
        "SELECT id, kind, detail, created_at, seen_at FROM job_flag WHERE job_id = $1 ORDER BY id",
    )
    .bind(job)
    .fetch_all(conn)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let detail: Value = row.try_get("detail")?;
        let text = |key: &str| detail[key].as_str().unwrap_or_default();
        let (kind, sentence) = match FlagKind::parse(&row.try_get::<String, _>("kind")?) {
            Some(FlagKind::PhotoKept) => (
                api::FlagKind::PhotoKept,
                explain::flag_photo_kept(text("reason")),
            ),
            Some(FlagKind::JobFailed) => {
                let outcome = Outcome::parse(text("outcome")).ok_or_else(Problem::internal)?;
                (api::FlagKind::JobFailed, explain::flag_job_failed(outcome))
            }
            _ => continue,
        };
        out.push(api::Flag {
            id: row.try_get("id")?,
            kind,
            sentence,
            created_at: rfc3339(row.try_get("created_at")?),
            seen_at: row
                .try_get::<Option<OffsetDateTime>, _>("seen_at")?
                .map(rfc3339),
        });
    }
    Ok(out)
}

/// Reads a job with its document and history.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}", operation_id = "job_read", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The job.", body = api::Job),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn read(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Job>> {
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load(&state, &mut conn, id).await?))
}

/// The domain's answer to „Darf die Firma?" in the interface's shape.
pub fn eligibility(
    state: &AppState,
    catalog: &fieldlink_core::Catalog,
    job_type: &str,
    firm: &str,
    on: fieldlink_core::Date,
) -> Option<api::Eligibility> {
    let job = catalog.job(&fieldlink_core::Id::parse(job_type).ok()?)?;
    let holder = state.firm(firm)?.holder();
    let answer = eligible(catalog, &job.id, &holder, None, on).ok()?;
    serde_json::from_value(serde_json::to_value(answer).ok()?).ok()
}

/// Says which firm does a job and whether it may on the job's due day.
#[utoipa::path(
    get, path = "/api/v1/jobs/{id}/why", operation_id = "job_why", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The assignment and the eligibility answer.", body = api::Why),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn why(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::Why>> {
    let row = sqlx::query("SELECT job_type, catalog_version, postcode, due_day, firm, lot, routing_refusal FROM job WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(Problem::not_found)?;
    let job_type: String = row.try_get("job_type")?;
    let postcode: Option<String> = row.try_get("postcode")?;
    let firm: Option<String> = row.try_get("firm")?;
    let lot: Option<String> = row.try_get("lot")?;
    let due = crate::state::domain_day(row.try_get("due_day")?);
    let firm_name = firm.as_deref().map(|firm| state.firm_name(firm));
    let sentence = match (&firm_name, &lot, postcode.as_deref()) {
        (Some(name), Some(lot), Some(postcode)) => explain::covered(name, postcode, lot),
        (Some(name), Some(lot), None) => {
            format!("Die Standortfreigabe im Los ‚{lot}‘ nennt {name}.")
        }
        (_, _, Some(postcode)) => explain::uncovered(postcode),
        _ => row
            .try_get::<Option<String>, _>("routing_refusal")?
            .unwrap_or_else(|| site_authority::denied().detail().to_owned()),
    };
    let version: String = row.try_get("catalog_version")?;
    let pinned = state.catalog_at(&version).await?;
    let eligibility = firm
        .as_deref()
        .and_then(|firm| eligibility(&state, &pinned, &job_type, firm, due));
    Ok(Json(api::Why {
        assignment: api::Assignment {
            covered: firm.is_some(),
            firm,
            firm_name,
            lot,
            sentence,
        },
        eligibility,
    }))
}

/// Cancels a job; allowed from every state but `cancelled`.
#[utoipa::path(
    post, path = "/api/v1/jobs/{id}/cancel", operation_id = "job_cancel", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer."),),
    request_body = api::CancelRequest,
    responses(
        (status = 200, description = "The cancelled job. It no longer counts in its Paket. `wrong-state` for a job that is submitted, failed, accepted or settled, or cancelled already.", body = api::Job),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn cancel(
    State(state): State<AppState>,
    _: CoordinatorOrSystem,
    by: Command,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::CancelRequest>,
) -> ApiResult<Json<api::Job>> {
    let reason = request.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > 500 || reason.chars().any(char::is_control) {
        return Err(Problem::invalid(explain::cancel_reason()));
    }
    let mut tx = tx::begin(&state.pool).await?;
    // The package before the job, as a call-off locks them.
    let package_id: Option<Uuid> = sqlx::query_scalar("SELECT package_id FROM job WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Problem::not_found)?;
    if let Some(package_id) = package_id {
        sqlx::query("SELECT id FROM package WHERE id = $1 FOR UPDATE")
            .bind(package_id)
            .execute(&mut *tx)
            .await?;
    }
    let row = sqlx::query("SELECT id, reference, state, firm FROM job WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let job = moving(&row)?;
    let firm: Option<String> = row.try_get("firm")?;
    if job.from == JobState::Cancelled {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::already_cancelled(),
        ));
    }
    if matches!(job.from, JobState::Submitted | JobState::Failed) {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::cancel_after_end(),
        ));
    }
    if matches!(job.from, JobState::Accepted | JobState::Settled) {
        return Err(Problem::new(
            ProblemCode::WrongState,
            explain::cancel_after_acceptance(),
        ));
    }
    // The job is locked: a visit either began before this and refuses the cancel,
    // or finds the job cancelled.
    let started: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT started_at FROM visit WHERE job_id = $1 AND state = 'open'")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(started) = started {
        let detail = explain::cancel_while_visiting(&local_time(started));
        return Err(Problem::new(ProblemCode::AlreadyStarted, detail)
            .member("started_at", rfc3339(started)));
    }
    let now = state.clock.now();
    let detail = json!({ "reason": reason });
    let cause = HistoryCause::Cancelled;
    cancel_locked(
        &mut tx,
        &state,
        now,
        job,
        firm.as_deref(),
        package_id,
        cause,
        &detail,
        &by,
    )
    .await?;
    let job = load(&state, &mut tx, id).await?;
    tx.commit().await?;
    tracing::info!(job_id = %id, "job cancelled");
    Ok(Json(job))
}

/// Cancels a job the caller locked, after its package: the assignment goes, the job
/// leaves its package's count, and `job.cancelled` carries `cause`'s label.
#[expect(clippy::too_many_arguments, reason = "one cancel, two callers")]
pub async fn cancel_locked(
    tx: &mut PgConnection,
    state: &AppState,
    now: OffsetDateTime,
    job: Moving,
    firm: Option<&str>,
    package_id: Option<Uuid>,
    cause: HistoryCause,
    detail: &Value,
    by: &Command,
) -> ApiResult<()> {
    sqlx::query("DELETE FROM assignment WHERE job_id = $1")
        .bind(job.id)
        .execute(&mut *tx)
        .await?;
    let firm_name = firm.map(|firm| state.firm_name(firm));
    // Read under the caller's lock: the day that is called off is the one agreed now.
    let row = sqlx::query(
        "SELECT agreed_on, agreed_from, agreed_until, agreed_half, agreed_basis, agreed_revision, took_alternative,
                NULL::date AS alt_day, NULL::time AS alt_from, NULL::time AS alt_until,
                NULL::text AS alt_half
         FROM job WHERE id = $1",
    )
    .bind(job.id)
    .fetch_one(&mut *tx)
    .await?;
    let agreed = crate::firm::agreed_of(&row)?;
    let agreed_on: Option<time::Date> = row.try_get("agreed_on")?;
    let cancelled_at = rfc3339(now);
    // The reason is a person's own words: it stays in the job's history.
    let label = cause.label();
    let event = |job: &Moving| NewEvent {
        job_id: Some(job.id),
        kind: kinds::JOB_CANCELLED,
        subject: job.reference.clone(),
        data: json!({
            "job_id": job.id,
            "reason": label,
            "cancelled_at": cancelled_at,
            "cancelled_by": "client",
            "appointment_called_off": agreed.is_some(),
        }),
    };
    let called_off = agreed.as_ref().zip(agreed_on).map(|(agreed, agreed_on)| {
        let mut data = Appointment {
            reference: &job.reference,
            id: job.id.to_string(),
            status: Status::Cancelled,
            on: crate::state::domain_day(agreed_on),
            slot: match (&agreed.from, &agreed.until, agreed.half_day) {
                (Some(from), Some(until), _) => Some(Slot::Window(from.clone(), until.clone())),
                (_, _, Some(half)) => Some(Slot::Half(half.as_str())),
                _ => None,
            },
            performer: firm_name.as_deref(),
            reason: Some(label.to_owned()),
            responsible: None,
            extension: json!({ "job_id": job.id, "firm": firm }),
        }
        .document();
        // A receiver decides by these whether the call-off came late (§ 58 TKG).
        data["cancelled_at"] = json!(cancelled_at);
        data["cancelled_by"] = json!("client");
        NewEvent {
            job_id: Some(job.id),
            kind: kinds::VISIT_CANCELLED,
            subject: job.reference.clone(),
            data,
        }
    });
    let change = Change {
        to: JobState::Cancelled,
        cause,
        detail,
        by,
    };
    move_jobs(&mut *tx, state, now, &[job], &change, Some(&event)).await?;
    if let Some(called_off) = called_off {
        events::append(&mut *tx, &state.source(), now, by, &[called_off]).await?;
    }
    if let Some(package_id) = package_id {
        packages::after_cancel(&mut *tx, state, package_id).await?;
    }
    Ok(())
}

/// Acknowledges a flag of a job: „Gesehen".
#[utoipa::path(
    post, path = "/api/v1/jobs/{id}/flags/{flag_id}/seen", operation_id = "job_flag_seen", tag = "jobs",
    params(("id" = Uuid, Path, description = "The job."), ("flag_id" = Uuid, Path, description = "The flag."), ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer.")),
    request_body = api::Empty,
    responses(
        (status = 200, description = "The job. Acknowledging again changes nothing.", body = api::Job),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn job_flag_seen(
    State(state): State<AppState>,
    _: Coordinator,
    by: Command,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::Job>> {
    let Path((id, flag)) = path.map_err(|_| Problem::not_found())?;
    let mut tx = tx::begin(&state.pool).await?;
    let row = sqlx::query("SELECT state FROM job WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Problem::not_found)?;
    let seen: Option<Option<OffsetDateTime>> =
        sqlx::query_scalar("SELECT seen_at FROM job_flag WHERE id = $1 AND job_id = $2")
            .bind(flag)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let seen = seen.ok_or_else(Problem::not_found)?;
    if seen.is_none() {
        let now = state.clock.now();
        sqlx::query("UPDATE job_flag SET seen_at = $2 WHERE id = $1")
            .bind(flag)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let job_state = JobState::parse(&row.try_get::<String, _>("state")?);
        let job_state = job_state.ok_or_else(Problem::internal)?;
        let detail =
            json!({ "flag_id": flag, "role": fieldlink_service::Role::Coordinator.as_str() });
        let cause = HistoryCause::FlagSeen;
        crate::visits::history(&mut tx, id, now, job_state, cause, &detail, &by).await?;
    }
    let job = load(&state, &mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(job))
}

/// Reads the events in order.
#[utoipa::path(
    get, path = "/api/v1/events", operation_id = "events", tag = "events",
    params(api::EventQuery),
    responses(
        (status = 200, description = "A page of CloudEvents envelopes in the order they were recorded.", body = api::EventList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn event_list(
    State(state): State<AppState>,
    _: EventReader,
    ApiQuery(query): ApiQuery<api::EventQuery>,
) -> ApiResult<Json<api::EventList>> {
    let limit = page_size(query.limit)?;
    let after = query.after.unwrap_or(0);
    let stored = match &query.subject {
        Some(subject) => events::page_of_subject(&state.pool, subject, after, limit).await?,
        None => events::page(&state.pool, after, limit).await?,
    };
    let next = stored.last().map_or(after, |event| event.seq);
    let items = stored
        .iter()
        .map(|event| serde_json::from_value(event.envelope()).map_err(|_| Problem::internal()))
        .collect::<ApiResult<Vec<api::Event>>>()?;
    Ok(Json(api::EventList { items, next }))
}

/// Says who is asking, for whom the service works and what time it is.
#[utoipa::path(
    get, path = "/api/v1/me", operation_id = "me", tag = "service",
    responses(
        (status = 200, description = "The role, the Auftraggeber and the clock.", body = api::Me),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn me(
    State(state): State<AppState>,
    EventReader(role): EventReader,
    actor: Actor,
) -> Json<api::Me> {
    Json(api::Me {
        role: role.into(),
        auftraggeber: api::AuftraggeberName {
            id: state.directory.auftraggeber.id.as_str().to_owned(),
            name: state.directory.auftraggeber.name.clone(),
        },
        clock: api::Clock {
            now: rfc3339(state.clock.now()),
            simulated: state.clock.is_simulated(),
        },
        development: state.config.is_development(),
        operator: actor.operator().map(|operator| api::Operator {
            id: operator.id.clone(),
            name: operator.name.clone(),
        }),
    })
}

/// The reasons a package is unplaced for, as the interface states them.
pub fn decline_label(code: &str, answer_due: Option<OffsetDateTime>) -> String {
    match package::DeclineReason::parse(code) {
        Some(reason) => reason.label().to_owned(),
        None if code == package::MAIL_NOT_SENT => explain::mail_not_sent().to_owned(),
        None => answer_due.map_or_else(String::new, |due| {
            explain::no_answer(crate::state::day_ending(due))
        }),
    }
}
