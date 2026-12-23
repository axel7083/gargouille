//! `cargo xtask flatpak-repo …`: the Flatpak repository (docs/packaging.md#the-flatpak-repository,
//! docs/releasing.md): an `OSTree` repository on GitHub Pages, GPG-signed, which each release
//! extends with its build.

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context as _, Result, bail, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cargo_metadata::MetadataCommand;

use crate::flatpak::{APP_ID, FLATHUB, run};

/// The ref `cargo xtask flatpak` builds (flatpak-builder's default branch).
const BUILD_REF: &str = "app/dev.gargouille.Gargouille/x86_64/master";
/// The branch the repository publishes, and the ref users install.
const BRANCH: &str = "stable";
const REF: &str = "app/dev.gargouille.Gargouille/x86_64/stable";
/// How many earlier versions the repository keeps besides the latest (`--prune-depth`): enough to
/// go back a few releases with `flatpak update --commit`, small enough for GitHub Pages
/// (docs/packaging.md#the-flatpak-repository).
const KEEP_PARENTS: u32 = 4;
const TITLE: &str = "Gargouille";
const HOMEPAGE: &str = "https://github.com/gargouille-dev/gargouille";
const ICON: &str = "assets/icon/dev.gargouille.Gargouille.png";
/// The repository's signing key, armored and passphrase-protected (a secret of the `release`
/// environment), or a file holding it.
const PRIVATE_KEY_VAR: &str = "FLATPAK_GPG_PRIVATE_KEY";
const PASSPHRASE_VAR: &str = "FLATPAK_GPG_PASSPHRASE";

const USAGE: &str = "usage: cargo xtask flatpak-repo <command>
  pull <repo> --site <url> [--key <public key> --fingerprint <fingerprint>]
  add <repo> --bundle <file> --fingerprint <fingerprint> --version <version>  (key: FLATPAK_GPG_PRIVATE_KEY, FLATPAK_GPG_PASSPHRASE)
  bundle <repo> <file> --site <url> --key <public key>
  verify <repo> --key <public key> (--fingerprint <fingerprint> | --refused)
  site <dir> --site <url> --key <public key>
  test-key <dir>  (a throwaway key for the dry run: private.asc, passphrase, fingerprint, public.asc)";

/// Runs `cargo xtask flatpak-repo <command> …`.
pub fn flatpak_repo(args: &[&str]) -> Result<()> {
    ensure!(cfg!(target_os = "linux"), "the Flatpak repository is built on Linux");
    let (command, args) = args.split_first().context(USAGE)?;
    let options = Options::parse(args)?;
    match (*command, options.positional.as_slice()) {
        ("pull", [repo]) => {
            let site = options.site()?;
            let key = match &options.key {
                Some(key) => Some((key.as_path(), options.fingerprint()?)),
                None => None,
            };
            pull(Path::new(repo), &site, key)
        }
        ("add", [repo]) => add(Path::new(repo), &AddArgs::from_options(&options)?),
        ("bundle", [repo, out]) => bundle(Path::new(repo), Path::new(out), &options.site()?, options.key()?),
        ("verify", [repo]) => {
            let key = options.key()?;
            if options.refused {
                ensure!(options.fingerprint.is_none(), "--refused takes no --fingerprint");
                verify(Path::new(repo), key, false)
            } else {
                check_key(key, options.fingerprint()?)?;
                verify(Path::new(repo), key, true)
            }
        }
        ("site", [dir]) => site(Path::new(dir), &options.site()?, options.key()?),
        ("test-key", [dir]) => test_key(Path::new(dir)),
        _ => bail!("{USAGE}"),
    }
}

/// The options of a command, and its positional arguments.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    positional: Vec<String>,
    site: Option<String>,
    key: Option<PathBuf>,
    fingerprint: Option<String>,
    bundle: Option<PathBuf>,
    version: Option<String>,
    refused: bool,
}

