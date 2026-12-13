//! Mockups, round 2 (#112): views, on real public data.
//!
//! A view is a saved query over what Gargouille's feeds bring: GitHub notifications and Project
//! boards, GitLab to-do items and merge requests to review, Jira queries, filters and boards. It
//! filters on what an item carries (its source, repository or project, type, state, author and
//! whether a bot, labels, why a feed brought it, its care, its board column) and shows the result
//! as a list in groups, or as a board when a board feed gives the columns.
//!
//! Each view opens in its own tab (chosen over a view's list in the side panel, the inbox's title
//! switching views, and an overview page). The Views place lists the views in groups. A view's
//! tab says what the view reads in its head's second row, where an item's tab says where the
//! item lives, the view's menu at its end; a filter field as wide as the list (or the board) sits
//! over it. A list and the selected item's preview are one page, like an item's tab; a board
//! takes the width. The preview is the item's own head (`ItemHeader`: "Start a session", "Open",
//! × to close), then its description and details. Making one: a dialog of feeds, filters,
//! grouping and display; the same filled in from a sentence by the model (with a provider, #40);
//! typing in the filter field, with suggestions.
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
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    Button, ButtonVariant, Card, Checkbox, Collapsible, DescriptionList, Dialog, Document, DocumentHead, DropdownMenu,
    Field, GroupedList, IconName, IndexPath, Input, InputState, ItemHeader, ItemMark, ItemRow, Label, LabelTag,
    ListGroup, Markdown, Menu, MenuItem, Popover, RelativeTime, SearchableVec, Select, SelectState, Separator,
    SidePanel, SidebarItem, SourceMark, Suggestion, SuggestionList, Tab, TabBar, TabVariant, Tag, Toggle, ToggleGroup,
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
        story("views-a-query", a_query),
        story("views-a-reviews", a_reviews),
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
        ItemState::Draft,
        "axel7083/gargouille#266",
        "feat(app): an item's tab with the design system's panel (#176)",
        "You opened it · draft",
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
fn rows(prefix: &'static str, items: &[Real], selected: Option<&'static str>, muted: bool) -> (usize, RowsOf) {
    let items = items.to_vec();
    let count = items.len();
    let build = move |at: usize, _: &mut Window, _: &mut App| {
        let item = items[at];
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
    };
    (count, Box::new(build))
}

/// What draws a group's rows of real items, by place.
type RowsOf = Box<dyn Fn(usize, &mut Window, &mut App) -> ItemRow>;

