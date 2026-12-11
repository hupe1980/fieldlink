//! What every handler shares, and the calendar of Europe/Berlin.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use fieldlink_core::{Catalog, Date, Directory, FirmFile, Framework, Id, JobType, SourceFile};
use fieldlink_service::auth::{LinkLookup, Principal};
use fieldlink_service::links::Kind;
use fieldlink_service::{Clock, Config, Problem};
use fieldlink_service::{blobs, outbound};
use metering::DayBoundary;
use metering::jiff::{Timestamp, civil};
use metering::time::calendar::to_berlin;
use metering::time::holiday::Bundesland;
use sqlx::{PgPool, Row as _};
use time::format_description::well_known::Rfc3339;
use time::{Duration, Month, OffsetDateTime, UtcOffset};

use crate::mail::Sender;

/// The tokens development mode hands to the screens, one per role.
#[derive(Debug, Clone)]
pub struct DevTokens {
    /// The coordinator's token.
    pub coordinator: String,
    /// The client system's token.
    pub system: String,
    /// The subscriber's token.
    pub subscriber: String,
}

/// What every handler shares.
#[derive(Debug, Clone)]
pub struct AppState(Arc<Inner>);

/// The parts of an [`AppState`].
#[derive(Debug)]
pub struct Inner {
    /// The runtime role's pool.
    pub pool: PgPool,
    /// The owner role's pool, held only in development mode, where a reset empties
    /// the append-only tables.
    pub owner: Option<PgPool>,
    /// The clock.
    pub clock: Clock,
    /// The configuration.
    pub config: Config,
    /// The catalogue the directory holds: new jobs are created under it.
    pub catalog: Arc<Catalog>,
    /// The catalogue versions compiled so far, by version.
    pub catalogs: Mutex<BTreeMap<String, Arc<Catalog>>>,
    /// The photos.
    pub blobs: blobs::Store,
    /// The pictures decoded at a time: a decode holds a whole picture in memory.
    pub decodes: tokio::sync::Semaphore,
    /// What sends to a subscription's address, with the `host:port` pairs it may
    /// name although they are not public.
    pub outbound: outbound::Sender,
    /// Woken after every commit that writes an event, so that a delivery does not
    /// wait for the next pass.
    pub deliveries: tokio::sync::Notify,
    /// The subscriptions this process is sending to now: one task each.
    pub sending: Mutex<std::collections::BTreeSet<uuid::Uuid>>,
    /// The requests to receivers at a time, over all subscriptions.
    pub requests: tokio::sync::Semaphore,
    /// The published schema of the result shape, which every result is held to
    /// before it is stored.
    pub result_schemas: BTreeMap<&'static str, jsonschema::Validator>,
    /// The vendored `erasure@1` profile every erasure is held to.
    pub erasure_schema: jsonschema::Validator,
    /// The vendored request of `work-request@1`.
    pub work_request_schema: jsonschema::Validator,
    /// Which job type a requested line becomes; `None` where none may be requested.
    pub work_requests: Option<crate::work_orders::Mapping>,
    /// The Auftraggeber, the firms and the frameworks.
    pub directory: Directory,
    /// The tokens of development mode.
    pub dev_tokens: Option<DevTokens>,
    /// What the test receiver of development mode got, oldest first.
    pub sink: Mutex<VecDeque<crate::api::SinkMessage>>,
    /// The mail server, if one is configured.
    pub sender: Option<Sender>,
    /// The key bundles and statements are signed with.
    pub signer: fieldlink_core::keys::Signing,
    /// The first day the signing key signs.
    pub key_valid_from: Date,
    /// The key of the framework's sample; never shown.
    pub sample_key: SampleKey,
    /// The bundle exports running now, by credential and by credential kind.
    pub exports: Mutex<BTreeMap<String, usize>>,
    /// When set, an export waits for a permit inside its slot: the tests' way to hold
    /// exports running. Never set by the service.
    pub export_gate: Mutex<Option<Arc<tokio::sync::Semaphore>>>,
    /// The framework terms read so far, by version.
    pub terms: Mutex<BTreeMap<String, Arc<fieldlink_core::framework::FrameworkTerms>>>,
}

