//! The Postgres schema, and the domain types shared by everything that uses it.
//!
//! Migrations live here because sqlx tracks them per database: two binaries
//! embedding different sets would each reject the other's.

mod model;

use anyhow::{Context, Result};
pub use model::{CrateName, Version};
use sqlx::{PgPool, postgres::PgPoolOptions};

/// Connect to the database at `url` and apply any pending migrations.
///
/// # Errors
///
/// If the database is unreachable or a migration fails.
pub async fn connect(url: &str) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .connect(url)
        .await
        .context("connecting to postgres")?;
    sqlx::migrate!()
        .run(&pool)
        .await
        .context("running migrations")?;
    Ok(pool)
}
