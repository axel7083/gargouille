//! Repository tasks, run as `cargo xtask <command>`.
//!
//! Commands:
//! - `check-docs`: the crate table of `docs/architecture.md` lists exactly the workspace's packages.
//! - `check-deps`: no gpui crate is in the dependency graph twice (gpui-kit pins them together).
//! - `visual [cargo test arguments]`: the golden-image test of the component stories, with the
//!   pinned Mesa (Linux).
//! - `flatpak`: the Flatpak, built, linted, installed for the user and run (Linux).
//! - `package [--profile P] [--features F]`: the app's package for this OS (macOS, Windows).
//! - `smoke [cargo build arguments | --packaged [--profile P] [--features F]]`: the app prints its
//!   version and installation, starts and opens its window.
//! - `update-e2e`: an installed 0.0.1 updates itself to 0.0.2, and refuses bad packages (macOS,
//!   Windows).
//! - `bless [--from-run <id>]`: rendered images become the goldens, from a CI run or the last
//!   local `visual`.

mod flatpak;
mod package;
mod smoke;
mod update_e2e;
mod visual;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::process::ExitCode;

use anyhow::{Context as _, Result, bail};
use cargo_metadata::MetadataCommand;

const ARCHITECTURE: &str = "docs/architecture.md";
const TABLE_START: &str = "<!-- crates:start -->";
const TABLE_END: &str = "<!-- crates:end -->";

const USAGE: &str = "usage: cargo xtask <command>

commands:
  check-docs
  check-deps
  visual [cargo test arguments]
  flatpak
  package [--profile P] [--features F]
  smoke [cargo build arguments | --packaged [--profile P] [--features F]]
  update-e2e
  bless [--from-run <CI run id>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["check-docs"] => check_docs(),
        ["check-deps"] => check_deps(),
        ["visual", cargo_args @ ..] => visual::visual(cargo_args),
        ["flatpak"] => flatpak::flatpak(),
        ["package", args @ ..] => package::Build::parse(args)
            .and_then(|build| package::package(&build))
            .map(drop),
        ["smoke", args @ ..] => smoke::smoke(args),
        ["update-e2e"] => update_e2e::update_e2e(),
        ["bless"] => visual::bless(None),
        ["bless", "--from-run", run] => visual::bless(Some(run)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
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

/// Fails when a gpui crate is in the dependency graph in more than one version.
fn check_deps() -> Result<()> {
    let metadata = MetadataCommand::new().exec().context("cargo metadata")?;
    let duplicates = duplicated_gpui_crates(
        metadata
            .packages
            .iter()
            .map(|package| (package.name.as_str(), package.version.to_string())),
    );
    if duplicates.is_empty() {
        return Ok(());
    }
    bail!("gpui crates in several versions (they must all come from gpui-kit's pins): {duplicates:?}");
}

/// The gpui crates (`gpui*`) present in more than one version, with their versions.
fn duplicated_gpui_crates<'a>(
    packages: impl IntoIterator<Item = (&'a str, String)>,
) -> BTreeMap<&'a str, BTreeSet<String>> {
    let mut versions: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (name, version) in packages {
        if name.starts_with("gpui") {
            versions.entry(name).or_default().insert(version);
        }
    }
    versions.retain(|_, versions| versions.len() > 1);
    versions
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
    fn a_gpui_crate_in_two_versions_is_reported() {
        let duplicates = duplicated_gpui_crates([
            ("gpui-pre", "0.3.15".to_owned()),
            ("gpui-pre", "0.3.12".to_owned()),
            ("gpui-kit", "0.12.0".to_owned()),
            ("serde", "1.0.0".to_owned()),
            ("serde", "0.9.0".to_owned()),
        ]);
        assert_eq!(duplicates.keys().copied().collect::<Vec<_>>(), ["gpui-pre"]);
    }

    #[test]
    fn a_missing_marker_is_an_error() {
        assert!(documented_crates("| `xtask` | tasks |").is_err());
    }
}
