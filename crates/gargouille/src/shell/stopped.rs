//! The frame when the engine could not start: why, and the Settings place, which may fix it.

use gargouille_ui::{AppFrame, Button, ButtonVariant, DocumentHead, Empty, IconName, Island, TabBar, TabVariant};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, Role, SharedString, Subscription, TestSupportExt as _, Window, div};

use super::tabs::{CenterFocus, Tabs};
use super::{SettingsCarry, SidePanelCollapsed, WindowChrome, rail, settings_entry, settings_panel};
use crate::common::actions::OpenSettings;
use crate::open_tabs::{Section, SettingsPage};
use crate::settings::{OpenPage, Settings, SettingsTab};
use crate::text;

/// The frame of an engine that could not start: why, in the centre, until a settings page opens
/// there; the Settings place in the rail.
pub struct Stopped {
    error: SharedString,
    settings: Entity<Settings>,
    /// The title bar, the window's.
    chrome: Entity<WindowChrome>,
    /// The Settings place is shown: its sections in the list.
    showing: bool,
    tabs: Tabs<SettingsTab>,
    /// The pages of the tabs it was brought, to say which closed.
    brought: Vec<SettingsPage>,
    /// Where the focus goes once the last tab closes: the Settings action.
    focus: CenterFocus,
    _changes: [Subscription; 2],
}

impl std::fmt::Debug for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stopped")
            .field("error", &self.error)
            .field("showing", &self.showing)
            .finish_non_exhaustive()
    }
}

impl Stopped {
    /// The frame saying `error`, with `settings` and the settings' tabs `carry` brings, in
    /// the window of `chrome`.
    pub fn new(
        error: SharedString,
        settings: Entity<Settings>,
        carry: SettingsCarry,
        chrome: Entity<WindowChrome>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A connection removed takes its tab with it, as in a running frame.
        let followed = cx.observe_in(&settings, window, |frame, settings, window, cx| {
            let gone = settings
                .read(cx)
                .gone(frame.tabs.iter().map(|tab| Some(tab.page())), cx);
            frame.focus.close(&mut frame.tabs, window, cx, |tabs| {
                gone.into_iter().rev().filter_map(|index| tabs.close(index)).count() > 0
            });
            cx.notify();
        });
        let titled = cx.observe(&chrome, |_, _, cx| cx.notify());
        let mut tabs = Tabs::default();
        let active = carry.active;
        // Restarted without ever running: what closed before stays closed.
        let brought = carry
            .tabs
            .iter()
            .map(|tab| tab.page().clone())
            .chain(carry.closed)
            .collect();
        for tab in carry.tabs {
            tabs.push(tab);
        }
        if let Some(active) = active {
            tabs.activate(active);
        }
        Self {
            error,
            settings,
            chrome,
            showing: carry.showing,
            tabs,
            brought,
            focus: CenterFocus::new(cx),
            _changes: [followed, titled],
        }
    }

    /// Takes the settings' tabs, to carry them to the next frame.
    pub fn take_settings(&mut self) -> SettingsCarry {
        let (tabs, active) = std::mem::take(&mut self.tabs).into_parts();
        let closed = std::mem::take(&mut self.brought)
            .into_iter()
            .filter(|page| tabs.iter().all(|tab| tab.page() != page))
            .collect();
        SettingsCarry {
            showing: self.showing,
            tabs,
            active,
            closed,
        }
    }

    /// What opens a settings page, from a page or the side panel.
    fn opener(&self, cx: &App) -> OpenPage {
        self.settings.read(cx).opener()
    }

    /// Opens settings page `page` in a tab, or brings its tab forward when it is open.
    pub fn open_page(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.find(|tab| *tab.page() == page) {
            self.tabs.activate(index);
        } else {
            let open = self.opener(cx);
            let tab = SettingsTab::new(&self.settings, page, open, window, cx);
            self.tabs.push(tab);
        }
        cx.notify();
    }

    /// Whether the Settings place is shown: its sections in the side panel.
    #[must_use]
    pub fn showing(&self) -> bool {
        self.showing
    }

    /// Shows the Settings place; the Connections open in a tab when no settings page is.
    pub fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing = true;
        if self.tabs.is_empty() {
            self.open_page(SettingsPage::Section(Section::Connections), window, cx);
        }
        cx.notify();
    }

    /// Closes the tab at `index`.
    pub fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus
            .close(&mut self.tabs, window, cx, |tabs| tabs.close(index).is_some());
        cx.notify();
    }

    fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.tabs.active() {
            Some(tab) => tab.view().clone().into_any_element(),
            None => Empty::new("engine-failed", IconName::CircleAlert, text("engine.failed"))
                .description(self.error.clone())
                .action(
                    Button::new("engine-failed-settings", text("place.settings"))
                        .variant(ButtonVariant::Primary)
                        .track_focus(&self.focus.action)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
                )
                .into_any_element(),
        };
        let mut island = Island::new("document", text("engine.failed")).size_full();
        if !self.tabs.is_empty() {
            let settings = self.settings.read(cx);
            let mut bar = TabBar::new("tabs", text("tabs.label"))
                .variant(TabVariant::Editor)
                .selected(self.tabs.active_index().unwrap_or_default())
                .on_select(cx.listener(|frame, index: &usize, _, cx| {
                    frame.tabs.activate(*index);
                    cx.notify();
                }));
            for (index, tab) in self.tabs.iter().enumerate() {
                let close = rust_i18n::t!("tabs.close", tab = tab.name(settings, cx)).into_owned();
                let on_close = cx.listener(move |frame, _: &ClickEvent, window, cx| frame.close(index, window, cx));
                bar = bar.tab(tab.tab(settings, cx).on_close(close, on_close));
            }
            island = island.child(DocumentHead::new("head", bar));
        }
        div()
            .id("center")
            .test_support()
            .track_focus(&self.focus.center)
            .role(Role::Main)
            .aria_label(text("engine.failed"))
            .size_full()
            .child(island.child(div().flex_1().min_h_0().flex().child(content)))
    }
}

impl Render for Stopped {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = AppFrame::new("window")
            .label(text("app.name"))
            .rail(rail().bottom(settings_entry(self.showing && !SidePanelCollapsed::get(cx))));
        let frame = frame.title_bar(self.chrome.read(cx).title_bar());
        let frame = if self.showing && !SidePanelCollapsed::get(cx) {
            let active = self.tabs.active().map(|tab| tab.page().section());
            frame.left(settings_panel(active, &self.opener(cx)))
        } else {
            frame
        };
        frame.center(self.render_center(cx))
    }
}
