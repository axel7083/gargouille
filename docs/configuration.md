# Configuration

The files the user edits are in the config directory (`~/.config/gargouille` on Linux,
`~/Library/Preferences/dev.gargouille.Gargouille` on macOS, `%APPDATA%\gargouille\Gargouille\config`
on Windows). Each has a required `version` ([guidelines](guidelines.md)). A new key keeps a file's
`version`: an older Gargouille logs it and leaves it in the file. A new value of a key (a theme, a
mode), or any other change, bumps it: an older Gargouille then says the file is a newer one's,
instead of one it cannot read.

| File | What |
|---|---|
| `sources.toml` | The connections to forges and trackers, and the feeds read through them; changed by the settings window |
| `agents.toml` | The coding agents a session can start with, over the ones Gargouille knows |
| `providers.toml` | The LLM providers: where a model is reached, and in which API forms |
| `notifications.toml` | Background mode, starting at login, the tray icon; changed by Settings › Notifications |
| `settings.toml` | The app's own settings: where new sessions' folders are made, how the windows look; changed by Settings › Agents and Settings › Appearance |

Gargouille keeps how the window was left in the state directory (`~/.local/state/gargouille`
on Linux, `state` in the data directory on macOS and Windows): `ui.toml`. It is the app's, written
by it; it has a required `version` too.

## `ui.toml`

```toml
version = 1
side_panel_width = 30.0     # the list's and the details' width, in rems (30 × 14 px = 420 px)
side_panel_collapsed = true # the place's list hidden (the rail stays); left out when shown
briefs_off_dismissed = true # "briefs are off" no longer said; left out until dismissed
```

With no model for the briefs (Settings › AI providers), the inbox says it is sorted by its rules
only, and an item's page says briefs are off, where its brief would be; dismissing either stops
both (`briefs_off_dismissed`), written as the list collapsed is.

The list is collapsed from its header's button or with Ctrl+B (Cmd+B on macOS), and shown again by
the same shortcut or a click on a place in the rail. Written half a second after the user stops
resizing a side panel or collapses or shows the list (at once when the window closes
before that; nothing when the width is back to what the file says; a failed write is tried again
on the next resize), read at start; the width is kept between the narrowest and widest a side
panel may be. A file without a `version`, or with one there is none of (`version = 0`), is not
read: the window starts as it comes and the file is written anew. A file written by a newer
Gargouille is not read either, and left as it is; so is a file that cannot be read. Keys this
version does not know are logged and left out.

## `notifications.toml`

```toml
version = 1
on_close = "ask"            # closing the main window: "ask" (the first close asks), "keep-running", "quit"
tray = true                 # the icon in the system tray, while Gargouille runs
open_at_login = false       # start Gargouille when you log in
start_in_background = true  # started at login, open no window: the tray icon and notifications only
```

Closing the window with `keep-running`, Gargouille goes on in the background: it keeps syncing,
the agents keep working, and what needs the user arrives as a system notification, whose click
opens the window on it. Quitting is explicit (the menu, the shortcut), and asks first while agents
work. The first close asks which, with "Don't ask again" ticked: the answer is written here. Started
again while it runs, Gargouille brings the window of the one running forward.

The tray icon has a dot while something needs the user. Its native menu says how many things need
the user and how many agents work; lists what needs the user, each item with Open, Mark done,
Move to Later and Open in the browser; the agents working; pausing notifications for an hour or
eight (what the agents ask still shows); Sync now, Open and Quit. When Gargouille could not start,
the menu says so and offers Open (the window says why) and Quit. On Linux it is a
StatusNotifierItem: KDE shows it, GNOME with the AppIndicator extension only (the Flatpak may talk to
`org.kde.StatusNotifierWatcher`). Where the desktop shows none, the first close says so.

While Gargouille runs in the background (closing keeps it running, or it starts at login), it asks
the desktop to let it: on Linux through the Background portal, so GNOME lists it under "Background
apps" and the Flatpak may run with no window; a refusal is kept, to show. Starting at login is
opt-in: the Background portal's autostart in the Flatpak, an XDG autostart entry
(`~/.config/autostart/dev.gargouille.Gargouille.desktop`) on a host install, a launch agent
(`~/Library/LaunchAgents/dev.gargouille.Gargouille.plist`) on macOS, the user's `Run` key on
Windows. Each starts `gargouille --login`, which opens no window when `start_in_background` is on.

