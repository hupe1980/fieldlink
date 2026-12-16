//! # fieldlinkd
//!
//! The fieldlink daemon. Jobs arrive by REST or as a spreadsheet, fall into lots,
//! form packages, are called off to a firm by e-mail and taken from a link.
//!
//! [`start`] reads the directories and the database and gives the [`AppState`];
//! [`router`] is the whole interface; [`openapi`] is the document it is described by.

#![forbid(unsafe_code)]

pub mod acceptance;
pub mod api;
pub mod appointment;
pub mod arrivals;
pub mod assets;
pub mod client_appointments;
pub mod delivery;
pub mod dev;
pub mod disputes;
pub mod erasures;
pub mod field;
pub mod filters;
pub mod firm;
pub mod household;
pub mod inbox;
pub mod jobs;
pub mod keys;
pub mod kinds;
pub mod load;
pub mod mail;
pub mod mcp;
pub mod offers;
pub mod packages;
pub mod passes;
pub mod photos;
pub mod play;
pub mod record;
pub mod results;
pub mod seed;
mod site_authority;
pub mod spreadsheet;
pub mod state;
pub mod statements;
pub mod subscriptions;
pub mod visits;
pub mod work_orders;

use std::fmt;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use fieldlink_core::limits::MAX_UPLOAD_BYTES;
use fieldlink_service::auth::{AuthState, authenticate, digest, hex};
use fieldlink_service::idempotency::{self, IdempotencyState};
use fieldlink_service::{Clock, Config, Problem, Role, blobs, db, outbound, signing, telemetry};
use sha2::Digest as _;
use sqlx::PgPool;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::openapi::{InfoBuilder, OpenApi, OpenApiBuilder};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

pub use crate::state::AppState;
use crate::state::{DevTokens, Inner};

/// The one schema file.
pub const SCHEMA: &str = include_str!("../schema.sql");

/// Why the service does not start; every line is one fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartError(pub String);

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StartError {}

fn database(error: &sqlx::Error) -> StartError {
    // The message of a connection error can quote the address with its password.
    let kind = match error {
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut => "it cannot be reached",
        sqlx::Error::Database(_) => "it refused the statement or the role",
        _ => "the connection failed",
    };
    StartError(format!("database: {kind}"))
}

/// Applies the schema to an empty database as the owner, or checks that the
/// database was made from this version of it.
/// The routes the idempotency store leaves alone: a secret shown once is never kept,
/// and a work order's `client_reference` is its key for as long as it exists (REF-4).
const UNKEYED_ROUTES: [&str; 3] = [
    subscriptions::SECRET_ROUTES[0],
    subscriptions::SECRET_ROUTES[1],
    work_orders::PATH,
];

pub async fn apply_schema(owner: Option<&PgPool>, pool: &PgPool) -> Result<(), StartError> {
    let schema_digest = hex(&digest(SCHEMA));
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('public.meta') IS NOT NULL")
        .fetch_one(pool)
        .await
        .map_err(|error| database(&error))?;
    if !exists {
        let owner = owner.ok_or_else(|| {
            StartError(
                "database: it has no schema yet; configure `migration_url` with the owner role \
                 so that the schema can be applied"
                    .to_owned(),
            )
        })?;
        let mut tx = owner.begin().await.map_err(|error| database(&error))?;
        sqlx::raw_sql(SCHEMA)
            .execute(&mut *tx)
            .await
            .map_err(|error| database(&error))?;
        sqlx::query("INSERT INTO meta (schema_digest, applied_at) VALUES ($1, $2)")
            .bind(&schema_digest)
            .bind(Clock::real().now())
            .execute(&mut *tx)
            .await
            .map_err(|error| database(&error))?;
        tx.commit().await.map_err(|error| database(&error))?;
        tracing::info!("schema applied");
        return Ok(());
    }
    let stored: Option<String> = sqlx::query_scalar("SELECT schema_digest FROM meta")
        .fetch_optional(pool)
        .await
        .map_err(|error| database(&error))?;
    if stored.as_deref() == Some(schema_digest.as_str()) {
        Ok(())
    } else {
        Err(StartError(
            "database: it was made from another version of the schema. fieldlink is unreleased \
             and has no migrations: recreate the database (`just db-reset`)"
                .to_owned(),
        ))
    }
}

