//! MOCKUP: round 3, the settings as a settings window (E): a title bar, a search over the tree of
//! the sections, their connections and agents, and the page beside it.

use std::ops::Range;

use gargouille_ui::theme::ActiveSurfaces as _;
use gargouille_ui::tokens::{
    ActiveDensity as _, ControlSize, Radius, Row as RowHeight, Space, Typography, TypographyExt as _, Width,
};
use gargouille_ui::{
    Button, ButtonVariant, Icon, IconName, IconSize, IconTone, Input, InputEvent, InputState, Label, close_dialog,
};
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::input::{MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, FontWeight, Global, HighlightStyle, KeyDownEvent, Role,
    SharedString, StyledText, Subscription, TestSupportExt as _, Window, div,
};

use super::{OpenPage, Settings, SettingsTab, section_name};
use crate::common::actions::WORKSPACE;
use crate::open_tabs::{Section, SettingsPage};
use crate::text;

/// The page last shown, shown again when the settings open.
pub(crate) struct LastPage(pub(crate) SettingsPage);
impl Global for LastPage {}

/// The setting the search is on, by its row's id: tinted in its page.
#[derive(Default)]
pub(super) struct Found(Option<&'static str>);
impl Global for Found {}

/// Whether the search is on the row `id`.
pub(super) fn is_found(id: &str, cx: &App) -> bool {
    cx.try_global::<Found>().is_some_and(|found| found.0 == Some(id))
}

/// Where a setting is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    In(Section),
    EachAgent,
    EachConnection,
}

