//! Where a new session works, chosen under its draft's composer (#693), before anything exists:
//! a scratch folder (the default), one of the clones on this machine, or a repository a
//! connection lists that is not cloned yet; and, in a repository, a new worktree of the clone
//! (the default) or the clone itself ("Local"). The places come from the bridge
//! ([`RepositoryChoices`]); they are found by name ([`found`]): the scratch folder and the clones
//! with nothing typed, the clones then the repositories to clone once something is.
//!
//! Nothing is made while the user chooses: the first message starts the session where they chose
//! ([`work_in`]). A repository not cloned yet is cloned then, where the user keeps their clones
//! ([`Engine::clone_for_session`]), its new worktree from its default branch.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::SourceIdentity;
use gargouille_model::agent::{LocalClone, RepositoryChoice, Workplace, WorktreeAt, WorktreeRequest};
use gargouille_ui::{
    ConversationStart, Cut, DocumentHead, Empty, IconName, Menu, MenuItem, SearchList, SearchListEvent,
    SearchListLabels, SearchListRow, SearchListSection, SearchListState, SessionSetting, SourceMark,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window};

use crate::settings::Settings;
use crate::state::{Bridge, ChoicesRead, RepositoryChoices};
use crate::text;

/// Where a new session works.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Place {
    /// A new empty folder of its own, under the sessions' root.
    #[default]
    Scratch,
    /// A clone on this machine, as the repository its remote `at` is (a fork's `upstream`, when
    /// that is the one found).
    Cloned {
        /// The clone.
        clone: LocalClone,
        /// Which of its repositories it is taken as.
        at: usize,
    },
    /// A repository a connection lists, cloned when the session starts.
    NotCloned {
        /// The connection.
        connection: String,
        /// The repository: `acme/widget`.
        repository: String,
        /// Where it would be cloned.
        destination: PathBuf,
    },
}

impl Place {
    /// Its name, as the picker and its button say it: the repository (`acme/widget`) a clone
    /// is of, else its folder's name.
    pub(crate) fn name(&self) -> SharedString {
        match self {
            Self::Scratch => text("workplace.scratch"),
            Self::Cloned { clone, at } => clone.repositories.get(*at).map_or_else(
                || folder_name(&clone.path).into(),
                |found| found.repository.clone().into(),
            ),
            Self::NotCloned { repository, .. } => repository.clone().into(),
        }
    }

    /// The connection and the repository Gargouille's git reaches it as: a new worktree can be
    /// made of it. None for a scratch folder, or a clone of no connection's repository.
    fn in_git(&self) -> Option<(&str, &str)> {
        match self {
            Self::Scratch => None,
            Self::Cloned { clone, at } => clone
                .repositories
                .get(*at)
                .map(|found| (found.connection.as_str(), found.repository.as_str())),
            Self::NotCloned {
                connection, repository, ..
            } => Some((connection, repository)),
        }
    }
}

/// The name of the folder at `path`: a clone's, when none of its remotes is a connection's.
fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// How a session works in a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Checkout {
    /// A worktree of its own, from the repository's default branch, on a new branch: the clone
    /// untouched.
    #[default]
    NewWorktree,
    /// The clone itself, its branch and files as they are.
    Local,
    /// A worktree of its own at the head of the item's pull or merge request, on a new branch:
    /// offered in the item's own repository.
    ChangeHead,
}

/// What a session about an item starts with, of its repository: the connection, the repository,
/// and the item's pull or merge request when it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ItemRepository {
    /// The connection Gargouille's git reaches it through.
    pub(crate) connection: String,
    /// The repository: `acme/widget`.
    pub(crate) repository: String,
    /// The pull or merge request's number, when the item is one.
    pub(crate) change: Option<u64>,
}

impl ItemRepository {
    /// The item's change, when `place` is its repository: a worktree at its head is offered.
    pub(crate) fn change_in(&self, place: &Place) -> Option<u64> {
        let (connection, repository) = place.in_git()?;
        (connection == self.connection && repository.eq_ignore_ascii_case(&self.repository))
            .then_some(self.change)
            .flatten()
    }
}

