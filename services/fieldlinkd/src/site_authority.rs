//! Operator-approved scopes for jobs routed by a site reference.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::Path;

use fieldlink_core::{Catalog, Date, Directory, Id, eligible};
use fieldlink_service::{Problem, ProblemCode};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row as _};
use uuid::Uuid;

use crate::state::{ApiResult, AppState};

/// An operator-owned grant from the deployment's data directory.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    client: Id,
    scope: Id,
    site_ref: String,
    pub(crate) location_label: String,
    permitted_framework: Id,
    job_type: Id,
    assets: Vec<String>,
    valid_from: Date,
    valid_until: Date,
    active: bool,
}

impl Grant {
    pub(crate) fn assignment(&self) -> fieldlink_core::framework::Assignment {
        fieldlink_core::framework::Assignment::Covered {
            firm: self.permitted_framework.clone(),
            lot: self.scope.clone(),
        }
    }

    pub(crate) fn digest(&self) -> String {
        fieldlink_core::job::JobDocument::from_value(serde_json::json!(self)).digest()
    }
}

/// A missing file grants no authority; malformed input fails closed.
pub(crate) fn read(directory: &Path) -> Result<Vec<Grant>, String> {
    let file = match std::fs::File::open(directory.join("site-authority.json")) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Die Standortfreigaben sind nicht lesbar.".to_owned()),
    };
    let mut bytes = Vec::new();
    let limit = fieldlink_core::limits::MAX_FILE_BYTES;
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Die Standortfreigaben sind nicht lesbar.".to_owned())?;
    let invalid = || "Die Standortfreigaben sind ungültig.".to_owned();
    if bytes.len() > limit {
        return Err(invalid());
    }
    let grants: Vec<Grant> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if grants.iter().any(|g| {
        g.site_ref.trim().is_empty()
            || g.location_label.trim().is_empty()
            || g.location_label.chars().any(char::is_control)
            || g.location_label.chars().count() > fieldlink_core::limits::MAX_STREET_CHARS
            || g.valid_until < g.valid_from
            || g.assets.is_empty()
    }) {
        return Err(invalid());
    }
    Ok(grants)
}

pub(crate) async fn current(state: &AppState) -> ApiResult<Vec<Grant>> {
    let directory = state.config.data_dir.clone();
    tokio::task::spawn_blocking(move || read(&directory))
        .await
        .map_err(|_| Problem::internal())?
        .map_err(|_| denied())
}

pub(crate) fn denied() -> Problem {
    Problem::new(
        ProblemCode::NotEligible,
        "Für diesen Auftrag fehlt eine eindeutige gültige Standortfreigabe.",
    )
}

pub(crate) fn resolve<'a>(
    grants: &'a [Grant],
    directory: &Directory,
    catalog: &Catalog,
    job_type: &Id,
    site_ref: &str,
    assets: &[String],
    day: Date,
) -> Result<&'a Grant, &'static str> {
    let mut scoped = grants
        .iter()
        .filter(|g| {
            g.client == directory.auftraggeber.id
                && g.job_type == *job_type
                && g.site_ref == site_ref
        })
        .peekable();
    if scoped.peek().is_none() {
        return Err("Für diesen Standort und Auftragstyp fehlt eine Freigabe.");
    }
    let mut active = scoped.filter(|g| g.active && g.valid_from <= day && day <= g.valid_until);
    let grant = active
        .next()
        .ok_or("Die Standortfreigabe ist an diesem Tag nicht gültig.")?;
    if active.next().is_some() {
        return Err("Für diesen Standort gelten mehrere Freigaben. Bitte die Zuordnung prüfen.");
    }
    if assets.is_empty() || !assets.iter().all(|asset| grant.assets.contains(asset)) {
        return Err("Die Standortfreigabe umfasst die angegebenen Anlagen nicht.");
    }
    let no_framework = "Für diesen Standort fehlt ein passender Rahmenvertrag.";
    let framework = directory
        .frameworks
        .iter()
        .find(|f| f.firm == grant.permitted_framework)
        .ok_or(no_framework)?;
    if !framework.jobs.contains(job_type) || !framework.lots.iter().any(|lot| lot.id == grant.scope)
    {
        return Err(no_framework);
    }
    let firm = directory
        .firms
        .iter()
        .find(|f| f.id == framework.firm)
        .ok_or(no_framework)?;
    if eligible(catalog, job_type, &firm.holder(), None, day).is_ok_and(|v| v.eligible) {
        Ok(grant)
    } else {
        Err("Der vorgesehenen Firma fehlt ein gültiger Nachweis.")
    }
}

