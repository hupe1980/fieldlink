//! The probes: they need no credential and say nothing about the data.

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::problem::{Problem, ProblemCode};

/// The process runs.
pub fn live() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// The process can reach its database.
pub async fn ready(State(pool): State<PgPool>) -> Response {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&pool)
        .await
    {
        Ok(_) => Json(json!({ "status": "ok" })).into_response(),
        Err(_) => Problem::new(
            ProblemCode::Unavailable,
            "Die Datenbank ist nicht erreichbar.",
        )
        .into_response(),
    }
}
