# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille` | The app: setup (identity, fonts, theme), commands and key bindings, the main window, `gargouille update`; strings in `locales/ui.yml` ([decision](decisions/0003-i18n.md)) |
| `gargouille-ui` | Components on top of gpui-kit; feature `stories` and the `gallery` binary to review them; feature `test-support` renders stories offscreen for the [visual tests](testing.md) |
| `gargouille-update` | The app updating itself: `UpdateState` (what the UI shows), the `Updater` trait and cargo-packager's implementation, the update channels and keys ([updates](updates.md)) |
| `gargouille-platform` | The app's identity, where its files go, how it was installed; the only crate that reads the environment |
| `xtask` | Repository tasks: `check-docs`, `check-deps`, `visual`, `bless`, `flatpak`, `package`, `smoke`, `update-e2e` |
<!-- crates:end -->

`cargo xtask check-docs` fails when this table and the workspace disagree.
