//! Mockups, round 6 (#116): settings in frame H, before the app builds them (#178).
//!
//! Settings is a place of the rail (frame B, chosen over one Settings tab holding its own list of
//! sections): its side panel lists the sections, each opening its own tab, and what a section
//! opens (a connection, an agent) gets a tab too, the head saying where it comes from. A page is
//! quiet: titled sections with a rule hold rows on one muted surface, each row with one action; a
//! form is a dialog.
//!
//! Connections (the list, adding one, one connection and its feeds, adding a feed), AI providers
//! (#40: the list, adding one with a test per API form, none at all), agents (#258: how each
//! reaches its model, one agent's page, an ACP 1 agent, signing in in a terminal). Built from the
//! catalogue only; what it lacks is drawn by hand here and listed in the PR.

use gargouille_model::{ItemState, ItemType, SourceIdentity};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Window, div};

use super::Story;
use super::fake::{column, tool};
use super::frame::{frame, panel};
use crate::samples;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, ChoiceCard, Collapsible, DescriptionList, Dialog, DocumentHead, DropdownMenu, Field,
    IconName, IndexPath, Input, InputState, Island, Item, ItemGroup, ItemMark, ItemSize, Label, Menu, MenuItem,
    RadioGroup, SearchableVec, Select, SelectState, SidePanel, SidebarItem, SourceMark, Tab, TabBar, TabVariant,
    Toggle, ToggleGroup,
};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: super::frame::window_size(),
        render,
    };
    vec![
        story("settings-connections", connections),
        story("settings-first-connection", first_connection),
        story("settings-connection-tested", connection_tested),
        story("settings-connection-public", connection_public),
        story("settings-connection", connection),
        story("settings-feed-add", feed_add),
        story("settings-providers", providers_frame),
        story("settings-providers-empty", providers_empty),
        story("settings-provider-add", provider_add),
        story("settings-agents", agents),
        story("settings-agent-claude", agent_claude),
        story("settings-agent-opencode", agent_opencode),
        story("settings-agent-sign-in", agent_sign_in),
    ]
}

/// An element id made of two names, for ids built in a loop or by a helper.
fn eid(a: &str, b: &str) -> ElementId {
    ElementId::Name(format!("{a}-{b}").into())
}

/// The settings sections.
const SECTIONS: [(&str, IconName, &str); 5] = [
    ("connections", IconName::Plug, "Connections"),
    ("providers", IconName::Brain, "AI providers"),
    ("agents", IconName::Bot, "Agents"),
    ("appearance", IconName::Palette, "Appearance"),
    ("notifications", IconName::Bell, "Notifications"),
];

// The frame.

/// The open tabs, as in every place, then `last`, selected.
fn tabs(last: Tab, others: bool) -> TabBar {
    let bar = TabBar::new("tabs").variant(TabVariant::Editor);
    let bar = if others {
        bar.tab(
            Tab::new("acme/infra!88")
                .leading(|_, _| {
                    ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB).into_any_element()
                })
                .on_close("Close acme/infra!88", |_, _, _| {}),
        )
        .tab(
            Tab::new("KEY-1288")
                .leading(|_, _| ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA).into_any_element())
                .on_close("Close KEY-1288", |_, _, _| {}),
        )
        .tab(
            Tab::new("Cache for the reader")
                .icon(IconName::Bot)
                .on_close("Close the session", |_, _, _| {}),
        )
        .tab(last)
        .selected(3)
    } else {
        bar.tab(last).selected(0)
    };
    bar.trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// The tab of a section, as its row in the side panel shows it.
fn section_tab(section: &str) -> Tab {
    let (_, icon, name) = SECTIONS
        .iter()
        .find(|(id, ..)| *id == section)
        .copied()
        .unwrap_or(SECTIONS[0]);
    Tab::new(name)
        .icon(icon)
        .on_close(format!("Close {name}"), |_, _, _| {})
}

