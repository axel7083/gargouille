//! Mockups, round 2 (#112): views, on real public data.
//!
//! A view is a saved query over what Gargouille's feeds bring: GitHub notifications and Project
//! boards, GitLab to-do items and merge requests to review, Jira queries, filters and boards. It
//! filters on what an item carries (its source, repository or project, type, state, author and
//! whether a bot, labels, why a feed brought it, its care, its board column) and shows the result
//! as a list in groups, or as a board when a board feed gives the columns.
//!
//! Four ideas of where views live, and three ways to make one:
//! - **A, each view in its tab:** the Views place lists them; a view opens as a tab, a list or a
//!   board, the selected item's facts on the right.
//! - **B, a view is a list like the inbox:** opening a view turns the side panel into its list;
//!   the centre keeps the open item.
//! - **C, views switch the inbox:** the inbox's title is a menu of views, the pinned ones a row
//!   of toggles under it.
//! - **D, an overview:** every view as a short section of one page.
//! - Making one: a dialog of sources, filters, grouping and display; the same filled in from a
//!   sentence by the model (with a provider, #40); a filter bar that suggests as you type.
//!
//! The items are real (gargouille's pull requests, glab's merge requests, Apache Kafka's
//! tickets, GitHub's public roadmap board, read on 2026-12-08); third parties' usernames are left
//! out. Where the engine has no data (a Jira query's status names, an item's assignee), the
//! mockups do without it.

use gargouille_model::{ItemState, ItemType, SourceIdentity};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, FontWeight, SharedString, Window, div, rems, rgb};

use super::Story;
use super::fake::{column, item_menu, tool};
use super::frame::{frame, panel, window_size};
use crate::samples;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, Card, Checkbox, DescriptionList, Dialog, DocumentHead, DropdownMenu, Field, GroupedList,
    IconName, IndexPath, Input, InputState, Island, ItemMark, ItemRow, Label, LabelTag, ListGroup, Menu, MenuItem,
    Popover, RelativeTime, SearchableVec, Select, SelectState, Separator, SidePanel, SidebarItem, SourceMark,
    Suggestion, SuggestionList, Tab, TabBar, TabVariant, Tag, Toggle, ToggleGroup,
};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: window_size(),
        render,
    };
    vec![
        story("views-a-list", a_list),
        story("views-a-board", a_board),
        story("views-b-list-in-panel", b_list_in_panel),
        story("views-c-inbox-switch", c_inbox_switch),
        story("views-c-inbox-switch-open", c_inbox_switch_open),
        story("views-d-overview", d_overview),
        story("views-new", new_view),
        story("views-new-described", new_view_described),
        story("views-filter-bar", filter_bar),
    ]
}

/// An element id made of two names, for ids built in a loop or by a helper.
fn eid(a: &str, b: &str) -> ElementId {
    ElementId::Name(format!("{a}-{b}").into())
}

// Real items, read on 2026-12-08.

/// One item as a list shows it: what the engine stores of it.
#[derive(Clone, Copy)]
struct Real {
    source: SourceIdentity,
    item_type: ItemType,
    state: ItemState,
    reference: &'static str,
    title: &'static str,
    /// The second line: who and why, from what the item and its feed carry.
    meta: &'static str,
    time: &'static str,
}

const fn real(
    source: SourceIdentity,
    item_type: ItemType,
    state: ItemState,
    reference: &'static str,
    title: &'static str,
    meta: &'static str,
    time: &'static str,
) -> Real {
    Real {
        source,
        item_type,
        state,
        reference,
        title,
        meta,
        time,
    }
}

/// gargouille's open pull requests: the user's, then the bots'.
const GARGOUILLE_MINE: [Real; 4] = [
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#268",
        "feat(ui): what is open as a page, its margin beside the conversation",
        "You opened it",
        "today",
    ),
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#266",
        "feat(app): an item's tab with the design system's panel (#176)",
        "You opened it",
        "1d",
    ),
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#78",
        "docs(releasing): from the merge to a published release",
        "You opened it",
        "6d",
    ),
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Draft,
        "axel7083/gargouille#66",
        "docs(guidelines): every pull request gets an adversarial review",
        "You opened it · draft",
        "6d",
    ),
];

const GARGOUILLE_BOTS: [Real; 3] = [
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#83",
        "chore(release): v0.2.0",
        "gargouille-release (bot)",
        "today",
    ),
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#267",
        "chore(deps): update awalsh128/cache-apt-pkgs-action action to v2.0.4",
        "renovate (bot)",
        "1d",
    ),
    real(
        samples::GITHUB,
        ItemType::PullRequest,
        ItemState::Open,
        "axel7083/gargouille#255",
        "fix(deps): update cargo-packager-updater digest to 6f35e54",
        "renovate (bot)",
        "1d",
    ),
];

