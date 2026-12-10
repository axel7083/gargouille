//! `sources.toml` as written, changed in place by the settings: what the user wrote by hand
//! (comments, order, spacing) stays.

use std::path::{Path, PathBuf};

use gargouille_source::{Auth, ConnectionConfig};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::config::SOURCES_VERSION;
use crate::{Error, Result, SourcesConfig};

/// A connection to add.
#[derive(Debug, Clone, PartialEq)]
pub struct NewConnection {
    /// Its id: names it in `sources.toml` and the keychain.
    pub id: String,
    /// Its kind: `github`, `gitlab`, `jira`.
    pub kind: String,
    /// The site: `https://github.com`.
    pub url: String,
    /// With a token, or public data only.
    pub auth: Auth,
    /// The kind's own settings (`email` for Jira Cloud).
    pub options: Vec<(String, String)>,
}

impl NewConnection {
    /// The connection as a source reads it, before it is written: to test it
    /// ([`crate::Engine::test_connection`]).
    #[must_use]
    pub fn config(&self) -> ConnectionConfig {
        ConnectionConfig {
            id: self.id.clone(),
            kind: self.kind.clone(),
            url: self.url.clone(),
            auth: self.auth,
            hidden_views: Vec::new(),
            options: self
                .options
                .iter()
                .map(|(option, value)| (option.clone(), serde_json::Value::String(value.clone())))
                .collect(),
        }
    }
}

/// A feed to add.
#[derive(Debug, Clone, PartialEq)]
pub struct NewFeed {
    /// Its id.
    pub id: String,
    /// The connection it reads through.
    pub connection: String,
    /// Its kind: `notifications`, `jql`, `board`…
    pub kind: String,
    /// What the user calls it.
    pub name: Option<String>,
    /// The kind's own settings (`query`, `board`…). A value of digits is written as a number.
    pub options: Vec<(String, String)>,
}

/// `sources.toml`, open for changes.
#[derive(Debug, Clone)]
pub struct SourcesFile {
    path: PathBuf,
    document: DocumentMut,
}

impl SourcesFile {
    /// Opens `path`; a missing file is a new one, with its version.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or is not a valid `sources.toml`: it is not changed blindly.
    pub fn open(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => {
                SourcesConfig::parse(&text)?;
                text
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => format!("version = {SOURCES_VERSION}\n"),
            Err(error) => return Err(Error::Config(format!("{}: {error}", path.display()))),
        };
        let document = text
            .parse::<DocumentMut>()
            .map_err(|error| Error::Config(error.to_string()))?;
        Ok(Self {
            path: path.to_owned(),
            document,
        })
    }

    /// What the file says now, checked.
    ///
    /// # Errors
    ///
    /// When the changes made it invalid.
    pub fn config(&self) -> Result<SourcesConfig> {
        SourcesConfig::parse(&self.document.to_string())
    }

    /// Adds `connection`.
    ///
    /// # Errors
    ///
    /// When its id is taken, or the file would not load with it.
    pub fn add_connection(&mut self, connection: &NewConnection) -> Result<()> {
        let mut table = Table::new();
        table.insert("id", value(&connection.id));
        table.insert("kind", value(&connection.kind));
        table.insert("url", value(&connection.url));
        if connection.auth == Auth::None {
            table.insert("auth", value("none"));
        }
        for (name, option) in &connection.options {
            table.insert(name, option_value(option));
        }
        self.push("connection", table)
    }

    /// Adds `feed`.
    ///
    /// # Errors
    ///
    /// When its id is taken, its connection unknown, or the file would not load with it.
    pub fn add_feed(&mut self, feed: &NewFeed) -> Result<()> {
        let mut table = Table::new();
        table.insert("id", value(&feed.id));
        table.insert("connection", value(&feed.connection));
        table.insert("kind", value(&feed.kind));
        if let Some(name) = &feed.name {
            table.insert("name", value(name));
        }
        for (name, option) in &feed.options {
            table.insert(name, option_value(option));
        }
        self.push("feed", table)
    }

