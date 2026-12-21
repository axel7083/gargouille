//! Gargouille while it runs, with its window or without (background mode, #99): the engine and
//! what follows it, the system notifications, the main window opened and closed, quitting.
//!
//! The window is a view over what runs here. Closing it keeps the engine syncing, the agents
//! working and the notifications coming, as `notifications.toml` says (the first close asks); a
//! click on a notification, the tray, or Gargouille started again opens the window anew. Quitting
//! is explicit, and asks first while agents work.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gargouille_engine::{Engine, Origin};
use gargouille_model::agent::{SessionKey, SessionState, SessionStatus};
use gargouille_model::{Care, ItemKey};
use gargouille_platform::desktop::Asked;
use gargouille_platform::instance::Instance;
use gargouille_platform::login::Grant;
use gargouille_platform::tray::Tray;
use gargouille_ui::tokens::{Space, Typography, TypographyExt as _};
use gargouille_ui::{Checkbox, Dialog, Label, open_dialog};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, Global, SharedString, Subscription, SystemNotification,
    SystemNotificationResponse, Task, WeakEntity, Window, WindowId, div,
};

use crate::notifications::{NotificationSettings, NotificationsFile, OnClose};
use crate::shell::{Place, Shell};
use crate::state::{Ask, Bridge, Interrupt};
use crate::tray::{self, TrayAction};
use crate::{Setup, Workspace, text};

/// How often a running Gargouille looks for another one's request to open its window.
const INSTANCE_POLL: Duration = Duration::from_secs(1);

/// The system notifications whose click is remembered; the oldest go first.
const TOLD_KEPT: usize = 100;

/// The main window opened, or why the platform could not open one.
pub type Opened = Result<(AnyWindowHandle, Entity<Workspace>), SharedString>;

/// What runs while Gargouille does: one per app.
pub struct Background {
    setup: Arc<Setup>,
    /// `notifications.toml`.
    notifications: NotificationsFile,
    /// The engine, or why it could not start.
    engine: Result<Running, SharedString>,
    /// The main window, while it is open.
    window: Option<(AnyWindowHandle, WeakEntity<Workspace>)>,
    /// Opening the main window: shared by everything waiting for it.
    opening: Option<futures::future::Shared<Task<Opened>>>,
    /// What a click on each system notification told opens, oldest first.
    told: Vec<(SharedString, Told)>,
    /// Whether the desktop shows Gargouille's tray icon now.
    tray_shown: bool,
    /// The tray icon, while `notifications.toml` wants one and the platform gave it.
    tray: Option<TrayHost>,
    /// Until when what can wait is not told.
    paused_until: Option<Instant>,
    /// The pause's end, which the menu says.
    pause_over: Option<Task<()>>,
    /// What the desktop allows: running with no window, starting at login. `None` until asked.
    grant: Option<Result<Grant, SharedString>>,
    /// Waiting for the desktop's answer to the last ask.
    asking_desktop: Option<Task<()>>,
    /// Work started for the user: opening what a notification told, asking before quitting.
    work: Vec<Task<()>>,
    /// Looking for another Gargouille's request to open the window.
    instance: Option<Task<()>>,
    /// The last engine started, to tell whether it is gone when the next one starts.
    last_engine: std::sync::Weak<Engine>,
    /// Restarting the engine: the old one let go of, waiting for it to be dropped.
    restarting: Option<Task<()>>,
    /// How many engines started while the one before still ran (on the same database).
    overlaps: usize,
    /// A close or quit prompt was opened, and is open while the window shows a dialog.
    prompting: bool,
    /// Quitting: what runs lets go, nothing opens again.
    quitting: bool,
    _quit: Subscription,
    _window_closed: Subscription,
}

impl std::fmt::Debug for Background {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Background")
            .field("window", &self.window.as_ref().map(|(handle, _)| handle.window_id()))
            .field("running", &self.engine.is_ok())
            .finish_non_exhaustive()
    }
}

/// The engine running, and what follows it.
struct Running {
    engine: Arc<Engine>,
    bridge: Entity<Bridge>,
    _interrupts: Subscription,
    /// The tray's menu follows the inbox, the sessions and the status.
    _tray: Vec<Subscription>,
}