/// glab's merge requests, as the "Merge requests to review" feed would bring them.
const GLAB_REVIEWS: [Real; 6] = [
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Open,
        "gitlab-org/cli!4676",
        "feat(token): add --update-variable to token rotate",
        "Review requested",
        "today",
    ),
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Open,
        "gitlab-org/cli!4674",
        "fix(view): handle nil author in mr and issue view previews",
        "Review requested",
        "today",
    ),
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Open,
        "gitlab-org/cli!4683",
        "fix(dependency-firewall): recognize downloads/ as a gem download directory",
        "Review requested",
        "today",
    ),
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Open,
        "gitlab-org/cli!4681",
        "chore(deps): update module charm.land/glamour/v2 to v2.1.0",
        "gitlab-dependency-update-bot · review requested",
        "today",
    ),
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Draft,
        "gitlab-org/cli!4682",
        "Draft: feat(api): add --jq to filter JSON responses",
        "Review requested · draft",
        "today",
    ),
    real(
        samples::GITLAB,
        ItemType::MergeRequest,
        ItemState::Draft,
        "gitlab-org/cli!4666",
        "Draft: feat: add a FIPS 140-3 build of glab to the release",
        "Review requested · draft",
        "1d",
    ),
];

/// `project = KAFKA AND component = streams AND resolution = Unresolved ORDER BY updated DESC`:
/// 665 tickets, the first ones in the query's order. A query gives no status names (a board
/// does), so the list keeps the query's order.
const KAFKA_STREAMS: [Real; 10] = [
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-21592",
        "Improve kafka-streams-groups --describe offsets output",
        "Watching",
        "1d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-14040",
        "input-buffer-bytes-total metric is stale after PartitionGroup#clear() and partition removal",
        "Watching",
        "1d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-20540",
        "StreamsGroupHeartbeatRequestManager MAY cause a busy loop in AsyncKafkaConsumer when UNSUBSCRIBED",
        "Watching",
        "1d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-20171",
        "Support regular expression topic patterns for streams groups",
        "Watching · kip1071",
        "1d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-21740",
        "TimeoutException from partitionsFor() at a sink with a partitioner goes to the ProcessingExceptionHandler instead of being retried under task.timeout.ms",
        "Watching",
        "1d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-21188",
        "Merging topics with different partition counts leaves some records unprocessed under the Streams Rebalance Protocol",
        "Watching",
        "2d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-15595",
        "Session window aggregate drops records headers",
        "Watching",
        "2d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-21696",
        "Update input partitions for existing standby and warm-up tasks on reassignment",
        "Watching",
        "2d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-21754",
        "Streams task-level metric `cache-size-bytes-total` reports one store's cache size instead of the task total",
        "Watching",
        "3d",
    ),
    real(
        samples::JIRA,
        ItemType::Ticket,
        ItemState::Open,
        "KAFKA-16338",
        "Removed Deprecated configs from StreamsConfig",
        "Watching",
        "3d",
    ),
];

/// A card of GitHub's public roadmap (github.com/orgs/github/projects/4247).
struct Roadmap {
    number: &'static str,
    title: &'static str,
    labels: &'static [&'static str],
}

const ROADMAP: [(&str, usize, [Roadmap; 3]); 4] = [
    (
        "Up Next",
        115,
        [
            Roadmap {
                number: "github/roadmap#166",
                title: "Push Protections (Beta)",
                labels: &["cloud", "Preview"],
            },
            Roadmap {
                number: "github/roadmap#123",
                title: "GitHub Packages: generic package support (beta)",
                labels: &["cloud", "packages"],
            },
            Roadmap {
                number: "github/roadmap#120",
                title: "GitHub Packages: Helm Chart support (GA)",
                labels: &["GA", "packages"],
            },
        ],
    ),
    (
        "Exploring",
        33,
        [
            Roadmap {
                number: "github/roadmap#1086",
                title: "Cross-repository milestones [GA]",
                labels: &["Enterprise", "GHES 3.23"],
            },
            Roadmap {
                number: "github/roadmap#1216",
                title: "Support splitting out composite action steps [GA]",
                labels: &["Enterprise", "Team"],
            },
            Roadmap {
                number: "github/roadmap#1266",
                title: "Code scanning alerts link to GitHub Issues to facilitate collaboration and work management [GA]",
                labels: &["GHAS", "Team"],
            },
        ],
    ),
    (
        "Shipped",
        148,
        [
            Roadmap {
                number: "github/roadmap#959",
                title: "Custom Images [GA]",
                labels: &["cloud", "GA"],
            },
            Roadmap {
                number: "github/roadmap#802",
                title: "Code scanning with CodeQL supports Ruby 3.3",
                labels: &["GA", "codeql"],
            },
            Roadmap {
                number: "github/roadmap#773",
                title: "GitHub Actions configuration variables - GA",
                labels: &["actions", "GA"],
            },
        ],
    ),
    (
        "Paused",
        27,
        [
            Roadmap {
                number: "github/roadmap#1093",
                title: "Report code scanning status information at the organisation level [GA]",
                labels: &["Enterprise", "GHAS"],
            },
            Roadmap {
                number: "github/roadmap#600",
                title: "Fine-grained PATs can access open source repos [GA]",
                labels: &["GA", "Enterprise"],
            },
            Roadmap {
                number: "github/roadmap#601",
                title: "Outside Collaborator support for Fine-grained PATs [GA]",
                labels: &["Enterprise"],
            },
        ],
    ),
];

