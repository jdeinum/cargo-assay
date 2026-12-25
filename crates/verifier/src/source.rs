//! Getting the source a crate claims to come from.

use std::{num::NonZeroU32, path::Path, sync::atomic::AtomicBool};

use gix::{clone::PrepareFetch, create, open, progress::Discard, remote::fetch::Shallow};

use crate::{Error, Result};

/// Never interrupted, but gix requires it.
static INTERRUPT: AtomicBool = AtomicBool::new(false);

/// Parts of a web URL that come after the repository, on the usual forges.
const WEB_PATHS: [&str; 4] = ["/-/", "/tree/", "/blob/", "/src/branch/"];

pub enum Checkout {
    Done,
    /// The repository doesn't exist, or isn't public.
    RepositoryUnavailable,
    /// The repository doesn't have the commit.
    CommitMissing,
}

/// The URL to clone, given a manifest's `repository`. Links into a repository
/// are common there, e.g. `https://github.com/a/b/tree/main/crates/c`.
///
/// Only HTTP(S) is supported: anything else could read local files or run ssh.
pub fn clone_url(repository: &str) -> Option<String> {
    let url = repository.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let url = url.split(['#', '?']).next()?;
    let end = WEB_PATHS.iter().filter_map(|p| url.find(p)).min();
    Some(
        url[..end.unwrap_or(url.len())]
            .trim_end_matches('/')
            .to_owned(),
    )
}

/// Fetch only `commit` from `url`, and check it out in the empty directory `dir`.
pub fn checkout(url: &str, commit: &str, dir: &Path) -> Result<Checkout> {
    match try_checkout(url, commit, dir) {
        Ok(()) => Ok(Checkout::Done),
        // GitHub asks for a login rather than admit a repository doesn't exist.
        Err(e) if e.is_unauthenticated() || e.is_not_found() => Ok(Checkout::RepositoryUnavailable),
        Err(e) if is_commit_missing(&e) => Ok(Checkout::CommitMissing),
        Err(e) => Err(Error::fetch(e)),
    }
}

fn try_checkout(url: &str, commit: &str, dir: &Path) -> gix::Result<()> {
    // Isolated: the user's git config must not affect the result.
    let mut fetch = PrepareFetch::new(
        url,
        dir,
        create::Kind::WithWorktree,
        create::Options::default(),
        open::Options::isolated(),
    )?
    .with_revision(Some(commit))?
    .with_shallow(Shallow::DepthAtRemote(NonZeroU32::MIN))
    .configure_connection(|connection| {
        // Never prompt, or use the user's credentials.
        connection.set_credentials(|_| Ok(None));
        Ok(())
    });
    let (mut checkout, _) = fetch.fetch_then_checkout(Discard, &INTERRUPT)?;
    checkout.main_worktree(Discard, &INTERRUPT)?;
    Ok(())
}

/// Servers have no dedicated error for this, only a message.
fn is_commit_missing(e: &gix::Error) -> bool {
    e.iter_errors()
        .any(|e| e.to_string().contains("not our ref"))
}

#[cfg(test)]
mod tests {
    use super::clone_url;

    #[test]
    fn clone_url_strips_web_paths() {
        for url in [
            "https://github.com/a/b",
            "https://github.com/a/b/",
            "https://github.com/a/b/tree/main/crates/c",
            "https://github.com/a/b/blob/main/README.md",
            "https://github.com/a/b#readme",
        ] {
            assert_eq!(clone_url(url).as_deref(), Some("https://github.com/a/b"));
        }
        assert_eq!(
            clone_url("https://gitlab.com/a/b/c/-/tree/main").as_deref(),
            Some("https://gitlab.com/a/b/c")
        );
    }

    #[test]
    fn clone_url_is_http_only() {
        for url in ["", "/etc", "file:///etc", "ssh://git@github.com/a/b"] {
            assert_eq!(clone_url(url), None);
        }
    }
}
