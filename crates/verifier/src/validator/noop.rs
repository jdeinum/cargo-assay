use super::{Input, Validator};
use crate::{Outcome, Report, Result};

/// Checks nothing. Lets the code around validators be tested without one.
pub struct Noop;

impl Validator for Noop {
    fn validate(&self, _input: &Input) -> Result<Report> {
        Ok(Report::new(Outcome::Match, None))
    }
}
