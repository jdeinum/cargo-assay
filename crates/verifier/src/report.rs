//! What a validator found.

use serde::{Deserialize, Serialize};

/// The result of validating one crate version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub outcome: Outcome,
    /// Where the crate says it was published from, if it does.
    pub source: Option<Source>,
    /// Files that differ. Empty unless the outcome is [`Outcome::Mismatch`].
    pub files: Vec<FileDiff>,
}

impl Report {
    /// A report without any file comparison.
    #[must_use]
    pub const fn new(outcome: Outcome, source: Option<Source>) -> Self {
        Self {
            outcome,
            source,
            files: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The published files are the ones in the source.
    Match,
    /// At least one file differs.
    Mismatch,
    /// The crate doesn't link to a repository over HTTP(S).
    NoRepository,
    /// The repository doesn't exist, or isn't public.
    RepositoryUnavailable,
    /// The crate doesn't say which commit it was published from.
    NoVcsInfo,
    /// The commit isn't in the repository.
    CommitMissing,
    /// `cargo package` failed on the source.
    PackageFailed,
}

/// The commit a crate claims to be published from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub repository: String,
    /// Hex commit id.
    pub commit: String,
    /// The crate's directory in the repository. Empty for the root.
    pub path_in_vcs: String,
}

/// A file that isn't the same in the published crate and the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    /// Hex SHA-256, or `None` if the file is only in the source.
    pub published_sha256: Option<String>,
    /// Hex SHA-256, or `None` if the file is only in the published crate.
    pub source_sha256: Option<String>,
    /// For `Cargo.toml`, the values that differ. It's compared by value, so
    /// formatting doesn't count.
    pub values: Vec<ValueDiff>,
}

/// A TOML value that isn't the same in the published crate and the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueDiff {
    /// Dotted key, e.g. `package.edition`.
    pub key: String,
    /// As TOML, or `None` if it's only in the source.
    pub published: Option<String>,
    /// As TOML, or `None` if it's only in the published crate.
    pub source: Option<String>,
}
