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

/// The CI artifacts holding the images of failed `visual` shards: `visual-images-<k>`.
pub const ARTIFACT: &str = "visual-images";

/// Runs the visual test with lavapipe from the pinned Mesa build as the only Vulkan driver.
/// `--shard k/n` first draws only the k-th of n shards (CI); the other `args` go to
/// `cargo test` (CI passes `--profile ci`).
pub fn visual(args: &[&str]) -> Result<()> {
    ensure!(cfg!(target_os = "linux"), "golden images are rendered on Linux only");
    let (shard, cargo_args) = split_shard(args)?;
    let target = target_dir()?;
    let icd = install_mesa(&target)?;
    let lib = target.join(MESA_DIR).join("lib/x86_64-linux-gnu");
    let mut command = Command::new(env!("CARGO"));
    if let Some(shard) = shard {
        command.env("VISUAL_SHARD", shard);
    }
    let status = command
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

/// `--shard k/n` (or `--shard=k/n`), anywhere in `args`, and the other arguments.
fn split_shard<'a>(args: &[&'a str]) -> Result<(Option<&'a str>, Vec<&'a str>)> {
    let mut shard = None;
    let mut rest = Vec::new();
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        let value = if arg == "--shard" {
            args.next().context("--shard needs a value: k/n")?
        } else if let Some(value) = arg.strip_prefix("--shard=") {
            value
        } else {
            rest.push(arg);
            continue;
        };
        ensure!(shard.is_none(), "--shard given twice");
        ensure!(
            parse_shard(value).is_some(),
            "--shard {value}: expected k/n, with 1 <= k <= n"
        );
        shard = Some(value);
    }
    Ok((shard, rest))
}

/// `k/n` with 1 <= k <= n, as the visual test reads `VISUAL_SHARD`.
fn parse_shard(value: &str) -> Option<(usize, usize)> {
    let (shard, shards) = value.split_once('/')?;
    let (shard, shards) = (shard.parse().ok()?, shards.parse().ok()?);
    (1 <= shard && shard <= shards).then_some((shard, shards))
}

/// Copies rendered images over the goldens: from the artifacts of CI run `run` (every shard's),
/// or from the last local `cargo xtask visual`.
pub fn bless(run: Option<&str>) -> Result<()> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let target = metadata.target_directory.into_std_path_buf();
    let goldens = metadata
        .workspace_root
        .join("crates/ui/tests/goldens")
        .into_std_path_buf();
    let (source, images) = if let Some(run) = run {
        let dir = target.join("visual-run").join(run);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        // With a pattern, gh puts each artifact in a folder of its name.
        let status = Command::new("gh")
            .args(["run", "download", run, "--pattern", &format!("{ARTIFACT}*"), "--dir"])
            .arg(&dir)
            .status()
            .context("running gh (GitHub CLI)")?;
        ensure!(
            status.success(),
            "could not download the {ARTIFACT}-* artifacts of run {run}"
        );
        let images = artifact_images(&dir)?;
        (dir, images)
    } else {
        let actual = target.join("tmp/visual/actual");
        let images = images_in(&actual)?;
        (actual, images)
    };
    if images.is_empty() {
        bail!("no image in {}", source.display());
    }
    for path in images {
        let name = path.file_name().context("an image without a name")?;
        fs::copy(&path, goldens.join(name))?;
        println!("blessed {}", name.to_string_lossy());
    }
    Ok(())
}

/// The rendered images of every artifact downloaded into `dir` (`<artifact>/actual/*.png`).
fn artifact_images(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut images = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let actual = entry?.path().join("actual");
        if actual.is_dir() {
            images.extend(images_in(&actual)?);
        }
    }
    images.sort();
    Ok(images)
}

/// The PNG files in `dir`.
fn images_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut images = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "png") {
            images.push(path);
        }
    }
    images.sort();
    Ok(images)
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
    fn a_shard_is_k_of_n() {
        assert_eq!(parse_shard("1/4"), Some((1, 4)));
        assert_eq!(parse_shard("4/4"), Some((4, 4)));
        assert_eq!(parse_shard("1/1"), Some((1, 1)));
        for bad in ["0/4", "5/4", "1/0", "1", "a/4", "1/4/2", "", "-1/4"] {
            assert_eq!(parse_shard(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_shard_is_taken_out_of_the_arguments() {
        let (shard, rest) = split_shard(&["--profile", "ci", "--shard", "2/4", "--", "x"]).unwrap();
        assert_eq!((shard, rest), (Some("2/4"), vec!["--profile", "ci", "--", "x"]));
        let (shard, rest) = split_shard(&["--shard=3/4"]).unwrap();
        assert_eq!((shard, rest), (Some("3/4"), vec![]));
        assert_eq!(
            split_shard(&["--profile", "ci"]).unwrap(),
            (None, vec!["--profile", "ci"])
        );
        assert!(split_shard(&["--shard"]).is_err());
        assert!(split_shard(&["--shard", "5/4"]).is_err());
        assert!(split_shard(&["--shard=1/4", "--shard", "2/4"]).is_err());
    }

    #[test]
    fn bless_takes_the_images_of_every_shard() {
        let dir = std::env::temp_dir().join(format!("xtask-bless-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (artifact, image) in [("visual-images-1", "a-light.png"), ("visual-images-3", "b-dark.png")] {
            let actual = dir.join(artifact).join("actual");
            fs::create_dir_all(&actual).unwrap();
            fs::write(actual.join(image), b"png").unwrap();
            fs::write(actual.join("notes.txt"), b"not an image").unwrap();
            fs::create_dir_all(dir.join(artifact).join("diff")).unwrap();
            fs::write(dir.join(artifact).join("diff").join(image), b"diff").unwrap();
        }
        let names: Vec<_> = artifact_images(&dir)
            .unwrap()
            .iter()
            .map(|path| path.strip_prefix(&dir).unwrap().to_path_buf())
            .collect();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            names,
            [
                PathBuf::from("visual-images-1/actual/a-light.png"),
                PathBuf::from("visual-images-3/actual/b-dark.png"),
            ]
        );
    }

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
