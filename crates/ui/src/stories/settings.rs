//! Mockups, round 6 (#116): settings in frame H, before the app builds them (#178).
//!
//! Settings is a place of the rail (frame B, chosen over one Settings tab holding its own list of
//! sections): its side panel lists the sections, each opening its own tab, and what a section
//! opens (a connection, an agent) gets a tab too. No path: the tab says what is open. A page is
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
use gpui_kit::{AnyElement, App, Div, ElementId, SharedString, Window, div};

use super::Story;
use super::fake::{column, tool};
use super::frame::{frame, panel};
use crate::samples;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{
    ArgumentList, ArgumentRow, Button, ButtonVariant, Checkbox, ChoiceCard, Collapsible, DescriptionList, Dialog,
    DocumentHead, DropdownMenu, Field, FieldRow, FormSection, IconName, IndexPath, Input, InputState, Item, ItemGroup,
    ItemMark, ItemSize, KeyValueItem, Label, Menu, MenuItem, RadioGroup, SearchableVec, SecretLabels, SecretValue,
    Select, SelectState, SidePanel, SidebarItem, SourceMark, Switch, Tab, TabBar, TabVariant, Toggle, ToggleGroup,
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
        story("settings-agent-not-found", agent_not_found),
        story("settings-agent-command", agent_command),
        story("settings-agent-arguments", agent_arguments),
        story("settings-agent-variable-add", agent_variable_add),
        story("settings-agent-variable-invalid", agent_variable_invalid),
        story("settings-agent-variable-secret", agent_variable_secret),
        story("settings-agent-variable-public", agent_variable_public),
        story("settings-notifications", notifications),
        story("settings-appearance", appearance),
        Story {
            component: "Select",
            name: "select-disabled-reason",
            size: gpui_kit::size(gpui_kit::rems(40.), gpui_kit::rems(9.5)),
            render: select_disabled_reason,
        },
    ]
}

/// Settings rows whose value is a select: one to change, one disabled for a reason. The row says
/// the reason, in sight under its title and as its accessible description.
fn select_disabled_reason(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = |key: &'static str, items: Vec<&'static str>, window: &mut Window, cx: &mut App| {
        window.use_keyed_state(key, cx, move |window, cx| {
            SelectState::new(SearchableVec::new(items), Some(IndexPath::default()), window, cx)
        })
    };
    let text_size = state("text-size-state", vec!["Default (14)", "16", "18"], window, cx);
    let language = state("language-state", vec!["Same as the system (English)"], window, cx);
    let reason = "More languages will come.";
    surface(
        ItemGroup::new("select-rows", "Text and language")
            .item(
                Item::new("text-size")
                    .size(ItemSize::Sm)
                    .title("Text size")
                    .description("Everything scales with it.")
                    .action(Select::new("text-size-select", &text_size, "Text size").w(Width::Field.times(1.6))),
            )
            .item(
                Item::new("language")
                    .size(ItemSize::Sm)
                    .title("Language")
                    .description(reason)
                    .action(
                        Select::new("language-select", &language, "Language")
                            .disabled(true)
                            .w(Width::Field.times(1.6)),
                    ),
            ),
        cx,
    )
    .into_any_element()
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
    let bar = TabBar::new("tabs", "Open items").variant(TabVariant::Editor);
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

/// A page of settings: its sections one under the other, at a page's width.
fn page(sections: impl IntoIterator<Item = impl IntoElement>) -> Div {
    column().flex_1().h_full().overflow_hidden().child(
        column()
            .w_full()
            .max_w(Width::Page)
            .px(Space::Xl)
            .py(Space::Lg)
            .gap(Space::Xl)
            .children(sections),
    )
}

/// A titled part of a page: its name and a rule, then its body.
fn section(id: &'static str, title: &'static str, body: impl IntoElement) -> FormSection {
    FormSection::new(id, title).child(body)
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

/// The Settings place: its sections in the side panel, `section`'s highlighted, `tab` open after
/// the others (or alone) and its page in the centre. No path: the tab says what is open, the side
/// panel which section it belongs to.
fn frame_b(tab: Tab, others: bool, section: &str, page: Div) -> AnyElement {
    let center = crate::Document::new("settings", "Settings")
        .wide(true)
        .head(DocumentHead::new("head", tabs(tab, others)))
        .child(div().flex().flex_1().min_h_0().child(page));
    frame(
        "settings",
        Some(sections_panel(section).into_any_element()),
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
                            .child(Icon::new(IconName::CircleAlert).size(Space::Md))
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
    )])
}

