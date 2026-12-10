//! Mockups, round 1: the frame of the window (#111), on frame H: a rail of places, a list, the
//! chat at the centre, the selected item's details on the right.
//!
//! The variants explore the linked items (a list or pills at the top of the details, the details
//! of the chosen one under them), the two ways a session starts (from a notification, or empty,
//! its pull requests and issues linked as the agent makes them), and the other places: Agents,
//! Tasks and Views (which replace workspaces: "Personal" is a group of views).

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]
#![expect(
    clippy::too_many_lines,
    reason = "a mockup is a whole screen of fake data, read top to bottom"
)]

use gargouille_model::{ItemState, ItemType, SourceIdentity};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, SharedString, Window, div, rems, size};

use super::Story;
use super::fake::{self, column, tool};
use crate::samples;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{
    AgentState, AgentStatus, AppFrame, Author, Avatar, Button, ButtonVariant, Card, Composer, ComposerState, Document,
    DocumentHead, DropdownMenu, GroupedList, IconName, ItemMark, ItemRow, Label, LineStatus, LinkedItem, LinkedItems,
    ListGroup, Marker, Menu, MenuItem, Message, PanelHeader, Rail, RailItem, SessionRow, SidePanel, SourceMark, Tab,
    TabBar, TabVariant, TitleBar, Trace, TraceLine,
};

/// A whole window, maximized on a 2560 × 1440 screen at 100 % scale under GNOME's top bar:
/// 2560 × 1408 px, in rems at the base.
pub(super) fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(2560. / 14.), rems(1408. / 14.))
}

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: window_size(),
        render,
    };
    vec![
        story("frame-h-inbox", inbox_frame),
        story("frame-h-collapsed", collapsed_frame),
        story("frame-h-new-session", new_session_frame),
        story("frame-h-agents", agents_frame),
        story("frame-h-view-tasks", view_tasks_frame),
        story("frame-h-task", tasks_frame),
        story("frame-h-view-board", views_frame),
        story("frame-h-view-authored", authored_frame),
    ]
}

/// The window: an [`AppFrame`] with the title bar, the rail of `place`, the side panel, the centre
/// (its margin holding what is chosen) and the status bar.
pub(super) fn frame(
    place: &'static str,
    left: Option<AnyElement>,
    center: Document,
    margin: Option<(AnyElement, AnyElement)>,
) -> AnyElement {
    // The margin, beside the reading column: what the open tab links, the chosen one's facts.
    let center = match margin {
        Some((linked, item)) => center.margin("Linked", linked, item).margin_toggle(tool(
            "hide-margin",
            IconName::PanelRight,
            "Hide the margin",
        )),
        None => center,
    };
    let frame = AppFrame::new("window")
        .title_bar(TitleBar::new(
            "window-bar",
            "Gargouille",
            super::navigation::window_control_labels(),
        ))
        .rail(rail(place))
        .center(center)
        .status(fake::status_bar());
    let frame = match left {
        Some(left) => frame.left(left),
        None => frame,
    };
    frame.into_any_element()
}

/// The centre: an island taking what the side panels leave.
fn center(id: &'static str, label: &'static str) -> Document {
    Document::new(id, label)
}

/// A panel's header: its actions and collapse button show on hover; `show` draws them as when
/// the pointer is over the panel.
pub(super) fn panel(
    id: &'static str,
    title: &'static str,
    count: Option<usize>,
    actions: &[(&'static str, IconName, &'static str)],
    show: bool,
) -> PanelHeader {
    let header = PanelHeader::new(id, title)
        .show_actions(show)
        .on_collapse(format!("Hide {title}"), |_, _, _| {});
    let header = match count {
        Some(count) => header.count(count),
        None => header,
    };
    actions.iter().fold(header, |header, (id, icon, label)| {
        header.action(tool(id, *icon, label))
    })
}

