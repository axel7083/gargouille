//! `agents.toml`: the coding agents a session can start with. Gargouille's own come first, as
//! data (`defaults.toml`); the user's file adds agents and replaces one of them by its id.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::Deserialize;

use crate::{Error, Result};

/// The version of `agents.toml` this build reads and writes. Additive changes keep it; a breaking
/// change bumps it.
pub const AGENTS_VERSION: u32 = 1;

/// The agents that come with Gargouille.
const DEFAULTS: &str = include_str!("defaults.toml");

/// The agents: Gargouille's own, then the user's (`agents.toml`).
///
/// ```toml
/// version = 1
/// default = "claude"
///
/// [[agent]]
/// id = "claude"
/// name = "Claude"
/// command = "claude-agent-acp"
/// args = []
/// env = { CLAUDE_CODE_ENABLE_TODO_TOOLS = "1" }
/// provider = "company"   # optional: reaches its model through this provider of providers.toml
/// system_prompt = "Answer in French."  # optional: instructions for every session it starts
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsConfig {
    /// Every agent, built-in ones first, in their order; an agent of the user's with a built-in
    /// one's id replaces it in place.
    pub agents: Vec<AgentConfig>,
    /// The agent a session starts with when none is chosen.
    pub default: Option<String>,
    /// What looks wrong but does not stop it from loading: keys this build does not know.
    pub warnings: Vec<String>,
}

/// One agent: a program speaking ACP on its standard input and output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentConfig {
    /// Its id.
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// Its program: a name looked up on `PATH`, or a path.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// Environment variables added to the app's.
    pub env: BTreeMap<String, String>,
    /// It comes with Gargouille (the user's file may replace it).
    pub built_in: bool,
    /// The provider of `providers.toml` it reaches its model through, set on it each time it
    /// starts; `None`: its own sign-in. An optional key added to version 1 (additive: a file
    /// without it is as before, and an older build reading one with it warns and leaves it out).
    pub provider: Option<String>,
    /// Instructions Gargouille gives each of its sessions, unless a session is started with its
    /// own: ACP's `systemPrompt` when the agent takes one, else before the text of the session's
    /// first prompt. `None` (or blank): none. An optional key added to version 1, as `provider`.
    pub system_prompt: Option<String>,
}

/// The file as written.
#[derive(Deserialize)]
struct File {
    version: Option<u32>,
    default: Option<String>,
    #[serde(default, rename = "agent")]
    agents: Vec<Entry>,
    /// Anything else: a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    provider: Option<String>,
    system_prompt: Option<String>,
    #[serde(flatten)]
    other: toml::Table,
}

impl Default for AgentsConfig {
    /// Gargouille's own agents.
    fn default() -> Self {
        Self::builtin().unwrap_or_else(|error| unreachable!("defaults.toml is checked by the tests: {error}"))
    }
}

impl AgentsConfig {
    /// Parses `agents.toml` text and checks it: Gargouille's agents, with the user's.
    ///
    /// # Errors
    ///
    /// When the text is not valid TOML of this shape, has no `version` or a newer one than this
    /// build reads, repeats an id, leaves a name or a command empty, or names a default agent that
    /// does not exist.
    pub fn parse(text: &str) -> Result<Self> {
        let mut config = Self::builtin()?;
        let user = read("agents.toml", text)?;
        config.warnings = user.warnings;
        for agent in user.agents {
            match config.agents.iter_mut().find(|known| known.id == agent.id) {
                Some(built_in) => {
                    *built_in = AgentConfig {
                        built_in: true,
                        ..agent
                    }
                }
                None => config.agents.push(agent),
            }
        }
        if user.default.is_some() {
            config.default = user.default;
        }
        if let Some(default) = &config.default
            && !config.agents.iter().any(|agent| &agent.id == default)
        {
            return Err(Error::Config(format!(
                "agents.toml: the default agent {default:?} is not declared"
            )));
        }
        Ok(config)
    }