/// Where a session about `item` starts until the user says, among `choices`: its clone on this
/// machine (the user's first, as listed), else its repository to clone; none when not listed
/// (its destination is then asked of the engine).
pub(crate) fn preselected(choices: &[RepositoryChoice], item: &ItemRepository) -> Option<Place> {
    let same = |connection: &str, repository: &str| {
        connection == item.connection && repository.eq_ignore_ascii_case(&item.repository)
    };
    choices.iter().find_map(|choice| match choice {
        RepositoryChoice::Cloned(clone) => clone
            .repositories
            .iter()
            .position(|found| same(&found.connection, &found.repository))
            .map(|at| Place::Cloned {
                clone: clone.clone(),
                at,
            }),
        RepositoryChoice::NotCloned {
            connection,
            repository,
            destination,
        } if same(connection, &repository.path) => Some(Place::NotCloned {
            connection: connection.clone(),
            repository: repository.path.clone(),
            destination: destination.clone(),
        }),
        RepositoryChoice::NotCloned { .. } => None,
    })
}

/// How a session in `place` works, the user having chosen `checkout`: none for a scratch folder,
/// always the clone itself for a clone of no connection's repository (no worktree can be made
/// of it); at a pull or merge request's head only in its own repository (`change`), a new
/// worktree elsewhere.
pub(crate) fn checkout_in(place: &Place, checkout: Checkout, change: Option<u64>) -> Option<Checkout> {
    match place {
        Place::Scratch => None,
        place if place.in_git().is_none() => Some(Checkout::Local),
        _ if checkout == Checkout::ChangeHead && change.is_none() => Some(Checkout::NewWorktree),
        _ => Some(checkout),
    }
}

/// Whether a new worktree can be made of `place`: a clone or a repository Gargouille's git
/// reaches through a connection.
pub(crate) fn worktree_possible(place: &Place) -> bool {
    place.in_git().is_some()
}

/// The places found for `query` among `choices`, by name only, whatever its case: with nothing
/// typed, the scratch folder then every clone; once something is, the clones then the
/// repositories to clone that match. A clone is found by any of its repositories (a fork by its
/// `upstream` too), and taken as the one found; else by its folder's name.
pub(crate) fn found(choices: &[RepositoryChoice], query: &str) -> Vec<Place> {
    let query = query.trim().to_lowercase();
    let matches = |name: &str| name.to_lowercase().contains(&query);
    let matching: Vec<Place> = choices
        .iter()
        .filter_map(|choice| match choice {
            RepositoryChoice::Cloned(clone) if query.is_empty() => Some(Place::Cloned {
                clone: clone.clone(),
                at: 0,
            }),
            RepositoryChoice::Cloned(clone) => {
                let at = clone
                    .repositories
                    .iter()
                    .position(|found| matches(&found.repository))
                    .or_else(|| matches(&folder_name(&clone.path)).then_some(0))?;
                Some(Place::Cloned {
                    clone: clone.clone(),
                    at,
                })
            }
            RepositoryChoice::NotCloned {
                connection,
                repository,
                destination,
            } if !query.is_empty() && matches(&repository.path) => Some(Place::NotCloned {
                connection: connection.clone(),
                repository: repository.path.clone(),
                destination: destination.clone(),
            }),
            RepositoryChoice::NotCloned { .. } => None,
        })
        .collect();
    let scratch = query.is_empty().then_some(Place::Scratch);
    scratch.into_iter().chain(matching).collect()
}

/// Where a session starts, as its first message is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkIn {
    /// There, at once.
    Now(Workplace),
    /// In `repository` of `connection` (as `at` says), once cloned
    /// ([`Engine::clone_for_session`]).
    AfterCloning {
        /// The connection.
        connection: String,
        /// The repository.
        repository: String,
        /// Where in it.
        at: WorktreeAt,
    },
}

/// Where a session in `place` worked as `checkout` says starts: a new folder under `root` for a
/// scratch folder; in a clone of a connection's repository, a new worktree from its default
/// branch, or the clone itself (in git all the same: its changes are followed and pushed); in a
/// clone of no connection's repository, its folder; a repository not cloned, once cloned.
pub(crate) fn work_in(place: &Place, checkout: Checkout, change: Option<u64>, root: PathBuf) -> WorkIn {
    let at = match (checkout_in(place, checkout, change), change) {
        (Some(Checkout::Local), _) => WorktreeAt::Clone,
        (Some(Checkout::ChangeHead), Some(number)) => WorktreeAt::Change(number),
        _ => WorktreeAt::DefaultBranch,
    };
    match place {
        Place::Scratch => WorkIn::Now(Workplace::NewFolderIn(root)),
        Place::Cloned { clone, .. } => match place.in_git() {
            Some((connection, repository)) => WorkIn::Now(Workplace::Worktree {
                clone: clone.path.clone(),
                request: WorktreeRequest {
                    connection: connection.to_owned(),
                    repository: repository.to_owned(),
                    at,
                },
            }),
            None => WorkIn::Now(Workplace::Folder(clone.path.clone())),
        },
        Place::NotCloned {
            connection, repository, ..
        } => WorkIn::AfterCloning {
            connection: connection.clone(),
            repository: repository.clone(),
            at,
        },
    }
}