/// The views, in groups instead of workspaces: "Work", "Personal". Tasks are views too.
fn views_list(selected: &'static str) -> SidePanel {
    let view = move |id: &'static str, icon, label: &'static str, count: usize| {
        crate::SidebarItem::new(id, label)
            .icon(icon)
            .count(count)
            .active(id == selected)
    };
    SidePanel::new("views", "Views")
        .header(panel(
            "views-header",
            "Views",
            None,
            &[("new-view", IconName::Plus, "New view")],
            false,
        ))
        .child(
            GroupedList::new("views-list", "Views")
                .group(fake::rows_of(ListGroup::new("g-work", "Work").open(true), move || {
                    vec![
                        view("v-tasks", IconName::ListChecks, "My tasks", 7),
                        view("v-authored", IconName::GitPullRequest, "Authored by me", 4),
                        view("v-reviews", IconName::Eye, "Review requests", 5),
                        view("v-sprint", IconName::LayoutDashboard, "Sprint 12", 15),
                        view("v-release", IconName::ListChecks, "Release 1.3", 6),
                    ]
                }))
                .group(fake::rows_of(
                    ListGroup::new("g-personal", "Personal").open(true),
                    move || {
                        vec![
                            view("v-gargouille", IconName::FolderGit2, "gargouille", 7),
                            view("v-dotfiles", IconName::FolderGit2, "dotfiles", 0),
                        ]
                    },
                )),
        )
}

/// The places: an icon over its name, with a dot where something waits. No workspace: views
/// group what belongs together.
pub(super) fn rail(place: &'static str) -> Rail {
    let item = |id: &'static str, icon, label| RailItem::new(id, icon, label).active(id == place);
    Rail::new("rail", "Places")
        .item(item("inbox", IconName::Inbox, "Inbox").dot(true))
        .item(item("agents", IconName::Bot, "Agents").dot(true))
        .item(item("views", IconName::LayoutDashboard, "Views"))
        .bottom(item("settings", IconName::Settings, "Settings"))
}

