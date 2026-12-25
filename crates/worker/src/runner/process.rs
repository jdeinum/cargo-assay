use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::{Context, Result, bail, ensure};
use tokio::process::Command;
use tracing::debug;
use verifier::ValidatorKind;

use super::{RunFuture, Runner};
use crate::config::ENV_PREFIX;

/// How much of the verifier's output to keep in an error.
const MAX_ERROR_CHARS: usize = 2000;

/// Runs the verifier as a local process, without a sandbox.
pub struct Process {
    verifier: PathBuf,
    validator: String,
}

impl Process {
    pub fn new(verifier: PathBuf, validator: ValidatorKind) -> Result<Self> {
        ensure!(
            verifier.is_file(),
            "no verifier at {}. Build it, or set worker.verifier",
            verifier.display()
        );
        Ok(Self {
            verifier,
            validator: validator.name(),
        })
    }
}

impl Runner for Process {
    fn run<'a>(&'a self, crate_file: &'a Path, dir: &'a Path) -> RunFuture<'a> {
        Box::pin(async move {
            let mut command = Command::new(&self.verifier);
            command
                .arg("--crate-file")
                .arg(crate_file)
                .args(["--validator", &self.validator])
                // Its temporary files go with the job, even if it's killed.
                .env("TMPDIR", dir)
                .stdin(Stdio::null())
                .kill_on_drop(true);
            // It has no business with our settings, such as the database URL.
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with(ENV_PREFIX) {
                    command.env_remove(key);
                }
            }

            let output = command.output().await.context("running verifier")?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !output.status.success() {
                bail!("verifier failed, {}: {}", output.status, tail(&stderr));
            }
            debug!(%stderr, "verifier finished");
            serde_json::from_slice(&output.stdout).context("parsing report")
        })
    }
}

/// The last [`MAX_ERROR_CHARS`] of `output`, where the error usually is.
fn tail(output: &str) -> &str {
    let output = output.trim();
    output
        .char_indices()
        .rev()
        .nth(MAX_ERROR_CHARS - 1)
        .map_or(output, |(start, _)| &output[start..])
}

#[cfg(test)]
mod tests {
    use super::{MAX_ERROR_CHARS, tail};

    #[test]
    fn tail_keeps_the_end() {
        assert_eq!(tail(" short\n"), "short");
        let long = format!("start{}", "é".repeat(MAX_ERROR_CHARS));
        assert_eq!(tail(&long), "é".repeat(MAX_ERROR_CHARS));
    }
}