impl Options {
    fn parse(args: &[&str]) -> Result<Self> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if !arg.starts_with("--") {
                options.positional.push((*arg).to_owned());
                continue;
            }
            if *arg == "--refused" {
                options.refused = true;
                continue;
            }
            let value = (*args.next().with_context(|| format!("{arg} needs a value"))?).to_owned();
            match *arg {
                "--site" => options.site = Some(value),
                "--key" => options.key = Some(value.into()),
                "--fingerprint" => options.fingerprint = Some(value),
                "--bundle" => options.bundle = Some(value.into()),
                "--version" => options.version = Some(value),
                other => bail!("unknown option {other}\n{USAGE}"),
            }
        }
        Ok(options)
    }

    fn site(&self) -> Result<String> {
        self.site.clone().context("--site is required")
    }

    fn key(&self) -> Result<&Path> {
        self.key.as_deref().context("--key is required")
    }

    fn fingerprint(&self) -> Result<&str> {
        let fingerprint = self.fingerprint.as_deref().context("--fingerprint is required")?;
        ensure!(
            !fingerprint.is_empty(),
            "no fingerprint: the repository key is not pinned yet (FLATPAK_KEY_FINGERPRINT in release.yml, \
             docs/releasing.md#the-flatpak-repository-key)"
        );
        Ok(fingerprint)
    }
}

/// What `add` needs, all from its arguments: it runs while the private key is in the environment,
/// so it never runs cargo (not even `cargo metadata`).
#[derive(Debug, PartialEq, Eq)]
struct AddArgs {
    bundle: PathBuf,
    fingerprint: String,
    /// The release's version (the tag without its `v`), for the commit's subject.
    version: String,
}

impl AddArgs {
    fn from_options(options: &Options) -> Result<Self> {
        Ok(Self {
            bundle: options.bundle.clone().context("--bundle is required")?,
            fingerprint: options.fingerprint()?.to_owned(),
            version: options.version.clone().context("--version is required")?,
        })
    }
}

/// Where the repository is served from, and the files that point users at it.
#[derive(Debug)]
struct Site {
    /// Without a trailing `/`.
    url: String,
    /// The public key, binary (what Flatpak's `GPGKey=` holds, base64-encoded).
    key: Vec<u8>,
}

impl Site {
    fn new(url: &str, key: &[u8]) -> Self {
        Self {
            url: url.trim_end_matches('/').to_owned(),
            key: key.to_owned(),
        }
    }

    fn read(url: &str, key: &Path) -> Result<Self> {
        let armored = fs::read_to_string(key).with_context(|| format!("reading {}", key.display()))?;
        Ok(Self::new(url, &dearmor(&armored)?))
    }

    /// The `OSTree` repository.
    fn repo_url(&self) -> String {
        format!("{}/repo/", self.url)
    }

    fn icon_url(&self) -> String {
        format!("{}/gargouille.png", self.url)
    }

    /// `gargouille.flatpakrepo`: `flatpak remote-add gargouille <url>`.
    fn flatpakrepo(&self) -> String {
        format!(
            "[Flatpak Repo]\nTitle={TITLE}\nUrl={}\nHomepage={HOMEPAGE}\nComment=Gargouille's own Flatpak repository\n\
             Icon={}\nDefaultBranch={BRANCH}\nGPGKey={}\n",
            self.repo_url(),
            self.icon_url(),
            STANDARD.encode(&self.key)
        )
    }

    /// `gargouille.flatpakref`: installs the app, adds the repository as `gargouille`, and takes
    /// the runtime from Flathub.
    fn flatpakref(&self) -> String {
        format!(
            "[Flatpak Ref]\nName={APP_ID}\nBranch={BRANCH}\nTitle={TITLE}\nUrl={}\nSuggestRemoteName=gargouille\n\
             Homepage={HOMEPAGE}\nIcon={}\nIsRuntime=false\nRuntimeRepo={FLATHUB}\nGPGKey={}\n",
            self.repo_url(),
            self.icon_url(),
            STANDARD.encode(&self.key)
        )
    }
}

