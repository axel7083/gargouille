# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

**The backend never depends on gpui.** The backend crates (`gargouille-model`, `-source`, the source kinds (`-github`, `-gitlab`, `-jira`),
`-store`, `-agent`, `-engine`, `-platform`) are used by the desktop app and stay testable without a GPU;
`cargo xtask check-deps` fails if one of them reaches a gpui crate, even indirectly. Only the
desktop crates (`gargouille`, `gargouille-ui`, `gargouille-update`) may.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille` | The app: setup (identity, fonts, theme), commands and key bindings, the main window, `gargouille update`; strings in `locales/ui.yml` ([decision](decisions/0003-i18n.md)). Modules: `setup` (files, keychain, source kinds), `state` (the bridge to the engine), `inbox`, `item`, `status` (the status bar), `settings` (connections, their tokens and feeds) |
| `gargouille-ui` | Components on top of gpui-kit ([design](design.md)); feature `stories` and the `gallery` binary to review them; feature `test-support` renders stories offscreen for the [visual tests](testing.md) |
| `gargouille-update` | The app updating itself: `UpdateState` (what the UI shows), the `Updater` trait and cargo-packager's implementation, the update channels and keys ([updates](updates.md)) |
| `gargouille-engine` | The backend facade: owns a tokio runtime, the store and a connector per connection (`sources.toml`); syncs feeds, answers queries, performs logged writes, decides what needs the user, publishes changes. `agents`: the coding agents ([`agents.toml`](configuration.md#agentstoml) over built-in ones that are data, `defaults.toml`; read, and edited in place), checking one, signing in and out, running sessions, answering what an agent asks with the user's answer (`answer_permission`, `answer_question`), setting a session's config options (`set_config_option`), remembered per agent in the store and set again on its next sessions while it offers them; failures explained (`AgentFailure`). Sessions are stored with Gargouille's own key: started with directories, what they are about and a system prompt (ACP `systemPrompt` when the agent takes one, else before the first prompt's text, once), listed (`sessions`, without their system prompt), read with their whole transcript (`session`) or a window of it (`session_window`: the last entries, those before one, those from one on; tool calls without their body, read apart with `tool_call_content`), renamed, marked done or read, resumed (`session/resume` when advertised, the same directories and system prompt again; never `session/load`; otherwise history: `NotResumable`), closed, deleted (here always, at the agent with `session/delete` when advertised, best effort: `AgentDeletion`); prompted with content blocks (`prompt`, `prompt_text` for plain text), checked whole first against what the agent takes (`prompt_support` tells the app before sending): a prompt refused claims no system prompt and is neither sent nor stored (`Error::Prompt`); a prompt's images, audio and embedded resources read back block by block (`prompt_content`); the agent's own sessions listed and imported (`list_agent_sessions`, `import_agent_session`). On start, open sessions become detached; none is resumed by itself. `agents::transcript`: what the agents publish written to the store in order, in batches, each batch's changes published: the writer collects for 50 ms after the first record (not for a flush, the drain on drop, a permission request, a question, a turn ending), and the queue folds as it takes (a message's chunks, a tool call's patches, a compaction's summary joined; only the latest config options, commands, usage and plan kept; updates that store nothing not queued), so it stays small without ever blocking the agent's dispatch. An event's update is shared (`Arc`) by every listener and the writer, never copied. Calls return a `Handle` awaitable on any executor |
| `gargouille-model` | Plain types: item keys (`github:github.com/acme/widget!12`), items, details sections, actions, feed entries; fencing of untrusted text; `agent`: sessions with coding agents (messages, tool calls, plans, session state, stop reasons; config options and their values, slash commands, usage, notices, compactions, the session's title as patches), shaped like ACP v2 and free of any protocol type; what an agent asks the user (`PermissionRequest`, `Question` with its fields, their answers and how one is checked, `AnswerError`); configured agents, what an agent reports about itself (`AgentReport`, sign-in methods) and why it failed (`AgentFailure`); a session as stored (`SessionKey`, `SessionSummary`, `SessionStatus`: open, detached, closed; `Transcript` of `TranscriptEntry` (each with its `seq`) or a `Window` of it, of `Entry`: messages grown from their chunks, tool calls patched, plans replaced, requests with their answers, notices, compactions; the latest config options, commands and usage), how one starts (`StartOptions`), the engine's `SessionEvent`, an agent's own sessions (`AgentSession`); what a prompt holds (`PromptContent`: text, resource links, images, audio, embedded resources; binary `Data` shared, never copied), checked against what the agent takes (`PromptSupport::check`, `accepts`: what ACP requires of a block, `MAX_BLOCK_BYTES` and `MAX_PROMPT_BYTES`; `PromptError`), and as a transcript keeps it (`PromptBlock`: without its payload) |
| `gargouille-source` | The traits a source kind implements (`SourceKind`, `Connector`) and their types; unsupported capabilities have defaults that say so. A kind also says how its items are shown (`identity`) and finds its own links and references in a text (`find_references`): nothing else knows a kind by name. `http`: the shared HTTP client (conditional requests, rate limits, poll intervals, pagination, error mapping) behind a `Transport`, replaced by recorded responses in tests |
| `gargouille-github` | GitHub and GitHub Enterprise: the notifications feed, a Project's board (GraphQL), pull request and issue details as sections, marking a notification done |
| `gargouille-gitlab` | GitLab, gitlab.com or self-hosted: pending todos and the merge requests that ask for your review as feeds, merge request and issue details as sections, marking a todo done |
| `gargouille-jira` | Jira, Cloud or Server and Data Center, public projects too: JQL, saved-filter and board feeds (tickets assigned to you need you, the others can wait), ticket details as sections |
| `gargouille-agent` | Coding agents over the [Agent Client Protocol](https://agentclientprotocol.com), the only crate that depends on its SDK (`agent-client-protocol`). `process`: the agent in its own process group (Unix) or job object (Windows), so stopping it ends every process it started, and the end of its standard error; `connection`: the agent, what it reported at `initialize`, signing in and out, sessions, prompts and cancels, failures explained (a crash with the end of its standard error); `requests`: what an agent asks the user (permission requests, question forms) waits for their answer, checked against what was asked before it is sent; cancelling the turn or stopping answers it "cancelled"; the session `RequiresAction` meanwhile; each session's config options as last told, set only to a value offered; a cancelled turn's unfinished tool calls reported cancelled; sessions opened with directories and a system prompt (`SessionSetup`), resumed (`session/resume`), closed (`-32002` counts as closed, what it asked answered first), deleted, the agent's sessions listed page by page (cursors never kept), each only when advertised; `v1`: the ACP v1 adapter, mapping the wire to the model's session types (no wire type leaves it; a `v2` adapter can sit next to it); a prompt's blocks checked whole against `promptCapabilities` (text and resource links always) before anything is sent, refused naming the blocks the agent does not take, binary data sent as base64; plans, question forms, notices, compactions and boolean config options advertised, URL questions refused (`-32602`), session modes not used. Never answers for the user. The `fake-agent` binary speaks ACP for the tests. Feature `test-support`: `recording` (the JSONL format of a recorded session) and `replay` (its agent side played to a client, `fake-agent --replay`); feature `recorder`: a terminal client recording a session with a real agent and scrubbing it (`cargo xtask record-agent`). The app enables neither |
| `gargouille-store` | The local database (SQLite, WAL): a rebuildable cache and authoritative user data (what the user decided about items, writes, notifications, the config options chosen per agent, sessions with agents and their transcripts: `sessions`, `session_entries`, migration 3; a prompt's blocks, `session_prompt_blocks`, and their payloads, `prompt_payloads`, migration 4); revisions and recorded changes (`Session`, `Transcript` for sessions). An agent's updates are folded into the transcript as they arrive (`apply_update`), the session's row written once per transaction; a tool call's body kept apart (`session_tool_bodies`), a permission keeping its tool call's id, not a copy; a transcript's change says from which entry on it changed (`from_seq`); a prompt's images, audio and embedded resources stored apart, once per content (SHA-256), gone with the last block using them, never read with a transcript (`prompt_content` reads one). The queries a session runs most search an index and sort nothing (tests check their plans) |
| `gargouille-platform` | The app's identity, where its files go, how it was installed, secrets in the system store, where a program is (`find_program`: `PATH`, `PATHEXT` on Windows); the only crate that reads the environment |
| `xtask` | Repository tasks: `check-docs`, `check-deps`, `check-ui`, `visual`, `bless`, `flatpak`, `package`, `smoke`, `update-e2e`, `set-version`, `record-agent` |
<!-- crates:end -->

`cargo xtask check-docs` fails when this table and the workspace disagree.

## The desktop and the engine

The engine runs on its own threads; the desktop never waits on it on the UI thread, and owns
no async runtime (`cargo xtask check-deps`).

```
engine.changes() ──▶ one task (state::Bridge): collect what arrived, ask the engine for the
                     touched lists and open items, then apply them all in ONE update:
                       ├ LiveQuery (a list: the inbox)        ── rows replaced ─▶ notify
                       └ ItemModel (an open item, one each)   ── view replaced ─▶ notify