/// The workplace `work` is in: at once, or once its repository is cloned (`engine` cloning it
/// where the user keeps their clones); why not, when it cannot be cloned.
pub(crate) async fn workplace_of(engine: &Engine, work: WorkIn) -> Result<Workplace, SharedString> {
    match work {
        WorkIn::Now(workplace) => Ok(workplace),
        WorkIn::AfterCloning {
            connection,
            repository,
            at,
        } => engine
            .clone_for_session(connection.clone(), repository.clone())
            .await
            .map(|clone| Workplace::Worktree {
                clone,
                request: WorktreeRequest {
                    connection,
                    repository,
                    at,
                },
            })
            .map_err(|error| crate::state::explain_git(&error)),
    }
}

/// `path` as the picker shows it: from `~` when in the user's `home`.
pub(crate) fn shown_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

/// Where `query` is in `name`, whatever its case.
fn matches(name: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || name.to_lowercase().len() != name.len() {
        return Vec::new();
    }
    name.to_lowercase()
        .match_indices(&query)
        .map(|(at, found)| at..at + found.len())
        .collect()
}

/// What the picker needs to show its places: where the user's home is, each connection's
/// source.
pub(crate) struct Shown<'a> {
    /// The user's home, for `~`.
    pub(crate) home: Option<&'a Path>,
    /// The source of a connection, for its mark.
    pub(crate) source: &'a dyn Fn(&str) -> Option<SourceIdentity>,
}

/// One place, as its row shows it: owned, drawn each time the list is.
#[derive(Debug, Clone)]
struct PlaceRow {
    title: SharedString,
    matches: Vec<Range<usize>>,
    prefix: Option<SharedString>,
    detail: SharedString,
    icon: Option<IconName>,
    source: Option<SourceIdentity>,
    label: SharedString,
    checked: bool,
}

impl PlaceRow {
    fn row(&self, at: usize) -> SearchListRow {
        let mut row = SearchListRow::new(self.title.clone())
            .title_matches(self.matches.clone())
            .detail(self.detail.clone())
            .detail_cut(Cut::Middle)
            .inline()
            .checked(self.checked)
            .label(self.label.clone());
        if let Some(prefix) = &self.prefix {
            row = row.prefix(prefix.clone());
        }
        if let Some(icon) = self.icon {
            row = row.icon(icon);
        }
        if let Some(source) = self.source {
            let id = SharedString::from(format!("workplace-mark-{at}"));
            row = row.media(move |_, _| SourceMark::new(id.clone(), source));
        }
        row
    }
}

/// The row of `place`, `current` the one chosen, `query` what is typed.
fn place_row(place: &Place, current: bool, query: &str, shown: &Shown<'_>) -> PlaceRow {
    let name = place.name();
    let (detail, icon, source, prefix, label) = match place {
        Place::Scratch => (
            text("workplace.scratch.detail"),
            Some(IconName::Folder),
            None,
            None,
            text("workplace.scratch.label"),
        ),
        Place::Cloned { clone, .. } => {
            let path: SharedString = shown_path(&clone.path, shown.home).into();
            let source = place.in_git().and_then(|(connection, _)| (shown.source)(connection));
            let icon = source.is_none().then_some(IconName::FolderGit2);
            let label = rust_i18n::t!("workplace.row.in", name = name, path = path)
                .into_owned()
                .into();
            (path, icon, source, None, label)
        }
        Place::NotCloned {
            connection,
            destination,
            ..
        } => {
            let path: SharedString = shown_path(destination, shown.home).into();
            let source = (shown.source)(connection);
            let icon = source.is_none().then_some(IconName::Download);
            let label = rust_i18n::t!("workplace.row.clone", name = name, path = path)
                .into_owned()
                .into();
            (path, icon, source, Some(text("workplace.clone")), label)
        }
    };
    let label = if current {
        rust_i18n::t!("workplace.current", place = label).into_owned().into()
    } else {
        label
    };
    PlaceRow {
        matches: matches(&name, query),
        title: name,
        prefix,
        detail,
        icon,
        source,
        label,
        checked: current,
    }
}

