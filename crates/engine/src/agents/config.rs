//! `agents.toml`: the coding agents a session can start with. Gargouille's own come first, as
//! data (`defaults.toml`); the user's file adds agents, and changes one of them by its id, field
//! by field.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::Deserialize;

use crate::{Error, Result};

/// The version of `agents.toml` this build writes. Additive changes keep it; a breaking change
/// bumps it. Version 2: an entry with a built-in agent's id changes it field by field (version 1
/// replaced it whole), and a variable may be kept in the keychain (`{ keychain = "…" }`). A
/// version 1 file is still read as before; it is written as version 2 once changed.
pub const AGENTS_VERSION: u32 = 2;

/// The agents that come with Gargouille.
const DEFAULTS: &str = include_str!("defaults.toml");

/// The agents: Gargouille's own, then the user's (`agents.toml`).
///
/// ```toml
/// version = 1
/// default = "claude"
///
/// [[agent]]
/// id = "mine"
/// name = "Mine"
/// command = "mine-acp"
/// args = ["--acp"]
/// env = { MINE_LOG = "debug", MINE_API_KEY = { keychain = "agent/mine/MINE_API_KEY" } }
/// provider = "company"   # optional: reaches its model through this provider of providers.toml
/// system_prompt = "Answer in French."  # optional: instructions for every session it starts
///
/// # A built-in agent: only what changes from Gargouille's own.
/// [[agent]]
/// id = "claude"
/// env = { CLAUDE_CODE_ENABLE_TODO_TOOLS = "0" }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentsConfig {
    /// Every agent, built-in ones first, in their order; an agent of the user's with a built-in
    /// one's id changes it in place, field by field.
    pub agents: Vec<AgentConfig>,
    /// The agent a session starts with when none is chosen.
    pub default: Option<String>,
    /// What looks wrong but does not stop it from loading: keys this build does not know.
    pub warnings: Vec<String>,
}

/// An environment variable's value, as `agents.toml` keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvValue {
    /// Written in the file.
    Plain(String),
    /// A secret the user marked so: kept in the system keychain under this account
    /// ([`secret_account`]); the file keeps only this reference, `{ keychain = "…" }`. Read when
    /// the agent starts, never written anywhere else.
    Keychain(String),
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
    pub env: BTreeMap<String, EnvValue>,
    /// It comes with Gargouille (the user's file may change it).
    pub built_in: bool,
    /// The provider of `providers.toml` it reaches its model through, set on it each time it
    /// starts; `None`: its own sign-in. An optional key added to version 1 (additive: a file
    /// without it is as before, and an older build reading one with it warns and leaves it out).
    pub provider: Option<String>,
    /// Instructions Gargouille gives each of its sessions, unless a session is started with its
    /// own: ACP's `systemPrompt` when the agent takes one, else before the text of the session's
    /// first prompt. `None` (or blank): none. An optional key added to version 1, as `provider`.
    pub system_prompt: Option<String>,
    /// What each variable does, in one line, by its name: data of the agent's definition
    /// (`defaults.toml` has one per built-in variable). An optional key added to version 1, as
    /// `provider`.
    pub notes: BTreeMap<String, String>,
    /// How its command is installed, a command line to copy ("npm install -g …"). An optional
    /// key added to version 1, as `provider`.
    pub install: Option<String>,
}

impl AgentConfig {
    /// Whether an agent started with `self` is started the same as one with `other`: the same
    /// program, arguments, environment, provider and instructions. Its name, notes and install
    /// line do not matter.
    #[must_use]
    pub fn starts_like(&self, other: &Self) -> bool {
        self.command == other.command
            && self.args == other.args
            && self.env == other.env
            && self.provider == other.provider
            && self.system_prompt == other.system_prompt
    }
}

/// The keychain account of agent `agent`'s secret variable `variable`: `agent/<id>/<name>`.
#[must_use]
pub fn secret_account(agent: &str, variable: &str) -> String {
    format!("agent/{agent}/{variable}")
}

/// Whether `name` can be an environment variable's: ASCII letters, digits and `_`, not starting
/// with a digit.
#[must_use]
pub fn valid_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|char| char.is_ascii_alphanumeric() || char == '_')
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

