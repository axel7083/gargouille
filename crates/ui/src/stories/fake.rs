//! Fake data and the parts every mockup shares: a list of items, an item, its facts.

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Hsla, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{
    Button, ButtonVariant, CheckRow, CheckState, Collapsible, Comment, DescriptionList, DropdownMenu, IconName,
    ItemIcon, ItemRow, Label, LabelTag, Menu, MenuItem, RelativeTime, StateTag, Tab, TabBar, TabVariant, TimelineEvent,
    Toolbar,
};

/// A label colour, as a forge sends it (a value of the data, not of the theme).
pub(super) fn forge_color(hue: f32) -> Hsla {
    Hsla {
        h: hue,
        s: 0.65,
        l: 0.5,
        a: 1.,
    }
}

/// One item of the fake inbox.
struct Fake {
    item_type: ItemType,
    state: ItemState,
    title: &'static str,
    reference: &'static str,
    reason: &'static str,
    time: &'static str,
    unread: bool,
    label: Option<(&'static str, f32)>,
}

const ITEMS: [Fake; 9] = [
    Fake {
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Add a cache in front of the notifications reader",
        reference: "acme/widget#42",
        reason: "review requested",
        time: "2h",
        unread: true,
        label: Some(("performance", 0.08)),
    },
    Fake {
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Crash on start when the keychain is locked",
        reference: "acme/widget#7",
        reason: "mentioned",
        time: "5h",
        unread: true,
        label: Some(("bug", 0.0)),
    },
    Fake {
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Release the extension for the 1.3 stream",
        reference: "KEY-1288",
        reason: "assigned · In progress",
        time: "1d",
        unread: false,
        label: None,
    },
    Fake {
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Update the pipeline references",
        reference: "acme/infra!103",
        reason: "review requested · checks failing",
        time: "1d",
        unread: false,
        label: None,
    },
    Fake {
        item_type: ItemType::PullRequest,
        state: ItemState::Draft,
        title: "Show the token's expiry in the settings",
        reference: "acme/widget#40",
        reason: "authored",
        time: "2d",
        unread: false,
        label: Some(("settings", 0.55)),
    },
    Fake {
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Investigate the e2e tests of the mirror",
        reference: "KEY-600",
        reason: "watching",
        time: "3d",
        unread: false,
        label: None,
    },
    Fake {
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Support boards from GitHub Projects",
        reference: "acme/widget#31",
        reason: "subscribed",
        time: "4d",
        unread: false,
        label: Some(("enhancement", 0.33)),
    },
    Fake {
        item_type: ItemType::PullRequest,
        state: ItemState::Merged,
        title: "Bump the toolchain",
        reference: "acme/widget#38",
        reason: "authored",
        time: "5d",
        unread: false,
        label: None,
    },
    Fake {
        item_type: ItemType::MergeRequest,
        state: ItemState::Merged,
        title: "Add the 1.3 release files",
        reference: "acme/infra!88",
        reason: "approved by you",
        time: "6d",
        unread: false,
        label: None,
    },
];

/// The menu of an item, on its row and its card.
pub(super) fn item_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Open").icon(IconName::ArrowRight))
        .item(MenuItem::new("Open in a new tab").icon(IconName::SquarePlus))
        .link("Open in browser", "https://github.com/acme/widget/pull/42")
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
        .separator()
        .submenu(
            "Later",
            Some(IconName::Clock),
            Menu::new()
                .item(MenuItem::new("Tomorrow"))
                .item(MenuItem::new("Next week")),
        )
        .item(MenuItem::new("Mark as done").icon(IconName::CircleCheck))
}

/// The fake inbox, `count` rows, the second one selected.
pub(super) fn item_rows(count: usize) -> Vec<AnyElement> {
    ITEMS
        .iter()
        .take(count)
        .enumerate()
        .map(|(index, item)| {
            let row = ItemRow::new(("row", index), item.item_type, item.state, item.title)
                .reference(item.reference)
                .meta(item.reason)
                .time(RelativeTime::new(("row-time", index), item.time, "2 December 2026"))
                .unread(item.unread)
                .selected(index == 0)
                .muted(item.state == ItemState::Merged)
                .context_menu(item_menu);
            match item.label {
                Some((name, hue)) => row.trailing(LabelTag::new(("row-label", index), name, forge_color(hue))),
                None => row,
            }
            .into_any_element()
        })
        .collect()
}