/// Where the open thing lives, its agent's state, and what follows them.
pub(super) struct Context {
    parts: Vec<(AnyElement, &'static str)>,
    state: Option<(AgentState, &'static str)>,
    trailing: Vec<AnyElement>,
}

impl Context {
    fn child(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }
}

/// The head of the centre: the open tabs, then where the open thing lives, then a rule.
pub(super) fn chat_head(tabs: TabBar, context: Context, _cx: &App) -> DocumentHead {
    let head = context
        .parts
        .into_iter()
        .fold(DocumentHead::new("head", tabs), |head, (mark, text)| {
            head.part(mark, text)
        });
    let head = match context.state {
        Some((state, label)) => head.status(AgentStatus::new("context-agent", state, label)),
        None => head,
    };
    context.trailing.into_iter().fold(head, DocumentHead::trailing)
}

/// Where an item lives, as an editor shows a file's project and branch.
pub(super) fn context(parts: Vec<(AnyElement, &'static str)>, state: Option<(AgentState, &'static str)>) -> Context {
    Context {
        parts,
        state,
        trailing: Vec::new(),
    }
}

pub(super) fn item_context() -> Context {
    context(
        vec![
            (
                SourceMark::new("ctx-mark", samples::GITLAB).into_any_element(),
                "acme/infra",
            ),
            (
                Icon::new(IconName::GitBranch).into_any_element(),
                "update-1.3.x-files → 1.3.x",
            ),
        ],
        Some((AgentState::NeedsYou, "Needs you")),
    )
}

/// A linked item, and whether it is the one the details show.
pub(super) struct Link {
    pub(super) mark: ItemMark,
    reference: &'static str,
    title: &'static str,
    relation: &'static str,
}

pub(super) fn links() -> Vec<Link> {
    vec![
        Link {
            mark: ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            reference: "acme/infra!88",
            title: "Add the 1.3 release files",
            relation: "",
        },
        Link {
            mark: ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
            reference: "KEY-1288",
            title: "Release the extension for 1.3",
            relation: "part of",
        },
        Link {
            mark: ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            reference: "acme/infra!103",
            title: "Update the pipeline references",
            relation: "needs",
        },
        Link {
            mark: ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#45",
            title: "Backport the cache to 1.3",
            relation: "with",
        },
    ]
}

/// The linked items as a list at the top of the details, the chosen one highlighted.
pub(super) fn linked_list(links: Vec<Link>, selected: usize, _cx: &App) -> Div {
    let list = links
        .into_iter()
        .enumerate()
        .fold(LinkedItems::new("linked", "Linked"), |list, (index, link)| {
            let item = LinkedItem::new(("linked", index), link.mark, link.reference, link.title)
                .selected(index == selected)
                .on_click(|_, _, _| {})
                .context_menu(fake::item_menu);
            list.item(if link.relation.is_empty() {
                item
            } else {
                item.relation(link.relation)
            })
        })
        .action(tool("link-add", IconName::Plus, "Link an item"))
        .done(
            "Merged or closed",
            [LinkedItem::new(
                "linked-done-40",
                ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB),
                "acme/widget#40",
                "Read notifications in pages",
            )
            .on_click(|_, _, _| {})],
        );
    column().flex_shrink_0().p(Space::Xs).child(list)
}

/// The details of the chosen linked item: its heading, merge box, checks and facts.
pub(super) fn details_of_item() -> Div {
    column().gap(Space::Md).pb(Space::Md).child(fake::item_heading()).child(
        column()
            .gap(Space::Md)
            .px(Space::Md)
            .child(fake::merge())
            .child(fake::checks())
            .child(fake::facts()),
    )
}

/// The inbox, in the agent's groups.
pub(super) fn inbox_list(show: bool) -> SidePanel {
    SidePanel::new("inbox", "Inbox")
        .header(panel(
            "inbox-header",
            "Inbox",
            Some(5),
            &[
                ("inbox-filter", IconName::ListFilter, "Filter"),
                ("inbox-fold", IconName::ChevronsUpDown, "Fold all"),
            ],
            show,
        ))
        .child(fake::triage(true))
}

pub(super) fn item_chat(window: &mut Window, cx: &mut App) -> Document {
    center("chat", "Conversation")
        .head(chat_head(open_tabs(0), item_context(), cx))
        .child(fake::conversation(window, cx))
}

/// From a notification: the session opens on the item, its linked work listed at the top of the
/// details.
fn inbox_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = item_chat(window, cx);
    let details = (
        linked_list(links(), 0, cx).into_any_element(),
        div().child(details_of_item()).into_any_element(),
    );
    frame("inbox", Some(inbox_list(true).into_any_element()), chat, Some(details))
}

