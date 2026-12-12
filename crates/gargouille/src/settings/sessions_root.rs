//! Where new sessions' folders are made (`settings.toml`'s `[sessions] root`), on the Agents
//! page: a row saying where, its pencil opening a dialog that changes it. A session started with
//! several items chosen together gets a new empty folder there.

use std::path::PathBuf;

use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    Button, ButtonVariant, Dialog, Field, IconName, Input, InputState, Item, ItemGroup, ItemSize, close_dialog,
    open_dialog,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, WeakEntity, Window};

use super::layout::{column, form_section, surface};
use super::page::problem_line;
use super::{Settings, SettingsPageView};
use crate::app_settings::{AppSettings, default_sessions_root};
use crate::text;

impl Settings {
    /// Where new sessions' folders are made: the root `settings.toml` sets, or the data
    /// directory's `sessions`.
    pub(crate) fn sessions_root(&self, cx: &App) -> PathBuf {
        self.app.read(cx).settings().sessions_root(&self.setup.data())
    }

    /// Where they are made when `settings.toml` does not say.
    fn default_sessions_root(&self) -> PathBuf {
        default_sessions_root(&self.setup.data())
    }

    /// Makes `root` where new sessions' folders are made (`None`: the default), written to
    /// `settings.toml`. It holds for this run even when the file cannot be written; why it was
    /// not is the error.
    fn set_sessions_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) -> Result<(), SharedString> {
        let written = self.app.update(cx, |shared, cx| {
            let settings = AppSettings {
                sessions_root: root,
                ..shared.settings().clone()
            };
            shared.save(settings, cx)
        });
        cx.notify();
        written.map_err(|error| {
            tracing::warn!("cannot write {}: {error}", self.app.read(cx).file().path().display());
            rust_i18n::t!("settings.sessions.root.unwritten", error = error.to_string())
                .into_owned()
                .into()
        })
    }
}

impl SettingsPageView {
    /// The Agents page's Sessions section: where new sessions' folders are made.
    pub(super) fn sessions_section(&self, settings: &Settings, cx: &App) -> AnyElement {
        let root = settings.sessions_root(cx).display().to_string();
        let entity = self.settings.clone();
        let row = Item::new("sessions-root")
            .size(ItemSize::Sm)
            .title(text("settings.sessions.root"))
            .value(root)
            .description(text("settings.sessions.root.row"))
            .action(
                Button::icon(
                    "sessions-root-edit",
                    IconName::Pencil,
                    text("settings.sessions.root.edit"),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| edit_sessions_root(&entity, window, cx)),
            );
        let rows = ItemGroup::new("sessions-rows", text("settings.sessions")).item(row);
        let file = settings.app.read(cx).file();
        let refused = (!file.writable()).then(|| {
            problem_line(
                "sessions-file-refused".into(),
                rust_i18n::t!(
                    "settings.sessions.file_refused",
                    path = file.path().display().to_string()
                )
                .into_owned()
                .into(),
                cx,
            )
        });
        form_section(
            "sessions-section",
            text("settings.sessions"),
            column()
                .gap(Space::Sm)
                .child(surface("sessions", text("settings.sessions"), rows, cx))
                .children(refused),
        )
    }
}

/// The dialog changing where new sessions' folders are made: the path, what was wrong with it.
struct RootForm {
    settings: WeakEntity<Settings>,
    path: Entity<InputState>,
    error: Option<SharedString>,
}

impl RootForm {
    /// Saves the path written (empty: the default); whether it was.
    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let written = self.path.read(cx).value().trim().to_owned();
        let root = (!written.is_empty()).then(|| PathBuf::from(written));
        if root.as_ref().is_some_and(|root| !root.is_absolute()) {
            self.error = Some(text("settings.sessions.root.not_absolute"));
            cx.notify();
            return false;
        }
        let Some(settings) = self.settings.upgrade() else {
            return false;
        };
        // The default written out is the default: no key.
        let root = root.filter(|root| *root != settings.read(cx).default_sessions_root());
        match settings.update(cx, |settings, cx| settings.set_sessions_root(root, cx)) {
            Ok(()) => true,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                false
            }
        }
    }
}

/// Opens the dialog changing where new sessions' folders are made, the path as it is now in its
/// field.
fn edit_sessions_root(settings: &Entity<Settings>, window: &mut Window, cx: &mut App) {
    let (now, default) = {
        let settings = settings.read(cx);
        (settings.sessions_root(cx), settings.default_sessions_root())
    };
    let path = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(now.display().to_string())
            .placeholder(default.display().to_string())
    });
    let form = cx.new(|_| RootForm {
        settings: settings.downgrade(),
        path: path.clone(),
        error: None,
    });
    let description: SharedString = rust_i18n::t!(
        "settings.sessions.root.field.description",
        path = default.display().to_string()
    )
    .into_owned()
    .into();
    open_dialog(window, cx, move |_, _| {
        let (body, save, description) = (form.clone(), form.clone(), description.clone());
        Dialog::new(text("settings.sessions.root.dialog"))
            .description(text("settings.sessions.root.description"))
            .body(move |_, cx| {
                let form = body.read(cx);
                Field::new("sessions-root-field", text("settings.sessions.root"))
                    .description(description.clone())
                    .error(form.error.clone())
                    .control(Input::new(
                        "sessions-root-input",
                        &form.path,
                        text("settings.sessions.root"),
                    ))
                    .into_any_element()
            })
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(text("settings.sessions.root.save"), true, move |_, window, cx| {
                if save.update(cx, |form, cx| form.save(cx)) {
                    close_dialog(window, cx);
                }
                window.refresh();
                false
            })
    });
    path.update(cx, |path, cx| path.focus(window, cx));
}
