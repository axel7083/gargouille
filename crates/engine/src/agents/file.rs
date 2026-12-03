//! `agents.toml` as written, changed in place: what the user wrote by hand (comments, order,
//! spacing) stays.

use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};

use super::config::{AGENTS_VERSION, AgentsConfig};
use crate::{Error, Result};

/// An agent to add, or to replace the one with its id (a built-in one included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgent {
    /// Its id.
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// Its program: a name looked up on `PATH`, or a path.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Environment variables added to the app's.
    pub env: Vec<(String, String)>,
}

/// `agents.toml`, open for changes.
#[derive(Debug, Clone)]
pub struct AgentsFile {
    path: PathBuf,
    document: DocumentMut,
}

impl AgentsFile {
    /// Opens `path`; a missing file is a new one, with its version.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or is not a valid `agents.toml`: it is not changed blindly.
    pub fn open(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => {
                AgentsConfig::parse(&text)?;
                text
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => format!("version = {AGENTS_VERSION}\n"),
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

    /// What the file says now, with Gargouille's agents, checked.
    ///
    /// # Errors
    ///
    /// When the changes made it invalid.
    pub fn config(&self) -> Result<AgentsConfig> {
        AgentsConfig::parse(&self.document.to_string())
    }

    /// Adds `agent`, or replaces the file's agent with its id where it is (its comments stay). An
    /// id of a built-in agent replaces that one.
    ///
    /// # Errors
    ///
    /// When the file would not load with it.
    pub fn set_agent(&mut self, agent: &NewAgent) -> Result<()> {
        let mut table = Table::new();
        table.insert("id", value(&agent.id));
        table.insert("name", value(&agent.name));
        table.insert("command", value(&agent.command));
        if !agent.args.is_empty() {
            table.insert("args", value(agent.args.iter().collect::<Array>()));
        }
        if !agent.env.is_empty() {
            let mut env = InlineTable::new();
            for (name, variable) in &agent.env {
                env.insert(name, variable.into());
            }
            table.insert("env", value(env));
        }
        let mut changed = self.document.clone();
        match changed.get_mut("agent") {
            Some(Item::ArrayOfTables(tables)) => {
                let index = tables
                    .iter()
                    .position(|existing| existing.get("id").and_then(Item::as_str) == Some(agent.id.as_str()));
                match index.and_then(|index| tables.get_mut(index)) {
                    Some(existing) => {
                        let decor = existing.decor().clone();
                        *existing = table;
                        *existing.decor_mut() = decor;
                    }
                    None => tables.push(table),
                }
            }
            Some(_) => return Err(Error::Config("`agent` is not a list of tables".to_owned())),
            None => {
                let mut tables = ArrayOfTables::new();
                tables.push(table);
                changed.insert("agent", Item::ArrayOfTables(tables));
            }
        }
        self.replace(changed)
    }

    /// Removes the file's agent `id`: a built-in one it replaced comes back.
    ///
    /// # Errors
    ///
    /// When the file has no such agent (a built-in one cannot be removed), or would not load
    /// without it (it is the default).
    pub fn remove_agent(&mut self, id: &str) -> Result<()> {
        let mut changed = self.document.clone();
        let Some(Item::ArrayOfTables(tables)) = changed.get_mut("agent") else {
            return Err(Error::Config(format!("agents.toml has no agent {id:?}")));
        };
        let Some(index) = tables
            .iter()
            .position(|table| table.get("id").and_then(Item::as_str) == Some(id))
        else {
            return Err(Error::Config(format!("agents.toml has no agent {id:?}")));
        };
        tables.remove(index);
        self.replace(changed)
    }

    /// Makes `id` the default agent; `None`: no default.
    ///
    /// # Errors
    ///
    /// When there is no such agent.
    pub fn set_default(&mut self, id: Option<&str>) -> Result<()> {
        let mut changed = self.document.clone();
        match id {
            Some(id) => changed["default"] = value(id),
            None => {
                changed.remove("default");
            }
        }
        self.replace(changed)
    }

    /// Writes the file: checked first, then replaced in one step (a crash leaves the old one).
    ///
    /// # Errors
    ///
    /// When the content is invalid, or the file cannot be written.
    pub fn save(&self) -> Result<()> {
        let text = self.document.to_string();
        AgentsConfig::parse(&text)?;
        let write = |error: std::io::Error| Error::Config(format!("{}: {error}", self.path.display()));
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(write)?;
        }
        let temporary = self.path.with_extension("toml.new");
        std::fs::write(&temporary, text).map_err(write)?;
        std::fs::rename(&temporary, &self.path).map_err(write)
    }

    /// Takes `changed` if it still loads.
    fn replace(&mut self, changed: DocumentMut) -> Result<()> {
        AgentsConfig::parse(&changed.to_string())?;
        self.document = changed;
        Ok(())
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
                "gargouille-agents-{}-{}",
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

    fn mine() -> NewAgent {
        NewAgent {
            id: "mine".into(),
            name: "Mine".into(),
            command: "/opt/mine/agent".into(),
            args: vec!["--acp".into()],
            env: vec![("MINE".into(), "yes".into())],
        }
    }

    #[test]
    fn a_new_file_starts_with_its_version_and_takes_agents_and_a_default() {
        let dir = TempDir::new();
        let path = dir.0.join("config").join("agents.toml");
        let mut file = AgentsFile::open(&path).unwrap();
        file.set_agent(&mine()).unwrap();
        file.set_default(Some("mine")).unwrap();
        file.save().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        let config = AgentsConfig::load(&path).unwrap();
        assert_eq!(config.default.as_deref(), Some("mine"));
        let agent = config.agent("mine").unwrap();
        assert_eq!(
            (agent.args.as_slice(), agent.env["MINE"].as_str()),
            (&["--acp".to_owned()][..], "yes")
        );

        file.set_default(None).unwrap();
        assert_eq!(file.config().unwrap().default, None);
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        let written = "# My agents.\nversion = 1\n\n# The one I use.\n[[agent]]\nid = \"mine\"   # short\nname = \"Old\"\ncommand = \"old\"\n";
        std::fs::write(&path, written).unwrap();

        let mut file = AgentsFile::open(&path).unwrap();
        file.set_agent(&NewAgent {
            id: "other".into(),
            name: "Other".into(),
            command: "other".into(),
            args: Vec::new(),
            env: Vec::new(),
        })
        .unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(written), "{text}");

        file.set_agent(&mine()).unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("# My agents.\nversion = 1\n\n# The one I use.\n[[agent]]\nid = \"mine\""),
            "{text}"
        );
        assert!(!text.contains("Old"), "{text}");
        let config = AgentsConfig::load(&path).unwrap();
        assert_eq!(config.agent("mine").unwrap().command, "/opt/mine/agent");
        assert_eq!(config.agent("other").unwrap().command, "other");
    }