/// How long a restart waits at most for the old engine to be dropped before it starts the next
/// one over it.
const RESTART_GIVES_UP: Duration = Duration::from_secs(5);

/// The tray icon and what its menu's entries do.
struct TrayHost {
    tray: Box<dyn Tray>,
    actions: HashMap<String, TrayAction>,
    /// What the user chooses in it.
    _chosen: Task<()>,
}

/// What a click on a system notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Told {
    /// The item's tab.
    Item(ItemKey),
    /// The session asking, on what it asks.
    Session(SessionKey),
}

/// The app's one [`Background`].
struct Installed(Entity<Background>);

impl Global for Installed {}

impl Background {
    /// What runs for `setup`, started now when nothing runs yet; what runs already otherwise. Given
    /// other files (another `Setup`), it is another run: what runs for them replaces it.
    pub fn install(setup: Arc<Setup>, cx: &mut App) -> Entity<Self> {
        if let Some(running) = Self::global(cx)
            && Arc::ptr_eq(&running.read(cx).setup, &setup)
        {
            return running;
        }
        let background = cx.new(|cx| {
            let notifications = NotificationsFile::load(setup.notifications.clone());
            let window_closed = cx.on_window_closed({
                let this: WeakEntity<Self> = cx.weak_entity();
                move |cx, id| {
                    let _ = this.update(cx, |this, cx| this.window_closed(id, cx));
                }
            });
            let mut background = Self {
                setup,
                notifications,
                engine: Err(SharedString::default()),
                window: None,
                opening: None,
                told: Vec::new(),
                tray_shown: false,
                tray: None,
                paused_until: None,
                pause_over: None,
                grant: None,
                asking_desktop: None,
                work: Vec::new(),
                instance: None,
                last_engine: std::sync::Weak::new(),
                restarting: None,
                overlaps: 0,
                prompting: false,
                quitting: false,
                // However the app quits (the menu, the system, logging out), what runs lets go of
                // the engine, so that it drains what it still has to write.
                _quit: cx.on_app_quit(|this, cx| {
                    this.let_go(cx);
                    async {}
                }),
                _window_closed: window_closed,
            };
            background.start_engine(cx);
            background.update_tray(cx);
            if background.notifications().runs_in_background() {
                background.ask_desktop(cx);
            }
            background
        });
        cx.set_global(Installed(background.clone()));
        background
    }

