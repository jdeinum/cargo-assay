//! Reading and comparing `.crate` files.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};

use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use toml::{Table, Value};

use crate::{Error, FileDiff, Result, ValueDiff};

/// Most we'll unpack, so a tiny archive can't use up all memory.
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;

const MANIFEST: &str = "Cargo.toml";
const VCS_INFO: &str = ".cargo_vcs_info.json";
/// Never compared. The lockfile depends on the index at publish time, and the
/// VCS info is only used to find the source.
const IGNORED: [&str; 2] = ["Cargo.lock", VCS_INFO];

/// The parts of the published manifest we need.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub package: ManifestPackage,
}

#[derive(Debug, Deserialize)]
pub struct ManifestPackage {
    pub name: String,
    pub repository: Option<String>,
}

/// `.cargo_vcs_info.json`, written by cargo when publishing from a git repo.
#[derive(Debug, Deserialize)]
pub struct VcsInfo {
    pub git: GitInfo,
    #[serde(default)]
    pub path_in_vcs: String,
}

#[derive(Debug, Deserialize)]
pub struct GitInfo {
    pub sha1: String,
}

/// An unpacked `.crate` file. Paths are relative to the crate's root.
#[derive(Debug)]
pub struct Package(BTreeMap<String, Vec<u8>>);

impl Package {
    /// Unpack the `.crate` file at `path`, in memory.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(Error::io("opening crate file"))?;
        let mut archive = tar::Archive::new(GzDecoder::new(file).take(MAX_UNPACKED));

        let mut files = BTreeMap::new();
        for entry in archive.entries().map_err(Error::io("reading crate file"))? {
            let mut entry = entry.map_err(Error::io("reading crate file"))?;
            let path = String::from_utf8(entry.path_bytes().into_owned())
                .map_err(|_| Error::invalid_crate("file name is not UTF-8"))?;
            if entry.header().entry_type().is_dir() {
                continue;
            }
            if !entry.header().entry_type().is_file() {
                return Err(Error::invalid_crate(format!("{path} is not a file")));
            }
            // Everything is inside a `name-version` directory.
            let (_, path) = path
                .split_once('/')
                .ok_or_else(|| Error::invalid_crate(format!("{path} is outside the package")))?;

            let mut content = Vec::new();
            entry
                .read_to_end(&mut content)
                .map_err(Error::io("reading crate file"))?;
            if files.insert(path.to_owned(), content).is_some() {
                return Err(Error::invalid_crate(format!("{path} is in there twice")));
            }
        }
        Ok(Self(files))
    }

    pub fn manifest(&self) -> Result<Manifest> {
        let manifest = self
            .0
            .get(MANIFEST)
            .ok_or_else(|| Error::invalid_crate("no Cargo.toml"))?;
        toml::from_slice(manifest).map_err(|e| Error::invalid_crate(format!("Cargo.toml: {e}")))
    }

    /// `None` if the crate wasn't published from a git repository.
    pub fn vcs_info(&self) -> Result<Option<VcsInfo>> {
        self.0
            .get(VCS_INFO)
            .map(|info| serde_json::from_slice(info))
            .transpose()
            .map_err(|e| Error::invalid_crate(format!("{VCS_INFO}: {e}")))
    }

    /// The files that differ between this published package and `source`.
    pub fn diff(&self, source: &Self) -> Vec<FileDiff> {
        let paths: BTreeSet<&String> = self.0.keys().chain(source.0.keys()).collect();
        paths
            .into_iter()
            .filter(|path| !IGNORED.contains(&path.as_str()))
            .filter_map(|path| {
                let published = self.0.get(path);
                let source = source.0.get(path);
                if published == source {
                    return None;
                }
                let mut values = Vec::new();
                if path == MANIFEST
                    && let (Some(published), Some(source)) = (parse(published), parse(source))
                {
                    diff_tables("", &published, &source, &mut values);
                    // Only formatting, comments, or key order differ.
                    if values.is_empty() {
                        return None;
                    }
                }
                Some(FileDiff {
                    path: path.clone(),
                    published_sha256: published.map(|c| sha256(c)),
                    source_sha256: source.map(|c| sha256(c)),
                    values,
                })
            })
            .collect()
    }
}

