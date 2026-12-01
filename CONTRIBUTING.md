# Contributing

Start with [docs/architecture.md](docs/architecture.md) for the map and
[docs/guidelines.md](docs/guidelines.md) for the rules. Planned work lives in
[issues](https://github.com/axel7083/gargouille/issues) and
[milestones](https://github.com/axel7083/gargouille/milestones), not in `docs/`.

## Build

The toolchain is pinned in `rust-toolchain.toml`; with [rustup](https://rustup.rs) it is installed on
first use.

## Checks

Every commit passes:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check
cargo xtask check-docs
```

CI ([`ci.yml`](.github/workflows/ci.yml)) runs them on every pull request: clippy and the tests on
Linux, macOS and Windows; formatting, `cargo deny`, spelling ([typos](https://github.com/crate-ci/typos)),
workflow analysis ([zizmor](https://docs.zizmor.sh)), rustdoc with `-D warnings` and a link check
([lychee](https://lychee.cli.rs), `lychee.toml`) on Linux.

Actions are official or widely maintained, and pinned by commit SHA with the version as a comment.
Renovate bumps both.

## Rules for a change

- **Docs describe what exists.** A change to a crate or a rule updates `docs/` in the same pull
  request; something not built yet is an issue, not a page.
- **A decision gets a record** in [docs/decisions](docs/decisions/) when it takes effect.
- **A new dependency** follows [docs/dependencies.md](docs/dependencies.md).
- **Commits** follow [Conventional Commits](https://www.conventionalcommits.org).
- **Nothing private** enters the repository: fixtures use `acme/…`, `example.com`, `KEY-1`.

## Toolchain bumps

Renovate opens the pull request for `rust-toolchain.toml`. In the same pull request, set
`rust-version` in `Cargo.toml` to the new minor version and fix the new lints.
