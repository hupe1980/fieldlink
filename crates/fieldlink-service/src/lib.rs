//! # fieldlink-service
//!
//! What a fieldlink daemon is built from and nothing of its domain: configuration,
//! the one clock, bearer tokens with their roles and link keys, RFC 9457 problems, the
//! event table, the `Idempotency-Key` layer, the signing key, a store of files named by their digest,
//! signed deliveries and the guard of the addresses they go to, the probes and metrics
//! of the operations listener, logging and traces, and the shutdown signal.
//!
//! This is the only crate under `crates/` that reads a clock, a socket or the
//! environment.

#![forbid(unsafe_code)]

pub mod auth;
pub mod blobs;
pub mod clock;
pub mod config;
pub mod db;
pub mod events;
pub mod health;
pub mod idempotency;
pub mod links;
pub mod machines;
pub mod metrics;
pub mod ops;
pub mod outbound;
pub mod problem;
pub mod shutdown;
pub mod signing;
pub mod telemetry;
pub mod tx;
pub mod webhooks;

pub use auth::{Role, Tokens};
pub use clock::Clock;
pub use config::{ClockSetting, Config, Environment};
pub use problem::{Fault, Problem, ProblemCode};
