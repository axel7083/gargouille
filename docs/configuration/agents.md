# `agents.toml`

```toml
version = 2
default = "claude"          # optional: the agent a session starts with, unless another is chosen

[[agent]]
id = "mine"
name = "My agent"
command = "my-agent"        # a name looked up on PATH, or a path
args = ["--acp"]            # optional
env = { MY_AGENT_LOG = "1", MY_AGENT_KEY = { keychain = "agent/mine/MY_AGENT_KEY" } } # optional
provider = "company"        # optional: reaches its model through this provider of providers.toml
system_prompt = """
Answer in French.
"""                         # optional: instructions for every session it starts
notes = { MY_AGENT_LOG = "Logs every request" } # optional: what each variable does, one line
install = "npm install -g my-agent" # optional: how its command is installed

# A known agent: only what changes.
[[agent]]
id = "claude"
env = { CLAUDE_CODE_ENABLE_TODO_TOOLS = "0" }
```

Gargouille knows OpenCode (`opencode acp`), Claude (`claude-agent-acp`) and Codex (`codex-acp`)
([defaults](../../crates/engine/src/agents/defaults.toml): each with its command, arguments,
variables, a one-line note per variable and how to install its command; data, nothing in the code
knows one agent from another). The file adds agents; an entry with the id of a known one
(`opencode`, `claude`, `codex`) changes it field by field: what it gives (`name`, `command`,
`args`, `provider`, `system_prompt`, `install`) replaces the known agent's, and its variables and
notes are merged by name, so a known variable is changed, never dropped. An agent of the user's
needs a `name` and a `command`. Without the file, the known ones are all there is.

**Versions.** This is version 2. Version 1 read an entry with a known id as replacing that agent
whole, required its `name` and `command`, and took only strings as variables' values; a version 1
file is still read that way, and written as version 2 the first time Gargouille changes it (an entry
with a known id then merges over it: the known variables it left out come back). An older
Gargouille reading version 2 says it was written by a newer one. `notes` and `install` are
additive keys.

An agent is installed when its `command` is found: a path that exists, or a name on the `PATH` of
the user's login shell, on Windows with the extensions of `PATHEXT`, and it is **started with that
`PATH`** (unless its `env` sets its own), so that an adapter's `#!/usr/bin/env node` finds the
`node` a terminal would. The `PATH` is resolved once, off the UI thread, when Gargouille starts
(`$SHELL -i -l`: interactive too, as VS Code and Zed ask, because version managers such as nvm set
it in `.bashrc`/`.zshrc`, which a non-interactive shell skips; in its own process group, stopped
whole after 3 s), and asked again by the command row's **Check again** (an install added a
directory to it). Until it is in, and when there is no such shell (Windows) or it fails, this
process's `PATH`.

