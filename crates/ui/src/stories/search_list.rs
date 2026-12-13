//! The search list on its own, as a picker holds it in a popover: flat with an action among the
//! results, in sections, a section coming, one failing, nothing found. Real public repositories
//! and items, as GitHub listed them on 13 December 2026.

use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::tokens::Space;
use crate::{
    Empty, IconName, ItemMark, SearchList, SearchListLabels, SearchListRow, SearchListSection, SearchListState,
    SourceMark,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Flat,
    Sections,
    Waiting,
    Problem,
    Nothing,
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
        "search-list-sections" => Sections;
        "search-list-waiting" => Waiting;
        "search-list-problem" => Problem;
        "search-list-nothing" => Nothing;
    }
}

const REPOSITORIES: [(&str, &str); 4] = [
    ("podman-container-tools/podman", "GitHub · in your inbox"),
    ("podman-desktop/podman-desktop", "GitHub · in your inbox"),
    ("podman-desktop/e2e", "GitHub"),
    ("podman-desktop/extension-bootc", "GitHub"),
];

/// What is typed in each state.
fn query(state: State) -> &'static str {
    match state {
        State::Flat | State::Waiting | State::Problem => "podman",
        State::Sections => "auto-update",
        State::Nothing => "containers/podman",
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
    SearchListRow::new(name)
        .title_matches(matches(name, query))
        .detail(detail)
        .media(move |_, _| SourceMark::new(name, samples::GITHUB))
}

/// The action a picker offers among the results: a plain result.
fn clone(name: &str) -> SearchListRow {
    SearchListRow::new(format!("Clone {name}")).icon(IconName::FolderGit2)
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
        State::Sections => list
            .section(
                SearchListSection::new("items").title("Items").count("2").row(
                    SearchListRow::new("podman auto-update stuck forever")
                        .title_matches(matches("podman auto-update stuck forever", q))
                        .detail("podman#30487 · M1cha · 2d")
                        .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                        .label("podman-container-tools/podman#30487, podman auto-update stuck forever"),
                ),
            )
            .section(
                SearchListSection::new("commands")
                    .title("Commands")
                    .row(SearchListRow::new("Go to the inbox").icon(IconName::Inbox)),
            )
            .status("2 results"),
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
        State::Nothing => list
            .empty(move |_, _| Empty::new("nothing", IconName::Search, format!("No repository matches “{q}”")))
            .rows([clone(q)])
            .status("No match, 1 action"),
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
        let mut list = SearchListState::new("Find a repository, or paste its name", window, cx);
        list.set_query(query(state), window, cx);
        list
    });
    list.update(cx, |list, cx| {
        list.set_open(true, cx);
        list.select(0, cx);
    });
    div()
        .w(rems(28.))
        .p(Space::Xs)
        .popover_style(cx)
        .child(draw_list(state, SearchList::new("repositories", &list, labels())))
        .into_any_element()
}
