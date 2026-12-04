// A comment may say now() and format!("SELECT") without harm.
async fn all(pool: &sqlx::PgPool, table: &str, name: &str) {
    sqlx::query(&format!("SELECT * FROM {table}")).execute(pool).await;
    let text = "SELECT id FROM job WHERE reference = '".to_owned() + name + "'";
    sqlx::query(sqlx::AssertSqlSafe(text)).execute(pool).await;
    sqlx::query_scalar(concat!("SELECT ", "1")).fetch_one(pool).await;
    sqlx::query("UPDATE package SET answered_at = now() WHERE id = $1").execute(pool).await;
    sqlx::query(
        statement_for(name),
    )
    .execute(pool)
    .await;
    sqlx::query(STATEMENT).execute(pool).await;
    sqlx::query("SELECT 1 WHERE $1 < CURRENT_DATE").execute(pool).await;
}
