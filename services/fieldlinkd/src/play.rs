//! `play`: the road from the sample list to a sealed statement in development mode,
//! step by step through the interface's own routes, with the simulated clock moved
//! and the passes run, and each step said in German.

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use fieldlink_service::Problem;
use serde_json::{Value, json};
use sqlx::Row as _;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt as _;
use uuid::Uuid;

use crate::api::{self, ApiJson};
use crate::dev::NotCrossSite;
use crate::state::{ApiResult, AppState, domain_day, end_of_day, local_time, rfc3339};

/// The sample's reference the road takes.
const REFERENCE: &str = "PM-4712";
/// The sample's firm and Monteur.
const FIRM: &str = "elektro-meier";
const PERSON: &str = "jonas-keller";

struct Road {
    state: AppState,
    app: Router,
    coordinator: String,
    steps: Vec<api::PlayStep>,
}

impl Road {
    async fn send(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        headers: &[(&str, String)],
        body: Body,
    ) -> ApiResult<(StatusCode, Vec<u8>)> {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let request = request.body(body).map_err(|_| Problem::internal())?;
        let response = self
            .app
            .clone()
            .oneshot(request)
            .await
            .map_err(|_| Problem::internal())?;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .map_err(|_| Problem::internal())?;
        Ok((status, bytes.to_vec()))
    }

    /// A JSON request that must succeed; its answer.
    async fn json(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: &Value,
    ) -> ApiResult<Value> {
        let headers = [
            ("content-type", "application/json".to_owned()),
            ("origin", self.state.config.public_url.clone()),
        ];
        let (status, bytes) = self
            .send(method, path, token, &headers, Body::from(body.to_string()))
            .await?;
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if !status.is_success() {
            tracing::warn!(path, status = status.as_u16(), "a step of play was refused");
            return Err(Problem::invalid(
                answer["detail"].as_str().unwrap_or_default().to_owned(),
            ));
        }
        Ok(answer)
    }

    fn step(&mut self, step: &str, heading: &str, sentences: Vec<String>) {
        self.steps.push(api::PlayStep {
            step: step.to_owned(),
            heading: heading.to_owned(),
            clock: rfc3339(self.state.clock.now()),
            sentences,
        });
    }

    async fn job(&self) -> ApiResult<Option<(Uuid, String, String)>> {
        let row = sqlx::query(
            "SELECT id, reference, state FROM job WHERE reference = $1
             UNION ALL
             SELECT id, reference, state FROM (SELECT id, reference, state FROM job
               WHERE firm = $2 ORDER BY reference LIMIT 1) first
             LIMIT 1",
        )
        .bind(REFERENCE)
        .bind(FIRM)
        .fetch_optional(&self.state.pool)
        .await?;
        row.map(|row| {
            Ok((
                row.try_get("id")?,
                row.try_get("reference")?,
                row.try_get("state")?,
            ))
        })
        .transpose()
    }

    async fn moved(&mut self, to: OffsetDateTime) -> ApiResult<String> {
        self.state.clock.set(&self.state.pool, to).await?;
        crate::passes::run(&self.state).await;
        let local = local_time(self.state.clock.now());
        Ok(format!("Uhr auf {local} gestellt."))
    }
}

fn rank(state: &str) -> u8 {
    match state {
        "submitted" => 2,
        "accepted" => 3,
        "settled" => 4,
        "placed" => 1,
        _ => 0,
    }
}

