//! `settings.toml`, in the config directory: the app's own settings that belong to no other file,
//! as Settings shows them: the folder new sessions about several items are made in
//! (`[sessions] root`), the folders the user's own git clones are looked for in
//! (`[sessions] clone_roots`), and how the windows look (`[appearance]`). Read at start, written by the
//! app when the user changes it; like every file of Gargouille's, it has a required `version`
//! (docs/configuration.md).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::toml_file::{TomlFile, VersionedFile, unknown_keys};

/// The version of `settings.toml` this build reads and writes: a new key keeps it, a new value of a
/// key bumps it ([`VersionedFile::VERSION`]).
pub const SETTINGS_VERSION: u32 = 1;

/// Under the data directory, where new sessions' folders are made unless `settings.toml` says.
const SESSIONS: &str = "sessions";

/// What `settings.toml` says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppSettings {
    /// Where a session started with several items gets its new empty folder; `None`: the data
    /// directory's `sessions` ([`AppSettings::sessions_root`]).
    pub sessions_root: Option<PathBuf>,
    /// Where the user's own git clones are looked for, for a new session to work in; `None`: the
    /// home directory's usual folders ([`AppSettings::clone_roots`]).
    pub clone_roots: Option<Vec<PathBuf>>,
    /// How every window looks.
    pub appearance: Appearance,
}

/// How every window looks: `[appearance]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Appearance {
    /// Light or dark.
    pub theme: Theme,
    /// How tightly the interface is packed.
    pub density: Density,
}

/// The colours of every window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// The desktop's, light or dark, followed while Gargouille runs.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// How tightly the interface is packed: the kit's density.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Density {
    /// As much on screen as stays readable, like an IDE.
    #[default]
    Compact,
    /// More room around everything.
    Comfortable,
}

impl Theme {
    /// As `settings.toml` writes it.
    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

impl Density {
    /// As `settings.toml` writes it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
        }
    }
}

impl AppSettings {
    /// Where new sessions' folders are made: the root set, or `data`'s `sessions`.
    #[must_use]
    pub fn sessions_root(&self, data: &Path) -> PathBuf {
        self.sessions_root
            .clone()
            .unwrap_or_else(|| default_sessions_root(data))
    }

    /// Where the user's own git clones are looked for: the roots set, or `home`'s usual folders
    /// ([`gargouille_engine::default_clone_roots`]); none without a home.
    #[must_use]
    pub fn clone_roots(&self, home: Option<&Path>) -> Vec<PathBuf> {
        match (&self.clone_roots, home) {
            (Some(roots), _) => roots.clone(),
            (None, Some(home)) => gargouille_engine::default_clone_roots(home),
            (None, None) => Vec::new(),
        }
    }
}

/// Where new sessions' folders are made when `settings.toml` does not say: `data`'s `sessions`.
#[must_use]
pub fn default_sessions_root(data: &Path) -> PathBuf {
    data.join(SESSIONS)
}

/// `settings.toml` at its path ([`TomlFile`]).
pub type AppSettingsFile = TomlFile<AppSettings>;

/// The file as written.
#[derive(Deserialize)]
struct File {
    sessions: Option<Sessions>,
    appearance: Option<AppearanceTable>,
    /// Anything else (`version` included, read first): a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
}

/// Its `[sessions]` table.
#[derive(Deserialize)]
struct Sessions {
    root: Option<PathBuf>,
    clone_roots: Option<Vec<PathBuf>>,
    #[serde(flatten)]
    other: toml::Table,
}

/// Its `[appearance]` table.
#[derive(Deserialize)]
struct AppearanceTable {
    theme: Option<Theme>,
    density: Option<Density>,
    #[serde(flatten)]
    other: toml::Table,
}

impl VersionedFile for AppSettings {
    const FILE: &'static str = "settings.toml";
    const VERSION: u32 = SETTINGS_VERSION;