/// The connections, in their section's tab beside the other open tabs.
fn connections(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(section_tab("connections"), true, "connections", connections_page(cx))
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
                .child(Icon::new(IconName::CircleCheck).size(Space::Lg).text_color(success))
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
    )]);
    let frame = frame_b(section_tab("connections"), false, "connections", page);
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
            "Notifications of the last 14 days · In the inbox",
        ))
        .item(feed(
            "feed-planning",
            IconName::LayoutDashboard,
            "Podman Desktop Planning",
            "Project board podman-desktop/4, by Status · In Views",
        ));
    // The views the connection gives with no setup (GitHub's own), each shown or hidden.
    let views = ItemGroup::new("default-views", "Views")
        .item(switch_row("default-view-mine", "Open PRs I wrote", "", true))
        .item(switch_row(
            "default-view-review",
            "Open PRs I'm asked to review",
            "",
            true,
        ))
        .item(switch_row(
            "default-view-assigned",
            "Open issues assigned to me",
            "",
            false,
        ));
    page([
        section("account-section", "Account", surface(account, cx)),
        section(
            "feeds-section",
            "Feeds",
            column().gap(Space::Md).child(surface(feeds, cx)).child(
                div()
                    .flex()
                    .child(Button::new("add-feed", "Add a feed…").leading_icon(IconName::Plus)),
            ),
        ),
        section(
            "views-section",
            "Views",
            column()
                .gap(Space::Md)
                .child(Label::secondary(
                    "The views this connection gives with no setup, under it in the Views place: each read \
                     every ten minutes while shown.",
                ))
                .child(surface(views, cx)),
        ),
    ])
}

/// One connection, in a tab of its own, opened from the connections.
fn connection(_: &mut Window, cx: &mut App) -> AnyElement {
    let tab = Tab::new("github.com")
        .leading(|_, _| SourceMark::new("tab-mark", samples::GITHUB).into_any_element())
        .on_close("Close github.com", |_, _, _| {});
    frame_b(tab, true, "connections", connection_page(cx))
}

/// Adding a feed to a connection: where it goes (the inbox, or a list for views), what to read,
/// its name, the kind's own options. Here a real public board, podman-desktop's planning.
fn feed_add(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = connection(window, cx);
    let dialog = Dialog::new("Add a feed")
        .description("From github.com, as octo-dev.")
        .body(|window, cx| {
            let kinds = window.use_keyed_state("feed-kind", cx, |window, cx| {
                // What a list for views can read from GitHub.
                SelectState::new(
                    SearchableVec::new(vec!["A project's board", "An issue search"]),
                    Some(IndexPath::default()),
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
            let name = input("feed-name", "Podman Desktop Planning", window, cx);
            let owner = input("feed-owner", "podman-desktop", window, cx);
            let number = input("feed-number", "4", window, cx);
            let goes = ["Notifications", "A list for views"].iter().enumerate().fold(
                ToggleGroup::new("feed-goes", "Where it goes")
                    .single(true)
                    .segmented(true)
                    .outline(true),
                |group, (index, label)| group.child(Toggle::new(("feed-goes", index), *label).checked(index == 1)),
            );
            let status = input("feed-status", "", window, cx);
            column()
                .gap(Space::Lg)
                .child(
                    Field::new("feed-goes-field", "Where it goes")
                        .description("Shown in Views, never in the inbox.")
                        .control(goes),
                )
                .child(Field::new("feed-kind-field", "What to read").control(Select::new(
                    "feed-kind-select",
                    &kinds,
                    "What to read",
                )))
                .child(Field::new("feed-name-field", "Name").control(Input::new("feed-name-input", &name, "Name")))
                .child(
                    FieldRow::new("feed-board")
                        .field(Field::new("feed-owner-field", "Project owner").control(Input::new(
                            "feed-owner-input",
                            &owner,
                            "Project owner",
                        )))
                        .field(Field::new("feed-number-field", "Number").control(Input::new(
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
        section("providers-section", "AI providers", list),
        section("own-section", "Briefs and suggestions", own_calls(window, cx, empty)),
    ])
}

fn providers_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = providers_page(window, cx, false);
    frame_b(section_tab("providers"), true, "providers", page)
}

fn providers_empty(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = providers_page(window, cx, true);
    frame_b(section_tab("providers"), true, "providers", page)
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
        .child(Icon::new(icon).size(Space::Lg).text_color(color))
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
    )])
}

fn agents(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(section_tab("agents"), true, "agents", agents_page(cx))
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

/// Claude: through the provider, or its own sign-in (not signed in); how it starts.
fn claude_page(own: bool, cx: &App) -> Div {
    claude_page_with(own, start_section(claude_start(Command::Found, false), cx))
}

/// Claude's page with `start` as its "How it starts".
fn claude_page_with(own: bool, start: FormSection) -> Div {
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
                        if own {
                            "Not signed in. The agent signs in with an account of its own."
                        } else {
                            "The agent's own account, set up in the agent."
                        },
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
        ),
        start,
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
        ),
    ])
}