/// The open tabs: the same in every place, whatever the rail shows. An item, a task, a session,
/// a view: anything opened is a tab.
pub(super) fn open_tabs(selected: usize) -> TabBar {
    TabBar::new("tabs", "Open items")
        .variant(TabVariant::Editor)
        .selected(selected)
        .tab(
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
        .tab(
            Tab::new("Sprint 12")
                .icon(IconName::LayoutDashboard)
                .on_close("Close Sprint 12", |_, _, _| {}),
        )
        .tab(
            Tab::new("My tasks")
                .icon(IconName::ListChecks)
                .on_close("Close My tasks", |_, _, _| {}),
        )
        .tab(
            Tab::new("Authored by me")
                .icon(IconName::GitPullRequest)
                .on_close("Close Authored by me", |_, _, _| {}),
        )
        .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// A marker for an item the agent made, linked to the session.
fn made(id: &'static str, mark: ItemMark, text: &'static str) -> Marker {
    Marker::new(id, IconName::Link, text).leading(mark)
}

/// From nothing: a session of the user's own, its pull requests and issues linked as the agent
/// opens them.
fn new_session_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let input = window.use_keyed_state("session-composer", cx, |window, cx| {
        ComposerState::new("Ask Claude", window, cx)
    });
    let conversation = column()
        .size_full()
        .child(
            column()
                .flex_1()
                .overflow_hidden()
                .gap(Space::Lg)
                .w_full()
                .max_w(Width::Reading)
                .mx_auto()
                .px(Space::Xl)
                .py(Space::Lg)
                .child(Message::new("you", Author::You, "You").body(Label::new(
                    "The notifications reader is slow on large inboxes. Add a cache in front of it, and backport it to 1.3.",
                )))
                .child(
                    Message::new("agent", Author::Agent, "Claude").body(
                        column()
                            .gap(Space::Md)
                            .child(
                                Trace::new("trace", "Worked for 6m 40s · 23 steps")
                                    .line(TraceLine::new("frame-line-1", "Worked", LineStatus::Done)),
                            )
                            .child(Label::new(
                                "The reader now keeps a cache for each feed, dropped on each sync round. Tests pass on main and on 1.3.",
                            )),
                    ),
                )
                .child(made("made-42", ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB), "Claude opened acme/widget#42 · linked"))
                .child(made("made-45", ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB), "Claude opened acme/widget#45, its backport to 1.3 · linked"))
                .child(made("made-46", ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB), "Claude filed acme/widget#46: a flaky test it met · linked"))
                .child(Marker::new("checks", IconName::LoaderCircle, "Checks running on acme/widget#42 · 11 of 12")),
        )
        .child(
            div().w_full().max_w(Width::Reading).mx_auto().px(Space::Lg).pb(Space::Md).child(
                Composer::new("session-box", &input, "Message to Claude", "Send", "Stop").agent(DropdownMenu::new(
                    Button::new("agent", "Claude · Opus").variant(ButtonVariant::Ghost).size(ControlSize::Sm),
                    |_, _| Menu::new().item(MenuItem::new("Claude").checked(true)),
                )),
            ),
        );
    let context = context(
        vec![
            (
                SourceMark::new("ctx-mark", samples::GITHUB).into_any_element(),
                "acme/widget",
            ),
            (
                Icon::new(IconName::GitBranch).into_any_element(),
                "cache-reader · worktree",
            ),
        ],
        Some((AgentState::Working, "Working")),
    );
    let chat = center("chat", "Conversation")
        .head(chat_head(open_tabs(2), context, cx))
        .child(conversation);
    let made_links = vec![
        Link {
            mark: ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#42",
            title: "Add a cache in front of the notifications reader",
            relation: "opened",
        },
        Link {
            mark: ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#45",
            title: "Backport the cache to 1.3",
            relation: "opened",
        },
        Link {
            mark: ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#46",
            title: "Flaky test in the reader's suite",
            relation: "filed",
        },
    ];
    let details = (
        linked_list(made_links, 0, cx).into_any_element(),
        column()
            .gap(Space::Md)
            .p(Space::Md)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB))
                    .child(Label::secondary("acme/widget#42 · opened by Claude 4 minutes ago")),
            )
            .child(
                Label::new("Add a cache in front of the notifications reader")
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(fake::checks())
            .into_any_element(),
    );
    frame("agents", Some(sessions_list(1).into_any_element()), chat, Some(details))
}

/// The Agents place: every session, by what it needs.
pub(super) fn sessions_list(selected: usize) -> SidePanel {
    let mark = |item_type, source| ItemMark::new(item_type, ItemState::Open, source);
    let session = move |id: &'static str,
                        title: &'static str,
                        state: AgentState,
                        label: &'static str,
                        last: &'static str,
                        n: usize| {
        SessionRow::new(id, title, state, label)
            .last(last)
            .selected(n == selected)
    };
    SidePanel::new("agents", "Agents")
        .header(panel(
            "agents-header",
            "Agents",
            Some(6),
            &[("new-session", IconName::Plus, "New session")],
            false,
        ))
        .child(
            GroupedList::new("sessions", "Agents")
                .group(fake::rows_of(
                    ListGroup::new("s-needs", "Needs you").count(2).open(true),
                    move || {
                        vec![
                            session(
                                "s-103",
                                "acme/infra!103",
                                AgentState::NeedsYou,
                                "Needs you",
                                "A fix is ready: push it to the branch?",
                                9,
                            )
                            .about(mark(ItemType::MergeRequest, samples::GITLAB)),
                            session(
                                "s-88",
                                "acme/infra!88",
                                AgentState::NeedsYou,
                                "Needs you",
                                "Shall I fix acme/infra!103?",
                                0,
                            )
                            .about(mark(ItemType::MergeRequest, samples::GITLAB)),
                        ]
                    },
                ))
                .group(fake::rows_of(
                    ListGroup::new("s-working", "Working").count(2).open(true),
                    move || {
                        vec![
                            session(
                                "s-cache",
                                "Cache for the reader",
                                AgentState::Working,
                                "Working",
                                "Checks running on acme/widget#42",
                                1,
                            )
                            .about(Icon::new(IconName::Bot)),
                            session(
                                "s-1288",
                                "KEY-1288",
                                AgentState::Working,
                                "Working",
                                "Drafting the release notes",
                                9,
                            )
                            .about(mark(ItemType::Ticket, samples::JIRA)),
                        ]
                    },
                ))
                .group(ListGroup::new("s-done", "Done").count(2)),
        )
}