/// Starts `repo` from the published repository: its last `KEEP_PARENTS` + 1 versions, verified
/// against `key`, or empty when nothing is published yet.
fn pull(repo: &Path, url: &str, key: Option<(&Path, &str)>) -> Result<()> {
    ensure!(!repo.exists(), "{} exists already", repo.display());
    // First: a wrong committed key fails here, before the signing step, even the first time.
    if let Some((key, fingerprint)) = key {
        check_key(key, fingerprint)?;
    }
    let site = Site::new(url, &[]);
    let summary = format!("{}summary", site.repo_url());
    let status = http_status(&summary)?;
    fs::create_dir_all(repo)?;
    ostree(repo, &["init", "--mode=archive-z2"])?;
    match (status.as_str(), key) {
        ("404", _) => println!("no repository at {} yet: starting an empty one", site.repo_url()),
        ("200", Some((key, _))) => {
            let import = format!("--gpg-import={}", key.display());
            ostree(
                repo,
                &[
                    "remote",
                    "add",
                    "--set=gpg-verify=true",
                    "--set=gpg-verify-summary=true",
                    &import,
                    "published",
                    &site.repo_url(),
                ],
            )?;
            ostree(
                repo,
                &["pull", "--mirror", &format!("--depth={KEEP_PARENTS}"), "published", REF],
            )?;
            ostree(repo, &["remote", "delete", "published"])?;
            println!("pulled {REF} from {}", site.repo_url());
        }
        ("200", None) => bail!(
            "{} has a repository: extending it needs its public key (--key, --fingerprint)",
            site.repo_url()
        ),
        (other, _) => bail!("{summary}: HTTP {other}"),
    }
    Ok(())
}

/// Adds the bundle's build to `repo` as the next commit of `stable`, signed with the key of
/// `FLATPAK_GPG_PRIVATE_KEY` (which must be the fingerprint), then updates the summary (signed),
/// the static deltas and the `AppStream` branch, and prunes what the last versions no longer use.
fn add(repo: &Path, args: &AddArgs) -> Result<()> {
    let AddArgs {
        bundle,
        fingerprint,
        version,
    } = args;
    let import = TempDir::new("import")?;
    ostree(&import.0, &["init", "--mode=archive-z2"])?;
    run(Command::new("flatpak")
        .args(["build-import-bundle", "--no-update-summary"])
        .arg(&import.0)
        .arg(bundle))?;

    let home = GpgHome::with_private_key(fingerprint)?;
    let sign = format!("--gpg-sign={fingerprint}");
    let homedir = format!("--gpg-homedir={}", home.0.0.display());
    run(Command::new("flatpak")
        .arg("build-commit-from")
        .arg(format!("--src-repo={}", import.0.display()))
        .arg(format!("--src-ref={BUILD_REF}"))
        .args([&sign, &homedir, "--no-update-summary", "--timestamp=NOW"])
        .arg(format!("--subject=Gargouille {version}"))
        .arg(repo)
        .arg(REF))?;
    run(Command::new("flatpak")
        .arg("build-update-repo")
        .args([&sign, &homedir, "--generate-static-deltas", "--prune"])
        .arg(format!("--prune-depth={KEEP_PARENTS}"))
        .arg(format!("--title={TITLE}"))
        .arg(format!("--homepage={HOMEPAGE}"))
        .arg(format!("--default-branch={BRANCH}"))
        .arg(repo))?;
    println!("added Gargouille {version} to {REF}, signed by {fingerprint}");
    Ok(())
}

/// The bundle of the repository's latest build: installed by hand, it adds the repository (with
/// its key) as a remote, and updates from it.
fn bundle(repo: &Path, out: &Path, url: &str, key: &Path) -> Result<()> {
    let site = Site::read(url, key)?;
    let dir = TempDir::new("bundle-key")?;
    let binary = dir.0.join("key.gpg");
    fs::write(&binary, &site.key)?;
    run(Command::new("flatpak")
        .arg("build-bundle")
        .arg(format!("--repo-url={}", site.repo_url()))
        .arg(format!("--runtime-repo={FLATHUB}"))
        .arg(format!("--gpg-keys={}", binary.display()))
        .arg(repo)
        .arg(out)
        .args([APP_ID, BRANCH]))?;
    println!("bundle {}, updating from {}", out.display(), site.repo_url());
    Ok(())
}

