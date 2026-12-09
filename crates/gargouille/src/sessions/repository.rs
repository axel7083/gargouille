//! The repository a new session about an item works in, when Gargouille's git reaches it: picked
//! from the connection's repositories (cached by the engine, read again on demand), the item's
//! first; cloned on demand into Gargouille's own clones, then the session started in it.

use std::path::PathBuf;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_ui::{
    Button, ButtonVariant, Field, IconName, IndexPath, Progress, SearchableVec, Select, SelectEvent, SelectState,
    tokens::{ControlSize, Space},
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Task, Window, div};

use super::{NewSessionForm, Place, Started, places, start_from};
use crate::state::explain_git;
use crate::text;

/// Where Gargouille's clone of the repository chosen stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CloneState {
    /// Being looked for.
    Checking,
    /// There, at this path.
    Cloned(PathBuf),
    /// Not cloned yet.
    Missing,
    /// Being cloned.
    Cloning,
}

/// The repository picker of the form: the connection, what it lists, the one chosen, its clone.
pub(super) struct RepositoryPicker {
    /// The connection Gargouille's git reaches the repositories through.
    pub connection: String,
    /// The item's repository.
    item: String,
    pub picker: Entity<SelectState<SearchableVec<SharedString>>>,
    /// The paths the picker offers, in its order: the item's first.
    paths: Vec<String>,
    /// The one chosen.
    pub chosen: String,
    pub clone: CloneState,
    /// What went wrong listing the repositories, or cloning.
    pub error: Option<SharedString>,
    listing: Option<Task<()>>,
    checking: Option<Task<()>>,
    cloning: Option<Task<()>>,
    _chosen: Subscription,
}

impl RepositoryPicker {
    /// A picker over `connection`'s repositories, `item` (the item's) chosen.
    pub(super) fn new(connection: String, item: String, window: &mut Window, cx: &mut Context<NewSessionForm>) -> Self {
        let paths = vec![item.clone()];
        let picker = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(vec![SharedString::from(item.clone())]),
                Some(IndexPath::default()),
                window,
                cx,
            )
            .searchable(true)
        });
        let chosen = cx.subscribe_in(
            &picker,
            window,
            |form: &mut NewSessionForm, _, event: &SelectEvent<SearchableVec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(path)) = event {
                    form.choose_repository(path.to_string(), window, cx);
                }
            },
        );
        Self {
            connection,
            item: item.clone(),
            picker,
            paths,
            chosen: item,
            clone: CloneState::Checking,
            error: None,
            listing: None,
            checking: None,
            cloning: None,
            _chosen: chosen,
        }
    }

    /// Whether it is being cloned.
    pub(super) fn cloning(&self) -> bool {
        self.cloning.is_some()
    }
}

