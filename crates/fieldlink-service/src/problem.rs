//! RFC 9457 problems: every refusal has one shape, a stable code and a German
//! sentence its reader can act on.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

/// The stable code of a [`Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemCode {
    /// No valid credential.
    Unauthorised,
    /// The credential's role may not do this.
    Forbidden,
    /// Nothing under this address.
    NotFound,
    /// The request cannot be read or breaks a rule; `faults` say where.
    InvalidInput,
    /// A stated limit was exceeded.
    Limit,
    /// Too many requests of one kind in a period; the next period takes them again.
    RateLimited,
    /// The request collides with what is stored.
    Conflict,
    /// The firm or the person may not do the work; `faults` carry the reasons.
    NotEligible,
    /// The action does not fit the state of its subject.
    WrongState,
    /// The idempotency key was used with another request.
    IdempotencyMismatch,
    /// The `Idempotency-Key` names another reference than the body.
    ReferenceMismatch,
    /// The upload is not the kind of file the route takes.
    UnsupportedFile,
    /// A submission whose evidence is not complete; `faults` name the unmet items.
    NotComplete,
    /// A cancel while a visit is open.
    AlreadyStarted,
    /// A subscription's address that is not allowed; `faults` say why.
    AddressRefused,
    /// The household's data was erased.
    Erased,
    /// The service cannot answer yet.
    Unavailable,
    /// A fault of the service.
    Internal,
}

impl ProblemCode {
    /// Every code.
    pub const ALL: [Self; 18] = [
        Self::Unauthorised,
        Self::Forbidden,
        Self::NotFound,
        Self::InvalidInput,
        Self::Limit,
        Self::RateLimited,
        Self::Conflict,
        Self::NotEligible,
        Self::WrongState,
        Self::IdempotencyMismatch,
        Self::ReferenceMismatch,
        Self::UnsupportedFile,
        Self::NotComplete,
        Self::AlreadyStarted,
        Self::AddressRefused,
        Self::Erased,
        Self::Unavailable,
        Self::Internal,
    ];

    /// The stable code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorised => "unauthorised",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not-found",
            Self::InvalidInput => "invalid-input",
            Self::Limit => "limit",
            Self::RateLimited => "rate-limited",
            Self::Conflict => "conflict",
            Self::NotEligible => "not-eligible",
            Self::WrongState => "wrong-state",
            Self::IdempotencyMismatch => "idempotency-mismatch",
            Self::ReferenceMismatch => "reference-mismatch",
            Self::UnsupportedFile => "unsupported-file",
            Self::NotComplete => "not-complete",
            Self::AlreadyStarted => "already-started",
            Self::AddressRefused => "address-refused",
            Self::Erased => "erased",
            Self::Unavailable => "unavailable",
            Self::Internal => "internal",
        }
    }

    /// The HTTP status.
    pub const fn status(self) -> StatusCode {
        match self {
            Self::Unauthorised => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::ReferenceMismatch => StatusCode::BAD_REQUEST,
            Self::InvalidInput
            | Self::IdempotencyMismatch
            | Self::NotComplete
            | Self::AddressRefused => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Limit => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Conflict | Self::NotEligible | Self::WrongState | Self::AlreadyStarted => {
                StatusCode::CONFLICT
            }
            Self::UnsupportedFile => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::Erased => StatusCode::GONE,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// The German title.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Unauthorised => "Nicht angemeldet",
            Self::Forbidden => "Nicht erlaubt",
            Self::NotFound => "Nicht gefunden",
            Self::InvalidInput => "Eingabe ungültig",
            Self::Limit => "Grenze überschritten",
            Self::RateLimited => "Zu viele Anfragen",
            Self::Conflict => "Konflikt",
            Self::NotEligible => "Nicht berechtigt",
            Self::WrongState => "Im jetzigen Zustand nicht möglich",
            Self::IdempotencyMismatch => "Idempotenzschlüssel schon verwendet",
            Self::ReferenceMismatch => "Schlüssel passt nicht zur Referenz",
            Self::UnsupportedFile => "Datei nicht lesbar",
            Self::NotComplete => "Noch nicht fertig",
            Self::AlreadyStarted => "Besuch läuft",
            Self::AddressRefused => "Adresse nicht erlaubt",
            Self::Erased => "Gelöscht",
            Self::Unavailable => "Nicht bereit",
            Self::Internal => "Interner Fehler",
        }
    }
}

/// One thing wrong, by field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    /// What the fault concerns: a JSON pointer into the request, or a name.
    pub field: String,
    /// The stable code.
    pub code: String,
    /// The German sentence.
    pub sentence: String,
}

/// A refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    code: ProblemCode,
    detail: String,
    faults: Vec<Fault>,
    members: Vec<(&'static str, serde_json::Value)>,
}

/// Where the problem types are described.
pub const TYPE_BASE: &str = "https://fieldlink.dev/problems/";

