//! `settings.toml`, in the config directory: the app's own settings that belong to no other file,
//! as Settings shows them. Today the folder new sessions about several items are made in
//! (`[sessions] root`). Read at start, written by the app when the user changes it; like every
//! file of Gargouille's, it has a required `version` (docs/configuration.md).

use std::path::{Path, PathBuf};

use serde::Deserialize;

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

/// Why `settings.toml` was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Not TOML of this shape, without a `version`, a version there is none of, or a root that is
    /// not an absolute path.
    Invalid(String),
    /// Written by a newer Gargouille: left as it is.
    Newer(String),
}

impl AppSettings {
    /// Parses `settings.toml` text; the warnings are keys this build does not know.
    ///
    /// # Errors
    ///
    /// When the text is not TOML, has no `version`, `version = 0`, or a newer one than this build
    /// reads (checked first: a newer file's keys may have another shape), keys of another shape,
    /// or a root that is not an absolute path.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), Refused> {
        let table: toml::Table =
            toml::from_str(text).map_err(|error| Refused::Invalid(format!("settings.toml: {error}")))?;
        match table.get("version").map(toml::Value::as_integer) {
            None => {
                return Err(Refused::Invalid(format!(
                    "settings.toml has no `version`: this build writes `version = {SETTINGS_VERSION}`"
                )));
            }
            Some(Some(version)) if version > i64::from(SETTINGS_VERSION) => {
                return Err(Refused::Newer(format!(
                    "settings.toml is version {version}, written by a newer Gargouille; this one reads version \
                     {SETTINGS_VERSION}"
                )));
            }
            Some(Some(version)) if version >= 1 => {}
            Some(_) => {
                return Err(Refused::Invalid(
                    "settings.toml has a `version` there is none of".to_owned(),
                ));
            }
        }
        let file: File = table
            .try_into()
            .map_err(|error| Refused::Invalid(format!("settings.toml: {error}")))?;
        let unknown = |prefix: &str, table: &toml::Table| {
            table
                .keys()
                .filter(|key| !(prefix.is_empty() && *key == "version"))
                .map(|key| format!("settings.toml: `{prefix}{key}` is unknown to this version, left out"))
                .collect::<Vec<_>>()
        };
        let mut warnings = unknown("", &file.other);
        let root = match file.sessions {
            Some(sessions) => {
                warnings.extend(unknown("sessions.", &sessions.other));
                sessions.root
            }
            None => None,
        };
        if let Some(root) = &root
            && !root.is_absolute()
        {
            return Err(Refused::Invalid(format!(
                "settings.toml: `sessions.root` is not an absolute path: {}",
                root.display()
            )));
        }
        Ok((Self { sessions_root: root }, warnings))
    }

    /// Writes these settings into `document`, leaving the rest of it (comments, keys this build
    /// does not know) as it is: a root not set is no key.
    fn apply(&self, document: &mut toml_edit::DocumentMut) {
        document["version"] = toml_edit::value(i64::from(SETTINGS_VERSION));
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

    /// The text of a new `settings.toml` for these settings.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let mut document = toml_edit::DocumentMut::new();
        self.apply(&mut document);
        document.to_string()
    }
}

/// `settings.toml` at its path: what it says, what this run wants, and whether this build may
/// write it.
#[derive(Debug, Clone)]
pub struct AppSettingsFile {
    path: PathBuf,
    /// The file as read, edited in place: the user's comments and the keys of newer versions stay.
    document: toml_edit::DocumentMut,
    /// What is on disk.
    saved: AppSettings,
    /// What holds for this run: what is on disk, or a change not written yet.
    wanted: AppSettings,
    /// False when a newer Gargouille wrote it, it is not valid, or it could not be read: this one
    /// leaves the user's file as it is and goes on with the defaults.
    writable: bool,
}

