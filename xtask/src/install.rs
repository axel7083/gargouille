//! `cargo xtask install [--uninstall]`: a native build on a developer's Linux desktop
//! (docs/packaging.md). The release binary goes to `~/.local/bin`, the Flatpak's desktop entry
//! (with `Exec=` pointing at it) and icon under the XDG data directory. Linux ships as a Flatpak:
//! this is a convenience, with no updater (re-run after pulling).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};
use cargo_metadata::MetadataCommand;

use crate::flatpak::APP_ID;

const DESKTOP_ENTRY: &str = "flatpak/dev.gargouille.Gargouille.desktop";
/// The icon the repository has, and the hicolor size directory it goes to.
const ICON: &str = "assets/icon/dev.gargouille.Gargouille.png";
const ICON_SIZE: &str = "512x512";
const BINARY: &str = "gargouille";

/// Where the files go: the user's XDG directories.
#[derive(Debug, PartialEq, Eq)]
struct Paths {
    binary: PathBuf,
    desktop_dir: PathBuf,
    desktop: PathBuf,
    icons_dir: PathBuf,
    icon: PathBuf,
}

impl Paths {
    /// From `XDG_DATA_HOME` (when absolute, as the specification says) or `<home>/.local/share`;
    /// the binary is in `<home>/.local/bin`.
    fn new(home: &Path, xdg_data_home: Option<&Path>) -> Self {
        let data = match xdg_data_home {
            Some(dir) if dir.is_absolute() => dir.to_path_buf(),
            _ => home.join(".local/share"),
        };
        let desktop_dir = data.join("applications");
        let icons_dir = data.join("icons/hicolor");
        Self {
            binary: home.join(".local/bin").join(BINARY),
            desktop: desktop_dir.join(format!("{APP_ID}.desktop")),
            desktop_dir,
            icon: icons_dir.join(ICON_SIZE).join("apps").join(format!("{APP_ID}.png")),
            icons_dir,
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "the XDG base directories are the platform's contract, not app configuration"
    )]
    fn from_environment() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .context("HOME is not set to an absolute path")?;
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        Ok(Self::new(&home, data.as_deref()))
    }

    fn files(&self) -> [&Path; 3] {
        [&self.binary, &self.desktop, &self.icon]
    }
}

/// Builds `gargouille` in release and installs it, or removes what was installed.
pub fn install(args: &[&str]) -> Result<()> {
    ensure!(
        cfg!(target_os = "linux"),
        "`cargo xtask install` is for Linux desktops; macOS and Windows have `cargo xtask package`"
    );
    let uninstall = match args {
        [] => false,
        ["--uninstall"] => true,
        _ => bail!("usage: cargo xtask install [--uninstall]"),
    };
    let paths = Paths::from_environment()?;
    if uninstall {
        uninstall_files(&paths)?;
        refresh_caches(&paths);
        return Ok(());
    }
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    let root = metadata.workspace_root.as_std_path();
    crate::flatpak::run(Command::new(env!("CARGO")).current_dir(root).args([
        "build",
        "--release",
        "--locked",
        "--package",
        "gargouille",
    ]))?;
    let built = metadata.target_directory.as_std_path().join("release").join(BINARY);
    install_files(&paths, root, &built)?;
    refresh_caches(&paths);
    Ok(())
}

/// Copies the binary, the desktop entry (rewritten) and the icon.
fn install_files(paths: &Paths, root: &Path, built: &Path) -> Result<()> {
    let entry = fs::read_to_string(root.join(DESKTOP_ENTRY)).with_context(|| format!("reading {DESKTOP_ENTRY}"))?;
    let entry = with_exec(&entry, &paths.binary)?;
    let create_parent = |path: &Path| -> Result<()> {
        let parent = path.parent().context("a path without a directory")?;
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))
    };
    for path in paths.files() {
        create_parent(path)?;
    }
    // Remove first: replacing a running binary in place fails ("text file busy"), unlinking works.
    match fs::remove_file(&paths.binary) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("replacing {}", paths.binary.display()));
        }
        _ => {}
    }
    fs::copy(built, &paths.binary).with_context(|| format!("copying {}", built.display()))?;
    fs::write(&paths.desktop, entry).with_context(|| format!("writing {}", paths.desktop.display()))?;
    fs::copy(root.join(ICON), &paths.icon).with_context(|| format!("copying {ICON}"))?;
    for path in paths.files() {
        println!("installed {}", path.display());
    }
    Ok(())
}

fn uninstall_files(paths: &Paths) -> Result<()> {
    let mut removed = false;
    for path in paths.files() {
        match fs::remove_file(path) {
            Ok(()) => {
                println!("removed {}", path.display());
                removed = true;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("removing {}", path.display())),
        }
    }
    if !removed {
        println!("nothing installed");
    }
    Ok(())
}

/// The desktop entry with its `Exec=` line set to `binary`, quoted as the specification asks.
fn with_exec(entry: &str, binary: &Path) -> Result<String> {
    let binary = binary.to_str().context("the binary's path is not UTF-8")?;
    let mut found = false;
    let lines: Vec<String> = entry
        .lines()
        .map(|line| {
            if line.starts_with("Exec=") {
                found = true;
                format!("Exec={}", quote_exec(binary))
            } else {
                line.to_owned()
            }
        })
        .collect();
    ensure!(found, "{DESKTOP_ENTRY} has no Exec= line");
    Ok(lines.join("\n") + "\n")
}