/// The setting `id` of where the session works, `current` shown, its places found by typing in
/// `list`: `places` (as [`found`] for `query`), or what the choices' read says.
pub(crate) fn place_setting(
    id: &'static str,
    current: &Place,
    list: &gpui_kit::Entity<SearchListState>,
    (places, query): (&[Place], &str),
    read: &ChoicesRead,
    retry: impl Fn(&mut Window, &mut App) + 'static,
    shown: &Shown<'_>,
) -> SessionSetting {
    let rows: Vec<PlaceRow> = places
        .iter()
        .map(|place| place_row(place, place == current, query, shown))
        .collect();
    let icon = match current {
        Place::Scratch => IconName::Folder,
        Place::Cloned { .. } => IconName::FolderGit2,
        Place::NotCloned { .. } => IconName::Download,
    };
    let any_clone = places.iter().any(|place| matches!(place, Place::Cloned { .. }));
    let query: SharedString = query.trim().to_owned().into();
    // What is not cloned shows once something is typed: the hint says so.
    let hint = text(if query.is_empty() {
        "workplace.hint.empty"
    } else {
        "workplace.hint"
    });
    let status: SharedString = rust_i18n::t!("workplace.count", count = rows.len()).into_owned().into();
    let (waiting, problem) = match read {
        ChoicesRead::Reading => (true, None),
        ChoicesRead::Read(_) => (false, None),
        ChoicesRead::Failed(why) => (false, Some(why.clone())),
    };
    let (list, retry) = (list.clone(), Rc::new(retry));
    SessionSetting::new(id, text("workplace.setting"), icon, current.name()).search(&list.clone(), move |_, _| {
        let labels = SearchListLabels {
            field: text("workplace.field"),
            results: text("workplace.setting"),
            position: Rc::new(|at, count| {
                rust_i18n::t!("workplace.position", at = at, count = count)
                    .into_owned()
                    .into()
            }),
        };
        let mut search = SearchList::new("workplace-places", &list, labels)
            .status(status.clone())
            .hint(hint.clone())
            .rows(rows.iter().enumerate().map(|(at, row)| row.row(at)));
        if waiting {
            search = search.section(SearchListSection::new("workplace-reading").waiting(text("workplace.reading"), 3));
        }
        if let Some(problem) = &problem {
            let retry = Rc::clone(&retry);
            search = search.section(SearchListSection::new("workplace-problem").problem(
                problem.clone(),
                text("workplace.retry"),
                move |window, cx| retry(window, cx),
            ));
        }
        // Said over what is left (repositories to clone) when no clone matches what is typed.
        if query.is_empty() || any_clone {
            return search;
        }
        let query = query.clone();
        search.empty(move |_, _| {
            Empty::new(
                "workplace-nothing",
                IconName::Search,
                rust_i18n::t!("workplace.nothing", query = query).into_owned(),
            )
        })
    })
}

/// The setting `id` of how the session works in a repository, `checkout` shown, each choice
/// given to `choose`; a new worktree not offered (`worktree_possible` false) for a clone of no
/// connection's repository.
pub(crate) fn checkout_setting(
    id: &'static str,
    checkout: Checkout,
    worktree_possible: bool,
    change: Option<u64>,
    choose: impl Fn(Checkout, &mut Window, &mut App) + 'static,
) -> SessionSetting {
    let at_change = |number: u64| -> SharedString {
        rust_i18n::t!("workplace.worktree.change", number = number)
            .into_owned()
            .into()
    };
    let (icon, value) = match (checkout, change) {
        (Checkout::ChangeHead, Some(number)) => (IconName::GitPullRequest, at_change(number)),
        (Checkout::NewWorktree | Checkout::ChangeHead, _) => (IconName::GitBranchPlus, text("workplace.worktree.new")),
        (Checkout::Local, _) => (IconName::GitBranch, text("workplace.worktree.local")),
    };
    let choose = Rc::new(choose);
    SessionSetting::new(id, text("workplace.worktree"), icon, value).menu(move |_, _| {
        let item = |chosen: Checkout| {
            let choose = Rc::clone(&choose);
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| choose(chosen, window, cx)
        };
        let new = if worktree_possible {
            MenuItem::new(text("workplace.worktree.new")).description(text("workplace.worktree.new.detail"))
        } else {
            // The arrows skip it, and its description isn't heard (#706): the reason is in its
            // name too.
            MenuItem::new(text("workplace.worktree.new.impossible"))
                .description(text("workplace.worktree.new.impossible.detail"))
                .disabled(true)
        };
        let menu = match change {
            Some(number) => Menu::new().item(
                MenuItem::new(at_change(number))
                    .description(text("workplace.worktree.change.detail"))
                    .checked(checkout == Checkout::ChangeHead)
                    .on_click(item(Checkout::ChangeHead)),
            ),
            None => Menu::new(),
        };
        menu.item(
            new.checked(checkout == Checkout::NewWorktree)
                .on_click(item(Checkout::NewWorktree)),
        )
        .item(
            MenuItem::new(text("workplace.worktree.local"))
                .description(text("workplace.worktree.local.detail"))
                .checked(checkout == Checkout::Local)
                .on_click(item(Checkout::Local)),
        )
    })
}