// Rows, lists and the frame.

/// The rows of `items`, `selected` (by reference) highlighted, bots' muted when `muted`.
fn rows(prefix: &'static str, items: &[Real], selected: Option<&str>, muted: bool) -> Vec<AnyElement> {
    items
        .iter()
        .map(|item| {
            ItemRow::new(eid(prefix, item.reference), item.item_type, item.state, item.title)
                .source(item.source)
                .reference(item.reference)
                .meta(item.meta)
                .time(RelativeTime::new(
                    eid(prefix, &format!("{}-time", item.reference)),
                    item.time,
                    "8 December 2026",
                ))
                .selected(selected == Some(item.reference))
                .muted(muted)
                .context_menu(item_menu)
                .into_any_element()
        })
        .collect()
}

/// A view in the Views place's list: its icon or source mark, name and count.
struct ViewEntry {
    id: &'static str,
    name: &'static str,
    icon: IconName,
    count: Option<usize>,
}

/// The views, in groups: Gargouille's own, then the user's.
fn view_groups() -> [(&'static str, Vec<ViewEntry>); 3] {
    let entry = |id, name, icon, count| ViewEntry { id, name, icon, count };
    [
        (
            "Built in",
            vec![
                entry("review-requests", "Review requests", IconName::Eye, Some(6)),
                entry("authored", "Authored by me", IconName::GitPullRequest, Some(4)),
                entry("assigned", "Assigned to me", IconName::ListChecks, None),
            ],
        ),
        (
            "Work",
            vec![
                entry("glab", "glab reviews", IconName::GitMerge, Some(6)),
                entry("kafka", "Kafka Streams", IconName::Ticket, Some(665)),
            ],
        ),
        (
            "Personal",
            vec![
                entry("gargouille", "gargouille", IconName::FolderGit2, Some(7)),
                entry("roadmap", "GitHub roadmap", IconName::LayoutDashboard, Some(668)),
            ],
        ),
    ]
}

/// The Views place's side panel: the views in their groups, `selected` highlighted.
fn views_panel(selected: &str, with_overview: bool) -> SidePanel {
    let item = |entry: ViewEntry| {
        let row = SidebarItem::new(entry.id, entry.name)
            .icon(entry.icon)
            .active(entry.id == selected)
            .on_click(|_, _, _| {});
        match entry.count {
            Some(count) => row.count(count),
            None => row,
        }
    };
    let start = GroupedList::new("views", "Views");
    let start = if with_overview {
        start.group(
            ListGroup::new("g-overview", "Overview").open(true).row(
                SidebarItem::new("overview", "Overview")
                    .icon(IconName::LayoutDashboard)
                    .active(selected == "overview"),
            ),
        )
    } else {
        start
    };
    let list = view_groups().into_iter().fold(start, |list, (group, entries)| {
        list.group(
            ListGroup::new(eid("g", group), group)
                .open(true)
                .rows(entries.into_iter().map(item)),
        )
    });
    SidePanel::new("views", "Views")
        .header(panel(
            "views-header",
            "Views",
            None,
            &[("new-view", IconName::Plus, "New view")],
            false,
        ))
        .child(list)
}

/// The open tabs, as in every place, then `last`, selected.
fn tabs(last: Tab) -> TabBar {
    TabBar::new("tabs")
        .variant(TabVariant::Editor)
        .tab(
            Tab::new("#266")
                .leading(|_, _| {
                    ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB).into_any_element()
                })
                .on_close("Close #266", |_, _, _| {}),
        )
        .tab(
            Tab::new("KAFKA-21188")
                .leading(|_, _| ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA).into_any_element())
                .on_close("Close KAFKA-21188", |_, _, _| {}),
        )
        .tab(last)
        .selected(2)
        .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

fn view_tab(name: &'static str, icon: IconName) -> Tab {
    Tab::new(name)
        .icon(icon)
        .on_close(format!("Close {name}"), |_, _, _| {})
}

