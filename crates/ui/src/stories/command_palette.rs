//! The command palette in the title bar, over a window's content, in every state: closed, its
//! results open with nothing typed, typing, a pasted link (to an item not stored: nothing read
//! until it is opened, then read; to one stored), a match deep in a comment, GitHub searched
//! (coming, answered, failing), nothing found, and in the narrowest and the lowest window. Real public items, as
//! GitHub listed them on 13 December 2026 (containers/podman is now podman-container-tools/podman).

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{ItemState, ItemType, SourceIdentity};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Keystroke, SharedString, Window, div, rems, size};

use super::Story;
use super::navigation::window_control_labels;
use crate::samples;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{Space, Width};
use crate::{
    CommandPalette, Empty, IconName, ItemMark, Label, SearchListLabels, SearchListRow, SearchListSection,
    SearchListState, SourceMark, TitleBar, TitleBarMode,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Closed,
    Empty,
    Typing,
    LinkPasted,
    LinkOpening,
    LinkStored,
    Deep,
    GithubSearching,
    GithubResults,
    NoResults,
    GithubFailed,
}

macro_rules! palette_stories {
    ($($name:literal => $state:ident, $width:expr, $height:expr;)*) => {
        vec![$(Story {
            component: "CommandPalette",
            name: $name,
            size: size(rems($width), rems($height)),
            render: |window, cx| draw(State::$state, window, cx),
        }),*]
    };
}

/// A wide window, and the narrowest the app opens (848 px: a page beside its margin); a tall one,
/// and the lowest the app opens (480 px: a dialog's width).
const WIDE: f32 = 110.;
const NARROW: f32 = 848. / 14.;
const TALL: f32 = 44.;
const LOW: f32 = 480. / 14.;

pub(super) fn stories() -> Vec<Story> {
    palette_stories! {
        "command-palette-closed" => Closed, WIDE, TALL;
        "command-palette-empty" => Empty, WIDE, TALL;
        "command-palette-typing" => Typing, WIDE, TALL;
        "command-palette-link-pasted" => LinkPasted, WIDE, TALL;
        "command-palette-link-opening" => LinkOpening, WIDE, TALL;
        "command-palette-link-stored" => LinkStored, WIDE, TALL;
        "command-palette-deep" => Deep, WIDE, TALL;
        "command-palette-github-searching" => GithubSearching, WIDE, TALL;
        "command-palette-github-results" => GithubResults, WIDE, TALL;
        "command-palette-no-results" => NoResults, WIDE, TALL;
        "command-palette-github-failed" => GithubFailed, WIDE, TALL;
        "command-palette-narrow" => Typing, NARROW, TALL;
        "command-palette-least" => Typing, NARROW, LOW;
        "command-palette-narrow-closed" => Closed, NARROW, TALL;
    }
}

// The data: real public items.

/// An item: its reference in full and as a row writes it, kind, state, title, author, when it
/// last changed.
#[derive(Clone, Copy)]
struct It {
    reference: &'static str,
    short: &'static str,
    kind: ItemType,
    state: ItemState,
    title: &'static str,
    author: &'static str,
    when: &'static str,
}

const GH: SourceIdentity = samples::GITHUB;

const fn it(
    reference: &'static str,
    short: &'static str,
    kind: ItemType,
    state: ItemState,
    title: &'static str,
    author: &'static str,
    when: &'static str,
) -> It {
    It {
        reference,
        short,
        kind,
        state,
        title,
        author,
        when,
    }
}

const RECENT: [It; 4] = [
    it(
        "podman-desktop/podman-desktop#20514",
        "podman-desktop#20514",
        ItemType::PullRequest,
        ItemState::Open,
        "fix(renderer): ignore providers without a Dashboard card in new-content dot",
        "DeviceDidWhat",
        "3d",
    ),
    it(
        "podman-container-tools/podman#30487",
        "podman#30487",
        ItemType::Issue,
        ItemState::Open,
        "podman auto-update stuck forever",
        "M1cha",
        "2d",
    ),
    it(
        "podman-desktop/podman-desktop#20440",
        "podman-desktop#20440",
        ItemType::Issue,
        ItemState::Open,
        "Podman Desktop spinner ui isnt working on Windows",
        "bmahabirbu",
        "5d",
    ),
    it(
        "podman-desktop/e2e#747",
        "podman-desktop/e2e#747",
        ItemType::PullRequest,
        ItemState::Draft,
        "feat(windows): stream remote script output into step log while awaiting",
        "ScrewTSW",
        "2d",
    ),
];