fn agent_claude(_: &mut Window, cx: &mut App) -> AnyElement {
    frame_b(agent_tab("Claude"), true, "agents", claude_page(false, cx))
}

/// The agent of `opencode`: it takes no provider and reports no sign-in state; it speaks ACP 1.
fn agent_opencode(_: &mut Window, cx: &mut App) -> AnyElement {
    let page = opencode_page(start_section(opencode_start(Editing::Nothing, true), cx), cx);
    frame_b(agent_tab("OpenCode"), true, "agents", page)
}

/// `OpenCode`'s page with `start` as its "How it starts".
fn opencode_page(start: FormSection, cx: &App) -> Div {
    let warning = cx.theme().warning;
    page([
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
        ),
        start,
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
        ),
    ])
}

/// Signing in to Claude: its methods, the one chosen run in a terminal (#258).
fn agent_sign_in(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = frame_b(agent_tab("Claude"), true, "agents", claude_page(true, cx));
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

// How an agent starts (#588): its command, found in the login shell's PATH or not, and its
// arguments, edited in place one row at a time; its environment variables one row each
// (`KeyValueItem`). Adding or editing a variable is a dialog, with Secret to keep its value in
// the system keychain, written and never read back. What each agent needs is data of its
// built-in definition; no row changes with the model access.

/// Whether the command was found in the login shell's PATH.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Found,
    NotFound,
}

/// Where a variable's value comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    BuiltIn,
    Changed,
    Yours,
}

/// One environment variable, as its row shows it.
struct Variable {
    name: &'static str,
    value: &'static str,
    note: &'static str,
    origin: Origin,
    secret: bool,
}

/// The row of "How it starts" being edited in place, if one is: the others offer no edit.
enum Editing {
    Nothing,
    Command(AnyElement),
    Arguments(AnyElement),
}

/// How an agent starts, as its section shows it.
struct Start {
    command: &'static str,
    found: Command,
    found_at: &'static str,
    install: &'static str,
    arguments: Option<&'static str>,
    editing: Editing,
    variables: Vec<Variable>,
}

/// Claude's: its command found or not; its built-in variable changed from the built-in or not.
fn claude_start(found: Command, changed: bool) -> Start {
    Start {
        command: "claude-agent-acp",
        found,
        found_at: "/usr/local/bin/claude-agent-acp",
        install: "npm install -g @agentclientprotocol/claude-agent-acp",
        arguments: None,
        editing: Editing::Nothing,
        variables: vec![
            Variable {
                name: "CLAUDE_CODE_ENABLE_TODO_TOOLS",
                value: if changed { "0" } else { "1" },
                note: "Turns on Claude Code's todo tools, shown as the session's plan",
                origin: if changed { Origin::Changed } else { Origin::BuiltIn },
                secret: false,
            },
            Variable {
                name: "CLAUDE_CONFIG_DIR",
                value: "/home/ada/.claude-work",
                note: "Where Claude Code keeps its settings and sign-in",
                origin: Origin::Yours,
                secret: false,
            },
        ],
    }
}

