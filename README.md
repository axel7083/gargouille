# Gargouille

A gargoyle carries the rain off the roof, away from the walls, and keeps watch over the cathedral.
Gargouille will do the same with the flood of notifications from GitHub, GitLab and Jira.

**Status: early.** The window has its frame (a rail of places, a list, tabs, a details panel).
Sessions with coding agents (over ACP) run in it, in a worktree of their own when they work on a
repository: their changes snapshot by snapshot, pushed and opened as a pull request on the user's
click. An early inbox and item panel read the sources configured in `sources.toml`
([Configuration](docs/configuration.md)). Run it with `cargo run -p gargouille` (see
[Contributing](CONTRIBUTING.md)). The work is tracked in the
[1.0.0 milestone](https://github.com/gargouille-dev/gargouille/milestone/1).

- [Architecture](docs/architecture.md) · [Guidelines](docs/guidelines.md) · [Testing](docs/testing.md) · [Packaging](docs/packaging.md) · [Updates](docs/updates.md) · [Releasing](docs/releasing.md) · [Configuration](docs/configuration.md) ·
  [Dependencies](docs/dependencies.md) · [Decisions](docs/decisions/)
- [Contributing](CONTRIBUTING.md) · [Reporting a vulnerability](SECURITY.md)

## License

[GPL-3.0-or-later](LICENSE). Versions up to and including 0.1.0 were released under Apache-2.0
([decision](docs/decisions/0006-license.md)).