    /// What runs, once installed.
    #[must_use]
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Installed>().map(|global| global.0.clone())
    }

    /// Lets go of the engine and what follows it (the bridge); it stops once its last holder
    /// (the window's views) lets go too.
    pub fn stop_engine(&mut self, cx: &mut Context<Self>) {
        self.engine = Err(SharedString::default());
        cx.notify();
    }

    /// Starts the engine on the setup's files; call [`Background::stop_engine`] first, and let the
    /// views go, so that two engines do not run on one database ([`Background::restart_engine`]
    /// waits for that, then starts it).
    pub fn start_engine(&mut self, cx: &mut Context<Self>) {
        self.engine = Err(SharedString::default());
        if self.last_engine.upgrade().is_some() {
            tracing::warn!("an engine starts while the one before still runs");
            self.overlaps += 1;
        }
        self.engine = match self.setup.start_engine() {
            Ok(engine) => {
                self.last_engine = Arc::downgrade(&engine);
                let bridge = Bridge::new(Arc::clone(&engine), cx);
                let interrupts = cx.subscribe(&bridge, |this, bridge, interrupt, cx| this.tell(&bridge, interrupt, cx));
                let (inbox, sessions, status) = {
                    let read = bridge.read(cx);
                    (read.inbox().clone(), read.sessions().clone(), read.status().clone())
                };
                let tray = vec![
                    cx.observe(&bridge, |this, _, cx| this.refresh_tray(cx)),
                    cx.observe(&inbox, |this, _, cx| this.refresh_tray(cx)),
                    cx.observe(&sessions, |this, _, cx| this.refresh_tray(cx)),
                    cx.observe(&status, |this, _, cx| this.refresh_tray(cx)),
                ];
                Ok(Running {
                    engine,
                    bridge,
                    _interrupts: interrupts,
                    _tray: tray,
                })
            }
            Err(error) => {
                tracing::error!("cannot start the engine: {error:#}");
                Err(format!("{error:#}").into())
            }
        };
        self.refresh_tray(cx);
        cx.notify();
    }

    /// The engine and its bridge, or why the engine could not start.
    ///
    /// # Errors
    ///
    /// Why the engine could not start.
    pub fn running(&self) -> Result<(Arc<Engine>, Entity<Bridge>), SharedString> {
        match &self.engine {
            Ok(running) => Ok((Arc::clone(&running.engine), running.bridge.clone())),
            Err(error) => Err(error.clone()),
        }
    }

    /// The running engine, if it started and Gargouille is not quitting.
    #[must_use]
    pub fn engine(&self) -> Option<&Arc<Engine>> {
        self.engine.as_ref().ok().map(|running| &running.engine)
    }

    /// Resolves once the last engine started is dropped, every holder having let go of it (at
    /// once when none runs); it holds nothing of the engine.
    fn engine_released(&self) -> impl std::future::Future<Output = ()> + use<> {
        let released = self.last_engine.upgrade().map(|engine| engine.released());
        async move {
            if let Some(released) = released {
                released.await;
            }
        }
    }

    /// Starts the engine again on what the files say now: the running one let go of, the next
    /// starts once it is dropped (whatever held it: the window's views, the bridge, a call in
    /// flight), so that two never run on one database. Waiting is the app's, not a window's:
    /// it goes on with no window. After 5 s the next starts anyway, over the old
    /// one ([`Background::started_over_a_running_engine`] counts it, the window says so).
    pub fn restart_engine(&mut self, cx: &mut Context<Self>) {
        self.stop_engine(cx);
        let released = self.engine_released();
        self.restarting = Some(cx.spawn(async move |this, cx| {
            let given_up = cx.background_executor().timer(RESTART_GIVES_UP);
            futures::future::select(std::pin::pin!(released), given_up).await;
            let _ = this.update(cx, |this, cx| {
                this.restarting = None;
                if !this.quitting {
                    this.start_engine(cx);
                }
            });
        }));
        cx.notify();
    }

    /// Whether the engine is restarting: the old one let go of, the next not started yet.
    #[must_use]
    pub fn restarting(&self) -> bool {
        self.restarting.is_some()
    }

    /// How many engines started while the one before still ran: none, when restarts let go of
    /// the old one first.
    #[must_use]
    pub fn started_over_a_running_engine(&self) -> usize {
        self.overlaps
    }

    /// The main window, while it is open.
    #[must_use]
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window.as_ref().map(|(handle, _)| *handle)
    }

    /// What `notifications.toml` says.
    #[must_use]
    pub fn notifications(&self) -> NotificationSettings {
        *self.notifications.settings()
    }

    /// `notifications.toml` as read: where it is, and why its changes are not written, when they
    /// are not (they hold until Gargouille quits).
    #[must_use]
    pub fn notifications_file(&self) -> &crate::notifications::NotificationsFile {
        &self.notifications
    }

    /// Changes what `notifications.toml` says; they hold for this run even when the file cannot
    /// be written, which is logged.
    pub fn set_notifications(&mut self, settings: NotificationSettings, cx: &mut Context<Self>) {
        let before = self.notifications();
        if let Err(error) = self.notifications.save(settings) {
            tracing::warn!("cannot write {}: {error}", self.notifications.path().display());
        }
        self.update_tray(cx);
        // Asked when starting at login changes (on or off: the login item goes too), or when it
        // starts running in the background; not when it stops: nothing is left to allow.
        if before.open_at_login != settings.open_at_login
            || (!before.runs_in_background() && settings.runs_in_background())
        {
            self.ask_desktop(cx);
        }
        if !settings.runs_in_background() {
            self.grant = None;
        }
        cx.notify();
    }

    /// What the desktop allows: running with no window, starting at login; `None` until it
    /// answered, an error when it could not be asked.
    #[must_use]
    pub fn grant(&self) -> Option<&Result<Grant, SharedString>> {
        self.grant.as_ref()
    }

    /// Asks the desktop to let Gargouille run with no window, and to start it at login as
    /// `notifications.toml` says (the Background portal on Linux).
    fn ask_desktop(&mut self, cx: &mut Context<Self>) {
        let at_login = self.notifications().open_at_login;
        let asked = off_the_ui(
            self.setup
                .desktop
                .run_in_background(at_login, text("background.reason").to_string()),
        );
        let answered = cx.spawn(async move |this, cx| {
            let grant = match asked.await {
                Some(Ok(grant)) => Ok(grant),
                Some(Err(error)) => Err(SharedString::from(error)),
                None => Err(text("background.unasked")),
            };
            match &grant {
                Ok(grant) if !grant.background => {
                    tracing::warn!("the desktop does not let Gargouille run with no window");
                }
                Ok(grant) if grant.at_login != at_login => {
                    tracing::warn!("the desktop did not change starting at login");
                }
                Ok(_) => {}
                Err(error) => tracing::warn!("cannot ask the desktop to run in the background: {error}"),
            }
            let _ = this.update(cx, |this, cx| {
                // Kept to show while Gargouille runs in the background; an error always (removing
                // the login item failed).
                let shown = grant.is_err() || this.notifications().runs_in_background();
                this.grant = shown.then_some(grant);
                this.asking_desktop = None;
                cx.notify();
            });
        });
        // One ask at a time: the one before is dropped, so its answer, older, never lands.
        self.asking_desktop = Some(answered);
    }

    /// Shows the tray icon when `notifications.toml` wants one, or takes it away; then what the
    /// desktop shows of it.
    fn update_tray(&mut self, cx: &mut Context<Self>) {
        if !self.notifications().tray {
            self.tray = None;
            self.tray_shown = false;
            return;
        }
        if self.tray.is_none() {
            let (sender, mut chosen) = futures::channel::mpsc::unbounded();
            let desktop = Arc::clone(&self.setup.desktop);
            let tray = desktop.tray(
                &text("app.name"),
                Box::new(move |id| {
                    let _ = sender.unbounded_send(id);
                }),
            );
            match tray {
                Ok(tray) => {
                    let follow = cx.spawn(async move |this, cx| {
                        while let Some(id) = futures::StreamExt::next(&mut chosen).await {
                            if this.update(cx, |this, cx| this.chosen(id.as_deref(), cx)).is_err() {
                                return;
                            }
                        }
                    });
                    self.tray = Some(TrayHost {
                        tray,
                        actions: HashMap::new(),
                        _chosen: follow,
                    });
                    // Whether the desktop shows it: asked off this thread (a bus call on Linux).
                    let shown = off_the_ui(desktop.tray_shown());
                    let asked = cx.spawn(async move |this, cx| {
                        let shown = shown.await.unwrap_or(false);
                        let _ = this.update(cx, |this, cx| {
                            this.tray_shown = shown && this.tray.is_some();
                            cx.notify();
                        });
                    });
                    self.keep(asked);
                }
                Err(error) => {
                    tracing::warn!("no tray icon: {error}");
                    return;
                }
            }
        }
        self.refresh_tray(cx);
    }

    /// The tray's menu says what runs now.
    fn refresh_tray(&mut self, cx: &mut Context<Self>) {
        let paused = self.paused(Instant::now());
        let Some(host) = &mut self.tray else { return };
        let (menu, actions) = match &self.engine {
            Ok(running) => tray::menu(running.bridge.read(cx), &running.engine, paused, cx),
            // No engine: what happened, Open and Quit; nothing of the last one's.
            Err(_) => tray::fallback(&text("engine.failed")),
        };
        host.actions = actions;
        if let Err(error) = host.tray.show(&menu) {
            tracing::warn!("the tray icon: {error}");
        }
    }

    /// Tells nothing that can wait for `how_long` (what the agents ask still shows); `None`
    /// tells again. A pause replaces the one before, its end with it.
    pub fn pause(&mut self, how_long: Option<Duration>, cx: &mut Context<Self>) {
        self.paused_until = how_long.map(|how_long| Instant::now() + how_long);
        self.pause_over = how_long.map(|how_long| {
            // The menu says when it is over.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(how_long).await;
                let _ = this.update(cx, |this, cx| {
                    this.paused_until = None;
                    this.pause_over = None;
                    this.refresh_tray(cx);
                    cx.notify();
                });
            })
        });
        self.refresh_tray(cx);
        cx.notify();
    }

    /// Whether what can wait is not told now.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused(Instant::now())
    }

    /// Whether what can wait is not told at `now`.
    fn paused(&self, now: Instant) -> bool {
        self.paused_until.is_some_and(|until| now < until)
    }

    /// The user chose `id` in the tray's menu, or clicked the icon (`None`).
    fn chosen(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let action = match id {
            None => Some(TrayAction::Open),
            Some(id) => self.tray.as_ref().and_then(|host| host.actions.get(id).cloned()),
        };
        let Some(action) = action else { return };
        let engine = self.engine().cloned();
        match action {
            TrayAction::Open => cx.defer(Self::open_window),
            TrayAction::Inbox => {
                let this = cx.entity();
                cx.defer(move |cx| {
                    Self::open_on(&this, cx, |shell, _, cx| shell.show(Place::Inbox, cx));
                });
            }
            TrayAction::Sync => {
                if let Some(engine) = engine {
                    engine.sync_now();
                }
            }
            TrayAction::Quit => Self::quit(cx),
            TrayAction::Pause(minutes) => self.pause(Some(Duration::from_secs(minutes * 60)), cx),
            TrayAction::Resume => self.pause(None, cx),
            TrayAction::OpenItem(key) => {
                let this = cx.entity();
                cx.defer(move |cx| {
                    Self::open_on(&this, cx, move |shell, window, cx| shell.open_item(key, window, cx));
                });
            }
            TrayAction::Session(session, asking) => {
                let this = cx.entity();
                cx.defer(move |cx| {
                    Self::open_on(&this, cx, move |shell, window, cx| {
                        if asking {
                            shell.open_asking(session, window, cx);
                        } else {
                            shell.open_session(session, window, cx);
                        }
                    });
                });
            }
            TrayAction::Done(key) => {
                if let Some(engine) = engine {
                    self.keep_call(engine.mark_done(key, Origin::Click), cx);
                }
            }
            TrayAction::Later(key) => {
                if let Some(engine) = engine {
                    self.keep_call(engine.move_to(key, Care::Later), cx);
                }
            }
            TrayAction::Browser(url) => cx.open_url(&url),
        }
    }

    /// Waits for an engine call made from the tray; a failure is logged, there may be no window
    /// to show it in. What it changes shows through the bridge.
    fn keep_call(&mut self, call: gargouille_engine::Handle<()>, cx: &mut Context<Self>) {
        let waiting = cx.spawn(async move |_, _| {
            if let Err(error) = call.await {
                tracing::warn!("from the tray: {error}");
            }
        });
        self.keep(waiting);
    }

    /// Opens the window (or brings it forward), then does `act` on its frame.
    fn open_on(
        this: &Entity<Self>,
        cx: &mut App,
        act: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        let opening = Self::show_window(this, cx);
        let opened = cx.spawn(async move |cx| {
            let (handle, workspace) = match opening.await {
                Ok(opened) => opened,
                Err(error) => {
                    tracing::error!("cannot open the window: {error}");
                    return;
                }
            };
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                workspace.update(cx, |workspace, cx| {
                    let Some(shell) = workspace.shell().cloned() else {
                        return;
                    };
                    shell.update(cx, |shell, cx| act(shell, window, cx));
                });
            });
        });
        this.update(cx, |this, _| this.keep(opened));
    }

    /// Whether the desktop shows Gargouille's tray icon now.
    #[must_use]
    pub fn tray_shown(&self) -> bool {
        self.tray_shown
    }

    /// Follows another Gargouille's requests to open the window, while `instance` is held.
    pub fn listen(&mut self, instance: Instance, cx: &mut Context<Self>) {
        let instance = Arc::new(instance);
        self.instance = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(INSTANCE_POLL).await;
                // Off this thread: a slow file system never stalls the window.
                let asked = Arc::clone(&instance);
                let asked = cx
                    .background_executor()
                    .spawn(async move { asked.take_request() })
                    .await;
                // Deferred, as the tray's Open: opening reads this entity, which cannot be read
                // while it is being updated.
                if asked && this.update(cx, |_, cx| cx.defer(Self::open_window)).is_err() {
                    return;
                }
            }
        }));
    }

    /// Opens the main window, or brings it forward: what Gargouille opened again, or the tray,
    /// asks for. A failure is logged: there is no window to show it in.
    pub fn open_window(cx: &mut App) {
        let Some(this) = Self::global(cx) else { return };
        let opening = Self::show_window(&this, cx);
        let opened = cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                tracing::error!("cannot open the window: {error}");
            }
        });
        this.update(cx, |this, _| this.keep(opened));
    }

    /// Keeps `task` running for the user, with the work still going.
    fn keep(&mut self, task: Task<()>) {
        self.work.retain(|task| !task.is_ready());
        self.work.push(task);
    }

    /// Opens the main window, or brings it forward when it is open. Resolves to it, or to why the
    /// platform could not open one.
    pub fn show_window(this: &Entity<Self>, cx: &mut App) -> Task<Opened> {
        if this.read(cx).quitting {
            return Task::ready(Err(text("background.quitting")));
        }
        let open = this.read(cx).window.clone();
        if let Some((handle, workspace)) = open
            && let Some(workspace) = workspace.upgrade()
            && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            // The app too, when it is not in front.
            cx.activate(true);
            return Task::ready(Ok((handle, workspace)));
        }
        if let Some(opening) = this.read(cx).opening.clone() {
            return cx.spawn(async move |_| opening.await);
        }
        #[cfg(target_os = "macos")]
        {
            cx.set_activation_policy(gpui_kit::ActivationPolicy::Regular);
            cx.activate(true);
        }
        let setup = Arc::clone(&this.read(cx).setup);
        let window = crate::open_workspace_window(setup, cx);
        let weak = this.downgrade();
        let opened = cx.spawn(async move |cx| {
            let opened = window.await.map_err(|error| SharedString::from(format!("{error:#}")));
            let _ = weak.update(cx, |this, cx| {
                this.opening = None;
                match &opened {
                    Ok((handle, workspace)) => this.window = Some((*handle, workspace.downgrade())),
                    // Still no window: still no Dock icon.
                    #[cfg(target_os = "macos")]
                    Err(_) if this.window.is_none() => {
                        cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
                    }
                    Err(_) => {}
                }
                let _ = cx;
            });
            opened
        });
        let shared = futures::FutureExt::shared(opened);
        this.update(cx, |this, _| this.opening = Some(shared.clone()));
        cx.spawn(async move |_| shared.await)
    }

    /// The main window closed: Gargouille goes on in the background, or is quitting.
    fn window_closed(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self.window.as_ref().is_some_and(|(handle, _)| handle.window_id() == id) {
            self.window = None;
            // The live items and images open in the window's frame, gone with it.
            crate::live::install(None, cx);
            crate::images::install(None, cx);
            // No Dock icon while no window is open.
            #[cfg(target_os = "macos")]
            cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
            cx.notify();
        }
    }

    /// Whether the main window may close now, as the user closes it: closing keeps Gargouille
    /// running, quits it, or asks which, as `notifications.toml` says.
    pub fn should_close(window: &mut Window, cx: &mut App) -> bool {
        let Some(this) = Self::global(cx) else { return true };
        match this.read(cx).notifications().on_close {
            OnClose::KeepRunning => true,
            OnClose::Ask => {
                ask_on_close(this, window, cx);
                false
            }
            OnClose::Quit => {
                Self::quit(cx);
                false
            }
        }
    }

    /// The sessions whose agent works now: their titles.
    #[must_use]
    pub fn working(&self, cx: &App) -> Vec<SharedString> {
        let Ok(running) = &self.engine else { return Vec::new() };
        running
            .bridge
            .read(cx)
            .sessions()
            .read(cx)
            .rows()
            .iter()
            .filter(|row| {
                row.status == SessionStatus::Open
                    && matches!(row.state, Some(SessionState::Running | SessionState::RequiresAction))
            })
            .map(|row| row.title.clone())
            .collect()
    }

    /// Quits, from the menu, the shortcut or the tray: at once, or once the user says so while
    /// agents work (in the window, opened for it).
    pub fn quit(cx: &mut App) {
        // Out of the window's update, where the action or the close comes from: the window is
        // brought forward to ask.
        cx.defer(Self::quit_or_ask);
    }

    fn quit_or_ask(cx: &mut App) {
        let Some(this) = Self::global(cx) else {
            cx.quit();
            return;
        };
        let working = this.read(cx).working(cx);
        if working.is_empty() {
            this.update(cx, |this, cx| this.quit_now(cx));
            return;
        }
        let opening = Self::show_window(&this, cx);
        let asking = cx.spawn({
            let this = this.downgrade();
            async move |cx| {
                let handle = match opening.await {
                    Ok((handle, _)) => handle,
                    Err(error) => {
                        tracing::error!("cannot open the window to ask before quitting: {error}");
                        return;
                    }
                };
                let _ = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    ask_before_quitting(this, &working, window, cx);
                });
            }
        });
        this.update(cx, |this, _| this.keep(asking));
    }

    /// Stops the engine and quits.
    pub fn quit_now(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        cx.quit();
    }

    /// Quitting: lets go of the engine (in the globals too) so it drains, of the lock another
    /// Gargouille started would find, and of the work in flight; nothing opens again.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.quitting = true;
        self.engine = Err(text("background.quitting"));
        crate::live::install(None, cx);
        crate::images::install(None, cx);
        self.instance = None;
        self.opening = None;
        self.tray = None;
        self.asking_desktop = None;
        self.work.clear();
        cx.notify();
    }

    /// Whether a close or quit prompt shows in `window` now: a second one is not stacked on it.
    fn prompting(this: &Entity<Self>, window: &mut Window, cx: &mut App) -> bool {
        this.read(cx).prompting && crate::dialog_open(window, cx)
    }

    /// Tells the user about something that needs them, in the system's notification center,
    /// unless they are in the window, where the inbox, the sessions and the title show it already.
    /// A click opens the window on it.
    fn tell(&mut self, bridge: &Entity<Bridge>, interrupt: &Interrupt, cx: &mut Context<Self>) {
        if self.in_the_window(cx) {
            return;
        }
        // Paused, what can wait does; what an agent asks does not.
        if matches!(interrupt, Interrupt::Item { .. }) && self.paused(Instant::now()) {
            return;
        }
        let (tag, title, body, told): (SharedString, SharedString, String, Told) = match interrupt {
            Interrupt::Item { key, title } => (
                format!("gargouille-item-{key}").into(),
                text("notification.needs_you"),
                title.to_string(),
                Told::Item(key.clone()),
            ),
            Interrupt::Asks {
                session,
                request,
                ask,
                what,
            } => {
                let name = bridge
                    .read(cx)
                    .sessions()
                    .read(cx)
                    .rows()
                    .iter()
                    .find(|row| row.key == *session)
                    .map_or_else(
                        || rust_i18n::t!("session.title.untitled", number = session.0).into_owned(),
                        |row| row.title.to_string(),
                    );
                let title = match ask {
                    Ask::Permission => text("notification.permission"),
                    Ask::Question => text("notification.question"),
                };
                let body = if what.is_empty() {
                    name
                } else {
                    rust_i18n::t!("notification.asks", session = name, what = what).into_owned()
                };
                (
                    format!("gargouille-request-{}", request.0).into(),
                    title,
                    body,
                    Told::Session(*session),
                )
            }
        };
        self.told.retain(|(kept, _)| *kept != tag);
        self.told.push((tag.clone(), told));
        if self.told.len() > TOLD_KEPT {
            let overflow = self.told.len() - TOLD_KEPT;
            self.told.drain(..overflow);
        }
        cx.show_system_notification(SystemNotification {
            tag,
            title,
            // Plain text: some notification daemons read markup in the body.
            body: escape_markup(&body).into(),
            actions: Vec::new(),
        });
    }

    /// Whether the user is in the main window now.
    fn in_the_window(&self, cx: &mut App) -> bool {
        self.window
            .as_ref()
            .and_then(|(handle, _)| handle.update(cx, |_, window, _| window.is_window_active()).ok())
            .unwrap_or(false)
    }

    /// The user clicked a system notification: the window comes forward (opened if it was
    /// closed), on what it told.
    pub fn respond(response: &SystemNotificationResponse, cx: &mut App) {
        // Platforms usually remove a clicked notification themselves; some keep it.
        drop(cx.dismiss_system_notification(&response.tag));
        let Some(this) = Self::global(cx) else { return };
        let told = this
            .read(cx)
            .told
            .iter()
            .find(|(tag, _)| *tag == response.tag)
            .map(|(_, told)| told.clone());
        cx.activate(true);
        Self::open_on(&this, cx, move |shell, window, cx| match told {
            Some(Told::Item(key)) => shell.open_item(key, window, cx),
            Some(Told::Session(session)) => shell.open_asking(session, window, cx),
            None => {}
        });
    }
}