impl Problem {
    /// A problem of `code` with a German sentence.
    pub fn new(code: ProblemCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            faults: Vec::new(),
            members: Vec::new(),
        }
    }

    /// Adds a member of its own to the document, such as `started_at` or `from`. A
    /// member cannot replace one every problem has.
    #[must_use]
    pub fn member(mut self, name: &'static str, value: impl Into<serde_json::Value>) -> Self {
        self.members.push((name, value.into()));
        self
    }

    /// Adds the faults by field.
    #[must_use]
    pub fn faults(mut self, faults: Vec<Fault>) -> Self {
        self.faults = faults;
        self
    }

    /// The code.
    pub fn code(&self) -> ProblemCode {
        self.code
    }

    /// The sentence.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The faults by field.
    pub fn fault_list(&self) -> &[Fault] {
        &self.faults
    }

    /// `not-found`, in the words every unknown address gets.
    pub fn not_found() -> Self {
        Self::new(
            ProblemCode::NotFound,
            "Unter dieser Adresse gibt es nichts.",
        )
    }

    /// `invalid-input`.
    pub fn invalid(detail: impl Into<String>) -> Self {
        Self::new(ProblemCode::InvalidInput, detail)
    }

    /// `internal`. The cause goes to the log by its kind, never to the answer.
    pub fn internal() -> Self {
        Self::new(
            ProblemCode::Internal,
            "Das hat nicht geklappt, und es liegt nicht an der Anfrage. Bitte später erneut \
             versuchen.",
        )
    }

    /// The problem as its JSON document.
    pub fn body(&self) -> serde_json::Value {
        let mut body = serde_json::json!({
            "type": format!("{TYPE_BASE}{}", self.code.as_str()),
            "title": self.code.title(),
            "status": self.code.status().as_u16(),
            "detail": self.detail,
            "code": self.code.as_str(),
        });
        if !self.faults.is_empty() {
            body["faults"] = serde_json::json!(self.faults);
        }
        for (name, value) in &self.members {
            if body.get(name).is_none() {
                body[name] = value.clone();
            }
        }
        body
    }
}

/// `application/problem+json`.
pub const CONTENT_TYPE: &str = "application/problem+json";

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut response = (self.code.status(), Json(self.body())).into_response();
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE));
        response
    }
}

/// A database error is logged by its kind and code. Its message can quote a row, so
/// it is never logged and never answered.
impl From<sqlx::Error> for Problem {
    fn from(error: sqlx::Error) -> Self {
        let kind = match &error {
            sqlx::Error::Database(_) => "database",
            sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => "pool",
            sqlx::Error::Io(_) => "io",
            sqlx::Error::RowNotFound => "row-not-found",
            sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => "decode",
            _ => "other",
        };
        let sqlstate = error
            .as_database_error()
            .and_then(|db| db.code().map(std::borrow::Cow::into_owned));
        tracing::error!(kind, sqlstate, "database error");
        Self::internal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_has_the_one_shape() {
        let problem = Problem::invalid("Die Postleitzahl hat fünf Ziffern.").faults(vec![Fault {
            field: "/site/postcode".to_owned(),
            code: "invalid-postcode".to_owned(),
            sentence: "Die Postleitzahl hat fünf Ziffern.".to_owned(),
        }]);
        let body = problem.body();
        assert_eq!(body["type"], "https://fieldlink.dev/problems/invalid-input");
        assert_eq!(body["status"], 422);
        assert_eq!(body["code"], "invalid-input");
        assert_eq!(body["title"], "Eingabe ungültig");
        assert_eq!(body["faults"][0]["field"], "/site/postcode");
        let response = problem.into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(response.headers()[header::CONTENT_TYPE], CONTENT_TYPE);
        assert!(Problem::not_found().body().get("faults").is_none());
    }

    #[test]
    fn a_problem_can_carry_members_of_its_own() {
        let started = Problem::new(ProblemCode::AlreadyStarted, "Der Besuch läuft.")
            .member("started_at", "2026-11-24T09:31:07Z")
            .member("status", 200)
            .member("from", serde_json::Value::Null);
        let body = started.body();
        assert_eq!(body["started_at"], "2026-11-24T09:31:07Z");
        assert_eq!(body["status"], 409);
        assert!(body.get("from").is_some_and(serde_json::Value::is_null));
        assert_eq!(body["code"], "already-started");
        assert_eq!(
            ProblemCode::NotComplete.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            ProblemCode::AddressRefused.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(ProblemCode::NotComplete.as_str(), "not-complete");
        assert_eq!(ProblemCode::AddressRefused.as_str(), "address-refused");
    }

    #[test]
    fn codes_are_unique_and_titled() {
        let mut codes: Vec<&str> = ProblemCode::ALL.iter().map(|c| c.as_str()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ProblemCode::ALL.len());
        for code in ProblemCode::ALL {
            assert!(!code.title().is_empty());
            assert!(code.status().is_client_error() || code.status().is_server_error());
        }
    }
}