/// Where a session not started yet will run, chosen under its composer: the place (a scratch
/// folder until the user, or the item it is about, says another) and how it works there. One
/// for a new session's draft, one for an item's start: both draw it ([`WhereItRuns::settings`])
/// and start the session where it says ([`WhereItRuns::work_in`]). Its choices hold while the
/// session starts ([`WhereItRuns::hold`]).
pub struct WhereItRuns {
    engine: Arc<Engine>,
    settings: Entity<Settings>,
    place: Place,
    checkout: Checkout,
    /// The field its places are found in, and what is typed there.
    places: Entity<SearchListState>,
    query: SharedString,
    /// The places it can work in, as the bridge reads them.
    choices: Entity<RepositoryChoices>,
    /// The item's repository, preselected once the choices are read, unless the user chose.
    item: Option<ItemRepository>,
    /// The user chose where (or the item's repository was found): nothing preselects any more.
    decided: bool,
    /// Asking the engine where the item's repository would be cloned, when not listed.
    resolving: Option<Task<()>>,
    /// The session starts: nothing changes.
    held: bool,
    /// The user chose where: an item read later preselects nothing.
    chose: bool,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for WhereItRuns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WhereItRuns")
            .field("place", &self.place)
            .field("checkout", &self.checkout)
            .finish_non_exhaustive()
    }
}

impl WhereItRuns {
    /// A scratch folder until the user says, or `item`'s repository once found (at its pull or
    /// merge request's head, when it is one).
    pub fn new(
        bridge: &Entity<Bridge>,
        settings: Entity<Settings>,
        item: Option<ItemRepository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = Arc::clone(bridge.read(cx).engine());
        let choices = bridge.update(cx, |bridge, cx| bridge.repository_choices(cx));
        let places = cx.new(|cx| SearchListState::new(text("workplace.placeholder"), window, cx));
        let subscriptions = vec![
            cx.subscribe(&places, |this, _, event: &SearchListEvent, cx| match event {
                SearchListEvent::Query(query) => {
                    this.query = query.clone();
                    cx.notify();
                }
                SearchListEvent::Confirm(at) => this.choose_place(*at, cx),
                SearchListEvent::Dismiss => {}
            }),
            cx.observe(&choices, |this, _, cx| {
                this.preselect(cx);
                cx.notify();
            }),
        ];
        let checkout = if item.as_ref().is_some_and(|item| item.change.is_some()) {
            Checkout::ChangeHead
        } else {
            Checkout::default()
        };
        let mut this = Self {
            engine,
            settings,
            place: Place::Scratch,
            checkout,
            places,
            query: SharedString::default(),
            choices,
            decided: item.is_none(),
            item,
            resolving: None,
            held: false,
            chose: false,
            _subscriptions: subscriptions,
        };
        this.preselect(cx);
        this
    }

    /// About `item`, read once its tab knew its connection: its repository is preselected, unless
    /// the user chose where already.
    pub fn about(&mut self, item: ItemRepository, cx: &mut Context<Self>) {
        if self.item.as_ref() == Some(&item) || self.chose {
            return;
        }
        if item.change.is_some() {
            self.checkout = Checkout::ChangeHead;
        }
        self.item = Some(item);
        self.decided = false;
        self.resolving = None;
        self.preselect(cx);
        cx.notify();
    }