```

- **Lists hold plain rows** (`state::Row`, strings converted once). A list view observes its
  `LiveQuery` and draws only the visible rows (`uniform_list`).
- **An open item is one `Entity<ItemModel>`**, shared by every panel showing it; it is dropped
  with the last panel. Opening it reads it, then asks the source for its details, which come
  back as a change.
- **Views never write data:** they call the engine (`mark_done`, `reopen`, `perform`), and see
  the result through the bridge. "Done" in the item panel and the inbox row leaving it happen in
  the same update.
- No entity is created while rendering: panels are created by the click that opens them.
- **Telling the user:** the engine dedupes what needs the user (`notified`, across restarts); the
  bridge emits each as an `Interrupt`, and the window shows it in the app and in the system's
  notification center. A click, on either, opens the item.
- **Agent sessions** are stored like the inbox's data: a list of sessions follows `Changed::Session`,
  an open transcript `Changed::Transcript` (key: the session's number), both published once per
  batch the engine writes; what the agents stream live is on `engine.agent_events()`. An open
  transcript reads a window (`engine.session_window`: its last entries, earlier ones as the user
  scrolls up), never the whole transcript again: a transcript's change says from which entry on
  it changed (`from_seq`), and the transcript reads the entries from there (`Window::From`),
  which replace its own from there (a plan removed is gone). A tool call's body is read when the
  user opens it (`engine.tool_call_content`), a prompt's image when it is shown
  (`engine.prompt_content`).
- **The status bar** follows `engine.status()`: reading or when last read, the first problem and
  how many others, offline sources, each connection's quota, and "Read now".
