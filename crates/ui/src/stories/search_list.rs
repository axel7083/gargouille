//! The search list on its own, as a picker holds it in a popover: flat with an action among the
//! results and the current one checked, rows led by an icon or a mark with their titles lined up
//! and paths cut in their middle, in sections, a section coming, one failing, nothing
//! found, a match deep in a comment, a pasted link looked up; and hanging from its field, as the
//! command palette's, commands with their keys. Real public repositories and items, as GitHub
//! listed them on 13 December 2026.

use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Keystroke, SharedString, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::tokens::Space;
use crate::{
    Cut, Empty, IconName, ItemMark, Kbd, SearchList, SearchListLabels, SearchListRow, SearchListSection,
    SearchListState, SourceMark,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Flat,
    Mixed,
    Sections,
    Waiting,
    Problem,
    Nothing,
    Deep,
    Link,
    Hanging,
}

macro_rules! search_list_stories {
    ($($name:literal => $state:ident;)*) => {
        vec![$(Story {
            component: "SearchList",
            name: $name,
            size: size(rems(30.), rems(26.)),
            render: |window, cx| draw(State::$state, window, cx),
        }),*]
    };
}

pub(super) fn stories() -> Vec<Story> {
    search_list_stories! {
        "search-list-flat" => Flat;
        "search-list-mixed" => Mixed;
        "search-list-sections" => Sections;
        "search-list-waiting" => Waiting;
        "search-list-problem" => Problem;
        "search-list-nothing" => Nothing;
        "search-list-deep" => Deep;
        "search-list-link" => Link;
        "search-list-hanging" => Hanging;
    }
}

const REPOSITORIES: [(&str, &str); 4] = [
    ("podman-container-tools/podman", "GitHub · in your inbox"),
    ("podman-desktop/podman-desktop", "GitHub · in your inbox"),
    ("podman-desktop/e2e", "GitHub"),
    ("podman-desktop/extension-bootc", "GitHub"),
];

/// A title longer than any row.
const LONG: &str = "podman run -it: closing the terminal can leave the container running (sig-proxy gives up when its `crun kill` child gets the second SIGHUP)";

/// A link pasted in the field.
const LINK: &str = "https://github.com/podman-container-tools/podman/issues/30499";

/// What is typed in each state.
fn query(state: State) -> &'static str {
    match state {
        State::Flat | State::Sections | State::Waiting | State::Problem => "podman",
        State::Nothing => "containers/podman",
        State::Deep => "systemd restart",
        State::Link => LINK,
        State::Mixed | State::Hanging => "",
    }
}

/// Where `query` is in `text`, ignoring case: the owner's matching, not the list's.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    let word = query.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&word) {
        found.push(from + at..from + at + word.len());
        from += at + word.len();
    }
    found
}

fn repository(name: &'static str, detail: &'static str, query: &str) -> SearchListRow {
    // The current one: a picker's choice.
    let current = name == "podman-desktop/podman-desktop";
    SearchListRow::new(name)
        .checked(current)
        .label(if current {
            format!("{name}, current")
        } else {
            name.to_owned()
        })
        .title_matches(matches(name, query))
        .detail(detail)
        .media(move |_, _| SourceMark::new(name, samples::GITHUB))
}

/// The action a picker offers among the results: a plain result.
fn clone(name: &str) -> SearchListRow {
    SearchListRow::new(format!("Clone {name}")).icon(IconName::FolderGit2)
}

/// Clones, each where it is on the disk: a path longer than its row.
const CLONES: [(&str, &str); 3] = [
    (
        "podman-desktop/extension-bootc",
        "~/Documents/projects/go/src/github.com/podman-desktop/extension-bootc",
    ),
    (
        "podman-container-tools/podman",
        "~/Documents/projects/go/src/github.com/podman-container-tools/podman",
    ),
    ("kubernetes-sigs/kind", "~/go/src/sigs.k8s.io/kind"),
];

/// A picker's rows, each led by something else: an icon, a source's smaller mark. Their titles
/// line up; the paths are cut in their middle, so the name at their end shows.
fn mixed() -> Vec<SearchListRow> {
    let scratch = SearchListRow::new("Scratch folder")
        .icon(IconName::Folder)
        .checked(true)
        .label("Scratch folder, current");
    let clones = CLONES.iter().map(|(name, path)| {
        SearchListRow::new(*name)
            .detail(*path)
            .detail_cut(Cut::Middle)
            .media(move |_, _| SourceMark::new(*name, samples::GITHUB))
    });
    let action = SearchListRow::new("Clone containers/crun")
        .icon(IconName::Download)
        .detail("On GitHub");
    std::iter::once(scratch).chain(clones).chain([action]).collect()
}

