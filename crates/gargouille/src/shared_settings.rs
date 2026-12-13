//! `settings.toml` as every window shares it: one file, one writer ([`SharedSettings`]). Its
//! `[appearance]` holds for every window at once, those open and those opened later: the theme
//! (System follows the desktop while Gargouille runs; Light or Dark is forced on the native
//! windows too) and the density.

use std::path::PathBuf;

use gargouille_ui::theme;
use gargouille_ui::tokens::{self, ActiveDensity as _};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, WindowAppearance};

use crate::app_settings::{AppSettings, AppSettingsFile, Appearance, Density, Theme};

/// `settings.toml`, read once and shared: Settings shows and changes it, the windows look as its
/// `[appearance]` says.
#[derive(Debug)]
pub struct SharedSettings {
    file: AppSettingsFile,
}

/// The app's [`SharedSettings`].
struct Installed(Entity<SharedSettings>);

impl Global for Installed {}

impl SharedSettings {
    /// Reads `settings.toml` at `path` and applies its appearance to every window; the one
    /// already installed when it reads the same file.
    pub fn install(path: PathBuf, cx: &mut App) -> Entity<Self> {
        if let Some(installed) = Self::global(cx)
            && installed.read(cx).file.path() == path
        {
            return installed;
        }
        let shared = cx.new(|_| Self {
            file: AppSettingsFile::load(path),
        });
        cx.set_global(Installed(shared.clone()));
        let appearance = shared.read(cx).file.settings().appearance;
        apply(appearance, cx);
        shared
    }

    /// The installed one, once a window opened.
    #[must_use]
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Installed>().map(|installed| installed.0.clone())
    }

    /// `settings.toml` as read and changed.
    #[must_use]
    pub fn file(&self) -> &AppSettingsFile {
        &self.file
    }

    /// What holds for this run.
    #[must_use]
    pub fn settings(&self) -> &AppSettings {
        self.file.settings()
    }

    /// The appearance forced on the native windows (their title bar, on macOS): the theme chosen,
    /// or `None` with System, the desktop's.
    #[must_use]
    pub fn forced_appearance(&self) -> Option<WindowAppearance> {
        forced(self.file.settings().appearance.theme)
    }

    /// Holds `settings` for this run, every window taking their appearance at once, and writes
    /// them ([`AppSettingsFile::save`]).
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or may not be: the settings hold until Gargouille quits.
    pub fn save(&mut self, settings: AppSettings, cx: &mut Context<Self>) -> std::io::Result<()> {
        let before = self.file.settings().appearance;
        let written = self.file.save(settings);
        let appearance = self.file.settings().appearance;
        if appearance != before {
            apply(appearance, cx);
        }
        cx.notify();
        written
    }

    /// Makes `theme` the theme, the rest as it is now, and writes it.
    ///
    /// # Errors
    ///
    /// As [`SharedSettings::save`].
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) -> std::io::Result<()> {
        let mut settings = self.file.settings().clone();
        settings.appearance.theme = theme;
        self.save(settings, cx)
    }

    /// Makes `density` the density, the rest as it is now, and writes it.
    ///
    /// # Errors
    ///
    /// As [`SharedSettings::save`].
    pub fn set_density(&mut self, density: Density, cx: &mut Context<Self>) -> std::io::Result<()> {
        let mut settings = self.file.settings().clone();
        settings.appearance.density = density;
        self.save(settings, cx)
    }

    /// A window says it is light or dark: it opened, or the desktop turned. System follows it;
    /// with Light or Dark forced, a window says the forced one (macOS), which is not the desktop's.
    pub fn desktop_changed(&mut self, appearance: WindowAppearance, cx: &mut Context<Self>) {
        if self.forced_appearance().is_none() {
            theme::set_mode(appearance.into(), cx);
        }
    }
}

/// The appearance `theme` forces on the native windows; none for System.
fn forced(theme: Theme) -> Option<WindowAppearance> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(WindowAppearance::Light),
        Theme::Dark => Some(WindowAppearance::Dark),
    }
}

/// Every window takes `appearance`, redrawn, the native ones too (and those opened later: the
/// platform's appearance is the app's). System is the desktop's, read once nothing is forced.
fn apply(appearance: Appearance, cx: &mut App) {
    let forced = forced(appearance.theme);
    cx.set_window_appearance(forced);
    let mode = forced.unwrap_or_else(|| cx.window_appearance());
    theme::set_mode(mode.into(), cx);
    let density = match appearance.density {
        Density::Compact => tokens::Density::Compact,
        Density::Comfortable => tokens::Density::Comfortable,
    };
    if cx.density() != density {
        tokens::set_density(density, cx);
    }
}
