# Architecture

## Crates

Dependencies point down: no crate depends on the one that uses it, or on a sibling's private
modules.

<!-- crates:start -->
| Crate | Role |
|---|---|
| `gargouille-platform` | The app's identity and where its files go; the only crate that reads the environment |
| `xtask` | Repository tasks: `cargo xtask check-docs` |
<!-- crates:end -->

`cargo xtask check-docs` fails when this table and the workspace disagree.