fn opencode_start(editing: Editing, with_key: bool) -> Start {
    let mut variables = vec![Variable {
        name: "OPENCODE_DISABLE_CLAUDE_CODE_PROMPT",
        value: "1",
        note: "Skips every CLAUDE.md",
        origin: Origin::Yours,
        secret: false,
    }];
    if with_key {
        variables.push(Variable {
            name: "OPENCODE_API_KEY",
            value: "",
            note: "Restores the paid models of OpenCode's own provider",
            origin: Origin::Yours,
            secret: true,
        });
    }
    Start {
        command: "opencode",
        found: Command::Found,
        found_at: "/home/ada/.opencode/bin/opencode",
        install: "",
        arguments: Some("acp"),
        editing,
        variables,
    }
}

/// What a secret's controls say.
fn secret_labels() -> SecretLabels {
    SecretLabels::new("Show the value", "Hide the value", "Hidden")
}

/// An icon and a short line after it, in a tone.
fn status_line(icon: IconName, color: gpui_kit::Hsla, text: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(Icon::new(icon).size(Space::Md).text_color(color))
        .child(text)
}

/// Cancel and Save under a row edited in place.
fn edit_actions(id: &'static str) -> Div {
    div()
        .flex()
        .gap(Space::Sm)
        .child(Button::new(eid(id, "cancel"), "Cancel").size(ControlSize::Sm))
        .child(
            Button::new(eid(id, "save"), "Save")
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm),
        )
}

fn command_row(start: &mut Start, cx: &App) -> Item {
    let theme = cx.theme();
    let (success, danger, muted) = (theme.success, theme.danger, theme.muted_foreground);
    let row = Item::new("start-command").size(ItemSize::Sm).title("Command");
    if let Editing::Command(editor) = std::mem::replace(&mut start.editing, Editing::Nothing) {
        return row.description_element(div().pt(Space::Sm).child(editor));
    }
    let editing_other = matches!(start.editing, Editing::Arguments(_));
    let row = row.value(start.command);
    match start.found {
        Command::Found => row
            .description_element(status_line(
                IconName::CircleCheck,
                success,
                Label::secondary(format!("Found at {}", start.found_at)).id("start-command-found"),
            ))
            .when(!editing_other, |row| {
                row.action(tool("start-command-edit", IconName::Pencil, "Edit the command"))
            }),
        Command::NotFound => row
            .description_element(
                column()
                    .gap(Space::Xxs)
                    .child(status_line(
                        IconName::CircleAlert,
                        danger,
                        Label::new("Not found in your login shell's PATH")
                            .id("start-command-missing")
                            .typography(Typography::Sm)
                            .text_color(danger),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .child(Label::secondary("Install it with").id("start-install-words"))
                            .child(Label::code(start.install).id("start-install").text_color(muted))
                            .child(tool("start-install-copy", IconName::Copy, "Copy the install command")),
                    ),
            )
            .action(Button::new("start-command-choose", "Choose a file…").size(ControlSize::Sm))
            .action(Button::new("start-command-check", "Check again").size(ControlSize::Sm)),
    }
}

fn arguments_row(start: &mut Start) -> Item {
    let row = Item::new("start-arguments").size(ItemSize::Sm).title("Arguments");
    if let Editing::Arguments(editor) = std::mem::replace(&mut start.editing, Editing::Nothing) {
        return row.description_element(div().pt(Space::Sm).child(editor));
    }
    let row = row.description("After the command, in order");
    let row = match start.arguments {
        Some(line) => row.value(line),
        None => row.value_element(Label::secondary("None").id("start-arguments-none")),
    };
    row.action(tool("start-arguments-edit", IconName::Pencil, "Edit the arguments"))
}

fn variable_menu(origin: Origin) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    move |_, _| {
        let menu = Menu::new().item(MenuItem::new("Edit…"));
        match origin {
            Origin::Changed => menu.item(MenuItem::new("Reset to the built-in")),
            Origin::BuiltIn => menu,
            Origin::Yours => menu.separator().item(MenuItem::new("Remove")),
        }
    }
}

/// A variable's row: a secret hidden, its value read from the keychain only once asked for.
fn variable_row(variable: &Variable) -> KeyValueItem {
    let id = variable.name;
    let origin = match (variable.origin, variable.secret) {
        (Origin::BuiltIn, _) => "Built in",
        (Origin::Changed, _) => "Changed from the built-in",
        (Origin::Yours, true) => "Added by you, kept in the system keychain",
        (Origin::Yours, false) => "Added by you",
    };
    let row = KeyValueItem::new(eid("variable", id), id)
        .note(variable.note)
        .origin(origin)
        .modified(variable.origin == Origin::Changed)
        .on_reset("Reset", |_, _, _| {})
        .menu("More", variable_menu(variable.origin));
    if variable.secret {
        row.secret(
            SecretValue::new(eid(id, "secret"), secret_labels())
                .label(id)
                .on_toggle(|_, _, _| {}),
        )
    } else {
        row.value(variable.value)
    }
}