    /// A root or a clone root that is not an absolute path is refused with the file, as is a theme or a density
    /// there is none of.
    fn read(table: toml::Table) -> Result<(Self, Vec<String>), String> {
        let file: File = table.try_into().map_err(|error| format!("settings.toml: {error}"))?;
        let mut warnings = unknown_keys(Self::FILE, "", &file.other);
        let (root, clone_roots) = match file.sessions {
            Some(sessions) => {
                warnings.extend(unknown_keys(Self::FILE, "sessions.", &sessions.other));
                (sessions.root, sessions.clone_roots)
            }
            None => (None, None),
        };
        if let Some(root) = &root
            && !root.is_absolute()
        {
            return Err(format!(
                "settings.toml: `sessions.root` is not an absolute path: {}",
                root.display()
            ));
        }
        if let Some(relative) = clone_roots.iter().flatten().find(|root| !root.is_absolute()) {
            // The first thing written for a folder of the home directory.
            let home = if relative.starts_with("~") {
                " (`~` is not your home directory here: write the whole path)"
            } else {
                ""
            };
            return Err(format!(
                "settings.toml: `sessions.clone_roots` holds a path that is not absolute: {}{home}",
                relative.display()
            ));
        }
        let appearance = match file.appearance {
            Some(table) => {
                warnings.extend(unknown_keys(Self::FILE, "appearance.", &table.other));
                let defaults = Appearance::default();
                Appearance {
                    theme: table.theme.unwrap_or(defaults.theme),
                    density: table.density.unwrap_or(defaults.density),
                }
            }
            None => Appearance::default(),
        };
        Ok((
            Self {
                sessions_root: root,
                clone_roots,
                appearance,
            },
            warnings,
        ))
    }

    /// A root not set is no key, nor is a default theme or density; a table left empty goes.
    fn write(&self, document: &mut toml_edit::DocumentMut) {
        let defaults = Appearance::default();
        let theme = (self.appearance.theme != defaults.theme).then(|| self.appearance.theme.as_str());
        let density = (self.appearance.density != defaults.density).then(|| self.appearance.density.as_str());
        set_or_remove(document, "appearance", "theme", theme.map(toml_edit::value));
        set_or_remove(document, "appearance", "density", density.map(toml_edit::value));
        let root = self
            .sessions_root
            .as_ref()
            .map(|root| toml_edit::value(root.display().to_string()));
        set_or_remove(document, "sessions", "root", root);
        let clone_roots = self.clone_roots.as_ref().map(|roots| {
            toml_edit::value(
                roots
                    .iter()
                    .map(|root| root.display().to_string())
                    .collect::<toml_edit::Array>(),
            )
        });
        set_or_remove(document, "sessions", "clone_roots", clone_roots);
    }
}

/// Sets `table`'s `key` to `value`, making the table if needed; `None` removes the key, and the
/// table once it is empty.
fn set_or_remove(document: &mut toml_edit::DocumentMut, table: &str, key: &str, value: Option<toml_edit::Item>) {
    match value {
        Some(value) => {
            if !document.contains_table(table) {
                document[table] = toml_edit::table();
            }
            document[table][key] = value;
        }
        None => {
            if let Some(held) = document.get_mut(table).and_then(toml_edit::Item::as_table_mut) {
                held.remove(key);
                if held.is_empty() {
                    document.remove(table);
                }
            }
        }
    }
}

