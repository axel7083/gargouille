# Packaging

| OS | Package | Built by | Updated by |
|---|---|---|---|
| macOS (15+) | `Gargouille.app` (and a `.dmg` in releases) | cargo-packager, formats `app` and `dmg` | the app ([updates](updates.md)) |
| Windows | NSIS installer, per user (no administrator rights) | cargo-packager, format `nsis` | the app |
| Linux | Flatpak `dev.gargouille.Gargouille`, without the updater | `cargo xtask flatpak` | Flatpak |

```sh
cargo xtask package                       # dev profile
cargo xtask package --profile release     # what a release ships
cargo xtask package --profile ci          # what CI builds
cargo xtask package --profile release --formats app,dmg   # macOS, with the disk image
```

`cargo xtask package` builds the `gargouille` binary with the given profile and features, then
runs `cargo packager` on it (formats `app` on macOS and `nsis` on Windows, unless `--formats`); the package lands in `target/packages/<profile directory>/`. The
configuration is `[package.metadata.packager]` in `crates/gargouille/Cargo.toml`.

## The Flatpak

```sh
cargo xtask flatpak
```

It needs `flatpak` and `flatpak-builder` (the rest comes from Flathub, installed for the user: the
runtime and SDK of `flatpak/dev.gargouille.Gargouille.yml`, and `org.flatpak.Builder` for the
linter). It:

1. compiles `gargouille` with `--no-default-features` (no updater) **inside
   `org.freedesktop.Sdk`**, with the rustup toolchain of `rust-toolchain.toml`: the SDK provides
   glibc and the system libraries the runtime has; the compiler is the same as everywhere else,
   so there is only one Rust version to maintain;
2. builds the manifest, which only installs that binary, the desktop file and the AppStream
   metadata (`flatpak/`), with `flatpak-builder`;
3. lints the manifest and the repository with `flatpak-builder-lint` from `org.flatpak.Builder`,
   as Flathub does, except the checks listed with their reason in `flatpak/lint-exceptions.json`
   (`gargouille.dev` does not serve a site; no screenshots until the app has its first screens);
4. installs the bundle (`target/flatpak/gargouille.flatpak`) for the user, and checks that
   `gargouille --version` and `gargouille update --info` (`install Flatpak`, `updater off`) are
   right.

**Permissions:** Wayland (X11 only as a fallback), the GPU, IPC. No network and no filesystem
access: a test fails if the manifest asks for either.

**Not for Flathub as is:** Flathub builds from source inside flatpak-builder; this manifest
installs a binary compiled beforehand.

## The cargo-packager CLI

It must come from the same git revision as the updater library (`cargo-packager-updater` in
`Cargo.toml`): the updater only accepts signatures that name the package's version, which only
that revision's CLI writes. `cargo xtask package` reads the revision from `Cargo.lock` and runs
`cargo install cargo-packager --git … --rev <revision> --locked` when that one is not installed.

With `CARGO_PACKAGER_SIGN_PRIVATE_KEY` (and `…_PASSWORD`) set, cargo-packager signs each
package; the release key's secrets are in the GitHub Environment `release`
([updates](updates.md#the-release-key)). A release signs its files afterwards, with
`cargo packager signer sign` ([releasing](releasing.md#the-release-workflow)).

## No AppImage

cargo-packager downloads the tools that build an AppImage (`linuxdeploy`, `AppRun`,
`linuxdeploy-plugin-appimage` from a moving `continuous` release) without checking their hash.
Linux ships as a Flatpak only ([decision](decisions/0004-updater.md)). The NSIS tools it
downloads on Windows are pinned and checked by hash.

## The icon

`assets/icon/dev.gargouille.Gargouille.png` (512×512), the MVP's icon. The Flatpak installs it;
the macOS and Windows packages still use the platform's default.