/// The head of the centre: the tabs, then, for a page a section opened, where it comes from. A
/// section's own page says nothing more: its tab and the side panel already do.
fn head(tabs: TabBar, parts: &[&'static str]) -> DocumentHead {
    let head = DocumentHead::new("head", tabs);
    if parts.len() < 2 {
        return head;
    }
    parts.iter().enumerate().fold(head, |head, (index, part)| {
        let icon = if index == 0 {
            SECTIONS
                .iter()
                .find(|(_, _, name)| name == part)
                .map_or(IconName::Settings, |(_, icon, _)| *icon)
        } else {
            IconName::ChevronRight
        };
        head.part(Icon::new(icon), *part)
    })
}

/// The Settings place's side panel: its sections, the one of the active tab highlighted.
fn sections_panel(selected: &str) -> SidePanel {
    let list = SECTIONS.iter().fold(column().p(Space::Xs), |list, (id, icon, name)| {
        list.child(
            SidebarItem::new(*id, *name)
                .icon(*icon)
                .active(*id == selected)
                .on_click(|_, _, _| {}),
        )
    });
    SidePanel::new("sections", "Settings")
        .header(panel("sections-header", "Settings", None, &[], false))
        .child(list)
}

/// A page of settings: its sections one under the other, at reading width.
fn page(sections: impl IntoIterator<Item = Div>) -> Div {
    column().flex_1().h_full().overflow_hidden().child(
        column()
            .w_full()
            .max_w(Width::Reading)
            .px(Space::Xl)
            .py(Space::Lg)
            .gap(Space::Xl)
            .children(sections),
    )
}

/// A titled part of a page: its name and a rule, then its body. Drawn by hand: the catalogue has
/// no form section (shadcn's field set legend) yet.
fn section(id: &'static str, title: &'static str, body: impl IntoElement, cx: &App) -> Div {
    column()
        .gap(Space::Sm)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(Label::secondary(title).id(eid(id, "title")))
                .child(div().flex_1().h_px().bg(cx.theme().border)),
        )
        .child(body)
}

/// Rows on one muted surface, as an IDE groups the rows of a settings page.
fn surface(rows: ItemGroup, cx: &App) -> Div {
    div()
        .rounded(Radius::Lg.get(cx))
        .bg(cx.theme().muted)
        .p(Space::Xxs)
        .child(rows)
}

/// A quiet fact at the end of a row: "Read only".
fn note(id: ElementId, text: &'static str) -> Label {
    Label::secondary(text).id(id)
}

/// The Settings place: its sections in the side panel, `tab` open after the others (or alone),
/// its page in the centre. `parts` say where the page is: its section, then what it opened.
fn frame_b(tab: Tab, others: bool, parts: &[&'static str], page: Div) -> AnyElement {
    let selected = SECTIONS
        .iter()
        .find(|(_, _, name)| parts.first() == Some(name))
        .map_or("connections", |(id, ..)| *id);
    let center = Island::new("settings", "Settings")
        .size_full()
        .child(head(tabs(tab, others), parts))
        .child(div().flex().flex_1().min_h_0().child(page));
    frame(
        "settings",
        Some(sections_panel(selected).into_any_element()),
        center,
        None,
    )
}

/// The frame dimmed, a dialog over it.
fn with_dialog(frame: AnyElement, dialog: AnyElement, cx: &App) -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(frame)
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(cx.theme().overlay)
                .flex()
                .justify_center()
                .pt(Space::Xxl)
                .child(dialog),
        )
        .into_any_element()
}

// Connections.

/// A connection as the list shows it.
struct Connection {
    id: &'static str,
    source: SourceIdentity,
    host: &'static str,
    about: &'static str,
    access: &'static str,
    problem: Option<&'static str>,
}

fn sample_connections() -> Vec<Connection> {
    vec![
        Connection {
            id: "github",
            source: samples::GITHUB,
            host: "github.com",
            about: "octo-dev · Notifications, Sprint board",
            access: "Can write",
            problem: None,
        },
        Connection {
            id: "gitlab",
            source: samples::GITLAB,
            host: "gitlab.example.com",
            about: "ada · To-do items, Merge requests to review",
            access: "Read only",
            problem: None,
        },
        Connection {
            id: "jira",
            source: samples::JIRA,
            host: "acme.atlassian.net",
            about: "ada@acme.example · Sprint board",
            access: "Can write",
            problem: Some("Jira refused the token on the last sync"),
        },
        Connection {
            id: "jira-public",
            source: samples::JIRA,
            host: "issues.example.org",
            about: "No account · Open bugs",
            access: "Read only",
            problem: None,
        },
    ]
}

