# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

**The backend never depends on gpui.** The backend crates (`gargouille-model`, `-source`, `-api`, `-service`, the source kinds (`-github`, `-gitlab`),
`-store`, `-engine`, `-platform`) are shared by the desktop app and the command-line client (`gargouille-cli`);
`cargo xtask check-deps` fails if one of them reaches a gpui crate, even indirectly. Only the
desktop crates (`gargouille`, `gargouille-ui`, `gargouille-update`) may.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille` | The app: setup (identity, fonts, theme), commands and key bindings, the main window, `gargouille update`; strings in `locales/ui.yml` ([decision](decisions/0003-i18n.md)). Modules: `state` (the bridge to the engine), `inbox`, `item`, `status` (the status bar) |
| `gargouille-ui` | Components on top of gpui-kit ([design](design.md)); feature `stories` and the `gallery` binary to review them; feature `test-support` renders stories offscreen for the [visual tests](testing.md) |
| `gargouille-update` | The app updating itself: `UpdateState` (what the UI shows), the `Updater` trait and cargo-packager's implementation, the update channels and keys ([updates](updates.md)) |
| `gargouille-cli` | `gargouille-cli`: the engine from a terminal: `connections add/list/token/test`, `sync`, `inbox`, `done`, `watch`, and `serve` (the local service). Tokens are only read from a pipe, never typed in clear. Not in the Flatpak |
| `gargouille-api` | The contract between `gargouille-cli serve` and its clients: endpoints, events, the SSE framing, the API version ([api](api.md)) |
| `gargouille-service` | `gargouille-cli serve`: the engine as a local service, answering the API on a socket only the user can reach (a unix socket in the runtime directory, a named pipe on Windows; never TCP), with the event stream and replay from a revision |
| `gargouille-engine` | The backend facade: owns a tokio runtime, the store and a connector per connection (`sources.toml`); syncs feeds, answers queries, performs logged writes, decides what needs the user, publishes changes. Calls return a `Handle` awaitable on any executor |
| `gargouille-model` | Plain types: item keys (`github:github.com/acme/widget!12`), items, details sections, actions, feed entries; fencing of untrusted text |
| `gargouille-source` | The traits a source kind implements (`SourceKind`, `Connector`) and their types; unsupported capabilities have defaults that say so. `http`: the shared HTTP client (conditional requests, rate limits, poll intervals, pagination, error mapping) behind a `Transport`, replaced by recorded responses in tests |
| `gargouille-github` | GitHub and GitHub Enterprise: the notifications feed, pull request and issue details as sections, marking a notification done |
| `gargouille-gitlab` | GitLab, gitlab.com or self-hosted: pending todos and the merge requests that ask for your review as feeds, merge request and issue details as sections, marking a todo done |
| `gargouille-store` | The local database (SQLite, WAL): a rebuildable cache and authoritative user data; revisions and recorded changes |
| `gargouille-platform` | The app's identity, where its files go, how it was installed, secrets in the system store; the only crate that reads the environment |
| `xtask` | Repository tasks: `check-docs`, `check-deps`, `visual`, `bless`, `flatpak`, `package`, `smoke`, `update-e2e`, `set-version` |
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
- **The status bar** follows `engine.status()`: reading or when last read, the first problem and
  how many others, offline sources, each connection's quota, and "Read now".
