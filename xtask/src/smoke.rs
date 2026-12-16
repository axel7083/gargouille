//! `cargo xtask smoke`: the real app starts and opens its window; with `--packaged`, the app
//! installed from its package (docs/testing/levels.md).

use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use cargo_metadata::{Message, MetadataCommand};

use crate::package::{self, Package};

/// How long the app may take to open its window (cold start on a CI runner).
const TIMEOUT: Duration = Duration::from_secs(60);
/// The log line `main.rs` writes once the window is open.
const OPENED: &str = "window opened";

/// Builds the app (`args` go to `cargo build`), or with `--packaged [--profile P] [--features F]`
/// packages and installs it; checks `--version` and how it was installed, then starts it and
/// waits for its window.
pub fn smoke(args: &[&str]) -> Result<()> {
    let (app, install) = match args {
        ["--packaged", rest @ ..] => installed(&package::package(&package::Build::parse(rest)?)?)?,
        cargo_args => (build(cargo_args)?, "Other"),
    };

    let version = Command::new(&app)
        .arg("--version")
        .output()
        .context("running --version")?;
    let printed = String::from_utf8_lossy(&version.stdout);
    let expected = format!("gargouille {}", package_version()?);
    ensure!(
        version.status.success() && printed.trim() == expected,
        "`gargouille --version` printed {printed:?}, expected {expected:?}"
    );
    println!("ok {expected}");

    let info = Command::new(&app)
        .args(["update", "--info"])
        .output()
        .context("running update --info")?;
    let info = String::from_utf8_lossy(&info.stdout);
    ensure!(
        info.lines().any(|line| line == format!("install {install}")),
        "`gargouille update --info` printed {info:?}, expected `install {install}`"
    );
    println!("ok install {install}");

    let mut child = Command::new(&app)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", app.display()))?;
    let stderr = child.stderr.take().context("no stderr")?;
    let (lines, received) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });

    let started = Instant::now();
    let outcome = loop {
        let left = TIMEOUT.saturating_sub(started.elapsed());
        match received.recv_timeout(left) {
            Ok(line) => {
                eprintln!("app: {line}");
                if line.contains("panicked") || line.contains("ERROR") {
                    break Err(format!("the app failed: {line}"));
                }
                if line.contains(OPENED) {
                    break Ok(started.elapsed());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break Err(format!("no {OPENED:?} within {TIMEOUT:?}")),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err(format!("the app exited before {OPENED:?}: {:?}", child.wait()));
            }
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    match outcome {
        Ok(elapsed) => {
            println!("ok window opened after {elapsed:.1?}");
            Ok(())
        }
        Err(message) => bail!(message),
    }
}

/// The app's binary inside `package`, installed when the package is an installer, and the
/// installation `update --info` must report.
fn installed(package: &Package) -> Result<(PathBuf, &'static str)> {
    match package {
        Package::MacApp(app) => Ok((app.join("Contents/MacOS/gargouille"), "MacApp")),
        Package::WindowsInstaller(setup) => {
            let dir = setup.with_file_name("installed");
            // NSIS: /S silent, /D the directory (last, unquoted, absolute).
            let status = Command::new(setup)
                .arg("/S")
                .arg(format!("/D={}", std::path::absolute(&dir)?.display()))
                .status()
                .with_context(|| format!("running {}", setup.display()))?;
            ensure!(status.success(), "the installer failed: {status}");
            Ok((dir.join("gargouille.exe"), "WindowsInstaller"))
        }
    }
}

/// Builds the `gargouille` binary and returns its path.
fn build(cargo_args: &[&str]) -> Result<PathBuf> {
    let mut build = Command::new(env!("CARGO"))
        .args(["build", "--package", "gargouille", "--bin", "gargouille", "--locked"])
        .args(["--message-format", "json-render-diagnostics"])
        .args(cargo_args)
        .stdout(Stdio::piped())
        .spawn()
        .context("running cargo build")?;
    let stdout = build.stdout.take().context("no stdout")?;
    let mut executable = None;
    for message in Message::parse_stream(BufReader::new(stdout)) {
        if let Message::CompilerArtifact(artifact) = message?
            && artifact.target.name == "gargouille"
            && let Some(path) = artifact.executable
        {
            executable = Some(path.into_std_path_buf());
        }
    }
    ensure!(build.wait()?.success(), "cargo build failed");
    executable.context("cargo build produced no gargouille binary")
}

fn package_version() -> Result<String> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let package = metadata
        .workspace_packages()
        .into_iter()
        .find(|package| package.name.as_str() == "gargouille")
        .context("no gargouille package")?;
    Ok(package.version.to_string())
}
