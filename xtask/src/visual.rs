//! `cargo xtask visual` and `cargo xtask bless`: golden images of the component stories
//! (docs/testing/visual.md).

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
    // Images of an earlier run would be blessed with this one's.
    let out = target.join("tmp/visual");
    if out.exists() {
        fs::remove_dir_all(&out).with_context(|| format!("removing {}", out.display()))?;
    }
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
        refuse_errors(&target.join("tmp/visual"))?;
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

/// Fails when the last run in `out` had stories that did not draw or orphan goldens
/// (`errors.txt`, written by the visual test): blessing would hide them.
fn refuse_errors(out: &Path) -> Result<()> {
    match fs::read_to_string(out.join("errors.txt")) {
        Ok(errors) => bail!("the last visual run failed in a way blessing cannot fix:\n{errors}"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("reading the last visual run's errors.txt"),
    }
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

/// The image `ci/visual.Containerfile` describes, built once per content and toolchain.
const CONTAINERFILE: &str = "ci/visual.Containerfile";
/// The cargo home, kept between runs and shared by every checkout (cargo locks it).
const CARGO_VOLUME: &str = "gargouille-visual-cargo:/cargo";

/// The prefix of the containers' target volumes.
const TARGET_VOLUME: &str = "gargouille-visual-target";
/// The label holding the checkout a target volume belongs to.
const CHECKOUT_LABEL: &str = "gargouille.checkout";

/// The container's target directory, kept between runs: never the host's `target/`, and one per
/// checkout, so two worktrees neither rebuild after each other nor overwrite each other's images.
/// Named after the checkout's folder (and a hash of its path), and labelled with the path, so
/// `cargo xtask visual --prune` can tell which ones a deleted checkout left behind.
fn target_volume(root: &Path) -> String {
    let mut digest = Sha256::new();
    digest.update(root.as_os_str().as_encoded_bytes());
    let folder: String = root
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned())
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("{TARGET_VOLUME}-{folder}-{}", &hex(&digest.finalize())[..8])
}

/// Creates the checkout's target volume, labelled with its path, unless it exists.
fn ensure_target_volume(root: &Path) -> Result<String> {
    let volume = target_volume(root);
    let exists = Command::new("podman")
        .args(["volume", "exists", &volume])
        .status()
        .context("running podman")?;
    if !exists.success() {
        let status = Command::new("podman")
            .args(["volume", "create", "--label"])
            .arg(format!("{CHECKOUT_LABEL}={}", root.display()))
            .arg(&volume)
            .status()
            .context("running podman volume create")?;
        ensure!(status.success(), "could not create the volume {volume}");
    }
    Ok(volume)
}

/// `cargo xtask visual --prune`: removes the target volumes whose checkout is gone, and those
/// that say no checkout (the shared one of before, or an unlabelled one). One in use stays.
pub fn prune_target_volumes() -> Result<()> {
    let output = Command::new("podman")
        .args(["volume", "ls", "--format", "{{.Name}}"])
        .output()
        .context("running podman volume ls")?;
    ensure!(output.status.success(), "podman volume ls failed");
    for volume in String::from_utf8_lossy(&output.stdout).lines() {
        if !volume.starts_with(TARGET_VOLUME) {
            continue;
        }
        let label = Command::new("podman")
            .args(["volume", "inspect", "--format"])
            .arg(format!("{{{{index .Labels \"{CHECKOUT_LABEL}\"}}}}"))
            .arg(volume)
            .output()
            .context("running podman volume inspect")?;
        let checkout = String::from_utf8_lossy(&label.stdout).trim().to_owned();
        if stale(&checkout) {
            let removed = Command::new("podman")
                .args(["volume", "rm", volume])
                .status()
                .context("running podman volume rm")?;
            if removed.success() {
                println!(
                    "removed {volume} ({})",
                    if checkout.is_empty() { "no checkout" } else { &checkout }
                );
            } else {
                println!("kept {volume}: podman could not remove it (in use?)");
            }
        } else {
            println!("kept {volume} ({checkout})");
        }
    }
    Ok(())
}

/// A volume labelled with no checkout, or with one that no longer exists.
fn stale(checkout: &str) -> bool {
    checkout.is_empty() || !Path::new(checkout).join("Cargo.toml").exists()
}

/// `cargo xtask visual [args]` in the container (`ci/visual.Containerfile`): CI's Ubuntu, its
/// libraries and the pinned Mesa, so the images are the ones CI draws.
pub fn visual_in_container(args: &[&str]) -> Result<()> {
    let mut command = vec!["cargo", "xtask", "visual"];
    command.extend(args);
    in_container(&command)
}

/// Draws the stories in the container (every one, or those whose name holds one of `filters`),
/// then makes the images that differ the goldens.
pub fn bless_in_container(filters: &[&str]) -> Result<()> {
    check_filters(filters)?;
    in_container(&bless_command(filters))
}

/// Story filters are parts of story names: a flag or a number would be dropped by the visual
/// test, which would then draw (and bless) every story.
fn check_filters(filters: &[&str]) -> Result<()> {
    for filter in filters {
        ensure!(
            !filter.starts_with('-') && !filter.chars().all(|character| character.is_ascii_digit()),
            "`{filter}` is not a story filter: `cargo xtask bless --container [part of a story name]…`"
        );
    }
    Ok(())
}

/// `visual` fails when an image differs (or the test does): what differs is blessed, and `bless`
/// fails when nothing was drawn. The filters reach the visual test as arguments of `sh -c`, never
/// pasted into its script.
fn bless_command<'a>(filters: &[&'a str]) -> Vec<&'a str> {
    let mut command = vec![
        "sh",
        "-c",
        "if cargo xtask visual -- \"$@\"; then echo 'Every image matches its golden: nothing to bless.'; else cargo xtask bless; fi",
        "sh",
    ];
    command.extend(filters);
    command
}

