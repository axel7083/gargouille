//! How the running app was installed, which decides who updates it.

use std::path::Path;

/// How the running app was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Install {
    /// A Flatpak: Flatpak updates it.
    Flatpak,
    /// An `AppImage`: the app replaces the file.
    AppImage,
    /// A macOS `.app` bundle: the app replaces the bundle.
    MacApp,
    /// Installed by the Windows (NSIS) installer: the app runs the new installer.
    WindowsInstaller,
    /// Anything else, `cargo run` included: nobody updates it.
    Other,
}

impl Install {
    /// The running app's installation.
    #[must_use]
    pub fn detect() -> Self {
        let exe = std::env::current_exe().ok();
        // The AppImage runtime sets APPIMAGE to the image's path.
        #[allow(clippy::disallowed_methods, reason = "the platform crate reads the environment")]
        let appimage = std::env::var_os("APPIMAGE").is_some();
        let uninstaller = exe
            .as_deref()
            .and_then(Path::parent)
            .is_some_and(|dir| dir.join("uninstall.exe").is_file());
        classify(&Observed {
            flatpak_info: Path::new("/.flatpak-info").exists(),
            appimage,
            exe: exe.as_deref(),
            uninstaller,
        })
    }

    /// Whether the app updates itself (as opposed to Flatpak, or nobody).
    #[must_use]
    pub fn updates_itself(self) -> bool {
        matches!(self, Self::AppImage | Self::MacApp | Self::WindowsInstaller)
    }
}

/// What [`Install::detect`] looks at.
struct Observed<'a> {
    /// `/.flatpak-info` exists: Flatpak writes it into every sandbox.
    flatpak_info: bool,
    /// The `APPIMAGE` variable is set.
    appimage: bool,
    /// The running executable.
    exe: Option<&'a Path>,
    /// `uninstall.exe` sits next to the executable, as the NSIS installer leaves it.
    uninstaller: bool,
}

fn classify(observed: &Observed<'_>) -> Install {
    if observed.flatpak_info {
        Install::Flatpak
    } else if observed.appimage {
        Install::AppImage
    } else if observed.exe.is_some_and(in_app_bundle) {
        Install::MacApp
    } else if cfg!(windows) && observed.uninstaller {
        Install::WindowsInstaller
    } else {
        Install::Other
    }
}

/// `…/Name.app/Contents/MacOS/binary`.
fn in_app_bundle(exe: &Path) -> bool {
    let mut parents = exe.ancestors().skip(1);
    let (Some(macos), Some(contents), Some(bundle)) = (parents.next(), parents.next(), parents.next()) else {
        return false;
    };
    macos.file_name().is_some_and(|name| name == "MacOS")
        && contents.file_name().is_some_and(|name| name == "Contents")
        && bundle.extension().is_some_and(|ext| ext == "app")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(exe: &str) -> Observed<'_> {
        Observed {
            flatpak_info: false,
            appimage: false,
            exe: Some(Path::new(exe)),
            uninstaller: false,
        }
    }

    #[test]
    fn flatpak_wins_over_everything() {
        let mut seen = observed("/app/bin/gargouille");
        seen.flatpak_info = true;
        seen.appimage = true;
        assert_eq!(classify(&seen), Install::Flatpak);
    }

    #[test]
    fn the_appimage_variable_means_an_appimage() {
        let mut seen = observed("/tmp/.mount_gargXYZ/usr/bin/gargouille");
        seen.appimage = true;
        assert_eq!(classify(&seen), Install::AppImage);
    }

    #[test]
    fn a_binary_inside_a_bundle_is_a_mac_app() {
        let seen = observed("/Applications/Gargouille.app/Contents/MacOS/gargouille");
        assert_eq!(classify(&seen), Install::MacApp);
        assert_eq!(
            classify(&observed("/Users/me/Gargouille.app/gargouille")),
            Install::Other
        );
    }

    #[test]
    fn an_uninstaller_next_to_the_binary_is_the_windows_installer() {
        let mut seen = observed(r"C:\Users\me\AppData\Local\Gargouille\gargouille.exe");
        seen.uninstaller = true;
        let expected = if cfg!(windows) {
            Install::WindowsInstaller
        } else {
            Install::Other
        };
        assert_eq!(classify(&seen), expected);
    }

    #[test]
    fn a_cargo_build_is_other() {
        assert_eq!(
            classify(&observed("/src/gargouille/target/debug/gargouille")),
            Install::Other
        );
    }

    #[test]
    fn only_packages_the_app_installs_update_themselves() {
        assert!(Install::AppImage.updates_itself());
        assert!(Install::MacApp.updates_itself());
        assert!(Install::WindowsInstaller.updates_itself());
        assert!(!Install::Flatpak.updates_itself());
        assert!(!Install::Other.updates_itself());
    }

    #[test]
    fn detecting_the_test_binary_says_other() {
        assert_eq!(Install::detect(), Install::Other);
    }
}