/// Reads the catalogue and the data directory, connects, applies or checks the
/// schema and starts the clock. Nothing is served before all of it holds.
pub async fn start(config: Config) -> Result<AppState, StartError> {
    let loaded = load::load(&config.catalog_dir, &config.data_dir)
        .map_err(|error| StartError(error.to_string()))?;
    let pool = db::connect(&config.database_url, 10)
        .await
        .map_err(|error| database(&error))?;
    let owner = match &config.migration_url {
        Some(url) => Some(
            db::connect(url, 2)
                .await
                .map_err(|error| database(&error))?,
        ),
        None => None,
    };
    apply_schema(owner.as_ref(), &pool).await?;
    with_pools(config, loaded, pool, owner).await
}

/// The state over pools that are already connected to a database with the schema.
pub async fn with_pools(
    config: Config,
    loaded: load::Loaded,
    pool: PgPool,
    owner: Option<PgPool>,
) -> Result<AppState, StartError> {
    let lookup = std::sync::Arc::new(outbound::System);
    with_lookup(config, loaded, pool, owner, lookup).await
}

/// [`with_pools`], with the resolver a delivery's address is looked up by.
pub async fn with_lookup(
    config: Config,
    loaded: load::Loaded,
    pool: PgPool,
    owner: Option<PgPool>,
    lookup: std::sync::Arc<dyn outbound::Lookup>,
) -> Result<AppState, StartError> {
    let clock = Clock::start(config.clock, &pool)
        .await
        .map_err(|error| database(&error))?;
    let dev_tokens = if config.is_development() {
        let token = || offers::new_key().map_err(|_| StartError("no random source".to_owned()));
        Some(DevTokens {
            coordinator: token()?,
            system: token()?,
            subscriber: token()?,
        })
    } else {
        None
    };
    let auftraggeber = &loaded.directory.auftraggeber;
    let sender = match &config.smtp_url {
        Some(url) => Some(
            mail::Sender::new(url, &auftraggeber.sender_name, &auftraggeber.sender_email)
                .map_err(|fault| StartError(format!("configuration: {fault}")))?,
        ),
        None => None,
    };
    let (signer, key_valid_from, sample_key) = keys(&config, &loaded)?;
    state::store_catalog(&pool, &clock, &loaded.catalog, &loaded.catalog_sources).await?;
    state::store_frameworks(&pool, &clock, &loaded.directory.frameworks)
        .await
        .map_err(|error| database(&error))?;
    let blobs = blobs::Store::open(&config.blob_dir).map_err(|error| {
        StartError(format!(
            "configuration: `blob_dir` {} cannot be used: {}",
            config.blob_dir.display(),
            error.kind()
        ))
    })?;
    // The test receiver of development mode is the service itself.
    let mut allowed = config.webhook_allow_hosts.clone();
    if config.is_development() {
        allowed.push(config.listen.to_string());
    }
    let outbound = outbound::Sender::new(outbound::Allow::new(&allowed), lookup)
        .map_err(|_| StartError("the client for deliveries cannot be built".to_owned()))?;
    let result_schemas = results::schemas()
        .map_err(|fault| StartError(format!("the result schema does not compile: {fault}")))?;
    let erasure_schema = erasures::schema()
        .map_err(|fault| StartError(format!("the erasure profile does not compile: {fault}")))?;
    let work_request_schema = work_orders::schema().map_err(|fault| {
        StartError(format!(
            "the work request profile does not compile: {fault}"
        ))
    })?;
    tracing::info!(
        catalog = loaded.catalog.version().as_str(),
        job_types = loaded.catalog.jobs().len(),
        firms = loaded.directory.firms.len(),
        "catalogue and data directory loaded"
    );
    for framework in &loaded.directory.frameworks {
        tracing::info!(
            firm = framework.firm.as_str(),
            version = framework.version.as_str(),
            "framework loaded"
        );
    }
    Ok(AppState::new(Inner {
        pool,
        // Outside development mode nothing may empty the append-only tables.
        owner: owner.filter(|_| config.is_development()),
        clock,
        catalog: std::sync::Arc::new(loaded.catalog),
        catalogs: std::sync::Mutex::default(),
        blobs,
        decodes: tokio::sync::Semaphore::new(photos::DECODES),
        outbound,
        deliveries: tokio::sync::Notify::new(),
        sending: std::sync::Mutex::default(),
        requests: tokio::sync::Semaphore::new(delivery::OVERALL),
        result_schemas,
        erasure_schema,
        work_request_schema,
        work_requests: loaded.work_requests,
        directory: loaded.directory,
        dev_tokens,
        sink: std::sync::Mutex::default(),
        sender,
        signer,
        key_valid_from,
        sample_key,
        exports: std::sync::Mutex::default(),
        export_gate: std::sync::Mutex::default(),
        terms: std::sync::Mutex::default(),
        config,
    }))
}