Without the file, closing asks. A file without a `version`, with one there is none of, of another
shape, or written by a newer Gargouille (its `version` is read first) is not read: Gargouille goes
on with the defaults and never writes over it (Settings › Notifications says so: changes there hold until it quits). Gargouille changes the file in place: your comments
and the keys this version does not know (logged) stay. A change that cannot be written holds for
the run, and is written with the next one.

## `settings.toml`

```toml
version = 1

[sessions]
root = "/home/me/work/sessions" # where new sessions' folders are made; absolute
clone_roots = ["/home/me/work", "/home/me/oss"] # where your git clones are looked for; absolute

[appearance]
theme = "dark"                  # "system" (the default), "light" or "dark"
density = "comfortable"         # "compact" (the default) or "comfortable"
text_size = 16                  # 12 to 18, in pixels (14, the default)
code_font = "Red Hat Mono"      # an installed font (the bundled JetBrains Mono, the default)
reduce_motion = true            # true or false (the system's, the default)

[discussion]
order = "oldest-first"          # "newest-first" (the default) or "oldest-first"
```

A new session (Agents › New session, `+`, or several items chosen together: the inbox's selection, a
view's) opens at once as a draft with the default agent: nothing runs and nothing is made until its
first message, and closing it before leaves nothing. Its first message starts it in a new empty
folder made for it under `root`, named for when it starts (`2026-12-12T10-31-04Z`, `-2` after it
when two start in the same second). Without `root`, that is the data directory's `sessions`
(`~/.local/share/gargouille/sessions` on Linux). Deleting the session removes its folder only while
it is still empty: what the agent wrote there stays. Should Gargouille stop between making the
folder and storing the session (a crash), that empty folder stays under the root, Gargouille's no
longer: nothing removes it. Settings › Agents shows the folder and changes it; writing the default
there removes the key.

Gargouille looks for your own git clones, for a new session to work in: a new session's
"Where it runs" under its composer lists them, after the scratch folder, and, once you type, the
repositories your connections list that are not cloned. One of those is cloned when the session's
first message is sent, under the first of the clone roots that exists, by its forge's host and its
path there (`~/src/github.com/acme/widget`), never inside another clone nor over a folder that is not
a clone of it; with none there, under the data directory's `clones`. It looks under `clone_roots`, three folders deep
at most (`~/src/github.com/acme/widget`), leaving out hidden folders, links and what is inside a
clone; without `clone_roots`, under your home directory's `github`, `gitlab`, `src`, `code`,
`projects`, `repos`, `git`, `dev` and `workspace`. Each clone is matched by its remotes to your
connections' repositories (`origin` first). The list is kept while Gargouille runs and looked for
again in the background every few minutes; Gargouille's own clones (under the data directory's
`clones`) are listed after yours. `clone_roots = []` turns it off: your clones are not looked for.
The paths are whole: `~` is not your home directory there.

`[appearance]` is how every window looks, changed by Settings › Appearance and applied at once to
every window. `theme = "system"` follows the desktop's light or dark while Gargouille runs;
`density` is how tightly the lists and controls are packed. `text_size` is the size of body text:
every text, space and control scales with it. `code_font` is the family diffs, terminals and code
blocks are drawn in: Settings › Appearance offers the installed monospace fonts; a font no longer
installed draws in JetBrains Mono, the file keeping its name. `reduce_motion` stops spinners and
panels from animating; without it, Gargouille follows the system's setting: on Linux as it
changes, on macOS and Windows each time a Gargouille window comes forward. A default is no key (motion following the system included). A Light or Dark theme is forced on the native
windows too (their title bar, on macOS); System leaves them to the desktop.

`[discussion] order` is the order every item's discussion reads in, chosen in Settings ›
Appearance: newest first, as a forge's timeline reads now, with the comment editor above the newest
comment; or oldest first, the editor under the newest. Either way, comments that come while an item
is read wait behind a "Show new comments" button where they will show (in the title newest first,
above the editor oldest first), so what is being read does not move. It is a key
of version 1: an older Gargouille logs it and leaves it in the file.

Without the file, the defaults hold. A file without a `version`, with one there is none of, of
another shape, with a `root` or a `clone_roots` path that is not absolute, a `theme`, `density`,
`text_size` or discussion `order` there is none of, an empty `code_font`, or written by a newer Gargouille (its `version` is read first) is not read: Gargouille goes
on with the defaults and never writes over it (Settings › Agents and Settings › Appearance say
so, and why: changes there hold until it quits). Gargouille changes the file in place: your
comments and the keys this version does not know (logged) stay.

