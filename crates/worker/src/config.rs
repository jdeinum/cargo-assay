//! `worker.toml`, overridable with `WORKER__SECTION__KEY` environment variables.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use config::{Environment, File, FileFormat};
use secrecy::SecretString;
use serde::Deserialize;
use tracing::info;

/// Prefix of the environment variables. They can hold secrets.
pub const ENV_PREFIX: &str = "WORKER__";

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub database: DatabaseConfig,
    pub worker: WorkerConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    /// Postgres connection string. A secret, so set it via `WORKER__DATABASE__URL`.
    pub url: Option<SecretString>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkerConfig {
    /// Jobs to run at once.
    pub max_jobs: u16,
    /// Tries before a job is marked failed.
    pub max_attempts: u16,
    /// Limit for one attempt, including the download.
    pub job_timeout_secs: u32,
    /// The verifier binary. By default, the one next to this executable.
    pub verifier: Option<PathBuf>,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            max_jobs: 4,
            max_attempts: 3,
            job_timeout_secs: 600,
            verifier: None,
        }
    }
}

impl WorkerConfig {
    pub fn job_timeout(&self) -> Duration {
        Duration::from_secs(self.job_timeout_secs.into())
    }

    pub fn verifier(&self) -> Result<PathBuf> {
        if let Some(path) = &self.verifier {
            return Ok(path.clone());
        }
        let worker = std::env::current_exe().context("finding own executable")?;
        Ok(worker.with_file_name("verifier"))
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
            Environment::with_prefix("WORKER")
                .prefix_separator("__")
                .separator("__"),
        )
        .build()
        .context("building config")?
        .try_deserialize()
        .context("parsing config")
}