/// A view's bar: what it reads and keeps, as chips, then how it shows and its editing.
fn view_bar(id: &'static str, chips: &[(&'static str, Option<SourceIdentity>)], board: bool, cx: &App) -> Div {
    let chip = |index: usize, (text, source): (&'static str, Option<SourceIdentity>)| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .children(source.map(|source| SourceMark::new(eid(id, &format!("chip-{index}")), source)))
            .child(Tag::new(eid(id, &format!("tag-{index}")), text).size(ControlSize::Sm))
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(Space::Md)
        .px(Space::Md)
        .py(Space::Sm)
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(Space::Sm)
                .children(
                    chips
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, entry)| chip(index, entry)),
                )
                .child(tool("add-filter", IconName::ListFilter, "Add a filter")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(
                    ToggleGroup::new(eid(id, "show"), "Show as")
                        .single(true)
                        .segmented(true)
                        .outline(true)
                        .child(
                            Toggle::new(eid(id, "as-list"), "List")
                                .checked(!board)
                                .size(ControlSize::Sm),
                        )
                        .child(
                            Toggle::new(eid(id, "as-board"), "Board")
                                .checked(board)
                                .size(ControlSize::Sm),
                        ),
                )
                .child(Button::new(eid(id, "edit"), "Edit view…").size(ControlSize::Sm)),
        )
}

/// The right panel: the facts of the selected item, as the item's margin shows them.
fn facts_panel(
    mark: ItemMark,
    reference: &'static str,
    title: &'static str,
    facts: &[(&'static str, &'static str)],
) -> SidePanel {
    SidePanel::new("details", "Details")
        .header(panel(
            "details-header",
            "Details",
            None,
            &[("details-open", IconName::ExternalLink, "Open in browser")],
            false,
        ))
        .child(
            column()
                .gap(Space::Md)
                .p(Space::Md)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Xs)
                        .child(mark)
                        .child(Label::secondary(reference).id("details-ref")),
                )
                .child(
                    Label::new(title)
                        .typography(Typography::Lg)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(facts.iter().fold(
                    DescriptionList::new("details-facts", "Facts").vertical(true),
                    |list, (name, value)| list.item(*name, *value),
                ))
                .child(
                    div()
                        .flex()
                        .gap(Space::Sm)
                        .child(
                            Button::new("details-open-tab", "Open")
                                .variant(ButtonVariant::Primary)
                                .size(ControlSize::Sm),
                        )
                        .child(Button::new("details-ask", "Ask the agent").size(ControlSize::Sm)),
                ),
        )
}

// A: each view in its tab.

fn gargouille_list() -> GroupedList {
    GroupedList::new("gargouille-list", "gargouille")
        .group(ListGroup::new("g-yours", "Yours").count(4).open(true).rows(rows(
            "mine",
            &GARGOUILLE_MINE,
            Some("axel7083/gargouille#266"),
            false,
        )))
        .group(
            ListGroup::new("g-bots", "Bots")
                .count(3)
                .open(true)
                .rows(rows("bots", &GARGOUILLE_BOTS, None, true)),
        )
}

/// A: the Views place lists the views; "gargouille" is open as a tab: its pull requests,
/// grouped by who opened them, the selected one's facts on the right.
fn a_list(_: &mut Window, cx: &mut App) -> AnyElement {
    let center = Island::new("view", "gargouille")
        .size_full()
        .child(DocumentHead::new(
            "head",
            tabs(view_tab("gargouille", IconName::FolderGit2)),
        ))
        .child(view_bar(
            "gargouille",
            &[
                ("axel7083/gargouille", Some(samples::GITHUB)),
                ("Pull requests", None),
                ("Open", None),
                ("By author: you, bots", None),
            ],
            false,
            cx,
        ))
        .child(
            column()
                .w_full()
                .max_w(Width::Reading)
                .mx_auto()
                .p(Space::Md)
                .child(gargouille_list()),
        );
    let details = facts_panel(
        ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
        "axel7083/gargouille#266",
        "feat(app): an item's tab with the design system's panel (#176)",
        &[
            ("State", "Open"),
            ("Opened by", "You"),
            ("Updated", "Yesterday"),
            ("In views", "gargouille, Authored by me"),
        ],
    );
    frame(
        "views",
        Some(views_panel("gargouille", false).into_any_element()),
        center,
        Some(details.into_any_element()),
    )
}

/// A board's card: the item's mark and reference, its title, its labels.
fn board_card(id: &str, card: &Roadmap, selected: bool, cx: &App) -> Card {
    let accent = cx.theme().primary;
    Card::new(eid("card", id))
        .label(card.title)
        .h(rems(7.5))
        .when(selected, |card| card.border_color(accent))
        .child(
            column()
                .flex_1()
                .gap(Space::Xs)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Xs)
                        .child(ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                        .child(Label::secondary(card.number).id(eid(id, "ref"))),
                )
                .child(div().flex_1().child(Label::new(card.title).line_clamp(2)))
                .child(
                    div()
                        .flex()
                        .gap(Space::Xs)
                        .children(card.labels.iter().enumerate().map(|(index, label)| {
                            LabelTag::new(eid(id, &format!("label-{index}")), *label, rgb(0x0000_75ca).into())
                        })),
                ),
        )
}

