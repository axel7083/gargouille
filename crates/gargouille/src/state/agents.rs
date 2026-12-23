//! What Gargouille knows of the coding agents: `agents.toml` (with Gargouille's own), whether each
//! one's program is found, what each said about itself when it was started, and the secrets the
//! user asked to see. The pages and dialogs read it and ask it for changes.
//!
//! It knows no window: what goes wrong is what a change returns, for its caller to say.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gargouille_engine::{AgentConfig, AgentsConfig, AgentsFile, Engine, EnvValue, secret_account};
use gargouille_model::agent::CheckedAgent;
use gargouille_platform::Programs;
use gpui_kit::{App, Context, Entity, SharedString, Task};

use super::Bridge;
use crate::setup::{Vault, off_the_ui};
use crate::text;

/// What an agent said about itself, asked to the running engine: which starts it, then stops it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentCheck {
    /// Being asked.
    Checking,
    /// What it said, and how it reaches its model.
    Said(Box<CheckedAgent>),
    /// It did not start, or did not say: why.
    Failed(SharedString),
}

/// Why a secret was not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unkept {
    /// The keychain refused: nothing was written.
    Keychain(SharedString),
    /// `agents.toml` could not be saved: the keychain is as it was.
    File(SharedString),
}

/// The coding agents, shared by every settings page.
pub struct AgentsStore {
    /// `agents.toml`.
    file: PathBuf,
    /// The system keychain, where the agents' secrets are.
    vault: Arc<dyn Vault>,
    /// The login shell's `PATH`, where the agents' programs are looked up.
    programs: Programs,
    /// The running engine's bridge, when it started.
    bridge: Option<Entity<Bridge>>,
    /// What `agents.toml` says, with Gargouille's own agents, or why it cannot be read.
    agents: Result<AgentsConfig, SharedString>,
    /// Where each agent's program was found, on the login shell's `PATH`.
    found: HashMap<String, PathBuf>,
    /// Waiting for the login shell's `PATH`, or asking it again.
    resolving: Option<Task<()>>,
    /// What each agent said about itself, asked to the running engine.
    checks: HashMap<String, AgentCheck>,
    /// The checks in flight, by agent; a new one replaces (cancels) the last.
    checking: HashMap<String, Task<()>>,
    /// Giving the running engine `agents.toml` as written.
    applying: Option<Task<()>>,
    /// Reading a secret the user asked to see, by keychain account.
    reading: HashMap<String, Task<()>>,
    /// The secrets the user asked to see, by keychain account: read then, dropped once hidden, or
    /// once written again.
    shown_secrets: HashMap<String, SharedString>,
}

impl std::fmt::Debug for AgentsStore {
    /// Never the secrets shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentsStore")
            .field("file", &self.file)
            .field("checks", &self.checks)
            .finish_non_exhaustive()
    }
}

impl AgentsStore {
    /// The agents of the `agents.toml` at `file`, their secrets in `vault`, their programs looked
    /// up in `programs`: now, and once the login shell's `PATH` is resolved.
    pub(crate) fn new(file: PathBuf, vault: Arc<dyn Vault>, programs: Programs, cx: &mut Context<Self>) -> Self {
        let mut store = Self {
            file,
            vault,
            programs,
            bridge: None,
            agents: Err(SharedString::default()),
            found: HashMap::new(),
            resolving: None,
            checks: HashMap::new(),
            checking: HashMap::new(),
            applying: None,
            reading: HashMap::new(),
            shown_secrets: HashMap::new(),
        };
        store.read_file();
        store.follow_programs(cx);
        store
    }

    // What is known.

    /// The agents, Gargouille's own and `agents.toml`'s; none when it cannot be read.
    pub(crate) fn all(&self) -> &[AgentConfig] {
        self.agents.as_ref().map_or(&[][..], |agents| agents.agents.as_slice())
    }

    /// The agent `id`, if there is one.
    pub(crate) fn get(&self, id: &str) -> Option<&AgentConfig> {
        self.all().iter().find(|agent| agent.id == id)
    }

    /// Why `agents.toml` cannot be read, if it cannot.
    pub(crate) fn unreadable(&self) -> Option<&SharedString> {
        self.agents.as_ref().err()
    }