fn connection_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Test connection"))
        .item(MenuItem::new("Replace token…"))
        .item(MenuItem::new("Add a feed…"))
        .separator()
        .item(MenuItem::new("Remove…"))
}

/// The connections: kind, host, account and feeds, what it can do; a problem in its place.
fn connection_rows(cx: &App) -> ItemGroup {
    let danger = cx.theme().danger;
    sample_connections()
        .into_iter()
        .fold(ItemGroup::new("connections", "Connections"), |group, connection| {
            let id = connection.id;
            let item = Item::new(id)
                .size(ItemSize::Sm)
                .media(SourceMark::new(eid(id, "mark"), connection.source))
                .title(connection.host)
                .on_click(|_, _, _| {})
                .context_menu(connection_menu);
            let item = match connection.problem {
                Some(problem) => item
                    .description_element(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .text_color(danger)
                            .child(Icon::new(IconName::CircleAlert).size_3())
                            .child(Label::new(problem).typography(Typography::Sm).text_color(danger)),
                    )
                    .action(Button::new(eid(id, "fix"), "Replace token…").size(ControlSize::Sm)),
                None => item
                    .description(connection.about)
                    .action(note(eid(id, "access"), connection.access)),
            };
            group.item(item.action(Icon::new(IconName::ChevronRight)))
        })
}

fn add_connection_button() -> Button {
    Button::new("add-connection", "Add a connection…").leading_icon(IconName::Plus)
}

fn connections_page(cx: &App) -> Div {
    page([section(
        "connections-section",
        "Connections",
        column()
            .gap(Space::Md)
            .child(surface(connection_rows(cx), cx))
            .child(div().flex().child(add_connection_button())),
        cx,
    )])
}

/// The connections, in their section's tab beside the other open tabs.
fn connections(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(section_tab("connections"), true, &["Connections"], connections_page(cx))
}

/// The states of adding a connection that the stories draw.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Adding {
    /// GitHub, gh being signed in to its host: its login offered first.
    GhLogin,
    /// GitLab, glab not signed in: a token pasted and tested; it only reads.
    Tested,
    /// Jira, public: no account at all.
    PublicJira,
}

/// The fields of a new connection: its kind, its address, how Gargouille signs in; its name
/// under "Advanced", made from the address.
fn new_connection(window: &mut Window, cx: &mut App, adding: Adding) -> AnyElement {
    let (kind, url, name) = match adding {
        Adding::GhLogin => (0, "https://github.com", "github"),
        Adding::Tested => (1, "https://gitlab.example.com", "gitlab-example"),
        Adding::PublicJira => (2, "https://issues.example.org", "issues-example"),
    };
    let key = adding as usize;
    let url = window.use_keyed_state(("add-url", key), cx, move |window, cx| {
        InputState::new(window, cx).default_value(url)
    });
    let name = window.use_keyed_state(("add-name", key), cx, move |window, cx| {
        InputState::new(window, cx).default_value(name)
    });
    let token = window.use_keyed_state(("add-token", key), cx, |window, cx| {
        InputState::new(window, cx)
            .masked(true)
            .default_value("glpat-xxxxxxxxxxxxxxxxxxxx")
    });
    let kinds = ["GitHub", "GitLab", "Jira"].iter().enumerate().fold(
        ToggleGroup::new("add-kind", "Kind")
            .single(true)
            .segmented(true)
            .outline(true),
        |group, (index, label)| group.child(Toggle::new(("add-kind", index), *label).checked(index == kind)),
    );
    let sign_in = match adding {
        Adding::GhLogin => Field::new("add-auth", "Sign in")
            .description("The token is read once from gh, then kept in the system keychain.")
            .control(
                RadioGroup::new("add-auth-choice", "Sign in")
                    .option("Use your gh login (octo-dev)")
                    .option("Paste a token")
                    .selected(Some(0)),
            ),
        Adding::Tested => Field::new("add-auth", "Token")
            .description("Kept in the system keychain. api to act, read_api to read only.")
            .control(Input::new("add-token-input", &token, "Token")),
        Adding::PublicJira => Field::new("add-auth", "Sign in")
            .description("Without an account, Gargouille reads public data and cannot act.")
            .control(
                RadioGroup::new("add-auth-choice", "Sign in")
                    .option("Paste a token")
                    .option("No account")
                    .selected(Some(1)),
            ),
    };
    let success = cx.theme().success;
    let test = div()
        .flex()
        .items_center()
        .gap(Space::Md)
        .child(Button::new("add-test", "Test connection").size(ControlSize::Sm))
        .children((adding == Adding::Tested).then(|| {
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Icon::new(IconName::CircleCheck).size_4().text_color(success))
                .child(Label::new("Signed in as ada · read only").typography(Typography::Sm))
        }));
    column()
        .gap(Space::Lg)
        .child(Field::new("add-kind-field", "Kind").control(kinds))
        .child(Field::new("add-url-field", "Address").control(Input::new("add-url-input", &url, "Address")))
        .child(sign_in)
        .child(test)
        .child(
            Collapsible::new("add-advanced", "Advanced").content(
                Field::new("add-name-field", "Name")
                    .description("Names it in sources.toml and the keychain.")
                    .control(Input::new("add-name-input", &name, "Name")),
            ),
        )
        .into_any_element()
}

