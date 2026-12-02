# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

**The backend never depends on gpui.** The backend crates (`gargouille-model`, `-source`,
`-store`, `-engine`, `-platform`) are shared by the desktop app and the command-line client (`gargouille-cli`);
`cargo xtask check-deps` fails if one of them reaches a gpui crate, even indirectly. Only the
desktop crates (`gargouille`, `gargouille-ui`, `gargouille-update`) may.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille` | The app: setup (identity, fonts, theme), commands and key bindings, the main window, `gargouille update`; strings in `locales/ui.yml` ([decision](decisions/0003-i18n.md)) |
| `gargouille-ui` | Components on top of gpui-kit; feature `stories` and the `gallery` binary to review them; feature `test-support` renders stories offscreen for the [visual tests](testing.md) |
| `gargouille-update` | The app updating itself: `UpdateState` (what the UI shows), the `Updater` trait and cargo-packager's implementation, the update channels and keys ([updates](updates.md)) |
| `gargouille-cli` | `gargouille-cli`: the engine from a terminal: `connections add/list/token/test`, `sync`, `inbox`, `done`, `watch`. Tokens are only read from a pipe, never typed in clear. Not in the Flatpak |
| `gargouille-engine` | The backend facade: owns a tokio runtime, the store and a connector per connection (`sources.toml`); syncs feeds, answers queries, performs logged writes, decides what needs the user, publishes changes. Calls return a `Handle` awaitable on any executor |
| `gargouille-model` | Plain types: item keys (`github:github.com/acme/widget!12`), items, details sections, actions, feed entries; fencing of untrusted text |
| `gargouille-source` | The traits a source kind implements (`SourceKind`, `Connector`) and their types; unsupported capabilities have defaults that say so. `http`: the shared HTTP client (conditional requests, rate limits, poll intervals, pagination, error mapping) behind a `Transport`, replaced by recorded responses in tests |
| `gargouille-github` | GitHub and GitHub Enterprise: the notifications feed, pull request and issue details as sections, marking a notification done |
| `gargouille-store` | The local database (SQLite, WAL): a rebuildable cache and authoritative user data; revisions and recorded changes |
| `gargouille-platform` | The app's identity, where its files go, how it was installed, secrets in the system store; the only crate that reads the environment |
| `xtask` | Repository tasks: `check-docs`, `check-deps`, `visual`, `bless`, `flatpak`, `package`, `smoke`, `update-e2e`, `set-version` |
<!-- crates:end -->

`cargo xtask check-docs` fails when this table and the workspace disagree.
