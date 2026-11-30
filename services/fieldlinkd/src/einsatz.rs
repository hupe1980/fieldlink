//! Einsatz, the Monteur's application: his day and a job with its steps. Every query
//! takes the Monteur from the credential; a job that is not his is unknown to him.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use fieldlink_core::limits::MAX_PHOTO_BYTES;
use fieldlink_core::{Date, KeepReason, Outcome, explain, photo};
use fieldlink_service::Problem;
use fieldlink_service::auth::Einsatz;
use sqlx::Row as _;
use time::OffsetDateTime;

use crate::api::{self, ApiId, ApiQuery};
use crate::photos;
use crate::state::{ApiResult, AppState, catalog_sources, domain_day, rfc3339};
use crate::visits::{self, Which, firm_and_person, job_type_at};

fn label(code: &str, label: &str) -> api::Label {
    api::Label {
        code: code.to_owned(),
        label: label.to_owned(),
    }
}

fn clock(state: &AppState) -> api::Clock {
    api::Clock {
        now: rfc3339(state.clock.now()),
        simulated: state.clock.is_simulated(),
    }
}

/// How a visit can end without the work, from the domain crate's table.
fn outcomes() -> Vec<api::OutcomeDef> {
    Outcome::ALL
        .into_iter()
        .map(|outcome| api::OutcomeDef {
            code: match outcome {
                Outcome::NoAccess => api::OutcomeCode::NoAccess,
                Outcome::NobodyHome => api::OutcomeCode::NobodyHome,
                Outcome::Finding => api::OutcomeCode::Finding,
                Outcome::Aborted => api::OutcomeCode::Aborted,
            },
            label: outcome.label().to_owned(),
            photo: match outcome.photo() {
                fieldlink_core::PhotoRule::Required => api::PhotoRule::Required,
                fieldlink_core::PhotoRule::Optional => api::PhotoRule::Optional,
            },
            ends_job: outcome.ends_job(),
            responsible: outcome
                .party()
                .map(|party| label(party.as_str(), party.label())),
            reasons: outcome
                .reasons()
                .iter()
                .map(|reason| api::OutcomeReasonDef {
                    code: reason.as_str().to_owned(),
                    label: reason.label().to_owned(),
                    responsible: label(reason.party().as_str(), reason.party().label()),
                    needs_note: reason.needs_note(),
                })
                .collect(),
        })
        .collect()
}

fn keep_reasons() -> Vec<api::KeepReasonDef> {
    KeepReason::ALL
        .into_iter()
        .map(|reason| api::KeepReasonDef {
            code: match reason {
                KeepReason::TooDark => api::KeepCode::TooDark,
                KeepReason::NoSpace => api::KeepCode::NoSpace,
                KeepReason::Glare => api::KeepCode::Glare,
                KeepReason::Other => api::KeepCode::Other,
            },
            label: reason.label().to_owned(),
            needs_note: reason.needs_note(),
        })
        .collect()
}