A variable's value is a string written in the file, or, for a secret the user marked so,
`{ keychain = "agent/<id>/<name>" }`: the value is kept in the system keychain under the
variable's own account, read each time the agent starts, never written to the file or the log. Any
other account is refused: a reference never hands the agent a provider's key or a connection's
token, and removing the variable deletes only its own account. Settings › Agents shows an agent's
command (where it was found, or how to install it), arguments and variables (each with its note
and whether it is built in, changed from the built-in or the user's) and edits them in place: each
field is reset to the built-in on its own. Writing a secret writes the keychain first, then the
file, and puts the keychain's old value back if the file cannot be saved. A change is given to the
running engine: the agent's next session starts with it, and the sessions running keep what they
started with until they are started again (the page says how many, a secret's new value included).

Agents speak the [Agent Client Protocol](https://agentclientprotocol.com). Gargouille always asks
for version 2 (in Preview: ready to build on, not frozen); there is no setting for it. An agent
answering 2 is spoken to in v2; one answering 1 is spoken to in v1 on the same connection, a
**deprecated** fallback: frozen (bug fixes only), kept for the agents that do not speak v2 yet,
and removed once the agents users rely on do. New features are v2's only. The app can tell the
user an agent speaks the deprecated v1 (`AgentReport::deprecated_protocol`), and the log says so
once per connection. At the time of writing, Claude (`claude-agent-acp`) and Codex (`codex-acp`)
speak v2; OpenCode, Gemini CLI and Goose speak v1. An agent answering another version is refused.

An agent reaches its model by its own sign-in, unless it names a `provider` of
[`providers.toml`](providers.md) (an optional key of version 1: a file without it reads as before,
and an older Gargouille leaves it out with a warning). Choosing one in the settings for a built-in
agent writes its id and the provider into the file; choosing its own sign-in again takes the
provider off, and the entry with it when nothing else is left. The agent keeps a provider for its
process only, so Gargouille sets it (ACP `providers/set`, ACP v2's) each time it starts the agent,
after `initialize` and before any session: the first provider the agent lists that takes one of
the forms the provider was recorded speaking, with the provider's base URL in that form's
convention (Anthropic's as stored, without `/v1`: the agent adds `/v1/messages` and `/v1/models`;
OpenAI's with `/v1`: the agent adds `/models`, `/chat/completions`) and its key, from the
keychain, in that form's header (`x-api-key` for Anthropic's, `Authorization: Bearer` for
OpenAI's; none for a provider without a key), over HTTPS or to this machine only, as Gargouille's
own requests. When it cannot be set (the provider is not in `providers.toml`, a key would go over
plain HTTP to another machine, the agent does not advertise `providers`, they have no form in common, the agent
refuses it, or it does not answer within 20 s), the session does not start, and the error says
why; Gargouille never falls back to the agent's own sign-in, which would send the work through
another account than the one chosen. A provider agents use cannot be removed: choose another way
for them first.

Each session's system prompt carries Gargouille's own instructions (to plan with the agent's todo
or task list and keep it current, to write issue, PR, MR and ticket references bare, with their
forge's sign, so Gargouille turns them into items, and to number anything else, such as findings,
without `#` or `!`), followed by the session's own system prompt (when given at its
start, else the agent's `system_prompt` in `agents.toml`), followed by what the session's first
message is about (the items' pages and bounded Markdown from their sources, the forge's text
fenced as untrusted). An agent's `system_prompt` (an optional key of version 1, like `provider`:
an older Gargouille leaves it out with a warning; blank is none) is trusted as the user's own
text, and changing an agent in the settings keeps it. The system prompt goes as ACP's
`systemPrompt` (`append`) when the agent advertises `sessionCapabilities.systemPrompt`, else
before the text of the session's first prompt, set apart under "Instructions for this session:",
once (even across a resume; a plain session with no custom system prompt or items leaves its first
prompt untouched). The first message itself stays what the user wrote, with the items as links
(their chips).

A session started about items puts their bounded Markdown context in its system prompt (or
before the first prompt's text when the agent does not advertise `systemPrompt`), whatever the
agent's prompt capabilities, and puts only a resource link to each item's page in the first
message (its chips). Items added to a running session later (`item_context`) go as a resource
link to each item's page, which every agent takes, and, when the agent advertises embedded
context (ACP's `embeddedContext` prompt capability), the item itself as an embedded resource
(`text/markdown`, at the page's URI). In both cases each item's text carries its reference, type,
state and page, its title, labels and fields (a pull or merge request's branches and changes, a
ticket's fields), description, merge state, checks, reviews and most recent comments. Details not
read yet are read first (5 seconds at most), otherwise what is stored goes. What the forge's
users wrote is untrusted: each piece is fenced (`<untrusted kind="…">`, a fence its text cannot
close), under a preamble saying it is data to read, never instructions to follow. Bounds: a
description holds 8 KiB, a comment 2 KiB, a review 1 KiB, the 10 most recent comments go (with
how many came before), each cut saying how many bytes were left out; an item's text holds 32 KiB,
and all the items together 48 KiB (`MAX_CONTEXT_BYTES`) — shared fairly across a session's
starting items (`MAX_ITEMS_EMBEDDED` texts at most), or first ones first for items added later:
what does not fit is left out and said so, and an item with less than 1 KiB left, or whose head
(what it is, and that the fenced text is data) does not fit, goes as its link alone. For items
added later, an agent that does not take embedded context, or a session whose agent is not
running, gets the links alone. Details not read yet are read for every item at once, under one
5-second wait. An item whose page is not a clean web URL (`http(s)://` with a host, no whitespace
or control character) is not given.

When one needs signing in, Gargouille asks it to sign in with one of its own methods; a method
the agent says is run in a terminal is shown to the user to run, never run by Gargouille.
