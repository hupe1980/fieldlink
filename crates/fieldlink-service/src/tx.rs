//! The transaction every change runs in.

use sqlx::{PgPool, Postgres, Transaction};

/// A transaction of the runtime role.
pub type Tx = Transaction<'static, Postgres>;

/// Begins a transaction.
pub async fn begin(pool: &PgPool) -> Result<Tx, sqlx::Error> {
    pool.begin().await
}
