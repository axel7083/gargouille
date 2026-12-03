# Configuration

The files the user edits are in the config directory (`~/.config/gargouille` on Linux,
`~/Library/Preferences/dev.gargouille.Gargouille` on macOS, `%APPDATA%\gargouille\Gargouille\config`
on Windows). Each has a required `version` ([guidelines](guidelines.md)).

| File | What |
|---|---|
| `sources.toml` | The connections to forges and trackers, and the feeds read through them; changed by the settings window |
| `agents.toml` | The coding agents a session can start with, over the ones Gargouille knows |

## `agents.toml`

```toml
version = 1
default = "claude"          # optional: the agent a session starts with

[[agent]]
id = "mine"
name = "My agent"
command = "my-agent"        # a name looked up on PATH, or a path
args = ["--acp"]            # optional
env = { MY_AGENT_LOG = "1" } # optional, added to Gargouille's environment
```

Gargouille knows OpenCode (`opencode acp`), Claude (`claude-agent-acp`) and Codex (`codex-acp`)
([defaults](../crates/engine/src/agents/defaults.toml)). The file adds agents; an agent with the
id of a known one (`opencode`, `claude`, `codex`) replaces it whole. Without the file, the known
ones are all there is. An agent is installed when its `command` is found: a path that exists, or a
name on `PATH` (on Windows, with the extensions of `PATHEXT`).

Agents speak the [Agent Client Protocol](https://agentclientprotocol.com), version 1. When one
needs signing in, Gargouille asks it to sign in with one of its own methods; a method the agent
says is run in a terminal is shown to the user to run, never run by Gargouille.