/// Runs `command` in the repository (`/src`) inside the visual container, with podman.
fn in_container(command: &[&str]) -> Result<()> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let root = metadata.workspace_root.into_std_path_buf();
    let containerfile = fs::read(root.join(CONTAINERFILE)).with_context(|| format!("reading {CONTAINERFILE}"))?;
    let toolchain = toolchain_channel(&fs::read_to_string(root.join("rust-toolchain.toml"))?)
        .context("no channel in rust-toolchain.toml")?;
    let tag = image_tag(&containerfile, &toolchain);
    let exists = Command::new("podman")
        .args(["image", "exists", &tag])
        .status()
        .context("running podman")?;
    if !exists.success() {
        let status = Command::new("podman")
            .args(["build", "--build-arg"])
            .arg(format!("RUST_TOOLCHAIN={toolchain}"))
            .args(["--tag", &tag, "--file"])
            .arg(root.join(CONTAINERFILE))
            .arg(root.join("ci"))
            .status()
            .context("running podman build")?;
        ensure!(status.success(), "could not build {tag}");
    }
    let mut run = Command::new("podman");
    // Rootless podman: the container's root is the user, so the goldens written stay theirs.
    // No relabelling of the repository (its target/ can be huge): labels off for this container.
    run.args(["run", "--rm", "--init", "--security-opt", "label=disable"])
        .arg("--volume")
        .arg(format!("{}:/src", root.display()));
    let target = ensure_target_volume(&root)?;
    run.args(["--volume", &format!("{target}:/target"), "--volume", CARGO_VOLUME]);
    // Half the machine: another build can run beside it.
    let jobs = std::thread::available_parallelism().map_or(4, |cores| (cores.get() / 2).max(1));
    let status = run
        .args(["--env", "CARGO_TARGET_DIR=/target", "--env", "CARGO_HOME=/cargo"])
        .arg("--env")
        .arg(format!("CARGO_BUILD_JOBS={jobs}"))
        .args(["--workdir", "/src", &tag])
        .args(["nice", "-n", "19"])
        .args(command)
        .status()
        .context("running podman")?;
    ensure!(status.success(), "{} failed in the container", command.join(" "));
    Ok(())
}

/// `localhost/gargouille-visual:<digest>`: a new image when the Containerfile or the toolchain
/// changes.
fn image_tag(containerfile: &[u8], toolchain: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(containerfile);
    digest.update(toolchain.as_bytes());
    format!("localhost/gargouille-visual:{}", &hex(&digest.finalize())[..16])
}

/// The `channel` of a `rust-toolchain.toml`.
fn toolchain_channel(toml: &str) -> Option<String> {
    toml.lines().find_map(|line| {
        let value = line.trim().strip_prefix("channel")?.trim_start().strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_owned())
    })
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
    fn the_toolchain_channel_is_read() {
        let toml = "[toolchain]\nchannel = \"1.100.1\"\ncomponents = [\"rustfmt\"]\n";
        assert_eq!(toolchain_channel(toml).as_deref(), Some("1.100.1"));
        assert_eq!(toolchain_channel("[toolchain]\n"), None);
    }

    #[test]
    fn the_image_changes_with_its_containerfile_and_toolchain() {
        let tag = image_tag(b"FROM a", "1.100.1");
        assert!(tag.starts_with("localhost/gargouille-visual:"));
        assert_eq!(tag, image_tag(b"FROM a", "1.100.1"));
        assert_ne!(tag, image_tag(b"FROM b", "1.100.1"));
        assert_ne!(tag, image_tag(b"FROM a", "1.101.0"));
    }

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
    fn bless_refuses_a_run_with_errors() {
        let dir = std::env::temp_dir().join(format!("xtask-errors-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(refuse_errors(&dir).is_ok());
        fs::write(dir.join("errors.txt"), "ORPHAN   gone-light.png: no story draws it\n").unwrap();
        let error = refuse_errors(&dir).unwrap_err().to_string();
        fs::remove_dir_all(&dir).unwrap();
        assert!(error.contains("ORPHAN   gone-light.png"), "{error}");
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
    fn each_checkout_has_its_own_target_volume_named_after_its_folder() {
        let one = target_volume(Path::new("/src/gargouille"));
        assert_eq!(one, target_volume(Path::new("/src/gargouille")));
        assert_ne!(one, target_volume(Path::new("/other/gargouille")));
        assert!(one.starts_with("gargouille-visual-target-gargouille-"), "{one}");
        assert!(target_volume(Path::new("/src/Gargouille UI")).starts_with("gargouille-visual-target-gargouille-ui-"));
    }

    #[test]
    fn a_volume_without_its_checkout_is_stale() {
        assert!(stale(""));
        assert!(stale("/no/such/checkout"));
        assert!(!stale(env!("CARGO_MANIFEST_DIR")));
    }

    #[test]
    fn bless_refuses_flags_and_numbers_as_story_filters() {
        assert!(check_filters(&["tabs-menu", "tag"]).is_ok());
        assert!(check_filters(&["--from-run", "12345678"]).is_err());
        assert!(check_filters(&["--shard"]).is_err());
        assert!(check_filters(&["2"]).is_err());
    }

    #[test]
    fn bless_passes_its_filters_to_the_visual_test_as_arguments() {
        let command = bless_command(&["tabs-menu", "a b; rm -rf /"]);
        assert_eq!(&command[..2], ["sh", "-c"]);
        assert!(command[2].contains("cargo xtask visual -- \"$@\""));
        assert_eq!(&command[3..], ["sh", "tabs-menu", "a b; rm -rf /"]);
        assert_eq!(&bless_command(&[])[3..], ["sh"]);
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
