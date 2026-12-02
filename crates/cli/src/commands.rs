//! The commands, run against an [`Env`] so tests can give them a temporary directory, fake
//! secrets and a fake source kind.

use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail};
use futures::executor::block_on;
use futures::future::BoxFuture;
use gargouille_engine::{Engine, EngineOptions, InboxQuery, Origin, SourcesConfig, TokenStore};
use gargouille_model::{Care, ItemKey};
use gargouille_platform::Paths;
use gargouille_source::{SourceKind, TokenUse};

use crate::output;

/// Gargouille from a terminal.
#[derive(Debug, clap::Parser)]
#[command(name = "gargouille-cli", version, about)]
pub struct Cli {
    /// Log what the engine does, on stderr.
    #[arg(short, long, global = true)]
    pub verbose: bool,
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// A command.
#[derive(Debug, clap::Subcommand)]
pub enum Command {
    /// Connections to GitHub, GitLab, Jira… (`sources.toml`, tokens in the system keychain).
    #[command(subcommand)]
    Connections(Connections),
    /// Read every feed once.
    Sync,
    /// What is not done yet, most recently updated first.
    Inbox {
        /// Only what needs you.
        #[arg(long)]
        needs_me: bool,
        /// Done items too.
        #[arg(long)]
        all: bool,
        /// Read every feed first.
        #[arg(long)]
        sync: bool,
    },
    /// Mark an item done, here and at its source.
    Done {
        /// The item, as `inbox` prints it: `github:github.com/acme/widget!12`.
        key: ItemKey,
    },
    /// Keep reading the feeds, and tell each new item that needs you.
    Watch {
        /// Also show a desktop notification.
        #[arg(long)]
        notify: bool,
        /// Seconds between reads, at least (sources may ask for longer).
        #[arg(long, default_value_t = 60)]
        every: u64,
        /// Stop after telling this many items.
        #[arg(long)]
        count: Option<usize>,
    },
    /// Run as the local service the desktop and the other commands talk to: read the feeds in
    /// the background, answer on a socket only you can reach. Ctrl-C stops it.
    Serve {
        /// Also show a desktop notification for each new item that needs you (when no desktop app
        /// is there to do it).
        #[arg(long)]
        notify: bool,
        /// Seconds between reads, at least (sources may ask for longer).
        #[arg(long, default_value_t = 60)]
        every: u64,
    },
}

/// What to do with connections.
#[derive(Debug, clap::Subcommand)]
pub enum Connections {
    /// The connections, and whether their tokens are stored.
    List,
    /// Add a connection, and the token piped on stdin
    /// (`gh auth token | gargouille-cli connections add github --kind github --url https://github.com --feed notifications`).
    Add {
        /// Its id: names it in `sources.toml` and the keychain.
        id: String,
        /// Its kind: `github`.
        #[arg(long)]
        kind: String,
        /// The site: `https://github.com`, `https://ghe.example.com`.
        #[arg(long)]
        url: String,
        /// No account: public data only.
        #[arg(long)]
        no_auth: bool,
        /// A feed to read on it (`notifications`); repeat for several.
        #[arg(long = "feed")]
        feeds: Vec<String>,
    },
    /// Store the token piped on stdin for a connection.
    Token {
        /// The connection.
        id: String,
        /// The token used to write (comments, reviews, merges), when it is not the reading one.
        #[arg(long)]
        write: bool,
    },
    /// Check a connection's token with its source.
    Test {
        /// The connection.
        id: String,
    },
}

/// Where the commands find their files, secrets and source kinds.
pub struct Env {
    /// The app's directories.
    pub paths: Paths,
    /// The tokens.
    pub secrets: Arc<dyn SecretStore>,
    /// The source kinds this build knows.
    pub kinds: Vec<Arc<dyn SourceKind>>,
    /// What was piped on stdin; `None` when stdin is a terminal (a token is never typed in clear).
    pub stdin: Box<dyn Fn() -> std::io::Result<Option<String>>>,
}

/// Tokens: read by the engine, written by `connections add` and `connections token`.
pub trait SecretStore: TokenStore {
    /// Stores `secret` under `account`.
    fn set<'a>(&'a self, account: &'a str, secret: &'a str) -> BoxFuture<'a, anyhow::Result<()>>;
}

impl Env {
    fn sources_path(&self) -> PathBuf {
        self.paths.config().join("sources.toml")
    }

    fn sources(&self) -> anyhow::Result<SourcesConfig> {
        Ok(SourcesConfig::load(&self.sources_path())?)
    }

    /// What looks wrong in `sources.toml` without stopping it from loading.
    fn config_warnings(&self, sources: &SourcesConfig) -> Vec<String> {
        let mut warnings = sources.warnings.clone();
        warnings.extend(sources.unknown_options(&self.kinds));
        warnings
    }