/// An agent as written: a built-in one's id may give only what changes.
#[derive(Deserialize)]
struct Entry {
    id: String,
    name: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    #[serde(default)]
    env: BTreeMap<String, RawValue>,
    provider: Option<String>,
    system_prompt: Option<String>,
    #[serde(default)]
    notes: BTreeMap<String, String>,
    install: Option<String>,
    #[serde(flatten)]
    other: toml::Table,
}

/// A variable's value as written: a string, or a reference to the keychain.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawValue {
    Plain(String),
    Keychain { keychain: String },
}

/// Gargouille's own agents, parsed once.
static BUILT_IN: std::sync::LazyLock<AgentsConfig> = std::sync::LazyLock::new(|| {
    AgentsConfig::builtin().unwrap_or_else(|error| unreachable!("defaults.toml is checked by the tests: {error}"))
});

impl Default for AgentsConfig {
    /// Gargouille's own agents.
    fn default() -> Self {
        BUILT_IN.clone()
    }
}

impl AgentsConfig {
    /// Parses `agents.toml` text and checks it: Gargouille's agents, with the user's.
    ///
    /// # Errors
    ///
    /// When the text is not valid TOML of this shape, has no `version` or a newer one than this
    /// build reads, repeats an id, leaves a name or a command empty (or out, for an agent that is
    /// not built in), or names a default agent that does not exist.
    pub fn parse(text: &str) -> Result<Self> {
        let mut config = Self::default();
        let user = read("agents.toml", text)?;
        config.warnings = user.warnings;
        for entry in user.entries {
            match config.agents.iter_mut().find(|known| known.id == entry.id) {
                // Version 1: the entry replaces the built-in agent whole.
                Some(built_in) if user.version == 1 => {
                    *built_in = AgentConfig {
                        built_in: true,
                        ..complete("agents.toml", entry)?
                    };
                }
                Some(built_in) => over(built_in, entry),
                None => config.agents.push(complete("agents.toml", entry)?),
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

    /// Gargouille's own agent `id`, as it comes, whatever the user's file changes: what a field
    /// is reset to.
    #[must_use]
    pub fn builtin_agent(id: &str) -> Option<&'static AgentConfig> {
        BUILT_IN.agents.iter().find(|agent| agent.id == id)
    }

    fn builtin() -> Result<Self> {
        let file = read("defaults.toml", DEFAULTS)?;
        let agents = file
            .entries
            .into_iter()
            .map(|entry| {
                complete("defaults.toml", entry).map(|agent| AgentConfig {
                    built_in: true,
                    ..agent
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            agents,
            default: file.default,
            warnings: file.warnings,
        })
    }
}

/// One file, as written, checked on its own.
struct Read {
    version: u32,
    entries: Vec<Checked>,
    default: Option<String>,
    warnings: Vec<String>,
}

/// An entry checked: what it gives, each given value valid.
struct Checked {
    id: String,
    name: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env: BTreeMap<String, EnvValue>,
    provider: Option<String>,
    system_prompt: Option<String>,
    notes: BTreeMap<String, String>,
    install: Option<String>,
}

/// `built_in`, with what the user's `entry` gives over it: a field given replaces the built-in
/// one; variables and notes are merged by name, so a built-in variable is changed, never dropped.
fn over(built_in: &mut AgentConfig, entry: Checked) {
    if let Some(name) = entry.name {
        built_in.name = name;
    }
    if let Some(command) = entry.command {
        built_in.command = command;
    }
    if let Some(args) = entry.args {
        built_in.args = args;
    }
    built_in.env.extend(entry.env);
    built_in.notes.extend(entry.notes);
    if entry.provider.is_some() {
        built_in.provider = entry.provider;
    }
    if entry.system_prompt.is_some() {
        built_in.system_prompt = entry.system_prompt;
    }
    if entry.install.is_some() {
        built_in.install = entry.install;
    }
}

/// An agent `entry` of file `name` declares whole: its name and command are required.
fn complete(name: &str, entry: Checked) -> Result<AgentConfig> {
    let required = |value: Option<String>, what: &str| {
        value.ok_or_else(|| Error::Config(format!("{name}: agent {:?} has no {what}", entry.id)))
    };
    Ok(AgentConfig {
        name: required(entry.name.clone(), "name")?,
        command: required(entry.command.clone(), "command")?,
        id: entry.id,
        args: entry.args.unwrap_or_default(),
        env: entry.env,
        built_in: false,
        provider: entry.provider,
        system_prompt: entry.system_prompt,
        notes: entry.notes,
        install: entry.install,
    })
}

/// One file, `name`, on its own.
fn read(name: &str, text: &str) -> Result<Read> {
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
    let version = file.version.unwrap_or(AGENTS_VERSION);
    let mut warnings: Vec<String> = file
        .other
        .keys()
        .map(|key| format!("{name}: `{key}` is unknown to this version, left out"))
        .collect();
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
    for entry in file.agents {
        if !ids.insert(entry.id.clone()) {
            return Err(Error::Config(format!("{name}: agent {:?} is declared twice", entry.id)));
        }
        let given = [
            ("id", Some(&entry.id)),
            ("name", entry.name.as_ref()),
            ("command", entry.command.as_ref()),
        ];
        for (what, value) in given {
            if value.is_some_and(|value| value.trim().is_empty()) {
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
        let mut env = BTreeMap::new();
        for (variable, value) in entry.env {
            let value = match value {
                RawValue::Plain(value) => EnvValue::Plain(value),
                RawValue::Keychain { .. } if version < 2 => {
                    return Err(Error::Config(format!(
                        "{name}: agent {:?}: variable {variable} is kept in the keychain, which needs \
                         `version = 2`",
                        entry.id
                    )));
                }
                // Its own account only: never a provider's key or a connection's token, which a
                // reference would hand to the agent, and Remove would delete.
                RawValue::Keychain { keychain }
                    if !valid_variable_name(&variable) || keychain != secret_account(&entry.id, &variable) =>
                {
                    return Err(Error::Config(format!(
                        "{name}: agent {:?}: variable {variable} may only be kept in the keychain as \
                         {:?}",
                        entry.id,
                        secret_account(&entry.id, &variable)
                    )));
                }
                RawValue::Keychain { keychain } => EnvValue::Keychain(keychain),
            };
            env.insert(variable, value);
        }
        warnings.extend(entry.other.keys().map(|key| {
            format!(
                "{name}: agent {:?}: `{key}` is unknown to this version, left out",
                entry.id
            )
        }));
        entries.push(Checked {
            id: entry.id,
            name: entry.name,
            command: entry.command,
            args: entry.args,
            env,
            provider: entry.provider,
            system_prompt: entry.system_prompt.filter(|prompt| !prompt.trim().is_empty()),
            notes: entry.notes,
            install: entry.install.filter(|install| !install.trim().is_empty()),
        });
    }
    Ok(Read {
        version,
        entries,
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
        assert_eq!(claude.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"], EnvValue::Plain("1".into()));
        assert_eq!(
            claude.env["CLAUDE_CODE_ENABLE_TASKS"],
            EnvValue::Plain("0".into()),
            "its background sub-agents have TodoWrite only"
        );
        assert_eq!(config.agent("codex").unwrap().command, "codex-acp");
    }

    #[test]
    fn the_users_agents_add_to_them_and_change_one_by_its_id() {
        let config = AgentsConfig::parse(
            r#"
            version = 2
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
        assert_eq!(claude.command, "/usr/local/bin/claude-agent-acp");
        assert_eq!(
            claude.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"],
            EnvValue::Plain("1".into()),
            "what the entry does not give stays the built-in one's"
        );
        let mine = config.agent("mine").unwrap();
        assert!(!mine.built_in);
        assert_eq!(mine.args, ["--acp"]);
        assert_eq!(mine.env["MINE"], EnvValue::Plain("yes".into()));
    }

    #[test]
    fn a_missing_file_is_gargouilles_agents_only() {
        let config = AgentsConfig::load(Path::new("/nonexistent/gargouille/agents.toml")).unwrap();
        assert_eq!(config, AgentsConfig::default());
    }

    #[test]
    fn the_version_is_required_and_a_newer_one_refused() {
        let missing = AgentsConfig::parse("default = \"claude\"\n").unwrap_err();
        assert!(missing.to_string().contains("add `version = 2`"), "{missing}");
        let newer = AgentsConfig::parse("version = 3\n").unwrap_err();
        assert!(newer.to_string().contains("written by a newer Gargouille"), "{newer}");
        assert!(AgentsConfig::parse("version = 0\n").is_err());
        assert_eq!(AgentsConfig::parse("version = 2\n").unwrap(), AgentsConfig::default());
        assert_eq!(AgentsConfig::parse("version = 1\n").unwrap(), AgentsConfig::default());
    }

    #[test]
    fn unknown_keys_are_warnings() {
        let config = AgentsConfig::parse(
            "version = 2\nfavourite = \"x\"\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nmodel = \"big\"\n",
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
            "version = 2\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nsystem_prompt = \"\"\"\nAnswer in French.\nBe brief.\"\"\"\n\n[[agent]]\nid = \"b\"\nname = \"B\"\ncommand = \"b\"\nsystem_prompt = \"  \"\n",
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
            "version = 2\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nprovider = \"company-litellm\"\n",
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
            "version = 2\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\nprovider = \"a/b\"\n",
        )
        .unwrap_err();
        assert!(invalid.to_string().contains("not a provider's id"), "{invalid}");
    }

    #[test]
    fn a_repeated_id_an_empty_command_or_an_unknown_default_is_refused() {
        let agent = "[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \"a\"\n";
        assert!(AgentsConfig::parse(&format!("version = 2\n{agent}{agent}")).is_err());
        assert!(AgentsConfig::parse("version = 2\n[[agent]]\nid = \"a\"\nname = \"A\"\ncommand = \" \"\n").is_err());
        let unknown = AgentsConfig::parse("version = 2\ndefault = \"nobody\"\n").unwrap_err();
        assert!(unknown.to_string().contains("nobody"), "{unknown}");
        assert!(
            AgentsConfig::parse("version = 2\ndefault = \"codex\"\n").is_ok(),
            "a built-in one"
        );
    }

    #[test]
    fn a_built_in_agent_is_changed_field_by_field() {
        let config = AgentsConfig::parse(
            "version = 2\n[[agent]]\nid = \"claude\"\nargs = [\"--verbose\"]\nenv = { CLAUDE_CODE_ENABLE_TODO_TOOLS = \"0\", CLAUDE_CONFIG_DIR = \"/home/ada/.claude-work\" }\n",
        )
        .unwrap();
        let claude = config.agent("claude").unwrap();
        let builtin = AgentsConfig::builtin_agent("claude").unwrap();
        assert_eq!(
            (claude.name.as_str(), claude.command.as_str()),
            ("Claude", "claude-agent-acp")
        );
        assert_eq!(claude.args, ["--verbose"]);
        assert_eq!(
            claude.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"],
            EnvValue::Plain("0".into()),
            "a built-in variable changed"
        );
        assert_eq!(
            claude.env["CLAUDE_CONFIG_DIR"],
            EnvValue::Plain("/home/ada/.claude-work".into()),
            "one of the user's added"
        );
        assert_eq!(claude.notes, builtin.notes, "the built-in notes stay");
        assert_eq!(claude.install, builtin.install);
        assert!(claude.built_in);
        assert_eq!(
            builtin.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"],
            EnvValue::Plain("1".into())
        );
        assert_eq!(AgentsConfig::builtin_agent("mine"), None);
    }

    #[test]
    fn a_new_agent_needs_a_name_and_a_command_a_built_in_one_does_not() {
        let no_name = AgentsConfig::parse("version = 2\n[[agent]]\nid = \"mine\"\ncommand = \"mine\"\n").unwrap_err();
        assert!(no_name.to_string().contains("has no name"), "{no_name}");
        let no_command = AgentsConfig::parse("version = 2\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\n").unwrap_err();
        assert!(no_command.to_string().contains("has no command"), "{no_command}");
        let only_id = AgentsConfig::parse("version = 2\n[[agent]]\nid = \"codex\"\n").unwrap();
        assert_eq!(only_id, AgentsConfig::default());
        let blank = AgentsConfig::parse("version = 2\n[[agent]]\nid = \"codex\"\ncommand = \" \"\n").unwrap_err();
        assert!(blank.to_string().contains("empty command"), "{blank}");
    }

    #[test]
    fn every_built_in_variable_has_a_note() {
        for agent in AgentsConfig::default().agents {
            for name in agent.env.keys() {
                assert!(
                    agent.notes.get(name).is_some_and(|note| !note.trim().is_empty()),
                    "{}: {name} has no note",
                    agent.id
                );
            }
        }
        let claude = AgentsConfig::builtin_agent("claude").unwrap();
        assert_eq!(
            claude.notes["CLAUDE_CODE_ENABLE_TODO_TOOLS"],
            "Turns on Claude Code's todo tools, shown as the session's plan"
        );
        assert!(claude.install.is_some(), "how to install its command");
    }

    #[test]
    fn a_variable_may_be_kept_in_the_keychain() {
        let config = AgentsConfig::parse(
            "version = 2\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\ncommand = \"mine\"\nenv = { PLAIN = \"1\", MINE_API_KEY = { keychain = \"agent/mine/MINE_API_KEY\" } }\n",
        )
        .unwrap();
        let mine = config.agent("mine").unwrap();
        assert_eq!(mine.env["PLAIN"], EnvValue::Plain("1".into()));
        assert_eq!(
            mine.env["MINE_API_KEY"],
            EnvValue::Keychain("agent/mine/MINE_API_KEY".into())
        );
        assert_eq!(secret_account("mine", "MINE_API_KEY"), "agent/mine/MINE_API_KEY");
        let empty = AgentsConfig::parse(
            "version = 2\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\ncommand = \"mine\"\nenv = { KEY = { keychain = \"\" } }\n",
        )
        .unwrap_err();
        assert!(empty.to_string().contains("agent/mine/KEY"), "{empty}");
    }

    #[test]
    fn a_keychain_reference_names_only_the_variables_own_account() {
        for foreign in [
            "provider/openrouter",
            "github",
            "github:write",
            "agent/other/KEY",
            "agent/mine/OTHER",
        ] {
            let error = AgentsConfig::parse(&format!(
                "version = 2\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\ncommand = \"mine\"\nenv = {{ KEY = {{ keychain = \"{foreign}\" }} }}\n"
            ))
            .unwrap_err();
            assert!(error.to_string().contains("agent/mine/KEY"), "{foreign} is refused");
        }
    }

    #[test]
    fn a_version_1_file_is_read_as_before() {
        let config = AgentsConfig::parse(
            "version = 1\n[[agent]]\nid = \"claude\"\nname = \"Claude, mine\"\ncommand = \"/opt/claude-agent-acp\"\n",
        )
        .unwrap();
        let claude = config.agent("claude").unwrap();
        assert!(claude.built_in);
        assert!(
            claude.env.is_empty(),
            "version 1: the entry replaces the built-in agent whole"
        );
        let partial = AgentsConfig::parse("version = 1\n[[agent]]\nid = \"claude\"\nargs = [\"x\"]\n").unwrap_err();
        assert!(partial.to_string().contains("has no name"), "{partial}");
        let kept = AgentsConfig::parse(
            "version = 1\n[[agent]]\nid = \"mine\"\nname = \"Mine\"\ncommand = \"mine\"\nenv = { KEY = { keychain = \"agent/mine/KEY\" } }\n",
        )
        .unwrap_err();
        assert!(kept.to_string().contains("version = 2"), "{kept}");
    }

    #[test]
    fn a_variables_name_is_letters_digits_and_underscores() {
        for name in ["A", "_A", "OPENCODE_API_KEY", "a1"] {
            assert!(valid_variable_name(name), "{name}");
        }
        for name in ["", "2FA", "A B", "A-B", "A=B", "É"] {
            assert!(!valid_variable_name(name), "{name}");
        }
    }
}
