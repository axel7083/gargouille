//! `notifications.toml`, in the config directory: what Gargouille tells the user, and how it runs
//! in the background, as Settings › Notifications shows it. Read at start, written by the app when
//! the user chooses; like every file of Gargouille's, it has a required `version`
//! (docs/configuration.md).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The version of `notifications.toml` this build reads and writes. Additive changes keep it; a
/// breaking change bumps it.
pub const NOTIFICATIONS_VERSION: u32 = 1;

/// What closing the main window does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnClose {
    /// Ask, the first time: keep running or quit.
    #[default]
    Ask,
    /// Keep running in the background: syncing, notifying, the agents working.
    KeepRunning,
    /// Quit, as closing the last window of most apps does.
    Quit,
}

/// What `notifications.toml` says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NotificationSettings {
    /// What closing the window does.
    pub on_close: OnClose,
}

impl NotificationSettings {
    /// Whether closing the window keeps Gargouille running, as the settings' switch shows it:
    /// asking first counts as on, since keeping running is what the question offers first.
    #[must_use]
    pub fn keeps_running(&self) -> bool {
        self.on_close != OnClose::Quit
    }
}

/// The file as written.
#[derive(Deserialize)]
struct File {
    version: Option<u32>,
    on_close: Option<OnClose>,
    /// Anything else: a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
}

/// The file as this build writes it.
#[derive(Serialize)]
struct Written {
    version: u32,
    on_close: OnClose,
}

/// Why `notifications.toml` was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Not TOML of this shape, without a `version`, or a version there is none of.
    Invalid(String),
    /// Written by a newer Gargouille: left as it is.
    Newer(String),
}

impl NotificationSettings {
    /// Parses `notifications.toml` text; the warnings are keys this build does not know.
    ///
    /// # Errors
    ///
    /// When the text is not TOML of this shape, has no `version`, `version = 0`, or a newer one
    /// than this build reads.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), Refused> {
        let file: File =
            toml::from_str(text).map_err(|error| Refused::Invalid(format!("notifications.toml: {error}")))?;
        match file.version {
            None => {
                return Err(Refused::Invalid(format!(
                    "notifications.toml has no `version`: this build writes `version = {NOTIFICATIONS_VERSION}`"
                )));
            }
            Some(0) => {
                return Err(Refused::Invalid(
                    "notifications.toml has `version = 0`: there is none".to_owned(),
                ));
            }
            Some(version) if version > NOTIFICATIONS_VERSION => {
                return Err(Refused::Newer(format!(
                    "notifications.toml is version {version}, written by a newer Gargouille; this one reads \
                     version {NOTIFICATIONS_VERSION}"
                )));
            }
            Some(_) => {}
        }
        let warnings = file
            .other
            .keys()
            .map(|key| format!("notifications.toml: `{key}` is unknown to this version, left out"))
            .collect();
        let defaults = Self::default();
        Ok((
            Self {
                on_close: file.on_close.unwrap_or(defaults.on_close),
            },
            warnings,
        ))
    }

    /// The text of `notifications.toml` for these settings.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let written = Written {
            version: NOTIFICATIONS_VERSION,
            on_close: self.on_close,
        };
        toml::to_string(&written).unwrap_or_else(|error| unreachable!("a plain table serializes: {error}"))
    }
}

/// `notifications.toml` at its path: what it says, and whether this build may write it.
#[derive(Debug, Clone)]
pub struct NotificationsFile {
    path: PathBuf,
    saved: NotificationSettings,
    /// False when a newer Gargouille wrote it, it is not valid, or it could not be read: this one
    /// leaves the user's file as it is and goes on with the defaults.
    writable: bool,
}