    fn engine(&self, background_sync: bool, poll_interval: Duration) -> anyhow::Result<Engine> {
        let data = self.paths.data();
        std::fs::create_dir_all(data).with_context(|| format!("cannot create {}", data.display()))?;
        Ok(Engine::start(EngineOptions {
            database: data.join("gargouille.db"),
            sources: self.sources()?,
            kinds: self.kinds.clone(),
            tokens: Arc::clone(&self.secrets) as Arc<dyn TokenStore>,
            poll_interval,
            background_sync,
        })?)
    }

    /// An engine that reads feeds only when asked.
    fn engine_on_demand(&self) -> anyhow::Result<Engine> {
        self.engine(false, Duration::from_secs(60))
    }
}

/// Runs `command`, writing its results to `out` and the problems it met to `err`.
pub fn run(command: Command, env: &Env, out: &mut dyn Write, err: &mut dyn Write) -> anyhow::Result<ExitCode> {
    // Said once, whatever the command; a file that does not load is the command's error.
    if let Ok(sources) = env.sources() {
        for warning in env.config_warnings(&sources) {
            writeln!(err, "warning: {}", output::clean(&warning))?;
        }
    }
    match command {
        Command::Connections(Connections::List) => list(env, out, err),
        Command::Connections(Connections::Add {
            id,
            kind,
            url,
            no_auth,
            feeds,
        }) => add(env, out, &id, &kind, &url, no_auth, &feeds),
        Command::Connections(Connections::Token { id, write }) => token(env, out, &id, write),
        Command::Connections(Connections::Test { id }) => test(env, out, &id),
        Command::Sync => {
            let engine = env.engine_on_demand()?;
            block_on(engine.sync_once())?;
            let status = engine.status().borrow().clone();
            output::status(out, err, &status)?;
            Ok(exit_code(&status))
        }
        Command::Inbox { needs_me, all, sync } => {
            let engine = env.engine_on_demand()?;
            let status = if sync {
                block_on(engine.sync_once())?;
                Some(engine.status().borrow().clone())
            } else {
                None
            };
            let rows = block_on(engine.inbox(InboxQuery {
                include_done: all,
                care: needs_me.then_some(Care::NeedsMe),
            }))?;
            output::inbox(out, &rows)?;
            // What could not be read is said, and the list may be out of date: not a success.
            match status {
                Some(status) => {
                    output::problems(err, &status)?;
                    Ok(exit_code(&status))
                }
                None => Ok(ExitCode::SUCCESS),
            }
        }
        Command::Done { key } => {
            let engine = env.engine_on_demand()?;
            match block_on(engine.mark_done(key.clone(), Origin::Cli)) {
                Ok(()) => {
                    writeln!(out, "Done: {key}")?;
                    Ok(ExitCode::SUCCESS)
                }
                Err(error @ (gargouille_engine::Error::Source(_) | gargouille_engine::Error::NotConnected(_))) => {
                    writeln!(
                        err,
                        "Done here, but not at its source: {}",
                        output::clean(&error.to_string())
                    )?;
                    Ok(ExitCode::FAILURE)
                }
                Err(error) => Err(error.into()),
            }
        }
        Command::Watch { notify, every, count } => {
            watch(env, out, err, notify, Duration::from_secs(every.max(10)), count)
        }
        Command::Serve { notify, every } => serve(env, out, notify, Duration::from_secs(every.max(10))),
    }
}