    /// Where it runs.
    #[must_use]
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// Whether where it runs is known: an item's repository found, or none to find.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.decided
    }

    /// Nothing changes while `held`: the session starts where it said.
    pub fn hold(&mut self, held: bool, cx: &mut Context<Self>) {
        self.held = held;
        cx.notify();
    }

    /// The item's change, where it runs now: a worktree at its head is offered.
    fn change(&self) -> Option<u64> {
        self.item.as_ref().and_then(|item| item.change_in(&self.place))
    }

    /// How it works where it runs, as shown.
    #[must_use]
    pub fn checkout(&self) -> Option<Checkout> {
        checkout_in(&self.place, self.checkout, self.change())
    }

    /// Where the session starts: under `root` for a scratch folder ([`work_in`]).
    #[must_use]
    pub fn work_in(&self, root: PathBuf) -> WorkIn {
        work_in(&self.place, self.checkout, self.change(), root)
    }

    /// The item's repository, once the choices are read: its clone, else to clone (where, asked
    /// of the engine when no connection lists it).
    fn preselect(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.item.clone().filter(|_| !self.decided) else {
            return;
        };
        let read = match self.choices.read(cx).read() {
            ChoicesRead::Reading => return,
            ChoicesRead::Read(choices) => preselected(choices, &item),
            ChoicesRead::Failed(_) => None,
        };
        if let Some(place) = read {
            self.place = place;
            self.decided = true;
            cx.notify();
            return;
        }
        if self.resolving.is_some() {
            return;
        }
        let asked = self
            .engine
            .clone_destination(item.connection.clone(), item.repository.clone());
        self.resolving = Some(cx.spawn(async move |this, cx| {
            let destination = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.resolving = None;
                if this.decided {
                    return;
                }
                this.decided = true;
                match destination {
                    Ok(destination) => {
                        this.place = Place::NotCloned {
                            connection: item.connection,
                            repository: item.repository,
                            destination,
                        };
                    }
                    Err(error) => tracing::warn!("where the item's repository would be cloned: {error}"),
                }
                cx.notify();
            });
        }));
    }

    /// The places found for what is typed in its picker, in its order; with nothing typed, a
    /// repository to clone that is the current place too, last (an item's, preselected).
    fn found(&self, cx: &App) -> Vec<Place> {
        let mut places = match self.choices.read(cx).read() {
            ChoicesRead::Read(choices) => found(choices, &self.query),
            ChoicesRead::Reading | ChoicesRead::Failed(_) => found(&[], &self.query),
        };
        if matches!(self.place, Place::NotCloned { .. })
            && !places.contains(&self.place)
            && self.query.trim().is_empty()
        {
            places.push(self.place.clone());
        }
        places
    }

    /// Where it runs: the place at `at` among those found, chosen in its picker.
    fn choose_place(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.held {
            return;
        }
        if let Some(place) = self.found(cx).into_iter().nth(at) {
            self.place = place;
            self.decided = true;
            self.chose = true;
            cx.emit(Chose);
            cx.notify();
        }
    }

    /// How it works in a repository: `checkout`, chosen under its composer.
    fn choose_checkout(&mut self, checkout: Checkout, cx: &mut Context<Self>) {
        if self.held {
            return;
        }
        self.checkout = checkout;
        cx.emit(Chose);
        cx.notify();
    }

    /// Says where it runs and how in `head`, after its agent: as a session's head will.
    #[must_use]
    pub fn head(&self, head: DocumentHead) -> DocumentHead {
        let head = match &self.place {
            Place::Scratch => head.part(IconName::Folder, self.place.name()),
            place => head.part(IconName::FolderGit2, place.name()),
        };
        match (self.checkout(), self.change()) {
            (Some(Checkout::ChangeHead), Some(number)) => head.part(
                IconName::GitPullRequest,
                rust_i18n::t!("workplace.worktree.change", number = number).into_owned(),
            ),
            (Some(Checkout::NewWorktree | Checkout::ChangeHead), _) => {
                head.part(IconName::GitBranchPlus, text("workplace.worktree.new"))
            }
            // As the session's head says it once started.
            (Some(Checkout::Local), _) => head.part(IconName::GitBranch, text("session.details.in_clone")),
            (None, _) => head,
        }
    }

    /// Adds to `start`, after its agent, where `this` runs (setting `ids.0`) and, in a
    /// repository, how (`ids.1`).
    pub fn settings(
        this: &Entity<Self>,
        start: ConversationStart,
        ids: (&'static str, &'static str),
        cx: &App,
    ) -> ConversationStart {
        let state = this.read(cx);
        let found = state.found(cx);
        let retrying = state.choices.clone();
        let settings = state.settings.read(cx);
        let setup = settings.setup();
        let source = |connection: &str| {
            settings
                .connection(connection)
                .and_then(|connection| setup.kind(&connection.kind))
                .map(|kind| kind.identity())
        };
        let shown = Shown {
            home: setup.home.as_deref(),
            source: &source,
        };
        let place = place_setting(
            ids.0,
            &state.place,
            &state.places,
            (&found, &state.query),
            state.choices.read(cx).read(),
            move |_, cx| retrying.update(cx, |choices, cx| choices.refresh(cx)),
            &shown,
        );
        let start = start.setting(place);
        match state.checkout() {
            Some(checkout) => {
                let this = this.downgrade();
                start.setting(checkout_setting(
                    ids.1,
                    checkout,
                    worktree_possible(&state.place),
                    state.change(),
                    move |chosen, _, cx| {
                        let _ = this.update(cx, |this, cx| this.choose_checkout(chosen, cx));
                    },
                ))
            }
            None => start,
        }
    }
}