/// Resolves with what `asked` answers, awaited on a thread of its own (a bus call may block a
/// while); `None` when that thread could not start.
async fn off_the_ui<T: Send + 'static>(asked: Asked<T>) -> Option<T> {
    let (answer, answered) = futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("desktop".to_owned())
        .spawn(move || {
            let _ = answer.send(futures::executor::block_on(asked));
        })
        .ok()?;
    answered.await.ok()
}

/// `text` safe in a notification body, which some daemons read as markup.
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The first close: keep running, or quit? Remembered unless the user unticks it.
fn ask_on_close(this: Entity<Background>, window: &mut Window, cx: &mut App) {
    if Background::prompting(&this, window, cx) {
        return;
    }
    this.update(cx, |this, _| this.prompting = true);
    let remember = Rc::new(std::cell::Cell::new(true));
    let description = if this.read(cx).tray_shown() {
        text("background.close.tray")
    } else {
        text("background.close.no_tray")
    };
    open_dialog(window, cx, move |_, _| {
        let (body, quit, keep) = (Rc::clone(&remember), Rc::clone(&remember), Rc::clone(&remember));
        let (quitting, keeping) = (this.downgrade(), this.downgrade());
        Dialog::new(text("background.close.title"))
            .description(description.clone())
            .body(move |_, _| {
                let checked = body.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Xs)
                    .child(
                        Checkbox::new("close-remember", text("background.close.remember"))
                            .checked(body.get())
                            .on_change(move |checked_now, window, _| {
                                checked.set(*checked_now);
                                window.refresh();
                            }),
                    )
                    .child(
                        Label::secondary(text("background.close.where"))
                            .id("close-where")
                            .typography(Typography::Sm),
                    )
                    .into_any_element()
            })
            .action(text("background.close.quit"), false, move |_, _, cx| {
                if quit.get() {
                    remember_on_close(&quitting, OnClose::Quit, cx);
                }
                Background::quit(cx);
            })
            .action(text("background.close.keep"), true, move |_, window, cx| {
                if keep.get() {
                    remember_on_close(&keeping, OnClose::KeepRunning, cx);
                }
                window.remove_window();
            })
    });
}

