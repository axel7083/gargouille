# Packaging

| OS | Package | Built by | Updated by |
|---|---|---|---|
| macOS (15+) | `Gargouille.app` (and a `.dmg` in releases) | cargo-packager, formats `app` and `dmg` | the app ([updates](updates.md)) |
| Windows | NSIS installer, per user (no administrator rights) | cargo-packager, format `nsis` | the app |
| Linux | Flatpak `dev.gargouille.Gargouille`, without the updater | `cargo xtask flatpak` | Flatpak, from [our repository](#the-flatpak-repository) |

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
installs a binary compiled beforehand. Releases ship it from [our own
repository](#the-flatpak-repository) instead.

## The RPM (Fedora)

Linux moves from the Flatpak to an RPM ([#1035](https://github.com/gargouille-dev/gargouille/issues/1035)), built, signed and
served by [COPR](https://copr.fedorainfracloud.org), Fedora's build service. Both are here until the
Flatpak is removed.

- `.copr/Makefile` is COPR's "make srpm", which has the network. It runs `.copr/srpm.sh`, which
  makes the source package: the sources of the commit, every crate of `Cargo.lock`
  (`cargo vendor`), and `rpm/gargouille.spec` with its version and release filled in. A commit
  with its version's tag is release `1`; any other is a snapshot, `0.<commit's date>.git<hash>`,
  which the release replaces.
- `rpm/gargouille.spec` builds it **without the network**, with `--no-default-features` (no
  updater: `dnf` updates it).

[Packit](https://packit.dev) asks COPR for the builds (`.packit.yaml`, which has `srpm.sh` prepare
the source package):

- **a published release** is built into
  [`axel7083/gargouille`](https://copr.fedorainfracloud.org/coprs/axel7083/gargouille/), the
  project users install from. The release is published last, so the other packages are built and
  approved before it ([releasing](releasing.md#the-release-workflow));
- **a pull request** is built only when someone comments `/packit build` on it: a build takes about
  two hours. Do it when a change touches the packaging or what the app links to. It goes to a
  project of its own, which users never see.

The project gives Packit the `builder` role and lists this repository in its *Packit allowed forge
projects*; this repository holds no COPR token.

**The compiler is Fedora's Rust**, not the toolchain of `rust-toolchain.toml`. Before raising
`rust-version` in `Cargo.toml`, check that every Fedora version we build for ships it.

Each Fedora version needs its own build: a package built on one may not install on an older one.

To try it without COPR, in a container of the Fedora version wanted, brought up to date first
(`dnf upgrade`):

```sh
make -f .copr/Makefile srpm outdir=/tmp/rpm            # needs the network
dnf builddep /tmp/rpm/gargouille-*.src.rpm
rpmbuild --rebuild /tmp/rpm/gargouille-*.src.rpm       # does not
```

## A native install (developers)

Linux ships as a Flatpak; for a developer's own desktop, `cargo xtask install` installs a native
build like any other app (Linux only, elsewhere it says so):

```sh
cargo xtask install              # release build, then install
cargo xtask install --uninstall  # remove what it installed
```

It copies `target/release/gargouille` to `~/.local/bin/gargouille`, the Flatpak's desktop entry
(`flatpak/dev.gargouille.Gargouille.desktop`, with `Exec=` set to that binary's absolute path) to
`$XDG_DATA_HOME/applications/` and the icon to `$XDG_DATA_HOME/icons/hicolor/512x512/apps/`
(`XDG_DATA_HOME` defaults to `~/.local/share`), then refreshes the desktop and icon caches with
`update-desktop-database` and `gtk-update-icon-cache` when they exist, and lists what it
installed. The app uses the same data directory and keyring as `cargo run`. There is no updater:
run it again after pulling. `~/.local/bin` must be on `PATH` to start it from a terminal.

## The Flatpak repository

Each release adds its Flatpak to an OSTree repository served by this repository's GitHub Pages
site, signed with the project's GPG key, so Flatpak, GNOME Software and KDE Discover update
Gargouille as they update anything from Flathub.

```sh
# Install (the runtime comes from Flathub, added if missing):
flatpak install --user https://gargouille-dev.github.io/gargouille/gargouille.flatpakref
# Or add the repository, then install from it:
flatpak remote-add --user --if-not-exists gargouille https://gargouille-dev.github.io/gargouille/gargouille.flatpakrepo
flatpak install --user gargouille dev.gargouille.Gargouille
```

| URL (`https://gargouille-dev.github.io/gargouille/…`) | What it is |
|---|---|
| `gargouille.flatpakref` | installs the app and adds the repository as the remote `gargouille`; `RuntimeRepo` is Flathub's |
| `gargouille.flatpakrepo` | the repository alone, for `flatpak remote-add` |
| `gargouille.asc` | the repository's public key (as `flatpak/repository.asc`) |
| `repo/` | the OSTree repository: branch `stable`, `app/dev.gargouille.Gargouille/x86_64/stable` |

**How updates arrive.** `flatpak update` (and the software centres, which check every remote the
same way, Flathub or not) reads the repository's signed summary, sees a newer commit of `stable`
and downloads a static delta from the previous version (or from nothing), else the changed files.
Every commit and the summary are signed: Flatpak refuses a repository that is not signed by the
key the remote was added with. The **bundle** attached to each release
(`Gargouille_<version>_x86_64.flatpak`) is built from the repository's signed commit with
`--repo-url` and the public key: installed by hand (`flatpak install --user <file>`), it adds the
repository as the remote `gargouille-origin`, checked against that key, and updates from it like
the others.

**What it keeps.** Each release keeps the last five versions (`--prune-depth 4`), with static
deltas to the newest from its previous version and from nothing; older objects are pruned. To go
back: `flatpak remote-info --log gargouille dev.gargouille.Gargouille`, then `flatpak update
--commit=<commit> dev.gargouille.Gargouille`.

**Hosting: GitHub Pages.** `gargouille.dev` serves no site, so the repository lives on this
repository's Pages site, deployed from the release workflow (not from a branch: git history would
keep every pruned object forever). Pages allows a site of 1 GB and about 100 GB of transfer a
month (soft limits). The bundle is about 20 MB, so five versions plus their deltas stay well under
200 MB; a new install downloads about 20 MB and an update less. Each release rebuilds the whole
site: `cargo xtask flatpak-repo pull` mirrors the published repository's last five versions
(verified against the committed key) before the new build is added, so nothing else stores it.

**Moving it** (to `flatpak.gargouille.dev`, say): publish the same repository at the new address,
then publish the old one once more with `flatpak build-update-repo --redirect-url=<new>/repo/`:
installed remotes follow the redirect and rewrite their URL. Then change `FLATPAK_SITE` in
`release.yml`.

**The commands** (the release workflow's steps, [releasing](releasing.md#the-release-workflow)):

```sh
cargo xtask flatpak-repo pull <repo> --site <url> [--key <public key> --fingerprint <fingerprint>]
cargo xtask flatpak-repo add <repo> --bundle <file> --fingerprint <fingerprint> --version <version>   # FLATPAK_GPG_PRIVATE_KEY, FLATPAK_GPG_PASSPHRASE
cargo xtask flatpak-repo verify <repo> --key <public key> (--fingerprint <fingerprint> | --refused)
cargo xtask flatpak-repo bundle <repo> <file> --site <url> --key <public key>
cargo xtask flatpak-repo site <dir> --site <url> --key <public key>
cargo xtask flatpak-repo test-key <dir>
```

`add` imports the bundle of `cargo xtask flatpak` (branch `master`) and commits it as the next
version of `stable` (`flatpak build-commit-from`, signed), then `flatpak build-update-repo` signs
the summary, generates the static deltas and the AppStream branch, and prunes. The key is
imported into a GnuPG home of its own, its passphrase preset in that home's agent; the agent is
stopped and the home deleted when the command ends. They need `flatpak`, `ostree`, `gpg` and
`curl`.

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
the macOS package still uses the platform's default.

**Windows.** `dev.gargouille.Gargouille.ico`, beside it, is the same image at 16, 20, 24, 32, 40,
48, 64 and 256 pixels; make it again when the PNG changes. The build script of the `gargouille`
crate compiles it into `gargouille.exe` as resource 1 (`windows/gargouille.rc`, with
`embed-resource`, which needs the Windows SDK's resource compiler, as gpui's build does). The
window, the taskbar, Explorer and the installer's shortcuts all take it from the executable; the
installer itself has it as `installer-icon`.

## No console window on Windows

A release build of `gargouille.exe` is a graphical program (`windows_subsystem = "windows"`):
starting it opens no console window. Builds with debug assertions (`cargo run`, the `ci` profile)
keep the console, where the log is read. The cost, without `unsafe` to attach to the terminal it
was started from ([decision](decisions/0001-no-unsafe.md)): in a terminal, a release build prints
(`--version`, `gargouille update`, the log) only when its output is redirected or piped, and the
shell does not wait for it. Errors and the log are on stderr, so redirect both:
`gargouille update 2>&1 | more` (the pipe hides the exit code). The log file is always written
([diagnostics](configuration/diagnostics.md)).

The programs the app starts (`git`, `gh`, `glab`, the agents) are console programs: started by a
program without a console, each would get a console window of its own. They are started with
`CREATE_NO_WINDOW` (`gargouille-agent`'s `Process::spawn`, `gargouille-engine`'s `Git::command`
and `LoginCli::spawn`); a new place that starts a program must do the same.

No automated test runs this build: the Windows jobs use the `ci` profile, which keeps the
console. After a change here, install a release package and check by hand that no console window
shows when the app starts, syncs and runs an agent.

The uninstaller keeps NSIS's default icon: cargo-packager's template has no setting for it.