/// The sample's key. Its `Debug` says nothing of it.
pub struct SampleKey(pub [u8; 32]);

impl std::fmt::Debug for SampleKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SampleKey(…)")
    }
}

impl std::ops::Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    /// Shares `inner`.
    pub fn new(inner: Inner) -> Self {
        Self(Arc::new(inner))
    }

    /// The `source` of every event.
    pub fn source(&self) -> String {
        fieldlink_service::events::source("fieldlinkd", self.directory.auftraggeber.id.as_str())
    }

    /// Today in Europe/Berlin.
    pub fn today(&self) -> Date {
        berlin_day(self.clock.now())
    }

    /// The catalogue of `version`, as it was when the service first ran with it: a job
    /// is decided under the version it was created with. `not-found` for a version
    /// the service never ran with.
    pub async fn catalog_at(&self, version: &str) -> ApiResult<Arc<Catalog>> {
        if self.catalog.version().as_str() == version {
            return Ok(self.catalog.clone());
        }
        let cached = self
            .catalogs
            .lock()
            .ok()
            .and_then(|map| map.get(version).cloned());
        if let Some(catalog) = cached {
            return Ok(catalog);
        }
        let files = catalog_sources(&self.pool, version)
            .await?
            .ok_or_else(Problem::not_found)?;
        // The sources compiled when they were stored; that they no longer do is a
        // defect of the service, not of the request.
        let catalog = fieldlink_core::compile(&files).map_err(|errors| {
            tracing::error!(
                version,
                errors = errors.len(),
                "a stored catalogue does not compile"
            );
            Problem::internal()
        })?;
        if catalog.version().as_str() != version {
            tracing::error!(version, "a stored catalogue compiles to another version");
            return Err(Problem::internal());
        }
        let catalog = Arc::new(catalog);
        if let Ok(mut map) = self.catalogs.lock() {
            map.insert(version.to_owned(), catalog.clone());
        }
        Ok(catalog)
    }

    /// The job type of this id.
    pub fn job_type(&self, id: &str) -> Option<&JobType> {
        Id::parse(id).ok().and_then(|id| self.catalog.job(&id))
    }

    /// The German name of a job type; its id if the catalogue no longer has it.
    pub fn job_type_name(&self, id: &str) -> String {
        self.job_type(id)
            .map_or_else(|| id.to_owned(), |job| job.name.clone())
    }

    /// The display name under the catalogue pin of an existing job or package.
    pub async fn job_type_name_at(&self, version: &str, id: &str) -> ApiResult<String> {
        let catalog = self.catalog_at(version).await?;
        Id::parse(id)
            .ok()
            .and_then(|key| catalog.job(&key))
            .map(|job| job.name.clone())
            .ok_or_else(Problem::internal)
    }

    /// The firm of this id.
    pub fn firm(&self, id: &str) -> Option<&FirmFile> {
        self.directory
            .firms
            .iter()
            .find(|firm| firm.id.as_str() == id)
    }

    /// The firm's name; its id if the data directory no longer has it.
    pub fn firm_name(&self, id: &str) -> String {
        self.firm(id)
            .map_or_else(|| id.to_owned(), |firm| firm.name.clone())
    }

    /// The framework of this firm.
    pub fn framework(&self, firm: &str) -> Option<&Framework> {
        let found = |framework: &&Framework| framework.firm.as_str() == firm;
        self.directory.frameworks.iter().find(found)
    }

    /// Whether `day` is a public holiday where the Auftraggeber sits.
    pub fn is_holiday(&self, day: Date) -> bool {
        let code = self.directory.auftraggeber.bundesland.as_str();
        let land = Bundesland::ALL
            .into_iter()
            .find(|land| land.as_str() == code);
        land.zip(civil_date(day))
            .is_some_and(|(land, day)| land.is_holiday(day))
    }
}

