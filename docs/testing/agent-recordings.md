# Agent recordings

Agent sessions are tested on recordings of real ones, without an API key. A recording is JSONL
in `crates/agent/tests/recordings/<agent>/`: a header (format `version`, the agent's name and
version, the scenario), then every JSON-RPC message in the order seen, with who sent it and when
([format](../../crates/agent/tests/recordings/README.md)).

`fake-agent --replay <file> [--pace recorded]` (`gargouille-agent`'s `replay`, feature
`test-support`) plays the agent: it sends the recorded agent messages in order, and at each
recorded client message compares the client's next one with it. Request ids are mapped, the
session folder is `{root}` both ways, `initialize` is compared on its protocol version only;
everything else must be equal. A difference ends the replay with the path of the first
difference and both messages. Timing is instant by default; `--pace recorded` follows the
recording, for realistic streaming. A v1 recording replays to a client asking for v2 as a v1 agent
would: its `initialize` answered as recorded, the client's repeat in v1 answered again. The scripted
`fake-agent` stays for what a recording cannot produce reliably: cancel races, crashes, malformed
output.

### Recording a session

By hand, locally, with your own login; never in CI:

```
cargo xtask record-agent --out crates/agent/tests/recordings/<agent>/<scenario>.jsonl \
  --scenario <scenario> [--folder <dir>] [--resume <session id>] -- <agent command> [args]
```

With `--resume`, the recorder resumes a session the agent opened before in the same folder
(`session/resume`) instead of opening one.

The recorder asks for ACP v2, as Gargouille does, and goes on in v1 with an agent answering 1
(asking again in v1); a v2 turn ends with the agent's idle state.

The recorder (`gargouille-agent`'s `recorder`, feature `recorder`) is a terminal ACP client
advertising what Gargouille will handle: over v1 plans, question forms, sub-agents, notices, compaction,
boolean config options; no file system or terminal. A line is a prompt; `:cancel` cancels the
turn, `:set <config id> <value>` sets a config option, `:image <file> [MIME type]` and
`:link <uri> <name>` attach an image and a resource link to the next prompt (sent only when the
agent takes them, as Gargouille sends them), `:cancel-tool <id>` and `:cancel-terminal <id>` (ACP v2)
cancel a tool call or a terminal on its own, `:quit` closes the session and stops.
Permission requests and question forms are answered from the terminal, built as Gargouille builds its answers: a recording replays through Gargouille's connection when the test answers the same way. A URL question is refused (`-32602`), as Gargouille does. Without `--folder`, the
session runs in a throwaway folder: placeholder files in a new git repository.

The repository is public. When the recording is written, the session folder becomes `{root}`,
the home directory `{home}`, the user and host names `{user}` and `{host}`, and token formats
(GitHub, GitLab, Anthropic, `sk-`, Slack, AWS, Google, JWT) `{secret}`, the headers a provider is
set with `{secret}` whatever they look like, and the name, e-mail address and organisation of an
agent's accounts (`auth/status`) `{account}`; the recorder prints what it replaced. Then read the whole file before committing it.

- Recorded sessions are replayed by `fake-agent --replay`, strictly: a client sending something else than recorded fails with the difference.
- End to end, sessions recorded with the recorder against `fake-agent` (a permission request and a question answered; config options set with `:set`, commands, usage and a plan; a session resumed by another process; a prompt with an image and a resource link; sub-agents, their messages, and a child's permission request and question answered; background work over v2, a tool call and a terminal cancelled on their own, a turn cancelled with work listed, the session closed; an agent's sign-in state and LLM providers asked after `initialize`, a change of the state told) replay with the same updates when the connection answers and sets the same way