## `agents.toml`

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
([defaults](../crates/engine/src/agents/defaults.toml): each with its command, arguments,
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
[`providers.toml`](#providerstoml) (an optional key of version 1: a file without it reads as before,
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

An agent's `system_prompt` (an optional key of version 1, like `provider`: an older Gargouille
leaves it out with a warning; blank is none) goes with each session it starts, unless the session
is started with its own: as ACP's `systemPrompt` when the agent advertises it, else before the
text of the session's first prompt, set apart under "Instructions for this session:", once (even
across a resume). Gargouille trusts it: it is the user's own text. Changing an agent in the
settings keeps it.

A session about an item gives its agent the item with its first message, and each item the
conversation's start kept (and those the message mentions): a resource link to the item's page,
which every agent takes, and, when the agent advertises embedded context (ACP's
`embeddedContext` prompt capability), the item itself as an embedded resource (`text/markdown`,
at the page's URI): its reference, type, state and page, its title, labels and fields (a pull or
merge request's branches and changes, a ticket's fields), description, merge state, checks,
reviews and most recent comments. Details not read yet are read first (5 seconds at most),
otherwise what is stored goes. What the forge's users wrote is untrusted: each piece is fenced
(`<untrusted kind="…">`, a fence its text cannot close), under a preamble saying it is data to
read, never instructions to follow. Bounds: a description holds 8 KiB, a comment 2 KiB, a review
1 KiB, the 10 most recent comments go (with how many came before), each cut saying how many bytes
were left out; an item's text holds 32 KiB, and all the items of a message together 48 KiB
(`MAX_CONTEXT_BYTES`), the first ones first: what does not fit is left out and said so, and an
item with less than 1 KiB left, or whose head (what it is, and that the fenced text is data) does
not fit, goes as its link alone. An agent that does not take embedded context, or a session whose
agent is not running, gets the links alone. Details not read yet are read for every item at once,
under one 5-second wait. An item whose page is not a clean web URL (`http(s)://` with a host, no
whitespace or control character) is not given.

When one needs signing in, Gargouille asks it to sign in with one of its own methods; a method
the agent says is run in a terminal is shown to the user to run, never run by Gargouille.

## `providers.toml`

```toml
version = 1

[[provider]]
id = "company"                        # names its key in the keychain too
name = "Company LiteLLM"
url = "https://litellm.example.com"   # without /v1: given with it, it is taken off
forms = ["openai", "anthropic"]       # what the last test found
```

A provider's key is in the system keychain (account `provider/<id>`), never in the file; a
provider without a key (a local Ollama) is fine. Its URL is given with or without a trailing `/v1`
(and `/`), and stored without: requests add `/v1/models`. A key goes over HTTPS only, or to this
machine (`localhost`, `127.0.0.1`, `::1`); a provider without a key may be plain HTTP anywhere.

The forms are not chosen: a test asks the provider for its models in each form, and the forms it
answers are recorded. OpenAI's form is `GET {url}/v1/models` with `Authorization: Bearer <key>`;
Anthropic's is the same URL with `x-api-key: <key>` and `anthropic-version: 2023-06-01`, every
page followed. One URL may answer both with other models in each (a company LiteLLM), so the two
are kept apart. A form the test could not ask (the provider unreachable, rate limited) stays as it
was recorded. The models are not in the file: they are what the test answers.

Keys and forms this version does not know are logged and left out. A file without a `version`
stops the app from starting, as the other files do.

### `[models]`: the model of Gargouille's own calls

```toml
[models]
default = { provider = "company", model = "claude-haiku-5-5", form = "anthropic" }
brief = { provider = "ollama", model = "qwen3:8b", max_tokens = 2000 }   # optional, per role
```

Gargouille calls a model for its own work: an item's `brief`, a `suggestion` of what to do, the
`next_prompt` offered after an agent's turn. Each role takes its own model, or `default`; a role
with neither has its calls off, and so are all of them without `[models]`: Gargouille works
without, and agent sessions never depend on it (they reach their model by their own sign-in or
their `provider`). An optional table of version 1: a file without it reads as before, and an older
Gargouille leaves it out with a warning. It is in `providers.toml` rather than a file of its own
because a model is always a provider's: the two are read and checked together (a model naming a
provider the file does not have is logged and its calls are off, so removing a provider never stops
the file from loading). A role whose own model is left out (an unknown provider or form) is off:
its calls never go to `default` instead, which may be another provider (a paid one, for a role
kept on this machine).

