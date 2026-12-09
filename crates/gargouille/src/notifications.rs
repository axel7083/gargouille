//! `notifications.toml`, in the config directory: what Gargouille tells the user, and how it runs
//! in the background, as Settings › Notifications shows it. Read at start, written by the app when
//! the user chooses; like every file of Gargouille's, it has a required `version`
//! (docs/configuration.md).

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The version of `notifications.toml` this build reads and writes. Additive changes keep it; a
/// breaking change bumps it.
pub const NOTIFICATIONS_VERSION: u32 = 1;

/// What closing the main window does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationSettings {
    /// What closing the window does.
    pub on_close: OnClose,
    /// Its icon in the system tray, while it runs.
    pub tray: bool,
    /// Gargouille starts when the user logs in.
    pub open_at_login: bool,
    /// Started at login, it opens no window: the tray icon and notifications only.
    pub start_in_background: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            on_close: OnClose::Ask,
            tray: true,
            open_at_login: false,
            start_in_background: true,
        }
    }
}

impl NotificationSettings {
    /// Whether Gargouille asks the desktop to let it run with no window: it keeps running when the
    /// window closes, or starts at login.
    #[must_use]
    pub fn runs_in_background(&self) -> bool {
        self.keeps_running() || self.open_at_login
    }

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
    on_close: Option<OnClose>,
    tray: Option<bool>,
    open_at_login: Option<bool>,
    start_in_background: Option<bool>,
    /// Anything else (`version` included, read first): a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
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
    /// When the text is not TOML, has no `version`, `version = 0`, or a newer one than this build
    /// reads (checked first: a newer file's keys may have another shape), or keys of another shape.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), Refused> {
        let table: toml::Table =
            toml::from_str(text).map_err(|error| Refused::Invalid(format!("notifications.toml: {error}")))?;
        match table.get("version").map(toml::Value::as_integer) {
            None => {
                return Err(Refused::Invalid(format!(
                    "notifications.toml has no `version`: this build writes `version = {NOTIFICATIONS_VERSION}`"
                )));
            }
            Some(Some(version)) if version > i64::from(NOTIFICATIONS_VERSION) => {
                return Err(Refused::Newer(format!(
                    "notifications.toml is version {version}, written by a newer Gargouille; this one reads \
                     version {NOTIFICATIONS_VERSION}"
                )));
            }
            Some(Some(version)) if version >= 1 => {}
            Some(_) => {
                return Err(Refused::Invalid(
                    "notifications.toml has a `version` there is none of".to_owned(),
                ));
            }
        }
        let file: File = table
            .try_into()
            .map_err(|error| Refused::Invalid(format!("notifications.toml: {error}")))?;
        let warnings = file
            .other
            .keys()
            .filter(|key| *key != "version")
            .map(|key| format!("notifications.toml: `{key}` is unknown to this version, left out"))
            .collect();
        let defaults = Self::default();
        Ok((
            Self {
                on_close: file.on_close.unwrap_or(defaults.on_close),
                tray: file.tray.unwrap_or(defaults.tray),
                open_at_login: file.open_at_login.unwrap_or(defaults.open_at_login),
                start_in_background: file.start_in_background.unwrap_or(defaults.start_in_background),
            },
            warnings,
        ))
    }

    /// Writes these settings into `document`, leaving the rest of it (comments, keys this build
    /// does not know) as it is.
    fn apply(self, document: &mut toml_edit::DocumentMut) {
        document["version"] = toml_edit::value(i64::from(NOTIFICATIONS_VERSION));
        document["on_close"] = toml_edit::value(self.on_close.as_str());
        document["tray"] = toml_edit::value(self.tray);
        document["open_at_login"] = toml_edit::value(self.open_at_login);
        document["start_in_background"] = toml_edit::value(self.start_in_background);
    }

    /// The text of a new `notifications.toml` for these settings.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let mut document = toml_edit::DocumentMut::new();
        self.apply(&mut document);
        document.to_string()
    }
}

impl OnClose {
    /// As `notifications.toml` writes it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::KeepRunning => "keep-running",
            Self::Quit => "quit",
        }
    }
}

/// `notifications.toml` at its path: what it says, what this run wants, and whether this build
/// may write it.
#[derive(Debug, Clone)]
pub struct NotificationsFile {
    path: PathBuf,
    /// The file as read, edited in place: the user's comments and the keys of newer versions stay.
    document: toml_edit::DocumentMut,
    /// What is on disk.
    saved: NotificationSettings,
    /// What holds for this run: what is on disk, or a change not written yet.
    wanted: NotificationSettings,
    /// False when a newer Gargouille wrote it, it is not valid, or it could not be read: this one
    /// leaves the user's file as it is and goes on with the defaults.
    writable: bool,
}

