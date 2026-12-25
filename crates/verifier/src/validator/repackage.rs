use std::{
    path::{Component, Path},
    process::{Command, Stdio},
};

use super::{Input, Validator};
use crate::{
    Error, Outcome, Report, Result, Source,
    package::Package,
    source::{self, Checkout},
};

/// Runs `cargo package` on the source and compares the result, file by file,
/// with the published crate.
///
/// Cargo reads the source's `.cargo/config.toml`, which can make it run
/// arbitrary programs.
///
/// WARNING: Only use this on trusted crates outside of a sandbox.
pub struct Repackage;

impl Validator for Repackage {
    fn validate(&self, input: &Input) -> Result<Report> {
        let published = Package::open(&input.crate_file)?;
        let manifest = published.manifest()?.package;

        let Some(repository) = manifest.repository.as_deref().and_then(source::clone_url) else {
            return Ok(Report::new(Outcome::NoRepository, None));
        };
        let Some(vcs) = published.vcs_info()? else {
            return Ok(Report::new(Outcome::NoVcsInfo, None));
        };
        let source = Source {
            repository,
            commit: vcs.git.sha1,
            path_in_vcs: vcs.path_in_vcs,
        };
        check_source(&source)?;
        compare(&published, &manifest.name, source)
    }
}

/// These come from the crate, so make sure they are what they should be.
fn check_source(source: &Source) -> Result<()> {
    if gix::ObjectId::from_hex(source.commit.as_bytes()).is_err() {
        return Err(Error::invalid_crate("VCS info has an invalid commit"));
    }
    let mut path = Path::new(&source.path_in_vcs).components();
    if !path.all(|c| matches!(c, Component::Normal(_))) {
        return Err(Error::invalid_crate("VCS info has an invalid path"));
    }
    Ok(())
}

/// Package `source` and compare it with `published`.
fn compare(published: &Package, name: &str, source: Source) -> Result<Report> {
    let dir = tempfile::tempdir().map_err(Error::io("creating temporary directory"))?;
    let repo = dir.path().join("repo");
    let target = dir.path().join("target");

    match source::checkout(&source.repository, &source.commit, &repo)? {
        Checkout::Done => {}
        Checkout::RepositoryUnavailable => {
            return Ok(Report::new(Outcome::RepositoryUnavailable, Some(source)));
        }
        Checkout::CommitMissing => {
            return Ok(Report::new(Outcome::CommitMissing, Some(source)));
        }
    }

    if !cargo_package(&repo.join(&source.path_in_vcs), name, &target)? {
        return Ok(Report::new(Outcome::PackageFailed, Some(source)));
    }
    let files = published.diff(&packaged(&target.join("package"))?);
    let outcome = if files.is_empty() {
        Outcome::Match
    } else {
        Outcome::Mismatch
    };
    Ok(Report {
        outcome,
        source: Some(source),
        files,
    })
}

/// Package the crate `name` in `dir`, without building it. Returns whether it
/// succeeded. Cargo's output goes to stderr.
fn cargo_package(dir: &Path, name: &str, target: &Path) -> Result<bool> {
    let status = Command::new("cargo")
        .args(["package", "--no-verify", "--allow-dirty"])
        // Resolving it would need the index, and it's not compared anyway.
        .arg("--exclude-lockfile")
        .args(["--package", name])
        .arg("--manifest-path")
        .arg(dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .map_err(Error::io("running cargo"))?;
    Ok(status.success())
}

/// The package cargo wrote to `dir`. Its name has the source's version, which
/// may not be the published one.
fn packaged(dir: &Path) -> Result<Package> {
    let entries = dir
        .read_dir()
        .map_err(Error::io("listing packaged crates"))?;
    for entry in entries {
        let path = entry.map_err(Error::io("listing packaged crates"))?.path();
        if path.extension().is_some_and(|e| e == "crate") {
            return Package::open(&path);
        }
    }
    Err(Error::io("finding packaged crate")(
        std::io::ErrorKind::NotFound.into(),
    ))
}