/// The rows of `state`, how many there are in words, and the one the arrows are on.
fn draw_list(state: State, list: SearchList) -> SearchList {
    let q = query(state);
    let repositories = || REPOSITORIES.iter().map(|(name, detail)| repository(name, detail, q));
    match state {
        State::Flat => list
            .rows(repositories())
            .rows([clone("podman-container-tools/podman")])
            .status("5 results"),
        State::Mixed => list.rows(mixed()).status("5 results"),
        State::Sections => list
            .section(
                SearchListSection::new("items")
                    .title("Items")
                    .count("2")
                    .row(
                        SearchListRow::new("podman auto-update stuck forever")
                            .title_matches(matches("podman auto-update stuck forever", q))
                            .detail("podman#30487 · M1cha · 2d")
                            .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                            .label("podman-container-tools/podman#30487, podman auto-update stuck forever"),
                    )
                    .row(
                        // Longer than the row: it truncates.
                        SearchListRow::new(LONG)
                            .title_matches(matches(LONG, q))
                            .detail("podman#30499 · jj1xgo · 1d")
                            .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                            .label(format!("podman-container-tools/podman#30499, {LONG}")),
                    ),
            )
            .section(
                SearchListSection::new("actions")
                    .title("Actions")
                    .row(clone("podman-container-tools/podman")),
            )
            .status("3 results"),
        State::Waiting => list
            .rows(repositories().take(2))
            .section(
                SearchListSection::new("github")
                    .title("GitHub")
                    .waiting("Searching GitHub…", 2),
            )
            .status("2 results, searching GitHub"),
        State::Problem => list
            .rows(repositories().take(2))
            .section(SearchListSection::new("github").title("GitHub").problem(
                "GitHub refused the search: its rate limit is used up until 14:32.",
                "Try again",
                |_, _| {},
            ))
            .status("2 results, GitHub failed"),
        State::Deep | State::Link => draw_palette_like(state, list, q),
        // Open, Escape at the field's end: what leaves it.
        State::Hanging => draw_palette_like(
            state,
            list.trailing(Kbd::new("escape", Keystroke::parse("escape").expect("a keystroke"))),
            q,
        ),
        State::Nothing => list
            .empty(move |_, _| Empty::new("nothing", IconName::Search, format!("No repository matches “{q}”")))
            .rows([clone(q)])
            .status("No match, 1 action"),
    }
}

/// The states closer to the command palette's: a match deep in a comment, a pasted link looked
/// up, hanging from its field with commands and their keys.
fn draw_palette_like(state: State, list: SearchList, q: &str) -> SearchList {
    match state {
        State::Deep => {
            // Its owner cuts the text around the match, so the match is in sight; the comment's
            // line breaks read as spaces.
            let text = "M1cha · 3d: …uses this systemd restart config:\n\n[Service]\nRestart=always…";
            let matches: Vec<_> = q.split(' ').flat_map(|word| matches(text, word)).collect();
            list.section(
                SearchListSection::new("text")
                    .title("In descriptions and comments")
                    .count("1")
                    .row(
                        SearchListRow::new("podman auto-update stuck forever")
                            .detail(text)
                            .detail_matches(matches)
                            .detail_icon(IconName::MessageSquare)
                            .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                            .label("podman-container-tools/podman#30487, podman auto-update stuck forever, M1cha's comment"),
                    ),
            )
            .status("1 result")
        }
        State::Link => list
            .section(
                SearchListSection::new("link").title("Link").row(
                    SearchListRow::new("podman#30499")
                        .icon(IconName::Link)
                        .detail("github.com · a pasted link")
                        .waiting("Looking it up…")
                        .label("Open podman-container-tools/podman#30499, looking it up"),
                ),
            )
            .status("Looking up the link"),
        State::Hanging => list
            .hanging()
            .section(
                SearchListSection::new("recent").title("Recent").row(
                    SearchListRow::new("podman auto-update stuck forever")
                        .detail("podman#30487 · M1cha · 2d")
                        .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB)),
                ),
            )
            .section(
                SearchListSection::new("commands")
                    .title("Commands")
                    .row(
                        SearchListRow::new("Go to the inbox")
                            .icon(IconName::Inbox)
                            .shortcut(Keystroke::parse("ctrl-1").expect("a keystroke")),
                    )
                    .row(
                        SearchListRow::new("Go to the agents")
                            .icon(IconName::Bot)
                            .shortcut(Keystroke::parse("ctrl-2").expect("a keystroke")),
                    ),
            )
            .status("3 results"),
        _ => list,
    }
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Repository".into(),
        results: "Repositories".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

/// The list in a popover's box, typed into, the arrows on its first result.
fn draw(state: State, window: &mut Window, cx: &mut App) -> AnyElement {
    let key: SharedString = format!("search-list-{}", state as u8).into();
    let list = window.use_keyed_state(key, cx, move |window, cx| {
        let placeholder = if state == State::Hanging {
            "Type a command or search"
        } else {
            "Find a repository, or paste its name"
        };
        let mut list = SearchListState::new(placeholder, window, cx);
        list.set_query(query(state), window, cx);
        list
    });
    list.update(cx, |list, cx| {
        list.set_open(true, cx);
        list.select(0, cx);
    });
    let list = draw_list(state, SearchList::new("repositories", &list, labels()));
    if state == State::Hanging {
        // A field in sight, its results over what is below.
        return div().w(rems(28.)).child(list).into_any_element();
    }
    div()
        .w(rems(28.))
        .p(Space::Xs)
        .popover_style(cx)
        .child(list)
        .into_any_element()
}
