//! Domain types.

use std::fmt;

use jiff::Timestamp;

/// A crate's name, as it appears in the crates.io index.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CrateName(String);

impl CrateName {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for CrateName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl fmt::Display for CrateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One published version of a crate.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub name: CrateName,
    pub version: String,
    /// Hex SHA-256 of the `.crate` file.
    pub checksum: String,
    pub published_at: Timestamp,
}
