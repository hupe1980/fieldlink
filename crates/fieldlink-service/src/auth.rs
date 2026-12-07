//! Identity: a bearer token and nothing else. A static token stands for a role and
//! is held as a SHA-256 digest; a link key stands for a firm's office or a Monteur
//! and is looked up by its digest.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::HeaderName;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::links;
use crate::problem::{Problem, ProblemCode};

/// What a credential may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// A person coordinating work.
    Coordinator,
    /// A client system that sends jobs and reads them back.
    System,
    /// A system that reads events and nothing else.
    Subscriber,
}

impl Role {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::System => "system",
            Self::Subscriber => "subscriber",
        }
    }

    /// The role of this wire value.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "coordinator" => Some(Self::Coordinator),
            "system" => Some(Self::System),
            "subscriber" => Some(Self::Subscriber),
            _ => None,
        }
    }
}

/// The accepted tokens, each as the digest of its text.
#[derive(Clone, Default)]
pub struct Tokens {
    digests: Vec<(Role, [u8; 32])>,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let roles: Vec<&str> = self.digests.iter().map(|(role, _)| role.as_str()).collect();
        f.debug_struct("Tokens").field("roles", &roles).finish()
    }
}

/// A digest that is not 64 hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDigest;

/// The SHA-256 digest of a token.
pub fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// A digest as 64 lower-case hex digits.
pub fn hex(digest: &[u8]) -> String {
    use fmt::Write as _;
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

impl Tokens {
    /// Accepts the token whose digest is `hex`, 64 hex digits, for `role`.
    pub fn add_digest(&mut self, role: Role, hex: &str) -> Result<(), InvalidDigest> {
        let bytes = hex.as_bytes();
        if bytes.len() != 64 {
            return Err(InvalidDigest);
        }
        let mut digest = [0_u8; 32];
        for (index, pair) in bytes.chunks(2).enumerate() {
            let text = std::str::from_utf8(pair).map_err(|_| InvalidDigest)?;
            digest[index] = u8::from_str_radix(text, 16).map_err(|_| InvalidDigest)?;
        }
        self.digests.push((role, digest));
        Ok(())
    }

    /// Accepts `token` for `role`.
    pub fn add_token(&mut self, role: Role, token: &str) {
        self.digests.push((role, digest(token)));
    }

    /// The role `token` stands for. Every stored digest is compared in full, so the
    /// time taken says nothing about how close a guess was.
    pub fn role_of(&self, token: &str) -> Option<Role> {
        // A shorter token is no credential, whatever digest the configuration holds.
        if token.chars().count() < crate::config::MIN_TOKEN_CHARS {
            return None;
        }
        let given = digest(token);
        let mut found = None;
        for (role, stored) in &self.digests {
            let mut difference = 0_u8;
            for (a, b) in given.iter().zip(stored) {
                difference |= a ^ b;
            }
            if difference == 0 {
                found = Some(*role);
            }
        }
        found
    }
}

/// Finds whom a link key stands for. The daemon implements it over its tables and
/// its clock: only a key that is live and not past its end is found.
pub trait LinkLookup: Send + Sync {
    /// The principal of the key of `kind` whose digest is `digest`.
    fn find<'a>(
        &'a self,
        kind: links::Kind,
        digest: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<Principal>> + Send + 'a>>;
}

/// What the credential check needs.
#[derive(Clone)]
pub struct AuthState {
    /// The accepted static tokens.
    pub tokens: Tokens,
    /// Whether a request a proxy marks as plain HTTP is refused.
    pub refuse_plain: bool,
    /// Where link keys are looked up; without it no link key is a credential.
    pub links: Option<Arc<dyn LinkLookup>>,
    /// The issuer whose access tokens admit machine callers.
    pub machines: Option<crate::machines::Machines>,
    /// The headers the operator's proxy names the signed-in person with.
    pub operator: Option<OperatorHeaders>,
}

/// The headers of the operator's proxy: an id for records and events, and a name for
/// screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorHeaders {
    /// The person's id, such as the identity provider's subject.
    pub id: HeaderName,
    /// The person's display name; the id stands in without it.
    pub name: Option<HeaderName>,
}

/// The person behind a coordinator request, as the operator's proxy names them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Operator {
    /// The id.
    pub id: String,
    /// The display name.
    pub name: String,
}

