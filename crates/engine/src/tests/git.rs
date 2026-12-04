//! Sessions working in git, through the engine, with the fake agent as a process and a bare
//! repository as the forge (a `file://` URL): a worktree at a pull request's head, at the default
//! branch, or the clone itself; the agent getting no token; snapshots at each turn's end; links
//! found and offered; pushing and opening a pull request on the user's click; the worktree going
//! with its session, never the clone. No network, no real token, the user's git configuration
//! kept out.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_model::agent::{
    Entry, LinkFound, LinkState, MessageRole, OpenChange, PushOptions, SessionKey, SnapshotPoint, StartOptions,
    WorktreeAt, WorktreeRequest,
};
use gargouille_model::{Item, ItemKey, ItemState, ItemType, Timestamp};
use gargouille_source::{
    Account, ChangeRequest, ConnectionConfig, Connector, FeedConfig, FeedKind, FeedState, GitAccess, Lookup, Poll,
    Secrets, SourceKind,
};

use super::{TempDir, fake_agent};
use crate::git::tests::{Scratch, files_holding};
use crate::{AgentsConfig, Changed, Engine, EngineOptions, GitOptions, SourcesConfig, TokenStore};

const TOKEN: &str = "forge-read-token-81c2";
const WRITE_TOKEN: &str = "forge-write-token-93d4";

/// Runs `future` on a runtime of its own.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    futures::executor::block_on(future)
}

/// What the forge's connector was asked, and answers.
#[derive(Default)]
struct Forge {
    base_url: String,
    lookups: Mutex<Vec<Lookup>>,
    opened: Mutex<Vec<(String, ChangeRequest)>>,
}

struct ForgeKind(Arc<Forge>);
struct ForgeConnector(Arc<Forge>);

impl SourceKind for ForgeKind {
    fn id(&self) -> &'static str {
        "forge"
    }

    fn identity(&self) -> gargouille_model::SourceIdentity {
        gargouille_model::SourceIdentity {
            id: "forge",
            name: "Forge",
            mark: b"<svg/>",
            color_light: 0,
            color_dark: 0,
        }
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[]
    }

    fn connect(
        &self,
        _connection: &ConnectionConfig,
        _secrets: &dyn Secrets,
    ) -> gargouille_source::Result<Arc<dyn Connector>> {
        Ok(Arc::new(ForgeConnector(Arc::clone(&self.0))))
    }

    fn git_access(&self, _connection: &ConnectionConfig) -> Option<GitAccess> {
        Some(GitAccess {
            base_url: self.0.base_url.clone(),
            username: "x-access-token",
            change_refs: "refs/pull",
        })
    }

    /// `https://forge.test/<owner>/<repo>/pull/<n>`.
    fn parse_link(&self, text: &str) -> Option<ItemKey> {
        let rest = text.trim().strip_prefix("https://forge.test/")?;
        let mut parts = rest.split('/');
        let (owner, repo, kind, number) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let number = number.parse().ok()?;
        (kind == "pull").then(|| ItemKey::change("forge", "forge.test", &format!("{owner}/{repo}"), number))
    }
}

fn change(number: u64) -> ItemKey {
    ItemKey::change("forge", "forge.test", "acme/widget", number)
}

fn item(number: u64) -> Item {
    Item {
        key: change(number),
        connection: "forge".into(),
        item_type: ItemType::PullRequest,
        title: format!("Change {number}"),
        state: ItemState::Open,
        url: format!("https://forge.test/acme/widget/pull/{number}"),
        author: None,
        author_is_bot: false,
        created_at: None,
        updated_at: Timestamp(1),
        labels: Vec::new(),
        ext: None,
    }
}