/// The development sample key's text: published, so development mode samples the same
/// jobs everywhere.
const DEVELOPMENT_SAMPLE_TEXT: &str = "fieldlink-development-sample-1";

/// The signing key, its first day and the sample key. Outside development mode each
/// must be configured, the key file must be the deployment's own and readable by the
/// service alone, and a framework that samples needs the sample key.
fn keys(
    config: &Config,
    loaded: &load::Loaded,
) -> Result<
    (
        fieldlink_core::keys::Signing,
        fieldlink_core::Date,
        state::SampleKey,
    ),
    StartError,
> {
    let development = config.is_development();
    let refused = |path: &std::path::Path, fault: signing::KeyFault| {
        StartError(format!(
            "configuration: `record.signing_key_file` {}: {}",
            path.display(),
            fault.reason()
        ))
    };
    let signer = match &config.signing_key_file {
        Some(path) => {
            let seed = signing::read_seed(path).map_err(|fault| refused(path, fault))?;
            let signer = fieldlink_core::keys::Signing::from_seed(&seed.0);
            if signer.is_development() {
                return Err(refused(path, signing::KeyFault::Development));
            }
            signer
        }
        None if development => fieldlink_core::keys::Signing::development(),
        None => {
            return Err(StartError(
                "configuration: `record.signing_key_file` is missing".to_owned(),
            ));
        }
    };
    let valid_from = config
        .signing_key_valid_from
        .as_deref()
        .or(development.then_some(fieldlink_core::keys::DEVELOPMENT_VALID_FROM))
        .and_then(|day| fieldlink_core::Date::parse(day).ok())
        .ok_or_else(|| {
            StartError("configuration: `record.signing_key_valid_from` is missing".to_owned())
        })?;
    let samples = loaded
        .directory
        .frameworks
        .iter()
        .any(|framework| framework.sample_percent > 0);
    let sample_key = match &config.sample_key {
        Some(key) => state::SampleKey(key.0),
        None if development || !samples => {
            state::SampleKey(sha2::Sha256::digest(DEVELOPMENT_SAMPLE_TEXT.as_bytes()).into())
        }
        None => {
            return Err(StartError(
                "configuration: `acceptance.sample_key` is missing: a framework samples \
                 (`sample_percent` above 0), and outside development mode its key is the \
                 deployment's secret"
                    .to_owned(),
            ));
        }
    };
    Ok((signer, valid_from, sample_key))
}

// ── The operations listener and the document ─────────────────────────────────

/// The operations listener: `/livez`, `/readyz`, `/metrics` with the delivery backlog.
pub fn ops_router(state: &AppState) -> Router {
    fieldlink_service::ops::router(state.pool.clone(), &[delivery::BACKLOG])
}

/// Serves this document.
#[utoipa::path(
    get, path = "/openapi.json", operation_id = "openapi", tag = "service",
    responses(
        (status = 200, description = "The OpenAPI 3.1 document of this interface. Outside development mode it needs a credential.", body = Object),
        (status = "default", description = "A refusal.", body = api::Problem, content_type = "application/problem+json"),
    ),
    security((), ("bearer" = []))
)]
async fn document() -> Json<OpenApi> {
    Json(openapi())
}

