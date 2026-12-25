//! The validator interface and the available implementations.

mod noop;
mod repackage;

use std::path::PathBuf;

use clap::ValueEnum;

use crate::{Report, Result};

/// What a validator gets to work with.
#[derive(Debug, Clone)]
pub struct Input {
    /// The published `.crate` file.
    pub crate_file: PathBuf,
}

/// One way of checking a published crate against its source.
pub trait Validator {
    /// Validate `input`.
    ///
    /// # Errors
    ///
    /// Only if validation couldn't be carried out. A crate that fails the
    /// check is a [`Report`], not an error.
    fn validate(&self, input: &Input) -> Result<Report>;
}

/// The available validators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ValidatorKind {
    /// Run `cargo package` on the source and compare the files
    Repackage,
    /// Check nothing and always report a match. For development only
    Noop,
}

impl ValidatorKind {
    /// The name used on the command line and in the database.
    #[must_use]
    pub fn name(self) -> String {
        self.to_possible_value()
            .map_or_else(String::new, |v| v.get_name().to_owned())
    }

    #[must_use]
    pub fn validator(self) -> Box<dyn Validator> {
        match self {
            Self::Repackage => Box::new(repackage::Repackage),
            Self::Noop => Box::new(noop::Noop),
        }
    }
}
