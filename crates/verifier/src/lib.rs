//! Checks a published crate against the source it claims to come from.
//!
//! A [`Validator`] does the checking. [`ValidatorKind`] names the available
//! ones, so callers can pick one at runtime.

pub mod error;
mod package;
mod report;
mod source;
mod validator;

pub use error::{Error, ErrorKind, Result};
pub use report::{FileDiff, Outcome, Report, Source, ValueDiff};
pub use validator::{Input, Validator, ValidatorKind};