    /// Whether `id` is the agent a session starts with when none is chosen.
    pub(crate) fn is_default(&self, id: &str) -> bool {
        self.agents
            .as_ref()
            .is_ok_and(|agents| agents.default.as_deref() == Some(id))
    }

    /// Whether agent `id`'s program was found, the last time it was looked up.
    pub(crate) fn installed(&self, id: &str) -> bool {
        self.found.contains_key(id)
    }

    /// Where agent `id`'s program was found on the login shell's `PATH`, the last time it was
    /// looked up.
    pub(crate) fn found_at(&self, id: &str) -> Option<&Path> {
        self.found.get(id).map(PathBuf::as_path)
    }

    /// What agent `id` said about itself, once asked.
    pub(crate) fn check_of(&self, id: &str) -> Option<&AgentCheck> {
        self.checks.get(id)
    }

    /// How many sessions of agent `id` run with old settings: the engine's agents, as its
    /// bridge reads them (again on each change of `agents.toml`, and as sessions start
    /// and end).
    pub(crate) fn outdated(&self, id: &str, cx: &App) -> usize {
        let Some(bridge) = &self.bridge else { return 0 };
        let list = bridge.read(cx).sessions().read(cx);
        list.agents()
            .iter()
            .find(|agent| agent.id == id)
            .map_or(0, |agent| agent.outdated_sessions)
    }

    /// The value of agent `id`'s secret `name`, while the user asked to see it.
    pub(crate) fn shown_secret(&self, id: &str, name: &str) -> Option<SharedString> {
        self.shown_secrets.get(&secret_account(id, name)).cloned()
    }

    // Reading the file and looking the programs up.

    /// The engine started (`bridge` is on it), or did not: what the agents said to the last one
    /// goes.
    pub(crate) fn set_engine(&mut self, bridge: Option<Entity<Bridge>>, cx: &mut Context<Self>) {
        self.bridge = bridge;
        self.checks.clear();
        self.checking.clear();
        self.applying = None;
        cx.notify();
    }

    /// The running engine, when it started.
    fn engine(&self, cx: &App) -> Option<Arc<Engine>> {
        self.bridge.as_ref().map(|bridge| Arc::clone(bridge.read(cx).engine()))
    }

