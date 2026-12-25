//! Validates one crate and prints the report as JSON on stdout.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use verifier::{Input, ValidatorKind};

/// Check a published crate against its source.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// The published .crate file
    #[arg(long)]
    crate_file: PathBuf,
    /// How to validate the crate
    #[arg(long, value_enum, default_value_t = ValidatorKind::Repackage)]
    validator: ValidatorKind,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let input = Input {
        crate_file: args.crate_file,
    };

    let report = args.validator.validator().validate(&input)?;
    serde_json::to_writer_pretty(std::io::stdout().lock(), &report).context("writing report")?;
    println!();
    Ok(())
}