/// The longest operator id or name taken from a header.
pub const OPERATOR_MAX_CHARS: usize = 200;

/// Who acted: the request's credential as records and events name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// A coordinator, named when the operator's proxy names them.
    Coordinator {
        /// The credential.
        credential: String,
        /// The person.
        operator: Option<Operator>,
    },
    /// A client system or a reader of events.
    System {
        /// The machine's subject or the token's digest prefix.
        credential: String,
    },
    /// A firm's office or one of its Monteure: the firm is the partner, never the person.
    Firm {
        /// The firm's id.
        firm: String,
        /// The link.
        credential: String,
    },
    /// A household on its appointment page: the link is the capability, never a person.
    Household {
        /// The link's id.
        link: String,
    },
    /// The service's own clock.
    Pass,
}

impl Actor {
    /// The `CloudEvents` `authtype`.
    pub const fn authtype(&self) -> &'static str {
        match self {
            Self::Coordinator { .. } => "user",
            Self::System { .. } => "service_account",
            Self::Firm { .. } => "app_user",
            Self::Household { .. } => "unauthenticated",
            Self::Pass => "system",
        }
    }

    /// The `CloudEvents` `authid`: an id, never a display name or a Monteur.
    pub fn authid(&self) -> Option<String> {
        match self {
            Self::Coordinator {
                operator: Some(operator),
                ..
            } => Some(format!("operator:{}", operator.id)),
            Self::Coordinator { credential, .. } => Some(format!("token:{credential}")),
            Self::System { credential } => Some(format!("system:{credential}")),
            Self::Firm { firm, .. } => Some(format!("firm:{firm}")),
            Self::Household { .. } | Self::Pass => None,
        }
    }

    /// The operator, when a coordinator was named.
    pub const fn operator(&self) -> Option<&Operator> {
        match self {
            Self::Coordinator { operator, .. } => operator.as_ref(),
            _ => None,
        }
    }

    /// The actor as a history entry keeps it: kind, and the operator's name or the
    /// firm; no credential.
    pub fn record(&self) -> serde_json::Value {
        match self {
            Self::Coordinator { operator, .. } => match operator {
                Some(operator) => serde_json::json!({ "kind": "coordinator",
                    "operator_id": operator.id, "name": operator.name }),
                None => serde_json::json!({ "kind": "coordinator" }),
            },
            Self::System { .. } => serde_json::json!({ "kind": "system" }),
            Self::Firm { firm, .. } => serde_json::json!({ "kind": "firm", "firm": firm }),
            Self::Household { .. } => serde_json::json!({ "kind": "household" }),
            Self::Pass => serde_json::json!({ "kind": "pass" }),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Actor {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| Problem::new(ProblemCode::Unauthorised, UNAUTHORISED))
    }
}

/// A header value an operator may be named by: 1 to 200 characters of UTF-8, no
/// control character.
fn operator_value(value: Option<&axum::http::HeaderValue>) -> Option<String> {
    let text = std::str::from_utf8(value?.as_bytes()).ok()?.trim();
    let fits = !text.is_empty()
        && text.chars().count() <= OPERATOR_MAX_CHARS
        && !text.chars().any(char::is_control);
    fits.then(|| text.to_owned())
}

/// The refusal of a coordinator request the proxy did not name.
pub const NO_OPERATOR: &str = "Die Anmeldung fehlt: Die Anfrage kam ohne den Namen der \
                               angemeldeten Person über den Anmelde-Proxy. Bitte über die \
                               Anmeldung des Betreibers öffnen.";

impl fmt::Debug for AuthState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthState")
            .field("tokens", &self.tokens)
            .field("refuse_plain", &self.refuse_plain)
            .field("links", &self.links.is_some())
            .field("machines", &self.machines)
            .field("operator", &self.operator)
            .finish()
    }
}

/// Who sent the request; set by [`authenticate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    /// The holder of a static token.
    Static(Role),
    /// A firm's office, by its link.
    Firm {
        /// The firm's id.
        firm: String,
        /// The link the key belongs to.
        link_id: Uuid,
    },
    /// A Monteur, by his link.
    Monteur {
        /// The Monteur.
        monteur_id: Uuid,
        /// The firm he works for.
        firm: String,
        /// His id among the firm's people.
        person: String,
        /// The link the key belongs to.
        link_id: Uuid,
    },
}

