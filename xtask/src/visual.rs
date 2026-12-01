//! `cargo xtask visual` and `cargo xtask bless`: golden images of the component stories
//! (docs/testing.md).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};
use cargo_metadata::MetadataCommand;
use sha2::{Digest as _, Sha256};

/// The Mesa build the goldens are rendered with: wgpu's CI build, pinned by digest.
const MESA_URL: &str = "https://github.com/gfx-rs/ci-build/releases/download/build31/mesa-26.2.6-linux-x86_64.tar.xz";
const MESA_SHA256: &str = "334ebc6c9ca5c5659f36536e987fe64d741cef750b64a17080a27b4646257460";
const MESA_DIR: &str = "mesa-26.2.6-build31";

/// The CI artifact holding the images of a failed `visual` job.
pub const ARTIFACT: &str = "visual-images";

/// Runs the visual test with lavapipe from the pinned Mesa build as the only Vulkan driver.
/// `cargo_args` go to `cargo test` (CI passes `--profile ci`).
pub fn visual(cargo_args: &[&str]) -> Result<()> {
    ensure!(cfg!(target_os = "linux"), "golden images are rendered on Linux only");
    let target = target_dir()?;
    let icd = install_mesa(&target)?;
    let lib = target.join(MESA_DIR).join("lib/x86_64-linux-gnu");
    let status = Command::new(env!("CARGO"))
        .args(["test", "--package", "gargouille-ui", "--features", "test-support"])
        .args(["--test", "visual", "--locked"])
        .args(cargo_args)
        .env("VK_DRIVER_FILES", &icd)
        .env("LD_LIBRARY_PATH", &lib)
        // llvmpipe picks its vector width from the CPU; fix it so every machine draws alike.
        .env("LP_NATIVE_VECTOR_WIDTH", "256")
        .status()
        .context("running cargo test")?;
    ensure!(status.success(), "the visual test failed");
    Ok(())
}

/// Copies rendered images over the goldens: from the artifact of CI run `run`, or from the
/// last local `cargo xtask visual`.
pub fn bless(run: Option<&str>) -> Result<()> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let target = metadata.target_directory.into_std_path_buf();
    let goldens = metadata
        .workspace_root
        .join("crates/ui/tests/goldens")
        .into_std_path_buf();
    let actual = match run {
        Some(run) => {
            let dir = target.join("visual-run").join(run);
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
            let status = Command::new("gh")
                .args(["run", "download", run, "--name", ARTIFACT, "--dir"])
                .arg(&dir)
                .status()
                .context("running gh (GitHub CLI)")?;
            ensure!(
                status.success(),
                "could not download the {ARTIFACT} artifact of run {run}"
            );
            dir.join("actual")
        }
        None => target.join("tmp/visual/actual"),
    };
    let mut blessed = 0;
    for entry in fs::read_dir(&actual).with_context(|| format!("reading {}", actual.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "png") {
            let name = path.file_name().context("an image without a name")?;
            fs::copy(&path, goldens.join(name))?;
            println!("blessed {}", name.to_string_lossy());
            blessed += 1;
        }
    }
    if blessed == 0 {
        bail!("no image in {}", actual.display());
    }
    Ok(())
}

fn target_dir() -> Result<PathBuf> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    Ok(metadata.target_directory.into_std_path_buf())
}

/// Downloads and unpacks the pinned Mesa build once; returns its Vulkan ICD file.
fn install_mesa(target: &Path) -> Result<PathBuf> {
    let dir = target.join(MESA_DIR);
    let lvp = dir.join("lib/x86_64-linux-gnu/libvulkan_lvp.so");
    if !lvp.exists() {
        let archive = target.join(format!("{MESA_DIR}.tar.xz"));
        let status = Command::new("curl")
            .args([
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--retry",
                "5",
                "--output",
            ])
            .arg(&archive)
            .arg(MESA_URL)
            .status()
            .context("running curl")?;
        ensure!(status.success(), "could not download {MESA_URL}");
        let digest = hex(&Sha256::digest(fs::read(&archive)?));
        ensure!(
            digest == MESA_SHA256,
            "{MESA_URL} has digest {digest}, expected {MESA_SHA256}"
        );
        fs::create_dir_all(&dir)?;
        let status = Command::new("tar")
            .arg("xf")
            .arg(&archive)
            .arg("-C")
            .arg(&dir)
            .status()
            .context("running tar")?;
        ensure!(
            status.success() && lvp.exists(),
            "could not unpack {}",
            archive.display()
        );
        fs::remove_file(&archive)?;
    }
    // The ICD shipped in the archive points at its build machine; write one pointing here.
    let icd = dir.join("lvp_icd.json");
    fs::write(
        &icd,
        format!(
            r#"{{"file_format_version": "1.0.1", "ICD": {{"library_path": "{}", "api_version": "1.4.0"}}}}"#,
            lvp.display()
        ),
    )?;
    Ok(icd)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase_and_padded() {
        assert_eq!(hex(&[0x00, 0x0f, 0xab]), "000fab");
    }

    #[test]
    fn the_pinned_digest_is_a_sha256() {
        assert_eq!(MESA_SHA256.len(), 64);
        assert!(
            MESA_SHA256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }
}