impl AppState {
    /// The stored terms of a framework version; `None` when the service never ran
    /// with it.
    pub async fn terms_at(
        &self,
        version: &str,
    ) -> ApiResult<Option<Arc<fieldlink_core::framework::FrameworkTerms>>> {
        let cached = self
            .terms
            .lock()
            .ok()
            .and_then(|map| map.get(version).cloned());
        if cached.is_some() {
            return Ok(cached);
        }
        let terms: Option<serde_json::Value> =
            sqlx::query_scalar("SELECT terms FROM framework_version WHERE version = $1")
                .bind(version)
                .fetch_optional(&self.pool)
                .await?;
        let Some(terms) = terms else {
            return Ok(None);
        };
        let terms: fieldlink_core::framework::FrameworkTerms = serde_json::from_value(terms)
            .map_err(|_| {
                tracing::error!(version, "stored framework terms cannot be read");
                Problem::internal()
            })?;
        let terms = Arc::new(terms);
        // Terms are read fresh on every pass that seals: the owner may have changed
        // the row, and a cache would hide it. Only the read paths keep them.
        if let Ok(mut map) = self.terms.lock() {
            map.insert(version.to_owned(), terms.clone());
        }
        Ok(Some(terms))
    }
}

/// Stores the terms of every framework version the service runs with, once.
pub async fn store_frameworks(
    pool: &PgPool,
    clock: &Clock,
    frameworks: &[Framework],
) -> Result<(), sqlx::Error> {
    for framework in frameworks {
        let terms = serde_json::to_value(framework.terms()).unwrap_or_default();
        sqlx::query(
            "INSERT INTO framework_version (version, firm, terms, first_seen_at)
             VALUES ($1, $2, $3, $4) ON CONFLICT (version) DO NOTHING",
        )
        .bind(framework.version.as_str())
        .bind(framework.firm.as_str())
        .bind(terms)
        .bind(clock.now())
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// A database or internal failure as the answer every handler gives for it.
pub type ApiResult<T> = Result<T, Problem>;

/// Stores the sources of a catalogue version when the service runs with it for the
/// first time; a version that is stored stays as it is.
pub async fn store_catalog(
    pool: &PgPool,
    clock: &Clock,
    catalog: &Catalog,
    files: &[SourceFile],
) -> Result<(), crate::StartError> {
    let mut tx = pool.begin().await.map_err(|e| crate::database(&e))?;
    let shapes: std::collections::BTreeSet<_> = catalog
        .jobs()
        .values()
        .map(|job| job.result.as_str())
        .collect();
    for shape in shapes {
        let schema = fieldlink_core::result::schema_for(shape)
            .ok_or_else(|| crate::StartError(format!("missing schema for {shape}")))?;
        sqlx::query("INSERT INTO result_contract (shape, schema_text) VALUES ($1, $2) ON CONFLICT (shape) DO NOTHING")
            .bind(shape).bind(schema).execute(&mut *tx).await.map_err(|e| crate::database(&e))?;
        let matches: bool =
            sqlx::query_scalar("SELECT schema_text = $2 FROM result_contract WHERE shape = $1")
                .bind(shape)
                .bind(schema)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| crate::database(&e))?;
        if !matches {
            return Err(crate::StartError(format!(
                "result contract {shape} is already bound to another schema"
            )));
        }
    }
    let files: Vec<serde_json::Value> = files
        .iter()
        .map(|file| serde_json::json!({ "path": file.path, "text": file.text }))
        .collect();
    sqlx::query(
        "INSERT INTO catalog_version (version, files, first_seen_at) VALUES ($1, $2, $3)
         ON CONFLICT (version) DO NOTHING",
    )
    .bind(catalog.version().as_str())
    .bind(serde_json::Value::Array(files))
    .bind(clock.now())
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::database(&e))?;
    tx.commit().await.map_err(|e| crate::database(&e))?;
    Ok(())
}

/// The stored sources of a catalogue version.
pub async fn catalog_sources(pool: &PgPool, version: &str) -> ApiResult<Option<Vec<SourceFile>>> {
    let files: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT files FROM catalog_version WHERE version = $1")
            .bind(version)
            .fetch_optional(pool)
            .await?;
    files
        .map(|files| serde_json::from_value(files).map_err(|_| Problem::internal()))
        .transpose()
}

/// Whom a link key stands for, by the tables, the service's clock and the data
/// directory: a Monteur the firm's entry no longer holds has no key.
#[derive(Debug, Clone)]
pub struct Links(pub AppState);