    /// Removes connection `id` and the feeds that read through it.
    ///
    /// # Errors
    ///
    /// When there is no such connection.
    pub fn remove_connection(&mut self, id: &str) -> Result<()> {
        if !Self::remove(&mut self.document, "connection", "id", id) {
            return Err(Error::Config(format!("no connection {id:?}")));
        }
        while Self::remove(&mut self.document, "feed", "connection", id) {}
        Ok(())
    }

    /// Removes feed `id`.
    ///
    /// # Errors
    ///
    /// When there is no such feed.
    pub fn remove_feed(&mut self, id: &str) -> Result<()> {
        if Self::remove(&mut self.document, "feed", "id", id) {
            Ok(())
        } else {
            Err(Error::Config(format!("no feed {id:?}")))
        }
    }

    /// Hides connection `connection`'s default view `view` ([`gargouille_source::DefaultView`]),
    /// or shows it again: its `hidden_views` lists it, once, or no longer.
    ///
    /// # Errors
    ///
    /// When there is no such connection, or its `hidden_views` is not a list.
    pub fn set_view_hidden(&mut self, connection: &str, view: &str, hidden: bool) -> Result<()> {
        let Some(Item::ArrayOfTables(tables)) = self.document.get_mut("connection") else {
            return Err(Error::Config(format!("no connection {connection:?}")));
        };
        let Some(table) = tables
            .iter_mut()
            .find(|table| table.get("id").and_then(Item::as_str) == Some(connection))
        else {
            return Err(Error::Config(format!("no connection {connection:?}")));
        };
        let list = table
            .entry("hidden_views")
            .or_insert_with(|| value(toml_edit::Array::new()))
            .as_array_mut()
            .ok_or_else(|| Error::Config(format!("connection {connection:?}: `hidden_views` is not a list")))?;
        let at = list.iter().position(|hidden| hidden.as_str() == Some(view));
        match (hidden, at) {
            (true, None) => list.push(view),
            (false, Some(at)) => {
                list.remove(at);
            }
            _ => {}
        }
        if list.is_empty() {
            table.remove("hidden_views");
        }
        Ok(())
    }

    /// Writes the file: checked first, then replaced in one step (a crash leaves the old one).
    ///
    /// # Errors
    ///
    /// When the content is invalid, or the file cannot be written.
    pub fn save(&self) -> Result<()> {
        let text = self.document.to_string();
        SourcesConfig::parse(&text)?;
        let write = |error: std::io::Error| Error::Config(format!("{}: {error}", self.path.display()));
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(write)?;
        }
        let temporary = self.path.with_extension("toml.new");
        std::fs::write(&temporary, text).map_err(write)?;
        std::fs::rename(&temporary, &self.path).map_err(write)
    }

    /// Appends `table` to the array of tables `name`, if the result still loads.
    fn push(&mut self, name: &str, table: Table) -> Result<()> {
        let mut changed = self.document.clone();
        match changed.get_mut(name) {
            Some(Item::ArrayOfTables(tables)) => tables.push(table),
            Some(_) => return Err(Error::Config(format!("`{name}` is not a list of tables"))),
            None => {
                let mut tables = ArrayOfTables::new();
                tables.push(table);
                changed.insert(name, Item::ArrayOfTables(tables));
            }
        }
        SourcesConfig::parse(&changed.to_string())?;
        self.document = changed;
        Ok(())
    }

    /// Removes the first table of `name` whose `key` is `id`; whether there was one.
    fn remove(document: &mut DocumentMut, name: &str, key: &str, id: &str) -> bool {
        let Some(Item::ArrayOfTables(tables)) = document.get_mut(name) else {
            return false;
        };
        let Some(index) = tables
            .iter()
            .position(|table| table.get(key).and_then(Item::as_str) == Some(id))
        else {
            return false;
        };
        tables.remove(index);
        true
    }
}

