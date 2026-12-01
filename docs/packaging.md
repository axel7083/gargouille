# Packaging

| OS | Package | Built by | Updated by |
|---|---|---|---|
| macOS (15+) | `Gargouille.app` | cargo-packager, format `app` | the app ([updates](updates.md)) |
| Windows | NSIS installer, per user (no administrator rights) | cargo-packager, format `nsis` | the app |
| Linux | Flatpak (not built yet, [#8](https://github.com/axel7083/gargouille/issues/8)) | flatpak-builder | Flatpak |

```sh
cargo xtask package                       # dev profile
cargo xtask package --profile release     # what a release ships
cargo xtask package --profile ci          # what CI builds
```

`cargo xtask package` builds the `gargouille` binary with the given profile and features, then
runs `cargo packager` on it; the package lands in `target/packages/<profile directory>/`. The
configuration is `[package.metadata.packager]` in `crates/gargouille/Cargo.toml`.

## The cargo-packager CLI

It must come from the same git revision as the updater library (`cargo-packager-updater` in
`Cargo.toml`): the updater only accepts signatures that name the package's version, which only
that revision's CLI writes. `cargo xtask package` reads the revision from `Cargo.lock` and runs
`cargo install cargo-packager --git … --rev <revision> --locked` when that one is not installed.

With `CARGO_PACKAGER_SIGN_PRIVATE_KEY` (and `…_PASSWORD`) set, cargo-packager signs each
package; the release key's secrets are in the GitHub Environment `release`
([updates](updates.md#the-release-key)).

## No AppImage

cargo-packager downloads the tools that build an AppImage (`linuxdeploy`, `AppRun`,
`linuxdeploy-plugin-appimage` from a moving `continuous` release) without checking their hash.
Linux ships as a Flatpak only ([decision](decisions/0004-updater.md)). The NSIS tools it
downloads on Windows are pinned and checked by hash.

## Not yet

No app icon: the packages use the platform's default.