fn add_dialog(window: &mut Window, cx: &mut App, adding: Adding) -> AnyElement {
    Dialog::new("Add a connection")
        .body(move |window, cx| new_connection(window, cx, adding))
        .action("Cancel", false, |_, _, _| {})
        .action("Add", true, |_, _, _| {})
        .preview(window, cx)
}

/// The first connection: an empty inbox's "Add a connection" switches to Settings, its
/// Connections tab open with the dialog over it.
fn first_connection(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = page([section(
        "connections-section",
        "Connections",
        column()
            .gap(Space::Md)
            .child(Label::secondary("No connections yet.").id("connections-none"))
            .child(div().flex().child(add_connection_button())),
        cx,
    )]);
    let frame = frame_b(section_tab("connections"), false, &["Connections"], page);
    let dialog = add_dialog(window, cx, Adding::GhLogin);
    with_dialog(frame, dialog, cx)
}

fn connection_tested(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = connections(window, cx);
    let dialog = add_dialog(window, cx, Adding::Tested);
    with_dialog(frame, dialog, cx)
}

fn connection_public(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = connections(window, cx);
    let dialog = add_dialog(window, cx, Adding::PublicJira);
    with_dialog(frame, dialog, cx)
}

fn feed_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Edit…"))
        .separator()
        .item(MenuItem::new("Remove"))
}

/// One connection: its account, then its feeds.
fn connection_page(cx: &App) -> Div {
    let account = ItemGroup::new("account", "Account").item(
        Item::new("account-row")
            .size(ItemSize::Sm)
            .media(SourceMark::new("account-mark", samples::GITHUB))
            .title("octo-dev")
            .description("github.com · from your gh login · tested 2 h ago")
            .action(note(eid("account", "access"), "Can write"))
            .action(Button::new("account-test", "Test connection").size(ControlSize::Sm))
            .action(DropdownMenu::new(
                tool("account-more", IconName::Ellipsis, "More"),
                |_, _| {
                    Menu::new()
                        .item(MenuItem::new("Replace token…"))
                        .separator()
                        .item(MenuItem::new("Remove connection…"))
                },
            )),
    );
    let feed = |id: &'static str, icon: IconName, name: &'static str, about: &'static str| {
        Item::new(id)
            .size(ItemSize::Sm)
            .media(Icon::new(icon))
            .title(name)
            .description(about)
            .action(DropdownMenu::new(
                tool("feed-more", IconName::Ellipsis, "More"),
                feed_menu,
            ))
            .on_click(|_, _, _| {})
            .context_menu(feed_menu)
    };
    let feeds = ItemGroup::new("feeds", "Feeds")
        .item(feed(
            "feed-notifications",
            IconName::Inbox,
            "Notifications",
            "Notifications of the last 14 days",
        ))
        .item(feed(
            "feed-sprint",
            IconName::LayoutDashboard,
            "Sprint board",
            "Project board acme/3, by Status",
        ));
    page([
        section("account-section", "Account", surface(account, cx), cx),
        section(
            "feeds-section",
            "Feeds",
            column().gap(Space::Md).child(surface(feeds, cx)).child(
                div()
                    .flex()
                    .child(Button::new("add-feed", "Add a feed…").leading_icon(IconName::Plus)),
            ),
            cx,
        ),
    ])
}