/// A quiet title over one of the section's surfaces.
fn surface_title(id: &'static str, title: &'static str) -> Label {
    Label::secondary(title).id(id)
}

/// "How it starts": where it is kept, the program, then the variables and an add.
fn start_section(mut start: Start, cx: &App) -> FormSection {
    let command = command_row(&mut start, cx);
    let arguments = arguments_row(&mut start);
    let program = ItemGroup::new("start-program", "Program").item(command).item(arguments);
    let variables = start.variables.iter().fold(
        ItemGroup::new("start-variables", "Environment variables"),
        |group, variable| group.item(variable_row(variable)),
    );
    section(
        "start-section",
        "How it starts",
        column()
            .gap(Space::Md)
            .child(
                Label::secondary("Kept in agents.toml. A change applies to the agent's next session.")
                    .id("start-applies"),
            )
            .child(
                column()
                    .gap(Space::Xs)
                    .child(surface_title("start-program-title", "Program"))
                    .child(surface(program, cx)),
            )
            .child(
                column()
                    .gap(Space::Xs)
                    .child(surface_title("start-variables-title", "Environment variables"))
                    .child(surface(variables, cx)),
            )
            .child(
                div()
                    .flex()
                    .child(Button::new("start-add-variable", "Add a variable…").leading_icon(IconName::Plus)),
            ),
    )
}

/// Claude's command not found: what to do in its row.
fn agent_not_found(_: &mut Window, cx: &mut App) -> AnyElement {
    let page = claude_page_with(false, start_section(claude_start(Command::NotFound, false), cx));
    frame_b(agent_tab("Claude"), true, "agents", page)
}

/// Claude's command edited in place, the other row offering no edit meanwhile; its built-in
/// variable changed, Reset in sight.
fn agent_command(window: &mut Window, cx: &mut App) -> AnyElement {
    let command = window.use_keyed_state("start-command-state", cx, |window, cx| {
        InputState::new(window, cx).default_value("/opt/claude/bin/claude-agent-acp")
    });
    let editor = column()
        .gap(Space::Sm)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(
                    Input::new("start-command-input", &command, "Command")
                        .code_font(cx)
                        .w(Width::Margin),
                )
                .child(Button::new("start-command-choose", "Choose a file…").size(ControlSize::Sm)),
        )
        .child(Label::secondary("A name looked up in your login shell's PATH, or a path.").id("start-command-about"))
        .child(edit_actions("start-command"))
        .into_any_element();
    let mut start = claude_start(Command::Found, true);
    start.editing = Editing::Command(editor);
    let page = claude_page_with(false, start_section(start, cx));
    frame_b(agent_tab("Claude"), true, "agents", page)
}

/// `OpenCode`'s arguments edited in place: `--print-logs` added before the built-in `acp`.
fn agent_arguments(window: &mut Window, cx: &mut App) -> AnyElement {
    let logs = window.use_keyed_state("arg-logs", cx, |window, cx| {
        InputState::new(window, cx).default_value("--print-logs")
    });
    let acp = window.use_keyed_state("arg-acp", cx, |window, cx| {
        InputState::new(window, cx).default_value("acp")
    });
    let editor = column()
        .gap(Space::Sm)
        .child(
            ArgumentList::new("start-argument-list", "Arguments")
                .argument(ArgumentRow::new(&logs).note("Added by you: its logs go to stderr"))
                .argument(ArgumentRow::new(&acp).note("Built in").removable(false))
                .preview("opencode --print-logs acp")
                .on_add("Add an argument", |_, _, _| {})
                .on_move("Move up", "Move down", |_, _, _, _| {})
                .on_remove("Remove", |_, _, _| {}),
        )
        .child(edit_actions("start-arguments"))
        .into_any_element();
    let page = opencode_page(start_section(opencode_start(Editing::Arguments(editor), true), cx), cx);
    frame_b(agent_tab("OpenCode"), true, "agents", page)
}