impl Connector for ForgeConnector {
    fn account(&self) -> BoxFuture<'_, gargouille_source::Result<Account>> {
        Box::pin(async {
            Ok(Account {
                login: "me".into(),
                scopes: Vec::new(),
                can_write: true,
            })
        })
    }

    fn poll<'a>(
        &'a self,
        _feed: &'a FeedConfig,
        _state: &'a FeedState,
    ) -> BoxFuture<'a, gargouille_source::Result<Poll>> {
        Box::pin(async { Err(gargouille_source::Error::Unsupported) })
    }

    /// The branch `agent-branch` has pull request 21.
    fn lookup<'a>(&'a self, query: &'a Lookup) -> BoxFuture<'a, gargouille_source::Result<Vec<Item>>> {
        Box::pin(async move {
            self.0.lookups.lock().unwrap().push(query.clone());
            Ok(match query {
                Lookup::Branch { branch, .. } if branch == "agent-branch" => vec![item(21)],
                _ => Vec::new(),
            })
        })
    }

    fn open_change<'a>(
        &'a self,
        repository: &'a str,
        change: &'a ChangeRequest,
    ) -> BoxFuture<'a, gargouille_source::Result<Item>> {
        Box::pin(async move {
            self.0
                .opened
                .lock()
                .unwrap()
                .push((repository.to_owned(), change.clone()));
            Ok(item(33))
        })
    }
}

struct ForgeTokens;

impl TokenStore for ForgeTokens {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, crate::Result<Option<String>>> {
        Box::pin(async move {
            Ok(match account {
                "forge" => Some(TOKEN.to_owned()),
                "forge:write" => Some(WRITE_TOKEN.to_owned()),
                _ => None,
            })
        })
    }
}

/// A forge, a clone of it, and an engine whose fake agent runs git with the scratch
/// configuration.
struct Setup {
    scratch: Scratch,
    forge: Arc<Forge>,
    clone: PathBuf,
    dir: TempDir,
}

impl Setup {
    fn new() -> Self {
        let scratch = Scratch::new();
        let base_url = scratch.forge();
        let clone = scratch.clone_of(&base_url);
        Self {
            forge: Arc::new(Forge {
                base_url,
                ..Forge::default()
            }),
            scratch,
            clone,
            dir: TempDir::new(),
        }
    }

    fn root(&self) -> PathBuf {
        self.dir.0.join("data")
    }

    fn engine(&self) -> Engine {
        let path = self.dir.0.join("agents.toml");
        let mut file = crate::AgentsFile::open(&path).unwrap();
        file.set_agent(&crate::NewAgent {
            id: "fake".into(),
            name: "Fake".into(),
            command: fake_agent().display().to_string(),
            args: Vec::new(),
            env: self.scratch.environment(),
        })
        .unwrap();
        file.set_agent(&crate::NewAgent {
            id: "missing".into(),
            name: "Missing".into(),
            command: "gargouille-no-such-agent".into(),
            args: Vec::new(),
            env: Vec::new(),
        })
        .unwrap();
        file.save().unwrap();
        let sources = "version = 1\n\n[[connection]]\nid = \"forge\"\nkind = \"forge\"\nurl = \"https://forge.test\"\n";
        let engine = Engine::start(EngineOptions {
            database: self.dir.0.join("gargouille.db"),
            sources: SourcesConfig::parse(sources).unwrap(),
            agents: AgentsConfig::load(&path).unwrap(),
            kinds: vec![Arc::new(ForgeKind(Arc::clone(&self.forge)))],
            tokens: Arc::new(ForgeTokens),
            poll_interval: Duration::from_secs(3600),
            git: GitOptions {
                root: self.root(),
                program: None,
                environment: self.scratch.environment(),
            },
        })
        .unwrap();
        block_on(engine.ready()).unwrap();
        engine
    }

    fn start(&self, engine: &Engine, agent: &str, at: WorktreeAt) -> crate::Result<SessionKey> {
        block_on(engine.start_session(
            agent.into(),
            self.clone.clone(),
            StartOptions {
                worktree: Some(WorktreeRequest {
                    connection: "forge".into(),
                    repository: "acme/widget".into(),
                    at,
                }),
                ..StartOptions::default()
            },
        ))
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        self.scratch.run(dir, args)
    }

    fn bare(&self) -> PathBuf {
        self.scratch.path("remote/acme/widget.git")
    }
}