/// One connection, in a tab of its own, opened from the connections.
fn connection(_: &mut Window, cx: &mut App) -> AnyElement {
    let tab = Tab::new("github.com")
        .leading(|_, _| SourceMark::new("tab-mark", samples::GITHUB).into_any_element())
        .on_close("Close github.com", |_, _, _| {});
    frame_b(tab, true, &["Connections", "github.com"], connection_page(cx))
}

/// Adding a feed to a connection: what to read, its name, the kind's own options.
fn feed_add(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = connection(window, cx);
    let dialog = Dialog::new("Add a feed")
        .description("From github.com, as octo-dev.")
        .body(|window, cx| {
            let kinds = window.use_keyed_state("feed-kind", cx, |window, cx| {
                SelectState::new(
                    SearchableVec::new(vec!["Notifications", "Project board"]),
                    Some(IndexPath::default().row(1)),
                    window,
                    cx,
                )
            });
            let input = |key: &'static str, value: &'static str, window: &mut Window, cx: &mut App| {
                window.use_keyed_state(key, cx, move |window, cx| {
                    let state = InputState::new(window, cx);
                    if value.is_empty() {
                        state.placeholder("Status")
                    } else {
                        state.default_value(value)
                    }
                })
            };
            let name = input("feed-name", "Release board", window, cx);
            let owner = input("feed-owner", "acme", window, cx);
            let number = input("feed-number", "7", window, cx);
            let status = input("feed-status", "", window, cx);
            column()
                .gap(Space::Lg)
                .child(Field::new("feed-kind-field", "What to read").control(Select::new(
                    "feed-kind-select",
                    &kinds,
                    "What to read",
                )))
                .child(Field::new("feed-name-field", "Name").control(Input::new("feed-name-input", &name, "Name")))
                // Side by side, drawn by hand: the catalogue has no multi-field row yet.
                .child(
                    div()
                        .flex()
                        .gap(Space::Md)
                        .child(
                            Field::new("feed-owner-field", "Project owner")
                                .flex_1()
                                .control(Input::new("feed-owner-input", &owner, "Project owner")),
                        )
                        .child(Field::new("feed-number-field", "Number").flex_1().control(Input::new(
                            "feed-number-input",
                            &number,
                            "Project number",
                        ))),
                )
                .child(
                    Field::new("feed-status-field", "Status field")
                        .description("Optional: the board's column field.")
                        .control(Input::new("feed-status-input", &status, "Status field")),
                )
                .into_any_element()
        })
        .action("Cancel", false, |_, _, _| {})
        .action("Add feed", true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}

// AI providers.

/// A provider as the list shows it.
struct Provider {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    used_by: &'static str,
}

fn providers() -> Vec<Provider> {
    vec![
        Provider {
            id: "litellm",
            name: "Acme LiteLLM",
            about: "llm.acme.example · Anthropic API, 13 models · OpenAI API, 31 models",
            used_by: "Briefs, Claude, Codex",
        },
        Provider {
            id: "ollama",
            name: "Ollama",
            about: "localhost:11434 · OpenAI API, 4 models · no key",
            used_by: "Not used",
        },
    ]
}

fn provider_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Test connection"))
        .item(MenuItem::new("Edit…"))
        .item(MenuItem::new("Replace key…"))
        .separator()
        .item(MenuItem::new("Remove…"))
}

fn add_provider_button() -> Button {
    Button::new("add-provider", "Add a provider…").leading_icon(IconName::Plus)
}