const START: [It; 5] = [
    it(
        "podman-desktop/podman-desktop#20517",
        "podman-desktop#20517",
        ItemType::PullRequest,
        ItemState::Draft,
        "test(e2e): gate packaged app startup until Playwright attaches",
        "feloy",
        "3d",
    ),
    it(
        "podman-desktop/podman-desktop#20437",
        "podman-desktop#20437",
        ItemType::Issue,
        ItemState::Open,
        "Add blocking progress bar to the Start Container button",
        "vancura",
        "5d",
    ),
    it(
        "podman-desktop/podman-desktop#20007",
        "podman-desktop#20007",
        ItemType::Issue,
        ItemState::Open,
        "feat(statusbar): redesign the start (left) section: show all providers and contexts, with overflow",
        "gastoner",
        "10d",
    ),
    it(
        "podman-desktop/podman-desktop#19883",
        "podman-desktop#19883",
        ItemType::Issue,
        ItemState::Open,
        "Podman stuck in \"starting\" state alongside disabled \"update to\" button",
        "Krinkle",
        "7w",
    ),
    it(
        "podman-desktop/podman-desktop#16845",
        "podman-desktop#16845",
        ItemType::Issue,
        ItemState::Open,
        "Starting HyperV Podman Machine via PD: Error: could not start api proxy since expected pipe is not available",
        "odockal",
        "10d",
    ),
];

const PASTED: &str = "https://github.com/podman-container-tools/podman/issues/30499";

const ISSUE_30499: It = it(
    "podman-container-tools/podman#30499",
    "podman#30499",
    ItemType::Issue,
    ItemState::Open,
    "podman run -it: closing the terminal can leave the container running (sig-proxy gives up when its `crun kill` child gets the second SIGHUP)",
    "jj1xgo",
    "1d",
);

const PR_30495: It = it(
    "podman-container-tools/podman#30495",
    "podman#30495",
    ItemType::PullRequest,
    ItemState::Open,
    "fix: respect context cancellation when waiting for systemd restart (#30487)",
    "A-RYAN-1",
    "1d",
);

/// Where a deep match is, and its text around the match.
const SNIPPETS: [(It, &str, &str); 2] = [
    (
        RECENT[1],
        "M1cha commented · 3d",
        "…That container uses this systemd restart config: [Service] Restart=always RestartMode=direct…",
    ),
    (
        PR_30495,
        "In the description",
        "Fix the systemd restart wait in Podman's auto-update implementation so it respects context cancellation.",
    ),
];

const KIND_LOCAL: It = it(
    "podman-desktop/podman-desktop#18349",
    "podman-desktop#18349",
    ItemType::Issue,
    ItemState::Open,
    "Podman Desktop unnecessarily asks for admin permissions to install kubectl / kind",
    "TheConen",
    "5mo",
);

const KIND_GITHUB: [It; 5] = [
    it(
        "podman-desktop/podman-desktop#20335",
        "podman-desktop#20335",
        ItemType::Issue,
        ItemState::Open,
        "feat(kind): implement the restart lifecycle for Kind clusters",
        "simonrey1",
        "13d",
    ),
    it(
        "podman-desktop/podman-desktop#18679",
        "podman-desktop#18679",
        ItemType::Issue,
        ItemState::Open,
        "kind cluster creation fails on WSL provider: readiness check times out on /api/v1/nodes",
        "vzhukovs",
        "4mo",
    ),
    it(
        "podman-desktop/podman-desktop#20341",
        "podman-desktop#20341",
        ItemType::PullRequest,
        ItemState::Closed,
        "feat(kind): implement the restart lifecycle for Kind clusters",
        "DeviceDidWhat",
        "19d",
    ),
    it(
        "podman-desktop/podman-desktop#19011",
        "podman-desktop#19011",
        ItemType::PullRequest,
        ItemState::Closed,
        "fix(kind): select container connection for cluster creation",
        "goutamadwant",
        "2mo",
    ),
    it(
        "podman-desktop/podman-desktop#18969",
        "podman-desktop#18969",
        ItemType::Issue,
        ItemState::Closed,
        "Skip Kind cluster creation with custom config file when using CDP runner",
        "odockal",
        "3mo",
    ),
];

/// What is typed in each state.
fn query(state: State) -> &'static str {
    match state {
        State::Closed | State::Empty => "",
        State::Typing => "start",
        State::LinkPasted | State::LinkOpening | State::LinkStored => PASTED,
        State::Deep => "systemd restart",
        State::GithubSearching | State::GithubResults | State::GithubFailed => "kind cluster",
        State::NoResults => "tray icon on wayland",
    }
}