/// A: a board view: GitHub's public roadmap, its columns and their order from the Project; the
/// cards without a status folded in a narrow column at the end.
fn a_board(_: &mut Window, cx: &mut App) -> AnyElement {
    let cx = &*cx;
    let columns = ROADMAP.iter().enumerate().map(|(index, (name, count, cards))| {
        column()
            .flex_1()
            .min_w_0()
            .gap(Space::Sm)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    .child(Label::new(*name).font_weight(FontWeight::SEMIBOLD))
                    .child(Label::secondary(SharedString::from(count.to_string())).id(eid("col-count", name))),
            )
            .children(cards.iter().enumerate().map(move |(card_index, card)| {
                board_card(
                    &format!("{index}-{card_index}"),
                    card,
                    index == 1 && card_index == 0,
                    cx,
                )
            }))
            .child(
                Button::new(eid("col-more", name), SharedString::from(format!("{} more", count - 3)))
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm),
            )
    });
    let no_status = column()
        .flex_shrink_0()
        .w(Width::Sidebar)
        .gap(Space::Sm)
        .p(Space::Sm)
        .rounded(crate::tokens::Radius::Lg.get(cx))
        .bg(cx.theme().muted)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Label::new("No status").font_weight(FontWeight::SEMIBOLD))
                .child(Label::secondary("345").id("col-none-count")),
        )
        .child(Label::secondary("Cards the Project has not placed yet.").id("col-none-about"));
    let center = Island::new("view", "GitHub roadmap")
        .size_full()
        .child(DocumentHead::new(
            "head",
            tabs(view_tab("GitHub roadmap", IconName::LayoutDashboard)),
        ))
        .child(view_bar(
            "roadmap",
            &[
                ("github · Project 4247", Some(samples::GITHUB)),
                ("Columns: Status", None),
            ],
            true,
            cx,
        ))
        .child(
            div()
                .flex()
                .gap(Space::Md)
                .p(Space::Md)
                .children(columns)
                .child(no_status),
        );
    let details = facts_panel(
        ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB),
        "github/roadmap#1086",
        "Cross-repository milestones [GA]",
        &[
            ("Column", "Exploring"),
            ("Labels", "Enterprise, Free, Team, GHES 3.23"),
            ("Board", "GitHub Public Roadmap"),
        ],
    );
    frame(
        "views",
        Some(views_panel("roadmap", false).into_any_element()),
        center,
        Some(details.into_any_element()),
    )
}

// B: a view is a list, like the inbox.

/// B: opening "Kafka Streams" turns the side panel into its list, a way back to the views at its
/// top; the centre keeps the open ticket, as the inbox does.
fn b_list_in_panel(_: &mut Window, _: &mut App) -> AnyElement {
    let list = SidePanel::new("view-list", "Kafka Streams")
        .header(panel(
            "view-list-header",
            "Kafka Streams",
            Some(665),
            &[
                ("view-edit", IconName::Settings2, "Edit view"),
                ("view-filter", IconName::ListFilter, "Filter"),
            ],
            true,
        ))
        .child(
            column()
                .gap(Space::Xs)
                .px(Space::Sm)
                .pb(Space::Sm)
                .child(
                    div().flex().child(
                        Button::new("back-to-views", "All views")
                            .leading_icon(IconName::ChevronLeft)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm),
                    ),
                )
                .child(
                    Label::secondary("project = KAFKA AND component = streams AND resolution = Unresolved")
                        .id("view-query")
                        .typography(Typography::Sm),
                ),
        )
        .child(
            GroupedList::new("kafka-list", "Kafka Streams").group(
                ListGroup::new("g-kafka", "In the query's order")
                    .count(665)
                    .open(true)
                    .rows(rows("kafka", &KAFKA_STREAMS, Some("KAFKA-21188"), false)),
            ),
        );
    let page = column()
        .w_full()
        .max_w(Width::Reading)
        .mx_auto()
        .px(Space::Xl)
        .py(Space::Lg)
        .gap(Space::Lg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA))
                .child(Label::secondary("KAFKA-21188 · Bug · In Progress").id("ticket-ref")),
        )
        .child(
            Label::new("Merging topics with different partition counts leaves some records unprocessed under the Streams Rebalance Protocol")
                .typography(Typography::Xl)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            DescriptionList::new("ticket-facts", "Facts")
                .columns(2)
                .item("Priority", "Major")
                .item("Components", "clients, streams")
                .item("Updated", "6 December 2026")
                .item("In views", "Kafka Streams"),
        );
    let center = Island::new("ticket", "KAFKA-21188")
        .size_full()
        .child(DocumentHead::new(
            "head",
            TabBar::new("tabs")
                .variant(TabVariant::Editor)
                .tab(
                    Tab::new("#266")
                        .leading(|_, _| {
                            ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB).into_any_element()
                        })
                        .on_close("Close #266", |_, _, _| {}),
                )
                .tab(
                    Tab::new("KAFKA-21188")
                        .leading(|_, _| {
                            ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA).into_any_element()
                        })
                        .on_close("Close KAFKA-21188", |_, _, _| {}),
                )
                .selected(1)
                .trailing(tool("new-tab", IconName::Plus, "New tab")),
        ))
        .child(page);
    frame("views", Some(list.into_any_element()), center, None)
}