    #[test]
    fn a_built_in_agent_is_replaced_and_comes_back_when_removed() {
        let dir = TempDir::new();
        let mut file = AgentsFile::open(&dir.0.join("agents.toml")).unwrap();
        file.set_agent(&NewAgent {
            id: "codex".into(),
            name: "Codex, mine".into(),
            command: "/opt/codex-acp".into(),
            args: Vec::new(),
            env: Vec::new(),
        })
        .unwrap();
        assert_eq!(file.config().unwrap().agent("codex").unwrap().command, "/opt/codex-acp");

        file.remove_agent("codex").unwrap();
        assert_eq!(file.config().unwrap().agent("codex").unwrap().command, "codex-acp");
        assert!(file.remove_agent("codex").is_err(), "built in, not in the file");
    }

    #[test]
    fn a_change_that_would_not_load_is_refused_and_nothing_changes() {
        let dir = TempDir::new();
        let mut file = AgentsFile::open(&dir.0.join("agents.toml")).unwrap();
        file.set_agent(&mine()).unwrap();
        file.set_default(Some("mine")).unwrap();

        assert!(file.set_default(Some("nobody")).is_err());
        assert!(file.remove_agent("mine").is_err(), "it is the default");
        let empty = NewAgent {
            command: String::new(),
            ..mine()
        };
        assert!(file.set_agent(&empty).is_err());
        let config = file.config().unwrap();
        assert_eq!(config.default.as_deref(), Some("mine"));
        assert_eq!(config.agent("mine").unwrap().command, "/opt/mine/agent");
    }

    #[test]
    fn an_invalid_file_is_not_opened_for_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        std::fs::write(&path, "[[agent]]\nid = \"x\"\n").unwrap();
        assert!(AgentsFile::open(&path).is_err());
    }
}