/// An `Exec` argument: quoted with `"` when it holds a character the specification reserves,
/// with `"`, `` ` ``, `$` and `\` escaped (and `%` doubled).
fn quote_exec(argument: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    let argument = argument.replace('%', "%%");
    if !argument.chars().any(|c| RESERVED.contains(c)) {
        return argument;
    }
    let mut quoted = String::from("\"");
    for c in argument.chars() {
        if "\"`$\\".contains(c) {
            quoted.push('\\');
            // The desktop file's own string escaping doubles the backslash again.
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// Refreshes the desktop and icon caches with the tools that exist; their failure never fails
/// the task (the entry and the icon show up at the next login anyway).
fn refresh_caches(paths: &Paths) {
    let tools: [(&str, &Path, &[&str]); 2] = [
        ("update-desktop-database", &paths.desktop_dir, &[]),
        ("gtk-update-icon-cache", &paths.icons_dir, &["--force", "--quiet"]),
    ];
    for (tool, directory, flags) in tools {
        if !directory.is_dir() {
            continue;
        }
        match Command::new(tool).args(flags).arg(directory).status() {
            Ok(status) if status.success() => println!("refreshed with {tool}"),
            Ok(status) => println!("{tool} failed ({status}), skipped"),
            Err(_) => println!("{tool} not found, skipped"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory removed on drop, standing for `$HOME`.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("xtask-install-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_data_directory_defaults_to_local_share() {
        let paths = Paths::new(Path::new("/home/me"), None);
        assert_eq!(paths.binary, Path::new("/home/me/.local/bin/gargouille"));
        assert_eq!(
            paths.desktop,
            Path::new("/home/me/.local/share/applications/dev.gargouille.Gargouille.desktop")
        );
        assert_eq!(
            paths.icon,
            Path::new("/home/me/.local/share/icons/hicolor/512x512/apps/dev.gargouille.Gargouille.png")
        );
    }

    #[test]
    fn xdg_data_home_moves_the_data_but_not_the_binary() {
        let paths = Paths::new(Path::new("/home/me"), Some(Path::new("/data")));
        assert_eq!(paths.binary, Path::new("/home/me/.local/bin/gargouille"));
        assert_eq!(
            paths.desktop,
            Path::new("/data/applications/dev.gargouille.Gargouille.desktop")
        );
        assert!(paths.icon.starts_with("/data/icons/hicolor/512x512/apps"));
    }

    #[test]
    fn a_relative_xdg_data_home_is_ignored() {
        let paths = Paths::new(Path::new("/home/me"), Some(Path::new("data")));
        assert!(paths.desktop.starts_with("/home/me/.local/share/applications"));
    }

    #[test]
    fn exec_is_rewritten_and_the_rest_kept() {
        let entry = "[Desktop Entry]\nName=Gargouille\nExec=gargouille\nIcon=x\n";
        let out = with_exec(entry, Path::new("/home/me/.local/bin/gargouille")).unwrap();
        assert_eq!(
            out,
            "[Desktop Entry]\nName=Gargouille\nExec=/home/me/.local/bin/gargouille\nIcon=x\n"
        );
    }

    #[test]
    fn exec_with_a_space_is_quoted() {
        let out = with_exec("Exec=gargouille\n", Path::new("/home/me x/bin/gargouille")).unwrap();
        assert_eq!(out, "Exec=\"/home/me x/bin/gargouille\"\n");
    }

    #[test]
    fn an_entry_without_exec_is_an_error() {
        assert!(with_exec("[Desktop Entry]\nName=x\n", Path::new("/b")).is_err());
    }

    #[test]
    fn the_committed_entry_has_one_exec_line() {
        let entry = include_str!("../../flatpak/dev.gargouille.Gargouille.desktop");
        let out = with_exec(entry, Path::new("/b/gargouille")).unwrap();
        assert_eq!(out.lines().filter(|line| line.starts_with("Exec=")).count(), 1);
        assert!(out.contains("Exec=/b/gargouille\n"));
    }

    #[test]
    fn install_then_uninstall_in_a_temporary_home() {
        let home = TempDir::new("home");
        let root = TempDir::new("root");
        fs::create_dir_all(root.0.join("flatpak")).unwrap();
        fs::create_dir_all(root.0.join("assets/icon")).unwrap();
        fs::write(root.0.join(DESKTOP_ENTRY), "[Desktop Entry]\nExec=gargouille\n").unwrap();
        fs::write(root.0.join(ICON), b"png").unwrap();
        let built = root.0.join("gargouille");
        fs::write(&built, b"binary").unwrap();

        let paths = Paths::new(&home.0, None);
        install_files(&paths, &root.0, &built).unwrap();
        // Again: replaces what is there.
        install_files(&paths, &root.0, &built).unwrap();
        assert_eq!(fs::read(&paths.binary).unwrap(), b"binary");
        assert_eq!(fs::read(&paths.icon).unwrap(), b"png");
        let entry = fs::read_to_string(&paths.desktop).unwrap();
        assert_eq!(entry, format!("[Desktop Entry]\nExec={}\n", paths.binary.display()));

        uninstall_files(&paths).unwrap();
        assert!(paths.files().iter().all(|path| !path.exists()));
        // Nothing left to remove is not an error.
        uninstall_files(&paths).unwrap();
    }
}