/// A setting as TOML: digits as a number (ids, counts), anything else as a string.
fn option_value(option: &str) -> Item {
    match option.parse::<i64>() {
        Ok(number) if !option.starts_with('0') || option == "0" => value(number),
        _ => value(option),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "gargouille-sources-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn github() -> NewConnection {
        NewConnection {
            id: "github".into(),
            kind: "github".into(),
            url: "https://github.com".into(),
            auth: Auth::Token,
            options: Vec::new(),
        }
    }

    #[test]
    fn a_new_file_starts_with_its_version_and_takes_connections_and_feeds() {
        let dir = TempDir::new();
        let path = dir.0.join("config").join("sources.toml");
        let mut file = SourcesFile::open(&path).unwrap();
        file.add_connection(&github()).unwrap();
        file.add_feed(&NewFeed {
            id: "board".into(),
            connection: "github".into(),
            kind: "project".into(),
            name: Some("Roadmap".into()),
            options: vec![("owner".into(), "acme".into()), ("number".into(), "7".into())],
        })
        .unwrap();
        file.save().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        let config = SourcesConfig::load(&path).unwrap();
        assert_eq!(config.connections[0].id, "github");
        assert_eq!(config.feeds[0].options["number"], 7, "digits are a number");
        assert_eq!(config.feeds[0].options["owner"], "acme");
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let dir = TempDir::new();
        let path = dir.0.join("sources.toml");
        let written = "version = 1\n\n# Work, the self-hosted one.\n[[connection]]\nid = \"work\"   # short\nkind = \"gitlab\"\nurl = \"https://gitlab.example.com\"\n";
        std::fs::write(&path, written).unwrap();

        let mut file = SourcesFile::open(&path).unwrap();
        file.add_connection(&github()).unwrap();
        file.save().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(written), "{text}");
        assert!(text.contains("id = \"github\""));
    }

    #[test]
    fn a_change_that_would_not_load_is_refused_and_nothing_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("sources.toml");
        let mut file = SourcesFile::open(&path).unwrap();
        file.add_connection(&github()).unwrap();

        assert!(file.add_connection(&github()).is_err(), "the id is taken");
        let orphan = NewFeed {
            id: "x".into(),
            connection: "nowhere".into(),
            kind: "notifications".into(),
            name: None,
            options: Vec::new(),
        };
        assert!(file.add_feed(&orphan).is_err(), "no such connection");
        assert_eq!(file.config().unwrap().connections.len(), 1);
        assert_eq!(file.config().unwrap().feeds.len(), 0);
    }

    #[test]
    fn removing_a_connection_removes_its_feeds() {
        let dir = TempDir::new();
        let mut file = SourcesFile::open(&dir.0.join("sources.toml")).unwrap();
        file.add_connection(&github()).unwrap();
        for id in ["a", "b"] {
            file.add_feed(&NewFeed {
                id: id.into(),
                connection: "github".into(),
                kind: "notifications".into(),
                name: None,
                options: Vec::new(),
            })
            .unwrap();
        }
        file.remove_feed("a").unwrap();
        assert_eq!(file.config().unwrap().feeds.len(), 1);
        file.remove_connection("github").unwrap();
        let config = file.config().unwrap();
        assert!(config.connections.is_empty() && config.feeds.is_empty());
        assert!(file.remove_connection("github").is_err());
    }

    #[test]
    fn an_invalid_file_is_not_opened_for_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("sources.toml");
        std::fs::write(&path, "[[connection]]\nid = \"x\"\n").unwrap();
        assert!(SourcesFile::open(&path).is_err());
    }

    #[test]
    fn a_default_view_is_hidden_and_shown_again() {
        let dir = TempDir::new();
        let path = dir.0.join("sources.toml");
        let mut file = SourcesFile::open(&path).unwrap();
        file.add_connection(&github()).unwrap();
        file.set_view_hidden("github", "review_requested", true).unwrap();
        file.set_view_hidden("github", "review_requested", true).unwrap();
        file.set_view_hidden("github", "assigned_issues", true).unwrap();
        file.save().unwrap();
        let hidden = || SourcesConfig::load(&path).unwrap().connections[0].hidden_views.clone();
        assert_eq!(hidden(), ["review_requested", "assigned_issues"], "once each");

        let mut file = SourcesFile::open(&path).unwrap();
        file.set_view_hidden("github", "review_requested", false).unwrap();
        file.save().unwrap();
        assert_eq!(hidden(), ["assigned_issues"]);
        assert!(
            file.set_view_hidden("nope", "mine", true).is_err(),
            "no such connection"
        );
    }
}
