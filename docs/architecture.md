# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille-ui` | Components on top of gpui-kit; feature `stories` and the `gallery` binary to review them; feature `test-support` renders stories offscreen for the [visual tests](testing.md) |
| `gargouille-platform` | The app's identity and where its files go; the only crate that reads the environment |
| `xtask` | Repository tasks: `check-docs`, `check-deps`, `visual`, `bless` |
<!-- crates:end -->

`cargo xtask check-docs` fails when this table and the workspace disagree.