const DESCRIPTION: &str = "\
The interface of fieldlinkd: jobs arrive as documents or as a spreadsheet, form packages, \
are called off to a firm and answered from a link.

**Credentials.** `Authorization: Bearer <token>` and nothing else: never a query, a path \
or a cookie. A static token stands for one role: `coordinator` may do everything on the \
Auftraggeber's side, `system` (a client system) may send and read jobs, read results and \
photos and read events, `subscriber` may read events and nothing else. A link key stands \
for a firm's office (`flf_…`, the routes under `/api/v1/firm`) or for a Monteur (`flm_…`, \
the routes under `/api/v1/field`). A missing, malformed, unknown, expired or ended \
token of any kind is answered with one and the same `401`; a valid token on a route of \
another kind with `403`; an id outside a link's reach with `404`, as an unknown id is. \
Where the operator configures `[operator] header`, a coordinator request also carries the \
sign-in proxy's header naming the person, else it is refused with `401`; events name the \
person by that id only. The routes under `/api/v1/offers/{key}` need no token: the key of \
the link is the capability. Probes and metrics are on the operations listener, not on this port.

**Refusals.** Every refusal is `application/problem+json` (RFC 9457) with a stable `code`, \
a `type` of `https://fieldlink.dev/problems/<code>`, a German `detail` a person can act \
on, and `faults` by field where there are any.

**Idempotency.** A `POST` with an `Idempotency-Key` header is answered once: the same key \
and request within 24 hours get the stored answer with `Idempotent-Replayed: true`; the \
same key with another request is refused with `idempotency-mismatch`. Keys are kept per \
role; the routes of a link do not use them, and answer a visit ended twice with the same \
body as the first time. A work order is keyed by its `client_reference` instead, for as \
long as it exists.

**Times** are RFC 3339 in UTC. Every time comes from the service's clock.

**Development mode.** The routes under `/api/v1/dev` exist only when the service is \
started with `environment = \"development\"`; otherwise they answer `404`.";

fn base() -> OpenApi {
    let mut doc = OpenApiBuilder::new()
        .info(
            InfoBuilder::new()
                .title("fieldlink")
                .version(env!("CARGO_PKG_VERSION"))
                .description(Some(DESCRIPTION))
                .build(),
        )
        .build();
    let components = doc.components.get_or_insert_with(Default::default);
    components.add_security_scheme(
        "bearer",
        SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
    );
    doc
}