/// Says whose Einsatz this is and how a visit can end.
#[utoipa::path(
    get, path = "/api/v1/einsatz", operation_id = "einsatz_home", tag = "einsatz",
    responses(
        (status = 200, description = "The Monteur, his firm, his days, the outcomes with their reasons, the reasons for keeping a photo and the limits of one.", body = api::EinsatzHome),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn einsatz_home(
    State(state): State<AppState>,
    who: Einsatz,
) -> ApiResult<Json<api::EinsatzHome>> {
    let (firm, person) = firm_and_person(&state, &who.firm, &who.person)?;
    let expires: OffsetDateTime =
        sqlx::query_scalar("SELECT expires_at FROM monteur_link WHERE id = $1")
            .bind(who.link_id)
            .fetch_one(&state.pool)
            .await?;
    let days = sqlx::query(
        "SELECT a.day, COUNT(*) AS open FROM assignment a JOIN job j ON j.id = a.job_id
         WHERE a.monteur_id = $1 AND j.state = 'placed' GROUP BY a.day ORDER BY a.day",
    )
    .bind(who.monteur_id)
    .fetch_all(&state.pool)
    .await?;
    let days = days
        .iter()
        .map(|row| {
            Ok(api::EinsatzDayCount {
                day: domain_day(row.try_get("day")?).iso(),
                open: u32::try_from(row.try_get::<i64, _>("open")?).unwrap_or(u32::MAX),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    let name = |name: &str| api::NameOnly {
        name: name.to_owned(),
    };
    Ok(Json(api::EinsatzHome {
        person: name(&person.holder.name),
        firm: name(&firm.name),
        auftraggeber: name(&state.directory.auftraggeber.name),
        link_expires_at: rfc3339(expires),
        clock: clock(&state),
        development: state.config.is_development(),
        today: state.today().iso(),
        days,
        outcomes: outcomes(),
        keep_reasons: keep_reasons(),
        limits: api::EinsatzLimits {
            photo_bytes: u32::try_from(MAX_PHOTO_BYTES).unwrap_or(u32::MAX),
            photo_max_side: photo::MAX_EDGE,
            photo_min_long_side: photo::MIN_LONG_EDGE,
            retakes_before_keep: u32::from(photo::RETAKES_BEFORE_KEEP),
            dark_below: u32::from(photo::DARK_BELOW),
        },
    }))
}

/// Lists his jobs of a day by building.
#[utoipa::path(
    get, path = "/api/v1/einsatz/jobs", operation_id = "einsatz_day", tag = "einsatz",
    params(api::EinsatzDayQuery),
    responses(
        (status = 200, description = "His open jobs assigned for the day and those he ended on it.", body = api::EinsatzDay),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn einsatz_day(
    State(state): State<AppState>,
    who: Einsatz,
    ApiQuery(query): ApiQuery<api::EinsatzDayQuery>,
) -> ApiResult<Json<api::EinsatzDay>> {
    let day = match query.day.as_deref() {
        None => state.today(),
        Some(day) => Date::parse(day).map_err(|_| Problem::invalid(explain::not_a_day()))?,
    };
    let which = Which {
        job: None,
        assigned_for: Some(day),
        ended_on: Some(day),
        visited: None,
    };
    let mut conn = state.pool.acquire().await?;
    let jobs = visits::his_jobs(&state, &mut conn, who.monteur_id, which).await?;
    let mut buildings: Vec<api::EinsatzBuilding> = Vec::new();
    let site_jobs: Vec<_> = jobs
        .iter()
        .filter(|job| job.document.get("site_ref").is_some())
        .map(|job| job.job.id)
        .collect();
    let withheld =
        crate::site_authority::withheld(&state, &mut conn, &mut None, &site_jobs, &who.firm)
            .await?;
    let mut previous_site = None;
    for job in jobs {
        let site = job
            .document
            .get("site_ref")
            .and_then(serde_json::Value::as_str);
        if withheld.contains(&job.job.id) {
            continue;
        }
        let same = buildings.last_mut().filter(|building| {
            previous_site.as_deref() == site
                && (
                    &building.street,
                    &building.house_number,
                    &building.addition,
                    &building.postcode,
                ) == (&job.street, &job.house_number, &job.addition, &job.postcode)
        });
        previous_site = site.map(str::to_owned);
        match same {
            Some(building) => building.jobs.push(job.job),
            None => buildings.push(api::EinsatzBuilding {
                location_label: job.location_label,
                street: job.street,
                house_number: job.house_number,
                addition: job.addition,
                postcode: job.postcode,
                town: job.town,
                jobs: vec![job.job],
            }),
        }
    }
    Ok(Json(api::EinsatzDay {
        day: day.iso(),
        buildings,
    }))
}

/// Lists the serials of his open assigned jobs, for matching a scan.
#[utoipa::path(
    get, path = "/api/v1/einsatz/serials", operation_id = "einsatz_serials", tag = "einsatz",
    responses(
        (status = 200, description = "The serials with their jobs and days.", body = api::EinsatzSerialList),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn einsatz_serials(
    State(state): State<AppState>,
    who: Einsatz,
) -> ApiResult<Json<api::EinsatzSerialList>> {
    let rows = sqlx::query(
        "SELECT j.id, j.serial, a.day FROM assignment a JOIN job j ON j.id = a.job_id
         WHERE a.monteur_id = $1 AND j.state = 'placed' AND j.serial IS NOT NULL
         ORDER BY a.day, j.id LIMIT 5000",
    )
    .bind(who.monteur_id)
    .fetch_all(&state.pool)
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            Ok(api::EinsatzSerial {
                job_id: row.try_get("id")?,
                serial: row.try_get("serial")?,
                day: domain_day(row.try_get("day")?).iso(),
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Json(api::EinsatzSerialList { items }))
}

/// Reads one of his jobs with its steps.
#[utoipa::path(
    get, path = "/api/v1/einsatz/jobs/{id}", operation_id = "einsatz_job", tag = "einsatz",
    params(("id" = Uuid, Path, description = "The job.")),
    responses(
        (status = 200, description = "The job, the steps of its job type and the photos of his open visit. A job that is not his is `not-found`, as an unknown one is.", body = api::EinsatzJobDetail),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn einsatz_job(
    State(state): State<AppState>,
    who: Einsatz,
    ApiId(id): ApiId,
) -> ApiResult<Json<api::EinsatzJobDetail>> {
    let which = Which {
        job: Some(id),
        assigned_for: None,
        ended_on: Some(state.today()),
        visited: None,
    };
    let mut conn = state.pool.acquire().await?;
    let job = visits::his_jobs(&state, &mut conn, who.monteur_id, which)
        .await?
        .pop()
        .ok_or_else(Problem::not_found)?;
    if job.document.get("site_ref").is_some() {
        crate::site_authority::check(&state, &mut conn, id, &who.firm).await?;
    }
    let (catalog, job_type) =
        job_type_at(&state, &job.job.catalog_version, &job.job.job_type).await?;
    let facts = crate::results::JobFacts {
        id,
        reference: String::new(),
        catalog_version: job.job.catalog_version.clone(),
        document: job.document.clone(),
    };
    let registers = facts
        .registers(&job_type)
        .into_iter()
        .map(|register| api::Register {
            code: register.code,
            unit: match register.unit {
                fieldlink_core::Unit::KWh => api::Unit::KWh,
                fieldlink_core::Unit::M3 => api::Unit::M3,
            },
        })
        .collect();
    let stated: Vec<String> = job
        .document
        .get("facts")
        .and_then(|facts| serde_json::from_value(facts.clone()).ok())
        .unwrap_or_default();
    let steps = serde_json::to_value(&job_type.steps)
        .and_then(serde_json::from_value)
        .map_err(|_| Problem::internal())?;
    let photos = match &job.job.visit {
        Some(visit) => photos::of_visit(&mut conn, visit.id).await?,
        None => Vec::new(),
    };
    let allowed_outcomes = job_type
        .profile()
        .allowed_outcomes
        .iter()
        .map(|outcome| match outcome {
            fieldlink_core::visit::Outcome::NoAccess => api::OutcomeCode::NoAccess,
            fieldlink_core::visit::Outcome::NobodyHome => api::OutcomeCode::NobodyHome,
            fieldlink_core::visit::Outcome::Finding => api::OutcomeCode::Finding,
            fieldlink_core::visit::Outcome::Aborted => api::OutcomeCode::Aborted,
        })
        .collect();
    Ok(Json(api::EinsatzJobDetail {
        allowed_outcomes,
        location_label: job.location_label,
        street: job.street,
        house_number: job.house_number,
        addition: job.addition,
        postcode: job.postcode,
        town: job.town,
        registers,
        facts: stated,
        sharp_threshold: catalog.sharp_threshold(),
        steps,
        photos,
        job: job.job,
    }))
}

/// Reads the files of a catalogue version one of his jobs is decided under.
#[utoipa::path(
    get, path = "/api/v1/einsatz/catalogs/{version}", operation_id = "einsatz_catalog", tag = "einsatz",
    params(("version" = String, Path, description = "`sha256:` and 64 hex digits.")),
    responses(
        (status = 200, description = "What the domain function compiles. A version never changes: `Cache-Control: private, max-age=31536000, immutable`.", body = api::CatalogFiles),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn einsatz_catalog(
    State(state): State<AppState>,
    who: Einsatz,
    Path(version): Path<String>,
) -> ApiResult<Response> {
    // Only the versions of jobs within his reach: assigned to him, or visited by him.
    let his: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM job j JOIN assignment a ON a.job_id = j.id
             WHERE a.monteur_id = $1 AND j.catalog_version = $2
             UNION ALL
             SELECT 1 FROM visit v WHERE v.monteur_id = $1 AND v.catalog_version = $2)",
    )
    .bind(who.monteur_id)
    .bind(&version)
    .fetch_one(&state.pool)
    .await?;
    if !his {
        return Err(Problem::not_found());
    }
    let files = catalog_sources(&state.pool, &version)
        .await?
        .ok_or_else(Problem::not_found)?;
    let files = files
        .into_iter()
        .map(|file| api::CatalogFile {
            path: file.path,
            text: file.text,
        })
        .collect();
    let mut response = Json(api::CatalogFiles { version, files }).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    Ok(response)
}