/// The one answer to a token that is missing, malformed, unknown, expired or ended,
/// whatever its kind: the refusal says nothing about which it was.
pub const UNAUTHORISED: &str = "Die Anfrage braucht ein gültiges Zugangstoken im \
                                Authorization-Header (Authorization: Bearer …). In der Adresse \
                                wird keines angenommen.";

fn unauthorised(detail: &str) -> Response {
    Problem::new(ProblemCode::Unauthorised, detail).into_response()
}

async fn principal_of(auth: &AuthState, token: &str) -> Option<(Principal, Option<String>)> {
    if let Some(role) = auth.tokens.role_of(token) {
        return Some((Principal::Static(role), None));
    }
    // A JWT has three parts; a link key and a static token have none.
    if token.split('.').count() == 3 {
        let caller = auth.machines.as_ref()?.verify(token)?;
        return Some((Principal::Static(caller.role), Some(caller.subject)));
    }
    let (kind, digest) = links::parse(token)?;
    let principal = auth.links.as_ref()?.find(kind, &digest).await?;
    Some((principal, None))
}

/// The layer in front of every protected route: the bearer token of the
/// `Authorization` header and nothing else is a credential.
pub async fn authenticate(
    State(auth): State<AuthState>,
    mut request: Request,
    next: Next,
) -> Response {
    let plain = request
        .headers()
        .get("x-forwarded-proto")
        .is_some_and(|proto| proto.as_bytes().eq_ignore_ascii_case(b"http"));
    if auth.refuse_plain && plain {
        return unauthorised(
            "Über eine unverschlüsselte Verbindung wird kein Zugangstoken angenommen. Bitte \
             https verwenden.",
        );
    }
    let token = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let principal = match token {
        Some(token) => principal_of(&auth, token).await,
        None => None,
    };
    let Some((principal, subject)) = principal else {
        return unauthorised(UNAUTHORISED);
    };
    let credential = match &principal {
        // A machine is named by its issuer's `sub`, never by its token.
        Principal::Static(_) if subject.is_some() => subject.unwrap_or_default(),
        Principal::Static(_) => hex(&digest(token.unwrap_or_default()))[..16].to_owned(),
        Principal::Firm { link_id, .. } | Principal::Monteur { link_id, .. } => link_id.to_string(),
    };
    let actor = match &principal {
        Principal::Static(Role::Coordinator) => {
            // Believed only with the coordinator's token, which only the proxy holds.
            let operator = match &auth.operator {
                None => None,
                Some(headers) => {
                    let id = operator_value(request.headers().get(&headers.id));
                    // A proxy sends no display name for some accounts: the id stands in.
                    let name = headers
                        .name
                        .as_ref()
                        .and_then(|name| request.headers().get(name))
                        .map(|value| operator_value(Some(value)));
                    match (id, name) {
                        (Some(id), None) => Some(Operator {
                            name: id.clone(),
                            id,
                        }),
                        (Some(id), Some(Some(name))) => Some(Operator { id, name }),
                        _ => return unauthorised(NO_OPERATOR),
                    }
                }
            };
            Actor::Coordinator {
                credential: credential.clone(),
                operator,
            }
        }
        Principal::Static(_) => Actor::System {
            credential: credential.clone(),
        },
        Principal::Firm { firm, .. } | Principal::Monteur { firm, .. } => Actor::Firm {
            firm: firm.clone(),
            credential: credential.clone(),
        },
    };
    request.extensions_mut().insert(principal);
    request.extensions_mut().insert(Credential(credential));
    request.extensions_mut().insert(actor);
    next.run(request).await
}

/// Which credential sent a request, as a record of who did something keeps it: the
/// first 16 hex digits of a static token's digest, or a link's id. Never the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential(pub String);

impl<S: Send + Sync> FromRequestParts<S> for Credential {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| Problem::new(ProblemCode::Unauthorised, UNAUTHORISED))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Principal {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        // A route outside the credential layer has no principal and stays closed.
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| Problem::new(ProblemCode::Unauthorised, UNAUTHORISED))
    }
}

/// `forbidden`: a valid credential of a kind the route is not for.
fn forbidden(detail: &str) -> Problem {
    Problem::new(ProblemCode::Forbidden, detail)
}