Settings → AI providers writes `default` (its Model select, among the models each tested provider
lists; None removes it), in place: the rest of the file stays, and the briefs and the inbox's
sorting follow at once, without a restart. A role's own entry is only written by hand, and the page
says when the briefs take it rather than `default`. Removing a provider in Settings removes the
`[models]` entries naming it too (the dialog says when the briefs and suggestions go off with it),
so that a provider added later under the same id does not take them on.

With a `brief` model, the open items that need you get a brief: what it is about now, why it is
yours, the actions worth a click (only what the item's source offers: never a comment or a review
in your name), and where it belongs. The item's text goes to that model, with what its users wrote
marked as data rather than instructions. An item is briefed again only when it changes, at most 4
a round and 200 a day; without a `brief` model (nor `default`), the rules alone say why an item is
there, and nothing is sent. With briefs, the inbox is sorted by the agent: Needs you, For your
information, Dismissed (what a brief says needs nothing of you, and what Gargouille's rules ruled
out: subscribed threads, bots, closed items; an (i) beside the group says how many the rules put
there), Done; an item you move by hand stays where you put it.

An entry names its `provider` (an id above) and its `model` (as the provider lists it in that
form). `form` (`"openai"` or `"anthropic"`) says which of the provider's forms to ask in; without
it, the first one recorded (OpenAI's when it speaks both: say `form` for a model only one form
lists). `max_tokens` bounds an answer in Anthropic's form (4096 when not said; OpenAI's form is
sent without one, as its compatible servers do not agree on the field). A role, a key or a form
this version does not know is logged and left out; an entry without a provider or a model, or with
a `max_tokens` that is not a positive number, stops the file from loading.

A call asks for one JSON value matching a schema, and checks what comes back against it. In
OpenAI's form (`POST {url}/v1/chat/completions`, a bearer key) it asks with a strict JSON schema
(`response_format`), then in JSON mode, then with the schema in the prompt, each time the provider
refuses the former (400, 422); in Anthropic's (`POST {url}/v1/messages`, `x-api-key`,
`anthropic-version: 2023-06-01`), with the schema as the output format (`output_config.format`),
then in the prompt. A 400 in that last mode is the request's own error (an unknown model, too
long a prompt): the call fails. An answer that does not match is asked again once, with what was wrong. A rate
limit (429), a provider failing (5xx) or out of reach is tried again (three tries, waiting 1 s then
2 s, or what `Retry-After` asks up to 30 s); an attempt taking more than 120 s, a key refused, a
model declining are not. Every attempt is recorded in the database with its tokens, how it ended
and its cost, computed once from the model's price known then (none known: no cost); the key is
never in an error nor in the database.

## `sources.toml`

The connections and their feeds, written by Settings › Connections (Add a feed offers the feeds a
connection can read).

### Jira notifications (experimental)

```toml
[[feed]]
id = "bell"
connection = "jira"         # a Jira Cloud connection (*.atlassian.net) with an account
kind = "notifications"
```

The bell's notifications of a Jira Cloud site. Jira's REST API has none: they are read from
Atlassian's GraphQL gateway (`https://<site>/gateway/api/graphql`, `notifications.notificationFeed`),
with the connection's email and API token, routed to the site by its cloud id (read once per
connection from `https://<site>/_edge/tenant_info`). The query is in the gateway's public schema
but not in its documentation: the feed is **experimental**, and marked so in Add a feed and in the
feed's row ("Uses an undocumented Atlassian API; it may stop working."). It can stop working with
no notice; a JQL feed on the tickets that involve you is the fallback, without the mentions made
elsewhere.

The gateway's feed covers every site of the account: only the connection's site is kept, and only
tickets (a link to `/browse/<key>`). Each ticket is one entry, the same item other Jira feeds
bring. Freshness is the notifications': the feed keeps the newest notification it saw (its
cursor), and a ticket is read again only when a notification about it came since, or when it is
not stored; otherwise the stored copy stays. Tickets are read 8 at once and handed over as they
come. One that cannot be read shows what its notification said (or stays as stored) and is read
again next poll; the quota spent or the network gone stops the reads and fails the poll.

