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
struct FakeSecrets(Mutex<HashMap<String, String>>);

impl TokenStore for FakeSecrets {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        let token = self.0.lock().unwrap().get(account).cloned();
        Box::pin(async move { Ok(token) })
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

    /// Runs `args` with `stdin` piped (`None`: a terminal); returns the exit code and stdout, with
    /// the temporary directory shown as `<root>`.
    fn run(&self, args: &str, stdin: Option<&str>) -> (ExitCode, String) {
        let cli = Cli::try_parse_from(std::iter::once("gargouille-cli").chain(args.split_whitespace())).unwrap();
        let stdin = stdin.map(str::to_owned);
        let env = Env {
            paths: Paths::in_root(&self.dir.0),
            secrets: Arc::clone(&self.secrets) as Arc<dyn SecretStore>,
            kinds: vec![Arc::new(FakeKind(Arc::clone(&self.fake)))],
            stdin: Box::new(move || stdin.clone()),
        };
        let mut out = Vec::new();
        let code = run(cli.command, &env, &mut out).unwrap_or_else(|error| {
            out.extend(format!("error: {error:#}\n").bytes());
            ExitCode::FAILURE
        });
        let text = String::from_utf8(out)
            .unwrap()
            .replace(&self.dir.0.display().to_string(), "<root>")
            .replace('\\', "/");
        (code, text)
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
