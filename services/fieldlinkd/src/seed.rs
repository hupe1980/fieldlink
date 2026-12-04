//! The performance data of development mode, in one call: jobs waiting for
//! acceptance, a statement of 500 lines and a job with ten photos, cloned from the
//! sample road's submitted job so that every row is one the service could have made.

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::Request;
use fieldlink_core::accept;
use fieldlink_service::{Problem, tx};
use serde_json::json;
use sqlx::Row as _;
use tower::ServiceExt as _;
use uuid::Uuid;

use crate::api::{self, ApiJson};
use crate::dev::NotCrossSite;
use crate::state::{ApiResult, AppState, sql_date};

/// Jobs that wait for acceptance.
const WAITING: usize = 60;
/// Accepted jobs of the current week: one open statement of this many lines.
const LINES: usize = 500;
/// Failed visits of the job with ten photos, each with its outcome photo, beside the
/// two photos of its submission.
const FAILED_VISITS: usize = 8;

/// Fills the performance data of the screens' budgets.
#[utoipa::path(
    post, path = "/api/v1/dev/seed-performance", operation_id = "dev_seed_performance", tag = "development",
    request_body = api::Empty,
    responses(
        (status = 200, description = "Plays the road until submitted if needed, then adds 60 jobs waiting for acceptance (`PERF-W…`), 500 accepted jobs of this week, which make one open statement of 500 lines (`PERF-S…`), and `PERF-FOTO`, a job with ten photos. Development mode only.", body = api::SeedReport),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
#[allow(
    clippy::too_many_lines,
    reason = "one row of each kind, cloned in turn"
)]
pub async fn dev_seed_performance(
    State(state): State<AppState>,
    _: NotCrossSite,
    ApiJson(_request): ApiJson<api::Empty>,
) -> ApiResult<Json<api::SeedReport>> {
    if state.dev_tokens.is_none() {
        return Err(Problem::not_found());
    }
    let app = crate::router(state.clone());
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/dev/play")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "until": "submitted" }).to_string()))
        .map_err(|_| Problem::internal())?;
    let played = app
        .oneshot(request)
        .await
        .map_err(|_| Problem::internal())?;
    if !played.status().is_success() {
        return Err(Problem::internal());
    }
    let mut tx = tx::begin(&state.pool).await?;
    let template = sqlx::query(
        "SELECT j.id, j.job_type, j.catalog_version, j.document, j.document_digest, j.postcode,
                j.street, j.house_number, j.addition, j.town, j.customer_name, j.serial,
                j.not_before, j.due, j.due_day, j.firm, j.lot, j.package_id, j.arrival_id,
                v.id AS visit_id, v.monteur_id, v.person, v.started_link, v.captures,
                v.completeness, v.end_digest, v.eligibility,
                r.shape, r.document AS result, r.digest AS result_digest
         FROM job j JOIN visit v ON v.job_id = j.id AND v.state = 'submitted'
         JOIN result r ON r.visit_id = v.id
         WHERE j.reference = 'PM-4712'
         ORDER BY v.ended_at DESC LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::internal)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM job WHERE reference = 'PERF-FOTO')")
            .fetch_one(&mut *tx)
            .await?;
    if exists {
        tx.commit().await?;
        return Ok(Json(api::SeedReport {
            waiting: 0,
            statement_id: None,
            photo_job_id: None,
        }));
    }
    let photo = sqlx::query(
        "SELECT digest, bytes, width, height, sharpness, brightness, threshold FROM photo
         WHERE visit_id = $1 ORDER BY upload LIMIT 1",
    )
    .bind(template.try_get::<Uuid, _>("visit_id")?)
    .fetch_one(&mut *tx)
    .await?;
    let now = state.clock.now();
    let today = state.today();
    let firm: String = template.try_get("firm")?;
    let terms = crate::acceptance::job_terms(&state, &mut tx, template.try_get("id")?).await?;
    let accept_by = accept::accept_by(today, terms.acceptance_working_days, |day| {
        state.is_holiday(day)
    });
    let mut references: Vec<(String, &str)> = (1..=WAITING)
        .map(|n| (format!("PERF-W{n:04}"), "submitted"))
        .collect();
    references.extend((1..=LINES).map(|n| (format!("PERF-S{n:04}"), "accepted")));
    references.push(("PERF-FOTO".to_owned(), "submitted"));
    let mut photo_job = None;
    for (reference, job_state) in &references {
        let job = Uuid::now_v7();
        let photos = reference == "PERF-FOTO";
        let mut document: serde_json::Value = template.try_get("document")?;
        document["reference"] = json!(reference);
        sqlx::query(
            "INSERT INTO job (id, reference, job_type, catalog_version, document, document_digest,
                              postcode, street, house_number, addition, town, customer_name,
                              serial, not_before, due, due_day, firm, lot, package_id, state,
                              failed_visits, ended_at, arrival_id, created_at)
             SELECT $1, $2, job_type, catalog_version, $3, document_digest, postcode, street,
                    house_number, addition, town, customer_name, serial, not_before, due,
                    due_day, firm, lot, package_id, $4, $5, $6, arrival_id, $6
             FROM job WHERE id = $7",
        )
        .bind(job)
        .bind(reference)
        .bind(&document)
        .bind(job_state)
        .bind(if photos {
            i16::try_from(FAILED_VISITS).unwrap_or(0)
        } else {
            0
        })
        .bind(now)
        .bind(template.try_get::<Uuid, _>("id")?)
        .execute(&mut *tx)
        .await?;
        let mut attempt: i16 = 1;
        if photos {
            photo_job = Some(job);
            for _ in 0..FAILED_VISITS {
                let visit = Uuid::now_v7();
                let digest: String = photo.try_get("digest")?;
                insert_visit(&mut tx, &template, job, visit, attempt, Some(&digest), now).await?;
                insert_photo(&mut tx, &photo, visit, now).await?;
                attempt += 1;
            }
        }
        let visit = Uuid::now_v7();
        insert_visit(&mut tx, &template, job, visit, attempt, None, now).await?;
        sqlx::query(
            "INSERT INTO result (visit_id, job_id, shape, document, digest, created_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(visit)
        .bind(job)
        .bind(template.try_get::<String, _>("shape")?)
        .bind(template.try_get::<String, _>("result")?)
        .bind(template.try_get::<String, _>("result_digest")?)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let notice = Uuid::now_v7();
        let firm_name = state.firm_name(&firm);
        sqlx::query(
            "INSERT INTO notice (id, job_id, visit_id, firm, submitted_at, accept_by, sentence,
                                 actor, credential, created_at)
             SELECT $1, $2, $3, $4, $5, $6, $7, 'monteur', v.ended_link::text, $5
             FROM visit v WHERE v.id = $3",
        )
        .bind(notice)
        .bind(job)
        .bind(visit)
        .bind(&firm)
        .bind(now)
        .bind(sql_date(accept_by))
        .bind(accept::notice_sentence(&firm_name, reference, accept_by))
        .execute(&mut *tx)
        .await?;
        if *job_state == "accepted" {
            sqlx::query(
                "INSERT INTO acceptance (job_id, notice_id, accepted_on, how, reserved, actor,
                                         credential, recorded_at)
                 VALUES ($1, $2, $3, 'person', '{}', 'coordinator', 'seed', $4)",
            )
            .bind(job)
            .bind(notice)
            .bind(sql_date(today))
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    tracing::info!(jobs = references.len(), "performance data seeded");
    let week = fieldlink_core::week::Week::of(today);
    Ok(Json(api::SeedReport {
        waiting: u32::try_from(WAITING + 1).unwrap_or(0),
        statement_id: Some(format!("{firm}-{}", week.id())),
        photo_job_id: photo_job,
    }))
}

