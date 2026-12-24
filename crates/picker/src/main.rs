//! Records every crate version added or changed in the crates.io index.
//!
//! Each run is a cycle: fetch the index, diff it against the last commit we
//! stored, write the affected `(name, version)` pairs to Postgres, and only
//! then advance the last-seen ref. Writes are idempotent, so a failed run is
//! safely retried.

mod config;
mod index;
mod model;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use model::Cycle;
use secrecy::ExposeSecret;
use sqlx::postgres::PgPoolOptions;
use tracing::info;
use tracing_subscriber::EnvFilter;

/// Record crate versions added or changed in the crates.io index.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Config file. Optional, every setting has a default.
    #[arg(long, env = "PICKER_CONFIG", default_value = "picker.toml")]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let args = Args::parse();
    let config = config::load(&args.config)?;
    let url = config
        .database
        .url
        .context("database url not set. Use PICKER__DATABASE__URL")?;

    let pool = PgPoolOptions::new()
        .connect(url.expose_secret())
        .await
        .context("connecting to postgres")?;
    sqlx::migrate!()
        .run(&pool)
        .await
        .context("running migrations")?;

    let published_after = config.index.published_after();
    let stored = Cycle::last_commit(&mut *pool.acquire().await?).await?;
    let path = config.index.path.clone();
    let cycle = tokio::task::spawn_blocking(move || index::cycle(&path, published_after, stored))
        .await
        .context("index task panicked")??;

    if cycle.versions.is_empty() {
        // Leave the ref alone so it keeps matching the last stored cycle.
        info!("no new versions, skipping cycle");
        return Ok(());
    }

    let mut tx = pool.begin().await.context("starting transaction")?;
    let cycle_id = cycle.store(&mut tx).await?;
    tx.commit().await.context("committing transaction")?;
    info!(cycle_id, "stored cycle");

    let to = cycle.to;
    let path = config.index.path;
    tokio::task::spawn_blocking(move || index::mark_seen(&path, to))
        .await
        .context("index task panicked")??;

    info!("done");
    Ok(())
}