impl NotificationsFile {
    /// Reads `path`. A missing file is the defaults. A file this build refuses or cannot read is
    /// the defaults too, logged, and never written over: it is the user's.
    #[must_use]
    pub fn load(path: PathBuf) -> Self {
        let (saved, document, writable) = match std::fs::read_to_string(&path) {
            Ok(text) => match (
                NotificationSettings::parse(&text),
                text.parse::<toml_edit::DocumentMut>(),
            ) {
                (Ok((settings, warnings)), Ok(document)) => {
                    for warning in warnings {
                        tracing::warn!("{warning}");
                    }
                    (settings, document, true)
                }
                (Err(Refused::Invalid(why) | Refused::Newer(why)), _) => {
                    tracing::warn!("{why}; Gargouille goes on with the defaults and leaves the file as it is");
                    (NotificationSettings::default(), toml_edit::DocumentMut::new(), false)
                }
                (Ok(_), Err(error)) => {
                    tracing::warn!(
                        "notifications.toml: {error}; Gargouille goes on with the defaults and leaves the file as it is"
                    );
                    (NotificationSettings::default(), toml_edit::DocumentMut::new(), false)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (NotificationSettings::default(), toml_edit::DocumentMut::new(), true)
            }
            Err(error) => {
                tracing::warn!(
                    "cannot read {}: {error}; Gargouille goes on with the defaults and leaves the file as it is",
                    path.display()
                );
                (NotificationSettings::default(), toml_edit::DocumentMut::new(), false)
            }
        };
        Self {
            path,
            document,
            saved,
            wanted: saved,
            writable,
        }
    }

    /// What holds for this run.
    #[must_use]
    pub fn settings(&self) -> NotificationSettings {
        self.wanted
    }

    /// Holds `settings` for this run, and writes them when they differ from what is on disk,
    /// editing the file in place. They count as saved only once written: a failed write is tried
    /// again on the next save. A file this build may not write is left as it is, and that is the
    /// error.
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or may not be.
    pub fn save(&mut self, settings: NotificationSettings) -> std::io::Result<()> {
        self.wanted = settings;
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
        assert!(defaults.tray, "the tray icon shows unless turned off");
        assert!(!defaults.open_at_login, "opt-in");
        assert!(defaults.start_in_background, "at login, no window unless asked");
        let quits = NotificationSettings {
            on_close: OnClose::Quit,
            ..defaults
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
            tray: false,
            open_at_login: true,
            start_in_background: false,
        };
        let written = changed.to_toml();
        assert!(written.starts_with("version = 1\n"), "{written}");
        assert_eq!(NotificationSettings::parse(&written).unwrap().0, changed);
    }

    #[test]
    fn a_newer_version_is_refused_as_newer_whatever_its_keys_say() {
        assert!(matches!(
            NotificationSettings::parse("version = 2\non_close = { when = \"later\" }\n"),
            Err(Refused::Newer(_))
        ));
    }

    /// A file in its own directory, removed with it.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gargouille-notifications-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("notifications.toml")
    }

    #[test]
    fn a_change_keeps_the_users_comments_and_the_keys_it_does_not_know() {
        let path = scratch("keep");
        std::fs::write(&path, "# Mine.\nversion = 1\nsound = true # a newer key\n").unwrap();
        let mut file = NotificationsFile::load(path.clone());
        let quit = NotificationSettings {
            on_close: OnClose::Quit,
            ..NotificationSettings::default()
        };
        file.save(quit).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# Mine.\nversion = 1\n"), "{written}");
        assert!(written.contains("sound = true # a newer key"), "{written}");
        assert!(written.contains("on_close = \"quit\""), "{written}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let path = scratch("retry")
            .parent()
            .unwrap()
            .join("config")
            .join("notifications.toml");
        let mut file = NotificationsFile::load(path.clone());
        // Its directory cannot be made for now: a file is in the way.
        std::fs::write(path.parent().unwrap(), "").unwrap();
        let quit = NotificationSettings {
            on_close: OnClose::Quit,
            ..NotificationSettings::default()
        };
        assert!(file.save(quit).is_err());
        assert_eq!(file.settings(), quit, "it holds for this run");
        std::fs::remove_file(path.parent().unwrap()).unwrap();
        file.save(quit).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("on_close = \"quit\""));
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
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
            ..NotificationSettings::default()
        };
        assert!(file.save(quit).is_err(), "not this version's to write");
        assert_eq!(file.settings(), quit, "it holds for this run");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "on_close = \"quit\"\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
