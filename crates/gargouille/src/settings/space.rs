//! MOCKUP: the settings outside the tabs: in a modal (C) or as a mode of the window (D).

use gargouille_ui::tokens::{ControlSize, Space, Width};
use gargouille_ui::{Button, ButtonVariant, IconName, Island, Label, PanelHeader, SidePanel, close_dialog};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight, Window, div};

use super::{OpenPage, Settings, SettingsTab, sections_list};
use crate::common::actions::{SettingsBack, WORKSPACE};
use crate::open_tabs::SettingsPage;
use crate::text;

/// The settings: one page shown, and the section it was opened from.
pub(crate) struct SettingsSpace {
    settings: Entity<Settings>,
    tab: SettingsTab,
    open: OpenPage,
    pub(crate) focus: FocusHandle,
}

impl SettingsSpace {
    pub(crate) fn new(
        settings: Entity<Settings>,
        page: SettingsPage,
        open: OpenPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        Self {
            tab: SettingsTab::new(&settings, page, open.clone(), window, cx),
            settings,
            open,
            focus: cx.focus_handle(),
        }
    }

    pub(crate) fn go(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.tab.go(&self.settings, page, self.open.clone(), window, cx);
        cx.notify();
    }

    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        self.tab.back();
        cx.notify();
    }

    /// The way back and the page's name, as tall as a panel's header; none on a section.
    fn way_back(&self, cx: &App) -> Option<Div> {
        let parts = self.tab.way_back(self.settings.read(cx), cx);
        (!parts.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .h(ControlSize::Lg.height())
                .gap(Space::Sm)
                .children(parts)
        })
    }

    /// D: the sections, in the place of the side panel; its header leaves the settings.
    pub(crate) fn panel(&self, leave: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> SidePanel {
        SidePanel::new("settings-panel", text("place.settings"))
            .header(
                PanelHeader::new("settings-header", text("place.settings"))
                    .show_actions(true)
                    .action(close("settings-leave").on_click(leave)),
            )
            .child(sections_list(Some(self.tab.page().section()), &self.open))
    }

    /// D: the page, in the place of the tabs and what they show.
    pub(crate) fn page(&self, cx: &App) -> Island {
        Island::new("document", self.tab.name(self.settings.read(cx), cx))
            .size_full()
            .children(self.way_back(cx).map(|row| {
                row.flex_shrink_0()
                    .px(Space::Lg)
                    .border_b_1()
                    .border_color(gpui_kit::component::ActiveTheme::theme(cx).border)
            }))
            .child(div().flex_1().min_h_0().child(self.tab.view().clone()))
    }
}

fn close(id: &'static str) -> Button {
    Button::icon(id, IconName::Close, text("settings.close"))
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

/// C: the whole modal. One row on top for its title, the way back, its close; the sections and
/// the page under it.
impl Render for SettingsSpace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The kit draws one backdrop, under every dialog: a form over this modal would leave it
        // bright. Dimmed here while the focus is in what is over it.
        let covered = !self.focus.contains_focused(window, cx);
        let scrim = gpui_kit::component::ActiveTheme::theme(&**cx).overlay;
        let title = Label::new(text("place.settings"))
            .id("settings-title")
            .font_weight(FontWeight::SEMIBOLD);
        div()
            .id("settings-modal")
            .key_context(WORKSPACE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|space, _: &SettingsBack, _, cx| space.back(cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(ControlSize::Lg.height())
                    .my(Space::Xs)
                    .pr(Space::Sm)
                    .child(div().w(Width::Sidebar).flex_shrink_0().px(Space::Md).child(title))
                    .child(div().flex_1().min_w_0().px(Space::Lg).children(self.way_back(cx)))
                    .child(close("settings-close").on_click(|_, window, cx| close_dialog(window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .pr(Space::Xs)
                    .pb(Space::Xs)
                    .child(
                        div()
                            .w(Width::Sidebar)
                            .flex_shrink_0()
                            .child(sections_list(Some(self.tab.page().section()), &self.open)),
                    )
                    .child(
                        Island::new("settings-page", self.tab.name(self.settings.read(cx), cx))
                            .flex_1()
                            .h_full()
                            .child(self.tab.view().clone()),
                    ),
            )
            .when(covered, |modal| {
                modal.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(gargouille_ui::tokens::Radius::Xl.get(cx))
                        .bg(scrim),
                )
            })
    }
}