/// Rechecks the exact intake grant and authenticated firm's authority before disclosure or a change.
pub(crate) async fn check(
    state: &AppState,
    conn: &mut PgConnection,
    job: Uuid,
    firm: &str,
) -> ApiResult<()> {
    let row = sqlx::query(
        "SELECT job_type, catalog_version, document, site_authority, firm FROM job WHERE id = $1",
    )
    .bind(job)
    .fetch_optional(conn)
    .await?
    .ok_or_else(Problem::not_found)?;
    if row.try_get::<Option<String>, _>("firm")?.as_deref() != Some(firm) {
        return Err(Problem::not_found());
    }
    let document: serde_json::Value = row.try_get("document")?;
    if document.get("site_ref").is_none() {
        return Ok(());
    }
    verify(state, &current(state).await?, &row, &document, firm).await
}

async fn verify(
    state: &AppState,
    grants: &[Grant],
    row: &sqlx::postgres::PgRow,
    document: &serde_json::Value,
    firm: &str,
) -> ApiResult<()> {
    let site_ref = document["site_ref"]
        .as_str()
        .ok_or_else(Problem::internal)?;
    let version: String = row.try_get("catalog_version")?;
    let catalog = state.catalog_at(&version).await?;
    let job_type =
        Id::parse(&row.try_get::<String, _>("job_type")?).map_err(|_| Problem::internal())?;
    let assets: Vec<String> =
        serde_json::from_value(document["assets"].clone()).map_err(|_| Problem::internal())?;
    let grant = resolve(
        grants,
        &state.directory,
        &catalog,
        &job_type,
        site_ref,
        &assets,
        state.today(),
    )
    .map_err(|_| denied())?;
    if grant.permitted_framework.as_str() != firm
        || row
            .try_get::<Option<String>, _>("site_authority")?
            .as_deref()
            != Some(grant.digest().as_str())
    {
        return Err(denied());
    }
    Ok(())
}

/// Identifies withheld site jobs without changing the page's access to other work.
pub(crate) async fn withheld(
    state: &AppState,
    conn: &mut PgConnection,
    snapshot: &mut Option<Vec<Grant>>,
    site_jobs: &[Uuid],
    firm: &str,
) -> ApiResult<BTreeSet<Uuid>> {
    let mut blocked = BTreeSet::new();
    if site_jobs.is_empty() {
        return Ok(blocked);
    }
    if snapshot.is_none() {
        *snapshot = Some(current(state).await?);
    }
    let grants = snapshot.as_deref().ok_or_else(Problem::internal)?;
    let rows = sqlx::query(
        "SELECT id, job_type, catalog_version, document, site_authority FROM job
         WHERE firm = $1 AND id = ANY($2)",
    )
    .bind(firm)
    .bind(site_jobs)
    .fetch_all(conn)
    .await?;
    // A concurrent withdrawal or reassignment can remove a row between reads.
    blocked.extend(site_jobs.iter().copied());
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        match verify(state, grants, &row, &row.try_get("document")?, firm).await {
            Ok(()) => {
                blocked.remove(&id);
            }
            Err(problem) if problem.code() == ProblemCode::NotEligible => {}
            Err(problem) => return Err(problem),
        }
    }
    Ok(blocked)
}

/// Verifies every referenced site before a package can be offered or taken.
pub(crate) async fn check_package(
    state: &AppState,
    conn: &mut PgConnection,
    package: Uuid,
    firm: &str,
) -> ApiResult<()> {
    let rows = sqlx::query(
        "SELECT job_type, catalog_version, document, site_authority, firm FROM job
         WHERE package_id = $1 AND state <> 'cancelled' AND document ? 'site_ref'",
    )
    .bind(package)
    .fetch_all(conn)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let grants = current(state).await?;
    for row in rows {
        if row.try_get::<Option<String>, _>("firm")?.as_deref() != Some(firm) {
            return Err(denied());
        }
        verify(state, &grants, &row, &row.try_get("document")?, firm).await?;
    }
    Ok(())
}
