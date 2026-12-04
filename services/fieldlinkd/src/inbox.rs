//! Eingang: what needs a person, each with its reason and one action.

use axum::Json;
use axum::extract::State;
use fieldlink_core::package::{DeclineReason, MAIL_NOT_SENT};
use fieldlink_core::subscription::PauseReason;
use fieldlink_core::{FlagKind, JobState, Outcome, Party, explain};
use fieldlink_service::Problem;
use fieldlink_service::auth::Coordinator;
use serde_json::Value;
use sqlx::Row as _;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::api;
use crate::jobs::decline_label;
use crate::state::{ApiResult, AppState, berlin_day, rfc3339};

/// Lists what needs a person: unplaced packages, jobs no framework covers, kept
/// photos, failed jobs, workspace links that were not sent and subscriptions that
/// stopped.
#[utoipa::path(
    get, path = "/api/v1/inbox", operation_id = "inbox", tag = "packages",
    responses(
        (status = 200, description = "What needs a person; empty when there is nothing to do.", body = api::Inbox),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security(("bearer" = []))
)]
pub async fn inbox(State(state): State<AppState>, _: Coordinator) -> ApiResult<Json<api::Inbox>> {
    let mut items = Vec::new();
    let unplaced = sqlx::query(
        "SELECT id, firm, job_type, catalog_version, count, answer_due, answered_at, reason, created_at
         FROM package WHERE state = 'unplaced' AND count > 0 ORDER BY answered_at, id",
    )
    .fetch_all(&state.pool)
    .await?;
    for row in &unplaced {
        let count = usize::try_from(row.try_get::<i32, _>("count")?).unwrap_or(0);
        let firm: String = row.try_get("firm")?;
        let job_type: String = row.try_get("job_type")?;
        let code: String = row
            .try_get::<Option<String>, _>("reason")?
            .unwrap_or_default();
        let reason = match DeclineReason::parse(&code) {
            Some(reason) => explain::declined(reason),
            None if code == MAIL_NOT_SENT => explain::mail_not_delivered(),
            None => format!("{}.", decline_label(&code, row.try_get("answer_due")?)),
        };
        let answered: Option<OffsetDateTime> = row.try_get("answered_at")?;
        let since = match answered {
            Some(at) => at,
            None => row.try_get("created_at")?,
        };
        items.push(api::InboxItem {
            kind: "package-unplaced".to_owned(),
            title: explain::package_title(
                count,
                &state
                    .job_type_name_at(row.try_get("catalog_version")?, &job_type)
                    .await?,
                &state.firm_name(&firm),
            ),
            reason,
            since: rfc3339(since),
            package_id: Some(row.try_get("id")?),
            postcodes: None,
            count,
            job_id: None,
            flag_id: None,
            subscription_id: None,
            firm: None,
            statement_id: None,
            firm_name: None,
            action: api::InboxAction {
                label: "Erneut abrufen".to_owned(),
                kind: "call-off".to_owned(),
            },
        });
    }
    let uncovered = sqlx::query(
        "SELECT postcode, routing_refusal, COUNT(*) AS count, MIN(created_at) AS since
         FROM job WHERE firm IS NULL AND state = 'created' GROUP BY postcode, routing_refusal ORDER BY postcode, routing_refusal",
    )
    .fetch_all(&state.pool)
    .await?;
    for row in &uncovered {
        let postcode: Option<String> = row.try_get("postcode")?;
        let refusal: Option<String> = row.try_get("routing_refusal")?;
        let count = usize::try_from(row.try_get::<i64, _>("count")?).unwrap_or(0);
        items.push(api::InboxItem {
            kind: "jobs-uncovered".to_owned(),
            title: explain::uncovered_title(count),
            reason: postcode.as_deref().map_or_else(
                || refusal.unwrap_or_else(|| crate::site_authority::denied().detail().to_owned()),
                explain::uncovered,
            ),
            since: rfc3339(row.try_get("since")?),
            package_id: None,
            postcodes: postcode.map(|value| vec![value]),
            count,
            job_id: None,
            flag_id: None,
            subscription_id: None,
            firm: None,
            statement_id: None,
            firm_name: None,
            action: api::InboxAction {
                label: "Aufträge zeigen".to_owned(),
                kind: "show-jobs".to_owned(),
            },
        });
    }
    flags(&state, &mut items).await?;
    paused(&state, &mut items).await?;
    for item in &mut items {
        item.firm_name = item.firm.as_deref().map(|firm| state.firm_name(firm));
    }
    Ok(Json(api::Inbox { items }))
}