/// A ghost button of a toolbar.
pub(super) fn tool(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::icon(id, icon, label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

/// The list's toolbar: its title and count (unless something above names the list already), sort
/// and filters at the end.
pub(super) fn list_toolbar(title: &'static str, count: usize, titled: bool) -> Toolbar {
    let toolbar = Toolbar::new("list-toolbar", title);
    let toolbar = if titled {
        toolbar
            .start(Label::new(title).font_weight(FontWeight::SEMIBOLD))
            .start(Label::secondary(count.to_string()))
    } else {
        toolbar.start(Label::secondary(format!("{count} items")))
    };
    toolbar
        .end(DropdownMenu::new(
            Button::new("sort", "Updated")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
            |_, _| {
                Menu::new()
                    .item(MenuItem::new("Updated").checked(true))
                    .item(MenuItem::new("Created"))
            },
        ))
        .end(tool("filter", IconName::ListFilter, "Filter"))
}

/// A column, filling its parent.
pub(super) fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}

/// The list: its toolbar and rows.
pub(super) fn list(title: &'static str, rows: usize, titled: bool) -> Div {
    column()
        .size_full()
        .child(list_toolbar(title, 12, titled))
        .child(column().flex_1().children(item_rows(rows)))
}

/// The header of the selected item: what it is, its title, where from, its state, its actions.
fn item_header() -> Div {
    column()
        .gap(Space::Xs)
        .p(Space::Lg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(ItemIcon::new(ItemType::PullRequest, ItemState::Open))
                .child(Label::secondary("acme/widget#42"))
                .child(StateTag::new("item-state", ItemState::Open, "Open"))
                .child(div().flex_1())
                .child(
                    Button::new("done", "Done")
                        .leading_icon(IconName::Check)
                        .size(ControlSize::Sm),
                )
                .child(DropdownMenu::new(
                    tool("item-more", IconName::Ellipsis, "More"),
                    item_menu,
                )),
        )
        .child(
            Label::new("Add a cache in front of the notifications reader")
                .typography(Typography::Lg)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(Label::secondary(
            "Ada Lovelace wants to merge 3 commits into main · review requested 2h ago",
        ))
}

/// The selected item's sections: checks, reviews, the conversation.
fn item_sections() -> Div {
    column()
        .px(Space::Lg)
        .gap(Space::Sm)
        .child(
            Collapsible::new("checks", "Checks")
                .count(34)
                .open(true)
                .trailing(Label::secondary("1 failed"))
                .content(
                    column()
                        .pl(Space::Xl)
                        .child(CheckRow::new("check-test", CheckState::Failure, "test (windows-2025)").detail("6m 03s"))
                        .child(CheckRow::new("check-visual", CheckState::Pending, "visual").detail("running"))
                        .child(CheckRow::new("check-rest", CheckState::Success, "32 passed")),
                ),
        )
        .child(Collapsible::new("reviews", "Reviews").count(2))
        .child(
            Collapsible::new("conversation", "Conversation")
                .count(3)
                .open(true)
                .content(
                    column()
                        .pl(Space::Xl)
                        .pt(Space::Sm)
                        .gap(Space::Md)
                        .child(
                            Comment::new("comment", "Grace Hopper")
                                .role("Maintainer")
                                .time(RelativeTime::new("comment-time", "5h", "2 December 2026, 11:02"))
                                .body(Label::new(
                                    "The cache is dropped on every sync round, so nothing stale shows.",
                                )),
                        )
                        .child(
                            TimelineEvent::new(
                                "pushed",
                                IconName::GitCommitHorizontal,
                                "Ada Lovelace",
                                "pushed 1 commit",
                            )
                            .time(RelativeTime::new(
                                "pushed-time",
                                "2h",
                                "2 December 2026, 14:03",
                            )),
                        ),
                ),
        )
}

/// The selected item, as a reading pane.
pub(super) fn item() -> Div {
    column().size_full().child(item_header()).child(item_sections())
}

/// The selected item's facts, as a dock.
pub(super) fn facts() -> Div {
    column()
        .size_full()
        .p(Space::Md)
        .gap(Space::Lg)
        .child(Label::new("Details").font_weight(FontWeight::SEMIBOLD))
        .child(
            DescriptionList::new("facts", "Details")
                .vertical(true)
                .item("Author", "Ada Lovelace")
                .item("Reviewers", "You, Grace Hopper")
                .item("Branch", "cache → main")
                .item("Changes", "+161 −6 in 7 files")
                .item("Labels", "performance"),
        )
}

/// The open things of the window, as editor tabs.
pub(super) fn tabs() -> TabBar {
    TabBar::new("tabs")
        .variant(TabVariant::Editor)
        .selected(0)
        .tab(
            Tab::new("acme/widget#42")
                .icon(IconName::GitPullRequest)
                .on_close("Close", |_, _, _| {}),
        )
        .tab(
            Tab::new("KEY-1288")
                .icon(IconName::Ticket)
                .on_close("Close", |_, _, _| {}),
        )
        .trailing(tool("new-tab", IconName::Plus, "New tab"))
}