/// The user chose where a session runs, or how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chose;

impl EventEmitter<Chose> for WhereItRuns {}

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{ListedRepository, SourceRepository};

    use super::*;

    fn clone(path: &str, repository: Option<&str>) -> RepositoryChoice {
        RepositoryChoice::Cloned(LocalClone {
            path: PathBuf::from(path),
            repositories: repository
                .map(|repository| SourceRepository {
                    connection: "fake".into(),
                    repository: repository.into(),
                })
                .into_iter()
                .collect(),
            gargouille: false,
        })
    }

    fn not_cloned(repository: &str) -> RepositoryChoice {
        RepositoryChoice::NotCloned {
            connection: "fake".into(),
            repository: ListedRepository {
                path: repository.into(),
                default_branch: Some("main".into()),
            },
            destination: PathBuf::from("/src/github.com").join(repository),
        }
    }

    fn names(places: &[Place]) -> Vec<String> {
        places.iter().map(|place| place.name().to_string()).collect()
    }

    fn choices() -> Vec<RepositoryChoice> {
        vec![
            clone("/src/widget", Some("acme/widget")),
            clone("/src/notes", None),
            not_cloned("acme/gadget"),
            not_cloned("other/widgets"),
        ]
    }

    #[test]
    fn nothing_typed_finds_the_scratch_folder_then_every_clone_and_nothing_to_clone() {
        assert_eq!(
            names(&found(&choices(), "")),
            ["Scratch folder", "acme/widget", "notes"]
        );
        assert_eq!(
            names(&found(&choices(), "  ")),
            ["Scratch folder", "acme/widget", "notes"]
        );
        assert_eq!(names(&found(&[], "")), ["Scratch folder"]);
    }

    #[test]
    fn typing_finds_the_clones_then_what_to_clone_by_name_whatever_its_case() {
        assert_eq!(names(&found(&choices(), "WIDGET")), ["acme/widget", "other/widgets"]);
        assert!(matches!(found(&choices(), "gadget")[..], [Place::NotCloned { .. }]));
        // By name only: not the folder a clone is in.
        assert_eq!(names(&found(&choices(), "src")), Vec::<String>::new());
        assert_eq!(names(&found(&choices(), "note")), ["notes"]);
    }

    #[test]
    fn a_fork_is_found_by_its_upstream_too_and_taken_as_the_one_found() {
        let fork = RepositoryChoice::Cloned(LocalClone {
            path: PathBuf::from("/src/widget"),
            repositories: ["me/widget", "acme/widget"]
                .into_iter()
                .map(|repository| SourceRepository {
                    connection: "fake".into(),
                    repository: repository.into(),
                })
                .collect(),
            gargouille: false,
        });
        let choices = [fork];
        assert_eq!(names(&found(&choices, "")), ["Scratch folder", "me/widget"]);
        let places = found(&choices, "acme/");
        assert_eq!(names(&places), ["acme/widget"]);
        let WorkIn::Now(Workplace::Worktree { request, .. }) =
            work_in(&places[0], Checkout::NewWorktree, None, PathBuf::from("/root"))
        else {
            panic!("in git");
        };
        assert_eq!(request.repository, "acme/widget", "the repository found, not origin's");
        // By its folder too.
        assert_eq!(names(&found(&choices, "WIDGET")), ["me/widget"]);
    }

    #[test]
    fn a_scratch_folder_starts_in_a_new_folder_under_the_root() {
        assert_eq!(
            work_in(&Place::Scratch, Checkout::NewWorktree, None, PathBuf::from("/root")),
            WorkIn::Now(Workplace::NewFolderIn(PathBuf::from("/root")))
        );
        assert_eq!(checkout_in(&Place::Scratch, Checkout::Local, None), None);
    }

    #[test]
    fn a_clone_starts_in_a_new_worktree_from_the_default_branch_or_in_itself() {
        let places = found(&choices(), "acme/widget");
        let place = places.first().unwrap();
        let worktree = |at| {
            WorkIn::Now(Workplace::Worktree {
                clone: PathBuf::from("/src/widget"),
                request: WorktreeRequest {
                    connection: "fake".into(),
                    repository: "acme/widget".into(),
                    at,
                },
            })
        };
        assert_eq!(
            work_in(place, Checkout::NewWorktree, None, PathBuf::from("/root")),
            worktree(WorktreeAt::DefaultBranch)
        );
        assert_eq!(
            work_in(place, Checkout::Local, None, PathBuf::from("/root")),
            worktree(WorktreeAt::Clone)
        );
    }

    #[test]
    fn a_clone_of_no_connections_repository_starts_in_its_folder() {
        let places = found(&choices(), "notes");
        let place = places.first().unwrap();
        assert_eq!(checkout_in(place, Checkout::NewWorktree, None), Some(Checkout::Local));
        assert_eq!(
            work_in(place, Checkout::NewWorktree, None, PathBuf::from("/root")),
            WorkIn::Now(Workplace::Folder(PathBuf::from("/src/notes")))
        );
    }

    #[test]
    fn a_repository_not_cloned_starts_once_cloned() {
        let places = found(&choices(), "gadget");
        assert_eq!(
            work_in(&places[0], Checkout::NewWorktree, None, PathBuf::from("/root")),
            WorkIn::AfterCloning {
                connection: "fake".into(),
                repository: "acme/gadget".into(),
                at: WorktreeAt::DefaultBranch,
            }
        );
        assert_eq!(
            work_in(&places[0], Checkout::Local, None, PathBuf::from("/root")),
            WorkIn::AfterCloning {
                connection: "fake".into(),
                repository: "acme/gadget".into(),
                at: WorktreeAt::Clone,
            }
        );
    }

    #[test]
    fn a_path_in_the_home_is_shown_from_the_tilde() {
        let home = Path::new("/home/me");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            shown_path(&home.join("src").join("widget"), Some(home)),
            format!("~{sep}src{sep}widget")
        );
        assert_eq!(shown_path(home, Some(home)), "~");
        assert_eq!(shown_path(Path::new("/opt/widget"), Some(home)), "/opt/widget");
        assert_eq!(shown_path(Path::new("/opt/widget"), None), "/opt/widget");
    }

    #[test]
    fn what_is_typed_is_found_in_the_name() {
        let found: Vec<Range<usize>> = vec![Range { start: 5, end: 9 }];
        assert_eq!(matches("acme/Widget", "widg"), found);
        assert_eq!(matches("acme/widget", ""), Vec::<Range<usize>>::new());
    }

    fn item(change: Option<u64>) -> ItemRepository {
        ItemRepository {
            connection: "fake".into(),
            repository: "ACME/widget".into(),
            change,
        }
    }

    #[test]
    fn an_items_repository_is_preselected_its_clone_else_to_clone() {
        let preselected_name =
            |choices: &[RepositoryChoice]| preselected(choices, &item(None)).map(|place| place.name().to_string());
        assert_eq!(preselected_name(&choices()).as_deref(), Some("acme/widget"));
        assert!(matches!(
            preselected(&choices(), &item(None)),
            Some(Place::Cloned { .. })
        ));
        let to_clone = [not_cloned("acme/widget")];
        assert!(matches!(
            preselected(&to_clone, &item(None)),
            Some(Place::NotCloned { .. })
        ));
        assert_eq!(
            preselected(&[not_cloned("acme/gadget")], &item(None)),
            None,
            "not listed: asked"
        );
    }

    #[test]
    fn a_pull_requests_head_is_offered_in_its_own_repository_only() {
        let places = found(&choices(), "acme/widget");
        let own = &places[0];
        let change = item(Some(7)).change_in(own);
        assert_eq!(change, Some(7));
        assert_eq!(
            checkout_in(own, Checkout::ChangeHead, change),
            Some(Checkout::ChangeHead)
        );
        let WorkIn::Now(Workplace::Worktree { request, .. }) =
            work_in(own, Checkout::ChangeHead, change, PathBuf::from("/root"))
        else {
            panic!("in git");
        };
        assert_eq!(request.at, WorktreeAt::Change(7));
        // Elsewhere: a new worktree.
        let other = Place::NotCloned {
            connection: "fake".into(),
            repository: "acme/gadget".into(),
            destination: PathBuf::from("/src/gadget"),
        };
        assert_eq!(item(Some(7)).change_in(&other), None);
        assert_eq!(
            checkout_in(&other, Checkout::ChangeHead, None),
            Some(Checkout::NewWorktree)
        );
    }
}
