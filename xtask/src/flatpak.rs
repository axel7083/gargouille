//! `cargo xtask flatpak`: the Flatpak, built, linted, installed and run (docs/packaging.md).
//!
//! The binary is compiled inside `org.freedesktop.Sdk` (its glibc and libraries, so it runs on
//! the runtime) by the rustup toolchain of `rust-toolchain.toml`: one Rust version for
//! everything. The manifest only installs it.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, ensure};
use cargo_metadata::MetadataCommand;

pub(crate) const APP_ID: &str = "dev.gargouille.Gargouille";
const MANIFEST: &str = "flatpak/dev.gargouille.Gargouille.yml";
pub(crate) const FLATHUB: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";
/// flatpak-builder-lint, as Flathub runs it (building uses the system's flatpak-builder: inside
/// this sandbox it would not see the user installation holding the SDK).
const BUILDER: &str = "org.flatpak.Builder";
/// Checks of flatpak-builder-lint we do not pass, each with its reason.
const LINT_EXCEPTIONS: &str = "flatpak/lint-exceptions.json";

/// Builds the Flatpak, lints it, installs it for the user and checks the installed app.
pub fn flatpak() -> Result<()> {
    ensure!(cfg!(target_os = "linux"), "the Flatpak is built on Linux");
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let root = metadata.workspace_root.as_std_path();
    let target = metadata.target_directory.as_std_path();
    ensure!(
        target == root.join("target"),
        "the manifest expects the binary under <workspace>/target"
    );
    let runtime_version = runtime_version(&fs::read_to_string(root.join(MANIFEST))?)?;
    let sdk = format!("org.freedesktop.Sdk//{runtime_version}");
    let platform = format!("org.freedesktop.Platform//{runtime_version}");
    let work = target.join("flatpak");

    flatpak_cmd(["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB])?;
    flatpak_cmd([
        "install",
        "--user",
        "--noninteractive",
        "-y",
        "flathub",
        &sdk,
        &platform,
        BUILDER,
    ])?;
    // Installed ones may come from CI's cache: bring them to their latest build.
    flatpak_cmd(["update", "--user", "--noninteractive", "-y", &sdk, &platform, BUILDER])?;

    build_binary(root, &work, &sdk)?;

    let repo = work.join("repo");
    ensure!(
        Command::new("flatpak-builder")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success()),
        "flatpak-builder is not installed (apt/dnf install flatpak-builder)"
    );
    run(Command::new("flatpak-builder")
        .args(["--user", "--force-clean", "--disable-rofiles-fuse"])
        .arg(format!("--repo={}", repo.display()))
        .arg(format!("--state-dir={}", work.join("state").display()))
        .arg(work.join("build"))
        .arg(root.join(MANIFEST)))?;

    let lint = |kind: &str, path: &Path| {
        let mut command = Command::new("flatpak");
        command
            .args([
                "run",
                "--command=flatpak-builder-lint",
                BUILDER,
                "--exceptions",
                "--user-exceptions",
            ])
            .arg(root.join(LINT_EXCEPTIONS))
            .arg(kind)
            .arg(path);
        run(&mut command)
    };
    lint("manifest", &root.join(MANIFEST))?;
    lint("repo", &repo)?;

    let bundle = work.join("gargouille.flatpak");
    run(Command::new("flatpak")
        .args(["build-bundle"])
        .arg(&repo)
        .arg(&bundle)
        .arg(APP_ID))?;
    run(Command::new("flatpak")
        .args(["install", "--user", "--noninteractive", "-y", "--bundle", "--reinstall"])
        .arg(&bundle))?;

    let version = app_output(&["--version"])?;
    let expected = format!("gargouille {}", workspace_version(&metadata)?);
    ensure!(
        version.trim() == expected,
        "the Flatpak printed {version:?}, expected {expected:?}"
    );
    let info = app_output(&["update", "--info"])?;
    for line in ["install Flatpak", "updater off"] {
        ensure!(
            info.lines().any(|l| l == line),
            "`update --info` printed {info:?}, expected {line:?}"
        );
    }
    // Not left installed: CI caches the user installation, which must hold only the SDK.
    flatpak_cmd(["uninstall", "--user", "--noninteractive", "-y", APP_ID])?;
    println!("ok {expected}, install Flatpak, updater off");
    println!("bundle {}", bundle.display());
    Ok(())
}

/// `cargo build` inside the SDK, with the toolchain that built this xtask (rustup's, from
/// rust-toolchain.toml). The SDK provides the linker, glibc and the system libraries.
fn build_binary(root: &Path, work: &Path, sdk: &str) -> Result<()> {
    let cargo = Path::new(env!("CARGO"));
    let toolchain = cargo
        .parent()
        .and_then(Path::parent)
        .context("cargo is not in a toolchain directory")?;
    ensure!(
        toolchain.components().any(|part| part.as_os_str() == "toolchains"),
        "the Flatpak build needs a rustup toolchain (got {}): the SDK cannot see /usr",
        cargo.display()
    );
    let bin = toolchain.join("bin");
    let build_target = work.join("target");
    run(Command::new("flatpak")
        .args(["run", "--share=network"])
        .arg(format!("--filesystem={}", root.display()))
        .arg(format!("--filesystem={}:ro", toolchain.display()))
        .arg(format!("--env=PATH={}:/usr/bin", bin.display()))
        .arg(format!("--env=RUSTC={}", bin.join("rustc").display()))
        .arg(format!("--env=CARGO_HOME={}", work.join("cargo-home").display()))
        .arg(format!("--env=CARGO_TARGET_DIR={}", build_target.display()))
        .arg(format!("--command={}", cargo.display()))
        .arg(sdk)
        .args([
            "build",
            "--release",
            "--locked",
            "--package",
            "gargouille",
            "--no-default-features",
        ])
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml")))?;
    fs::copy(build_target.join("release/gargouille"), work.join("gargouille"))?;
    Ok(())
}

fn app_output(args: &[&str]) -> Result<String> {
    let output = Command::new("flatpak").args(["run", APP_ID]).args(args).output()?;
    ensure!(
        output.status.success(),
        "`flatpak run {APP_ID} {}` failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `runtime-version` of the manifest.
fn runtime_version(manifest: &str) -> Result<String> {
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("runtime-version:"))
        .map(|value| value.trim().trim_matches('"').to_owned())
        .context("no runtime-version in the manifest")
}

pub(crate) fn workspace_version(metadata: &cargo_metadata::Metadata) -> Result<String> {
    metadata
        .workspace_packages()
        .into_iter()
        .find(|package| package.name.as_str() == "gargouille")
        .map(|package| package.version.to_string())
        .context("no gargouille package")
}

fn flatpak_cmd<const N: usize>(args: [&str; N]) -> Result<()> {
    run(Command::new("flatpak").args(args))
}

pub(crate) fn run(command: &mut Command) -> Result<()> {
    let status = command.status().with_context(|| format!("running {command:?}"))?;
    ensure!(status.success(), "{command:?} failed: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_version_is_read_from_the_manifest() {
        let manifest = "id: x\nruntime: org.freedesktop.Platform\nruntime-version: \"26.08\"\nsdk: y\n";
        assert_eq!(runtime_version(manifest).unwrap(), "26.08");
        assert!(runtime_version("id: x\n").is_err());
    }

    #[test]
    fn the_committed_manifest_is_for_this_app() {
        let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(MANIFEST)).unwrap();
        assert!(manifest.contains(&format!("id: {APP_ID}")));
        assert!(
            !manifest.contains("--filesystem"),
            "the Flatpak asks for no filesystem access"
        );
        assert!(!manifest.contains("--share=network"), "the Flatpak has no network yet");
    }
}