/// The Agents place: the sessions, one open, its linked work beside it.
fn agents_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    // The session's background work, on its composer: a check it waits on, folded.
    let background = crate::BackgroundTasks::new("background", "Background")
        .summary("1 running")
        .task(
            crate::BackgroundTask::new("bg-merge", "Merge acme/infra!88 when green", LineStatus::Running)
                .detail("waits on sign")
                .on_stop("Stop", |_, _, _| {}),
        );
    let chat = center("chat", "Conversation")
        .head(chat_head(open_tabs(0), item_context(), cx))
        .child(fake::conversation_with(Some(background), window, cx));
    let details = (
        linked_list(links(), 2, cx).into_any_element(),
        column()
            .gap(Space::Md)
            .p(Space::Md)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB))
                    .child(Label::secondary("acme/infra!103 · Grace Hopper")),
            )
            .child(
                Label::new("Update the pipeline references")
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(fake::checks())
            .into_any_element(),
    );
    frame("agents", Some(sessions_list(0).into_any_element()), chat, Some(details))
}

/// A step of a task's plan.
fn step(
    index: usize,
    source: SourceIdentity,
    title: &'static str,
    detail: &'static str,
    state: Option<(AgentState, &'static str)>,
    cx: &App,
) -> Div {
    let border = cx.theme().border;
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .py(Space::Sm)
        .when(index > 0, |step| step.border_t_1().border_color(border))
        .child(Label::secondary(format!("{}", index + 1)).w(Space::Lg))
        .child(SourceMark::new(("step", index), source))
        .child(
            column()
                .flex_1()
                .child(Label::new(title).font_weight(FontWeight::MEDIUM))
                .child(Label::secondary(detail)),
        )
        .children(state.map(|(state, label)| AgentStatus::new(("step-state", index), state, label)))
}

/// The Tasks place: tasks from boards and queries, by status; a task's plan across GitHub,
/// GitLab and Jira, each step delegated or the user's.
fn tasks_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = views_list("v-tasks");
    let input = window.use_keyed_state("task-composer", cx, |window, cx| {
        ComposerState::new("Ask Claude about KEY-1288", window, cx)
    });
    let plan = Card::new("plan")
        .label("Plan")
        .child(
            div()
                .flex()
                .items_center()
                .child(Label::new("Plan").font_weight(FontWeight::SEMIBOLD))
                .child(Label::secondary("  2 of 5 · revised by Claude 20 minutes ago"))
                .child(div().flex_1())
                .child(
                    Button::new("undo", "Undo")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
        .child(step(
            0,
            samples::GITHUB,
            "Merge the fix upstream",
            "acme/widget#42 · merged",
            Some((AgentState::Done, "Done")),
            cx,
        ))
        .child(step(
            1,
            samples::GITHUB,
            "Backport it to 1.3",
            "acme/widget#45 · opened by Claude",
            Some((AgentState::Working, "Working")),
            cx,
        ))
        .child(step(
            2,
            samples::GITLAB,
            "Update the downstream references",
            "acme/infra!103 · checks failed",
            Some((AgentState::NeedsYou, "Needs you")),
            cx,
        ))
        .child(step(
            3,
            samples::GITLAB,
            "Approve the release files",
            "acme/infra!88 · approval reset",
            Some((AgentState::NeedsYou, "Needs you")),
            cx,
        ))
        .child(step(
            4,
            samples::JIRA,
            "Close the ticket with the release notes",
            "KEY-1288 · notes drafted",
            None,
            cx,
        ));
    let tabs = open_tabs(1);
    let context = context(
        vec![
            (
                SourceMark::new("ctx-mark", samples::JIRA).into_any_element(),
                "KEY · Sprint 12",
            ),
            (Icon::new(IconName::CircleUser).into_any_element(), "Assigned to you"),
        ],
        Some((AgentState::NeedsYou, "2 steps need you")),
    );
    let chat = center("chat", "Task").head(chat_head(tabs, context, cx)).child(
        column()
            .size_full()
            .child(
                column()
                    .flex_1()
                    .overflow_hidden()
                    .gap(Space::Lg)
                    .w_full()
                .max_w(Width::Reading)
                .mx_auto()
                .px(Space::Xl)
                    .py(Space::Lg)
                    .child(plan)
                    .child(Marker::new("m-plan", IconName::ListChecks, "Claude revised the plan: step 3 added · 20m"))
                    .child(Message::new("agent", Author::Agent, "Claude").body(Label::new(
                        "acme/infra!103 still calls the renamed tasks, so step 3 comes before the approval. I have a fix ready for it.",
                    ))),
            )
            .child(div().w_full().max_w(Width::Reading).mx_auto().px(Space::Lg).pb(Space::Md).child(Composer::new("task-box", &input, "Message to Claude", "Send", "Stop"))),
    );
    let details = ticket_details(cx);
    frame("views", Some(list.into_any_element()), chat, Some(details))
}

/// KEY-1288's details: its linked work at the top, the ticket under it.
fn ticket_details(cx: &App) -> (AnyElement, AnyElement) {
    let mut task_links = links();
    task_links.rotate_left(1);
    (
        linked_list(task_links, 0, cx).into_any_element(),
        column()
            .gap(Space::Md)
            .p(Space::Md)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA))
                    .child(Label::secondary("KEY-1288 · Story · In progress")),
            )
            .child(
                Label::new("Release the extension for 1.3")
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                crate::DescriptionList::new("ticket-facts", "Details")
                    .vertical(true)
                    .item("Sprint", "Sprint 12")
                    .item("Fix version", "1.3.0")
                    .item("Reporter", "Grace Hopper"),
            )
            .into_any_element(),
    )
}