/// `part` with its rows: how many, and what draws one.
fn with_rows(part: ListGroup, (count, build): (usize, RowsOf)) -> ListGroup {
    part.rows(count, build)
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
fn views_panel(selected: &str) -> SidePanel {
    let selected: SharedString = selected.to_owned().into();
    let list = view_groups()
        .into_iter()
        .fold(GroupedList::new("views", "Views"), |list, (group, entries)| {
            let selected = selected.clone();
            list.group(
                ListGroup::new(eid("g", group), group)
                    .open(true)
                    .rows(entries.len(), move |at, _, _| {
                        let entry = &entries[at];
                        let row = SidebarItem::new(entry.id, entry.name)
                            .icon(entry.icon)
                            .active(entry.id == selected.as_ref())
                            .on_click(|_, _, _| {});
                        match entry.count {
                            Some(count) => row.count(count),
                            None => row,
                        }
                    }),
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
    TabBar::new("tabs", "Open items")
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

/// The head of a view's tab: the open tabs, then what the view reads and keeps, as an item's
/// tab says where the item lives; its menu at the end.
fn view_head(tab: Tab, parts: Vec<(AnyElement, &'static str)>, board_feed: bool) -> DocumentHead {
    let menu = DropdownMenu::new(tool("view-menu", IconName::Ellipsis, "View"), move |_, _| {
        let menu = Menu::new().item(MenuItem::new("Edit view…").icon(IconName::Settings2));
        let menu = if board_feed {
            menu.item(MenuItem::new("Show as a list"))
        } else {
            menu
        };
        menu.item(MenuItem::new("Duplicate"))
            .separator()
            .item(MenuItem::new("Delete view…"))
    });
    parts
        .into_iter()
        .fold(DocumentHead::new("head", tabs(tab)), |head, (mark, text)| {
            head.part(mark, text)
        })
        .trailing(menu)
}

/// The field over a view's list (or board), as wide as it: narrows what shows, for now; the
/// view's own query is in its head.
fn filter_field(window: &mut Window, cx: &mut App, id: &'static str, text: &'static str, count: &'static str) -> Input {
    let state = window.use_keyed_state(eid(id, "filter"), cx, move |window, cx| {
        let state = InputState::new(window, cx).placeholder("Filter");
        if text.is_empty() {
            state
        } else {
            state.default_value(text)
        }
    });
    Input::new(eid(id, "filter-input"), &state, "Filter")
        .leading_icon(IconName::Search)
        .trailing(Label::secondary(count).id(eid(id, "filter-count")))
}

/// The selected item, as a view's margin previews it: the item's own head, as its tab shows it,
/// then its description and its details.
struct Preview {
    key: &'static str,
    item_type: ItemType,
    state: ItemState,
    source: SourceIdentity,
    reference: &'static str,
    title: &'static str,
    /// Under the title: who, what and when, as the source gives it.
    byline: &'static str,
    labels: &'static [(&'static str, u32)],
    /// The start of its description, as its author wrote it (read on 2026-12-08).
    excerpt: &'static str,
    details: &'static [(&'static str, &'static str)],
}

/// Labels whose colour the source didn't give: a neutral grey.
const NO_COLOUR: u32 = 0x00a1_a1aa;

const PREVIEW_266: Preview = Preview {
    key: "266",
    item_type: ItemType::PullRequest,
    state: ItemState::Draft,
    source: samples::GITHUB,
    reference: "axel7083/gargouille#266",
    title: "feat(app): an item's tab with the design system's panel (#176)",
    byline: "You want to merge feat/item-tab into main · draft · 1d",
    labels: &[],
    excerpt: "An item opened in a tab is now drawn with gargouille-ui's item components instead of the app's own Cards.",
    details: &[
        ("Why it is here", "You opened it"),
        ("In views", "gargouille, Authored by me"),
    ],
};

const PREVIEW_KAFKA: Preview = Preview {
    key: "kafka",
    item_type: ItemType::Ticket,
    state: ItemState::Open,
    source: samples::JIRA,
    reference: "KAFKA-21188",
    title: "Merging topics with different partition counts leaves some records unprocessed under the Streams Rebalance Protocol",
    byline: "Bug · In Progress · Major · opened 30 September",
    labels: &[],
    excerpt: "With group.protocol=streams, merging two topics with different partition counts includes nonexistent partitions in the tasks' inputs, leaving some records unprocessed.",
    details: &[
        ("Why it is here", "The Kafka Streams query"),
        ("Components", "clients, streams"),
    ],
};

const PREVIEW_GLAB: Preview = Preview {
    key: "glab",
    item_type: ItemType::MergeRequest,
    state: ItemState::Open,
    source: samples::GITLAB,
    reference: "gitlab-org/cli!4676",
    title: "feat(token): add --update-variable to token rotate",
    byline: "Wants to merge 7435-token-rotate-update-variable into main · 1d",
    labels: &[("type::feature", NO_COLOUR), ("workflow::ready for review", NO_COLOUR)],
    excerpt: "This MR adds --update-variable <KEY> to glab token rotate. After rotating a project or group access token, glab writes the new value into that existing CI/CD variable of the same project or group, so a rotated token used by CI no longer needs a second command.",
    details: &[
        ("Why it is here", "Review requested"),
        ("Closes", "gitlab-org/cli#7435"),
    ],
};

const PREVIEW_ROADMAP: Preview = Preview {
    key: "roadmap",
    item_type: ItemType::Issue,
    state: ItemState::Open,
    source: samples::GITHUB,
    reference: "github/roadmap#1086",
    title: "Cross-repository milestones [GA]",
    byline: "Opened 23 January 2025",
    labels: &[
        ("Enterprise", 0x002d_ced6),
        ("Free", 0x002d_ced6),
        ("Team", 0x002d_ced6),
        ("GHES 3.23", 0x00cc_f0ff),
    ],
    excerpt: "Milestones are a key component of planning and tracking work on GitHub, allowing you to organise issues in a time-based group. Today milestones only work against the repository they are created in.",
    details: &[("Column", "Exploring"), ("Board", "GitHub Public Roadmap")],
};

/// A view's margin: the selected item previewed with the head its own tab has (× closes the
/// preview, as a view's margin is there only for a selection), "Start a session" opening its
/// tab with the composer ready, then its description and details.
fn preview(item: &Preview) -> (AnyElement, AnyElement) {
    let header = item.labels.iter().enumerate().fold(
        ItemHeader::new(
            eid("preview", item.key),
            ItemMark::new(item.item_type, item.state, item.source),
            item.reference,
            item.title,
        )
        .on_reference(|_, _, _| {})
        .context_menu(item_menu)
        .byline(Label::secondary(item.byline).id("preview-byline"))
        .tool(tool("preview-browser", IconName::ExternalLink, "Open in browser"))
        .tool(tool("preview-close", IconName::Close, "Close the preview"))
        .action(
            Button::new("preview-session", "Start a session")
                .leading_icon(IconName::Bot)
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm),
        )
        .action(Button::new("preview-open", "Open").size(ControlSize::Sm)),
        |header, (index, (name, colour))| {
            header.label_tag(LabelTag::new(("preview-label", index), *name, rgb(*colour).into()))
        },
    );
    let details = column()
        .gap(Space::Md)
        .px(Space::Md)
        .pb(Space::Md)
        .child(
            Collapsible::new("preview-description", "Description")
                .open(true)
                .content(Markdown::new("preview-excerpt", item.excerpt)),
        )
        .child(
            Collapsible::new("preview-details", "Details")
                .open(true)
                .content(item.details.iter().fold(
                    DescriptionList::new("preview-facts", "Details"),
                    |list, (name, value)| list.item(*name, *value),
                )),
        );
    (
        column().p(Space::Md).child(header).into_any_element(),
        details.into_any_element(),
    )
}

/// A view's tab: its head, its content, the selected item previewed in the margin. A list
/// sits in the reading column beside the preview, as one page like an item's tab; a board
/// (`wide`) takes the width the margin leaves.
fn view_page(
    label: &'static str,
    head: DocumentHead,
    content: impl IntoElement,
    preview: (AnyElement, AnyElement),
    wide: bool,
) -> Document {
    Document::new("view", label)
        .wide(wide)
        .head(head)
        .child(content)
        .margin("Preview", preview.0, preview.1)
}

/// A list's column: the filter field over the list, both at reading width; the list has the
/// rest of the page's height, and draws what shows of it.
fn list_column(filter: impl IntoElement, list: GroupedList) -> Div {
    column()
        .w_full()
        .flex_1()
        .p(Space::Md)
        .gap(Space::Md)
        .child(filter)
        .child(list)
}

// A: each view in its tab.

fn gargouille_list() -> GroupedList {
    GroupedList::new("gargouille-list", "gargouille")
        .group(with_rows(
            ListGroup::new("g-yours", "Yours").count(4).open(true),
            rows("mine", &GARGOUILLE_MINE, Some("axel7083/gargouille#266"), false),
        ))
        .group(with_rows(
            ListGroup::new("g-bots", "Bots").count(3).open(true),
            rows("bots", &GARGOUILLE_BOTS, None, true),
        ))
}

fn gargouille_head() -> DocumentHead {
    view_head(
        view_tab("gargouille", IconName::FolderGit2),
        vec![
            (
                SourceMark::new("head-mark", samples::GITHUB).into_any_element(),
                "axel7083/gargouille",
            ),
            (
                Icon::new(IconName::GitPullRequest).into_any_element(),
                "Open pull requests",
            ),
            (Icon::new(IconName::CircleUser).into_any_element(), "By author"),
        ],
        false,
    )
}

/// A: "gargouille" open as a tab: what it reads in its head, its pull requests by author, the
/// selected one previewed in the margin.
pub(super) fn a_list(window: &mut Window, cx: &mut App) -> AnyElement {
    let page = view_page(
        "gargouille",
        gargouille_head(),
        list_column(filter_field(window, cx, "gargouille", "", "7"), gargouille_list()),
        preview(&PREVIEW_266),
        false,
    );
    frame("views", Some(views_panel("gargouille").into_any_element()), page, None)
}

/// A Jira query as a view: 665 tickets in the query's own order, as the feed gives them (a query
/// gives no status names, so no columns and no status groups).
fn a_query(window: &mut Window, cx: &mut App) -> AnyElement {
    let head = view_head(
        view_tab("Kafka Streams", IconName::Ticket),
        vec![
            (
                SourceMark::new("head-mark", samples::JIRA).into_any_element(),
                "issues.apache.org",
            ),
            (
                Icon::new(IconName::ListFilter).into_any_element(),
                "project = KAFKA AND component = streams AND resolution = Unresolved",
            ),
        ],
        false,
    );
    let list = GroupedList::new("kafka-list", "Kafka Streams").group(with_rows(
        ListGroup::new("g-kafka", "In the query's order").count(665).open(true),
        rows("kafka", &KAFKA_STREAMS, Some("KAFKA-21188"), false),
    ));
    let page = view_page(
        "Kafka Streams",
        head,
        list_column(filter_field(window, cx, "kafka", "", "665"), list),
        preview(&PREVIEW_KAFKA),
        false,
    );
    frame("views", Some(views_panel("kafka").into_any_element()), page, None)
}

/// GitLab's merge requests to review as a view, by state: ready first, drafts after.
fn a_reviews(window: &mut Window, cx: &mut App) -> AnyElement {
    let head = view_head(
        view_tab("glab reviews", IconName::GitMerge),
        vec![
            (
                SourceMark::new("head-mark", samples::GITLAB).into_any_element(),
                "gitlab-org/cli",
            ),
            (Icon::new(IconName::Eye).into_any_element(), "Merge requests to review"),
            (Icon::new(IconName::ListChecks).into_any_element(), "By state"),
        ],
        false,
    );
    let list = GroupedList::new("glab-list", "glab reviews")
        .group(with_rows(
            ListGroup::new("g-ready", "Ready for review").count(4).open(true),
            rows("ready", &GLAB_REVIEWS[..4], Some("gitlab-org/cli!4676"), false),
        ))
        .group(with_rows(
            ListGroup::new("g-drafts", "Drafts").count(2).open(true),
            rows("drafts", &GLAB_REVIEWS[4..], None, true),
        ));
    let page = view_page(
        "glab reviews",
        head,
        list_column(filter_field(window, cx, "glab", "", "6"), list),
        preview(&PREVIEW_GLAB),
        false,
    );
    frame("views", Some(views_panel("glab").into_any_element()), page, None)
}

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
/// cards without a status folded in a narrow column at the end; the filter field as wide as the
/// board.
fn a_board(window: &mut Window, cx: &mut App) -> AnyElement {
    let filter = filter_field(window, cx, "roadmap", "", "668");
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
    let head = view_head(
        view_tab("GitHub roadmap", IconName::LayoutDashboard),
        vec![
            (
                SourceMark::new("head-mark", samples::GITHUB).into_any_element(),
                "github",
            ),
            (
                Icon::new(IconName::LayoutDashboard).into_any_element(),
                "Project 4247 · columns by Status",
            ),
        ],
        true,
    );
    let content = column()
        .p(Space::Md)
        .gap(Space::Md)
        .child(filter)
        .child(div().flex().gap(Space::Md).children(columns).child(no_status));
    let page = view_page("GitHub roadmap", head, content, preview(&PREVIEW_ROADMAP), true);
    frame("views", Some(views_panel("roadmap").into_any_element()), page, None)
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

/// A view's filters, each removable, and a button adding one.
fn filters(key: &'static str) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(Space::Xs)
        .children(
            [
                (
                    "f-repo",
                    "Project: gitlab-org/cli",
                    "Remove the filter: project is gitlab-org/cli",
                ),
                ("f-type", "Merge requests", "Remove the filter: merge requests"),
                ("f-state", "Open or draft", "Remove the filter: open or draft"),
            ]
            .map(|(id, text, remove)| {
                Tag::new(eid(key, id), text)
                    .size(ControlSize::Sm)
                    .on_remove(remove, |_, _, _| {})
            }),
        )
        .child(
            Button::new(eid(key, "f-add"), "Filter")
                .leading_icon(IconName::Plus)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
        )
}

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
    let filters = filters(key);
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

/// The filter field, typed: what is being written narrows the list, the suggestions for the
/// term hang from it; the view's own query stays in its head.
fn filter_bar(window: &mut Window, cx: &mut App) -> AnyElement {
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
    let field =
        div()
            .relative()
            .child(filter_field(window, cx, "typed", "draft author:", "7"))
            .child(
                div().absolute().bottom_0().left(rems(6.)).child(
                    Popover::anchored("filter-suggest", move |_, _| suggestions().into_any_element()).open(true),
                ),
            );
    let page = view_page(
        "gargouille",
        gargouille_head(),
        list_column(field, gargouille_list()),
        preview(&PREVIEW_266),
        false,
    );
    frame("views", Some(views_panel("gargouille").into_any_element()), page, None)
}