/// The rules every versioned file follows are tested once, in [`crate::toml_file`]; these are
/// `settings.toml`'s keys.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::toml_file::Refused;

    /// An absolute path on every platform.
    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn the_clone_roots_are_the_homes_usual_folders_unless_set_and_must_be_absolute() {
        let home = absolute("home");
        let defaults = AppSettings::default().clone_roots(Some(&home));
        assert!(defaults.contains(&home.join("github")) && defaults.contains(&home.join("src")));
        assert_eq!(
            AppSettings::default().clone_roots(None),
            Vec::<PathBuf>::new(),
            "no home"
        );
        let mine = vec![absolute("work"), absolute("oss")];
        let toml = format!(
            "version = 1\n[sessions]\nclone_roots = [{}]\n",
            mine.iter()
                .map(|root| format!("{:?}", root.display().to_string()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let (set, warnings) = AppSettings::parse(&toml).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(set.clone_roots(Some(&home)), mine);
        assert_eq!(
            AppSettings::parse(&set.to_toml()).unwrap().0,
            set,
            "what it writes it reads"
        );
        assert!(matches!(
            AppSettings::parse("version = 1\n[sessions]\nclone_roots = [\"relative\"]\n"),
            Err(Refused::Invalid(_))
        ));
        // `~` is not the home directory here: said so.
        match AppSettings::parse("version = 1\n[sessions]\nclone_roots = [\"~/src\"]\n") {
            Err(Refused::Invalid(why)) => assert!(why.contains("`~`"), "{why}"),
            _ => panic!("a path from `~` is refused"),
        }
        // None at all: the clones are not looked for.
        let (none, _) = AppSettings::parse("version = 1\n[sessions]\nclone_roots = []\n").unwrap();
        assert_eq!(none.clone_roots(Some(&home)), Vec::<PathBuf>::new());
    }

    #[test]
    fn the_sessions_root_is_under_the_data_directory_unless_set_and_must_be_absolute() {
        let data = absolute("data");
        assert_eq!(AppSettings::default().sessions_root(&data), data.join("sessions"));
        let mine = absolute("mine");
        let set = AppSettings {
            sessions_root: Some(mine.clone()),
            ..AppSettings::default()
        };
        assert_eq!(set.sessions_root(&data), mine);
        assert!(matches!(
            AppSettings::parse("version = 1\n[sessions]\nroot = \"relative/sessions\"\n"),
            Err(Refused::Invalid(_))
        ));
        assert!(matches!(
            AppSettings::parse("version = 1\nsessions = \"elsewhere\"\n"),
            Err(Refused::Invalid(_))
        ));
    }

    #[test]
    fn unknown_keys_are_warnings_and_what_it_writes_it_reads() {
        let (settings, warnings) =
            AppSettings::parse("version = 1\ntheme = \"dark\"\n[sessions]\nkeep = true\n").unwrap();
        assert_eq!(settings, AppSettings::default());
        assert_eq!(
            warnings,
            [
                "settings.toml: `theme` is unknown to this version, left out",
                "settings.toml: `sessions.keep` is unknown to this version, left out",
            ]
        );
        let changed = AppSettings {
            sessions_root: Some(absolute("sessions")),
            ..AppSettings::default()
        };
        let written = changed.to_toml();
        assert!(written.starts_with("version = 1\n"), "{written}");
        assert_eq!(AppSettings::parse(&written).unwrap().0, changed);
        assert_eq!(
            AppSettings::default().to_toml(),
            "version = 1\n",
            "the default is no key"
        );
    }

    #[test]
    fn the_appearance_round_trips_and_its_defaults_are_no_key() {
        let (settings, warnings) = AppSettings::parse(
            "version = 1\n[appearance]\ntheme = \"dark\"\ndensity = \"comfortable\"\nfont = \"big\"\n",
        )
        .unwrap();
        assert_eq!(
            settings.appearance,
            Appearance {
                theme: Theme::Dark,
                density: Density::Comfortable,
            }
        );
        assert_eq!(
            warnings,
            ["settings.toml: `appearance.font` is unknown to this version, left out"]
        );
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            for density in [Density::Compact, Density::Comfortable] {
                let changed = AppSettings {
                    appearance: Appearance { theme, density },
                    ..AppSettings::default()
                };
                assert_eq!(AppSettings::parse(&changed.to_toml()).unwrap().0, changed);
            }
        }
        assert_eq!(Appearance::default().theme, Theme::System, "follows the desktop");
        assert_eq!(Appearance::default().density, Density::Compact, "the kit's default");
        let light = AppSettings {
            appearance: Appearance {
                theme: Theme::Light,
                density: Density::Compact,
            },
            ..AppSettings::default()
        };
        assert_eq!(
            light.to_toml(),
            "version = 1\n\n[appearance]\ntheme = \"light\"\n",
            "the default density is no key"
        );
    }

    #[test]
    fn an_appearance_value_there_is_none_of_is_refused() {
        for text in [
            "version = 1\n[appearance]\ntheme = \"sepia\"\n",
            "version = 1\n[appearance]\ndensity = \"roomy\"\n",
            "version = 1\n[appearance]\ntheme = 1\n",
            "version = 1\nappearance = \"dark\"\n",
        ] {
            assert!(matches!(AppSettings::parse(text), Err(Refused::Invalid(_))), "{text}");
        }
    }

    #[test]
    fn back_to_the_default_appearance_removes_its_table_and_keeps_the_sessions_root() {
        let dir = std::env::temp_dir().join(format!("gargouille-settings-appearance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        let root = absolute("kept");
        std::fs::write(
            &path,
            format!("version = 1\n\n[sessions]\nroot = {:?}\n", root.display().to_string()),
        )
        .unwrap();
        let mut file = AppSettingsFile::load(path.clone());
        let dark = AppSettings {
            appearance: Appearance {
                theme: Theme::Dark,
                density: Density::Comfortable,
            },
            ..file.settings().clone()
        };
        file.save(dark).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.contains("[appearance]\ntheme = \"dark\"\ndensity = \"comfortable\""),
            "{written}"
        );
        let back = AppSettings {
            appearance: Appearance::default(),
            ..file.settings().clone()
        };
        file.save(back).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("appearance"), "{written}");
        assert_eq!(AppSettingsFile::load(path).settings().sessions_root, Some(root));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn going_back_to_the_default_removes_the_key_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("gargouille-settings-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        std::fs::write(&path, "# Mine.\nversion = 1\n").unwrap();
        let mut file = AppSettingsFile::load(path.clone());
        file.save(AppSettings {
            sessions_root: Some(absolute("elsewhere")),
            ..AppSettings::default()
        })
        .unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("[sessions]"));
        file.save(AppSettings::default()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# Mine.\nversion = 1\n"), "{written}");
        assert!(!written.contains("sessions"), "{written}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