/// Failure when a connection or a feed could not be read.
fn exit_code(status: &gargouille_engine::Status) -> ExitCode {
    let failed = status.connections.values().any(|connection| connection.error.is_some())
        || status.feeds.values().any(|feed| feed.error.is_some());
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn list(env: &Env, out: &mut dyn Write, err: &mut dyn Write) -> anyhow::Result<ExitCode> {
    let sources = env.sources()?;
    let mut rows = Vec::new();
    let mut keychain_failed = None;
    for connection in &sources.connections {
        let stored = |usage| {
            block_on(env.secrets.get(&gargouille_engine::account(&connection.id, usage))).map(|token| token.is_some())
        };
        let token = match connection.auth {
            gargouille_source::Auth::None => "no account",
            gargouille_source::Auth::Token => match (stored(TokenUse::Read), stored(TokenUse::Write)) {
                (Ok(true), Ok(true)) => "read and write tokens",
                (Ok(true), Ok(false)) => "token",
                (Ok(false), Ok(true)) => "write token only",
                (Ok(false), Ok(false)) => "no token stored",
                // The connections are still worth listing when the keychain cannot be read.
                (Err(error), _) | (_, Err(error)) => {
                    keychain_failed.get_or_insert(error.to_string());
                    "token unknown"
                }
            },
        };
        let feeds: Vec<&str> = sources
            .feeds
            .iter()
            .filter(|feed| feed.connection == connection.id)
            .map(|feed| feed.kind.as_str())
            .collect();
        rows.push(output::ConnectionRow {
            id: &connection.id,
            kind: &connection.kind,
            url: &connection.url,
            token,
            feeds,
        });
    }
    output::connections(out, &rows, &env.sources_path())?;
    if let Some(error) = keychain_failed {
        writeln!(err, "cannot read the system keychain: {}", output::clean(&error))?;
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

fn add(
    env: &Env,
    out: &mut dyn Write,
    id: &str,
    kind: &str,
    url: &str,
    no_auth: bool,
    feeds: &[String],
) -> anyhow::Result<ExitCode> {
    let sources = env.sources()?;
    if sources.connections.iter().any(|connection| connection.id == id) {
        bail!("there is already a connection {id:?}");
    }
    let Some(source_kind) = env.kinds.iter().find(|known| known.id() == kind) else {
        let known: Vec<&str> = env.kinds.iter().map(|known| known.id()).collect();
        bail!("unknown kind {kind:?}; this build knows {}", known.join(", "));
    };
    for feed in feeds {
        if !source_kind.feed_kinds().iter().any(|known| known.id == feed) {
            let known: Vec<&str> = source_kind.feed_kinds().iter().map(|known| known.id).collect();
            bail!("{kind} has no {feed:?} feed; it has {}", known.join(", "));
        }
    }

    let url = https_url(url)?;
    // Read the token before writing anything: a failure leaves no half-added connection.
    let token = if no_auth {
        None
    } else {
        match (env.stdin)().context("cannot read stdin")? {
            Some(token) if token.trim().is_empty() => bail!("the piped token is empty"),
            token => token,
        }
    };

    let quote = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let mut text = format!(
        "\n[[connection]]\nid = {}\nkind = {}\nurl = {}\n",
        quote(id),
        quote(kind),
        quote(&url)
    );
    if no_auth {
        text.push_str("auth = \"none\"\n");
    }
    for feed in feeds {
        let _ = write!(
            text,
            "\n[[feed]]\nid = {}\nconnection = {}\nkind = {}\n",
            quote(&format!("{id}-{feed}")),
            quote(id),
            quote(feed)
        );
    }
    let path = env.sources_path();
    // A new file starts with its version; an existing one has it (or did not load above).
    let current = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| format!("version = {}\n", gargouille_engine::SOURCES_VERSION));
    // What we write must load: check before touching the file.
    SourcesConfig::parse(&format!("{current}{text}"))?;
    std::fs::create_dir_all(env.paths.config())?;
    std::fs::write(&path, format!("{current}{text}")).with_context(|| format!("cannot write {}", path.display()))?;
    writeln!(out, "Added {id} to {}", path.display())?;

    match token {
        Some(token) => store_token(env, out, id, TokenUse::Read, &token)?,
        None if !no_auth => writeln!(
            out,
            "No token yet: pipe one into `gargouille-cli connections token {id}`"
        )?,
        None => {}
    }
    Ok(ExitCode::SUCCESS)
}

fn token(env: &Env, out: &mut dyn Write, id: &str, write: bool) -> anyhow::Result<ExitCode> {
    if !env.sources()?.connections.iter().any(|connection| connection.id == id) {
        bail!("no connection {id:?}");
    }
    let Some(token) = (env.stdin)().context("cannot read stdin")? else {
        bail!("pipe the token on stdin, for example `gh auth token | gargouille-cli connections token {id}`");
    };
    let usage = if write { TokenUse::Write } else { TokenUse::Read };
    store_token(env, out, id, usage, &token)?;
    Ok(ExitCode::SUCCESS)
}

fn store_token(env: &Env, out: &mut dyn Write, id: &str, usage: TokenUse, token: &str) -> anyhow::Result<()> {
    let token = token.trim();
    if token.is_empty() {
        bail!("the piped token is empty");
    }
    block_on(env.secrets.set(&gargouille_engine::account(id, usage), token))?;
    let which = if usage == TokenUse::Write {
        "Write token"
    } else {
        "Token"
    };
    writeln!(out, "{which} stored in the system keychain")?;
    Ok(())
}

fn test(env: &Env, out: &mut dyn Write, id: &str) -> anyhow::Result<ExitCode> {
    let engine = env.engine_on_demand()?;
    let outcome = block_on(engine.account(id.to_owned()));
    let connection_error = engine
        .status()
        .borrow()
        .connections
        .get(id)
        .and_then(|c| c.error.clone());
    match (outcome, connection_error) {
        (Ok(account), _) => {
            output::account(out, id, &account)?;
            Ok(ExitCode::SUCCESS)
        }
        // Why it did not connect says more than "not connected".
        (Err(gargouille_engine::Error::NotConnected(_)), Some(error)) => bail!("{id}: {error}"),
        (Err(error), _) => bail!("{id}: {error}"),
    }
}

fn watch(
    env: &Env,
    out: &mut dyn Write,
    err: &mut dyn Write,
    notify: bool,
    every: Duration,
    count: Option<usize>,
) -> anyhow::Result<ExitCode> {
    use futures::future::{Either, select};

    let engine = env.engine(false, every)?;
    let mut notifications = engine.notifications();
    let mut status = engine.status();
    // Listening first: a notification sent before anyone listens is lost.
    engine.sync_in_background();
    // Problems already said, so each is said once, when it appears.
    let mut said = std::collections::BTreeSet::new();
    let mut told = 0;
    writeln!(out, "Watching; Ctrl-C to stop.")?;
    out.flush()?;
    while count.is_none_or(|count| told < count) {
        // Whichever comes first; the other future is dropped, which loses nothing (a notification
        // stays queued, a status change stays marked).
        let next = block_on(async {
            let notification = std::pin::pin!(notifications.recv());
            let changed = std::pin::pin!(status.changed());
            match select(notification, changed).await {
                Either::Left((told, _)) => Either::Left(told),
                Either::Right((changed, _)) => Either::Right(changed.is_ok()),
            }
        });
        match next {
            Either::Left(Ok(notification)) => {
                output::notification(out, &notification)?;
                out.flush()?;
                told += 1;
                if notify {
                    show(&notification);
                }
            }
            Either::Left(Err(gargouille_engine::RecvError::Lagged(missed))) => {
                writeln!(err, "{missed} notifications were missed")?;
            }
            Either::Left(Err(gargouille_engine::RecvError::Closed)) | Either::Right(false) => break,
            Either::Right(true) => {
                let current: std::collections::BTreeSet<String> =
                    output::problem_lines(&status.borrow_and_update()).into_iter().collect();
                for line in current.difference(&said) {
                    writeln!(err, "{line}")?;
                }
                said = current;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn serve(env: &Env, out: &mut dyn Write, notify: bool, every: Duration) -> anyhow::Result<ExitCode> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    // The socket and the service belong to this runtime.
    let _runtime = runtime.enter();
    let engine = std::sync::Arc::new(env.engine(false, every)?);
    let path = gargouille_service::socket_path(&env.paths);
    let socket = gargouille_service::Socket::bind(&path)?;
    // The service and the notifier listen before the feeds are read: nothing is missed.
    let service = gargouille_service::Service::new(std::sync::Arc::clone(&engine), env!("CARGO_PKG_VERSION"));
    let mut notifications = engine.notifications();
    engine.sync_in_background();
    writeln!(out, "Serving on {}; Ctrl-C to stop.", socket.path().display())?;
    out.flush()?;
    runtime.block_on(async {
        let notifier = async {
            if notify {
                loop {
                    match notifications.recv().await {
                        Ok(notification) => show(&notification),
                        Err(gargouille_engine::RecvError::Lagged(_)) => {}
                        Err(gargouille_engine::RecvError::Closed) => break,
                    }
                }
            }
            std::future::pending::<()>().await;
        };
        tokio::select! {
            () = service.run(socket, stopped()) => {}
            () = notifier => {}
        }
    });
    Ok(ExitCode::SUCCESS)
}

/// Resolves on Ctrl-C, or when the system asks the process to stop (SIGTERM: a logout, `kill`,
/// systemd), so the socket is removed either way.
async fn stopped() {
    #[cfg(unix)]
    {
        let Ok(mut terminate) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// A desktop notification: plain text only (some daemons read markup in the body), and a link
/// only when it is one.
fn show(notification: &gargouille_engine::Notification) {
    let url = notification
        .url
        .starts_with("https://")
        .then(|| output::escape_markup(&output::clean(&notification.url)));
    let shown = notify_rust::Notification::new()
        .appname("Gargouille")
        .summary(&output::clean(&notification.title))
        .body(&url.unwrap_or_default())
        .show();
    if let Err(error) = shown {
        tracing::warn!("cannot show a desktop notification: {error}");
    }
}

/// `url` without a trailing slash, if it is an `https://` URL.
fn https_url(url: &str) -> anyhow::Result<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| anyhow::anyhow!("{url:?} is not an https:// URL: tokens are only sent over HTTPS"))?;
    if rest.is_empty() || rest.contains(char::is_whitespace) {
        bail!("{url:?} is not a URL");
    }
    Ok(url.to_owned())
}
