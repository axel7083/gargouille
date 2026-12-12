//! `settings.toml`, in the config directory: the app's own settings that belong to no other file,
//! as Settings shows them. Today the folder new sessions about several items are made in
//! (`[sessions] root`). Read at start, written by the app when the user changes it; like every
//! file of Gargouille's, it has a required `version` (docs/configuration.md).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::toml_file::{TomlFile, VersionedFile, unknown_keys};

/// The version of `settings.toml` this build reads and writes. Additive changes keep it; a
/// breaking change bumps it.
pub const SETTINGS_VERSION: u32 = 1;

/// Under the data directory, where new sessions' folders are made unless `settings.toml` says.
const SESSIONS: &str = "sessions";

/// What `settings.toml` says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppSettings {
    /// Where a session started with several items gets its new empty folder; `None`: the data
    /// directory's `sessions` ([`AppSettings::sessions_root`]).
    pub sessions_root: Option<PathBuf>,
}

impl AppSettings {
    /// Where new sessions' folders are made: the root set, or `data`'s `sessions`.
    #[must_use]
    pub fn sessions_root(&self, data: &Path) -> PathBuf {
        self.sessions_root
            .clone()
            .unwrap_or_else(|| default_sessions_root(data))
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
    /// Anything else (`version` included, read first): a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
}

/// Its `[sessions]` table.
#[derive(Deserialize)]
struct Sessions {
    root: Option<PathBuf>,
    #[serde(flatten)]
    other: toml::Table,
}

impl VersionedFile for AppSettings {
    const FILE: &'static str = "settings.toml";
    const VERSION: u32 = SETTINGS_VERSION;

    /// A root that is not an absolute path is refused with the file.
    fn read(table: toml::Table) -> Result<(Self, Vec<String>), String> {
        let file: File = table.try_into().map_err(|error| format!("settings.toml: {error}"))?;
        let mut warnings = unknown_keys(Self::FILE, "", &file.other);
        let root = match file.sessions {
            Some(sessions) => {
                warnings.extend(unknown_keys(Self::FILE, "sessions.", &sessions.other));
                sessions.root
            }
            None => None,
        };
        if let Some(root) = &root
            && !root.is_absolute()
        {
            return Err(format!(
                "settings.toml: `sessions.root` is not an absolute path: {}",
                root.display()
            ));
        }
        Ok((Self { sessions_root: root }, warnings))
    }

    /// A root not set is no key.
    fn write(&self, document: &mut toml_edit::DocumentMut) {
        match &self.sessions_root {
            Some(root) => {
                if !document.contains_table("sessions") {
                    document["sessions"] = toml_edit::table();
                }
                document["sessions"]["root"] = toml_edit::value(root.display().to_string());
            }
            None => {
                if let Some(sessions) = document.get_mut("sessions").and_then(toml_edit::Item::as_table_mut) {
                    sessions.remove("root");
                    if sessions.is_empty() {
                        document.remove("sessions");
                    }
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
    fn the_sessions_root_is_under_the_data_directory_unless_set_and_must_be_absolute() {
        let data = absolute("data");
        assert_eq!(AppSettings::default().sessions_root(&data), data.join("sessions"));
        let mine = absolute("mine");
        let set = AppSettings {
            sessions_root: Some(mine.clone()),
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
    fn going_back_to_the_default_removes_the_key_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("gargouille-settings-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        std::fs::write(&path, "# Mine.\nversion = 1\n").unwrap();
        let mut file = AppSettingsFile::load(path.clone());
        file.save(AppSettings {
            sessions_root: Some(absolute("elsewhere")),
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
