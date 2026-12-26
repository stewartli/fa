use std::str::FromStr;

use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};

pub async fn init_db() -> sqlx::Result<SqlitePool> {
    let opt = SqliteConnectOptions::from_str("sqlite:fa.db")?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with(opt)
        .await?;

    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}