/// Pulls `stable` from `repo` as a client would, trusting only `key`: commit and summary
/// signatures must verify (`trusted`), or the pull must be refused (`!trusted`).
fn verify(repo: &Path, key: &Path, trusted: bool) -> Result<()> {
    let client = TempDir::new("client")?;
    ostree(&client.0, &["init", "--mode=archive-z2"])?;
    let url = format!("file://{}", fs::canonicalize(repo)?.display());
    let import = format!("--gpg-import={}", key.display());
    ostree(
        &client.0,
        &[
            "remote",
            "add",
            "--set=gpg-verify=true",
            "--set=gpg-verify-summary=true",
            &import,
            "check",
            &url,
        ],
    )?;
    let pulled = Command::new("ostree")
        .arg(format!("--repo={}", client.0.display()))
        .args(["pull", "check", REF])
        .status()
        .context("running ostree")?
        .success();
    if trusted {
        ensure!(
            pulled,
            "{REF} of {} does not verify against {}",
            repo.display(),
            key.display()
        );
        let log = output(
            Command::new("ostree")
                .arg(format!("--repo={}", repo.display()))
                .args(["log", REF]),
        )?;
        let versions = log.lines().filter(|line| line.starts_with("commit ")).count();
        println!("{REF} verifies against {}; {versions} version(s) kept", key.display());
    } else {
        ensure!(
            !pulled,
            "{REF} of {} was accepted with another key, {}",
            repo.display(),
            key.display()
        );
        println!("{REF} is refused with another key, as it should");
    }
    Ok(())
}

/// The files around the repository `<dir>/repo` that GitHub Pages serves.
fn site(dir: &Path, url: &str, key: &Path) -> Result<()> {
    let repo = dir.join("repo");
    ensure!(repo.join("summary").is_file(), "{} has no summary", repo.display());
    let site = Site::read(url, key)?;
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata")?;
    fs::write(dir.join("gargouille.flatpakrepo"), site.flatpakrepo())?;
    fs::write(dir.join("gargouille.flatpakref"), site.flatpakref())?;
    fs::copy(key, dir.join("gargouille.asc"))?;
    fs::copy(
        metadata.workspace_root.as_std_path().join(ICON),
        dir.join("gargouille.png"),
    )?;
    // OSTree's scratch space and lock: not part of what clients read.
    let tmp = repo.join("tmp");
    if tmp.exists() {
        fs::remove_dir_all(&tmp)?;
    }
    let lock = repo.join(".lock");
    if lock.exists() {
        fs::remove_file(&lock)?;
    }
    println!("site {}: {}gargouille.flatpakref", dir.display(), site.url + "/");
    Ok(())
}

/// A throwaway signing key, passphrase-protected like the real one, for the dry run (and a key the
/// repository must refuse): `<dir>/private.asc`, `passphrase`, `fingerprint`, `public.asc`.
fn test_key(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut random = [0; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut random))
        .context("reading /dev/urandom")?;
    let passphrase = STANDARD.encode(random);
    let home = GpgHome::new()?;
    let loopback = ["--pinentry-mode", "loopback", "--passphrase-fd", "0"];
    output_with_stdin(
        home.gpg().args(loopback).args([
            "--quick-gen-key",
            "Gargouille Flatpak repository (throwaway test key)",
            "ed25519",
            "sign",
            "never",
        ]),
        &passphrase,
    )?;
    let colons = output(home.gpg().args(["--with-colons", "--list-secret-keys"]))?;
    let [fingerprint] = primary_fingerprints(&colons)
        .try_into()
        .ok()
        .context("no single key generated")?;
    let private = output_with_stdin(
        home.gpg()
            .args(loopback)
            .args(["--armor", "--export-secret-keys", &fingerprint]),
        &passphrase,
    )?;
    let public = output(home.gpg().args([
        "--armor",
        "--export",
        "--export-options",
        "export-minimal",
        &fingerprint,
    ]))?;
    fs::write(dir.join("private.asc"), private)?;
    fs::write(dir.join("passphrase"), passphrase)?;
    fs::write(dir.join("fingerprint"), &fingerprint)?;
    fs::write(dir.join("public.asc"), public)?;
    println!("throwaway key {fingerprint} in {}", dir.display());
    Ok(())
}

