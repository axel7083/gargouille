# Dependencies

A maintained crate beats our own code. Before adding one, check:

- its last release (within a year) and that more than one person can publish it, or that a known
  organisation maintains it;
- its licence (permissive, see `deny.toml`) and `cargo deny check`;
- that it does not duplicate one already in the graph.

Then add a row here, in the same pull request.

| Crate | For | Why this one |
|---|---|---|
| `anyhow` | Errors in binaries and `xtask` | The standard for application errors |
| `cargo_metadata` | `xtask`: the workspace's packages | Typed `cargo metadata`, maintained by the Rust tooling community |
| `gpui-kit` (`=0.12.0`) | `gargouille-ui`: GPUI, its components, icons | The kit the app is built on. Pinned exactly: it pins `gpui-pre`, and a bump is reviewed by hand |
| `etcetera` | `gargouille-platform`: the platform's data, config, state and cache directories | Follows XDG (so the Flatpak sandbox), Apple and Windows conventions; two publishers, released within the year. `directories` and `dirs` have one publisher, and `directories` no release since January 2025 |
| `thiserror` | Error types of library crates | The standard derive for `std::error::Error` |