/// A row about one thing, with what leads to it.
struct About {
    job: Option<Uuid>,
    flag: Option<Uuid>,
    subscription: Option<Uuid>,
    firm: Option<String>,
    statement_id: Option<String>,
}

fn row(
    kind: &str,
    title: String,
    reason: String,
    since: OffsetDateTime,
    about: About,
    action: (&str, &str),
) -> api::InboxItem {
    api::InboxItem {
        kind: kind.to_owned(),
        title,
        reason,
        since: rfc3339(since),
        package_id: None,
        postcodes: None,
        count: 1,
        job_id: about.job,
        flag_id: about.flag,
        subscription_id: about.subscription,
        firm_name: None,
        firm: about.firm,
        statement_id: about.statement_id,
        action: api::InboxAction {
            label: action.0.to_owned(),
            kind: action.1.to_owned(),
        },
    }
}

/// The flags nobody has acknowledged: a kept photo, a failed job, a workspace link
/// that reached nobody.
#[allow(
    clippy::too_many_lines,
    reason = "one row per kind of flag, in the inbox's order"
)]
async fn flags(state: &AppState, items: &mut Vec<api::InboxItem>) -> ApiResult<()> {
    let rows = sqlx::query(
        "SELECT f.id, f.kind, f.detail, f.created_at, f.job_id, j.reference, j.street,
                j.house_number, j.state AS job_state,
                (SELECT n.accept_by FROM notice n WHERE n.job_id = j.id
                 ORDER BY n.created_at DESC, n.id DESC LIMIT 1) AS accept_by
         FROM job_flag f LEFT JOIN job j ON j.id = f.job_id
         WHERE f.seen_at IS NULL ORDER BY f.created_at, f.id LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await?;
    for found in &rows {
        let detail: Value = found.try_get("detail")?;
        let text = |key: &str| detail[key].as_str().unwrap_or_default();
        let kind: String = found.try_get("kind")?;
        let since: OffsetDateTime = found.try_get("created_at")?;
        let job: Option<Uuid> = found.try_get("job_id")?;
        let title = || -> ApiResult<String> {
            let part = |column: &str| found.try_get::<Option<String>, _>(column);
            Ok(format!(
                "{} · {} {}",
                part("reference")?.unwrap_or_default(),
                part("street")?.unwrap_or_default(),
                part("house_number")?.unwrap_or_default()
            ))
        };
        let of_job = |flag: Uuid| About {
            job,
            flag: Some(flag),
            subscription: None,
            firm: None,
            statement_id: None,
        };
        let show = ("Ansehen", "show-job");
        let job_state: Option<String> = found.try_get("job_state")?;
        let waiting = job_state.as_deref() == Some(JobState::Submitted.as_str());
        let accept_by: Option<time::Date> = found.try_get("accept_by")?;
        let accept_by = accept_by.map(crate::state::domain_day);
        let item = match FlagKind::parse(&kind) {
            Some(FlagKind::PhotoKept) => {
                let mut reason = explain::inbox_photo_kept(text("reason"));
                if let Some(day) = accept_by.filter(|_| waiting) {
                    reason = format!("{reason} {}", explain::silence_accepts(day));
                }
                let about = of_job(found.try_get("id")?);
                row("photo-kept", title()?, reason, since, about, show)
            }
            Some(FlagKind::Sample) => {
                // A mark is shown while the job waits; afterwards nothing is left to do.
                let Some(day) = accept_by.filter(|_| waiting) else {
                    continue;
                };
                let about = of_job(found.try_get("id")?);
                let reason = explain::inbox_sample(day);
                row("job-marked", title()?, reason, since, about, show)
            }
            Some(FlagKind::ReturnedAgain) => {
                let returns = u32::try_from(detail["returns"].as_u64().unwrap_or(2)).unwrap_or(2);
                let labels: Vec<&str> = detail["defects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|code| code.as_str())
                    .map(|code| {
                        fieldlink_core::accept::Defect::parse(code).map_or(code, |d| d.label())
                    })
                    .collect();
                let about = of_job(found.try_get("id")?);
                let reason = explain::inbox_returned_again(returns, &labels);
                row("job-returned-again", title()?, reason, since, about, show)
            }
            Some(FlagKind::LineObjected) => {
                let statement = text("statement_id").to_owned();
                let week = fieldlink_core::week::Week::parse(text("week")).map_or_else(
                    || text("week").to_owned(),
                    fieldlink_core::week::Week::label,
                );
                let title =
                    explain::inbox_line_objected_title(&state.firm_name(text("firm")), &week);
                let reason = format!("{}.", explain::line_objection_reason(text("reason")));
                let about = About {
                    job,
                    flag: Some(found.try_get("id")?),
                    subscription: None,
                    firm: Some(text("firm").to_owned()),
                    statement_id: Some(statement),
                };
                row(
                    "line-objected",
                    title,
                    reason,
                    since,
                    about,
                    ("Ansehen", "show-statement"),
                )
            }
            Some(FlagKind::StatementRefused) => {
                let week = fieldlink_core::week::Week::parse(text("week")).map_or_else(
                    || text("week").to_owned(),
                    fieldlink_core::week::Week::label,
                );
                let title =
                    explain::inbox_statement_refused_title(&week, &state.firm_name(text("firm")));
                let about = About {
                    job: None,
                    flag: Some(found.try_get("id")?),
                    subscription: None,
                    firm: Some(text("firm").to_owned()),
                    statement_id: Some(text("statement_id").to_owned()),
                };
                let reason = text("sentence").to_owned();
                row(
                    "statement-refused",
                    title,
                    reason,
                    since,
                    about,
                    ("Ansehen", "show-statement"),
                )
            }
            Some(FlagKind::JobFailed) => {
                let visits = detail["failed_visits"].as_u64().unwrap_or(1);
                let visits = usize::try_from(visits).unwrap_or(1);
                let ended = Outcome::parse(text("outcome")).zip(Party::parse(text("party")));
                let (outcome, party) = ended.ok_or_else(Problem::internal)?;
                let reason = explain::inbox_job_failed(visits, outcome, party);
                let about = of_job(found.try_get("id")?);
                row("job-failed", title()?, reason, since, about, show)
            }
            Some(FlagKind::FirmLinkNotSent) => {
                let firm = text("firm").to_owned();
                let title = explain::inbox_firm_link_title(&state.firm_name(&firm));
                let about = About {
                    job: None,
                    flag: Some(found.try_get("id")?),
                    subscription: None,
                    firm: Some(firm),
                    statement_id: None,
                };
                let action = ("Erneut senden", "send-firm-link");
                let reason = explain::inbox_firm_link_not_sent();
                row("firm-link-not-sent", title, reason, since, about, action)
            }
            None => continue,
        };
        items.push(item);
    }
    Ok(())
}

/// The subscriptions that stopped by themselves. One a person paused needs nobody.
async fn paused(state: &AppState, items: &mut Vec<api::InboxItem>) -> ApiResult<()> {
    let rows = sqlx::query(
        "SELECT s.id, s.name, s.paused_reason, s.paused_at,
                (SELECT MIN(a.at) FROM delivery d JOIN delivery_attempt a ON a.delivery_id = d.id
                 WHERE d.subscription_id = s.id AND d.state = 'failed' AND d.kind <> 'ping')
                    AS failing_since
         FROM subscription s
         WHERE s.state = 'paused' AND s.paused_reason <> 'manual' ORDER BY s.paused_at, s.id",
    )
    .fetch_all(&state.pool)
    .await?;
    for found in &rows {
        let reason: String = found.try_get("paused_reason")?;
        let reason = PauseReason::parse(&reason).ok_or_else(Problem::internal)?;
        let at: OffsetDateTime = found.try_get("paused_at")?;
        let failing: Option<OffsetDateTime> = found.try_get("failing_since")?;
        let about = About {
            job: None,
            flag: None,
            subscription: Some(found.try_get("id")?),
            firm: None,
            statement_id: None,
        };
        items.push(row(
            "subscription-paused",
            explain::inbox_subscription_title(&found.try_get::<String, _>("name")?),
            explain::inbox_subscription_paused(reason, berlin_day(failing.unwrap_or(at))),
            at,
            about,
            ("Zustellprotokoll zeigen", "show-subscription"),
        ));
    }
    Ok(())
}