// C: views switch the inbox.

/// The inbox's side panel when views switch it: its title a menu of views, the pinned ones a row
/// of toggles, then the list of the chosen one.
fn switching_panel(cx: &App) -> SidePanel {
    let title = DropdownMenu::new(
        Button::new("view-switch", "Review requests")
            .leading_icon(IconName::Eye)
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm),
        views_menu,
    );
    SidePanel::new("inbox", "Inbox")
        .child(
            column()
                .gap(Space::Sm)
                .px(Space::Sm)
                .pt(Space::Sm)
                .pb(Space::Xs)
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().flex().items_center().justify_between().child(title).child(tool(
                    "inbox-filter",
                    IconName::ListFilter,
                    "Filter",
                )))
                .child(
                    ToggleGroup::new("pinned-views", "Pinned views")
                        .single(true)
                        .child(Toggle::new("pin-inbox", "Inbox").size(ControlSize::Sm))
                        .child(
                            Toggle::new("pin-reviews", "Reviews")
                                .checked(true)
                                .size(ControlSize::Sm),
                        )
                        .child(Toggle::new("pin-kafka", "Kafka").size(ControlSize::Sm))
                        .child(Toggle::new("pin-gargouille", "gargouille").size(ControlSize::Sm)),
                ),
        )
        .child(
            GroupedList::new("reviews-list", "Review requests")
                .group(
                    ListGroup::new("g-ready", "Ready for review")
                        .count(4)
                        .open(true)
                        .rows(rows("ready", &GLAB_REVIEWS[..4], Some("gitlab-org/cli!4676"), false)),
                )
                .group(ListGroup::new("g-drafts", "Drafts").count(2).open(true).rows(rows(
                    "drafts",
                    &GLAB_REVIEWS[4..],
                    None,
                    true,
                ))),
        )
}

fn views_menu(_: &mut Window, _: &mut App) -> Menu {
    view_groups()
        .into_iter()
        .fold(
            Menu::new().item(MenuItem::new("Inbox").icon(IconName::Inbox)),
            |menu, (group, entries)| {
                entries.into_iter().fold(menu.separator().header(group), |menu, entry| {
                    let label = match entry.count {
                        Some(count) => format!("{} · {count}", entry.name),
                        None => entry.name.to_owned(),
                    };
                    menu.item(
                        MenuItem::new(label)
                            .icon(entry.icon)
                            .checked(entry.id == "review-requests"),
                    )
                })
            },
        )
        .separator()
        .item(MenuItem::new("New view…").icon(IconName::Plus))
        .item(MenuItem::new("Edit views…"))
}

fn mr_page() -> Div {
    column()
        .w_full()
        .max_w(Width::Reading)
        .mx_auto()
        .px(Space::Xl)
        .py(Space::Lg)
        .gap(Space::Lg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB))
                .child(Label::secondary("gitlab-org/cli!4676 · Open · review requested").id("mr-ref")),
        )
        .child(
            Label::new("feat(token): add --update-variable to token rotate")
                .typography(Typography::Xl)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            DescriptionList::new("mr-facts", "Facts")
                .columns(2)
                .item("Labels", "type::feature, workflow::ready for review")
                .item("Updated", "Today"),
        )
}

fn mr_center() -> Island {
    Island::new("mr", "gitlab-org/cli!4676")
        .size_full()
        .child(DocumentHead::new(
            "head",
            TabBar::new("tabs")
                .variant(TabVariant::Editor)
                .tab(
                    Tab::new("!4676")
                        .leading(|_, _| {
                            ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB).into_any_element()
                        })
                        .on_close("Close !4676", |_, _, _| {}),
                )
                .selected(0)
                .trailing(tool("new-tab", IconName::Plus, "New tab")),
        ))
}

/// C: no Views place to go to: the inbox's title switches between the inbox and the views,
/// the pinned ones a click away under it.
fn c_inbox_switch(_: &mut Window, cx: &mut App) -> AnyElement {
    frame(
        "inbox",
        Some(switching_panel(cx).into_any_element()),
        mr_center().child(mr_page()),
        None,
    )
}

/// C: the menu of views open, hanging from the title it opens from.
fn c_inbox_switch_open(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = c_inbox_switch(window, cx);
    let menu = views_menu(window, cx).preview(window, cx);
    div()
        .relative()
        .size_full()
        .child(frame)
        .child(div().absolute().top(rems(5.6)).left(rems(5.8)).child(menu))
        .into_any_element()
}

// D: an overview.