impl AppSettingsFile {
    /// Reads `path`. A missing file is the defaults. A file this build refuses or cannot read is
    /// the defaults too, logged, and never written over: it is the user's.
    #[must_use]
    pub fn load(path: PathBuf) -> Self {
        let refused = |why: String| {
            tracing::warn!("{why}; Gargouille goes on with the defaults and leaves the file as it is");
            (AppSettings::default(), toml_edit::DocumentMut::new(), false)
        };
        let (saved, document, writable) = match std::fs::read_to_string(&path) {
            Ok(text) => match (AppSettings::parse(&text), text.parse::<toml_edit::DocumentMut>()) {
                (Ok((settings, warnings)), Ok(document)) => {
                    for warning in warnings {
                        tracing::warn!("{warning}");
                    }
                    (settings, document, true)
                }
                (Err(Refused::Invalid(why) | Refused::Newer(why)), _) => refused(why),
                (Ok(_), Err(error)) => refused(format!("settings.toml: {error}")),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (AppSettings::default(), toml_edit::DocumentMut::new(), true)
            }
            Err(error) => refused(format!("cannot read {}: {error}", path.display())),
        };
        Self {
            path,
            document,
            wanted: saved.clone(),
            saved,
            writable,
        }
    }

    /// What holds for this run.
    #[must_use]
    pub fn settings(&self) -> &AppSettings {
        &self.wanted
    }

    /// Holds `settings` for this run, and writes them when they differ from what is on disk,
    /// editing the file in place. They count as saved only once written: a failed write is tried
    /// again on the next save. A file this build may not write is left as it is, and that is the
    /// error.
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or may not be.
    pub fn save(&mut self, settings: AppSettings) -> std::io::Result<()> {
        self.wanted = settings.clone();
        if settings == self.saved {
            return Ok(());
        }
        if !self.writable {
            return Err(std::io::Error::other(format!(
                "{} is not this version's to write",
                self.path.display()
            )));
        }
        let mut document = self.document.clone();
        settings.apply(&mut document);
        crate::ui_state::write(&self.path, &document.to_string())?;
        self.document = document;
        self.saved = settings;
        Ok(())
    }

    /// Whether this build may write it.
    #[must_use]
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Where the file is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute path on every platform.
    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn the_version_is_required_and_a_newer_one_refused() {
        assert!(matches!(AppSettings::parse("[sessions]\n"), Err(Refused::Invalid(_))));
        assert!(matches!(AppSettings::parse("version = 0\n"), Err(Refused::Invalid(_))));
        assert!(matches!(AppSettings::parse("version = 2\n"), Err(Refused::Newer(_))));
        assert!(matches!(
            AppSettings::parse("version = 2\nsessions = \"elsewhere\"\n"),
            Err(Refused::Newer(_))
        ));
        assert!(matches!(
            AppSettings::parse("version = 1\nsessions = \"elsewhere\"\n"),
            Err(Refused::Invalid(_))
        ));
        assert_eq!(
            AppSettings::parse("version = 1\n").unwrap(),
            (AppSettings::default(), Vec::new())
        );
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

    /// A file in its own directory, removed with it.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gargouille-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.toml")
    }

    #[test]
    fn a_change_keeps_the_users_comments_and_going_back_to_the_default_removes_the_key() {
        let path = scratch("keep");
        std::fs::write(&path, "# Mine.\nversion = 1\nsound = true # a newer key\n").unwrap();
        let mut file = AppSettingsFile::load(path.clone());
        let root = absolute("elsewhere");
        file.save(AppSettings {
            sessions_root: Some(root.clone()),
        })
        .unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# Mine.\nversion = 1\n"), "{written}");
        assert!(written.contains("sound = true # a newer key"), "{written}");
        assert_eq!(
            AppSettings::parse(&written).unwrap().0.sessions_root,
            Some(root),
            "{written}"
        );
        file.save(AppSettings::default()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("sessions"), "{written}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_it_refuses_is_never_written_over() {
        let path = scratch("refused");
        std::fs::write(&path, "[sessions]\n").unwrap();
        let mut file = AppSettingsFile::load(path.clone());
        assert_eq!(file.settings(), &AppSettings::default());
        assert!(!file.writable());
        let set = AppSettings {
            sessions_root: Some(absolute("elsewhere")),
        };
        assert!(file.save(set.clone()).is_err(), "not this version's to write");
        assert_eq!(file.settings(), &set, "it holds for this run");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[sessions]\n");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