impl NewSessionForm {
    /// Reads the connection's repositories into the picker: from the engine's cache, or from the
    /// source when `refresh` (the user asked).
    pub(super) fn list_repositories(&mut self, refresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = &mut self.repository else {
            return;
        };
        let call = self.engine.repositories(repository.connection.clone(), refresh);
        repository.listing = Some(cx.spawn_in(window, async move |form, cx| {
            let listed = call.await;
            let _ = form.update_in(cx, |form, window, cx| {
                let Some(repository) = &mut form.repository else {
                    return;
                };
                repository.listing = None;
                match listed {
                    Ok(list) => {
                        let mut paths = vec![repository.item.clone()];
                        if repository.chosen != repository.item {
                            paths.push(repository.chosen.clone());
                        }
                        for listed in list.repositories {
                            if !paths.contains(&listed.path) {
                                paths.push(listed.path);
                            }
                        }
                        let chosen = paths.iter().position(|path| *path == repository.chosen);
                        let shown: Vec<SharedString> = paths.iter().cloned().map(SharedString::from).collect();
                        repository.paths = paths;
                        repository.error = None;
                        repository.picker.update(cx, |picker, cx| {
                            picker.set_items(SearchableVec::new(shown), window, cx);
                            picker.set_selected_index(chosen.map(|row| IndexPath::default().row(row)), window, cx);
                        });
                    }
                    Err(error) => repository.error = Some(explain_git(&error)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The user chose `path`: where the session may work follows (at the item's head only in
    /// its own repository), and its clone is looked for.
    fn choose_repository(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = &mut self.repository else {
            return;
        };
        if repository.chosen == path || repository.cloning() {
            return;
        }
        let own = path == repository.item;
        repository.chosen = path;
        repository.error = None;
        let before = self.places.get(self.place).copied();
        if let Some(about) = &self.about {
            self.places = places(about)
                .into_iter()
                .filter(|place| own || !matches!(place, Place::Git(gargouille_model::agent::WorktreeAt::Change(_))))
                .collect();
        }
        self.place = before
            .and_then(|before| self.places.iter().position(|place| *place == before))
            .unwrap_or_default();
        self.check_clone(window, cx);
    }

    /// Looks for Gargouille's clone of the repository chosen; the folder shows it, unless the
    /// user wrote their own (empty when it is not cloned: it is, when the session starts).
    pub(super) fn check_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = &mut self.repository else {
            return;
        };
        if repository.cloning() {
            return;
        }
        repository.clone = CloneState::Checking;
        let looked_for = repository.chosen.clone();
        let call = self.engine.cloned(repository.connection.clone(), looked_for.clone());
        repository.checking = Some(cx.spawn_in(window, async move |form, cx| {
            let found = call.await;
            let _ = form.update_in(cx, |form, window, cx| {
                let Some(repository) = &mut form.repository else {
                    return;
                };
                // Stale: a clone started since, or another repository was chosen.
                if repository.clone != CloneState::Checking || repository.chosen != looked_for {
                    return;
                }
                repository.checking = None;
                let folder = match found {
                    Ok(Some(path)) => {
                        repository.clone = CloneState::Cloned(path.clone());
                        path.display().to_string()
                    }
                    Ok(None) => {
                        repository.clone = CloneState::Missing;
                        String::new()
                    }
                    Err(error) => {
                        repository.clone = CloneState::Missing;
                        repository.error = Some(explain_git(&error));
                        String::new()
                    }
                };
                form.suggest_folder(folder, window, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Clones the repository chosen into Gargouille's clones, the folder then showing it; with
    /// `then`, starts the session in it once cloned.
    pub(super) fn clone_repository(
        &mut self,
        then: Option<(Arc<Engine>, Started)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = &mut self.repository else {
            return;
        };
        if repository.cloning() {
            return;
        }
        // What a look for its clone would find is out of date: not waited for.
        repository.checking = None;
        repository.clone = CloneState::Cloning;
        repository.error = None;
        let call = self
            .engine
            .clone_repository(repository.connection.clone(), repository.chosen.clone());
        repository.cloning = Some(cx.spawn_in(window, async move |form, cx| {
            let cloned = call.await;
            let entity = form.upgrade();
            let done = form.update_in(cx, |form, window, cx| {
                let Some(repository) = &mut form.repository else {
                    return false;
                };
                repository.cloning = None;
                let cloned = match cloned {
                    Ok(path) => {
                        repository.clone = CloneState::Cloned(path.clone());
                        Some(path)
                    }
                    Err(error) => {
                        repository.clone = CloneState::Missing;
                        repository.error = Some(explain_git(&error));
                        None
                    }
                };
                let done = cloned.is_some();
                if let Some(path) = cloned {
                    form.suggest_folder(path.display().to_string(), window, cx);
                }
                cx.notify();
                done
            });
            let _ = cx.update(|window, cx| {
                // Cloned: the session starts in it, as asked, once the form is not being updated.
                if done.unwrap_or(false)
                    && let (Some(form), Some((engine, started))) = (entity, then)
                {
                    start_from(&form, &engine, started, window, cx);
                }
                window.refresh();
            });
        }));
        cx.notify();
        window.refresh();
    }

    /// Shows `folder` in the folder field when it is empty or shows what the form suggested
    /// before: never over one the user wrote.
    fn suggest_folder(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.folder.clone();
        let shown = input.read(cx).value().trim().to_owned();
        if !shown.is_empty() && shown != self.folder_suggested.trim() {
            return;
        }
        self.folder_suggested.clone_from(&folder);
        input.update(cx, |input, cx| input.set_value(folder, window, cx));
    }
}

/// The repository field: the picker, reading the list again, and its clone's state (cloning it
/// on demand).
pub(super) fn render_repository(form: &Entity<NewSessionForm>, cx: &gpui_kit::App) -> Field {
    let state = form.read(cx);
    let Some(repository) = &state.repository else {
        return Field::new("new-session-repository", text("session.new.repository"));
    };
    let chosen = repository.chosen.clone();
    let described: SharedString = match &repository.clone {
        CloneState::Checking => text("session.new.repository.checking"),
        CloneState::Cloned(path) => rust_i18n::t!("session.new.repository.cloned", path = path.display().to_string())
            .into_owned()
            .into(),
        CloneState::Missing => text("session.new.repository.missing"),
        CloneState::Cloning => rust_i18n::t!("session.new.repository.cloning", repository = chosen)
            .into_owned()
            .into(),
    };
    let (refresh, clone) = (form.clone(), form.clone());
    let busy = repository.cloning() || state.starting.is_some();
    let row = div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .child(
            Select::new(
                "new-session-repository-select",
                &repository.picker,
                text("session.new.repository"),
            )
            .disabled(busy)
            .flex_1(),
        )
        .child(
            Button::icon(
                "new-session-repositories-refresh",
                IconName::RefreshCw,
                text("session.new.repository.refresh"),
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .loading(repository.listing.is_some())
            .disabled(busy)
            .on_click(move |_, window, cx| {
                refresh.update(cx, |form, cx| form.list_repositories(true, window, cx));
            }),
        )
        .when(repository.clone == CloneState::Missing, |row| {
            row.child(
                Button::new("new-session-clone", text("session.new.repository.clone"))
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        clone.update(cx, |form, cx| form.clone_repository(None, window, cx));
                    }),
            )
        });
    let control =
        div()
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(row)
            .when(repository.clone == CloneState::Cloning, |control| {
                control.child(Progress::new(
                    "new-session-clone-progress",
                    rust_i18n::t!("session.new.repository.cloning", repository = chosen).into_owned(),
                ))
            });
    Field::new("new-session-repository", text("session.new.repository"))
        .description(described)
        .error(repository.error.clone())
        .control(control)
}