/// Requires the coordinator's role.
#[derive(Debug, Clone, Copy)]
pub struct Coordinator;

impl<S: Send + Sync> FromRequestParts<S> for Coordinator {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        match Principal::from_request_parts(parts, state).await? {
            Principal::Static(Role::Coordinator) => Ok(Self),
            _ => Err(forbidden(
                "Das ist der Koordination vorbehalten; dieses Zugangstoken reicht dafür nicht.",
            )),
        }
    }
}

/// Requires the coordinator's or a client system's role.
#[derive(Debug, Clone, Copy)]
pub struct CoordinatorOrSystem(pub Role);

impl<S: Send + Sync> FromRequestParts<S> for CoordinatorOrSystem {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        match Principal::from_request_parts(parts, state).await? {
            Principal::Static(role @ (Role::Coordinator | Role::System)) => Ok(Self(role)),
            _ => Err(forbidden(
                "Das ist der Koordination und dem System des Auftraggebers vorbehalten; dieses \
                 Zugangstoken reicht dafür nicht.",
            )),
        }
    }
}

/// Requires a static role: whoever may read events.
#[derive(Debug, Clone, Copy)]
pub struct EventReader(pub Role);

impl<S: Send + Sync> FromRequestParts<S> for EventReader {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        match Principal::from_request_parts(parts, state).await? {
            Principal::Static(role) => Ok(Self(role)),
            _ => Err(forbidden(
                "Ereignisse liest nur ein Zugangstoken des Auftraggebers; ein Link reicht dafür \
                 nicht.",
            )),
        }
    }
}

/// Requires a firm's link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmOffice {
    /// The firm's id.
    pub firm: String,
    /// The link the key belongs to.
    pub link_id: Uuid,
}

impl<S: Send + Sync> FromRequestParts<S> for FirmOffice {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        match Principal::from_request_parts(parts, state).await? {
            Principal::Firm { firm, link_id } => Ok(Self { firm, link_id }),
            _ => Err(forbidden(
                "Das gehört zum Arbeitsbereich einer Firma; dieses Zugangstoken reicht dafür nicht.",
            )),
        }
    }
}

/// Requires a Monteur's link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldApp {
    /// The Monteur.
    pub monteur_id: Uuid,
    /// The firm he works for.
    pub firm: String,
    /// His id among the firm's people.
    pub person: String,
    /// The link the key belongs to.
    pub link_id: Uuid,
}

impl<S: Send + Sync> FromRequestParts<S> for FieldApp {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        match Principal::from_request_parts(parts, state).await? {
            Principal::Monteur {
                monteur_id,
                firm,
                person,
                link_id,
            } => Ok(Self {
                monteur_id,
                firm,
                person,
                link_id,
            }),
            _ => Err(forbidden(
                "Das gehört zu Einsatz, der Anwendung des Monteurs; dieses Zugangstoken reicht \
                 dafür nicht.",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::routing::get;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    const COORDINATOR: &str = "coordinator-token-0123456789abcdef";
    const SYSTEM: &str = "system-token-0123456789abcdef-xyz";
    const SUBSCRIBER: &str = "subscriber-token-0123456789abcdef";

    /// The links a test knows, by digest; `None` stands for one that has ended.
    struct Known(Vec<(links::Kind, String, Option<Principal>)>);

    impl LinkLookup for Known {
        fn find<'a>(
            &'a self,
            kind: links::Kind,
            digest: &'a str,
        ) -> Pin<Box<dyn Future<Output = Option<Principal>> + Send + 'a>> {
            let found = self
                .0
                .iter()
                .find(|(known, stored, _)| *known == kind && stored == digest)
                .and_then(|(_, _, principal)| principal.clone());
            Box::pin(async move { found })
        }
    }

    const FIRM_KEY: &str = "flf_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const MONTEUR_KEY: &str = "flm_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
    const ENDED_KEY: &str = "flm_CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";

