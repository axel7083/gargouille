//! The commands' output, against a temporary directory, fake secrets and a fake source kind.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use clap::Parser as _;
use futures::future::BoxFuture;
use gargouille_engine::TokenStore;
use gargouille_model::{Action, FeedEntry, Item, ItemKey, ItemState, ItemType, Reason, Timestamp};
use gargouille_platform::Paths;
use gargouille_source::{
    Account, ConnectionConfig, Connector, Error as SourceError, FeedConfig, FeedKind, FeedState, Poll, Receipt,
    Secrets, SourceKind, Target, TokenUse,
};

use crate::commands::{Cli, Env, SecretStore, run};

// ----- fakes -----

#[derive(Default)]
struct Fake {
    polls: Mutex<VecDeque<Poll>>,
    done: Mutex<Vec<Target>>,
    refuse_done: Mutex<bool>,
    /// The next poll fails with this.
    fail_poll: Mutex<Option<SourceError>>,
}

struct FakeKind(Arc<Fake>);
struct FakeConnector(Arc<Fake>);

impl SourceKind for FakeKind {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[FeedKind {
            id: "notifications",
            label: "Notifications",
        }]
    }

    fn connect(
        &self,
        connection: &ConnectionConfig,
        secrets: &dyn Secrets,
    ) -> gargouille_source::Result<Arc<dyn Connector>> {
        if secrets.token(&connection.id, TokenUse::Read).is_none() {
            return Err(SourceError::Unauthorized(format!(
                "no token stored for {:?}",
                connection.id
            )));
        }
        Ok(Arc::new(FakeConnector(Arc::clone(&self.0))))
    }
}

impl Connector for FakeConnector {
    fn account(&self) -> BoxFuture<'_, gargouille_source::Result<Account>> {
        Box::pin(async {
            Ok(Account {
                login: "me".into(),
                scopes: vec!["notifications".into(), "repo".into()],
                can_write: true,
            })
        })
    }

    fn poll<'a>(
        &'a self,
        _feed: &'a FeedConfig,
        state: &'a FeedState,
    ) -> BoxFuture<'a, gargouille_source::Result<Poll>> {
        if let Some(error) = self.0.fail_poll.lock().unwrap().take() {
            return Box::pin(async move { Err(error) });
        }
        let next = self.0.polls.lock().unwrap().pop_front();
        let state = state.clone();
        Box::pin(async move {
            Ok(next.unwrap_or(Poll {
                entries: Vec::new(),
                unchanged: true,
                complete: true,
                state,
                next_poll_after: None,
                quota: None,
            }))
        })
    }

    fn actions(&self, _item: &Item, _sections: &[gargouille_model::Section]) -> Vec<Action> {
        vec![Action::MarkDone]
    }

    fn perform<'a>(
        &'a self,
        target: &'a Target,
        _action: &'a Action,
    ) -> BoxFuture<'a, gargouille_source::Result<Receipt>> {
        self.0.done.lock().unwrap().push(target.clone());
        let refuse = *self.0.refuse_done.lock().unwrap();
        Box::pin(async move {
            if refuse {
                Err(SourceError::Unreachable("VPN down".into()))
            } else {
                Ok(Receipt::default())
            }
        })
    }
}

#[derive(Default)]
struct FakeSecrets(Mutex<HashMap<String, String>>, Mutex<bool>);

impl TokenStore for FakeSecrets {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        let broken = *self.1.lock().unwrap();
        let token = self.0.lock().unwrap().get(account).cloned();
        Box::pin(async move {
            if broken {
                return Err(gargouille_engine::Error::Secrets("no Secret Service on D-Bus".into()));
            }
            Ok(token)
        })
    }
}

impl SecretStore for FakeSecrets {
    fn set<'a>(&'a self, account: &'a str, secret: &'a str) -> BoxFuture<'a, anyhow::Result<()>> {
        self.0.lock().unwrap().insert(account.to_owned(), secret.to_owned());
        Box::pin(async { Ok(()) })
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "gargouille-cli-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            Timestamp::now().0
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ----- a test bench -----

struct Bench {
    dir: TempDir,
    fake: Arc<Fake>,
    secrets: Arc<FakeSecrets>,
}

impl Bench {
    fn new() -> Self {
        Self {
            dir: TempDir::new(),
            fake: Arc::default(),
            secrets: Arc::default(),
        }
    }