/// The tasks of "My tasks", by status: from boards and queries, GitHub and Jira alike.
fn task_rows() -> GroupedList {
    let task = |id: &'static str,
                source: SourceIdentity,
                title: &'static str,
                reference: &'static str,
                brief: &'static str,
                selected: bool| {
        let kind = if source == samples::JIRA {
            ItemType::Ticket
        } else {
            ItemType::Issue
        };
        ItemRow::new(id, kind, ItemState::Open, title)
            .source(source)
            .reference(reference)
            .brief(brief)
            .selected(selected)
    };
    GroupedList::new("tasks", "My tasks")
        .group(fake::rows_of(
            ListGroup::new("t-progress", "In progress").count(2).open(true),
            move || {
                vec![
                    task(
                        "t-1288",
                        samples::JIRA,
                        "Release the extension for 1.3",
                        "KEY-1288",
                        "2 of 5 steps · 2 need you",
                        true,
                    ),
                    task(
                        "t-600",
                        samples::JIRA,
                        "Repair the mirror's e2e tests",
                        "KEY-600",
                        "Claude is reading the logs",
                        false,
                    ),
                ]
            },
        ))
        .group(fake::rows_of(
            ListGroup::new("t-todo", "To do").count(3).open(true),
            move || {
                vec![
                    task(
                        "t-31",
                        samples::GITHUB,
                        "Support boards from GitHub Projects",
                        "acme/widget#31",
                        "No plan yet",
                        false,
                    ),
                    task(
                        "t-7",
                        samples::GITHUB,
                        "Crash on start when the keychain is locked",
                        "acme/widget#7",
                        "No plan yet",
                        false,
                    ),
                    task(
                        "t-610",
                        samples::JIRA,
                        "Sign the macOS build",
                        "KEY-610",
                        "No plan yet",
                        false,
                    ),
                ]
            },
        ))
        .group(ListGroup::new("t-done", "Done").count(2))
}

