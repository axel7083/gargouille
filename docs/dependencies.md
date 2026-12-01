# Dependencies

A maintained crate beats our own code. Before adding one, check:

- its last release (within a year) and that more than one person can publish it, or that a known
  organisation maintains it;
- its licence (permissive, see `deny.toml`) and `cargo deny check`;
- that it does not duplicate one already in the graph.

Then add a row here, in the same pull request.

| Crate | For | Why this one |
|---|---|---|
| `anyhow` | Errors in `xtask` | The standard for application errors |
| `cargo_metadata` | `xtask`: the workspace's packages | Typed `cargo metadata`, maintained by the Rust tooling community |