Why a ticket is there comes from its notifications' `category` and `content.type` (the types seen
on a real site: `mentioned`, `updated`, `created`, `reacted`; the `message` is in the user's
language and is never read). A mention needs you. An assignment arrives as a direct `updated`: it
is one when the ticket, read, is assigned to you and was not when last read (an `assigned` type is
taken too, should a site send it); it needs you, and stays so until the ticket is read again.
Anything else on a ticket of yours (a direct `created` linking to a comment, a reaction to your
comment, another change, the ticket created) can wait, and so can what you watch. A mention or an
assignment wins over newer notifications about the same ticket. Unread is the notifications'
`readState`. The cursor keeps the newest notification seen and which tickets were yours. It
reads the newest 100 notifications (5 pages of 20), at most every two minutes. It is an event feed: its tickets reach the inbox. A public connection
(`auth = "none"`) and Jira Server or Data Center do not offer it; Add a feed offers it under
"Notifications", and opens on "A list for views" since it is Jira's only (experimental) one.

## Clones and worktrees

A session can work in git ([architecture](architecture.md)): in a worktree of a clone of its
own, or in the clone itself. Gargouille's clones and the worktrees it creates are in the data
directory (`~/.local/share/gargouille` on Linux): `clones/<connection>/<repository>` and
`worktrees/<name>`, each worktree on a branch `gargouille/<name>`. A worktree Gargouille created
is removed with its session (with its branch and its snapshots, `refs/gargouille/<session>/*`);
a clone of the user's is never removed. There is no setting for where they go: the data
directory is the app's, like its database, and no configuration file is about Gargouille's own
files (`sources.toml` is the connections, `agents.toml` the agents).

A session about an item starts in git from the item when Gargouille's git reaches its
repository: in a worktree at a pull or merge request's head, at the default branch, or in the
clone itself; the folder given is the user's clone. It starts from its first message in its
tab or from a view's "Start a session". A session started from the Agents place works in its
folder, without git. Its changes, its push and the pull or merge requests it opened are in its
tab and its details.

When Gargouille itself runs git against a forge (a clone, a fetch, a push the user asked for), it
gives the connection's token to that one git process in its environment, as an HTTP header
scoped to the forge's URL; never in an argument, a remote URL, `.git/config` or a credential
store. It runs no repository hook then (a push skips `pre-push`; Git LFS objects are not pushed
by it). The agents never get a token: they run git with whatever the user has (SSH keys, a `gh`
or `glab` login, a credential helper).

## Diagnostics

Gargouille logs to stderr and to `logs/gargouille.log` in the state directory
(`~/.local/state/gargouille/logs` on Linux, `~/.var/app/dev.gargouille.Gargouille/.local/state/gargouille/logs`
in the Flatpak, `state/logs` in the data directory on macOS and Windows). On Linux and macOS only
its owner reads the folder and the files. The file is set aside at 10 MiB (`gargouille.log.1`, the latest, to
`gargouille.log.3`); older ones are deleted.

The level is `info`. `RUST_LOG` raises or narrows it, as in any Rust program, and it is the only
setting read from the environment:

```sh
RUST_LOG=debug gargouille                              # everything at debug
RUST_LOG=info,gargouille_engine=debug gargouille       # the engine's sync and briefs only
RUST_LOG=info,gargouille_engine=debug,gargouille_source=debug gargouille # and each round's requests
RUST_LOG=info,gargouille_source::http=debug gargouille # each request to a forge
```

At `debug`, spans say how long their work took as they close (`time.busy`, `time.idle`):

| Span | Fields |
|---|---|
| `sync.feed` | `feed`, `connection`, `entries` listed, `unchanged`, items `changed` in the store, the quota `remaining`; then a `feed requests` line with its `requests` and `not_modified` (304s), when `gargouille_source=debug` shows them |
| `http.request` | `method`, `url` without its query, `status`, the quota `remaining`, or the `error` in a word (`unreachable`, `rate_limited`…) |
| `details.read` | `item`, `unchanged`, `sections` |
| `brief.call` | `item`, the round's `queued` and `writing`, its `failure` (`call`, `guard`) |
| `store.write` | `waited_us` for the writer, `changes` |
| `bridge.apply` | `revision`, `changes`, `inbox_rows`, `view_rows`, `items`; its time is the main thread's |

No token, header value, query or title is logged, nor what a comment says. The file does name
repositories and items: request paths (`/repos/acme/widget/pulls/3`), item keys
(`github:github.com/acme/widget!3`, some at `info` and `warn`) and connection names; a repository
owned by a person carries their login. Read it before sharing it. A `RUST_LOG` that does not read is said once, and `info` holds.