    fn known() -> Known {
        let firm = Principal::Firm {
            firm: "elektro-meier".to_owned(),
            link_id: Uuid::nil(),
        };
        let monteur = Principal::Monteur {
            monteur_id: Uuid::nil(),
            firm: "elektro-meier".to_owned(),
            person: "jonas-keller".to_owned(),
            link_id: Uuid::nil(),
        };
        Known(vec![
            (links::Kind::Firm, links::digest(FIRM_KEY), Some(firm)),
            (
                links::Kind::Monteur,
                links::digest(MONTEUR_KEY),
                Some(monteur),
            ),
            (links::Kind::Monteur, links::digest(ENDED_KEY), None),
        ])
    }

    fn name(principal: &Principal) -> String {
        match principal {
            Principal::Static(role) => role.as_str().to_owned(),
            Principal::Firm { firm, .. } => format!("firm {firm}"),
            Principal::Monteur { firm, person, .. } => format!("monteur {firm}/{person}"),
        }
    }

    fn app(refuse_plain: bool) -> Router {
        app_with(refuse_plain, None)
    }

    fn app_with(refuse_plain: bool, operator: Option<OperatorHeaders>) -> Router {
        let mut tokens = Tokens::default();
        tokens
            .add_digest(Role::Coordinator, &hex(&digest(COORDINATOR)))
            .unwrap();
        tokens.add_token(Role::System, SYSTEM);
        tokens.add_token(Role::Subscriber, SUBSCRIBER);
        let auth = AuthState {
            tokens,
            refuse_plain,
            links: Some(Arc::new(known())),
            machines: None,
            operator,
        };
        Router::new()
            .route(
                "/actor",
                get(|actor: Actor| async move {
                    format!(
                        "{} {}",
                        actor.authtype(),
                        actor.authid().unwrap_or_default()
                    )
                }),
            )
            .route(
                "/any",
                get(|principal: Principal| async move { name(&principal) }),
            )
            .route("/desk", get(|_: Coordinator| async { "desk" }))
            .route("/jobs", get(|_: CoordinatorOrSystem| async { "jobs" }))
            .route("/events", get(|_: EventReader| async { "events" }))
            .route(
                "/firm",
                get(|office: FirmOffice| async move { office.firm }),
            )
            .route(
                "/einsatz",
                get(|monteur: FieldApp| async move { monteur.person }),
            )
            .layer(axum::middleware::from_fn_with_state(auth, authenticate))
            .route("/unlayered", get(|_: Principal| async { "open" }))
    }