impl Links {
    async fn principal(&self, kind: Kind, digest: &str) -> Result<Option<Principal>, sqlx::Error> {
        let (state, now) = (&self.0, self.0.clock.now());
        match kind {
            Kind::Firm => {
                let row = sqlx::query(
                    "SELECT id, firm FROM firm_link
                     WHERE key_digest = $1 AND ended_at IS NULL AND expires_at > $2",
                )
                .bind(digest)
                .bind(now)
                .fetch_optional(&state.pool)
                .await?;
                row.map(|row| {
                    Ok(Principal::Firm {
                        firm: row.try_get("firm")?,
                        link_id: row.try_get("id")?,
                    })
                })
                .transpose()
            }
            Kind::Monteur => {
                let row = sqlx::query(
                    "SELECT l.id, m.id AS monteur_id, m.firm, m.person
                     FROM monteur_link l JOIN monteur m ON m.id = l.monteur_id
                     WHERE l.key_digest = $1 AND l.ended_at IS NULL AND l.expires_at > $2",
                )
                .bind(digest)
                .bind(now)
                .fetch_optional(&state.pool)
                .await?;
                let Some(row) = row else { return Ok(None) };
                let (firm, person): (String, String) =
                    (row.try_get("firm")?, row.try_get("person")?);
                let held = state.firm(&firm).and_then(|entry| entry.person(&person));
                if held.is_none() {
                    return Ok(None);
                }
                Ok(Some(Principal::Monteur {
                    monteur_id: row.try_get("monteur_id")?,
                    firm,
                    person,
                    link_id: row.try_get("id")?,
                }))
            }
        }
    }
}

impl LinkLookup for Links {
    fn find<'a>(
        &'a self,
        kind: Kind,
        digest: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<Principal>> + Send + 'a>> {
        Box::pin(async move {
            // A database that cannot answer opens nothing.
            self.principal(kind, digest).await.unwrap_or_else(|_| {
                tracing::error!("link lookup failed");
                None
            })
        })
    }
}

fn calendar_date(day: Date) -> Option<time::Date> {
    let iso = day.iso();
    let mut parts = iso.split('-').map(str::parse::<i32>);
    let (year, month, day) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    let month = Month::try_from(u8::try_from(month).ok()?).ok()?;
    time::Date::from_calendar_date(year, month, u8::try_from(day).ok()?).ok()
}

/// The domain's day of a calendar date.
pub fn domain_day(date: time::Date) -> Date {
    let year = u16::try_from(date.year()).unwrap_or(1);
    // A date of the proleptic calendar within the domain's years always exists.
    Date::from_ymd(year, u8::from(date.month()), date.day())
        .or_else(|| Date::from_ymd(1, 1, 1))
        .unwrap_or_else(|| unreachable!("the first day of the calendar exists"))
}

/// The calendar date of a domain day, for a `date` column.
pub fn sql_date(day: Date) -> time::Date {
    calendar_date(day).unwrap_or(time::Date::MIN)
}

/// A domain day as the calendar library `metering` reckons in.
fn civil_date(day: Date) -> Option<civil::Date> {
    let date = calendar_date(day)?;
    let year = i16::try_from(date.year()).ok()?;
    let (month, day) = (
        i8::try_from(u8::from(date.month())).ok()?,
        i8::try_from(date.day()).ok()?,
    );
    civil::Date::new(year, month, day).ok()
}

/// A domain day from `metering`'s calendar date.
fn from_civil(date: civil::Date) -> Date {
    let (year, month, day) = (
        u16::try_from(date.year()).unwrap_or(1),
        u8::try_from(date.month()).unwrap_or(1),
        u8::try_from(date.day()).unwrap_or(1),
    );
    Date::from_ymd(year, month, day)
        .or_else(|| Date::from_ymd(1, 1, 1))
        .unwrap_or_else(|| unreachable!("the first day of the calendar exists"))
}