/// The agent's last message.
fn said(engine: &Engine, key: SessionKey, prompt: &str) -> String {
    block_on(engine.prompt_text(key, prompt.into())).unwrap();
    block_on(engine.session(key))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .rev()
        .find_map(|entry| match entry.entry {
            Entry::Message {
                role: MessageRole::Agent,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .unwrap_or_default()
}

fn basic(token: &str) -> String {
    base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        format!("x-access-token:{token}"),
    )
}

/// A session at a pull request's head works in a worktree of its own, on a new branch, under
/// Gargouille's root; its agent runs there and is given no token, in no form; no token is written
/// anywhere.
#[test]
fn a_session_works_at_a_changes_head_and_its_agent_gets_no_token() {
    let setup = Setup::new();
    let engine = setup.engine();
    let key = setup.start(&engine, "fake", WorktreeAt::Change(7)).unwrap();

    let worktree = block_on(engine.worktree(key)).unwrap().unwrap();
    assert!(worktree.created);
    assert!(worktree.path.starts_with(setup.root()), "{}", worktree.path.display());
    assert_ne!(worktree.path, worktree.clone);
    let branch = worktree.branch.clone().unwrap();
    assert!(branch.starts_with("gargouille/"), "{branch}");
    assert_eq!(
        setup.git(&worktree.path, &["rev-parse", "HEAD"]),
        setup.git(&setup.bare(), &["rev-parse", "refs/pull/7/head"])
    );
    assert_eq!(setup.git(&worktree.path, &["branch", "--show-current"]), branch);
    let summary = block_on(engine.session(key)).unwrap().unwrap().summary;
    assert_eq!(summary.folder, worktree.path);
    // The fetch's own ref is not left behind; the clone's checkout is untouched.
    assert_eq!(setup.git(&setup.clone, &["for-each-ref", "refs/gargouille/"]), "");
    assert_eq!(setup.git(&setup.clone, &["branch", "--show-current"]), "main");

    let environment = said(&engine, key, "env");
    assert!(
        environment.contains("GIT_CONFIG_NOSYSTEM=1"),
        "the agent said its environment"
    );
    for secret in [
        TOKEN.to_owned(),
        WRITE_TOKEN.to_owned(),
        basic(TOKEN),
        basic(WRITE_TOKEN),
    ] {
        assert!(!environment.contains(&secret), "the agent got a token");
    }
    assert!(!environment.contains("extraHeader") && !environment.contains("GIT_CONFIG_KEY"));
    drop(engine);
    for secret in [
        TOKEN.to_owned(),
        WRITE_TOKEN.to_owned(),
        basic(TOKEN),
        basic(WRITE_TOKEN),
    ] {
        assert_eq!(files_holding(&setup.dir.0, secret.as_bytes()), Vec::<PathBuf>::new());
        assert_eq!(
            files_holding(&setup.scratch.dir.0, secret.as_bytes()),
            Vec::<PathBuf>::new()
        );
    }
}

/// At the default branch, as the forge has it; or in the clone itself, nothing created.
#[test]
fn a_session_works_at_the_default_branch_or_in_the_clone_itself() {
    let setup = Setup::new();
    let engine = setup.engine();

    let at_main = setup.start(&engine, "fake", WorktreeAt::DefaultBranch).unwrap();
    let worktree = block_on(engine.worktree(at_main)).unwrap().unwrap();
    assert_eq!(
        setup.git(&worktree.path, &["rev-parse", "HEAD"]),
        setup.git(&setup.bare(), &["rev-parse", "refs/heads/main"])
    );

    let in_clone = setup.start(&engine, "fake", WorktreeAt::Clone).unwrap();
    let worktree = block_on(engine.worktree(in_clone)).unwrap().unwrap();
    assert!(!worktree.created && worktree.branch.is_none());
    assert_eq!(
        std::fs::canonicalize(&worktree.path).unwrap(),
        std::fs::canonicalize(&setup.clone).unwrap()
    );
    // A session without one does not work in git.
    let plain = block_on(engine.start_session("fake".into(), setup.clone.clone(), StartOptions::default())).unwrap();
    assert_eq!(block_on(engine.worktree(plain)).unwrap(), None);
    assert!(matches!(
        block_on(engine.snapshots(plain)),
        Err(crate::Error::NoWorktree(key)) if key == plain
    ));
}

/// A start that fails leaves no worktree, branch or ref behind.
#[test]
fn a_failed_start_leaves_no_worktree_behind() {
    let setup = Setup::new();
    let engine = setup.engine();
    assert!(setup.start(&engine, "missing", WorktreeAt::Change(7)).is_err());
    assert!(setup.start(&engine, "fake", WorktreeAt::Change(99)).is_err());
    assert_eq!(setup.git(&setup.clone, &["branch", "--list", "gargouille/*"]), "");
    assert_eq!(setup.git(&setup.clone, &["for-each-ref", "refs/gargouille/"]), "");
    assert_eq!(
        setup
            .git(&setup.clone, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    let left = std::fs::read_dir(setup.root().join("worktrees")).map_or(0, Iterator::count);
    assert_eq!(left, 0);
}

/// Each turn's end snapshots the worktree, once something changed; diffs between them.
#[test]
fn a_turns_end_snapshots_the_worktree() {
    let setup = Setup::new();
    let engine = setup.engine();
    let key = setup.start(&engine, "fake", WorktreeAt::Change(7)).unwrap();
    let path = block_on(engine.worktree(key)).unwrap().unwrap().path;
    let head = setup.git(&path, &["rev-parse", "HEAD"]);

    std::fs::write(path.join("notes.txt"), "the agent's notes\n").unwrap();
    said(&engine, key, "hello");
    let snapshots = block_on(engine.snapshots(key)).unwrap();
    assert_eq!(snapshots.iter().map(|s| s.number).collect::<Vec<_>>(), [1]);
    said(&engine, key, "hello");
    assert_eq!(block_on(engine.snapshots(key)).unwrap().len(), 1, "nothing changed");
    std::fs::write(path.join("notes.txt"), "more notes\n").unwrap();
    said(&engine, key, "hello");
    assert_eq!(block_on(engine.snapshots(key)).unwrap().len(), 2);

    let first = block_on(engine.snapshot_diff(key, SnapshotPoint::Base, SnapshotPoint::Snapshot(1))).unwrap();
    assert!(first.contains("+the agent's notes"), "{first}");
    let second = block_on(engine.snapshot_diff(key, SnapshotPoint::Snapshot(1), SnapshotPoint::Snapshot(2))).unwrap();
    assert!(second.contains("+more notes"), "{second}");
    assert_eq!(setup.git(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(setup.git(&path, &["status", "--porcelain"]), "?? notes.txt");
}

/// Deleting a session removes the worktree Gargouille created, its branch and its snapshots;
/// never the clone. A session only detached keeps its worktree.
#[test]
fn a_worktree_goes_with_its_session_never_the_clone() {
    let setup = Setup::new();
    let engine = setup.engine();
    let key = setup.start(&engine, "fake", WorktreeAt::Change(7)).unwrap();
    let in_clone = setup.start(&engine, "fake", WorktreeAt::Clone).unwrap();
    let worktree = block_on(engine.worktree(key)).unwrap().unwrap();
    std::fs::write(worktree.path.join("notes.txt"), "notes\n").unwrap();
    std::fs::write(setup.clone.join("mine.txt"), "the user's\n").unwrap();
    said(&engine, key, "hello");
    said(&engine, in_clone, "hello");
    assert_eq!(block_on(engine.snapshots(in_clone)).unwrap().len(), 1);

    // Detached: it stays.
    drop(engine);
    let engine = setup.engine();
    assert!(worktree.path.join("notes.txt").exists());

    block_on(engine.delete_session(key)).unwrap();
    block_on(engine.delete_session(in_clone)).unwrap();
    assert!(!worktree.path.exists());
    assert_eq!(setup.git(&setup.clone, &["branch", "--list", "gargouille/*"]), "");
    assert_eq!(setup.git(&setup.clone, &["for-each-ref", "refs/gargouille/"]), "");
    assert!(setup.clone.join("mine.txt").exists() && setup.clone.join("README.md").exists());
}

/// On the user's click: the worktree's branch is pushed with Gargouille's token, logged, and a
/// pull request opened through the source, logged after it and linked to the session.
#[test]
fn pushing_and_opening_a_change_on_the_users_click() {
    let setup = Setup::new();
    let engine = setup.engine();
    let key = setup.start(&engine, "fake", WorktreeAt::DefaultBranch).unwrap();
    let path = block_on(engine.worktree(key)).unwrap().unwrap().path;
    std::fs::write(path.join("fix.rs"), "fn fixed() {}\n").unwrap();
    setup.git(&path, &["add", "-A"]);
    setup.git(&path, &["commit", "-qm", "the fix"]);

    let pushed = block_on(engine.push(
        key,
        PushOptions {
            branch: "fix-cache".into(),
            open_change: Some(OpenChange {
                title: "Fix the cache".into(),
                body: "From a session.".into(),
                base: "main".into(),
            }),
        },
    ))
    .unwrap();

    assert_eq!(pushed.branch, "fix-cache");
    assert_eq!(pushed.change, Some(change(33)));
    assert_eq!(pushed.url.as_deref(), Some("https://forge.test/acme/widget/pull/33"));
    assert_eq!(
        setup.git(&setup.bare(), &["rev-parse", "refs/heads/fix-cache"]),
        setup.git(&path, &["rev-parse", "HEAD"])
    );
    let opened = setup.forge.opened.lock().unwrap().clone();
    assert_eq!(
        opened,
        [(
            "acme/widget".to_owned(),
            ChangeRequest {
                head: "fix-cache".into(),
                base: "main".into(),
                title: "Fix the cache".into(),
                body: "From a session.".into(),
            }
        )]
    );
    let links = block_on(engine.session_links(key)).unwrap();
    assert_eq!(
        links
            .iter()
            .map(|link| (link.item.clone(), link.state, link.found))
            .collect::<Vec<_>>(),
        [(change(33), LinkState::Linked, LinkFound::Opened)]
    );
    let writes = engine.shared.store.read(|r| r.writes(10)).unwrap();
    let logged: Vec<(&str, &str, &str, bool)> = writes
        .iter()
        .rev()
        .map(|write| {
            (
                write.action.as_str(),
                write.key.as_str(),
                write.status.as_str(),
                write.parent.is_some(),
            )
        })
        .collect();
    assert_eq!(
        logged,
        [
            ("push", "forge:forge.test/acme/widget", "ok", false),
            ("open_change", "forge:forge.test/acme/widget", "ok", true),
        ]
    );
    // A bad branch name is refused before anything is sent.
    assert!(
        block_on(engine.push(
            key,
            PushOptions {
                branch: "-bad".into(),
                open_change: None,
            }
        ))
        .is_err()
    );
}

/// At a turn's end, the pull requests named in its tool calls and those of the branches pushed
/// from the worktree are offered, stored, and published as a change of the session; the user
/// links or dismisses each; one dismissed is not offered again; none is linked by itself.
#[test]
fn links_found_at_a_turns_end_wait_for_the_user() {
    let setup = Setup::new();
    let engine = setup.engine();
    let key = setup.start(&engine, "fake", WorktreeAt::Change(7)).unwrap();
    let mut changes = engine.changes();

    said(
        &engine,
        key,
        "tool opened https://forge.test/acme/widget/pull/12 (see also #3)",
    );
    let links = block_on(engine.session_links(key)).unwrap();
    assert_eq!(
        links
            .iter()
            .map(|link| (link.item.clone(), link.state, link.found))
            .collect::<Vec<_>>(),
        [(change(12), LinkState::Suggested, LinkFound::ToolCall)]
    );
    let published = std::iter::from_fn(|| changes.try_recv().ok())
        .flat_map(|commit| commit.changes)
        .any(|change| change.entity == Changed::Session && change.key == key.0.to_string());
    assert!(published);

    said(&engine, key, "run git push origin HEAD:refs/heads/agent-branch");
    // Once the turn's end is done.
    let links = block_on(engine.session_links(key)).unwrap();
    assert!(
        links.iter().any(|link| link.item == change(21)
            && link.state == LinkState::Suggested
            && link.found == LinkFound::Pushed),
        "{links:?}"
    );
    let lookups = setup.forge.lookups.lock().unwrap().clone();
    assert_eq!(
        lookups,
        [Lookup::Branch {
            repository: "acme/widget".into(),
            branch: "agent-branch".into(),
        }]
    );
    block_on(engine.link_item(key, change(12))).unwrap();
    block_on(engine.dismiss_link(key, change(21))).unwrap();
    said(&engine, key, "tool again https://forge.test/acme/widget/pull/12");
    let links = block_on(engine.session_links(key)).unwrap();
    assert_eq!(
        links
            .iter()
            .map(|link| (link.item.clone(), link.state, link.found))
            .collect::<Vec<_>>(),
        [
            (change(12), LinkState::Linked, LinkFound::ToolCall),
            (change(21), LinkState::Dismissed, LinkFound::Pushed),
        ]
    );
}
