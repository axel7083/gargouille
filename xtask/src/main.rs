//! Repository tasks, run as `cargo xtask <command>`.
//!
//! Commands:
//! - `check-docs`: the crate table of `docs/architecture.md` lists exactly the workspace's packages.

use std::collections::BTreeSet;
use std::fs;
use std::process::ExitCode;

use anyhow::{Context as _, Result, bail};
use cargo_metadata::MetadataCommand;

const ARCHITECTURE: &str = "docs/architecture.md";
const TABLE_START: &str = "<!-- crates:start -->";
const TABLE_END: &str = "<!-- crates:end -->";

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    let Some(task) = command.as_deref().and_then(task) else {
        eprintln!("usage: cargo xtask <command>\n\ncommands:\n  check-docs");
        return ExitCode::FAILURE;
    };
    match task() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// The function behind a command name.
fn task(name: &str) -> Option<fn() -> Result<()>> {
    match name {
        "check-docs" => Some(check_docs),
        _ => None,
    }
}

/// Fails when `docs/architecture.md` and the workspace disagree on the list of crates.
fn check_docs() -> Result<()> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let workspace: BTreeSet<String> = metadata
        .workspace_packages()
        .iter()
        .map(|package| package.name.to_string())
        .collect();

    let path = metadata.workspace_root.join(ARCHITECTURE);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
    let documented = documented_crates(&text)?;

    let missing: Vec<_> = workspace.difference(&documented).collect();
    let stale: Vec<_> = documented.difference(&workspace).collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    bail!("{ARCHITECTURE} is out of date: not documented {missing:?}, documented but gone {stale:?}");
}

/// The crate names in the first column of the table between the markers, written as `name`.
fn documented_crates(text: &str) -> Result<BTreeSet<String>> {
    let (_, rest) = text
        .split_once(TABLE_START)
        .with_context(|| format!("{ARCHITECTURE} has no {TABLE_START} marker"))?;
    let (table, _) = rest
        .split_once(TABLE_END)
        .with_context(|| format!("{ARCHITECTURE} has no {TABLE_END} marker"))?;
    Ok(table
        .lines()
        .filter_map(|line| line.trim().strip_prefix("| `"))
        .filter_map(|cell| cell.split_once('`').map(|(name, _)| name.to_owned()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_column_between_the_markers() {
        let text = "| `outside` | no |\n<!-- crates:start -->\n| Crate | Role |\n|---|---|\n| `xtask` | tasks |\n\
                    | `gargouille-ui` | components |\n<!-- crates:end -->\n";
        let crates = documented_crates(text).unwrap();
        assert_eq!(crates, BTreeSet::from(["xtask".to_owned(), "gargouille-ui".to_owned()]));
    }

    #[test]
    fn a_missing_marker_is_an_error() {
        assert!(documented_crates("| `xtask` | tasks |").is_err());
    }
}
