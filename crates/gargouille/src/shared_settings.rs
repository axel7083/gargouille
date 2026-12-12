//! `settings.toml` as every window shares it: one file, one writer ([`SharedSettings`]). Its
//! `[appearance]` holds for every window at once: the theme (System follows the desktop while
//! Gargouille runs) and the density.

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
    /// The desktop's appearance, as the windows last said it: what System shows.
    desktop: WindowAppearance,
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
        let desktop = cx.window_appearance();
        let shared = cx.new(|_| Self {
            file: AppSettingsFile::load(path),
            desktop,
        });
        cx.set_global(Installed(shared.clone()));
        let appearance = shared.read(cx).file.settings().appearance;
        apply(appearance, desktop, cx);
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
            apply(appearance, self.desktop, cx);
        }
        cx.notify();
        written
    }

    /// Holds `appearance` and writes it, the rest of the file as it is.
    ///
    /// # Errors
    ///
    /// As [`SharedSettings::save`].
    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) -> std::io::Result<()> {
        let settings = AppSettings {
            appearance,
            ..self.file.settings().clone()
        };
        self.save(settings, cx)
    }

    /// The desktop turned light or dark, as a window says: System follows it.
    pub fn desktop_changed(&mut self, appearance: WindowAppearance, cx: &mut Context<Self>) {
        if appearance == self.desktop {
            return;
        }
        self.desktop = appearance;
        if self.file.settings().appearance.theme == Theme::System {
            theme::set_mode(appearance.into(), cx);
        }
    }
}

/// Every window takes `appearance`, redrawn: System is `desktop`'s.
fn apply(appearance: Appearance, desktop: WindowAppearance, cx: &mut App) {
    let mode = match appearance.theme {
        Theme::System => desktop,
        Theme::Light => WindowAppearance::Light,
        Theme::Dark => WindowAppearance::Dark,
    };
    theme::set_mode(mode.into(), cx);
    let density = match appearance.density {
        Density::Compact => tokens::Density::Compact,
        Density::Comfortable => tokens::Density::Comfortable,
    };
    if cx.density() != density {
        tokens::set_density(density, cx);
    }
}