/// Gargouille's own model calls: which provider and model write the briefs.
fn own_calls(window: &mut Window, cx: &mut App, empty: bool) -> Div {
    let model = window.use_keyed_state(("brief-model", usize::from(empty)), cx, move |window, cx| {
        SelectState::new(
            SearchableVec::new(vec![
                "Acme LiteLLM · claude-haiku-5-5",
                "Acme LiteLLM · gpt-5.4-mini",
                "Ollama · qwen3",
            ]),
            (!empty).then(IndexPath::default),
            window,
            cx,
        )
    });
    let field = Field::new("brief-model-field", "Model")
        .description("Writes the briefs, the suggested actions and the next prompts. Without one, only the rules sort the inbox.")
        .control(Select::new("brief-model-select", &model, "Model").placeholder("No provider").disabled(empty));
    column().w(Width::ListPane).child(field)
}

fn providers_page(window: &mut Window, cx: &mut App, empty: bool) -> Div {
    let list = if empty {
        column()
            .gap(Space::Md)
            .child(
                Label::secondary("No AI provider. Agents use their own sign-in; briefs and suggestions are off.")
                    .id("providers-none"),
            )
            .child(div().flex().child(add_provider_button()))
    } else {
        let rows = providers()
            .into_iter()
            .fold(ItemGroup::new("providers", "AI providers"), |group, provider| {
                let id = provider.id;
                group.item(
                    Item::new(id)
                        .size(ItemSize::Sm)
                        .media(Icon::new(IconName::Server))
                        .title(provider.name)
                        .description(provider.about)
                        .action(note(eid(id, "used"), provider.used_by))
                        .action(DropdownMenu::new(
                            tool("provider-more", IconName::Ellipsis, "More"),
                            provider_menu,
                        ))
                        .on_click(|_, _, _| {})
                        .context_menu(provider_menu),
                )
            });
        column()
            .gap(Space::Md)
            .child(surface(rows, cx))
            .child(div().flex().child(add_provider_button()))
    };
    page([
        section("providers-section", "AI providers", list, cx),
        section(
            "own-section",
            "Briefs and suggestions",
            own_calls(window, cx, empty),
            cx,
        ),
    ])
}

fn providers_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = providers_page(window, cx, false);
    frame_b(section_tab("providers"), true, &["AI providers"], page)
}

fn providers_empty(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = providers_page(window, cx, true);
    frame_b(section_tab("providers"), true, &["AI providers"], page)
}

/// One line of a provider's test: an API form, and what it answered.
fn tested(id: &'static str, ok: bool, text: &'static str, cx: &App) -> Div {
    let (icon, color) = if ok {
        (IconName::CircleCheck, cx.theme().success)
    } else {
        (IconName::CircleX, cx.theme().muted_foreground)
    };
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(Icon::new(icon).size_4().text_color(color))
        .child(Label::new(text).id(eid(id, "text")).typography(Typography::Sm))
}

