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

    /// Adds `agent`, or replaces the file's agent with its id where it is (its comments stay, and
    /// so do its `provider`, which [`AgentsFile::set_provider`] changes, and its `system_prompt`). An id of a built-in agent
    /// replaces that one.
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
                        for kept in ["provider", "system_prompt"] {
                            if let Some(item) = existing.get(kept) {
                                table.insert(kept, item.clone());
                            }
                        }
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

    /// Agent `id` reaches its model through provider `provider` (of `providers.toml`); `None`:
    /// through its own sign-in. A built-in agent the file does not have is written to it whole,
    /// with the provider; one back to its own sign-in that is then the same as the built-in one is
    /// taken out of the file, so that the built-in one comes back.
    ///
    /// # Errors
    ///
    /// When there is no such agent, or `provider` cannot be a provider's id.
    pub fn set_provider(&mut self, id: &str, provider: Option<&str>) -> Result<()> {
        if let Some(provider) = provider
            && !gargouille_llm::valid_id(provider)
        {
            return Err(Error::Config(format!(
                "agents.toml: provider {provider:?} is not a provider's id (letters, digits, `-`, `_` and `.`)"
            )));
        }
        // On a copy, taken whole once every step succeeded: a refusal changes nothing.
        let mut changed = self.clone();
        changed.provider_in_place(id, provider)?;
        *self = changed;
        Ok(())
    }

    /// [`AgentsFile::set_provider`], step by step: a step refused may leave earlier ones done.
    fn provider_in_place(&mut self, id: &str, provider: Option<&str>) -> Result<()> {
        let config = self.config()?;
        let agent = config
            .agent(id)
            .ok_or_else(|| Error::Config(format!("agents.toml has no agent {id:?}")))?;
        let builtin = AgentsConfig::default();
        let builtin = builtin.agent(id);
        let mut changed = self.document.clone();
        let index = match changed.get("agent") {
            Some(Item::ArrayOfTables(tables)) => tables
                .iter()
                .position(|table| table.get("id").and_then(Item::as_str) == Some(id)),
            Some(_) => return Err(Error::Config("`agent` is not a list of tables".to_owned())),
            None => None,
        };
        let Some(index) = index else {
            if provider.is_none() {
                return Ok(());
            }
            // A built-in one: written whole, as it is.
            self.set_agent(&NewAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                command: agent.command.clone(),
                args: agent.args.clone(),
                env: agent
                    .env
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
            })?;
            return self.provider_in_place(id, provider);
        };
        let Some(Item::ArrayOfTables(tables)) = changed.get_mut("agent") else {
            unreachable!("found above");
        };
        let table = tables.get_mut(index).unwrap_or_else(|| unreachable!("found above"));
        if let Some(provider) = provider {
            table.insert("provider", value(provider));
            return self.replace(changed);
        }
        table.remove("provider");
        let same = builtin.is_some_and(|builtin| {
            builtin.name == agent.name
                && builtin.command == agent.command
                && builtin.args == agent.args
                && builtin.env == agent.env
                && builtin.system_prompt == agent.system_prompt
        });
        if same {
            tables.remove(index);
            if tables.is_empty() {
                changed.remove("agent");
            }
        }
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
    fn an_agents_system_prompt_is_kept_when_it_changes_and_keeps_a_built_in_one_written() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        std::fs::write(
            &path,
            "version = 1\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\ncommand = \"/opt/mine/agent\"\nsystem_prompt = \"Be brief.\"\n\n[[agent]]\nid = \"claude\"\nname = \"Claude\"\ncommand = \"claude-agent-acp\"\nenv = { CLAUDE_CODE_ENABLE_TODO_TOOLS = \"1\" }\nsystem_prompt = \"Answer in French.\"\nprovider = \"company\"\n",
        )
        .unwrap();
        let mut file = AgentsFile::open(&path).unwrap();
        file.set_agent(&NewAgent {
            name: "Mine, renamed".into(),
            ..mine()
        })
        .unwrap();
        // Back to its own sign-in, the built-in agent stays written: it has a system prompt.
        file.set_provider("claude", None).unwrap();
        let config = file.config().unwrap();
        assert_eq!(
            config.agent("mine").unwrap().system_prompt.as_deref(),
            Some("Be brief.")
        );
        let claude = config.agent("claude").unwrap();
        assert_eq!(
            (claude.provider.as_deref(), claude.system_prompt.as_deref()),
            (None, Some("Answer in French."))
        );
    }

    #[test]
    fn an_agents_provider_is_set_and_taken_off_and_kept_when_the_agent_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        let mut file = AgentsFile::open(&path).unwrap();
        file.set_agent(&mine()).unwrap();
        file.set_provider("mine", Some("company")).unwrap();
        assert_eq!(
            file.config().unwrap().agent("mine").unwrap().provider.as_deref(),
            Some("company")
        );

        file.set_agent(&NewAgent {
            name: "Mine, renamed".into(),
            ..mine()
        })
        .unwrap();
        let config = file.config().unwrap();
        let agent = config.agent("mine").unwrap();
        assert_eq!(
            (agent.name.as_str(), agent.provider.as_deref()),
            ("Mine, renamed", Some("company"))
        );

        file.set_provider("mine", None).unwrap();
        assert_eq!(file.config().unwrap().agent("mine").unwrap().provider, None);
        assert!(file.set_provider("nobody", Some("company")).is_err());
        assert!(file.set_provider("mine", Some("not/an id")).is_err());
    }

    #[test]
    fn a_built_in_agents_provider_writes_it_whole_and_its_own_sign_in_brings_it_back() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        let mut file = AgentsFile::open(&path).unwrap();
        file.set_provider("claude", Some("company")).unwrap();
        file.save().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        let config = AgentsConfig::load(&path).unwrap();
        let claude = config.agent("claude").unwrap();
        let builtin = AgentsConfig::default();
        let builtin = builtin.agent("claude").unwrap();
        assert_eq!(claude.provider.as_deref(), Some("company"));
        assert_eq!(
            (&claude.command, &claude.env, claude.built_in),
            (&builtin.command, &builtin.env, true)
        );

        file.set_provider("claude", None).unwrap();
        file.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "version = 1\n");
        assert_eq!(AgentsConfig::load(&path).unwrap(), AgentsConfig::default());
        file.set_provider("codex", None).unwrap();
        assert_eq!(file.config().unwrap(), AgentsConfig::default(), "nothing to take off");
    }

    #[test]
    fn a_provider_refused_leaves_the_file_as_it_was() {
        let dir = TempDir::new();
        let mut file = AgentsFile::open(&dir.0.join("agents.toml")).unwrap();
        let before = file.document.to_string();

        assert!(file.set_provider("claude", Some("not/an id")).is_err());

        assert_eq!(file.document.to_string(), before, "the built-in agent is not written");
        assert_eq!(file.config().unwrap(), AgentsConfig::default());
    }

    #[test]
    fn an_invalid_file_is_not_opened_for_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("agents.toml");
        std::fs::write(&path, "[[agent]]\nid = \"x\"\n").unwrap();
        assert!(AgentsFile::open(&path).is_err());
    }
}