/// The routes that need a credential.
fn protected() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(jobs::me))
        .routes(routes!(jobs::create, jobs::list))
        .routes(routes!(jobs::read))
        .routes(routes!(jobs::why))
        .routes(routes!(jobs::cancel))
        .routes(routes!(client_appointments::state_appointment))
        .routes(routes!(household::household_link))
        .routes(routes!(disputes::dispute))
        .routes(routes!(disputes::resolution))
        .routes(routes!(jobs::event_list))
        // The whole request, whatever its parts are called.
        .routes(
            routes!(arrivals::upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES + 1024 * 1024)),
        )
        .routes(routes!(arrivals::read))
        .routes(routes!(arrivals::map))
        .routes(routes!(arrivals::check))
        .routes(routes!(arrivals::commit))
        .routes(routes!(arrivals::errors))
        .routes(routes!(erasures::receive))
        .routes(routes!(work_orders::create))
        .routes(routes!(work_orders::read))
        .routes(routes!(packages::list))
        .routes(routes!(packages::read))
        .routes(routes!(packages::call_off))
        .routes(routes!(inbox::inbox))
        .routes(routes!(results::job_result))
        .routes(routes!(results::job_result_of_visit))
        .routes(routes!(acceptance::job_acceptance))
        .routes(routes!(
            acceptance::acceptances_list,
            acceptance::acceptances_accept
        ))
        .routes(routes!(statements::statements_list))
        .routes(routes!(statements::statement_read))
        .routes(routes!(statements::statement_lines))
        .routes(routes!(statements::statement_csv))
        .routes(routes!(statements::statement_paid))
        .routes(routes!(statements::statement_objection_answer))
        .routes(routes!(statements::firm_statements))
        .routes(routes!(statements::firm_statement))
        .routes(routes!(statements::firm_statement_lines))
        .routes(routes!(statements::firm_statement_objection))
        .routes(routes!(record::job_record))
        .routes(routes!(record::job_record_bundle))
        .routes(routes!(record::firm_job_record))
        .routes(routes!(photos::job_photo))
        .routes(routes!(jobs::job_flag_seen))
        .routes(routes!(firm::firm_link_send))
        .routes(routes!(
            subscriptions::subscription_list,
            subscriptions::subscription_create
        ))
        .routes(routes!(
            subscriptions::subscription_read,
            subscriptions::subscription_update,
            subscriptions::subscription_delete
        ))
        .routes(routes!(subscriptions::subscription_pause))
        .routes(routes!(subscriptions::subscription_resume))
        .routes(routes!(subscriptions::subscription_secret))
        .routes(routes!(subscriptions::subscription_ping))
        .routes(routes!(subscriptions::subscription_replay))
        .routes(routes!(subscriptions::delivery_list))
        .routes(routes!(subscriptions::delivery_read))
        .routes(routes!(subscriptions::delivery_redeliver))
        .routes(routes!(firm::firm_home))
        .routes(routes!(firm::firm_streets))
        .routes(routes!(firm::firm_jobs))
        .routes(routes!(firm::firm_job))
        .routes(routes!(photos::firm_job_photo))
        .routes(routes!(firm::firm_people))
        .routes(routes!(
            firm::firm_person_link_create,
            firm::firm_person_link_revoke
        ))
        .routes(routes!(firm::firm_assign))
        .routes(routes!(firm::firm_unassign))
        .routes(routes!(field::field_home))
        .routes(routes!(field::field_day))
        .routes(routes!(field::field_serials))
        .routes(routes!(field::field_job))
        .routes(routes!(field::field_catalog))
        .routes(routes!(visits::field_visit_start))
        .routes(routes!(photos::field_photo_upload, photos::field_photo))
        .routes(routes!(visits::field_submit))
        .routes(routes!(visits::field_outcome))
        .routes(routes!(visits::field_abandon))
}

/// The routes that need none: the offers and the household page, whose key is the
/// capability.
fn open() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(offers::read))
        .routes(routes!(offers::take))
        .routes(routes!(offers::decline))
        .routes(routes!(household::read))
        .routes(routes!(household::day_request))
        .routes(routes!(household::take_alternative))
        .routes(routes!(keys::keys))
}

/// The routes of development mode.
fn development() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(dev::session))
        .routes(routes!(play::dev_play))
        .routes(routes!(seed::dev_seed_performance))
        .routes(routes!(dev::mail_list))
        .routes(routes!(dev::mail_read))
        .routes(routes!(dev::clock_read, dev::clock_set))
        .routes(routes!(dev::clock_advance))
        .routes(routes!(dev::reset))
        .routes(routes!(dev::sample_list))
        .routes(routes!(dev::dev_sample_photos))
        .routes(routes!(dev::dev_sample_photo))
        .routes(routes!(dev::dev_sample_scan))
        .routes(routes!(
            dev::dev_sink_receive,
            dev::dev_sink_list,
            dev::dev_sink_clear
        ))
}

fn described() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(document))
}

/// The OpenAPI 3.1 document, generated from the routes and types that serve it.
pub fn openapi() -> OpenApi {
    let mut document = OpenApiRouter::with_openapi(base())
        .merge(described())
        .merge(protected())
        .merge(open())
        .merge(development())
        .into_openapi();
    mcp::declare(&mut document);
    document
}

/// The document as the committed file holds it.
pub fn openapi_json() -> String {
    let mut text = serde_json::to_string_pretty(&openapi()).unwrap_or_default();
    text.push('\n');
    text
}

