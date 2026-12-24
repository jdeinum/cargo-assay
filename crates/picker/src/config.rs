//! `picker.toml`, overridable with `PICKER__SECTION__KEY` environment variables.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use config::{Environment, File, FileFormat};
use jiff::{SignedDuration, Timestamp};
use secrecy::SecretString;
use serde::Deserialize;
use tracing::info;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub database: DatabaseConfig,
    pub index: IndexConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    /// Postgres connection string. A secret, so set it via `PICKER__DATABASE__URL`.
    pub url: Option<SecretString>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IndexConfig {
    /// Bare clone of the crates.io index. Cloned here if missing.
    pub path: PathBuf,
    /// Ignore versions published before this. Overrides `lookback_days`.
    pub published_after: Option<Timestamp>,
    /// Without `published_after`, ignore versions published more than this many days ago.
    pub lookback_days: u16,
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::from("crates.io-index"),
            published_after: None,
            lookback_days: 180,
        }
    }
}

impl IndexConfig {
    /// The publish-time cutoff for this run.
    pub fn published_after(&self) -> Timestamp {
        self.published_after.unwrap_or_else(|| {
            Timestamp::now() - SignedDuration::from_hours(i64::from(self.lookback_days) * 24)
        })
    }
}

/// Load `path` if it exists, then apply environment overrides.
pub fn load(path: &Path) -> Result<Config> {
    let mut builder = config::Config::builder();
    if path.exists() {
        builder = builder.add_source(File::from(path).format(FileFormat::Toml));
    } else {
        info!(path = %path.display(), "no config file, using defaults");
    }

    builder
        .add_source(
            Environment::with_prefix("PICKER")
                .prefix_separator("__")
                .separator("__"),
        )
        .build()
        .context("building config")?
        .try_deserialize()
        .context("parsing config")
}
