//! The settings, in a dialog over the window: the tree of their pages, and the page chosen in it.
//!
//! It belongs to the window, not to its frame: the engine starts again when a connection changes,
//! which makes a new frame, and the settings stay open over it.

use std::rc::Rc;

use gargouille_ui::tokens::{Space, Typography, TypographyExt as _, Width};
use gargouille_ui::{DialogHandle, Label, LargeDialog, Separator, Tree, TreeEvent, TreeState, open_large_dialog};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, Focusable, FontWeight, Role, Subscription, TestSupportExt as _, Window,
    div,
};

use super::page::SettingsPageView;
use super::pages::{AgentPage, AgentsPage};
use super::{Section, Settings, SettingsPage};
use crate::text;

/// What opens a page of the settings: a connection's from its row, the agents' from a session's
/// start.
pub type OpenPage = Rc<dyn Fn(SettingsPage, &mut Window, &mut App)>;

/// The settings' dialog: whether it is open, the page it shows, or showed last.
pub struct SettingsDialog {
    settings: Entity<Settings>,
    tree: Entity<TreeState>,
    page: SettingsPage,
    /// The view of `page`, made when it is chosen, while the dialog is open.
    view: Option<AnyView>,
    dialog: DialogHandle,
    /// What has the focus once the dialog closed, when what had it before is gone.
    home: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl std::fmt::Debug for SettingsDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsDialog")
            .field("page", &self.page)
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl Focusable for SettingsDialog {
    /// Its tree's.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.tree.focus_handle(cx)
    }
}

impl SettingsDialog {
    /// The dialog of `settings`, closed; on the connections at first. Closed when what had the
    /// focus before is gone, it gives it to `home`.
    pub fn new(settings: Entity<Settings>, home: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = SettingsPage::Section(Section::Connections);
        let rows = settings.read(cx).rows(cx);
        let tree = cx.new(|cx| {
            let mut tree = TreeState::new(rows, cx);
            tree.choose(&page.row(), cx);
            tree
        });
        let subscriptions = [
            cx.observe_in(&settings, window, |dialog, _, window, cx| dialog.follow(window, cx)),
            cx.subscribe_in(&tree, window, |dialog, _, TreeEvent::Chosen(row), window, cx| {
                if let Some(page) = SettingsPage::of_row(row) {
                    dialog.turn_to(page, window, cx);
                }
            }),
        ];
        Self {
            settings,
            tree,
            page,
            view: None,
            dialog: DialogHandle::default(),
            home,
            _subscriptions: subscriptions,
        }
    }

    /// What it shows.
    #[must_use]
    pub fn settings(&self) -> &Entity<Settings> {
        &self.settings
    }

    /// The page it shows, or showed last.
    #[must_use]
    pub fn page(&self) -> &SettingsPage {
        &self.page
    }

    /// Whether it is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.dialog.is_open()
    }

    /// Opens it on the page it showed last. Open already, nothing changes.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            return;
        }
        self.turn_to(self.page.clone(), window, cx);
        let (closed, focus) = (cx.weak_entity(), self.focus_handle(cx));
        let dialog = LargeDialog::new(text("settings.title"), text("settings.close"), cx.entity())
            .initial_focus(&focus)
            .on_close(move |window, cx| {
                let _ = closed.update(cx, |dialog, cx| dialog.closed(window, cx));
            });
        self.dialog = open_large_dialog(window, cx, dialog);
    }

    /// Opens it on `page`, or turns to it when it is open.
    pub fn open_page(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| tree.choose(&page.row(), cx));
        if self.is_open() {
            self.turn_to(page, window, cx);
        } else {
            self.page = page;
            self.open(window, cx);
        }
    }

    /// Closes it, if it is open.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        self.dialog.close(window, cx);
    }

    /// What opens a page of `dialog`.
    #[must_use]
    pub fn opener(dialog: &Entity<Self>) -> OpenPage {
        let dialog = dialog.downgrade();
        Rc::new(move |page, window, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.open_page(page, window, cx));
        })
    }

    /// Shows `page`: its view is made, what it shows asked to the running engine.
    fn turn_to(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| settings.shown(&page, cx));
        let (agents, app, data) = {
            let settings = self.settings.read(cx);
            (settings.agents.clone(), settings.app.clone(), settings.setup.data())
        };
        let (settings, open) = (&self.settings, Self::opener(&cx.entity()));
        self.view = Some(match &page {
            SettingsPage::Section(Section::Agents) => cx.new(|cx| AgentsPage::new(agents, app, data, open, cx)).into(),
            SettingsPage::Agent(id) => cx.new(|cx| AgentPage::new(agents, settings, id.clone(), cx)).into(),
            _ => cx
                .new(|cx| SettingsPageView::new(settings.clone(), page.clone(), open, window, cx))
                .into(),
        });
        self.page = page;
        cx.notify();
    }

    /// The settings changed: the tree says what they say, the section stands for a page that is
    /// gone, and a new engine is asked for what the page shows.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, gone) = {
            let settings = self.settings.read(cx);
            (settings.rows(cx), settings.gone(&self.page, cx))
        };
        self.tree.update(cx, |tree, cx| tree.set_rows(rows, cx));
        if gone {
            let section = SettingsPage::Section(self.page.section());
            self.tree.update(cx, |tree, cx| tree.choose(&section.row(), cx));
            if self.is_open() {
                self.turn_to(section, window, cx);
            } else {
                self.page = section;
            }
        } else if self.is_open() {
            self.settings.update(cx, |settings, cx| settings.shown(&self.page, cx));
        }
    }

    /// It closed: its page is made again when it opens.
    fn closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = None;
        if window.focused(cx).is_none() {
            window.focus(&self.home, cx);
        }
        cx.notify();
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.settings.read(cx).page_name(&self.page, cx);
        div()
            .size_full()
            .flex()
            .child(
                // In a narrow window, narrower down to a sidebar; then only the page gives way.
                div()
                    .w(Width::Dock)
                    .min_w(Width::Sidebar)
                    .h_full()
                    .flex()
                    .flex_col()
                    .p(Space::Sm)
                    .child(Tree::new("settings-tree", text("settings.tree"), &self.tree)),
            )
            .child(Separator::vertical().id("settings-divider"))
            .child(
                div()
                    .flex_auto()
                    .w(Width::Dialog)
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-page-title")
                            .test_support()
                            .role(Role::Heading)
                            .aria_label(name.clone())
                            .flex_none()
                            .px(Space::Xl)
                            .pt(Space::Lg)
                            .child(
                                Label::new(name)
                                    .typography(Typography::Lg)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            ),
                    )
                    .child(div().flex_1().min_h_0().children(self.view.clone())),
            )
    }
}