fn parse(manifest: Option<&Vec<u8>>) -> Option<Table> {
    toml::from_slice(manifest?).ok()
}

/// Add every value that differs between the two tables to `diffs`. `prefix` is
/// the tables' own key, with a trailing dot.
fn diff_tables(prefix: &str, published: &Table, source: &Table, diffs: &mut Vec<ValueDiff>) {
    let keys: BTreeSet<&String> = published.keys().chain(source.keys()).collect();
    for key in keys {
        let name = format!("{prefix}{}", quote(key));
        match (published.get(key), source.get(key)) {
            (Some(Value::Table(published)), Some(Value::Table(source))) => {
                diff_tables(&format!("{name}."), published, source, diffs);
            }
            (published, source) if published != source => diffs.push(ValueDiff {
                key: name,
                published: published.map(Value::to_string),
                source: source.map(Value::to_string),
            }),
            _ => {}
        }
    }
}

/// Quote `key` if TOML requires it, e.g. `cfg(unix)`.
fn quote(key: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if !key.is_empty() && key.chars().all(bare) {
        key.to_owned()
    } else {
        format!("{key:?}")
    }
}

fn sha256(content: &[u8]) -> String {
    hex::encode(Sha256::digest(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(files: &[(&str, &str)]) -> Package {
        Package(
            files
                .iter()
                .map(|(path, content)| ((*path).to_owned(), content.as_bytes().to_vec()))
                .collect(),
        )
    }

    #[test]
    fn same_files_have_no_diff() {
        let files = [("Cargo.toml", "a = 1"), ("src/lib.rs", "")];
        assert_eq!(package(&files).diff(&package(&files)), []);
    }

    #[test]
    fn finds_changed_added_and_removed_files() {
        let published = package(&[("build.rs", "evil"), ("src/lib.rs", "new")]);
        let source = package(&[("LICENSE", "MIT"), ("src/lib.rs", "old")]);

        let diff = published.diff(&source);
        let summary: Vec<_> = diff
            .iter()
            .map(|d| {
                (
                    d.path.as_str(),
                    d.published_sha256.is_some(),
                    d.source_sha256.is_some(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("LICENSE", false, true),
                ("build.rs", true, false),
                ("src/lib.rs", true, true),
            ]
        );
    }

    fn manifest_diff(published: &str, source: &str) -> Vec<FileDiff> {
        let with = |manifest| package(&[("Cargo.toml", manifest)]);
        with(published).diff(&with(source))
    }

    #[test]
    fn manifest_formatting_does_not_matter() {
        assert_eq!(
            manifest_diff("# cargo 1.80\na = 1\nb = 2", "b = 2\na = 1"),
            []
        );
    }

    #[test]
    fn manifest_lists_values_that_differ() {
        let diff = manifest_diff(
            "[package]\nname = \"a\"\nedition = \"2021\"\n[target.'cfg(unix)'.dependencies]\nevil = \"1\"",
            "[package]\nname = \"a\"\nedition = \"2024\"\nautolib = false\n[target.'cfg(unix)'.dependencies]",
        );
        let value = |key: &str, published: Option<&str>, source: Option<&str>| ValueDiff {
            key: key.to_owned(),
            published: published.map(ToOwned::to_owned),
            source: source.map(ToOwned::to_owned),
        };
        assert_eq!(diff.len(), 1);
        assert_eq!(
            diff[0].values,
            [
                value("package.autolib", None, Some("false")),
                value("package.edition", Some("\"2021\""), Some("\"2024\"")),
                value(
                    "target.\"cfg(unix)\".dependencies.evil",
                    Some("\"1\""),
                    None
                ),
            ]
        );
    }

    #[test]
    fn invalid_manifest_still_differs() {
        assert_eq!(manifest_diff("not toml", "a = 1").len(), 1);
    }

    #[test]
    fn lock_file_and_vcs_info_are_ignored() {
        let published = package(&[("Cargo.lock", ""), (".cargo_vcs_info.json", "{}")]);
        assert_eq!(published.diff(&package(&[])), []);
    }
}