    /// Runs `args` with `stdin` piped (`None`: a terminal); returns the exit code and what a
    /// terminal shows (stdout, then stderr), with the temporary directory shown as `<root>`.
    fn run(&self, args: &str, stdin: Option<&str>) -> (ExitCode, String) {
        let (code, out, err) = self.run_split(args, stdin);
        (code, out + &err)
    }

    /// [`Bench::run`], with stdout and stderr apart.
    fn run_split(&self, args: &str, stdin: Option<&str>) -> (ExitCode, String, String) {
        let cli = Cli::try_parse_from(std::iter::once("gargouille-cli").chain(args.split_whitespace())).unwrap();
        let stdin = stdin.map(str::to_owned);
        let env = Env {
            paths: Paths::in_root(&self.dir.0),
            secrets: Arc::clone(&self.secrets) as Arc<dyn SecretStore>,
            kinds: vec![Arc::new(FakeKind(Arc::clone(&self.fake)))],
            stdin: Box::new(move || Ok(stdin.clone())),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(cli.command, &env, &mut out, &mut err).unwrap_or_else(|error| {
            err.extend(format!("error: {error:#}\n").bytes());
            ExitCode::FAILURE
        });
        let text = |bytes: Vec<u8>| {
            String::from_utf8(bytes)
                .unwrap()
                .replace(&self.dir.0.display().to_string(), "<root>")
                .replace('\\', "/")
        };
        (code, text(out), text(err))
    }

    fn out(&self, args: &str) -> String {
        self.run(args, None).1
    }

    fn add_connection(&self) {
        let (code, _) = self.run(
            "connections add work --kind fake --url https://example.com --feed notifications",
            Some("t0ken\n"),
        );
        assert_eq!(code, ExitCode::SUCCESS);
    }
}

fn key(number: u64) -> ItemKey {
    ItemKey::change("fake", "example.com", "acme/widget", number)
}

fn entry(number: u64, reason: Reason, state: ItemState) -> FeedEntry {
    FeedEntry {
        item: Item {
            key: key(number),
            connection: "work".into(),
            item_type: ItemType::PullRequest,
            title: format!("Change {number}"),
            state,
            url: format!("https://example.com/acme/widget/pull/{number}"),
            author: Some("someone".into()),
            author_is_bot: false,
            created_at: None,
            updated_at: Timestamp(1000 - i64::try_from(number).unwrap()),
            labels: Vec::new(),
            ext: None,
        },
        thread: Some(format!("thread-{number}")),
        reason: Some(reason),
        unread: true,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item: false,
    }
}

fn two_items() -> Poll {
    Poll {
        entries: vec![
            entry(1, Reason::ReviewRequested, ItemState::Open),
            entry(2, Reason::Subscribed, ItemState::Merged),
        ],
        unchanged: false,
        complete: true,
        state: FeedState::default(),
        next_poll_after: None,
        quota: Some(gargouille_source::Quota {
            remaining: 4990,
            limit: 5000,
            reset_at: None,
        }),
    }
}

// ----- tests -----

#[test]
fn a_connection_is_added_with_its_piped_token_and_listed() {
    let bench = Bench::new();
    assert_eq!(
        bench.out("connections list"),
        "No connections yet (<root>/config/sources.toml). Add one with `gargouille-cli connections add`.\n"
    );

    let (_, added) = bench.run(
        "connections add work --kind fake --url https://example.com --feed notifications",
        Some("t0ken\n"),
    );
    assert_eq!(
        added,
        "Added work to <root>/config/sources.toml\nToken stored in the system keychain\n"
    );
    assert_eq!(bench.secrets.0.lock().unwrap()["work"], "t0ken", "trimmed");
    bench.out("connections add public --kind fake --url https://example.org --no-auth");

    assert_eq!(
        bench.out("connections list"),
        "work    fake  https://example.com  token; notifications\n\
         public  fake  https://example.org  no account; no feeds\n"
    );
}

#[test]
fn a_token_is_never_read_from_a_terminal() {
    let bench = Bench::new();
    let (_, added) = bench.run("connections add work --kind fake --url https://example.com", None);
    assert!(added.ends_with("No token yet: pipe one into `gargouille-cli connections token work`\n"));
    let (code, refused) = bench.run("connections token work", None);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(refused.contains("pipe the token on stdin"));

    assert_eq!(
        bench.run("connections token work --write", Some("w")).0,
        ExitCode::SUCCESS
    );
    assert_eq!(bench.secrets.0.lock().unwrap()["work:write"], "w");
}

#[test]
fn bad_connections_are_refused_before_the_file_is_written() {
    let bench = Bench::new();
    bench.add_connection();
    let before = std::fs::read_to_string(bench.dir.0.join("config/sources.toml")).unwrap();

    assert_eq!(
        bench.out("connections add work --kind fake --url https://example.com"),
        "error: there is already a connection \"work\"\n"
    );
    assert_eq!(
        bench.out("connections add other --kind gitea --url https://example.com"),
        "error: unknown kind \"gitea\"; this build knows fake\n"
    );
    assert_eq!(
        bench.out("connections add other --kind fake --url https://example.com --feed board"),
        "error: fake has no \"board\" feed; it has notifications\n"
    );
    assert_eq!(
        std::fs::read_to_string(bench.dir.0.join("config/sources.toml")).unwrap(),
        before
    );
}

#[test]
fn testing_a_connection_asks_its_source() {
    let bench = Bench::new();
    bench.add_connection();
    assert_eq!(
        bench.out("connections test work"),
        "work: signed in as me (scopes: notifications, repo), can write\n"
    );

    bench.secrets.0.lock().unwrap().clear();
    assert_eq!(
        bench.out("connections test work"),
        "error: work: not authorized: no token stored for \"work\"\n"
    );
}

#[test]
fn sync_reads_the_feeds_and_the_inbox_lists_what_is_not_done() {
    let bench = Bench::new();
    bench.add_connection();
    assert_eq!(bench.out("inbox"), "Nothing here.\n");
    bench.fake.polls.lock().unwrap().push_back(two_items());

    assert_eq!(
        bench.out("sync"),
        "work: 4990 of 5000 requests left\nwork-notifications: read\n"
    );
    assert_eq!(
        bench.out("inbox"),
        "needs me  fake:example.com/acme/widget!1  Change 1  (review requested, open)\n\
         dismissed fake:example.com/acme/widget!2  Change 2  (subscribed, merged)\n"
    );
    assert_eq!(
        bench.out("inbox --needs-me"),
        "needs me  fake:example.com/acme/widget!1  Change 1  (review requested, open)\n"
    );
}

#[test]
fn done_marks_an_item_done_here_and_at_its_source() {
    let bench = Bench::new();
    bench.add_connection();
    bench.fake.polls.lock().unwrap().push_back(two_items());
    bench.out("sync");

    assert_eq!(
        bench.out("done fake:example.com/acme/widget!1"),
        "Done: fake:example.com/acme/widget!1\n"
    );
    assert_eq!(
        bench.fake.done.lock().unwrap()[0].thread.as_deref(),
        Some("thread-1"),
        "the source is told which notification"
    );
    assert!(!bench.out("inbox").contains("!1 "));
    assert!(bench.out("inbox --all").contains("(review requested, open, done)"));

    *bench.fake.refuse_done.lock().unwrap() = true;
    let (code, out) = bench.run("done fake:example.com/acme/widget!2", None);
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(out, "Done here, but not at its source: unreachable: VPN down\n");
    assert_eq!(bench.out("inbox"), "Nothing here.\n");
}

#[test]
fn an_unknown_item_cannot_be_done() {
    let bench = Bench::new();
    assert_eq!(
        bench.out("done fake:example.com/acme/widget!9"),
        "error: unknown item fake:example.com/acme/widget!9\n"
    );
}

#[test]
fn forge_text_cannot_drive_the_terminal() {
    let bench = Bench::new();
    bench.add_connection();
    let mut poll = two_items();
    poll.entries[0].item.title = "Fix\u{1b}]52;c;cm0gLXJmIH4=\u{7}\r\nneeds me  forged line\u{202e}".into();
    bench.fake.polls.lock().unwrap().push_back(poll);
    bench.out("sync");

    let inbox = bench.out("inbox --needs-me");

    assert_eq!(inbox.lines().count(), 1, "one line per item: {inbox:?}");
    assert!(!inbox.contains('\u{1b}') && !inbox.contains('\r') && !inbox.contains('\u{202e}'));
    assert!(inbox.contains("Fix�]52;c;cm0gLXJmIH4=���needs me  forged line�"));
}

#[test]
fn a_failed_sync_says_so_and_fails() {
    let bench = Bench::new();
    bench.add_connection();
    *bench.fake.fail_poll.lock().unwrap() = Some(SourceError::Unauthorized("Bad credentials".into()));

    let (code, out, err) = bench.run_split("sync", None);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(out, "");
    assert_eq!(
        err,
        "work: not authorized: Bad credentials\nwork-notifications: not authorized: Bad credentials\n"
    );

    // inbox --sync still lists what is stored, and says what could not be read.
    *bench.fake.fail_poll.lock().unwrap() = Some(SourceError::Unreachable("VPN down".into()));
    let (code, out, err) = bench.run_split("inbox --sync", None);
    assert_eq!((code, out.as_str()), (ExitCode::FAILURE, "Nothing here.\n"));
    assert!(err.contains("work-notifications: unreachable: VPN down"), "{err}");
}

#[test]
fn a_connection_is_written_only_once_its_token_and_url_are_good() {
    let bench = Bench::new();
    let sources = bench.dir.0.join("config/sources.toml");
    // `< /dev/null`: piped, but empty.
    assert_eq!(
        bench.run("connections add work --kind fake --url https://example.com", Some("")),
        (ExitCode::FAILURE, "error: the piped token is empty\n".to_owned())
    );
    assert!(!sources.exists(), "nothing half-added");
    assert_eq!(
        bench.out("connections add work --kind fake --url http://example.com --no-auth"),
        "error: \"http://example.com\" is not an https:// URL: tokens are only sent over HTTPS\n"
    );
    assert!(!sources.exists());
    bench.add_connection();
}

#[test]
fn connections_are_listed_even_when_the_keychain_cannot_be_read() {
    let bench = Bench::new();
    bench.add_connection();
    *bench.secrets.1.lock().unwrap() = true;

    let (code, out, err) = bench.run_split("connections list", None);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(out, "work  fake  https://example.com  token unknown; notifications\n");
    assert_eq!(
        err,
        "cannot read the system keychain: secrets: no Secret Service on D-Bus\n"
    );
}

#[test]
fn done_without_a_connected_source_says_so() {
    let bench = Bench::new();
    bench.add_connection();
    bench.fake.polls.lock().unwrap().push_back(two_items());
    bench.out("sync");
    bench.secrets.0.lock().unwrap().clear();

    let (code, out) = bench.run("done fake:example.com/acme/widget!1", None);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(
        out,
        "Done here, but not at its source: connection \"work\" is not connected\n"
    );
    assert_eq!(
        bench.out("inbox --needs-me"),
        "Nothing here.\n",
        "done here all the same"
    );
}

#[test]
fn watch_tells_each_new_item_that_needs_me_and_the_problems_once() {
    let bench = Bench::new();
    bench.add_connection();
    let mut poll = two_items();
    // New since the engine started: it is told.
    poll.entries[0].item.updated_at = Timestamp(Timestamp::now().0 + 60_000);
    bench.fake.polls.lock().unwrap().push_back(poll);

    let (code, out, err) = bench.run_split("watch --count 1", None);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        out,
        "Watching; Ctrl-C to stop.\nfake:example.com/acme/widget!1  Change 1  https://example.com/acme/widget/pull/1\n"
    );
    assert_eq!(err, "");
}

#[test]
fn sources_toml_starts_with_its_version_and_typos_are_said() {
    let bench = Bench::new();
    bench.add_connection();
    let path = bench.dir.0.join("config/sources.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("version = 1\n"), "{text}");

    std::fs::write(
        &path,
        text.replace(
            "kind = \"notifications\"",
            "kind = \"notifications\"\njql_query = \"x\"",
        ),
    )
    .unwrap();
    let (_, out, err) = bench.run_split("connections list", None);
    assert!(out.contains("work"));
    assert_eq!(
        err,
        "warning: feed \"work-notifications\": `jql_query` is unknown to a fake notifications feed, left out\n"
    );

    std::fs::write(
        &path,
        "[[connection]]\nid = \"x\"\nkind = \"fake\"\nurl = \"https://example.com\"\n",
    )
    .unwrap();
    let (code, out) = bench.run("connections list", None);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(out.contains("add `version = 1`"), "{out}");
}
