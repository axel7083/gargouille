use std::collections::HashSet;
use std::path::Path;

use gargouille_source::{ConnectionConfig, FeedConfig};
use serde::Deserialize;

use crate::{Error, Result};

/// `sources.toml`: the connections and the feeds read through them.
///
/// ```toml
/// [[connection]]
/// id = "github"
/// kind = "github"
/// url = "https://github.com"
///
/// [[feed]]
/// id = "github-notifications"
/// connection = "github"
/// kind = "notifications"
/// ```
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcesConfig {
    /// The connections.
    #[serde(default, rename = "connection")]
    pub connections: Vec<ConnectionConfig>,
    /// The feeds.
    #[serde(default, rename = "feed")]
    pub feeds: Vec<FeedConfig>,
}

impl SourcesConfig {
    /// Parses `sources.toml` text and checks it.
    ///
    /// # Errors
    ///
    /// When the text is not valid TOML of this shape, or an id is repeated, or a feed names a
    /// connection that does not exist.
    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text).map_err(|error| Error::Config(error.to_string()))?;
        config.check()?;
        Ok(config)
    }

    /// Reads `sources.toml` at `path`; a missing file is an empty configuration.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is invalid.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Error::Config(format!("{}: {error}", path.display()))),
        }
    }

    fn check(&self) -> Result<()> {
        let mut connections = HashSet::new();
        for connection in &self.connections {
            if !connections.insert(connection.id.as_str()) {
                return Err(Error::Config(format!(
                    "connection {:?} is declared twice",
                    connection.id
                )));
            }
        }
        let mut feeds = HashSet::new();
        for feed in &self.feeds {
            if !feeds.insert(feed.id.as_str()) {
                return Err(Error::Config(format!("feed {:?} is declared twice", feed.id)));
            }
            if !connections.contains(feed.connection.as_str()) {
                return Err(Error::Config(format!(
                    "feed {:?} reads through connection {:?}, which is not declared",
                    feed.id, feed.connection
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_and_feeds_are_read() {
        let config = SourcesConfig::parse(
            r#"
            [[connection]]
            id = "github"
            kind = "github"
            url = "https://github.com"

            [[connection]]
            id = "openshift-jira"
            kind = "jira"
            url = "https://issues.redhat.com"
            auth = "none"

            [[feed]]
            id = "ocp-bugs"
            connection = "openshift-jira"
            kind = "jql"
            name = "OpenShift bugs"
            query = "project = OCPBUGS"
            "#,
        )
        .unwrap();
        assert_eq!(config.connections.len(), 2);
        assert_eq!(config.feeds[0].options["query"], "project = OCPBUGS");
    }

    #[test]
    fn a_feed_on_an_unknown_connection_is_refused() {
        let error = SourcesConfig::parse(
            r#"
            [[feed]]
            id = "notifications"
            connection = "nowhere"
            kind = "notifications"
            "#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("nowhere"), "{error}");
    }

    #[test]
    fn a_repeated_id_is_refused() {
        let connection = "[[connection]]\nid = \"github\"\nkind = \"github\"\nurl = \"https://github.com\"\n";
        assert!(SourcesConfig::parse(&format!("{connection}{connection}")).is_err());
    }

    #[test]
    fn a_missing_file_is_an_empty_configuration() {
        let config = SourcesConfig::load(Path::new("/nonexistent/gargouille/sources.toml")).unwrap();
        assert_eq!(config, SourcesConfig::default());
    }
}