    async fn call(app: Router, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, String) {
        let mut request = axum::http::Request::builder().uri(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = app
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    fn bearer(token: &str) -> String {
        format!("Bearer {token}")
    }

    #[tokio::test]
    async fn a_token_is_a_credential_only_in_the_authorization_header() {
        let ok = call(
            app(false),
            "/any",
            &[("authorization", &bearer(COORDINATOR))],
        )
        .await;
        assert_eq!(ok, (StatusCode::OK, "coordinator".to_owned()));
        for uri in [
            format!("/any?token={COORDINATOR}"),
            format!("/any?access_token={COORDINATOR}"),
            format!("/any?authorization=Bearer%20{COORDINATOR}"),
        ] {
            let (status, body) = call(app(false), &uri, &[]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert!(body.contains("\"code\":\"unauthorised\"") && !body.contains(COORDINATOR));
        }
        for wrong in [
            bearer("coordinator-token-0123456789abcdeX"),
            COORDINATOR.to_owned(),
            format!("Basic {COORDINATOR}"),
            format!("bearer {COORDINATOR}"),
            bearer(""),
        ] {
            let (status, body) = call(app(false), "/any", &[("authorization", &wrong)]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong}");
            assert!(!body.contains("0123456789"));
        }
        let cookie = format!("token={COORDINATOR}");
        assert_eq!(
            call(app(false), "/any", &[("cookie", &cookie)]).await.0,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn a_role_is_required_where_a_route_asks_for_it() {
        let coordinator = [("authorization", bearer(COORDINATOR))];
        let system = [("authorization", bearer(SYSTEM))];
        let as_ref = |h: &[(&'static str, String)]| -> Vec<(&'static str, String)> { h.to_vec() };
        let run = |uri: &'static str, headers: Vec<(&'static str, String)>| async move {
            let headers: Vec<(&str, &str)> =
                headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
            call(app(false), uri, &headers).await
        };
        assert_eq!(run("/desk", as_ref(&coordinator)).await.0, StatusCode::OK);
        let (status, body) = run("/desk", as_ref(&system)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("\"code\":\"forbidden\""));
        assert_eq!(run("/any", as_ref(&system)).await.1, "system");
        // Deny by default: an extractor outside the layer finds nobody.
        assert_eq!(
            run("/unlayered", as_ref(&coordinator)).await.0,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn a_credential_over_a_plain_connection_is_refused() {
        let headers = [
            ("authorization", bearer(COORDINATOR)),
            ("x-forwarded-proto", "http".to_owned()),
        ];
        let headers: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (status, body) = call(app(true), "/any", &headers).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("unverschlüsselte"));
        assert_eq!(call(app(false), "/any", &headers).await.0, StatusCode::OK);
        let https = [
            ("authorization", headers[0].1),
            ("x-forwarded-proto", "https"),
        ];
        assert_eq!(call(app(true), "/any", &https).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn every_kind_of_credential_reaches_its_routes_and_no_other() {
        // The rows are the credentials, the columns the routes of each extractor.
        let routes = ["/desk", "/jobs", "/events", "/firm", "/einsatz"];
        let table = [
            (COORDINATOR, [true, true, true, false, false]),
            (SYSTEM, [false, true, true, false, false]),
            (SUBSCRIBER, [false, false, true, false, false]),
            (FIRM_KEY, [false, false, false, true, false]),
            (MONTEUR_KEY, [false, false, false, false, true]),
        ];
        for (token, allowed) in table {
            for (route, allowed) in routes.into_iter().zip(allowed) {
                let (status, body) =
                    call(app(false), route, &[("authorization", &bearer(token))]).await;
                if allowed {
                    assert_eq!(status, StatusCode::OK, "{token} {route}");
                } else {
                    assert_eq!(status, StatusCode::FORBIDDEN, "{token} {route}");
                    assert!(body.contains("\"code\":\"forbidden\""));
                    assert!(!body.contains(token));
                }
            }
        }
        let firm = [("authorization", bearer(FIRM_KEY))];
        let headers: Vec<(&str, &str)> = firm.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(
            call(app(false), "/any", &headers).await.1,
            "firm elektro-meier"
        );
        assert_eq!(call(app(false), "/firm", &headers).await.1, "elektro-meier");
        let monteur = [("authorization", bearer(MONTEUR_KEY))];
        let headers: Vec<(&str, &str)> = monteur.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(
            call(app(false), "/any", &headers).await.1,
            "monteur elektro-meier/jonas-keller"
        );
        assert_eq!(
            call(app(false), "/einsatz", &headers).await.1,
            "jonas-keller"
        );
    }

    #[tokio::test]
    async fn every_invalid_token_gets_the_one_answer() {
        let (_, expected) = call(app(false), "/any", &[]).await;
        assert!(expected.contains("\"code\":\"unauthorised\""));
        let unknown_firm = FIRM_KEY.replace('A', "D");
        let wrong_kind = MONTEUR_KEY.replace("flm_", "flf_");
        let short = &MONTEUR_KEY[..46];
        for token in [
            ENDED_KEY,
            unknown_firm.as_str(),
            wrong_kind.as_str(),
            short,
            "flm_",
            "flx_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
            "unknown-static-token-0123456789abcdef",
            "",
        ] {
            for route in ["/any", "/desk", "/firm", "/einsatz", "/events"] {
                let (status, body) =
                    call(app(false), route, &[("authorization", &bearer(token))]).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{token} {route}");
                assert_eq!(body, expected, "{token} {route}");
            }
        }
        // A link key is a credential in the header alone.
        for uri in [
            format!("/einsatz?token={MONTEUR_KEY}"),
            format!("/einsatz?access_token={MONTEUR_KEY}"),
            format!("/einsatz/{MONTEUR_KEY}"),
            format!("/firm?key={FIRM_KEY}"),
        ] {
            let (status, body) = call(app(false), &uri, &[]).await;
            assert!(
                status == StatusCode::UNAUTHORIZED || status == StatusCode::NOT_FOUND,
                "{uri}"
            );
            assert!(!body.contains("BBBB") && !body.contains("AAAA"));
        }
        let cookie = format!("token={MONTEUR_KEY}");
        assert_eq!(
            call(app(false), "/einsatz", &[("cookie", &cookie)]).await.1,
            expected
        );
    }

    #[tokio::test]
    async fn without_a_lookup_no_link_key_is_a_credential() {
        let mut tokens = Tokens::default();
        tokens.add_token(Role::System, SYSTEM);
        let auth = AuthState {
            tokens,
            refuse_plain: false,
            links: None,
            machines: None,
            operator: None,
        };
        let app = Router::new()
            .route(
                "/any",
                get(|principal: Principal| async move { name(&principal) }),
            )
            .layer(axum::middleware::from_fn_with_state(auth, authenticate));
        let (status, _) = call(app.clone(), "/any", &[("authorization", &bearer(FIRM_KEY))]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(app, "/any", &[("authorization", &bearer(SYSTEM))]).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[test]
    fn digests_are_64_hex_digits_and_never_printed() {
        let mut tokens = Tokens::default();
        for bad in [
            "",
            "abc",
            &"g".repeat(64),
            &"a".repeat(63),
            &"a".repeat(65),
            &"ä".repeat(32),
        ] {
            assert_eq!(
                tokens.add_digest(Role::System, bad),
                Err(InvalidDigest),
                "{bad}"
            );
        }
        tokens.add_token(Role::System, SYSTEM);
        assert_eq!(tokens.role_of(SYSTEM), Some(Role::System));
        assert_eq!(tokens.role_of(COORDINATOR), None);
        // A digest of a short token may be configured; the token still opens nothing.
        let short = "a".repeat(31);
        tokens.add_token(Role::Coordinator, &short);
        assert_eq!(tokens.role_of(&short), None);
        let printed = format!("{tokens:?}");
        assert!(printed.contains("system") && !printed.contains(&hex(&digest(SYSTEM))[..8]));
        assert_eq!(Role::parse("coordinator"), Some(Role::Coordinator));
        assert_eq!(Role::parse("subscriber"), Some(Role::Subscriber));
        assert_eq!(Role::parse("admin"), None);
    }

    fn proxied() -> Router {
        app_with(
            false,
            Some(OperatorHeaders {
                id: HeaderName::from_static("x-forwarded-user"),
                name: Some(HeaderName::from_static("x-forwarded-preferred-username")),
            }),
        )
    }

    #[tokio::test]
    async fn a_coordinator_is_named_by_the_proxy_and_refused_without_it() {
        let token = bearer(COORDINATOR);
        let named = call(
            proxied(),
            "/actor",
            &[
                ("authorization", &token),
                ("x-forwarded-user", "a.schmidt"),
                ("x-forwarded-preferred-username", "Anna Schmidt"),
            ],
        )
        .await;
        // The id travels, the display name does not.
        assert_eq!(
            named,
            (StatusCode::OK, "user operator:a.schmidt".to_owned())
        );
        let long = "a".repeat(OPERATOR_MAX_CHARS + 1);
        for headers in [
            vec![("authorization", token.as_str())],
            vec![
                ("authorization", token.as_str()),
                ("x-forwarded-user", "  "),
            ],
            vec![
                ("authorization", token.as_str()),
                ("x-forwarded-user", long.as_str()),
            ],
            vec![
                ("authorization", token.as_str()),
                ("x-forwarded-user", "a.schmidt"),
                ("x-forwarded-preferred-username", "Anna\tSchmidt"),
            ],
        ] {
            let (status, body) = call(proxied(), "/actor", &headers).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{headers:?}");
            assert!(body.contains("Anmeldung"));
        }
    }

    #[tokio::test]
    async fn the_operator_header_names_nobody_but_a_coordinator() {
        let system = bearer(SYSTEM);
        let answer = call(
            proxied(),
            "/actor",
            &[
                ("authorization", &system),
                ("x-forwarded-user", "a.schmidt"),
            ],
        )
        .await;
        assert_eq!(answer.0, StatusCode::OK);
        assert!(answer.1.starts_with("service_account system:") && !answer.1.contains("schmidt"));
        let monteur = bearer(MONTEUR_KEY);
        let answer = call(
            proxied(),
            "/actor",
            &[
                ("authorization", &monteur),
                ("x-forwarded-user", "a.schmidt"),
            ],
        )
        .await;
        assert_eq!(
            answer,
            (StatusCode::OK, "app_user firm:elektro-meier".to_owned())
        );
    }
}
