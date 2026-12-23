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

It gets CI like any pull request. **Merging it releases:** the next run tags the commit that set
the version, `v<version>`, and creates a **draft** GitHub release with that section as its notes.
The tag starts [the release workflow](#the-release-workflow), which attaches the packages to the
draft and publishes it.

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

## The release workflow

[`release.yml`](../.github/workflows/release.yml) runs on the `v*` tags (the release app creates
them, so they trigger workflows):

1. **`package`** (macOS 26, Apple silicon; Windows) and **`flatpak`** (Linux) build the release
   packages with read-only tokens and no secret, caches off:

   | File | What it is | In `latest.json` |
   |---|---|---|
   | `Gargouille_<version>_aarch64.app.tar.gz` | the macOS app, as the updater downloads it | `macos-aarch64` |
   | `Gargouille_<version>_aarch64.dmg` | the macOS app, to install by hand | |
   | `gargouille_<version>_x64-setup.exe` | the Windows installer (NSIS, per user) | `windows-x86_64` |
   | `Gargouille_<version>_x86_64.flatpak` | the Flatpak bundle (no updater): `publish` rebuilds it from the [Flatpak repository](packaging.md#the-flatpak-repository), which it updates from | |

   cargo-packager writes the macOS update tarball only while signing, so these jobs sign with the
   committed end-to-end test key, and delete those signatures. `cargo xtask release
   check-package` then installs the tarball's app and the installer (the job fails if there is
   none), and checks that the installed app prints the tag's version, reports an installation
   that updates itself (`MacApp`, `WindowsInstaller`), trusts the release key (its key id, pinned in the workflow as
   `RELEASE_KEY_ID`, which must also be the id of `crates/update/keys/release.pub`) and reads its
   updates from `<repository>/releases/latest/download/latest.json`, with the updater on.
   `cargo xtask flatpak` checks the Flatpak ([packaging](packaging.md#the-flatpak)). No Intel
   macOS build.
2. **`publish`** runs in the GitHub Environment `release` (deployable from `v*` tags only, after
   the maintainer's approval), with `contents: write`, `id-token: write` and `attestations: write`
   only:
   - it waits for the tag's draft release, and refuses a release that is already published;
   - it installs cargo-packager's CLI from the updater's revision, before the key is in the
     environment;
   - it extends the [Flatpak repository](packaging.md#the-flatpak-repository):
     `cargo xtask flatpak-repo pull` mirrors the published one (its last five versions, verified
     against `flatpak/repository.asc`, whose fingerprint is pinned in the workflow as
     `FLATPAK_KEY_FINGERPRINT`), or starts it empty the first time (only on HTTP 404); `xtask
     flatpak-repo add`, the xtask built before (given the version from the tag: it runs no
     cargo), adds the Flatpak as the next commit of `stable`, signs it and the summary, generates the static deltas and prunes: it is the only step that
     sees the secrets `FLATPAK_GPG_PRIVATE_KEY` and `FLATPAK_GPG_PASSPHRASE`, imported into a GnuPG
     home of its own that is deleted when it ends. `verify` pulls the result as a client would,
     with the committed key (it must verify) and with a throwaway key (it must be refused);
     `bundle` replaces the release's Flatpak bundle with one built from the signed commit, with
     the repository's URL and key, so a hand-installed bundle updates from it; `site` writes
     `gargouille.flatpakrepo`, `gargouille.flatpakref`, the public key and the icon next to the
     repository;
   - `xtask release sign`, the xtask binary built in the step before (never cargo: nothing is
     built while the key is in the environment), signs every file with the release key through
     the `cargo-packager` binary; it is the only step that sees the secrets
     `CARGO_PACKAGER_SIGN_PRIVATE_KEY` and `…_PASSWORD`. Each signature names the version and
     its signing time ([updates](updates.md#how-an-update-is-trusted)). An inline key is passed
     on without surrounding whitespace (a pasted secret often ends with a newline, which
     cargo-packager cannot decode); it is never printed;
   - `cargo xtask release verify` checks every file against `crates/update/keys/release.pub` and
     `RELEASE_KEY_ID`, and that its signature has a signing time and names the tag's version;
   - `cargo xtask release manifest` writes `latest.json` (the macOS and Windows update packages,
     their URLs in this release, their signatures, the release notes), refusing a repository
     that is not the one the app reads its updates from;
   - `actions/attest-build-provenance` attests every file, `latest.json` and the signatures
     included;
   - everything is attached to the draft, which is published as the latest release: that is what
     the app's endpoint serves; the repository's site is uploaded as the Pages artifact.
3. **`pages`** deploys that site to GitHub Pages (`actions/deploy-pages`, in the GitHub
   Environment `github-pages`, with `pages: write` and `id-token: write` only). If it fails, re-run
   it: the release is out, the repository only lags. Two releases must not run their `publish`
   at the same time (the second would start from the site before the first's deployment): the
   required reviewer approves them one after the other.

Every command checks that the tag is `v` and the workspace's version.

### A dry run

Run the workflow by hand (Actions, *Release*, *Run workflow*, on any branch, or
`gh workflow run release.yml --ref <branch>`): the same builds and checks, then the files are
signed with the end-to-end test key, verified against it, given a `latest.json`, and kept as the
workflow artifact `release-dry-run`. The Flatpak repository is built the same way (from the
published one, read only), signed with a throwaway key made in the job
(`cargo xtask flatpak-repo test-key`), checked, and kept as the artifact
`flatpak-repository-dry-run`; its bundle carries that throwaway key, so it is not one to
install. It uses no environment and no secret, attests nothing, deploys nothing and
touches no release. On a fork, a `v*` tag builds and checks the packages and publishes nothing.

### The Flatpak repository key

Flatpak refuses a remote whose commits and summary are not signed by the key it was added with,
so the repository has its own GPG key. The maintainer generates it **offline**, once, on a
machine they trust (never in CI):

```sh
export GNUPGHOME=$(mktemp -d)         # a keyring for this key alone
gpg --quick-gen-key "Gargouille Flatpak repository" rsa4096 sign never   # asks for a passphrase
fingerprint=$(gpg --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')
echo "$fingerprint"                    # FLATPAK_KEY_FINGERPRINT

# The public half, committed (the release, the site and the bundles read it from there):
gpg --armor --export --export-options export-minimal "$fingerprint" > flatpak/repository.asc

# The private half and its passphrase, secrets of the `release` environment:
gpg --armor --export-secret-keys "$fingerprint" | gh secret set FLATPAK_GPG_PRIVATE_KEY --env release --repo gargouille-dev/gargouille
gh secret set FLATPAK_GPG_PASSPHRASE --env release --repo gargouille-dev/gargouille    # prompts for it

# Kept offline, with the private key: a revocation certificate.
gpg --output gargouille-flatpak-revoke.asc --gen-revoke "$fingerprint"
```

Then, in one pull request: `flatpak/repository.asc`, and the fingerprint as
`FLATPAK_KEY_FINGERPRINT` in `release.yml`. The key never expires: an expired key makes every
installed copy refuse the repository. The workflow checks that the committed key and the secret
are both the pinned one.

**Rotation.** Generate the new key the same way; for one release, sign with both and announce the
new one through the summary: `flatpak build-update-repo --gpg-sign=<old> --gpg-sign=<new>
--gpg-import=<new public key>` (Flatpak adds keys published in the summary, `xa.gpg-keys`, to the
remote's keyring), and sign the commit with both (`build-commit-from` takes several
`--gpg-sign`); `cargo xtask flatpak-repo add` signs with one key, so this release needs that
change. Once installed copies have updated, replace `flatpak/repository.asc`, the secrets and the
fingerprint with the new key's. A compromised key is revoked instead, and users re-add the remote
from the new `gargouille.flatpakrepo`.

### Code signing and notarization

macOS notarization and Windows code signing need certificates the project does not have yet; the
workflow has neither. They belong to the `package` job's *Package* step, as cargo-packager
configuration (`[package.metadata.packager.macos] signing-identity`,
`[package.metadata.packager.windows]`'s certificate or sign command) and variables of that step:

- macOS: `APPLE_CERTIFICATE` (the Developer ID Application certificate, base64 `.p12`) and
  `APPLE_CERTIFICATE_PASSWORD`, imported by cargo-packager; for notarization, `APPLE_API_KEY`,
  `APPLE_API_ISSUER` and `APPLE_API_KEY_PATH` (an App Store Connect key), or `APPLE_ID`,
  `APPLE_PASSWORD` and `APPLE_TEAM_ID`;
- Windows: the certificate, or the credentials of the signing service the sign command calls.

The job then needs an environment holding those secrets. Code signing happens before the
packages are signed for the updater, so the minisign signatures cover the signed packages.

## Verifying a download

Every file of a release has a minisign signature (`<file>.sig`, base64-encoded as cargo-packager
writes it) by the release key, and a build provenance attestation.

```sh
# The release key (from the repository, or crates/update/keys/release.pub of a checkout).
curl -fsSLO https://raw.githubusercontent.com/gargouille-dev/gargouille/main/crates/update/keys/release.pub
base64 -d < release.pub > release.minisign.pub      # key id 55495E00C5E4DEA7
file=gargouille_0.2.0_x64-setup.exe
base64 -d < "$file.sig" > "$file.minisig"
minisign -V -p release.minisign.pub -m "$file" -x "$file.minisig"
# Signature and comment signature verified
# Trusted comment: timestamp:…	file:gargouille_0.2.0_x64-setup.exe	version:0.2.0

# Built by this repository's release workflow, from the tag:
gh attestation verify "$file" --repo gargouille-dev/gargouille \
  --signer-workflow gargouille-dev/gargouille/.github/workflows/release.yml --source-ref refs/tags/v0.2.0
```