/// Where each word of `query` is in `text`, ignoring case: the owner's matching, not the
/// palette's.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.starts_with("https://") {
        return Vec::new();
    }
    let lower = text.to_ascii_lowercase();
    let mut found: Vec<Range<usize>> = Vec::new();
    for word in query.split_whitespace().map(str::to_ascii_lowercase) {
        let mut from = 0;
        while let Some(at) = lower[from..].find(&word) {
            found.push(from + at..from + at + word.len());
            from += at + word.len();
        }
    }
    found.sort_by_key(|range| range.start);
    found
}

fn state_word(state: ItemState) -> Option<&'static str> {
    match state {
        ItemState::Draft => Some("draft"),
        ItemState::Closed => Some("closed"),
        ItemState::Merged => Some("merged"),
        _ => None,
    }
}

/// An item as a result: its mark, its title, then where it is, its state, who and when.
fn item(item: It, query: &str, note: Option<&str>) -> SearchListRow {
    let mut facts = vec![item.short];
    facts.extend(state_word(item.state));
    facts.push(item.author);
    facts.push(item.when);
    facts.extend(note);
    let label = format!("{}, {}", item.reference, item.title);
    SearchListRow::new(item.title)
        .title_matches(matches(item.title, query))
        .detail(facts.join(" · "))
        .media(move |_, _| ItemMark::new(item.kind, item.state, GH))
        .label(label)
}

fn keys(keys: &'static str) -> Keystroke {
    Keystroke::parse(keys).expect("a keystroke")
}

fn command(icon: IconName, title: &'static str, detail: &'static str, query: &str) -> SearchListRow {
    SearchListRow::new(title)
        .icon(icon)
        .title_matches(matches(title, query))
        .detail(detail)
}

/// The searches of the forges, for what is typed: only when chosen.
fn forges(query: &str) -> SearchListSection {
    let search = |id: &'static str, source: SourceIdentity, name: &str| {
        SearchListRow::new(format!("Search {name} for “{query}”"))
            .detail(format!("Asks {name}: nothing is sent before you choose it"))
            .media(move |_, _| SourceMark::new(id, source))
    };
    SearchListSection::new("forges")
        .title("Search the forges")
        .row(search("search-github", samples::GITHUB, "GitHub"))
        .row(search("search-gitlab", samples::GITLAB, "GitLab"))
        .row(search("search-jira", samples::JIRA, "Jira"))
}

/// The groups of `state`, how many results there are in words, and the one the arrows are on.
fn groups(state: State) -> (Vec<SearchListSection>, &'static str, usize) {
    let q = query(state);
    match state {
        State::Closed | State::Empty => (
            vec![
                RECENT
                    .iter()
                    .fold(SearchListSection::new("recent").title("Recent"), |group, it| {
                        group.row(item(*it, q, None))
                    }),
                SearchListSection::new("commands")
                    .title("Commands")
                    .row(command(
                        IconName::MessageSquarePlus,
                        "Start a session about podman-desktop#20514",
                        "The open tab",
                        q,
                    ))
                    .row(command(IconName::Inbox, "Go to the inbox", "Places", q).shortcut(keys("ctrl-1")))
                    .row(command(IconName::Bot, "Go to the agents", "Places", q).shortcut(keys("ctrl-2")))
                    .row(command(IconName::LayoutDashboard, "Go to the views", "Places", q).shortcut(keys("ctrl-3")))
                    .row(command(IconName::PanelLeft, "Hide the side panel", "Window", q).shortcut(keys("ctrl-b")))
                    .row(command(IconName::Settings, "Open the settings", "Settings", q).shortcut(keys("ctrl-,"))),
            ],
            "10 results",
            0,
        ),
        State::Typing => (
            vec![
                SearchListSection::new("commands")
                    .title("Commands")
                    .count("2")
                    .row(command(
                        IconName::MessageSquarePlus,
                        "Start a session about podman-desktop#20514",
                        "The open tab",
                        q,
                    ))
                    .row(command(IconName::Bot, "Start a new session", "Agents", q)),
                START.iter().fold(
                    SearchListSection::new("items").title("Items").count("5"),
                    |group, it| group.row(item(*it, q, None)),
                ),
                forges(q),
            ],
            "10 results",
            0,
        ),
        // Not stored: nothing is read before it is opened.
        State::LinkPasted => (vec![link(None)], "1 result", 0),
        // Opened (Enter): read from GitHub now.
        State::LinkOpening => (vec![link(Some("Reading it from GitHub…"))], "Reading the link", 0),
        State::LinkStored => (
            vec![
                SearchListSection::new("link")
                    .title("Link")
                    .row(item(ISSUE_30499, q, None)),
            ],
            "1 result",
            0,
        ),
        State::Deep => deep(q),
        State::GithubSearching | State::GithubResults | State::GithubFailed => github(state, q),
        State::NoResults => (vec![forges(q)], "No match, 3 searches", 0),
    }
}