/// An instant as `metering` takes it. The service reckons in `time` because its
/// database driver does; the two meet only here.
fn timestamp(at: OffsetDateTime) -> Timestamp {
    Timestamp::from_nanosecond(at.unix_timestamp_nanos()).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// An instant from `metering`.
fn instant(at: Timestamp) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp_nanos(at.as_nanosecond())
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// The calendar day in Europe/Berlin an instant falls on.
pub fn berlin_day(at: OffsetDateTime) -> Date {
    from_civil(to_berlin(timestamp(at)).date())
}

/// The instant `day` ends in Europe/Berlin, which is the start of the next day: a
/// deadline on `day` holds for every instant before it.
pub fn end_of_day(day: Date) -> OffsetDateTime {
    let period = civil_date(day).and_then(|date| DayBoundary::Strom.day(date));
    period.map_or(OffsetDateTime::UNIX_EPOCH, |period| instant(period.end()))
}

/// The instants between which `day` lies in Europe/Berlin: its start and its end.
pub fn day_bounds(day: Date) -> (OffsetDateTime, OffsetDateTime) {
    let before = sql_date(day).previous_day().map(domain_day);
    let start = before.map_or(OffsetDateTime::UNIX_EPOCH, end_of_day);
    (start, end_of_day(day))
}

/// `24.11.2026, 09:31`: an instant as German text writes it, in Europe/Berlin.
pub fn local_time(at: OffsetDateTime) -> String {
    let local = to_berlin(timestamp(at));
    format!(
        "{}, {:02}:{:02}",
        from_civil(local.date()).german(),
        local.hour(),
        local.minute()
    )
}

/// The day in Europe/Berlin that ends at `end`: the last day of a deadline.
pub fn day_ending(end: OffsetDateTime) -> Date {
    berlin_day(end - Duration::nanoseconds(1))
}

/// An instant as RFC 3339 in UTC, to the second.
pub fn rfc3339(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    let at = at.replace_nanosecond(0).unwrap_or(at);
    at.format(&Rfc3339).unwrap_or_default()
}

/// `Do, 26.11.2026`: a day with its weekday, as German text writes it.
pub fn weekday_date(day: Date) -> String {
    let name = calendar_date(day).map_or("", |date| match date.weekday() {
        time::Weekday::Monday => "Mo",
        time::Weekday::Tuesday => "Di",
        time::Weekday::Wednesday => "Mi",
        time::Weekday::Thursday => "Do",
        time::Weekday::Friday => "Fr",
        time::Weekday::Saturday => "Sa",
        time::Weekday::Sunday => "So",
    });
    format!("{name}, {}", day.german())
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn a_day_in_berlin_ends_an_hour_or_two_before_midnight_utc() {
        assert_eq!(
            end_of_day(day("2026-11-26")),
            datetime!(2026-11-26 23:00:00 UTC)
        );
        assert_eq!(
            end_of_day(day("2026-07-01")),
            datetime!(2026-07-01 22:00:00 UTC)
        );
        // The day of a deadline is the one that ends there, across a change of the clocks too.
        for last in ["2026-11-26", "2026-07-01", "2026-03-29", "2026-10-25"] {
            assert_eq!(day_ending(end_of_day(day(last))), day(last));
        }
        assert_eq!(
            berlin_day(datetime!(2026-11-26 22:59:59 UTC)),
            day("2026-11-26")
        );
        assert_eq!(
            berlin_day(datetime!(2026-11-26 23:00:00 UTC)),
            day("2026-11-27")
        );
        assert_eq!(
            rfc3339(datetime!(2026-11-19 08:00:00.25 +1)),
            "2026-11-19T07:00:00Z"
        );
        assert_eq!(weekday_date(day("2026-11-26")), "Do, 26.11.2026");
        assert_eq!(
            day_bounds(day("2026-11-26")),
            (
                datetime!(2026-11-25 23:00:00 UTC),
                datetime!(2026-11-26 23:00:00 UTC)
            )
        );
        // The day the clocks go back has 25 hours.
        let (start, end) = day_bounds(day("2026-10-25"));
        assert_eq!(end - start, Duration::hours(25));
        assert_eq!(
            local_time(datetime!(2026-11-24 08:31:07 UTC)),
            "24.11.2026, 09:31"
        );
        assert_eq!(domain_day(sql_date(day("2027-01-31"))), day("2027-01-31"));
    }
}
