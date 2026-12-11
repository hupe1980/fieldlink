//! Arrivals of a spreadsheet: upload, mapping, a check that stores nothing, the
//! commit in one transaction, and the error file.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::multipart::{MultipartError, MultipartRejection};
use axum::extract::{Multipart, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::limits::{MAX_RESULT_ROWS, MAX_UPLOAD_BYTES};
use fieldlink_core::sheet::{
    Defaults, Field, Mapping, Row, check_row, headers_digest, propose_mapping,
};
use fieldlink_core::{Id, explain};
use fieldlink_service::auth::Coordinator;
use fieldlink_service::events::Command;
use fieldlink_service::tx;
use fieldlink_service::{Fault, Problem, ProblemCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row as _};
use time::Duration;
use uuid::Uuid;

use crate::api::{self, ApiId, ApiJson};
use crate::jobs::{Candidate, Store, arrive, clipped};
use crate::state::{ApiResult, AppState};
use crate::{packages, spreadsheet};

/// The mapping value of a column the user chose not to use.
const IGNORE: &str = "ignore";

/// What is kept of a result once the rows are gone.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    summary: api::ArrivalSummary,
    #[serde(default)]
    uncovered: Vec<api::UncoveredPostcode>,
}

/// The counts of a result, as an arrival keeps them.
pub fn kept(result: &api::ArrivalResult) -> Value {
    json!(Kept {
        summary: result.summary.clone(),
        uncovered: result.uncovered.clone()
    })
}

/// An arrival as stored.
struct Arrival {
    id: Uuid,
    file_name: String,
    headers: Vec<String>,
    rows: Vec<Row>,
    row_count: usize,
    choices: BTreeMap<String, Option<String>>,
    remembered: bool,
    job_type: Option<String>,
    committed: bool,
    kept: Option<Kept>,
}

fn parse<T: serde::de::DeserializeOwned>(value: Option<Value>) -> Option<T> {
    value.and_then(|value| serde_json::from_value(value).ok())
}