/// The key in `key` (armored, public) is the one with `fingerprint`.
fn check_key(key: &Path, fingerprint: &str) -> Result<()> {
    ensure!(key.is_file(), "no key file {}", key.display());
    let home = GpgHome::new()?;
    let colons = output(
        home.gpg()
            .args(["--with-colons", "--import-options", "show-only", "--import"])
            .arg(key),
    )?;
    let found = primary_fingerprints(&colons);
    ensure!(
        found.len() == 1 && found[0].eq_ignore_ascii_case(fingerprint),
        "{} is not the key {fingerprint} (found {found:?})",
        key.display()
    );
    Ok(())
}

/// The fingerprints of the primary keys in `gpg --with-colons` output.
fn primary_fingerprints(colons: &str) -> Vec<String> {
    let mut primary = false;
    let mut found = Vec::new();
    for line in colons.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        match fields[0] {
            "pub" | "sec" => primary = true,
            "sub" | "ssb" => primary = false,
            "fpr" if primary => {
                found.push(fields.get(9).copied().unwrap_or_default().to_owned());
                primary = false;
            }
            _ => {}
        }
    }
    found
}

/// The keygrips (primary and subkeys) in `gpg --with-colons --with-keygrip` output.
fn keygrips(colons: &str) -> Vec<String> {
    colons
        .lines()
        .filter_map(|line| line.strip_prefix("grp:"))
        .filter_map(|rest| rest.split(':').nth(8))
        .map(str::to_owned)
        .collect()
}

/// The binary key of an ASCII-armored public key: the base64 body, without headers and checksum.
/// Any other block (a private key above all) is refused: what this returns is published.
fn dearmor(armored: &str) -> Result<Vec<u8>> {
    let mut lines = armored.lines().map(str::trim);
    lines
        .find(|line| *line == "-----BEGIN PGP PUBLIC KEY BLOCK-----")
        .context("not an ASCII-armored public key")?;
    let mut body = String::new();
    let mut in_headers = true;
    for line in lines {
        if line == "-----END PGP PUBLIC KEY BLOCK-----" {
            ensure!(!body.is_empty(), "an empty armored key");
            return STANDARD.decode(body).context("the armored key is not valid base64");
        }
        if in_headers {
            if line.is_empty() {
                in_headers = false;
            }
            continue;
        }
        if !line.starts_with('=') {
            body.push_str(line);
        }
    }
    bail!("the armored key has no end")
}

/// The HTTP status of a GET of `url`, following redirects.
fn http_status(url: &str) -> Result<String> {
    output(Command::new("curl").args([
        "--silent",
        "--show-error",
        "--location",
        "--output",
        "/dev/null",
        "--write-out",
        "%{http_code}",
        url,
    ]))
}

fn ostree(repo: &Path, args: &[&str]) -> Result<()> {
    run(Command::new("ostree")
        .arg(format!("--repo={}", repo.display()))
        .args(args))
}

