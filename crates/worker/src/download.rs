//! Downloading published crates.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use db::CrateName;
use reqwest::Client;
use sha2::{Digest, Sha256};

use crate::queue::Job;

/// Download the job's `.crate` file to `path`, and check that it's the one the
/// index lists.
pub async fn download(client: &Client, job: &Job, path: &Path) -> Result<()> {
    let content = client
        .get(url(&job.name, &job.version))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .context("downloading crate")?
        .bytes()
        .await
        .context("downloading crate")?;

    let checksum = hex::encode(Sha256::digest(&content));
    ensure!(
        checksum == job.checksum,
        "downloaded crate has checksum {checksum}, expected {}",
        job.checksum
    );
    tokio::fs::write(path, content)
        .await
        .context("writing crate file")
}

fn url(name: &CrateName, version: &str) -> String {
    // Build metadata, as in `1.0.0+abc`. A plain + would be read as a space.
    let version = version.replace('+', "%2B");
    format!("https://static.crates.io/crates/{name}/{name}-{version}.crate")
}

#[cfg(test)]
mod tests {
    use db::CrateName;

    use super::url;

    #[test]
    fn url_escapes_build_metadata() {
        assert_eq!(
            url(&CrateName::from("a".to_owned()), "1.0.0+b"),
            "https://static.crates.io/crates/a/a-1.0.0%2Bb.crate"
        );
    }
}
