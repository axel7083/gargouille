//! Where a new session runs, picked under its composer: the setting's button opens its choices
//! found by typing. Open with nothing typed (the scratch folder, current, then the clones), typing
//! (the clones that match, then the repositories on GitHub to clone), and nothing found. Real
//! public repositories; the paths are plausible ones.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::tokens::Space;
use crate::{
    Cut, Empty, IconName, SearchList, SearchListLabels, SearchListRow, SearchListState, SessionSetting, SourceMark,
};

/// The clones on this machine, and where.
const CLONES: [(&str, &str); 4] = [
    ("podman-desktop/podman-desktop", "~/src/podman-desktop"),
    ("podman-container-tools/podman", "~/src/podman"),
    ("containers/crun", "~/src/crun"),
    ("kubernetes-sigs/kind", "~/go/src/sigs.k8s.io/kind"),
];

/// What GitHub finds for "kube" among the repositories not cloned yet.
const ON_GITHUB: [&str; 2] = ["kubernetes/kubernetes", "kubernetes-sigs/kubebuilder"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Typing,
    Nothing,
}

macro_rules! session_setting_stories {
    ($($name:literal => $state:ident;)*) => {
        vec![$(Story {
            component: "SessionSetting",
            name: $name,
            size: size(rems(34.), rems(26.)),
            render: |window, cx| draw(State::$state, window, cx),
        }),*]
    };
}

pub(super) fn stories() -> Vec<Story> {
    session_setting_stories! {
        "session-setting-search" => Open;
        "session-setting-search-typing" => Typing;
        "session-setting-search-nothing" => Nothing;
    }
}

/// What is typed in each state.
fn query(state: State) -> &'static str {
    match state {
        State::Open => "",
        State::Typing => "kube",
        State::Nothing => "xyzzy",
    }
}

/// Where `query` is in `text`, ignoring case: the owner's matching, by name only.
fn matches(text: &str, query: &str, from: usize) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower = text.to_ascii_lowercase();
    lower
        .match_indices(&query.to_ascii_lowercase())
        .map(|(at, found)| from + at..from + at + found.len())
        .collect()
}

/// The rows for what is typed: the scratch folder and every clone with nothing typed; the clones
/// whose name matches then the repositories GitHub found, to clone, once something is.
fn rows(q: &str) -> Vec<SearchListRow> {
    let scratch = q.is_empty().then(|| {
        SearchListRow::new("Scratch folder")
            .icon(IconName::Folder)
            .checked(true)
            .label("Scratch folder, current")
    });
    let clones = CLONES
        .iter()
        .filter(|(name, _)| q.is_empty() || name.contains(q))
        .map(|(name, path)| {
            SearchListRow::new(*name)
                .title_matches(matches(name, q, 0))
                .detail(*path)
                .detail_cut(Cut::Middle)
                .media(|_, _| SourceMark::new("GitHub", samples::GITHUB))
                .label(format!("{name}, in {path}"))
        });
    let to_clone = ON_GITHUB.iter().filter(|_| q == "kube").map(|name| {
        let title = format!("Clone {name}");
        SearchListRow::new(title.clone())
            .title_matches(matches(name, q, "Clone ".len()))
            .icon(IconName::Download)
            .detail("On GitHub")
    });
    scratch.into_iter().chain(clones).chain(to_clone).collect()
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Find a repository".into(),
        results: "Where it runs".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

/// The setting under a composer's start edge, its choices open.
fn draw(state: State, window: &mut Window, cx: &mut App) -> AnyElement {
    let key: SharedString = format!("session-setting-search-{}", state as u8).into();
    let list = window.use_keyed_state(key, cx, move |window, cx| {
        let mut list = SearchListState::new("Find a repository, or paste its name", window, cx);
        list.set_query(query(state), window, cx);
        list
    });
    let q = query(state);
    let status: SharedString = match rows(q).len() {
        0 => "No match".into(),
        1 => "1 result".into(),
        count => format!("{count} results").into(),
    };
    let content = {
        let list = list.clone();
        move |_: &mut Window, _: &mut App| {
            let rows = rows(q);
            let list = SearchList::new("places", &list, labels()).status(status.clone());
            // Nothing found, said in place of the list.
            if rows.is_empty() {
                list.empty(move |_, _| Empty::new("nothing", IconName::Search, format!("No repository matches “{q}”")))
            } else {
                list.rows(rows)
            }
        }
    };
    div()
        .p(Space::Sm)
        .child(
            SessionSetting::new("place", "Where it runs", IconName::Folder, "Scratch folder")
                .search(&list, content)
                .default_open(),
        )
        .into_any_element()
}