/// A card of a board.
fn board_card(
    id: &'static str,
    mark: ItemMark,
    reference: &'static str,
    title: &'static str,
    who: &'static str,
) -> Card {
    // One height for every card: the title takes two lines at most.
    Card::new(id).label(title).h(rems(8.)).child(
        column()
            .flex_1()
            .gap(Space::Xs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    .child(mark)
                    .child(Label::secondary(reference)),
            )
            .child(div().flex_1().child(Label::new(title).line_clamp(2)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(Avatar::new((id, 1usize), who).size(ControlSize::Sm)),
            ),
    )
}

/// The Views place: saved views in groups ("Work", "Personal") instead of workspaces; a view
/// opens as a list or a board.
fn views_frame(_: &mut Window, cx: &mut App) -> AnyElement {
    let list = views_list("v-sprint");
    let column_of = |id: &'static str, title: &'static str, cards: Vec<Card>| {
        column()
            .flex_1()
            .gap(Space::Sm)
            .child(
                div()
                    .flex()
                    .gap(Space::Xs)
                    .child(Label::new(title).font_weight(FontWeight::SEMIBOLD))
                    .child(Label::secondary(SharedString::from(cards.len().to_string())).id(id)),
            )
            .children(cards)
    };
    let board_context = context(
        vec![
            (
                SourceMark::new("ctx-board", samples::JIRA).into_any_element(),
                "KEY · board",
            ),
            (Icon::new(IconName::Clock).into_any_element(), "Sprint 12 · 6 days left"),
        ],
        None,
    );
    let board = center("board", "Sprint 12")
        .wide(true)
        .head(chat_head(open_tabs(3), board_context, cx))
        .child(
            div()
                .flex()
                .gap(Space::Md)
                .p(Space::Md)
                .child(column_of(
                    "c-todo",
                    "To do",
                    vec![
                        board_card(
                            "b-31",
                            ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB),
                            "acme/widget#31",
                            "Support boards from GitHub Projects",
                            "Ada Lovelace",
                        ),
                        board_card(
                            "b-610",
                            ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
                            "KEY-610",
                            "Sign the macOS build",
                            "Alan Turing",
                        ),
                    ],
                ))
                .child(column_of(
                    "c-progress",
                    "In progress",
                    vec![
                        board_card(
                            "b-1288",
                            ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
                            "KEY-1288",
                            "Release the extension for 1.3",
                            "You",
                        ),
                        board_card(
                            "b-600",
                            ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
                            "KEY-600",
                            "Repair the mirror's e2e tests",
                            "Grace Hopper",
                        ),
                    ],
                ))
                .child(column_of(
                    "c-review",
                    "In review",
                    vec![board_card(
                        "b-88",
                        ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
                        "acme/infra!88",
                        "Add the 1.3 release files",
                        "Ada Lovelace",
                    )],
                ))
                .child(column_of(
                    "c-done",
                    "Done",
                    vec![board_card(
                        "b-42",
                        ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB),
                        "acme/widget#42",
                        "Add a cache in front of the notifications reader",
                        "You",
                    )],
                )),
        );
    frame("views", Some(list.into_any_element()), board, Some(ticket_details(cx)))
}

/// The side panel collapsed, the margin hidden: the chat takes the window. The rail brings the
/// list back; the button at the end of the context brings the margin back.
fn collapsed_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let context = item_context().child(tool("show-details", IconName::PanelRight, "Show the details"));
    let chat = center("chat", "Conversation")
        .head(chat_head(open_tabs(0), context, cx))
        .child(fake::conversation(window, cx));
    frame("inbox", None, chat, None)
}