/// A pasted link to an item not stored: what it points to, read from its forge only once it is
/// opened, `waiting` while it is.
fn link(waiting: Option<&'static str>) -> SearchListSection {
    let row = SearchListRow::new("Open podman-container-tools/podman#30499")
        .icon(IconName::Link)
        .detail("github.com · read from GitHub when you open it");
    let row = match waiting {
        Some(text) => row.waiting(text),
        None => row,
    };
    SearchListSection::new("link").title("Link").row(row)
}

/// A match deep in descriptions and comments, under an item's.
fn deep(q: &str) -> (Vec<SearchListSection>, &'static str, usize) {
    let snippets = SNIPPETS.iter().fold(
        SearchListSection::new("text")
            .title("In descriptions and comments")
            .count("2"),
        |group, (it, place, text)| {
            let detail = format!("{place}: {text}");
            group.row(
                SearchListRow::new(it.title)
                    .detail_matches(matches(&detail, q))
                    .detail(detail)
                    .detail_icon(IconName::MessageSquare)
                    .media(move |_, _| ItemMark::new(it.kind, it.state, GH))
                    .label(format!("{}, {}, {place}", it.reference, it.title)),
            )
        },
    );
    (
        vec![
            SearchListSection::new("items")
                .title("Items")
                .count("1")
                .row(item(PR_30495, q, None)),
            snippets,
            forges(q),
        ],
        "6 results",
        1,
    )
}

/// The local items and GitHub's answer: coming, answered, or failing.
fn github(state: State, q: &str) -> (Vec<SearchListSection>, &'static str, usize) {
    let local = SearchListSection::new("items")
        .title("Items")
        .count("1")
        .row(item(KIND_LOCAL, q, None));
    let github = SearchListSection::new("github").title("GitHub");
    let (github, status, selected) = match state {
        State::GithubSearching => (github.waiting("Searching GitHub…", 3), "1 result, searching GitHub", 0),
        State::GithubResults => (
            KIND_GITHUB
                .iter()
                .fold(github.count("133"), |group, it| {
                    group.row(item(*it, q, Some("not in your inbox")))
                })
                .row(SearchListRow::new("See all 133 on GitHub").icon(IconName::ExternalLink)),
            "7 results, 133 on GitHub",
            1,
        ),
        _ => (
            github.problem(
                "GitHub refused the search: its rate limit is used up until 14:32.",
                "Try again",
                |_, _| {},
            ),
            "1 result, GitHub failed",
            0,
        ),
    };
    (vec![local, github], status, selected)
}

/// The window's content under the bar, which the results hang over: an inbox's rows.
fn content(cx: &App) -> impl IntoElement {
    let rows = RECENT.iter().chain(START.iter()).map(|it| {
        div()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Md)
            .py(Space::Sm)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(ItemMark::new(it.kind, it.state, GH))
            .child(Label::new(it.title))
            .child(Label::secondary(it.short))
    });
    div().flex_1().bg(cx.theme().background).children(rows)
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Search commands and items".into(),
        results: "Results".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

/// The title bar with the palette in its middle, over the window's canvas.
fn draw(state: State, window: &mut Window, cx: &mut App) -> AnyElement {
    let key: SharedString = format!("command-palette-{}", state as u8).into();
    let (groups, status, selected) = groups(state);
    let palette = window.use_keyed_state(key, cx, move |window, cx| {
        let mut palette = SearchListState::new("Type a command or an item, or paste a link", window, cx);
        palette.set_query(query(state), window, cx);
        palette
    });
    // After what typing the query did: the results open (or not), the arrows on one.
    palette.update(cx, |palette, cx| {
        palette.set_open(state != State::Closed, cx);
        palette.select(selected, cx);
    });
    let q = query(state);
    let palette = groups
        .into_iter()
        .fold(
            CommandPalette::new("palette", &palette, labels()),
            CommandPalette::section,
        )
        .status(status)
        .shortcut(keys("ctrl-k"))
        .when(state == State::NoResults, |palette| {
            palette.empty(move |_, _| {
                Empty::new("nothing", IconName::Search, format!("Nothing matches “{q}”"))
                    .description("No command, and no title, description or comment in your items.")
            })
        })
        .w(Width::Reading.rems())
        .max_w_full();
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(cx.surfaces().canvas)
        .child(
            TitleBar::new("window-bar", "Gargouille", window_control_labels())
                .mode(TitleBarMode::ClientSide)
                .center(palette),
        )
        .child(content(cx))
        .into_any_element()
}