async fn load(conn: &mut PgConnection, id: Uuid, lock: bool) -> ApiResult<Arrival> {
    let row = if lock {
        sqlx::query(
            "SELECT id, file_name, headers, rows, row_count, mapping, mapping_remembered,
                    job_type, state, summary
             FROM arrival WHERE id = $1 AND source = 'sheet' FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(conn)
        .await?
    } else {
        sqlx::query(
            "SELECT id, file_name, headers, rows, row_count, mapping, mapping_remembered,
                    job_type, state, summary
             FROM arrival WHERE id = $1 AND source = 'sheet'",
        )
        .bind(id)
        .fetch_optional(conn)
        .await?
    };
    let row: PgRow = row.ok_or_else(Problem::not_found)?;
    Ok(Arrival {
        id: row.try_get("id")?,
        file_name: row
            .try_get::<Option<String>, _>("file_name")?
            .unwrap_or_default(),
        headers: parse(row.try_get("headers")?).unwrap_or_default(),
        rows: parse(row.try_get("rows")?).unwrap_or_default(),
        row_count: usize::try_from(row.try_get::<i32, _>("row_count")?).unwrap_or(0),
        choices: parse(row.try_get("mapping")?).unwrap_or_default(),
        remembered: row.try_get("mapping_remembered")?,
        job_type: row.try_get("job_type")?,
        committed: row.try_get::<String, _>("state")? == "committed",
        kept: parse(row.try_get("summary")?),
    })
}

impl Arrival {
    /// The fields of the columns that are mapped to one.
    fn mapping(&self) -> Result<Mapping, Vec<fieldlink_core::Fault>> {
        let mut columns = BTreeMap::new();
        for (column, choice) in &self.choices {
            let field = choice.as_deref().and_then(Field::parse);
            if let (Ok(column), Some(field)) = (column.parse::<usize>(), field) {
                columns.insert(column, field);
            }
        }
        Mapping::new(columns)
    }

    fn defaults(&self) -> Defaults {
        Defaults {
            job_type: self.job_type.as_deref().and_then(|id| Id::parse(id).ok()),
        }
    }

    fn open(&self) -> ApiResult<()> {
        if self.committed {
            return Err(Problem::new(
                ProblemCode::WrongState,
                explain::arrival_committed(),
            ));
        }
        Ok(())
    }

    /// Every row checked as the document a client system would send.
    fn candidates(&self, state: &AppState, mapping: &Mapping) -> Vec<Candidate> {
        let today = state.today();
        let defaults = self.defaults();
        let reference_column = mapping.column(Field::Reference);
        self.rows
            .iter()
            .map(|row| {
                let reference_cell = reference_column.map(|column| {
                    (
                        column,
                        self.headers.get(column).cloned().unwrap_or_default(),
                    )
                });
                let reference = reference_column
                    .and_then(|column| row.cells.get(column))
                    .map(|cell| cell.trim())
                    .filter(|cell| !cell.is_empty())
                    .map(clipped);
                let checked = check_row(
                    &state.catalog,
                    row,
                    &self.headers,
                    mapping,
                    &defaults,
                    today,
                )
                .map_err(|faults| {
                    faults
                        .into_iter()
                        .map(|fault| api::RowFault {
                            field: fault.field,
                            column: fault.column,
                            header: fault.header,
                            value: fault.value,
                            code: fault.code.as_str().to_owned(),
                            sentence: fault.sentence,
                        })
                        .collect()
                });
                Candidate {
                    row: Some(row.number),
                    index: None,
                    reference,
                    reference_cell,
                    checked,
                }
            })
            .collect()
    }

    /// The mapping, complete enough to check rows with; otherwise the refusal that
    /// names each field still without a column.
    fn usable_mapping(&self, state: &AppState) -> ApiResult<Mapping> {
        let as_problem = |detail: String, faults: Vec<fieldlink_core::Fault>| {
            let faults = faults
                .into_iter()
                .map(|fault| Fault {
                    field: fault.field,
                    code: fault.code.as_str().to_owned(),
                    sentence: fault.sentence,
                })
                .collect();
            Problem::invalid(detail).faults(faults)
        };
        let mapping = self
            .mapping()
            .map_err(|faults| as_problem(explain::mapping_invalid(), faults))?;
        mapping
            .check(&state.catalog, &self.defaults())
            .map_err(|faults| as_problem(explain::mapping_incomplete(), faults))?;
        Ok(mapping)
    }

    async fn view(&self, state: &AppState, conn: &mut PgConnection) -> ApiResult<api::ArrivalView> {
        let headers = self
            .headers
            .iter()
            .enumerate()
            .map(|(index, header)| api::ArrivalHeader {
                index,
                header: header.clone(),
                sample: self
                    .rows
                    .iter()
                    .filter_map(|row| row.cells.get(index))
                    .map(|cell| cell.trim())
                    .filter(|cell| !cell.is_empty())
                    .take(3)
                    .map(clipped)
                    .collect(),
            })
            .collect();
        let missing = self.mapping().map_or_else(
            |_| Vec::new(),
            |mapping| mapping.missing_required(&state.catalog, &self.defaults()),
        );
        let packages = if self.committed {
            Some(packages::select(conn, state, Some(self.id), None).await?)
        } else {
            None
        };
        Ok(api::ArrivalView {
            id: self.id,
            source: "sheet".to_owned(),
            file_name: self.file_name.clone(),
            rows: self.row_count,
            headers,
            mapping: json!(self.choices),
            mapping_remembered: self.remembered,
            job_type: self.job_type.clone(),
            job_types: state
                .catalog
                .jobs()
                .values()
                .map(|job| api::JobTypeName {
                    id: job.id.as_str().to_owned(),
                    name: job.name.clone(),
                })
                .collect(),
            missing_required: missing
                .into_iter()
                .map(|field| field.as_str().to_owned())
                .collect(),
            state: if self.committed { "committed" } else { "open" }.to_owned(),
            summary: self
                .kept
                .as_ref()
                .filter(|_| self.committed)
                .map(|kept| kept.summary.clone()),
            packages,
        })
    }
}

/// The bytes and the name of the `file` field, read under the upload limit. Parts
/// of another name count towards it: they are read too.
async fn uploaded(mut multipart: Multipart) -> ApiResult<(String, Vec<u8>)> {
    let too_large = || Problem::new(ProblemCode::Limit, explain::upload_too_large());
    // The route's own limit on the whole request ends the reading the same way.
    let unreadable = |error: MultipartError| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large()
        } else {
            Problem::invalid(explain::no_file())
        }
    };
    let mut other = 0_usize;
    while let Some(mut field) = multipart.next_field().await.map_err(unreadable)? {
        if field.name() != Some("file") {
            while let Some(chunk) = field.chunk().await.map_err(unreadable)? {
                other += chunk.len();
                if other > MAX_UPLOAD_BYTES {
                    return Err(too_large());
                }
            }
            continue;
        }
        let name: String = field
            .file_name()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(unreadable)? {
            if other + bytes.len() + chunk.len() > MAX_UPLOAD_BYTES {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((name, bytes));
    }
    Err(Problem::invalid(explain::no_file()))
}

/// Uploads a spreadsheet. Nothing becomes a job before the commit.
#[utoipa::path(
    post, path = "/api/v1/arrivals", operation_id = "arrival_upload", tag = "arrivals",
    params(("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer."),),
    request_body(content = api::Upload, content_type = "multipart/form-data"),
    responses(
        (status = 200, description = "The columns with the mapping proposed from the headers, or remembered from an earlier file with the same headers.", body = api::ArrivalView),
        (status = "default", description = "A refusal: `unsupported-file`, or `limit` naming the limit.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn upload(
    State(state): State<AppState>,
    _: Coordinator,
    multipart: Result<Multipart, MultipartRejection>,
) -> ApiResult<Json<api::ArrivalView>> {
    let multipart = multipart.map_err(|_| Problem::invalid(explain::no_file()))?;
    let (file_name, bytes) = uploaded(multipart).await?;
    // Decoding a large workbook is work for a thread that may block.
    let sheet = tokio::task::spawn_blocking(move || spreadsheet::read(&bytes))
        .await
        .map_err(|_| Problem::internal())??;

    let digest = headers_digest(&sheet.headers);
    let remembered: Option<Value> =
        sqlx::query_scalar("SELECT mapping FROM mapping WHERE headers_digest = $1")
            .bind(&digest)
            .fetch_optional(&state.pool)
            .await?;
    let remembered: Option<BTreeMap<String, Option<String>>> =
        remembered.and_then(|value| serde_json::from_value(value).ok());
    let proposed = propose_mapping(&sheet.headers);
    let choices: BTreeMap<String, Option<String>> = (0..sheet.headers.len())
        .map(|column| {
            let choice = match &remembered {
                Some(remembered) => remembered.get(&column.to_string()).cloned().flatten(),
                None => proposed
                    .columns()
                    .get(&column)
                    .map(|field| field.as_str().to_owned()),
            };
            (column.to_string(), choice)
        })
        .collect();
    let only_job_type = (state.catalog.jobs().len() == 1)
        .then(|| {
            state
                .catalog
                .jobs()
                .keys()
                .next()
                .map(|id| id.as_str().to_owned())
        })
        .flatten();

    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO arrival (id, source, file_name, headers, rows, row_count, mapping,
                              mapping_remembered, job_type, state, created_at)
         VALUES ($1, 'sheet', $2, $3, $4, $5, $6, $7, $8, 'open', $9)",
    )
    .bind(id)
    .bind(&file_name)
    .bind(json!(sheet.headers))
    .bind(json!(sheet.rows))
    .bind(i32::try_from(sheet.rows.len()).unwrap_or(i32::MAX))
    .bind(json!(choices))
    .bind(remembered.is_some())
    .bind(&only_job_type)
    .bind(state.clock.now())
    .execute(&state.pool)
    .await?;
    tracing::info!(arrival_id = %id, rows = sheet.rows.len(), columns = sheet.headers.len(), "spreadsheet uploaded");
    let mut conn = state.pool.acquire().await?;
    let arrival = load(&mut conn, id, false).await?;
    Ok(Json(arrival.view(&state, &mut conn).await?))
}

/// Reads an arrival: its columns and mapping, and once committed its counts and packages.
#[utoipa::path(
    get, path = "/api/v1/arrivals/{id}", operation_id = "arrival_read", tag = "arrivals",
    params(("id" = Uuid, Path, description = "The arrival.")),
    responses(
        (status = 200, description = "The arrival.", body = api::ArrivalView),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn read(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::ArrivalView>> {
    let mut conn = state.pool.acquire().await?;
    let arrival = load(&mut conn, id, false).await?;
    Ok(Json(arrival.view(&state, &mut conn).await?))
}

/// Confirms a mapping. It is remembered for files with the same headers.
#[utoipa::path(
    put, path = "/api/v1/arrivals/{id}/mapping", operation_id = "arrival_map", tag = "arrivals",
    params(("id" = Uuid, Path, description = "The arrival.")),
    request_body = api::MappingRequest,
    responses(
        (status = 200, description = "The arrival with the mapping and what it still lacks.", body = api::ArrivalView),
        (status = "default", description = "A refusal; a field mapped to two columns is named in `faults`.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn map(
    State(state): State<AppState>,
    _: Coordinator,
    ApiId(id): ApiId,
    ApiJson(request): ApiJson<api::MappingRequest>,
) -> ApiResult<Json<api::ArrivalView>> {
    let mut tx = tx::begin(&state.pool).await?;
    let mut arrival = load(&mut tx, id, true).await?;
    arrival.open()?;
    let mut choices: BTreeMap<String, Option<String>> = (0..arrival.headers.len())
        .map(|column| (column.to_string(), None))
        .collect();
    for (column, choice) in request.mapping {
        let known = choice
            .as_deref()
            .is_none_or(|c| c == IGNORE || Field::parse(c).is_some());
        match choices.get_mut(&column) {
            Some(slot) if known => *slot = choice,
            Some(_) => return Err(Problem::invalid(explain::mapping_invalid())),
            None => return Err(Problem::invalid(explain::unknown_column())),
        }
    }
    if let Some(job_type) = &request.job_type
        && state.job_type(job_type).is_none()
    {
        return Err(Problem::invalid(explain::unknown_job_type()));
    }
    arrival.choices = choices;
    arrival.job_type = request.job_type.or(arrival.job_type);
    if let Err(faults) = arrival.mapping() {
        let faults = faults
            .into_iter()
            .map(|f| Fault {
                field: f.field,
                code: f.code.as_str().to_owned(),
                sentence: f.sentence,
            })
            .collect();
        return Err(Problem::invalid(explain::mapping_invalid()).faults(faults));
    }
    let now = state.clock.now();
    sqlx::query("UPDATE arrival SET mapping = $2, job_type = $3 WHERE id = $1")
        .bind(id)
        .bind(json!(arrival.choices))
        .bind(&arrival.job_type)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO mapping (headers_digest, mapping, updated_at) VALUES ($1, $2, $3)
         ON CONFLICT (headers_digest) DO UPDATE
         SET mapping = EXCLUDED.mapping, updated_at = EXCLUDED.updated_at",
    )
    .bind(headers_digest(&arrival.headers))
    .bind(json!(arrival.choices))
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let view = arrival.view(&state, &mut tx).await?;
    tx.commit().await?;
    Ok(Json(view))
}

/// Checks every row and stores nothing.
#[utoipa::path(
    post, path = "/api/v1/arrivals/{id}/check", operation_id = "arrival_check", tag = "arrivals",
    params(("id" = Uuid, Path, description = "The arrival.")),
    responses(
        (status = 200, description = "What would become of each row. No job, Paket or event exists afterwards.", body = api::ArrivalResult),
        (status = "default", description = "A refusal; a mapping that lacks a required column names each in `faults`.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn check(
    State(state): State<AppState>,
    _: Coordinator,
    by: Command,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::ArrivalResult>> {
    let mut conn = state.pool.acquire().await?;
    let arrival = load(&mut conn, id, false).await?;
    drop(conn);
    arrival.open()?;
    let mapping = arrival.usable_mapping(&state)?;
    let mut result = arrive(
        &state,
        None,
        arrival.candidates(&state, &mapping),
        MAX_RESULT_ROWS,
        &by,
    )
    .await?;
    result.arrival_id = Some(id);
    Ok(Json(result))
}

/// Imports the rows that are ready, in one transaction; committing again creates nothing.
#[utoipa::path(
    post, path = "/api/v1/arrivals/{id}/commit", operation_id = "arrival_commit", tag = "arrivals",
    params(
        ("id" = Uuid, Path, description = "The arrival."),
        ("Idempotency-Key" = Option<String>, Header, description = "Names the request, so that a repetition gets the first answer."),
    ),
    responses(
        (status = 200, description = "What became of each row, and the proposed Pakete. A second commit answers with the counts of the first and the Pakete as they are now.", body = api::ArrivalResult),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn commit(
    State(state): State<AppState>,
    _: Coordinator,
    by: Command,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::ArrivalResult>> {
    let mut tx = tx::begin(&state.pool).await?;
    // The lock makes two commits of one arrival take turns; the second finds it done.
    let arrival = load(&mut tx, id, true).await?;
    if arrival.committed {
        let kept = arrival.kept.ok_or_else(Problem::internal)?;
        return Ok(Json(api::ArrivalResult {
            arrival_id: Some(id),
            dry_run: false,
            summary: kept.summary,
            rows: Vec::new(),
            truncated: None,
            uncovered: kept.uncovered,
            packages: Some(packages::select(&mut tx, &state, Some(id), None).await?),
        }));
    }
    let mapping = arrival.usable_mapping(&state)?;
    let candidates = arrival.candidates(&state, &mapping);
    let result = arrive(
        &state,
        Some(Store {
            tx: &mut tx,
            arrival: id,
            plan: None,
        }),
        candidates,
        MAX_RESULT_ROWS,
        &by,
    )
    .await?;
    sqlx::query("UPDATE arrival SET state = 'committed', rows = NULL, summary = $2 WHERE id = $1")
        .bind(id)
        .bind(kept(&result))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(
        arrival_id = %id,
        created = result.summary.created,
        existing = result.summary.existing,
        conflict = result.summary.conflict,
        refused = result.summary.refused,
        "spreadsheet committed"
    );
    Ok(Json(result))
}

/// A cell that a spreadsheet would read as a formula, made text.
pub fn neutralised(cell: &str) -> String {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{cell}")
    } else {
        cell.to_owned()
    }
}

/// The error file: UTF-8 with a byte-order mark, semicolons, the original columns
/// of the rows that are not ready plus `Zeile` and `Fehler`.
fn error_file(arrival: &Arrival, result: &api::ArrivalResult) -> ApiResult<Vec<u8>> {
    let mut out = Vec::from(&b"\xEF\xBB\xBF"[..]);
    {
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b';')
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut out);
        let failed = |_| Problem::internal();
        let mut head: Vec<String> = arrival
            .headers
            .iter()
            .map(|header| neutralised(header))
            .collect();
        head.extend(["Zeile".to_owned(), "Fehler".to_owned()]);
        writer.write_record(&head).map_err(failed)?;
        let by_number: BTreeMap<u32, &Row> =
            arrival.rows.iter().map(|row| (row.number, row)).collect();
        for faulty in &result.rows {
            let Some(number) = faulty.row else { continue };
            // A row whose job exists already is nothing to correct.
            if faulty.faults.is_empty() {
                continue;
            }
            let cells = by_number
                .get(&number)
                .map_or(&[][..], |row| row.cells.as_slice());
            let mut record: Vec<String> = (0..arrival.headers.len())
                .map(|column| neutralised(cells.get(column).map_or("", String::as_str)))
                .collect();
            record.push(number.to_string());
            let sentences: Vec<String> = faulty
                .faults
                .iter()
                .map(|fault| match &fault.header {
                    Some(header) => format!("{header}: {}", fault.sentence),
                    None => fault.sentence.clone(),
                })
                .collect();
            record.push(neutralised(&sentences.join(" ")));
            writer.write_record(&record).map_err(failed)?;
        }
        writer.flush().map_err(|_| Problem::internal())?;
    }
    Ok(out)
}

/// Downloads the rows that are not ready, with their faults, as a spreadsheet.
#[utoipa::path(
    get, path = "/api/v1/arrivals/{id}/errors.csv", operation_id = "arrival_errors", tag = "arrivals",
    params(("id" = Uuid, Path, description = "The arrival.")),
    responses(
        (status = 200, description = "UTF-8 with a byte-order mark, `;` between cells: the original columns of the faulty rows plus `Zeile` and `Fehler`. A cell a spreadsheet would read as a formula begins with `'`.", body = String, content_type = "text/csv"),
        (status = "default", description = "A refusal; `wrong-state` once the arrival is committed.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn errors(
    State(state): State<AppState>,
    _: Coordinator,
    by: Command,
    ApiId(id): ApiId,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await?;
    let arrival = load(&mut conn, id, false).await?;
    drop(conn);
    arrival.open()?;
    let mapping = arrival.usable_mapping(&state)?;
    let result = arrive(
        &state,
        None,
        arrival.candidates(&state, &mapping),
        usize::MAX,
        &by,
    )
    .await?;
    let mut response = error_file(&arrival, &result)?.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"fehlerliste.csv\""),
    );
    Ok(response)
}

/// Forgets uploads that were never committed, seven days after they came.
pub async fn purge(state: &AppState) -> ApiResult<u64> {
    let gone = sqlx::query("DELETE FROM arrival WHERE state = 'open' AND created_at < $1")
        .bind(state.clock.now() - Duration::days(7))
        .execute(&state.pool)
        .await?;
    Ok(gone.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_that_could_be_a_formula_opens_as_text() {
        for (cell, safe) in [
            ("=HYPERLINK(\"http://x\")", "'=HYPERLINK(\"http://x\")"),
            ("+49 251 1234", "'+49 251 1234"),
            ("-1", "'-1"),
            ("@SUM(A1)", "'@SUM(A1)"),
            ("\tx", "'\tx"),
            ("\rx", "'\rx"),
            ("Hauptstraße 12", "Hauptstraße 12"),
            ("12-14", "12-14"),
            ("", ""),
        ] {
            assert_eq!(neutralised(cell), safe);
        }
    }
}