/// Headers of every answer: nothing of the interface is cached or sniffed, and no
/// address of the service, which may hold an offer key, is sent on as a referrer.
async fn answer_headers(request: Request, next: Next) -> Response {
    let interface = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // A route that states its own caching keeps it: a photo, a catalogue version.
    if interface && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// Has the deliveries looked at after every request that may have written an
/// event, so that none waits for the next tick.
async fn wake_deliveries(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let writes = request.method() != axum::http::Method::GET;
    let response = next.run(request).await;
    if writes && response.status().is_success() {
        delivery::wake(&state);
    }
    response
}

/// In development mode nothing asks for a credential, so a page whose name was
/// pointed at this machine must not count as the service's own: a request is
/// answered only under an address the service knows itself by. A client that
/// states no host is no browser.
async fn own_host(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let stated = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .or_else(|| {
            request
                .uri()
                .authority()
                .map(axum::http::uri::Authority::as_str)
        });
    let (listen, port) = (state.config.listen.to_string(), state.config.listen.port());
    let public = state.config.public_url.split_once("://");
    let own = |host: &str| {
        host.eq_ignore_ascii_case(&listen)
            || public.is_some_and(|(_, public)| host.eq_ignore_ascii_case(public))
            || ["localhost", "127.0.0.1", "[::1]"]
                .iter()
                .any(|name| host.eq_ignore_ascii_case(&format!("{name}:{port}")))
    };
    if stated.is_some_and(|host| !own(host)) {
        return Problem::new(
            fieldlink_service::ProblemCode::Forbidden,
            fieldlink_core::explain::dev_foreign_host(),
        )
        .into_response();
    }
    next.run(request).await
}

async fn no_such_method() -> Response {
    Problem::not_found().into_response()
}

/// The whole interface and the screens.
pub fn router(state: AppState) -> Router {
    let development_mode = state.config.is_development();
    let mut tokens = state.config.tokens.clone();
    if let Some(dev) = &state.dev_tokens {
        tokens.add_token(Role::Coordinator, &dev.coordinator);
        tokens.add_token(Role::System, &dev.system);
        tokens.add_token(Role::Subscriber, &dev.subscriber);
    }
    let auth = AuthState {
        tokens,
        refuse_plain: !development_mode,
        links: Some(std::sync::Arc::new(state::Links(state.clone()))),
        machines: state.config.machines.clone(),
        operator: state.config.operator.clone(),
    };
    let idempotent = IdempotencyState {
        pool: state.pool.clone(),
        clock: state.clock.clone(),
        exempt: &UNKEYED_ROUTES,
    };

    let mut protected = protected();
    let mut open = open();
    // The document needs a credential like everything else, except in development.
    if development_mode {
        open = open.merge(described()).merge(development());
    } else {
        protected = protected.merge(described());
    }
    let (protected, _) = protected.split_for_parts();
    let (open, _) = open.split_for_parts();
    // The agent surface reads what the Desk reads, so it asks what the Desk asks.
    let agents = mcp::routes(state.clone()).route_layer(axum::middleware::from_extractor::<
        fieldlink_service::auth::Coordinator,
    >());
    let protected = protected
        .merge(agents)
        .layer(from_fn_with_state(idempotent, idempotency::layer))
        .layer(from_fn_with_state(auth, authenticate));
    let mut router = protected
        .merge(open)
        .fallback(assets::serve)
        .method_not_allowed_fallback(no_such_method)
        // Each extractor states its own limit and names it when it refuses.
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(state.clone(), wake_deliveries));
    if development_mode {
        router = router.layer(from_fn_with_state(state.clone(), own_host));
    }
    router
        .layer(from_fn(answer_headers))
        // An answer the client may take gzipped goes gzipped, unless it already is
        // (the screens' files) or would not shrink (a photo).
        .layer(tower_http::compression::CompressionLayer::new())
        .layer(from_fn(telemetry::request_log))
        .with_state(state)
}

/// Every route of the document as `(method, path)`: the route table the router is
/// built from.
pub fn route_table() -> Vec<(String, String)> {
    let mut routes = Vec::new();
    for (path, item) in &openapi().paths.paths {
        let methods = [
            ("GET", &item.get),
            ("PUT", &item.put),
            ("POST", &item.post),
            ("DELETE", &item.delete),
            ("PATCH", &item.patch),
        ];
        for (method, operation) in methods {
            if operation.is_some() {
                routes.push((method.to_owned(), path.clone()));
            }
        }
    }
    routes
}