impl NotificationsFile {
    /// Reads `path`. A missing file is the defaults. A file this build refuses or cannot read is
    /// the defaults too, logged, and never written over: it is the user's.
    #[must_use]
    pub fn load(path: PathBuf) -> Self {
        let (saved, writable) = match std::fs::read_to_string(&path) {
            Ok(text) => match NotificationSettings::parse(&text) {
                Ok((settings, warnings)) => {
                    for warning in warnings {
                        tracing::warn!("{warning}");
                    }
                    (settings, true)
                }
                Err(Refused::Invalid(why) | Refused::Newer(why)) => {
                    tracing::warn!("{why}; Gargouille goes on with the defaults and leaves the file as it is");
                    (NotificationSettings::default(), false)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (NotificationSettings::default(), true),
            Err(error) => {
                tracing::warn!(
                    "cannot read {}: {error}; Gargouille goes on with the defaults and leaves the file as it is",
                    path.display()
                );
                (NotificationSettings::default(), false)
            }
        };
        Self { path, saved, writable }
    }

    /// What the file says.
    #[must_use]
    pub fn settings(&self) -> NotificationSettings {
        self.saved
    }

    /// Writes `settings` when they differ from what is on disk. They hold for this run either way;
    /// a file this build may not write is left as it is, and that is the error.
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or may not be.
    pub fn save(&mut self, settings: NotificationSettings) -> std::io::Result<()> {
        if settings == self.saved {
            return Ok(());
        }
        self.saved = settings;
        if !self.writable {
            return Err(std::io::Error::other(format!(
                "{} is not this version's to write",
                self.path.display()
            )));
        }
        crate::ui_state::write(&self.path, &settings.to_toml())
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

    #[test]
    fn the_version_is_required_and_a_newer_one_refused() {
        assert!(matches!(
            NotificationSettings::parse("on_close = \"quit\"\n"),
            Err(Refused::Invalid(_))
        ));
        assert!(matches!(
            NotificationSettings::parse("version = 0\n"),
            Err(Refused::Invalid(_))
        ));
        assert!(matches!(
            NotificationSettings::parse("version = 2\n"),
            Err(Refused::Newer(_))
        ));
        assert!(matches!(
            NotificationSettings::parse("version = 1\non_close = \"sometimes\"\n"),
            Err(Refused::Invalid(_))
        ));
        assert_eq!(
            NotificationSettings::parse("version = 1\n").unwrap(),
            (NotificationSettings::default(), Vec::new())
        );
    }

    #[test]
    fn the_first_close_asks_and_keeps_running_is_shown_on() {
        let defaults = NotificationSettings::default();
        assert_eq!(defaults.on_close, OnClose::Ask);
        assert!(defaults.keeps_running());
        let quits = NotificationSettings {
            on_close: OnClose::Quit,
        };
        assert!(!quits.keeps_running());
    }

    #[test]
    fn unknown_keys_are_warnings_and_what_it_writes_it_reads() {
        let (settings, warnings) =
            NotificationSettings::parse("version = 1\non_close = \"keep-running\"\nsound = true\n").unwrap();
        assert_eq!(settings.on_close, OnClose::KeepRunning);
        assert_eq!(
            warnings,
            ["notifications.toml: `sound` is unknown to this version, left out"]
        );
        let changed = NotificationSettings {
            on_close: OnClose::Quit,
        };
        let written = changed.to_toml();
        assert!(written.starts_with("version = 1\n"), "{written}");
        assert_eq!(NotificationSettings::parse(&written).unwrap().0, changed);
    }

    #[test]
    fn a_file_it_refuses_is_never_written_over() {
        let dir = std::env::temp_dir().join(format!("gargouille-notifications-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notifications.toml");
        std::fs::write(&path, "on_close = \"quit\"\n").unwrap();
        let mut file = NotificationsFile::load(path.clone());
        assert_eq!(file.settings(), NotificationSettings::default());
        let quit = NotificationSettings {
            on_close: OnClose::Quit,
        };
        assert!(file.save(quit).is_err(), "not this version's to write");
        assert_eq!(file.settings(), quit, "it holds for this run");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "on_close = \"quit\"\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
