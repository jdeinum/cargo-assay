//! Access to the local crates.io index clone.

use std::{collections::BTreeSet, path::Path, sync::atomic::AtomicBool};

use anyhow::{Context, Result, bail};
use crates_index_diff::{
    Change, CrateVersion, Index,
    gix::{self, ObjectId},
    index::{CloneOptions, diff::Order},
};
use db::{CrateName, Version};
use jiff::Timestamp;

use crate::model::Cycle;
use tracing::{info, warn};

/// Never interrupted, but index changes require it
static INTERRUPT: AtomicBool = AtomicBool::new(false);

/// Open the index at `path`, cloning it (bare) if missing.
fn open(path: &Path) -> Result<Index> {
    Index::from_path_or_cloned_with_options(
        path,
        gix::progress::Discard,
        &INTERRUPT,
        CloneOptions::default(),
    )
    .context("opening crates.io index")
}

/// Fetch the index at `path` and diff it against the last-seen ref.
///
/// `stored` is the commit of the last stored cycle. The database is the
/// source of truth, so the ref is moved to match it first. On first run
/// neither exists, so the whole index is diffed.
pub fn cycle(path: &Path, published_after: Timestamp, stored: Option<ObjectId>) -> Result<Cycle> {
    let index = open(path)?;
    sync_seen(&index, stored)?;

    info!(path = %path.display(), "fetching index");
    let (changes, to) = index
        .peek_changes_with_options(
            gix::progress::Discard,
            &INTERRUPT,
            Order::ImplementationDefined,
        )
        .context("diffing crates.io index")?;
    let versions = versions(&changes, published_after);
    info!(%published_after, changes = changes.len(), versions = versions.len(), "diffed index");
    Ok(Cycle {
        to,
        published_after,
        versions,
    })
}

/// Point the last-seen ref at `stored`, warning if it pointed elsewhere.
/// With nothing stored, the ref is deleted.
fn sync_seen(index: &Index, stored: Option<ObjectId>) -> Result<()> {
    let repo = index.repository();
    let reference = repo
        .try_find_reference(index.seen_ref_name)
        .context("reading last-seen ref")?;
    let seen = reference
        .as_ref()
        .and_then(|r| r.try_id().map(gix::Id::detach));
    if seen == stored {
        return Ok(());
    }

    warn!(
        seen = show(seen),
        stored = show(stored),
        "last-seen ref does not match the last stored cycle, resetting it to the stored one",
    );
    match (stored, reference) {
        (Some(commit), _) => {
            if !repo.has_object(commit) {
                bail!("stored cycle commit {commit} is not in the index clone");
            }
            index
                .set_last_seen_reference(commit)
                .context("resetting last-seen ref")
        }
        (None, Some(reference)) => reference.delete().context("deleting last-seen ref"),
        (None, None) => Ok(()),
    }
}

/// Advance the last-seen ref, so the next run starts from `to`.
pub fn mark_seen(path: &Path, to: ObjectId) -> Result<()> {
    open(path)?
        .set_last_seen_reference(to)
        .context("updating last-seen ref")
}

/// Unique versions published at or after `published_after` that were added, yanked or
/// unyanked. Deletions, and versions without a publish time, are skipped.
fn versions(changes: &[Change], published_after: Timestamp) -> Vec<Version> {
    changes
        .iter()
        .filter_map(|change| match change {
            Change::Added(v)
            | Change::AddedAndYanked(v)
            | Change::Yanked(v)
            | Change::Unyanked(v) => Some(v),
            Change::CrateDeleted { .. } | Change::VersionDeleted(_) => None,
        })
        .filter_map(version)
        .filter(|v| v.published_at >= published_after)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The index entry `v` as a [`Version`], or `None` without a valid publish time.
fn version(v: &CrateVersion) -> Option<Version> {
    Some(Version {
        name: CrateName::from(v.name.to_string()),
        version: v.version.to_string(),
        checksum: hex::encode(v.checksum),
        published_at: v.publish_time.as_deref()?.parse().ok()?,
    })
}

fn show(commit: Option<ObjectId>) -> String {
    commit.map_or_else(|| "(none)".to_owned(), |c| c.to_string())
}