    /// Reads `agents.toml` at `path`; a missing file is Gargouille's agents only.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is invalid.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::builtin(),
            Err(error) => Err(Error::Config(format!("{}: {error}", path.display()))),
        }
    }

    /// The agent `id`.
    #[must_use]
    pub fn agent(&self, id: &str) -> Option<&AgentConfig> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    fn builtin() -> Result<Self> {
        let mut config = read("defaults.toml", DEFAULTS)?;
        for agent in &mut config.agents {
            agent.built_in = true;
        }
        Ok(config)
    }
}

/// One file, `name`, on its own.
fn read(name: &str, text: &str) -> Result<AgentsConfig> {
    let file: File = toml::from_str(text).map_err(|error| Error::Config(format!("{name}: {error}")))?;
    match file.version {
        None => {
            return Err(Error::Config(format!(
                "{name} has no `version`: add `version = {AGENTS_VERSION}` at the top"
            )));
        }
        Some(version) if version > AGENTS_VERSION => {
            return Err(Error::Config(format!(
                "{name} is version {version}, written by a newer Gargouille; this one reads version \
                 {AGENTS_VERSION}: update it"
            )));
        }
        Some(0) => return Err(Error::Config(format!("{name} has `version = 0`: there is none"))),
        Some(_) => {}
    }
    let mut warnings: Vec<String> = file
        .other
        .keys()
        .map(|key| format!("{name}: `{key}` is unknown to this version, left out"))
        .collect();
    let mut ids = HashSet::new();
    let mut agents = Vec::new();
    for entry in file.agents {
        if !ids.insert(entry.id.clone()) {
            return Err(Error::Config(format!("{name}: agent {:?} is declared twice", entry.id)));
        }
        for (what, value) in [("id", &entry.id), ("name", &entry.name), ("command", &entry.command)] {
            if value.trim().is_empty() {
                return Err(Error::Config(format!(
                    "{name}: agent {:?} has an empty {what}",
                    entry.id
                )));
            }
        }
        if let Some(provider) = &entry.provider
            && !gargouille_llm::valid_id(provider)
        {
            return Err(Error::Config(format!(
                "{name}: agent {:?}: provider {provider:?} is not a provider's id (letters, digits, `-`, `_` and `.`)",
                entry.id
            )));
        }
        warnings.extend(entry.other.keys().map(|key| {
            format!(
                "{name}: agent {:?}: `{key}` is unknown to this version, left out",
                entry.id
            )
        }));
        agents.push(AgentConfig {
            id: entry.id,
            name: entry.name,
            command: entry.command,
            args: entry.args,
            env: entry.env,
            built_in: false,
            provider: entry.provider,
            system_prompt: entry.system_prompt.filter(|prompt| !prompt.trim().is_empty()),
        });
    }
    Ok(AgentsConfig {
        agents,
        default: file.default,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(config: &AgentsConfig) -> Vec<&str> {
        config.agents.iter().map(|agent| agent.id.as_str()).collect()
    }

    #[test]
    fn gargouille_knows_opencode_claude_and_codex() {
        let config = AgentsConfig::default();
        assert_eq!(ids(&config), ["opencode", "claude", "codex"]);
        assert!(config.agents.iter().all(|agent| agent.built_in));
        assert_eq!(config.warnings, Vec::<String>::new());
        assert_eq!(config.default, None);
        let opencode = config.agent("opencode").unwrap();
        assert_eq!(
            (opencode.command.as_str(), opencode.args.as_slice()),
            ("opencode", &["acp".to_owned()][..])
        );
        let claude = config.agent("claude").unwrap();
        assert_eq!(claude.command, "claude-agent-acp");
        assert_eq!(claude.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"], "1");
        assert_eq!(config.agent("codex").unwrap().command, "codex-acp");
    }

    #[test]
    fn the_users_agents_add_to_them_and_replace_one_by_its_id() {
        let config = AgentsConfig::parse(
            r#"
            version = 1
            default = "mine"

            [[agent]]
            id = "mine"
            name = "Mine"
            command = "/opt/mine/bin/agent"
            args = ["--acp"]
            env = { MINE = "yes" }

            [[agent]]
            id = "claude"
            name = "Claude, mine"
            command = "/usr/local/bin/claude-agent-acp"
            "#,
        )
        .unwrap();
        assert_eq!(ids(&config), ["opencode", "claude", "codex", "mine"]);
        assert_eq!(config.default.as_deref(), Some("mine"));
        let claude = config.agent("claude").unwrap();
        assert_eq!(claude.name, "Claude, mine");
        assert!(claude.built_in);
        assert!(claude.env.is_empty(), "the whole entry is replaced");
        let mine = config.agent("mine").unwrap();
        assert!(!mine.built_in);
        assert_eq!(mine.args, ["--acp"]);
        assert_eq!(mine.env["MINE"], "yes");
    }

    #[test]
    fn a_missing_file_is_gargouilles_agents_only() {
        let config = AgentsConfig::load(Path::new("/nonexistent/gargouille/agents.toml")).unwrap();
        assert_eq!(config, AgentsConfig::default());
    }

    #[test]
    fn the_version_is_required_and_a_newer_one_refused() {
        let missing = AgentsConfig::parse("default = \"claude\"\n").unwrap_err();
        assert!(missing.to_string().contains("add `version = 1`"), "{missing}");
        let newer = AgentsConfig::parse("version = 2\n").unwrap_err();
        assert!(newer.to_string().contains("written by a newer Gargouille"), "{newer}");
        assert!(AgentsConfig::parse("version = 0\n").is_err());
        assert_eq!(AgentsConfig::parse("version = 1\n").unwrap(), AgentsConfig::default());
    }

    #[test]
    fn unknown_keys_are_warnings() {
        let config = AgentsConfig::parse(
            "version = 1\nfavourite = \"x\"\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nmodel = \"big\"\n",
        )
        .unwrap();
        assert_eq!(
            config.warnings,
            [
                "agents.toml: `favourite` is unknown to this version, left out",
                "agents.toml: agent \"a\": `model` is unknown to this version, left out",
            ]
        );
    }

    #[test]
    fn an_agent_may_have_a_system_prompt_and_a_blank_one_is_none() {
        let config = AgentsConfig::parse(
            "version = 1\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nsystem_prompt = \"\"\"\nAnswer in French.\nBe brief.\"\"\"\n\n[[agent]]\nid = \"b\"\nname = \"B\"\ncommand = \"b\"\nsystem_prompt = \"  \"\n",
        )
        .unwrap();
        assert_eq!(config.warnings, Vec::<String>::new());
        assert_eq!(
            config.agent("a").unwrap().system_prompt.as_deref(),
            Some("Answer in French.\nBe brief.")
        );
        assert_eq!(config.agent("b").unwrap().system_prompt, None);
        assert!(
            AgentsConfig::default()
                .agents
                .iter()
                .all(|agent| agent.system_prompt.is_none())
        );
    }

    #[test]
    fn an_agent_may_name_the_provider_it_reaches_its_model_through() {
        let config = AgentsConfig::parse(
            "version = 1\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nprovider = \"company-litellm\"\n",
        )
        .unwrap();
        assert_eq!(config.agent("a").unwrap().provider.as_deref(), Some("company-litellm"));
        assert_eq!(config.warnings, Vec::<String>::new());
        assert!(
            AgentsConfig::default()
                .agents
                .iter()
                .all(|agent| agent.provider.is_none()),
            "Gargouille's own reach their model by their own sign-in"
        );
        let invalid = AgentsConfig::parse(
            "version = 1\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nprovider = \"a/b\"\n",
        )
        .unwrap_err();
        assert!(invalid.to_string().contains("not a provider's id"), "{invalid}");
    }

    #[test]
    fn a_repeated_id_an_empty_command_or_an_unknown_default_is_refused() {
        let agent = "[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\n";
        assert!(AgentsConfig::parse(&format!("version = 1\n{agent}{agent}")).is_err());
        assert!(AgentsConfig::parse("version = 1\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \" \"\n").is_err());
        let unknown = AgentsConfig::parse("version = 1\ndefault = \"nobody\"\n").unwrap_err();
        assert!(unknown.to_string().contains("nobody"), "{unknown}");
        assert!(
            AgentsConfig::parse("version = 1\ndefault = \"codex\"\n").is_ok(),
            "a built-in one"
        );
    }
}
