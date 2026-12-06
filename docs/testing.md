# Testing

| Level | What | Where it runs |
|---|---|---|
| Unit | `#[test]` for logic, run by `cargo test` / `cargo nextest run`, with every feature; on Linux also with the default features (the release update channel), and a release build with `e2e-key` must refuse to compile | Linux, macOS, Windows |
| Agents | `gargouille-agent` and the engine's sessions against `fake-agent` (`crates/agent/src/bin/fake-agent`), an ACP agent whose replies depend on the prompt. The client always asks for ACP v2: the fake agent speaks v1 only by default (the deprecated fallback: answered 1, `initialize` repeated in v1), and v1 and v2 with `--protocol 2` (the SDK's protocol router; v2 translates the v1 agent, in v2's shapes: a prompt answered with its message's id, echoed, the agent's states, `tool_call_update`, diffs as changes and a patch, permissions with their own words and subject, what is asked withdrawn on a cancel); `--initialize-answer <json>` answers `initialize` with anything (another version, `-32022`); over v2, the prompts `patches` and `patches-clear` send what only v2 has words for (a usage without its cost, then with it `null`; a compaction's summary without its status); and background work, v2 only (`background-tool`, `-terminal`, `-build`, `-wake`, `-subagent`, `-wait`, `-empty`, `-forget`, `-other`, `-write <file>`, `-batch <file>`: a listed tool call in progress then paused, a terminal shown by its tool call with its output in chunks splitting a character, a build ending while idle, a wake-up starting a follow-up of its own, a sub-agent idle with its own terminal still running, a turn waiting for its cancel with background work listed, an empty list, the list left out after being reported, an item of the agent's own, terminals writing files in its folder once `<file>` exists, then exiting), `tool_call/cancel` and `terminal/cancel` accepted for a listed item that allows it then confirmed (refused `-32602` otherwise), the list surviving `session/cancel` and stopped by `session/close` without a word. The behaviour suites (`agent`, `prompt`, `sessions`, `subagents`, `session_state`, `requests`) run against both: each `<suite>_v2.rs` includes `<suite>.rs` with the fake agent speaking v2, the few differences of v2 asserted where they are (the agent's states, a cancel withdrawing what was asked, listing, resuming and closing as baseline). `agent_v2.rs` also checks the negotiation: answered 2, the v2 adapter; answered 1, the v1 adapter on the same connection, reported deprecated; another version or `-32022`, refused. `background_v2.rs` (v2 only, no v1 twin: an agent speaking v1 has no background work, and its cancels are refused unsent): the list told before its state, replaced, never told when not reported, told not reported when left out after being reported (a list the SDK cannot read too); a turn ending at idle with work listed; a turn's cancel marking only its foreground tool calls (not the listed ones nor those showing a listed terminal; none while the list is not known); `tool_call/cancel` and `terminal/cancel` sent only while the item allows it (nothing on the wire otherwise; ended or exited, refused), the agent's refusal its error, the confirmation its final status or exit status; a close stopping what was listed; terminal output decoded chunk by chunk; a build ending and a wake-up's follow-up while idle; idle told again before a prompt's work starts not ending its turn; a sub-agent's own list and terminal. `v2_shapes.rs`, a hand-written v2 agent: whole messages replacing and clearing, content appended to a tool call, `paused`, a permission about a command, a turn failing with its error, the echo of the user's prompt before or after its answer, the idle state before the prompt's answer, a turn the agent never ends ended by `stop`, by closing or deleting its session, or by the end of its output, patches leaving a compaction's status and a usage's cost unchanged or clearing the cost (`null`); an agent answering another version or `-32022` and exiting at once, still refused (`UnsupportedVersion`). In-process through a pipe (the updates and session states in order, a turn ending when the connection stops, cancels, errors, what the client advertises, what the agent reports, signing in and out, an unknown session; permission requests and questions waiting for the user's answer, answers refused by field, a turn cancelled or a session stopped answering them "cancelled", a request the agent withdraws, a URL question refused; config options with the session and set (values not offered refused unsent, options depending on each other), plans, slash commands, usage, notices and compactions keeping what this version does not know, the session's title as a patch, a cancelled turn's unfinished tool calls; every kind of prompt block received exactly (binary data through base64, an image of megabytes whole, a hash of the bytes), a prompt refused before anything is sent for each prompt capability not advertised, a block ACP does not allow, or one too large; and, hand-written, the fake agent refusing (`-32602`) an image it did not advertise, an answer in another protocol version, refused, and the order of `session/cancel` and the answers on the wire), and as a process (stopping or dropping a connection ends the agent and a process it started, checked in `/proc` on Linux; a missing program; a crash mid-turn, with the end of its standard error, also after the prompt's answer: the prompt `crash-on-cancel` crashes once the turn is cancelled, so the client has read everything before). `fake-agent --sign-in <file> [--logout]` needs signing in, kept in `file` across processes; `--config-options` gives sessions config options; `--state <file>` keeps its sessions across processes, `--resume`, `--list` (two per page), `--close`, `--delete`, `--system-prompt` and `--additional-directories` advertise and implement them (what is not advertised is refused), the prompts `setup` and `prompts` say what a session was opened or resumed with and every prompt it received, `--pid-file <file>` records its processes; the prompts `env` (its environment), `tool <text>` (a tool call with the text as its input and content) and `run <program> [args…]` (runs it in its folder, a tool call with what it printed); `--image`, `--audio` and `--embedded-context` advertise prompt capabilities (a block not advertised is refused `-32602`), and the prompt `content` says what the prompt held, block by block (kinds, MIME types, sizes, a hash of the bytes). Sub-agents, to a client advertising them: the prompts `subagents` (a child, its grandchild and a second child; messages between sessions both ways; a tool call naming the child; usages each including the children's; states running then idle, one failed), `subagent-ask` (a permission and a question of the child), `subagent-wait` (a cancellable child and another, waiting for the child's cancel or the parent's), `subagent-misbehave` (an update before its announcement, a child announced again by another parent, a session announced as its own child, an event and a request for a session never announced), `subagent-claim <id>` (another session's id claimed), `subagents-again`, `cancels` and `misdirected` (what the client sent for a child: nothing but an allowed cancel); `--subagents-at-resume` announces them again when a session is resumed, ancestors first. Through the engine, the config options set are set again on the agent's next session, in its order, from the same store; sessions are stored with their transcript (in order, chunks grown into their message, tool calls patched, a v2 patch leaving a compaction's status and a usage's cost as they were, `null` clearing the cost) and its changes published; the system prompt goes with the session or before the first prompt, once, even across a resume; after a restart, sessions are detached and resume with the same directories and system prompt; an agent that cannot resume leaves history; sub-agents stored under their parent with their own transcript, usage and requests, the agent speaking only for its session and the children it announced (a request about another dismissed, another session's id never taken), a child cancelled only while it allows it and never prompted, closed, resumed or deleted, its activity forgotten by a close or a resume of its parent until told again, deleted with its parent; closing and deleting with and without the agent's support; the agent's sessions listed page by page and imported; every agent process started ended (its pid file, `/proc`); a prompt with an image and a link sent and stored, the image read back on demand; one the agent does not take refused, neither sent nor stored, claiming no system prompt; the system prompt before a prompt starting with an image. Sessions working in git (`crates/engine/src/tests/git.rs`, `crates/engine/src/git/tests.rs`), against real git and a bare repository as the forge (a `file://` URL; never the network, never a real token; a scratch `HOME`, `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_NOSYSTEM=1` keep the user's git configuration out, also for the fake agent's git, through `agents.toml`): a worktree at a pull request's head (`refs/pull/7/head`), at the default branch, or the clone itself; a start that fails leaving no worktree, branch or ref; the agent's environment (the fake agent's prompt `env`) without any token, in any form, and no token in any file afterwards; the environment git is given (the command built, and on Unix a wrapper standing for git writing down what it received): the token only as `http.<forge URL>.extraHeader`, credential helpers reset, with `GIT_TERMINAL_PROMPT=0`, hooks off, never in an argument; what git says redacted; snapshots holding untracked files but not ignored ones, touching neither `HEAD`, the index, the working tree nor a branch, none when nothing changed, diffs between them, what the agent commits in its first turn in the first (from where the session started); a token connection that did not connect or has no token reaching nothing, a public one reached without; a git writing past its limit ended at once; background work ending while idle (the fake agent over v2: `background-write <file>` and `background-batch <file>`, writing in its folder once the test creates `<file>`; `background-build`): a snapshot holding what a terminal wrote before exiting, none when the list empties with nothing changed, one for several items ending together, none once a turn started before it was taken, none for an agent speaking v1, a list not known or a session without a worktree, the debounce held and released by the test (no sleep); the batching itself (`git::background`: one batch, joined, cancelled by a turn, waiting while the agent works, a former agent ignored, a session forgotten once done); a worktree path out of the root (`..`, a link) refused, one whose branch is gone removed; deleting a session removing its worktree, branch and snapshots, never the clone, a detached one keeping it; pushing (never forced) and opening a pull request through a fake connector, both logged; links offered at a turn's end from a tool call (the fake agent's prompt `tool <text>`) and from a branch the agent pushed (`run git push …`), looked up through the fake connector, linked or dismissed. GitHub's and GitLab's pull or merge requests of a branch and opening one are tested on recorded responses. The store's tests check that a prompt's payloads are stored once per content, gone with their last block, and never read with a transcript. Background work through the engine: the latest list stored per session, a tool call and a terminal cancelled through it (a sub-agent's through its tree's agent), confirmed and stored, a terminal's output read on demand, a close stopping what was listed, a wake-up's follow-up stored, an agent speaking v1 refused; the writer folding a terminal's output into one record holding no more than the store keeps, and only the latest list. The store's: the list kept apart from not reported, a tool call's capabilities patched, terminals as entries patched with their output apart, only its last 256 KiB kept (one large chunk too), windows never reading it, the queries' plans, background work forgotten with a session's activity, a database at the fifth migration. The engine's tests configure it in a temporary `agents.toml` and find the binary next to their own, so they need a workspace build (`cargo test --workspace`). [Recorded sessions](#agent-recordings) are replayed by `fake-agent --replay`, strictly: a client sending something else than recorded fails with the difference. End to end, sessions recorded with the recorder against `fake-agent` (a permission request and a question answered; config options set with `:set`, commands, usage and a plan; a session resumed by another process; a prompt with an image and a resource link; sub-agents, their messages, and a child's permission request and question answered; background work over v2, a tool call and a terminal cancelled on their own, a turn cancelled with work listed, the session closed) replay with the same updates when the connection answers and sets the same way | Linux, macOS, Windows |
| Interaction | `#[gpui_kit::test]` with gpui-kit's `test-support`: open the real window, find elements by id, check role, label and key bindings (`crates/gargouille/tests/ui.rs`) | Linux, macOS, Windows |
| Visual | Every component story, light and dark, rendered offscreen and compared with a reviewed golden image | Linux (CI job `visual`) |
| Smoke | `cargo xtask smoke`: the app prints `gargouille <version>` for `--version` and its installation for `update --info`, starts, and logs `window opened` within a minute, with no panic or error. With `--packaged`, the app runs from its [package](packaging.md), installed (macOS: `MacApp`, Windows: `WindowsInstaller`) | Linux (the binary, on Xvfb), macOS and Windows (packaged); CI job `smoke` |
| Update | `cargo xtask update-e2e`: version 0.0.1 and 0.0.2 are built, packaged and signed with the test key; 0.0.1 is installed and must refuse a package signed for another file, and one signed as another version than the manifest advertises; then `gargouille update --yes` must leave 0.0.2 installed ([updates](updates.md)) | macOS (CI job `update`, required); Windows (workflow `update-e2e.yml`, nightly and on demand) |
| Flatpak | `cargo xtask flatpak`: the Flatpak builds, passes `flatpak-builder-lint` (manifest and repository), installs, and the installed app reports its version, `install Flatpak` and `updater off` ([packaging](packaging.md#the-flatpak)) | Linux (CI job `flatpak`) |

## Agent recordings

Agent sessions are tested on recordings of real ones, without an API key. A recording is JSONL
in `crates/agent/tests/recordings/<agent>/`: a header (format `version`, the agent's name and
version, the scenario), then every JSON-RPC message in the order seen, with who sent it and when
([format](../crates/agent/tests/recordings/README.md)).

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
(GitHub, GitLab, Anthropic, `sk-`, Slack, AWS, Google, JWT) `{secret}`; the recorder prints what
it replaced. Then read the whole file before committing it.

## Visual tests

`crates/ui/tests/visual.rs` renders each entry of `gargouille_ui::stories::stories()` in both
themes and compares it with `crates/ui/tests/goldens/<story>-<light|dark>.png`.

What makes an image reproducible:

- **The renderer:** Mesa's software Vulkan (lavapipe) from one pinned build, wgpu's
  [`gfx-rs/ci-build` build31](https://github.com/gfx-rs/ci-build/releases/tag/build31)
  (Mesa 26.2.6), checked against its SHA-256 digest. It is the only Vulkan driver the test sees,
  and its vector width is fixed (`LP_NATIVE_VECTOR_WIDTH=256`). It needs `libLLVM.so.22.1`.
- **The fonts:** Inter (Regular, Medium, SemiBold) and JetBrains Mono, bundled in
  `crates/ui/assets/fonts` (SIL Open Font License).
- **The rest:** the versions in `Cargo.lock`, no motion, the story's fixed size.

The comparison allows a difference of 2 per colour channel, and up to 16 pixels beyond it
(`TOLERANCE` in `visual.rs`). On a mismatch, the rendered image goes to
`target/tmp/visual/actual/` and the difference, with differing pixels in red, to
`target/tmp/visual/diff/`. CI uploads both as the `visual-images` artifact.

### Changing a component

1. Change it, push, and let the `visual` job fail: it reports which images differ.
2. Look at the `visual-images` artifact of that run (`actual/` and `diff/`).
3. If the new images are right: `cargo xtask bless --from-run <run id>` copies them into
   `tests/goldens/` (it uses the [GitHub CLI](https://cli.github.com)). Commit them: a changed
   golden is reviewed like code.

A new story has no golden: its first run fails the same way, and is blessed the same way.

### Running it locally

`cargo xtask visual` downloads the pinned Mesa build into `target/` and runs the test with it.
It needs a Linux host providing `libLLVM.so.22.1`, like the CI runner (Ubuntu 26.04). Goldens
come from CI only: images rendered by another Mesa or a GPU are not blessed.

To look at images while changing a component, without the pinned Mesa:
`cargo test -p gargouille-ui --features test-support --test visual` renders every story with the
host's Vulkan driver into `target/tmp/visual/actual/`. The images are close to CI's, not equal:
review them, never bless them.

Windows has no offscreen renderer in gpui-kit, and macOS draws through Metal: neither renders
goldens.
