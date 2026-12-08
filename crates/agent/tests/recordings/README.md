# Agent recordings

Sessions with coding agents, recorded by hand and replayed in the tests by
`fake-agent --replay` ([testing](../../../../docs/testing.md#agent-recordings)). One folder per
agent; `fake/` holds recordings of the fake agent itself, which exercise the format and the
replay: `hello` and `cancel`, `permission` (allowed once), `question` (a form with a field of
every kind, accepted) and `session-state` (`fake-agent --config-options`: a plan, commands, usage,
three config options set with `:set`, and a command sent as a prompt) and `resume` (`fake-agent
--state <file> --resume --close`: a session opened in an earlier recording, resumed with
`--resume <session id>`, two prompts, closed) and `prompt-content` (`fake-agent --image`: a
prompt with a PNG of one pixel attached with `:image` and a resource link with `:link`) and
`subagents` (the prompts `subagents` and `subagent-ask`: children and a grandchild, messages between
sessions, the child's permission allowed and its question declined), and `v2` (`fake-agent
--protocol 2`, in ACP v2: messages, a tool call created and patched, a plan, a permission allowed,
the agent's states), and `background` (`fake-agent --protocol 2 --close`, in ACP v2: a tool call and a
terminal listed as background work, each cancelled on its own with `:cancel-tool` and
`:cancel-terminal`, a turn cancelled while work is listed, the session closed with work listed), and
`sign-in` (`fake-agent --protocol 2 --auth-status … --auth-status-update … --providers …`, in ACP
v2: its sign-in state and LLM providers asked after `initialize`, a change of the state told during
the prompt `sign-in-changed`). The others were recorded in v1, before the client asked for v2: they replay
as a v1 agent answers a client asking for v2.

## Format

JSONL. The first line is the header; the format's `version` is required:

```json
{"version":1,"agent":{"name":"fake-agent","version":"0.1.0"},"scenario":"hello","root":"{root}"}
```

Then one line per JSON-RPC message, in the order seen: who sent it, when (milliseconds since
the start) and the message as sent.

```json
{"from":"client","ms":2,"message":{"jsonrpc":"2.0","id":1,"method":"session/new","params":{"cwd":"{root}","mcpServers":[]}}}
{"from":"agent","ms":2,"message":{"jsonrpc":"2.0","id":1,"result":{"sessionId":"…"}}}
```

Placeholders: `{root}` the session folder, `{home}` the home directory, `{user}` and `{host}`
the user and host names, `{secret}` a token or a provider's header value, `{account}` who an
agent's account belongs to (its name, e-mail address, organisation).

## Recording

By hand, with your own login, never in CI:

```
cargo xtask record-agent --out crates/agent/tests/recordings/<agent>/<scenario>.jsonl \
  --scenario <scenario> [--folder <dir>] [--resume <session id>] -- <agent command> [args]
```

With `--resume`, the session is not new: the agent resumes one opened before in the same folder
(`session/resume`, never `session/load`).

A line is a prompt; `:cancel` cancels the turn, `:set <config id> <value>` sets a config option,
`:image <file> [MIME type]` and `:link <uri> <name>` attach an image and a resource link to the
next prompt (sent only when the agent takes them, as Gargouille sends them), `:cancel-tool <id>` and
`:cancel-terminal <id>` cancel a tool call or a terminal on its own (ACP v2), `:quit` stops. A permission request takes an option's number, or `c`; a question form takes each
field (empty: its default; `:decline`, `:cancel`). One recording per path through a conversation.

A recording replayed through Gargouille's connection must contain what Gargouille sends: the
test answers each permission request and question as you did (an option, `c`, the same values, or
`:decline` / `:cancel`), and the replay fails at the first answer that differs. A URL question is
refused (`-32602`) by both.

## Before committing

The repository is public. The recorder prints what it scrubbed; then read the whole file:

- no path outside `{root}` that names you, your machine or your projects;
- no user name, host name, e-mail address or organisation other than placeholders;
- no token, key, cookie or URL with credentials, including in tool call output;
- no content from a real project: record in the throwaway folder (no `--folder`) or a sample one;
- the scenario does what its name says, and nothing else.