fn output(command: &mut Command) -> Result<String> {
    let output = command.output().with_context(|| format!("running {command:?}"))?;
    ensure!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A private temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        // Short and under /tmp: gpg-agent's socket path has a length limit.
        let path = env::temp_dir().join(format!(
            "gargouille-{name}-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        #[cfg(unix)]
        let builder = {
            let mut builder = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        builder
            .create(&path)
            .with_context(|| format!("creating {}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A `GnuPG` home of its own; its agent is stopped and the directory removed when dropped, so no
/// private key outlives the step that signs.
struct GpgHome(TempDir);

impl GpgHome {
    fn new() -> Result<Self> {
        let dir = TempDir::new("gpg")?;
        // gpg-preset-passphrase: the agent holds the passphrase, gpgme (OSTree) never asks.
        fs::write(dir.0.join("gpg-agent.conf"), "allow-preset-passphrase\n")?;
        Ok(Self(dir))
    }

    /// A home holding the signing key of `FLATPAK_GPG_PRIVATE_KEY` (inline or a file), which must
    /// be `fingerprint`, its passphrase (`FLATPAK_GPG_PASSPHRASE`) preset in the agent.
    fn with_private_key(fingerprint: &str) -> Result<Self> {
        #[expect(
            clippy::disallowed_methods,
            reason = "the release environment's secrets reach the signing step as variables, never as arguments"
        )]
        let value = env::var(PRIVATE_KEY_VAR).with_context(|| format!("{PRIVATE_KEY_VAR} is not set"))?;
        let value = value.trim();
        let key = if Path::new(value).is_file() {
            fs::read_to_string(value)?
        } else {
            value.to_owned()
        };
        ensure!(
            key.contains("-----BEGIN PGP PRIVATE KEY BLOCK-----"),
            "{PRIVATE_KEY_VAR} is not an armored private key (nor a file holding one)"
        );
        #[expect(clippy::disallowed_methods, reason = "as the key above")]
        let passphrase = env::var(PASSPHRASE_VAR).unwrap_or_default();
        // A pasted secret often ends with a newline.
        let passphrase = passphrase.trim_end_matches(['\n', '\r']);
        let home = Self::new()?;
        let file = home.0.0.join("private.asc");
        fs::write(&file, key)?;
        let mut import = home.gpg();
        import
            .args(["--pinentry-mode", "loopback", "--passphrase-fd", "0", "--import"])
            .arg(&file);
        output_with_stdin(&mut import, passphrase)?;
        fs::remove_file(&file)?;

        let colons = output(
            home.gpg()
                .args(["--with-colons", "--with-keygrip", "--list-secret-keys"]),
        )?;
        let found = primary_fingerprints(&colons);
        ensure!(
            found.len() == 1 && found[0].eq_ignore_ascii_case(fingerprint),
            "{PRIVATE_KEY_VAR} is not the key {fingerprint} alone (found {found:?})"
        );
        if !passphrase.is_empty() {
            let libexec = output(Command::new("gpgconf").args(["--list-dirs", "libexecdir"]))?;
            let preset = Path::new(libexec.trim()).join("gpg-preset-passphrase");
            for keygrip in keygrips(&colons) {
                let mut command = Command::new(&preset);
                command.env("GNUPGHOME", &home.0.0).args(["--preset", &keygrip]);
                output_with_stdin(&mut command, passphrase)?;
            }
        }
        // Signs once now, so a wrong passphrase fails here and not halfway through the repository.
        let probe = home.0.0.join("probe");
        fs::write(&probe, "probe")?;
        let signed = home
            .gpg()
            .args(["--pinentry-mode", "error", "--local-user", fingerprint, "--detach-sign"])
            .arg(&probe)
            .status()
            .context("running gpg")?
            .success();
        ensure!(signed, "the key does not sign: is {PASSPHRASE_VAR} its passphrase?");
        Ok(home)
    }

    fn gpg(&self) -> Command {
        let mut command = Command::new("gpg");
        command
            .arg("--homedir")
            .arg(&self.0.0)
            .args(["--batch", "--no-tty", "--quiet"]);
        command
    }
}

impl Drop for GpgHome {
    fn drop(&mut self) {
        for args in [["--kill", "all"].as_slice(), ["--remove-socketdir"].as_slice()] {
            let _ = Command::new("gpgconf")
                .arg("--homedir")
                .arg(&self.0.0)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// Runs `command` with `input` on its standard input (a passphrase: never in its arguments), and
/// returns its standard output.
fn output_with_stdin(command: &mut Command, input: &str) -> Result<String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {command:?}"))?;
    let mut stdin = child.stdin.take().context("no stdin")?;
    stdin.write_all(input.as_bytes())?;
    stdin.write_all(b"\n")?;
    drop(stdin);
    let output = child.wait_with_output()?;
    ensure!(output.status.success(), "{command:?} failed: {}", output.status);
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARMORED: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----
Comment: a header line

aGVsbG8g
d29ybGQ=
=AbCd
-----END PGP PUBLIC KEY BLOCK-----
";

    #[test]
    fn an_armored_key_is_dearmored_without_its_headers_and_checksum() {
        assert_eq!(dearmor(ARMORED).unwrap(), b"hello world");
        assert!(dearmor("not a key").is_err());
        assert!(dearmor("-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n-----END PGP PUBLIC KEY BLOCK-----\n").is_err());
    }

    #[test]
    fn the_primary_keys_and_keygrips_are_read_from_gpg_colons() {
        let colons = "sec:u:4096:1:AAAA:1:::::::scSC:::+:::23::0:
fpr:::::::::0123456789ABCDEF0123456789ABCDEF01234567:
grp:::::::::1111111111111111111111111111111111111111:
ssb:u:4096:1:BBBB:1::::::::s:::+:::23:
fpr:::::::::FEDCBA9876543210FEDCBA9876543210FEDCBA98:
grp:::::::::2222222222222222222222222222222222222222:
";
        assert_eq!(
            primary_fingerprints(colons),
            ["0123456789ABCDEF0123456789ABCDEF01234567"]
        );
        assert_eq!(
            keygrips(colons),
            [
                "1111111111111111111111111111111111111111",
                "2222222222222222222222222222222222222222"
            ]
        );
    }

    #[test]
    fn the_repo_file_adds_the_signed_remote() {
        let site = Site::new("https://example.org/gargouille/", b"hello world");
        assert_eq!(site.repo_url(), "https://example.org/gargouille/repo/");
        assert_eq!(
            site.flatpakrepo(),
            "[Flatpak Repo]
Title=Gargouille
Url=https://example.org/gargouille/repo/
Homepage=https://github.com/gargouille-dev/gargouille
Comment=Gargouille's own Flatpak repository
Icon=https://example.org/gargouille/gargouille.png
DefaultBranch=stable
GPGKey=aGVsbG8gd29ybGQ=
"
        );
    }

    #[test]
    fn the_ref_file_installs_the_app_and_its_runtime_from_flathub() {
        let site = Site::new("https://example.org/gargouille", b"hello world");
        assert_eq!(
            site.flatpakref(),
            "[Flatpak Ref]
Name=dev.gargouille.Gargouille
Branch=stable
Title=Gargouille
Url=https://example.org/gargouille/repo/
SuggestRemoteName=gargouille
Homepage=https://github.com/gargouille-dev/gargouille
Icon=https://example.org/gargouille/gargouille.png
IsRuntime=false
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
GPGKey=aGVsbG8gd29ybGQ=
"
        );
    }

    #[test]
    fn only_a_public_key_block_is_dearmored() {
        let private = ARMORED.replace("PUBLIC KEY", "PRIVATE KEY");
        assert!(
            dearmor(&private).is_err(),
            "a private key block must never reach the site or a bundle"
        );
        let signature = ARMORED.replace("PUBLIC KEY BLOCK", "SIGNATURE");
        assert!(dearmor(&signature).is_err());
    }

    #[test]
    fn add_takes_its_version_as_an_option_never_from_cargo() {
        let options = Options::parse(&[
            "r",
            "--bundle",
            "b.flatpak",
            "--fingerprint",
            "ABCD",
            "--version",
            "1.2.3",
        ])
        .unwrap();
        assert_eq!(
            AddArgs::from_options(&options).unwrap(),
            AddArgs {
                bundle: "b.flatpak".into(),
                fingerprint: "ABCD".to_owned(),
                version: "1.2.3".to_owned()
            }
        );
        let options = Options::parse(&["r", "--bundle", "b.flatpak", "--fingerprint", "ABCD"]).unwrap();
        let error = AddArgs::from_options(&options).unwrap_err().to_string();
        assert!(error.contains("--version"), "{error}");
    }

    #[test]
    fn pull_checks_the_key_before_looking_at_the_site() {
        let dir = TempDir::new("pull-test").unwrap();
        let repo = dir.0.join("repo");
        let key = dir.0.join("missing.asc");
        // Nothing listens on port 9: had pull asked the site first, it would fail on that.
        let error = pull(&repo, "http://127.0.0.1:9/gargouille", Some((&key, "ABCD")))
            .unwrap_err()
            .to_string();
        assert!(error.contains("missing.asc"), "{error}");
        assert!(!repo.exists(), "nothing is created before the key is checked");
    }

    #[test]
    fn options_are_parsed_and_unknown_ones_refused() {
        let options = Options::parse(&["site/repo", "--site", "https://x", "--key", "k.asc", "--refused"]).unwrap();
        assert_eq!(options.positional, ["site/repo"]);
        assert_eq!(options.site.as_deref(), Some("https://x"));
        assert_eq!(options.key.as_deref(), Some(std::path::Path::new("k.asc")));
        assert!(options.refused);
        assert!(Options::parse(&["--nope", "x"]).is_err());
        assert!(Options::parse(&["--site"]).is_err());
    }
}