/// "My tasks", a view opened as a tab: the tasks assigned to you, from Jira and GitHub, by status.
fn view_tasks_frame(_: &mut Window, cx: &mut App) -> AnyElement {
    let context = context(
        vec![
            (Icon::new(IconName::ListChecks).into_any_element(), "Assigned to you"),
            (SourceMark::new("ctx-jira", samples::JIRA).into_any_element(), "KEY"),
            (
                SourceMark::new("ctx-github", samples::GITHUB).into_any_element(),
                "acme/widget",
            ),
        ],
        None,
    );
    let view = center("view", "My tasks")
        .wide(true)
        .head(chat_head(open_tabs(4), context, cx))
        .child(task_rows());
    frame(
        "views",
        Some(views_list("v-tasks").into_any_element()),
        view,
        Some(ticket_details(cx)),
    )
}

/// "Authored by me", a view opened as a tab: your pull requests on GitHub and merge requests on
/// GitLab together, by what they wait on. Its name says neither "pull" nor "merge".
fn authored_frame(_: &mut Window, cx: &mut App) -> AnyElement {
    let change = |id: &'static str,
                  item_type,
                  source,
                  title: &'static str,
                  reference: &'static str,
                  brief: &'static str,
                  selected: bool| {
        ItemRow::new(id, item_type, ItemState::Open, title)
            .source(source)
            .reference(reference)
            .brief(brief)
            .selected(selected)
    };
    let rows = GroupedList::new("authored", "Authored by me")
        .group(fake::rows_of(
            ListGroup::new("a-action", "Needs your action").count(2).open(true),
            move || {
                vec![
                    change(
                        "a-42",
                        ItemType::PullRequest,
                        samples::GITHUB,
                        "Add a cache in front of the notifications reader",
                        "acme/widget#42",
                        "Grace asked to drop the cache on sync",
                        true,
                    ),
                    change(
                        "a-12",
                        ItemType::MergeRequest,
                        samples::GITLAB,
                        "Pin the release tag",
                        "acme/infra!112",
                        "Checks failed: lint",
                        false,
                    ),
                ]
            },
        ))
        .group(fake::rows_of(
            ListGroup::new("a-waiting", "Waiting on reviewers").count(1).open(true),
            move || {
                vec![change(
                    "a-45",
                    ItemType::PullRequest,
                    samples::GITHUB,
                    "Backport the cache to 1.3",
                    "acme/widget#45",
                    "Review requested from Ada 2 days ago",
                    false,
                )]
            },
        ))
        .group(fake::rows_of(
            ListGroup::new("a-approved", "Approved, ready to merge")
                .count(1)
                .open(true),
            move || {
                vec![change(
                    "a-90",
                    ItemType::MergeRequest,
                    samples::GITLAB,
                    "Bump the base image",
                    "acme/infra!90",
                    "Approved by Grace; checks green",
                    false,
                )]
            },
        ));
    let context = context(
        vec![
            (
                SourceMark::new("ctx-github", samples::GITHUB).into_any_element(),
                "pull requests",
            ),
            (
                SourceMark::new("ctx-gitlab", samples::GITLAB).into_any_element(),
                "merge requests",
            ),
            (Icon::new(IconName::CircleUser).into_any_element(), "Opened by you"),
        ],
        None,
    );
    let view = center("view", "Authored by me")
        .wide(true)
        .head(chat_head(open_tabs(5), context, cx))
        .child(rows);
    let own = vec![
        Link {
            mark: ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#42",
            title: "Add a cache in front of the notifications reader",
            relation: "",
        },
        Link {
            mark: ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            reference: "acme/widget#45",
            title: "Backport the cache to 1.3",
            relation: "backport",
        },
        Link {
            mark: ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
            reference: "KEY-1288",
            title: "Release the extension for 1.3",
            relation: "part of",
        },
    ];
    let details = (
        linked_list(own, 0, cx).into_any_element(),
        column()
            .gap(Space::Md)
            .p(Space::Md)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB))
                    .child(Label::secondary("acme/widget#42 · changes requested by Grace")),
            )
            .child(
                Label::new("Add a cache in front of the notifications reader")
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(fake::checks())
            .into_any_element(),
    );
    frame(
        "views",
        Some(views_list("v-authored").into_any_element()),
        view,
        Some(details),
    )
}