/// One view on the overview: its name and count over a rule, its first rows, a way to all.
fn overview_section(id: &'static str, title: &'static str, count: usize, rows: Vec<AnyElement>, cx: &App) -> Div {
    column()
        .gap(Space::Xs)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(Label::new(title).font_weight(FontWeight::SEMIBOLD).id(eid(id, "title")))
                .child(Label::secondary(SharedString::from(count.to_string())).id(eid(id, "count")))
                .child(Separator::horizontal().id(eid(id, "rule")).flex_1())
                .child(
                    Button::new(eid(id, "all"), "Open")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
        .children(rows)
        .child(div().h(Space::Xs).bg(cx.theme().background))
}

/// D: the Views place opens on an overview: each view's first rows on one page, so a glance
/// covers them all; a view's own tab is a click away.
fn d_overview(_: &mut Window, cx: &mut App) -> AnyElement {
    let roadmap_rows = ROADMAP[0]
        .2
        .iter()
        .map(|card| {
            ItemRow::new(
                eid("ov-roadmap", card.number),
                ItemType::Issue,
                ItemState::Open,
                card.title,
            )
            .source(samples::GITHUB)
            .reference(card.number)
            .meta("Up Next")
            .into_any_element()
        })
        .collect();
    let page = column()
        .w_full()
        .max_w(Width::Reading)
        .mx_auto()
        .px(Space::Xl)
        .py(Space::Lg)
        .gap(Space::Lg)
        .child(overview_section(
            "ov-reviews",
            "Review requests",
            6,
            rows("ov-rr", &GLAB_REVIEWS[..3], None, false),
            cx,
        ))
        .child(overview_section(
            "ov-authored",
            "Authored by me",
            4,
            rows("ov-au", &GARGOUILLE_MINE[..3], None, false),
            cx,
        ))
        .child(overview_section(
            "ov-kafka",
            "Kafka Streams",
            665,
            rows("ov-ka", &KAFKA_STREAMS[..3], None, false),
            cx,
        ))
        .child(overview_section(
            "ov-roadmap",
            "GitHub roadmap · Up Next",
            115,
            roadmap_rows,
            cx,
        ));
    let center = Island::new("overview", "Overview")
        .size_full()
        .child(DocumentHead::new(
            "head",
            tabs(view_tab("Overview", IconName::LayoutDashboard)),
        ))
        .child(page);
    frame(
        "views",
        Some(views_panel("overview", true).into_any_element()),
        center,
        None,
    )
}

// Making a view.

/// The feeds a view can read, as the connections give them.
const FEEDS: [(SourceIdentity, &str, bool); 5] = [
    (samples::GITHUB, "github.com · Notifications", false),
    (samples::GITHUB, "github.com · GitHub roadmap (Project 4247)", false),
    (samples::GITLAB, "gitlab.com · To-do items", true),
    (samples::GITLAB, "gitlab.com · Merge requests to review", true),
    (samples::JIRA, "issues.apache.org · Kafka Streams (JQL)", false),
];

/// The fields of a view: its sources, what it keeps, how it groups and shows, where it goes.
fn view_fields(window: &mut Window, cx: &mut App, key: &'static str) -> Div {
    let name = window.use_keyed_state(eid(key, "name"), cx, |window, cx| {
        InputState::new(window, cx).default_value("glab reviews")
    });
    let group_by = window.use_keyed_state(eid(key, "group"), cx, |window, cx| {
        SelectState::new(
            SearchableVec::new(vec![
                "Care",
                "State",
                "Repository or project",
                "Author",
                "Label",
                "Why it came",
            ]),
            Some(IndexPath::default().row(1)),
            window,
            cx,
        )
    });
    let place = window.use_keyed_state(eid(key, "place"), cx, |window, cx| {
        SelectState::new(
            SearchableVec::new(vec!["Work", "Personal", "New group…"]),
            Some(IndexPath::default()),
            window,
            cx,
        )
    });
    let feeds = FEEDS
        .iter()
        .enumerate()
        .fold(column().gap(Space::Xs), |list, (index, (source, name, on))| {
            list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(Checkbox::new(eid(key, &format!("feed-{index}")), *name).checked(*on))
                    .child(SourceMark::new(eid(key, &format!("feed-mark-{index}")), *source)),
            )
        });
    let filters = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(Space::Xs)
        .child(Tag::new(eid(key, "f-repo"), "Project: gitlab-org/cli").size(ControlSize::Sm))
        .child(Tag::new(eid(key, "f-type"), "Merge requests").size(ControlSize::Sm))
        .child(Tag::new(eid(key, "f-state"), "Open or draft").size(ControlSize::Sm))
        .child(
            Button::new(eid(key, "f-add"), "Filter")
                .leading_icon(IconName::Plus)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
        );
    column()
        .gap(Space::Lg)
        .child(Field::new(eid(key, "name-field"), "Name").control(Input::new(eid(key, "name-input"), &name, "Name")))
        .child(
            Field::new(eid(key, "from"), "From")
                .description("The feeds it reads.")
                .control(feeds),
        )
        .child(Field::new(eid(key, "keep"), "Only").control(filters))
        .child(
            div()
                .flex()
                .gap(Space::Md)
                .child(
                    Field::new(eid(key, "group-field"), "Group by")
                        .flex_1()
                        .control(Select::new(eid(key, "group-select"), &group_by, "Group by")),
                )
                .child(
                    Field::new(eid(key, "show"), "Show as").control(
                        ToggleGroup::new(eid(key, "show-as"), "Show as")
                            .single(true)
                            .segmented(true)
                            .outline(true)
                            .child(Toggle::new(eid(key, "show-list"), "List").checked(true))
                            .child(Toggle::new(eid(key, "show-board"), "Board").disabled(true)),
                    ),
                )
                .child(Field::new(eid(key, "place-field"), "In").flex_1().control(Select::new(
                    eid(key, "place-select"),
                    &place,
                    "In",
                ))),
        )
        .child(
            Label::secondary("6 items now: 4 ready for review, 2 drafts. Board needs a board feed.")
                .id(eid(key, "preview")),
        )
}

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