/// A setting the search finds: where it is, its title, what else it is looked for by, its row.
struct Setting(Home, &'static str, &'static str, &'static str);

const INDEX: &[Setting] = &[
    Setting(
        Home::EachConnection,
        "settings.default_views",
        "tabs lists",
        "views-section",
    ),
    Setting(
        Home::In(Section::Providers),
        "settings.providers.model",
        "llm briefs suggestions",
        "own-section",
    ),
    Setting(
        Home::EachAgent,
        "settings.agent.access",
        "sign-in provider model key",
        "access-section",
    ),
    Setting(
        Home::EachAgent,
        "settings.agent.start.command",
        "program path",
        "command",
    ),
    Setting(
        Home::EachAgent,
        "settings.agent.start.arguments",
        "flags options",
        "arguments",
    ),
    Setting(
        Home::EachAgent,
        "settings.agent.start.variables",
        "env secret proxy",
        "variables",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.theme",
        "dark light colours colors",
        "appearance-theme",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.text_size",
        "font size zoom",
        "appearance-text-size",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.density",
        "compact comfortable rows",
        "appearance-density",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.code_font",
        "monospace family",
        "appearance-code-font",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.discussion_order",
        "newest oldest comments",
        "appearance-discussion-order",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.language",
        "locale translation",
        "appearance-language",
    ),
    Setting(
        Home::In(Section::Appearance),
        "settings.appearance.motion",
        "animation",
        "appearance-motion",
    ),
    Setting(
        Home::In(Section::Notifications),
        "settings.notifications.keep_running",
        "background quit",
        "keep-running",
    ),
    Setting(
        Home::In(Section::Notifications),
        "settings.notifications.open_at_login",
        "start startup boot",
        "open-at-login",
    ),
    Setting(
        Home::In(Section::Notifications),
        "settings.notifications.tray",
        "icon",
        "tray",
    ),
    Setting(
        Home::In(Section::Notifications),
        "settings.notifications.pause",
        "do not disturb",
        "pause",
    ),
];

/// Where `query` is in `text`, whatever the case.
fn at(text: &str, query: &str) -> Option<Range<usize>> {
    let start = text.to_lowercase().find(query)?;
    Some(start..start + query.len()).filter(|range| text.is_char_boundary(range.start) && range.end <= text.len())
}

/// A row of the tree.
struct Row {
    page: SettingsPage,
    /// The setting of `page` it is, when the search found one.
    setting: Option<&'static Setting>,
    name: SharedString,
    depth: usize,
    /// It holds others: whether they show.
    open: Option<bool>,
    /// What is wrong with the connection, or with one folded in it.
    problem: Option<SharedString>,
    /// An agent not installed.
    quiet: bool,
}

impl Row {
    fn id(&self) -> String {
        match (&self.page, self.setting) {
            (page, Some(setting)) => format!("settings-found-{}-{}", page_id(page), setting.3),
            (SettingsPage::Section(section), None) => format!("settings-section-{}", section.id()),
            (page, None) => format!("settings-tree-{}", page_id(page)),
        }
    }
}

fn page_id(page: &SettingsPage) -> String {
    match page {
        SettingsPage::Section(section) => section.id().to_owned(),
        SettingsPage::Agent(id) => format!("agent-{id}"),
        SettingsPage::Connection(id) => format!("connection-{id}"),
    }
}

/// The settings' window.
pub(crate) struct SettingsWindow {
    settings: Entity<Settings>,
    tab: SettingsTab,
    open: OpenPage,
    pub(crate) focus: FocusHandle,
    pub(crate) search: Entity<InputState>,
    tree: FocusHandle,
    /// The sections folded: none at first.
    folded: Vec<Section>,
    found: Option<&'static Setting>,
    _searched: Subscription,
}

impl SettingsWindow {
    pub(crate) fn new(
        settings: Entity<Settings>,
        page: SettingsPage,
        open: OpenPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.set_global(LastPage(page.clone()));
        cx.set_global(Found::default());
        // The tree shows how each connection is, whichever page is first.
        settings.update(cx, |settings, cx| {
            settings.shown(&SettingsPage::Section(Section::Connections), cx);
        });
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(text("settings.search"))
                .clean_on_escape()
        });
        Self {
            tab: SettingsTab::new(&settings, page, open.clone(), window, cx),
            settings,
            open,
            focus: cx.focus_handle(),
            tree: cx.focus_handle(),
            folded: Vec::new(),
            found: None,
            _searched: cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.searched(window, cx);
                }
            }),
            search,
        }
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// Shows `page`, from its row in a page or in the tree; its section unfolds.
    pub(crate) fn go(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        self.show(page, None, window, cx);
    }

    fn show(
        &mut self,
        page: SettingsPage,
        found: Option<&'static Setting>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.folded.retain(|section| *section != page.section());
        self.found = found;
        cx.set_global(Found(found.map(|setting| setting.3)));
        cx.set_global(LastPage(page.clone()));
        self.tab.go(&self.settings, page, self.open.clone(), window, cx);
        cx.notify();
    }

    /// The words searched changed: on the setting whose title has them, else the first found.
    fn searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let rows = self.rows(cx);
        let best = rows
            .iter()
            .find(|row| row.setting.is_some() && at(&row.name, &query).is_some())
            .or_else(|| rows.iter().find(|row| at(&row.name, &query).is_some()))
            .or_else(|| rows.iter().find(|row| row.setting.is_some()));
        match best.filter(|_| !query.is_empty()) {
            Some(row) => {
                let (page, setting) = (row.page.clone(), row.setting);
                self.show(page, setting, window, cx);
            }
            None => {
                self.found = None;
                cx.set_global(Found::default());
                cx.notify();
            }
        }
    }

    fn fold(&mut self, section: Section, fold: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fold {
            // What is folded away gives its place to its section, as in the file tree.
            if self.tab.page().section() == section {
                self.show(SettingsPage::Section(section), None, window, cx);
            }
            self.folded.push(section);
        } else {
            self.folded.retain(|folded| *folded != section);
        }
        cx.notify();
    }

    /// The rows shown: the whole tree, or what the search found with what holds it.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let settings = self.settings.read(cx);
        let agents = settings.agents.read(cx);
        let query = self.query(cx);
        let all = query.is_empty();
        let mut rows = Vec::new();
        for section in Section::ALL {
            let children: Vec<(SettingsPage, Option<SharedString>, bool)> = match section {
                Section::Connections => settings
                    .connections()
                    .iter()
                    .map(|connection| {
                        let id = connection.id.clone();
                        (SettingsPage::Connection(id.clone()), settings.problem(&id, cx), false)
                    })
                    .collect(),
                Section::Agents => agents
                    .all()
                    .iter()
                    .map(|agent| {
                        (
                            SettingsPage::Agent(agent.id.clone()),
                            None,
                            !agents.installed(&agent.id),
                        )
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let home = match section {
                Section::Connections => Some(Home::EachConnection),
                Section::Agents => Some(Home::EachAgent),
                _ => None,
            };
            let found = |home: Home, page: &SettingsPage, depth: usize| -> Vec<Row> {
                INDEX
                    .iter()
                    .filter(|setting| !all && setting.0 == home)
                    .filter(|setting| at(&text(setting.1), &query).is_some() || setting.2.contains(query.as_str()))
                    .map(|setting| Row {
                        page: page.clone(),
                        setting: Some(setting),
                        name: text(setting.1),
                        depth,
                        open: None,
                        problem: None,
                        quiet: false,
                    })
                    .collect()
            };
            let page = SettingsPage::Section(section);
            let mut inside = found(Home::In(section), &page, 1);
            let folded = all && self.folded.contains(&section);
            let mut hidden = None;
            for (child, problem, quiet) in children {
                let name = settings.page_name(&child, cx);
                let settings_in = home.map_or_else(Vec::new, |home| found(home, &child, 2));
                if folded {
                    hidden = hidden.or(problem);
                } else if all || at(&name, &query).is_some() || !settings_in.is_empty() {
                    inside.push(Row {
                        page: child,
                        setting: None,
                        name,
                        depth: 1,
                        open: (!settings_in.is_empty()).then_some(true),
                        problem,
                        quiet,
                    });
                    inside.extend(settings_in);
                }
            }
            let name = section_name(section);
            if all || at(&name, &query).is_some() || !inside.is_empty() {
                rows.push(Row {
                    page,
                    setting: None,
                    name,
                    depth: 0,
                    open: if folded {
                        Some(false)
                    } else {
                        (!inside.is_empty()).then_some(true)
                    },
                    problem: hidden,
                    quiet: false,
                });
                rows.append(&mut inside);
            }
        }
        rows
    }

    fn is_current(&self, row: &Row) -> bool {
        row.page == *self.tab.page() && row.setting.map(|setting| setting.3) == self.found.map(|setting| setting.3)
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let now = rows.iter().position(|row| self.is_current(row));
        let to = match now {
            Some(now) => now.saturating_add_signed(by).min(rows.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(row) = rows.get(to) {
            self.show(row.page.clone(), row.setting, window, cx);
        }
    }

    /// The keys of a tree: the arrows, Home and End; the page follows.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let page = self.tab.page().clone();
        let section = page.section();
        let on_section = page == SettingsPage::Section(section) && self.found.is_none();
        let folded = self.folded.contains(&section);
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, window, cx),
            "down" => self.step(1, window, cx),
            "home" => self.step(isize::MIN, window, cx),
            "end" => self.step(isize::MAX, window, cx),
            "right" if on_section && folded => self.fold(section, false, window, cx),
            "right" if on_section && matches!(section, Section::Connections | Section::Agents) => {
                self.step(1, window, cx);
            }
            "left" if on_section && !folded => self.fold(section, true, window, cx),
            "left" if !on_section => self.show(SettingsPage::Section(section), None, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, row: Row, query: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.is_current(&row);
        let theme = gpui_kit::component::ActiveTheme::theme(&**cx);
        let (fg, muted, active, hover, accent) = (
            theme.foreground,
            theme.muted_foreground,
            theme.list_active,
            theme.list_hover,
            theme.link,
        );
        let ring = current && self.tree.is_focused(window) && window.last_input_was_keyboard();
        let id = row.id();
        let matched = (!query.is_empty()).then(|| at(&row.name, query)).flatten();
        let name = StyledText::new(row.name.clone()).with_highlights(matched.map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(accent),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..HighlightStyle::default()
                },
            )
        }));
        let section = row.page.section();
        let searching = !query.is_empty();
        let arrow = div()
            .id(format!("{id}-arrow"))
            .test_support()
            .size(Space::Lg)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when_some(row.open, |slot, open| {
                slot.child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(IconSize::Sm)
                    .tone(IconTone::Muted),
                )
                .when(!searching, |slot| {
                    slot.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.fold(section, open, window, cx);
                    }))
                })
            });
        let (page, setting) = (row.page.clone(), row.setting);
        let element = div()
            .id(id.clone())
            .test_support()
            .role(Role::TreeItem)
            .aria_label(row.name.clone())
            .aria_level(row.depth + 1)
            .aria_selected(current)
            .when_some(row.open, |row, open| row.aria_expanded(open))
            .h(cx.density().row_height(RowHeight::OneLine))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .pl(Space::Lg.times(row.depth as f32) + Space::Xs.rems())
            .pr(Space::Sm)
            .rounded(Radius::Md.get(cx))
            .text_color(if row.quiet && !current { muted } else { fg })
            .when(row.depth == 0, |row| row.font_weight(FontWeight::MEDIUM))
            .map(|row| {
                if current {
                    row.bg(active)
                } else {
                    row.hover(move |row| row.bg(hover))
                }
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.tree, cx);
                this.show(page.clone(), setting, window, cx);
            }))
            .child(arrow)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(row.problem.map(|problem| {
                Icon::new(IconName::CircleAlert)
                    .size(IconSize::Sm)
                    .tone(IconTone::Danger)
                    .label(format!("{id}-problem"), problem)
            }));
        if ring {
            element.focus_ring_style(window, cx).into_any_element()
        } else {
            element.into_any_element()
        }
    }

    /// The title bar: its name in the middle, its cross at the end.
    fn title_bar(&self, cx: &App) -> AnyElement {
        let border = gpui_kit::component::ActiveTheme::theme(cx).border;
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .h(Space::Sm.times(5.))
            .px(Space::Sm)
            .bg(cx.surfaces().canvas)
            // The dialog clips to a square: the bar rounds its own corners.
            .rounded_t(Radius::Xl.get(cx))
            .border_b_1()
            .border_color(border)
            .child(div().flex_1())
            .child(
                Label::new(text("place.settings"))
                    .id("settings-title")
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div().flex_1().flex().justify_end().child(
                    Button::icon("settings-close", IconName::Close, text("settings.close"))
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(|_, window, cx| close_dialog(window, cx)),
                ),
            )
            .into_any_element()
    }

    /// The search, then the tree.
    fn list(&self, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.query(cx);
        let rows = self.rows(cx);
        let none = rows.is_empty();
        let rows: Vec<AnyElement> = rows.into_iter().map(|row| self.row(row, &query, window, cx)).collect();
        div()
            .w(if narrow { Width::Sidebar } else { Width::Dock })
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(gpui_kit::component::ActiveTheme::theme(&**cx).border)
            .child(
                div()
                    .flex_shrink_0()
                    .px(Space::Md)
                    .pt(Space::Md)
                    .pb(Space::Sm)
                    .on_action(cx.listener(|this, _: &MoveDown, window, cx| this.step(1, window, cx)))
                    .on_action(cx.listener(|this, _: &MoveUp, window, cx| this.step(-1, window, cx)))
                    .child(
                        Input::new("settings-search", &self.search, text("settings.search"))
                            .role(Role::SearchInput)
                            .leading_icon(IconName::Search)
                            .cleanable(true),
                    ),
            )
            .child(
                div()
                    .id("settings-tree")
                    .test_support()
                    .role(Role::Tree)
                    .aria_label(text("place.settings"))
                    .track_focus(&self.tree.clone().tab_stop(true))
                    .on_key_down(cx.listener(Self::key))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(Space::Md)
                    .pb(Space::Sm)
                    .flex()
                    .flex_col()
                    .children(rows)
                    .when(none, |tree| {
                        let said = rust_i18n::t!("settings.search.none", query = self.search.read(cx).value());
                        tree.child(
                            div()
                                .px(Space::Sm)
                                .child(Label::secondary(said.into_owned()).id("settings-search-none")),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covered = !self.focus.contains_focused(window, cx);
        let scrim = gpui_kit::component::ActiveTheme::theme(&**cx).overlay;
        let narrow = window.viewport_size().width < Width::Sidebar.times(5.).to_pixels(window.rem_size());
        let name = self.tab.name(self.settings.read(cx), cx);
        div()
            .id("settings-modal")
            .key_context(WORKSPACE)
            .track_focus(&self.focus)
            // Escape: the search first, wherever the focus is.
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.query(cx).is_empty() {
                    cx.propagate();
                } else {
                    this.search.update(cx, |search, cx| search.set_value("", window, cx));
                    this.searched(window, cx);
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.title_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.list(narrow, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(
                                // In line with the search field.
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .mt(Space::Md)
                                    .h(cx.density().size().height())
                                    .px(Space::Xl)
                                    .child(
                                        Label::new(name)
                                            .id("settings-page-name")
                                            .typography(Typography::Lg)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .child(div().flex_1().min_h_0().child(self.tab.view().clone())),
                    ),
            )
            .when(covered, |modal| {
                modal.child(div().absolute().inset_0().rounded(Radius::Xl.get(cx)).bg(scrim))
            })
    }
}