/// Adding a provider: where it is, its key, and a test that finds the API forms it speaks.
fn provider_add(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = providers_frame(window, cx);
    let dialog = Dialog::new("Add an AI provider")
        .description("An endpoint serving models: a LiteLLM, OpenRouter, Ollama…")
        .body(|window, cx| {
            let input = |key: &'static str, value: &'static str, masked: bool, window: &mut Window, cx: &mut App| {
                window.use_keyed_state(key, cx, move |window, cx| {
                    InputState::new(window, cx).masked(masked).default_value(value)
                })
            };
            let name = input("provider-name", "Acme LiteLLM", false, window, cx);
            let url = input("provider-url", "https://llm.acme.example", false, window, cx);
            let key = input("provider-key", "sk-xxxxxxxxxxxxxxxxxxxxxxxx", true, window, cx);
            column()
                .gap(Space::Lg)
                .child(Field::new("provider-name-field", "Name").control(Input::new(
                    "provider-name-input",
                    &name,
                    "Name",
                )))
                .child(Field::new("provider-url-field", "Address").control(Input::new(
                    "provider-url-input",
                    &url,
                    "Address",
                )))
                .child(
                    Field::new("provider-key-field", "Key")
                        .description("Kept in the system keychain. Empty for an endpoint without one.")
                        .control(Input::new("provider-key-input", &key, "Key")),
                )
                .child(
                    column()
                        .gap(Space::Sm)
                        .child(
                            div()
                                .flex()
                                .child(Button::new("provider-test", "Test connection").size(ControlSize::Sm)),
                        )
                        .child(tested(
                            "tested-anthropic",
                            true,
                            "Anthropic API · 13 models, Claude among them",
                            cx,
                        ))
                        .child(tested("tested-openai", true, "OpenAI API · 31 models", cx)),
                )
                .child(
                    Collapsible::new("provider-advanced", "Advanced")
                        .content(Label::secondary("Extra headers sent with every request.")),
                )
                .into_any_element()
        })
        .action("Cancel", false, |_, _, _| {})
        .action("Add", true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}

// Agents.

/// An agent as the list shows it: how it reaches its model, in its description.
struct AgentRow {
    id: &'static str,
    name: &'static str,
    access: &'static str,
    note: &'static str,
}

fn agent_rows() -> Vec<AgentRow> {
    vec![
        AgentRow {
            id: "claude",
            name: "Claude",
            access: "Through Acme LiteLLM · Opus, Sonnet, Haiku",
            note: "Default",
        },
        AgentRow {
            id: "codex",
            name: "Codex",
            access: "Its own sign-in · ada@acme.example, ChatGPT",
            note: "",
        },
        AgentRow {
            id: "opencode",
            name: "OpenCode",
            access: "Sign-in managed by OpenCode · ACP 1, deprecated",
            note: "",
        },
        AgentRow {
            id: "gemini",
            name: "Gemini",
            access: "From agents.toml · gemini not found",
            note: "Not installed",
        },
    ]
}

fn agent_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Check again"))
        .item(MenuItem::new("Make default"))
        .separator()
        .item(MenuItem::new("Sign out"))
}

fn agents_page(cx: &App) -> Div {
    let rows = agent_rows()
        .into_iter()
        .fold(ItemGroup::new("agents", "Agents"), |group, agent| {
            let id = agent.id;
            let item = Item::new(id)
                .size(ItemSize::Sm)
                .media(Icon::new(IconName::Bot))
                .title(agent.name)
                .description(agent.access)
                .on_click(|_, _, _| {})
                .context_menu(agent_menu);
            let item = if agent.note.is_empty() {
                item
            } else {
                item.action(note(eid(id, "note"), agent.note))
            };
            group.item(item.action(Icon::new(IconName::ChevronRight)))
        });
    page([section(
        "agents-section",
        "Agents",
        column().gap(Space::Md).child(surface(rows, cx)).child(
            div()
                .flex()
                .gap(Space::Sm)
                .child(Button::new("agents-file", "Edit agents.toml").leading_icon(IconName::ExternalLink)),
        ),
        cx,
    )])
}

fn agents(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(section_tab("agents"), true, &["Agents"], agents_page(cx))
}

/// An agent's tab, opened from the agents.
fn agent_tab(name: &'static str) -> Tab {
    Tab::new(name)
        .icon(IconName::Bot)
        .on_close(format!("Close {name}"), |_, _, _| {})
}

/// How an agent reaches its model: a provider of Gargouille's, or its own sign-in.
fn access_choices(provider: (&'static str, bool), own: (&'static str, bool)) -> Div {
    column()
        .gap(Space::Sm)
        .child(
            ChoiceCard::new("access-provider", "Acme LiteLLM")
                .description(provider.0)
                .selected(provider.1),
        )
        .child(
            ChoiceCard::new("access-own", "Its own sign-in")
                .description(own.0)
                .selected(own.1),
        )
}

/// What the agent said about itself when it was checked.
fn agent_facts(program: &'static str, protocol: AnyElement, prompts: &'static str, sessions: &'static str) -> Div {
    column().gap(Space::Md).child(
        DescriptionList::new("agent-facts", "What it supports")
            .columns(2)
            .item("Program", program)
            .entry("Protocol", protocol)
            .item("Prompts", prompts)
            .item("Sessions", sessions),
    )
}