/// Making a view by hand: its feeds, its filters, its grouping and display, its group.
fn new_view(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = a_list(window, cx);
    let dialog = Dialog::new("New view")
        .width(Width::Sheet)
        .body(|window, cx| view_fields(window, cx, "new").into_any_element())
        .action("Cancel", false, |_, _, _| {})
        .action("Create", true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}

/// Making a view from a sentence: the model fills the same fields (with a provider, #40), the
/// user checks them before creating.
fn new_view_described(window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = a_list(window, cx);
    let dialog = Dialog::new("New view")
        .width(Width::Sheet)
        .body(|window, cx| {
            let ask = window.use_keyed_state("describe", cx, |window, cx| {
                InputState::new(window, cx).default_value("glab merge requests I'm asked to review, drafts apart")
            });
            column()
                .gap(Space::Lg)
                .child(
                    Field::new("describe-field", "Describe it").control(
                        div()
                            .flex()
                            .gap(Space::Sm)
                            .child(div().flex_1().child(Input::new("describe-input", &ask, "Describe it")))
                            .child(Button::new("describe-fill", "Fill in")),
                    ),
                )
                .child(
                    Label::secondary("Filled in by claude-haiku-5-5 through Acme LiteLLM. Check it before creating.")
                        .id("described-by"),
                )
                .child(Separator::horizontal().id("describe-sep"))
                .child(view_fields(window, cx, "described"))
                .into_any_element()
        })
        .action("Cancel", false, |_, _, _| {})
        .action("Create", true, |_, _, _| {})
        .preview(window, cx);
    with_dialog(frame, dialog, cx)
}

/// A view's filter bar, typed: the suggestions for the term being written hang from it.
fn filter_bar(window: &mut Window, cx: &mut App) -> AnyElement {
    let query = window.use_keyed_state("filter-query", cx, |window, cx| {
        InputState::new(window, cx).default_value("repo:axel7083/gargouille is:pr is:open author:")
    });
    let suggestions = || {
        SuggestionList::new("authors")
            .suggestion(
                Suggestion::new("@me")
                    .detail("you, axel7083")
                    .leading(Icon::new(IconName::CircleUser)),
            )
            .suggestion(
                Suggestion::new("bot")
                    .detail("any bot")
                    .leading(Icon::new(IconName::Bot)),
            )
            .suggestion(
                Suggestion::new("app/renovate")
                    .detail("2 open")
                    .leading(Icon::new(IconName::Bot)),
            )
            .suggestion(
                Suggestion::new("app/gargouille-release")
                    .detail("1 open")
                    .leading(Icon::new(IconName::Bot)),
            )
            .selected(Some(0))
            .hint("Enter to insert · Esc to close")
    };
    let bar =
        div()
            .relative()
            .px(Space::Md)
            .py(Space::Sm)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Input::new("filter-input", &query, "Filter")
                    .leading_icon(IconName::Search)
                    .trailing(Label::secondary("7 items").id("filter-count")),
            )
            .child(
                div().absolute().bottom_0().left(rems(24.5)).child(
                    Popover::anchored("filter-suggest", move |_, _| suggestions().into_any_element()).open(true),
                ),
            );
    let center = Island::new("view", "gargouille")
        .size_full()
        .child(DocumentHead::new(
            "head",
            tabs(view_tab("gargouille", IconName::FolderGit2)),
        ))
        .child(bar)
        .child(
            column()
                .w_full()
                .max_w(Width::Reading)
                .mx_auto()
                .p(Space::Md)
                .child(gargouille_list()),
        );
    frame(
        "views",
        Some(views_panel("gargouille", false).into_any_element()),
        center,
        None,
    )
}