/// Writes what closing does from now on.
fn remember_on_close(this: &WeakEntity<Background>, on_close: OnClose, cx: &mut App) {
    let _ = this.update(cx, |this, cx| {
        let settings = NotificationSettings {
            on_close,
            ..this.notifications()
        };
        this.set_notifications(settings, cx);
    });
}

/// Quitting stops the agents working: quit anyway, or keep running in the background?
fn ask_before_quitting(this: WeakEntity<Background>, working: &[SharedString], window: &mut Window, cx: &mut App) {
    let Some(background) = this.upgrade() else { return };
    if Background::prompting(&background, window, cx) {
        return;
    }
    background.update(cx, |background, _| background.prompting = true);
    let count = working.len();
    let names = quoted_list(working);
    let (title, description) = if count == 1 {
        (
            text("background.quit.title.one"),
            rust_i18n::t!("background.quit.description.one", names = names).into_owned(),
        )
    } else {
        (
            rust_i18n::t!("background.quit.title.other", count = count)
                .into_owned()
                .into(),
            rust_i18n::t!("background.quit.description.other", names = names).into_owned(),
        )
    };
    let description: SharedString = description.into();
    open_dialog(window, cx, move |_, _| {
        let this = this.clone();
        Dialog::new(title.clone())
            .description(description.clone())
            .action(text("background.quit.anyway"), false, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| this.quit_now(cx));
            })
            .action(text("background.quit.keep"), true, |_, window, _| {
                window.remove_window();
            })
    });
}

/// `“A”`, `“A” and “B”`, `“A”, “B” and “C”`.
fn quoted_list(titles: &[SharedString]) -> String {
    let quoted: Vec<String> = titles
        .iter()
        .map(|title| rust_i18n::t!("background.quoted", title = title).into_owned())
        .collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => rust_i18n::t!("background.and", rest = rest.join(", "), last = last).into_owned(),
    }
}
