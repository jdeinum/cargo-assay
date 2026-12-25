//! Where the verifier runs.

mod process;

use std::{path::Path, pin::Pin};

use anyhow::Result;
use clap::ValueEnum;
use verifier::{Report, ValidatorKind};

use crate::config::WorkerConfig;

/// A boxed future, since async methods don't work with trait objects.
pub type RunFuture<'a> = Pin<Box<dyn Future<Output = Result<Report>> + Send + 'a>>;

/// Runs the verifier somewhere.
pub trait Runner: Send + Sync {
    /// Verify `crate_file`. `dir` is an empty directory to use freely, removed
    /// after the job.
    ///
    /// Dropping the future must stop the run. That's how timeouts work.
    fn run<'a>(&'a self, crate_file: &'a Path, dir: &'a Path) -> RunFuture<'a>;
}

/// The available runners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RunnerKind {
    /// Start the verifier as a local process, without a sandbox
    Process,
}

impl RunnerKind {
    pub fn runner(
        self,
        config: &WorkerConfig,
        validator: ValidatorKind,
    ) -> Result<Box<dyn Runner>> {
        match self {
            Self::Process => Ok(Box::new(process::Process::new(
                config.verifier()?,
                validator,
            )?)),
        }
    }
}