/// What a variable's dialog shows.
#[derive(Clone, Copy)]
struct VariableForm {
    name: &'static str,
    /// Editing a variable that is kept, not adding one.
    editing: bool,
    /// Secret ticked.
    secret: bool,
    /// Secret was ticked for the variable kept: unticked, its value would go to agents.toml.
    was_secret: bool,
    /// What is wrong with the name.
    name_error: Option<&'static str>,
}

/// Whether `name` looks like it holds a secret.
fn looks_secret(name: &str) -> bool {
    ["_KEY", "_TOKEN", "_SECRET"].iter().any(|end| name.ends_with(end))
}

/// The fields of a variable's dialog: its name (a hint when it looks like a key, Secret never
/// ticked for the user), its value (a secret masked, and when kept, written and never read back),
/// Secret.
fn variable_fields(window: &mut Window, cx: &mut App, form: VariableForm) -> AnyElement {
    let key = format!("{}-{}-{}", form.name, form.editing, form.secret);
    let name = window.use_keyed_state(eid("variable-name", &key), cx, move |window, cx| {
        InputState::new(window, cx).default_value(form.name)
    });
    let value = window.use_keyed_state(eid("variable-value", &key), cx, move |window, cx| {
        InputState::new(window, cx).placeholder(match (form.editing && form.was_secret, form.secret) {
            (true, true) => "Kept in the system keychain. Type to replace it.",
            (true, false) => "Type it again: it is not read back from the keychain.",
            (false, _) => "Value",
        })
    });
    let value_input = Input::new("variable-value-input", &value, "Value").code_font(cx);
    let value_input = if form.secret {
        value_input.secret(secret_labels())
    } else {
        value_input
    };
    let name_field = Field::new("variable-name-field", "Name")
        .error(form.name_error.map(Into::into))
        .control(
            Input::new("variable-name-input", &name, "Name")
                .code_font(cx)
                .invalid(form.name_error.is_some()),
        );
    let name_field = if looks_secret(form.name) && form.name_error.is_none() {
        name_field.description("A name ending in _KEY, _TOKEN or _SECRET usually holds a secret: check Secret below.")
    } else {
        name_field
    };
    let warning = cx.theme().warning;
    let secret_about = if form.was_secret && !form.secret {
        Label::new("Its value will be written to agents.toml, in clear, and removed from the keychain.")
            .id("variable-secret-about")
            .typography(Typography::Sm)
            .text_color(warning)
    } else {
        Label::secondary("Kept in the system keychain; agents.toml keeps only a reference to it.")
            .id("variable-secret-about")
    };
    column()
        .gap(Space::Lg)
        .child(name_field)
        .child(Field::new("variable-value-field", "Value").control(value_input))
        .child(
            column()
                .gap(Space::Xs)
                .child(Checkbox::new("variable-secret", "Secret").checked(form.secret))
                .child(secret_about),
        )
        .into_any_element()
}