async fn insert_visit(
    conn: &mut sqlx::PgConnection,
    template: &sqlx::postgres::PgRow,
    job: Uuid,
    visit: Uuid,
    attempt: i16,
    failed_with: Option<&str>,
    now: time::OffsetDateTime,
) -> ApiResult<()> {
    let failed = failed_with.is_some();
    let visit_state = if failed { "failed" } else { "submitted" };
    sqlx::query(
        "INSERT INTO visit (id, job_id, attempt, monteur_id, firm, person, started_link,
                            ended_link, state, started_at, ended_at, catalog_version, captures,
                            completeness, outcome, party, outcome_photo, end_digest, eligibility)
         SELECT $1, $2, $3, monteur_id, firm, person, started_link, started_link, $4, $5, $5,
                catalog_version,
                CASE WHEN $6 THEN NULL ELSE captures END,
                CASE WHEN $6 THEN NULL ELSE completeness END,
                CASE WHEN $6 THEN 'nobody-home' END,
                CASE WHEN $6 THEN 'nobody' END,
                CASE WHEN $6 THEN $7 END,
                end_digest, eligibility
         FROM visit WHERE id = $8",
    )
    .bind(visit)
    .bind(job)
    .bind(attempt)
    .bind(visit_state)
    .bind(now)
    .bind(failed)
    .bind(failed_with)
    .bind(template.try_get::<Uuid, _>("visit_id")?)
    .execute(conn)
    .await?;
    Ok(())
}

async fn insert_photo(
    conn: &mut sqlx::PgConnection,
    photo: &sqlx::postgres::PgRow,
    visit: Uuid,
    now: time::OffsetDateTime,
) -> ApiResult<()> {
    let digest: String = photo.try_get("digest")?;
    sqlx::query(
        "INSERT INTO photo (id, visit_id, capture, digest, bytes, width, height, sharpness,
                            brightness, threshold, upload, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 1, $11)",
    )
    .bind(Uuid::now_v7())
    .bind(visit)
    .bind("outcome")
    .bind(&digest)
    .bind(photo.try_get::<i32, _>("bytes")?)
    .bind(photo.try_get::<i32, _>("width")?)
    .bind(photo.try_get::<i32, _>("height")?)
    .bind(photo.try_get::<i32, _>("sharpness")?)
    .bind(photo.try_get::<i16, _>("brightness")?)
    .bind(photo.try_get::<i32, _>("threshold")?)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