/// Plays the road until a state.
#[utoipa::path(
    post, path = "/api/v1/dev/play", operation_id = "dev_play", tag = "development",
    request_body = api::PlayInput,
    responses(
        (status = 200, description = "The steps done, each with the clock and its sentences; `already` when the state was reached before. Development mode only.", body = api::PlayReport),
        (status = "default", description = "A refusal; `not-found` outside development mode.", body = api::Problem, content_type = "application/problem+json"),
    )
)]
#[allow(clippy::too_many_lines, reason = "the road, step by step")]
pub async fn dev_play(
    State(state): State<AppState>,
    _: NotCrossSite,
    ApiJson(request): ApiJson<api::PlayInput>,
) -> ApiResult<Json<api::PlayReport>> {
    let tokens = state.dev_tokens.clone().ok_or_else(Problem::not_found)?;
    let mut road = Road {
        app: crate::router(state.clone()),
        state: state.clone(),
        coordinator: tokens.coordinator,
        steps: Vec::new(),
    };
    let until = request.until;
    let before = road.job().await?;
    let reached_before = before.as_ref().map_or(0, |(_, _, s)| rank(s));
    let wanted = match until {
        api::PlayUntil::Taken => 1,
        api::PlayUntil::Submitted => 2,
        api::PlayUntil::Accepted => 3,
        api::PlayUntil::Sealed => 4,
    };
    // The state as a person reads it: the title of the step that reaches it.
    let reached_name = |rank: u8| match rank {
        1 => "Paket vergeben",
        2 => "Eingereicht",
        3 => "Abgenommen",
        _ => "Abrechnung abgeschlossen",
    };
    if reached_before >= wanted {
        let sentence = format!("Schon erreicht: {}.", reached_name(wanted));
        road.step("already", "Schon erreicht", vec![sentence]);
        return finish(&road, until).await;
    }
    let coordinator = road.coordinator.clone();

    // Imported.
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job")
        .fetch_one(&state.pool)
        .await?;
    if jobs == 0 {
        let path = state.config.data_dir.join("liste.csv");
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|_| Problem::internal())?;
        let boundary = "fieldlink-play";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"liste.csv\"\r\n\
             Content-Type: text/csv\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let headers = [(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )];
        let (status, answer) = road
            .send(
                "POST",
                "/api/v1/arrivals",
                Some(&coordinator),
                &headers,
                Body::from(body),
            )
            .await?;
        if !status.is_success() {
            return Err(Problem::internal());
        }
        let answer: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
        let id = answer["id"].as_str().unwrap_or_default().to_owned();
        let committed = road
            .json(
                "POST",
                &format!("/api/v1/arrivals/{id}/commit"),
                Some(&coordinator),
                &json!({}),
            )
            .await?;
        let count = committed["created"].as_u64().unwrap_or(0);
        road.step(
            "imported",
            "Liste importiert",
            vec![format!("{count} Aufträge aus der Beispielliste angelegt.")],
        );
    }

    // Taken.
    if reached_before < 1 {
        let package: Option<Uuid> = sqlx::query_scalar(
            "SELECT p.id FROM package p JOIN job j ON j.package_id = p.id
             WHERE p.state IN ('proposed', 'unplaced') AND p.firm = $1
             ORDER BY (j.reference = $2) DESC, p.created_at LIMIT 1",
        )
        .bind(FIRM)
        .bind(REFERENCE)
        .fetch_optional(&state.pool)
        .await?;
        let package = package.ok_or_else(Problem::not_found)?;
        road.json(
            "POST",
            &format!("/api/v1/packages/{package}/call-off"),
            Some(&coordinator),
            &json!({}),
        )
        .await?;
        let text: String = sqlx::query_scalar(
            "SELECT text FROM mail WHERE package_id = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(package)
        .fetch_one(&state.pool)
        .await?;
        let link = text
            .split_whitespace()
            .find(|word| word.starts_with(&state.config.public_url))
            .unwrap_or_default();
        let key = link.rsplit('/').next().unwrap_or_default().to_owned();
        road.json(
            "POST",
            &format!("/api/v1/offers/{key}/take"),
            None,
            &json!({}),
        )
        .await?;
        let row = sqlx::query("SELECT count, job_type, summary FROM package WHERE id = $1")
            .bind(package)
            .fetch_one(&state.pool)
            .await?;
        let summary: Value = row.try_get("summary")?;
        let postcodes: Vec<String> = summary["postcodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect();
        let job_type: String = row.try_get("job_type")?;
        let job_type = state.job_type_name(&job_type);
        let firm = state.firm_name(FIRM);
        road.step(
            "taken",
            "Paket vergeben",
            vec![
                format!(
                    "Paket \u{201E}{} {job_type}, {}\u{201C} an {firm} vergeben und angenommen.",
                    row.try_get::<i32, _>("count")?,
                    crate::mail::postcode_span(&postcodes)
                ),
                format!(
                    "{firm} darf {job_type} am {} ausführen.",
                    state.today().german()
                ),
            ],
        );
    }

    // Submitted.
    if wanted >= 2 && reached_before < 2 {
        let (job, reference, _) = road.job().await?.ok_or_else(Problem::not_found)?;
        let firm_key = crate::dev::firm_key(&state, FIRM).await?;
        let monteur_key = crate::dev::monteur_key(&state, FIRM, PERSON).await?;
        let today = state.today();
        road.json(
            "POST",
            "/api/v1/firm/assignments",
            Some(&firm_key),
            &json!({ "person": PERSON, "day": today.iso(), "jobs": [job], "street": null }),
        )
        .await?;
        let visit = road
            .json(
                "POST",
                &format!("/api/v1/field/jobs/{job}/visit"),
                Some(&monteur_key),
                &json!({}),
            )
            .await?;
        let visit = visit["id"].as_str().unwrap_or_default().to_owned();
        let mut digests = Vec::new();
        for (capture, file) in [
            ("old-photo", "alt-zaehler.jpg"),
            ("new-photo", "neu-zaehler.jpg"),
        ] {
            let bytes = tokio::fs::read(state.config.data_dir.join("fotos").join(file))
                .await
                .map_err(|_| Problem::internal())?;
            let (status, answer) = road
                .send(
                    "PUT",
                    &format!("/api/v1/field/visits/{visit}/photos/{capture}"),
                    Some(&monteur_key),
                    &[("content-type", "image/jpeg".to_owned())],
                    Body::from(bytes),
                )
                .await?;
            if !status.is_success() {
                return Err(Problem::internal());
            }
            let answer: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
            digests.push(answer["digest"].as_str().unwrap_or_default().to_owned());
        }
        let serial: Option<String> = sqlx::query_scalar("SELECT serial FROM job WHERE id = $1")
            .bind(job)
            .fetch_one(&state.pool)
            .await?;
        let body = json!({
            "captures": {
                "old-serial": { "kind": "scan", "value": serial.unwrap_or_default(), "entered": "typed" },
                "old-reading": { "kind": "reading", "values": { "1.8.1": "45210.5", "1.8.2": "1200" } },
                "old-photo": { "kind": "photo", "digest": digests[0], "kept": null },
                "new-serial": { "kind": "scan", "value": "{V1\r\nAA1ESY1160777001\r\n}", "entered": "scanned" },
                "new-reading": { "kind": "reading", "values": { "1.8.1": "0", "1.8.2": "0" } },
                "new-photo": { "kind": "photo", "digest": digests[1], "kept": null },
                "marks": { "kind": "choice", "option": "intact" }
            }
        });
        road.json(
            "POST",
            &format!("/api/v1/field/visits/{visit}/submit"),
            Some(&monteur_key),
            &body,
        )
        .await?;
        let mut conn = state.pool.acquire().await?;
        let accept_by = crate::acceptance::current_accept_by(&mut conn, job)
            .await?
            .unwrap_or(today);
        let lines = crate::statements::job_money(&state, &mut conn, job).await?;
        let terms = crate::acceptance::job_terms(&state, &mut conn, job).await?;
        let person = state
            .firm(FIRM)
            .and_then(|firm| firm.person(PERSON))
            .map_or_else(|| PERSON.to_owned(), |person| person.holder.name.clone());
        let mut sentences = vec![
            format!(
                "{person} hat {reference} am {} um {} eingereicht. Alle Nachweise sind da.",
                today.german(),
                local_time(state.clock.now())
                    .split(", ")
                    .nth(1)
                    .unwrap_or_default()
            ),
            format!(
                "Abnahme bis {}: {} Arbeitstage in {}.",
                accept_by.german(),
                terms.acceptance_working_days,
                state.directory.auftraggeber.bundesland.name()
            ),
        ];
        if let Some(line) = lines.iter().find(|line| line.kind == "accepted") {
            sentences.push(format!(
                "Erwartet: {} in der Abrechnung {}, zahlbar bis {}.",
                line.amount.german(),
                line.week.label(),
                line.due_on.german()
            ));
        }
        road.step("submitted", "Eingereicht", sentences);
    }

    // Accepted.
    if wanted >= 3 && reached_before < 3 {
        let (job, reference, _) = road.job().await?.ok_or_else(Problem::not_found)?;
        let mut conn = state.pool.acquire().await?;
        let accept_by = crate::acceptance::current_accept_by(&mut conn, job)
            .await?
            .ok_or_else(Problem::internal)?;
        drop(conn);
        let to = end_of_day(accept_by) + Duration::minutes(5);
        let moved = road.moved(to).await?;
        road.step(
            "accepted",
            "Abnahme abgewartet",
            vec![
                moved,
                format!(
                    "{reference} gilt seit dem {} als abgenommen: Die Frist lief ohne Mangel ab.",
                    accept_by.german()
                ),
            ],
        );
    }

    // Sealed.
    if wanted >= 4 {
        let (job, _, _) = road.job().await?.ok_or_else(Problem::not_found)?;
        let mut conn = state.pool.acquire().await?;
        let lines = crate::statements::job_money(&state, &mut conn, job).await?;
        drop(conn);
        let line = lines
            .iter()
            .find(|line| line.kind == "accepted")
            .ok_or_else(Problem::internal)?;
        // The day after the review days: the sealing day starts at the end of the one before.
        let before_seal = domain_day(
            crate::state::sql_date(line.seal_on)
                .previous_day()
                .unwrap_or(crate::state::sql_date(line.seal_on)),
        );
        let to = end_of_day(before_seal) + Duration::minutes(5);
        let moved = road.moved(to).await?;
        let mut conn = state.pool.acquire().await?;
        let lines = crate::statements::job_money(&state, &mut conn, job).await?;
        let id = lines
            .iter()
            .find(|line| line.kind == "accepted")
            .and_then(|line| line.statement_id.clone())
            .unwrap_or_default();
        let row = sqlx::query(
            "SELECT week_from, line_count, total_cents, due_on, digest, development FROM statement
             WHERE id = $1",
        )
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(Problem::internal)?;
        let week = fieldlink_core::week::Week::of(domain_day(row.try_get("week_from")?));
        let count = row.try_get::<i32, _>("line_count")?;
        let total = fieldlink_core::money::Cents::new(row.try_get("total_cents")?)
            .ok_or_else(Problem::internal)?;
        let posten = if count == 1 {
            "1 Posten".to_owned()
        } else {
            format!("{count} Posten")
        };
        let key = if row.try_get::<bool, _>("development")? {
            "signiert mit dem Entwicklungsschlüssel."
        } else {
            "signiert mit dem Schlüssel des Auftraggebers."
        };
        road.step(
            "sealed",
            "Abrechnung abgeschlossen",
            vec![
                moved,
                format!(
                    "Abrechnung {} für {} abgeschlossen: {posten}, {}, zahlbar bis {}.",
                    week.label(),
                    state.firm_name(FIRM),
                    total.german(),
                    domain_day(row.try_get("due_on")?).german()
                ),
                format!("Prüfsumme {} · {key}", row.try_get::<String, _>("digest")?),
            ],
        );
    }
    finish(&road, until).await
}

async fn finish(road: &Road, until: api::PlayUntil) -> ApiResult<Json<api::PlayReport>> {
    let job = road.job().await?;
    let mut statement_id = None;
    if let Some((id, _, _)) = &job {
        let mut conn = road.state.pool.acquire().await?;
        statement_id = crate::statements::job_money(&road.state, &mut conn, *id)
            .await?
            .into_iter()
            .find(|line| line.kind == "accepted")
            .and_then(|line| line.statement_id);
    }
    let reached = serde_json::to_value(until)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    Ok(Json(api::PlayReport {
        steps: road.steps.clone(),
        record_href: job
            .as_ref()
            .map(|(id, _, _)| format!("/desk/auftraege/{id}/akte")),
        job_id: job.as_ref().map(|(id, _, _)| *id),
        reference: job.map(|(_, reference, _)| reference),
        statement_id,
        reached,
    }))
}