/// A variable's dialog over `OpenCode`'s page.
fn variable_dialog(window: &mut Window, cx: &mut App, form: VariableForm, with_key: bool) -> AnyElement {
    let page = opencode_page(start_section(opencode_start(Editing::Nothing, with_key), cx), cx);
    let frame = frame_b(agent_tab("OpenCode"), true, "agents", page);
    let (title, description, action) = if form.editing {
        (
            "Edit a variable",
            "For OpenCode's next session. A running session keeps the old value until it restarts.",
            "Save",
        )
    } else {
        ("Add a variable", "For OpenCode's next session.", "Add")
    };
    let dialog = Dialog::new(title)
        .description(description)
        .body(move |window, cx| variable_fields(window, cx, form))
        .action("Cancel", false, |_, _, _| {})
        .action(action, true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}

/// Adding a variable whose name looks like a key: the hint, Secret left for the user to tick.
pub(super) fn agent_variable_add(window: &mut Window, cx: &mut App) -> AnyElement {
    let form = VariableForm {
        name: "OPENCODE_API_KEY",
        editing: false,
        secret: false,
        was_secret: false,
        name_error: None,
    };
    variable_dialog(window, cx, form, false)
}

/// A name that is not one.
fn agent_variable_invalid(window: &mut Window, cx: &mut App) -> AnyElement {
    let form = VariableForm {
        name: "2FA TOKEN",
        editing: false,
        secret: false,
        was_secret: false,
        name_error: Some("Letters, digits and _ only, not starting with a digit: TWO_FA_TOKEN, for example."),
    };
    variable_dialog(window, cx, form, false)
}

/// Editing a secret: its value written, never read back; typed, it is masked until shown.
fn agent_variable_secret(window: &mut Window, cx: &mut App) -> AnyElement {
    let form = VariableForm {
        name: "OPENCODE_API_KEY",
        editing: true,
        secret: true,
        was_secret: true,
        name_error: None,
    };
    variable_dialog(window, cx, form, true)
}

/// Secret unticked on a secret: where its value would go, said.
fn agent_variable_public(window: &mut Window, cx: &mut App) -> AnyElement {
    let form = VariableForm {
        name: "OPENCODE_API_KEY",
        editing: true,
        secret: false,
        was_secret: true,
        name_error: None,
    };
    variable_dialog(window, cx, form, true)
}

// Round 9 (#289 section D): Notifications (with background mode, #270) and Appearance.

/// A row of a settings surface: its title, what it means, a switch.
fn switch_row(id: &'static str, title: &'static str, description: &'static str, on: bool) -> Item {
    let item = Item::new(id).size(ItemSize::Sm).title(title);
    let item = if description.is_empty() {
        item
    } else {
        item.description(description)
    };
    item.action(Switch::new(eid(id, "switch"), title).label_hidden(true).checked(on))
}

/// A row whose action is a menu showing its value.
fn menu_row(id: &'static str, title: &'static str, description: &'static str, value: impl Into<SharedString>) -> Item {
    let item = Item::new(id).size(ItemSize::Sm).title(title);
    let item = if description.is_empty() {
        item
    } else {
        item.description(description)
    };
    item.action(DropdownMenu::new(
        Button::new(eid(id, "value"), value).size(ControlSize::Sm),
        |_, _| Menu::new(),
    ))
}

/// What keeps running once the window is closed: the same in both variants.
fn background_section(cx: &App) -> FormSection {
    section(
        "background",
        "In the background",
        surface(
            ItemGroup::new("background-rows", "In the background")
                .item(switch_row(
                    "keep-running",
                    "Keep running when the window is closed",
                    "Gargouille keeps syncing and your agents keep working. Quit from its tray icon or with Ctrl+Q.",
                    true,
                ))
                .item(switch_row("login", "Open at login", "", true))
                .item(switch_row(
                    "start-hidden",
                    "Start in the background",
                    "At login, without opening the window.",
                    true,
                ))
                .item(switch_row(
                    "tray",
                    "Icon in the system tray",
                    "A dot when something needs you. GNOME shows it with the AppIndicator extension only.",
                    true,
                )),
            cx,
        ),
    )
}

fn delivery_section(cx: &App) -> FormSection {
    section(
        "delivery",
        "Delivery",
        surface(
            ItemGroup::new("delivery-rows", "Delivery")
                .item(switch_row(
                    "group",
                    "Group bursts",
                    "\u{201c}5 items need you\u{201d} instead of five notifications.",
                    true,
                ))
                .item(switch_row(
                    "withdraw",
                    "Remove a notification once handled",
                    "Done, snoozed or opened here: it leaves the system's list too.",
                    true,
                ))
                .item(switch_row("sound", "Play a sound", "", false))
                .item(menu_row(
                    "pause",
                    "Pause notifications",
                    "The system's Do Not Disturb is always followed.",
                    "Off",
                )),
            cx,
        ),
    )
}

/// Notifications: an event per row, each with its switch; then background mode (#270).
fn notifications(_: &mut Window, cx: &mut App) -> AnyElement {
    let events = section(
        "events",
        "Notify me when",
        surface(
            ItemGroup::new("event-rows", "Notify me when")
                .item(switch_row("ev-review", "My review is requested", "", true))
                .item(switch_row("ev-mention", "I am mentioned or assigned", "", true))
                .item(switch_row("ev-checks", "Checks fail on what I authored", "", true))
                .item(switch_row(
                    "ev-merged",
                    "What I authored is merged or closed",
                    "",
                    false,
                ))
                .item(switch_row(
                    "ev-agent-needs",
                    "An agent needs me",
                    "A question or a permission to give: urgent, it shows even when paused.",
                    true,
                ))
                .item(switch_row("ev-agent-done", "An agent finishes", "", true)),
            cx,
        ),
    );
    frame_b(
        section_tab("notifications"),
        true,
        "notifications",
        page([events, background_section(cx), delivery_section(cx)]),
    )
}

/// A theme's card: a small window drawn in its colours.
fn theme_card(
    id: &'static str,
    name: &'static str,
    dark: Option<bool>,
    selected: bool,
    cx: &App,
) -> gpui_kit::Stateful<Div> {
    let (paper, paper_ink) = (gpui_kit::hsla(0., 0., 0.98, 1.), gpui_kit::hsla(0., 0., 0.85, 1.));
    let (night, night_ink) = (gpui_kit::hsla(0., 0., 0.11, 1.), gpui_kit::hsla(0., 0., 0.25, 1.));
    let half = |bg, fg| {
        div()
            .flex_1()
            .h_full()
            .bg(bg)
            .p(Space::Xs)
            .flex()
            .flex_col()
            .gap(Space::Xxs)
            .child(div().h(Space::Xs).w(Space::Xl).rounded(Radius::Sm.get(cx)).bg(fg))
            .child(div().h(Space::Xs).w(Space::Xxl).rounded(Radius::Sm.get(cx)).bg(fg))
            .child(div().h(Space::Xs).w(Space::Lg).rounded(Radius::Sm.get(cx)).bg(fg))
    };
    let preview = div()
        .h(gpui_kit::rems(4.5))
        .w_full()
        .flex()
        .rounded(Radius::Md.get(cx))
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .map(|preview| match dark {
            Some(true) => preview.child(half(night, night_ink)),
            Some(false) => preview.child(half(paper, paper_ink)),
            None => preview.child(half(paper, paper_ink)).child(half(night, night_ink)),
        });
    column()
        .id(id)
        .flex_1()
        .gap(Space::Sm)
        .p(Space::Sm)
        .rounded(Radius::Lg.get(cx))
        .border_2()
        .border_color(if selected {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .child(preview)
        .child(Label::new(name).id(eid(id, "name")))
}

pub(super) fn appearance(_: &mut Window, cx: &mut App) -> AnyElement {
    let theme = section(
        "theme",
        "Theme",
        div()
            .flex()
            .gap(Space::Md)
            .max_w(Width::Dialog)
            .child(theme_card("theme-system", "System", None, true, cx))
            .child(theme_card("theme-light", "Light", Some(false), false, cx))
            .child(theme_card("theme-dark", "Dark", Some(true), false, cx)),
    );
    let layout = section(
        "layout",
        "Text and layout",
        surface(
            ItemGroup::new("layout-rows", "Text and layout")
                .item(menu_row(
                    "text-size",
                    "Text size",
                    "Everything scales with it.",
                    // What the page is drawn at (the `text-size-*` stories).
                    if crate::theme::text_size(cx) == crate::tokens::base_font_size() {
                        "Default (14)".to_owned()
                    } else {
                        format!("{}", f32::from(crate::theme::text_size(cx)))
                    },
                ))
                .item(
                    Item::new("density")
                        .size(ItemSize::Sm)
                        .title("Density")
                        .description("Compact fits more rows in the lists.")
                        .action(
                            ToggleGroup::new("density-choice", "Density")
                                .single(true)
                                .segmented(true)
                                .outline(true)
                                .child(Toggle::new("density-comfortable", "Comfortable").checked(true))
                                .child(Toggle::new("density-compact", "Compact")),
                        ),
                )
                .item(menu_row(
                    "code-font",
                    "Code font",
                    "In diffs, terminals and code blocks.",
                    "Bundled (JetBrains Mono)",
                )),
            cx,
        ),
    );
    let more = section(
        "more",
        "Language and motion",
        surface(
            ItemGroup::new("more-rows", "Language and motion")
                .item(menu_row("language", "Language", "", "Same as the system (English)"))
                .item(switch_row(
                    "motion",
                    "Reduce motion",
                    "Spinners and panels stop animating. Follows the system until changed.",
                    false,
                )),
            cx,
        ),
    );
    frame_b(
        section_tab("appearance"),
        true,
        "appearance",
        page([theme, layout, more]),
    )
}