    /// Reads `agents.toml` again, and looks each agent's program up on the login shell's `PATH`
    /// as resolved (never waiting for it).
    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.read_file();
        cx.notify();
    }

    /// [`Self::reload`], telling nobody.
    fn read_file(&mut self) {
        self.agents = AgentsConfig::load(&self.file).map_err(|error| error.to_string().into());
        let programs = self.programs.current();
        self.found = self
            .all()
            .iter()
            .filter_map(|agent| programs.find(&agent.command).map(|found| (agent.id.clone(), found)))
            .collect();
    }

    /// Once the login shell's `PATH` is resolved (it is, off the UI thread, as the app starts),
    /// the agents' programs are looked up on it, and those found since are asked what they are.
    fn follow_programs(&mut self, cx: &mut Context<Self>) {
        let programs = self.programs.clone();
        let resolved = cx.background_executor().spawn(async move { programs.wait_resolved() });
        self.resolving = Some(cx.spawn(async move |store, cx| {
            resolved.await;
            let _ = store.update(cx, |store, cx| store.programs_changed(cx));
        }));
    }

    /// The login shell's `PATH` changed: looked up again; an agent found since is asked what it
    /// is, one no longer found says nothing.
    fn programs_changed(&mut self, cx: &mut Context<Self>) {
        let before: Vec<String> = self.found.keys().cloned().collect();
        self.reload(cx);
        self.checks.retain(|id, _| self.found.contains_key(id));
        let new: Vec<String> = self.found.keys().filter(|id| !before.contains(id)).cloned().collect();
        for id in new {
            self.check(&id, cx);
        }
    }

    /// The command row's "Check again": the login shell asked again (an install added a
    /// directory to it), `agents.toml` read again and given to the running engine, then agent
    /// `id` asked what it is.
    pub(crate) fn look_again(&mut self, id: &str, cx: &mut Context<Self>) {
        let programs = self.programs.clone();
        let refreshed = cx.background_executor().spawn(async move { programs.refresh() });
        let id = id.to_owned();
        self.resolving = Some(cx.spawn(async move |store, cx| {
            refreshed.await;
            let _ = store.update(cx, |store, cx| {
                store.written(cx);
                store.check(&id, cx);
            });
        }));
    }

    // Asking the agents what they are.

    /// Asks the running engine what agent `id` says about itself: the "Check again". Its program
    /// is looked up first; one not found is not started.
    pub(crate) fn check(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(agent) = self.get(id) else { return };
        let Some(found) = self.programs.find(&agent.command) else {
            self.found.remove(id);
            self.checks.remove(id);
            self.checking.remove(id);
            cx.notify();
            return;
        };
        self.found.insert(id.to_owned(), found);
        let Some(engine) = self.engine(cx) else {
            self.checks
                .insert(id.to_owned(), AgentCheck::Failed(text("settings.agent.no_engine")));
            cx.notify();
            return;
        };
        let call = engine.check_agent(id.to_owned());
        let key = id.to_owned();
        let task = cx.spawn(async move |store, cx| {
            let outcome = call.await;
            let _ = store.update(cx, |store, cx| {
                let check = match outcome {
                    Ok(checked) => AgentCheck::Said(Box::new(checked)),
                    Err(error) => AgentCheck::Failed(error.to_string().into()),
                };
                store.checking.remove(&key);
                store.checks.insert(key, check);
                cx.notify();
            });
        });
        self.checks.insert(id.to_owned(), AgentCheck::Checking);
        self.checking.insert(id.to_owned(), task);
        cx.notify();
    }

    /// Asks each installed agent (or `only` this one) what it says about itself, once per
    /// engine.
    pub(crate) fn check_once(&mut self, only: Option<&str>, cx: &mut Context<Self>) {
        if self.bridge.is_none() {
            return;
        }
        let unasked: Vec<String> = self
            .all()
            .iter()
            .map(|agent| agent.id.clone())
            .filter(|id| only.is_none_or(|only| only == id))
            .filter(|id| self.installed(id) && !self.checks.contains_key(id))
            .collect();
        for id in unasked {
            self.check(&id, cx);
        }
    }

    /// Provider `provider` changed: what the agents through it said is of the provider as it was,
    /// asked again.
    pub(crate) fn provider_changed(&mut self, provider: &str, cx: &mut Context<Self>) {
        let through: Vec<String> = self
            .through(provider)
            .map(|agent| agent.id.clone())
            .filter(|id| self.checks.contains_key(id))
            .collect();
        for id in through {
            self.check(&id, cx);
        }
    }

    /// The agents reaching their model through provider `provider`.
    pub(crate) fn through<'a>(&'a self, provider: &'a str) -> impl Iterator<Item = &'a AgentConfig> + 'a {
        self.all()
            .iter()
            .filter(move |agent| agent.provider.as_deref() == Some(provider))
    }

    // Writing `agents.toml`.

    /// Changes `agents.toml` with `change`, saves it and gives it to the running engine.
    ///
    /// # Errors
    ///
    /// Why it was not saved: nothing changed.
    pub(crate) fn change<T>(
        &mut self,
        change: impl FnOnce(&mut AgentsFile) -> gargouille_engine::Result<T>,
        cx: &mut Context<Self>,
    ) -> Result<T, SharedString> {
        let changed = AgentsFile::open(&self.file).and_then(|mut file| {
            let changed = change(&mut file)?;
            file.save()?;
            Ok(changed)
        });
        let changed = changed.map_err(|error| SharedString::from(error.to_string()))?;
        self.written(cx);
        Ok(changed)
    }

    /// `agents.toml` was written: read again, and given to the running engine, which keeps
    /// running: an agent's next session starts as the file now says, a running one keeps what it
    /// started with.
    fn written(&mut self, cx: &mut Context<Self>) {
        let before: Vec<AgentConfig> = self.all().to_vec();
        self.reload(cx);
        // What an agent said is of how it started: one added, or started otherwise now, is asked
        // again; one gone says nothing.
        let changed: Vec<String> = self
            .all()
            .iter()
            .filter(|agent| !before.iter().any(|old| old.id == agent.id && old.starts_like(agent)))
            .map(|agent| agent.id.clone())
            .collect();
        self.checks.retain(|id, _| {
            !changed.contains(id) && self.agents.as_ref().is_ok_and(|agents| agents.agent(id).is_some())
        });
        if let (Some(engine), Ok(config)) = (self.engine(cx), &self.agents) {
            let call = engine.set_agents(config.clone());
            self.applying = Some(cx.spawn(async move |store, cx| {
                if call.await.is_ok() {
                    let _ = store.update(cx, |store, cx| {
                        for id in changed {
                            if store.installed(&id) {
                                store.check(&id, cx);
                            }
                        }
                    });
                }
            }));
        }
    }

    /// Makes agent `id` the one a session starts with when none is chosen.
    ///
    /// # Errors
    ///
    /// As [`Self::change`].
    pub(crate) fn make_default(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), SharedString> {
        self.change(|file| file.set_default(Some(id)), cx)
    }

    /// Agent `id` reaches its model through provider `provider` (of `providers.toml`), or its own
    /// sign-in (`None`): the engine sets the provider each time it starts the agent.
    ///
    /// # Errors
    ///
    /// As [`Self::change`].
    pub(crate) fn choose_provider(
        &mut self,
        id: &str,
        provider: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        if self.get(id).and_then(|agent| agent.provider.as_deref()) == provider {
            return Ok(());
        }
        self.change(|file| file.set_provider(id, provider), cx)
    }

    /// Removes agent `id`, one the user added: no longer the default if it was. What it said
    /// goes only once it is gone from the file.
    ///
    /// # Errors
    ///
    /// As [`Self::change`].
    pub(crate) fn remove(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), SharedString> {
        self.change(
            |file| {
                // The file's default, not the one read before: it may have changed since.
                if file.config()?.default.as_deref() == Some(id) {
                    file.set_default(None)?;
                }
                file.remove_agent(id)
            },
            cx,
        )?;
        self.checks.remove(id);
        self.checking.remove(id);
        Ok(())
    }

    // An agent's variables.

    /// Writes agent `id`'s variable `name` to `agents.toml`: `value`, or none, which takes it off
    /// (a built-in one comes back as it is, one of the user's is gone). A value the keychain kept
    /// for it goes from there next, which the task returned does.
    ///
    /// # Errors
    ///
    /// As [`Self::change`]; the task's, why the keychain kept the value.
    pub(crate) fn set_variable(
        &mut self,
        id: &str,
        name: &str,
        value: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Task<Result<(), SharedString>>, SharedString> {
        let kept = matches!(
            self.get(id).and_then(|agent| agent.env.get(name)),
            Some(EnvValue::Keychain(_))
        );
        self.change(
            |file| match value {
                Some(value) => file.set_variable(id, name, &EnvValue::Plain(value.to_owned())),
                None => file.remove_variable(id, name),
            },
            cx,
        )?;
        if !kept {
            return Ok(Task::ready(Ok(())));
        }
        // Its own account only, never one the file names.
        let account = secret_account(id, name);
        self.reading.remove(&account);
        self.shown_secrets.remove(&account);
        let vault = Arc::clone(&self.vault);
        Ok(cx.spawn(async move |_, _| {
            off_the_ui(&vault, move |vault| vault.delete(account))
                .await
                .map_err(SharedString::from)
        }))
    }

    /// Shows the value of agent `id`'s secret `name` (read from the keychain now, its own account
    /// only), or hides it (dropped).
    pub(crate) fn show_secret(&mut self, id: &str, name: &str, show: bool, cx: &mut Context<Self>) {
        let account = secret_account(id, name);
        self.reading.remove(&account);
        if !show {
            self.shown_secrets.remove(&account);
            cx.notify();
            return;
        }
        let vault = Arc::clone(&self.vault);
        let key = account.clone();
        let task = cx.spawn(async move |store, cx| {
            let asked = key.clone();
            let read = off_the_ui(&vault, move |vault| vault.read(asked)).await;
            let _ = store.update(cx, |store, cx| {
                // Not there, or unreadable: it stays hidden.
                if let Ok(Some(value)) = read {
                    store.shown_secrets.insert(key, value.into());
                }
                cx.notify();
            });
        });
        self.reading.insert(account, task);
    }

    /// Keeps `value` as agent `id`'s secret `name`: the keychain written first (what it held kept
    /// aside), then its reference to `agents.toml`; when the file cannot be saved, the keychain
    /// gets back what it held. The running engine is told, so that the sessions started before
    /// count as on old settings.
    pub(crate) fn keep_secret(
        &mut self,
        (id, name, value): (String, String, String),
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Unkept>> {
        let vault = Arc::clone(&self.vault);
        let account = secret_account(&id, &name);
        cx.spawn(async move |store, cx| {
            let refused = |error: String| Unkept::Keychain(error.into());
            let (aside, written) = (account.clone(), account.clone());
            let held = off_the_ui(&vault, move |vault| vault.read(aside))
                .await
                .map_err(refused)?;
            off_the_ui(&vault, move |vault| vault.set(written, value))
                .await
                .map_err(refused)?;
            let reference = EnvValue::Keychain(account.clone());
            let saved = store
                .update(cx, |store, cx| {
                    store.change(|file| file.set_variable(&id, &name, &reference), cx)?;
                    store.shown_secrets.remove(&account);
                    // Told of the new value: its sessions started before use the old one.
                    Ok(store.engine(cx).map(|engine| engine.secret_written(id.clone())))
                })
                // Gargouille is closing: nothing was saved.
                .unwrap_or_else(|error| Err(error.to_string().into()));
            match saved {
                Ok(told) => {
                    if let Some(told) = told {
                        // Only the count of sessions on old settings depends on it.
                        let _: Result<(), _> = told.await;
                    }
                    Ok(())
                }
                Err(why) => {
                    // The keychain as it was.
                    let _ = match held {
                        Some(old) => off_the_ui(&vault, move |vault| vault.set(account, old)).await,
                        None => off_the_ui(&vault, move |vault| vault.delete(account)).await,
                    };
                    Err(Unkept::File(why))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::sync::Mutex;

    use futures::future::BoxFuture;
    use gargouille_engine::{NewAgent, TokenStore};
    use gargouille_platform::ProgramPath;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::*;

    /// The keychain, in memory; a deletion fails while `locked`.
    #[derive(Default)]
    struct Memory {
        kept: Mutex<HashMap<String, String>>,
        locked: Mutex<bool>,
    }

    impl Memory {
        fn holds(&self, account: &str) -> Option<String> {
            self.kept.lock().unwrap().get(account).cloned()
        }
    }

    impl TokenStore for Memory {
        fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
            let kept = self.holds(account);
            Box::pin(async move { Ok(kept) })
        }
    }

    impl Vault for Memory {
        fn set(&self, account: String, secret: String) -> BoxFuture<'static, Result<(), String>> {
            self.kept.lock().unwrap().insert(account, secret);
            Box::pin(async { Ok(()) })
        }

        fn delete(&self, account: String) -> BoxFuture<'static, Result<(), String>> {
            let locked = *self.locked.lock().unwrap();
            if !locked {
                self.kept.lock().unwrap().remove(&account);
            }
            Box::pin(async move { if locked { Err("locked".to_owned()) } else { Ok(()) } })
        }

        fn has(&self, account: String) -> BoxFuture<'static, Result<bool, String>> {
            let has = self.holds(&account).is_some();
            Box::pin(async move { Ok(has) })
        }

        fn read(&self, account: String) -> BoxFuture<'static, Result<Option<String>, String>> {
            let kept = self.holds(&account);
            Box::pin(async move { Ok(kept) })
        }
    }

    /// A store with no engine, its `agents.toml` in a folder of the test's own, removed with it.
    struct Fixture {
        folder: PathBuf,
        vault: Arc<Memory>,
        store: Entity<AgentsStore>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    impl Fixture {
        /// `name`: the test's, no other's.
        fn new(name: &str, cx: &mut TestAppContext) -> Self {
            // The keychain answers from a thread of its own.
            cx.executor().allow_parking();
            let folder = std::env::temp_dir().join(format!("gargouille-agents-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let vault = Arc::new(Memory::default());
            let (file, keychain) = (folder.join("agents.toml"), Arc::clone(&vault));
            let programs = Programs::fixed(ProgramPath::new(OsString::new(), None));
            let store = cx.new(|cx| AgentsStore::new(file, keychain, programs, cx));
            store.update(cx, |store, cx| {
                store
                    .change(
                        |file| {
                            file.set_agent(&NewAgent {
                                id: "mine".into(),
                                name: "Mine".into(),
                                command: "mine-acp".into(),
                                args: Vec::new(),
                                env: Vec::new(),
                            })
                        },
                        cx,
                    )
                    .unwrap();
            });
            Self { folder, vault, store }
        }

        /// Makes `agents.toml` one that cannot be read, nor changed.
        fn break_file(&self) {
            std::fs::write(self.folder.join("agents.toml"), "not = [toml").unwrap();
        }

        /// Keeps `value` as the secret `KEY` of the agent.
        async fn keep(&self, value: &str, cx: &mut TestAppContext) -> Result<(), Unkept> {
            let secret = ("mine".to_owned(), "KEY".to_owned(), value.to_owned());
            self.store.update(cx, |store, cx| store.keep_secret(secret, cx)).await
        }

        fn variable(&self, cx: &mut TestAppContext) -> Option<EnvValue> {
            self.store
                .read_with(cx, |store, _| store.get("mine")?.env.get("KEY").cloned())
        }
    }

    fn account() -> String {
        secret_account("mine", "KEY")
    }

    #[gpui_kit::test]
    fn removing_the_default_agent_leaves_no_default(cx: &mut TestAppContext) {
        let agents = Fixture::new("default", cx);
        agents.store.update(cx, |store, cx| {
            store.make_default("mine", cx).unwrap();
            assert!(store.is_default("mine"));
            store.remove("mine", cx).unwrap();
            assert!(store.get("mine").is_none());
            assert!(!store.is_default("mine"));
        });
    }

    #[gpui_kit::test]
    fn a_change_that_cannot_be_saved_says_why_and_changes_nothing(cx: &mut TestAppContext) {
        let agents = Fixture::new("unsaved", cx);
        agents.break_file();
        agents.store.update(cx, |store, cx| {
            assert!(store.make_default("mine", cx).is_err());
            assert!(!store.is_default("mine"));
            assert!(store.get("mine").is_some(), "as last read");
        });
    }

    #[gpui_kit::test]
    fn an_agent_whose_program_is_not_found_is_not_started(cx: &mut TestAppContext) {
        let agents = Fixture::new("engine", cx);
        agents.store.update(cx, |store, cx| {
            store.check("mine", cx);
            assert_eq!(store.check_of("mine"), None, "its program is not found: not started");
            store.check_once(None, cx);
            assert_eq!(store.check_of("mine"), None);
        });
    }

    #[gpui_kit::test]
    async fn a_secret_is_in_the_keychain_and_only_named_in_the_file(cx: &mut TestAppContext) {
        let agents = Fixture::new("secret", cx);
        assert_eq!(agents.keep("s3cret", cx).await, Ok(()));
        assert_eq!(agents.vault.holds(&account()).as_deref(), Some("s3cret"));
        assert_eq!(agents.variable(cx), Some(EnvValue::Keychain(account())));
        let file = std::fs::read_to_string(agents.folder.join("agents.toml")).unwrap();
        assert!(!file.contains("s3cret"), "{file}");
    }

    #[gpui_kit::test]
    async fn a_secret_the_file_cannot_name_leaves_the_keychain_as_it_was(cx: &mut TestAppContext) {
        let agents = Fixture::new("restored", cx);
        agents.keep("old", cx).await.unwrap();
        agents.break_file();
        assert!(matches!(agents.keep("new", cx).await, Err(Unkept::File(_))));
        assert_eq!(agents.vault.holds(&account()).as_deref(), Some("old"));
    }

    #[gpui_kit::test]
    async fn a_secret_made_plain_leaves_the_keychain_or_says_it_did_not(cx: &mut TestAppContext) {
        let agents = Fixture::new("forgotten", cx);
        for locked in [false, true] {
            agents.keep("s3cret", cx).await.unwrap();
            *agents.vault.locked.lock().unwrap() = locked;
            let forgetting = agents.store.update(cx, |store, cx| {
                store.set_variable("mine", "KEY", Some("plain"), cx).unwrap()
            });
            assert_eq!(forgetting.await.is_err(), locked);
            assert_eq!(agents.vault.holds(&account()).is_some(), locked);
            assert_eq!(agents.variable(cx), Some(EnvValue::Plain("plain".into())));
        }
    }
}