fn agent_head_actions(id: &'static str, is_default: bool) -> Div {
    div()
        .flex()
        .gap(Space::Sm)
        .child(Button::new(eid(id, "check"), "Check again").size(ControlSize::Sm))
        .when(!is_default, |actions| {
            actions.child(Button::new(eid(id, "default"), "Make default").size(ControlSize::Sm))
        })
}

/// Claude: through the provider, or its own sign-in (not signed in).
fn claude_page(own: bool, cx: &App) -> Div {
    page([
        section(
            "access-section",
            "Model access",
            column()
                .gap(Space::Md)
                .child(access_choices(
                    (
                        "Anthropic API · Opus, Sonnet and Haiku, as the provider lists them",
                        !own,
                    ),
                    (
                        "Not signed in. Claude signs in with a Claude subscription or an Anthropic Console account.",
                        own,
                    ),
                ))
                .when(own, |access| {
                    access.child(
                        div()
                            .flex()
                            .child(Button::new("claude-sign-in", "Sign in…").variant(ButtonVariant::Primary)),
                    )
                }),
            cx,
        ),
        section(
            "about-section",
            "About",
            column()
                .gap(Space::Md)
                .child(agent_facts(
                    "claude-agent-acp 0.114.0",
                    Label::new("ACP 2").into_any_element(),
                    "Text, images, embedded files",
                    "Resume, list, close, fork",
                ))
                .child(agent_head_actions("claude", true)),
            cx,
        ),
    ])
}

fn agent_claude(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(agent_tab("Claude"), true, &["Agents", "Claude"], claude_page(false, cx))
}

/// The agent of `opencode`: it takes no provider and reports no sign-in state; it speaks ACP 1.
fn agent_opencode(_: &mut Window, cx: &mut App) -> AnyElement {
    let warning = cx.theme().warning;
    let page = page([
        section(
            "access-section",
            "Model access",
            column()
                .gap(Space::Sm)
                .child(surface(
                    ItemGroup::new("opencode-access", "Model access").item(
                        Item::new("opencode-own")
                            .size(ItemSize::Sm)
                            .media(Icon::new(IconName::Bot))
                            .title("Its own sign-in")
                            .description("Managed by OpenCode: its providers and logins are set up in OpenCode."),
                    ),
                    cx,
                ))
                .child(Label::secondary("OpenCode cannot use a provider of Gargouille's.").id("opencode-no-provider")),
            cx,
        ),
        section(
            "about-section",
            "About",
            column()
                .gap(Space::Md)
                .child(agent_facts(
                    "opencode 2.4.5",
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Xs)
                        .child(Label::new("ACP 1"))
                        .child(
                            Label::new("deprecated: no background work, no resuming")
                                .typography(Typography::Sm)
                                .text_color(warning),
                        )
                        .into_any_element(),
                    "Text, images",
                    "Load only",
                ))
                .child(agent_head_actions("opencode", false)),
            cx,
        ),
    ]);
    frame_b(agent_tab("OpenCode"), true, &["Agents", "OpenCode"], page)
}

/// Signing in to Claude: its methods, the one chosen run in a terminal (#258).
fn agent_sign_in(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = frame_b(agent_tab("Claude"), true, &["Agents", "Claude"], claude_page(true, cx));
    let dialog = Dialog::new("Sign in to Claude")
        .description("Claude signs in by running its own login in a terminal; Gargouille connects again after.")
        .body(|_, cx| {
            let muted = cx.theme().muted;
            column()
                .gap(Space::Lg)
                .child(
                    RadioGroup::new("sign-in-method", "How")
                        .option("Claude subscription")
                        .option("Anthropic Console")
                        .selected(Some(0)),
                )
                .child(
                    Field::new("sign-in-command", "It runs").control(
                        div()
                            .rounded(Radius::Md.get(cx))
                            .bg(muted)
                            .px(Space::Sm)
                            .py(Space::Xs)
                            .child(
                                Label::new("claude-agent-acp --cli auth login --claudeai").typography(Typography::Sm),
                            ),
                    ),
                )
                .into_any_element()
        })
        .action("Cancel", false, |_, _, _| {})
        .action("Open a terminal", true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}
