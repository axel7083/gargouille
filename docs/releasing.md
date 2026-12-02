# Releasing

Gargouille has one version, `[workspace.package].version` in `Cargo.toml`, which every crate
inherits; a release is the tag `v<version>` and its GitHub release. The version and
`CHANGELOG.md` come from the commits on `main`, through [git-cliff](https://git-cliff.org)
(`cliff.toml`) ([decision](decisions/0005-releases.md)).

## The release pull request

[`release-bot.yml`](../.github/workflows/release-bot.yml) runs on every push to `main`. When the
commits since the last tag call for a release, it opens or updates the pull request
`chore(release): v<next>` (branch `release-bot/next`), which:

- sets the version: `cargo xtask set-version <version> <date>` writes `[workspace.package]`,
  `Cargo.lock` and a `<release>` in the Flatpak's metainfo;
- regenerates `CHANGELOG.md`; its body is the new section.

It gets CI like any pull request (the link check skips `releases/tag/v…` pages: the release does
not exist yet).

## From the merge to a published release

1. **Merging the release pull request** tags the commit that set the version, `v<version>`, and
   creates a **draft** GitHub release with the new changelog section as its notes (the next
   `release-bot.yml` run).
2. **The packages are attached to the draft**: the macOS app, the Windows installer, their
   signatures and `latest.json` ([updates](updates.md)). No workflow does it yet.
3. **The release is published**, by hand. It becomes the latest release, where installed copies
   look for `latest.json`: published before step 2, it would offer them nothing to update to.

`v0.1.0` was the first release.

## What a commit does

The squash-merge title of a pull request is the commit, so it is what the changelog says:

| Commit type | Changelog section | Next version (before 1.0) |
|---|---|---|
| `feat` | Added | minor: 0.1.0 → 0.2.0 |
| `fix(deps)` (Renovate) | Dependencies | patch: 0.1.0 → 0.1.1 |
| `fix` | Fixed | patch |
| `perf` | Performance | patch |
| `revert` | Reverted | patch |
| `!` after the type, or a `BREAKING CHANGE:` footer | Breaking changes | minor |
| `docs`, `ci`, `test`, `build`, `refactor`, `style`, `chore` | none | none: no release on their own |

The first release is `0.1.0`. To change an entry, fix the title before merging; an edit to
`CHANGELOG.md` is lost the next time it is regenerated.

## The release app

The workflow acts as a GitHub App installed on this repository only (contents and pull requests,
read and write): what `GITHUB_TOKEN` creates triggers no workflow, so CI would never run on the
release pull request, and only the app may bypass the `release tags` ruleset that protects `v*`
tags. Its client id (variable `APP_CLIENT_ID`) and private key (secret `APP_PRIVATE_KEY`) are in
the GitHub Environment `release-bot`, which only `main` can deploy to. Each run mints a token
that expires within the hour.
