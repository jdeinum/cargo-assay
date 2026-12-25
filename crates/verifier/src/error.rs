//! Why a crate couldn't be validated.

use std::{io, sync::Arc};

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The `.crate` file isn't a valid package.
    InvalidCrate,
    /// Fetching or checking out the source failed.
    Fetch,
    /// A local file or process operation failed.
    Io,
}

#[derive(thiserror::Error, Debug)]
enum ErrorRepr {
    #[error("invalid crate: {0}")]
    InvalidCrate(String),
    #[error("fetching source")]
    Fetch(#[source] gix::Error),
    #[error("{action}")]
    Io {
        action: &'static str,
        source: io::Error,
    },
}

/// Validation couldn't be carried out. Says nothing about the crate's source.
#[derive(thiserror::Error, Clone, Debug)]
#[error(transparent)]
pub struct Error(Arc<ErrorRepr>);

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match &*self.0 {
            ErrorRepr::InvalidCrate(_) => ErrorKind::InvalidCrate,
            ErrorRepr::Fetch(_) => ErrorKind::Fetch,
            ErrorRepr::Io { .. } => ErrorKind::Io,
        }
    }

    /// Whether trying again might work.
    #[must_use]
    pub fn is_retriable(&self) -> bool {
        match &*self.0 {
            ErrorRepr::InvalidCrate(_) => false,
            ErrorRepr::Fetch(e) => e.can_retry(),
            ErrorRepr::Io { .. } => true,
        }
    }

    pub(crate) fn invalid_crate(reason: impl Into<String>) -> Self {
        ErrorRepr::InvalidCrate(reason.into()).into()
    }

    pub(crate) fn fetch(source: gix::Error) -> Self {
        ErrorRepr::Fetch(source).into()
    }

    /// For `map_err`: an IO error while doing `action`.
    pub(crate) fn io(action: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| ErrorRepr::Io { action, source }.into()
    }
}

impl From<ErrorRepr> for Error {
    fn from(repr: ErrorRepr) -> Self {
        Self(Arc::new(repr))
    }
}
