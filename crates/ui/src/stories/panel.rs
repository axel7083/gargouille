//! Stories of an item's panel (#114): the `Item` shell, and the parts of an item's details built
//! on it: its header, linked items, checks, merge box, reviews, discussion and facts.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::base::input::Position;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Entity, Hsla, Window, div, rems, size};

use super::Story;
use super::fake::{column, item_menu, tool};
use crate::samples;
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    Avatar, AvatarGroup, Button, ButtonVariant, CheckRow, CheckState, Collapsible, Comment, CommentEditor,
    CommentEditorState, DescriptionList, DropdownMenu, IconName, Item, ItemGroup, ItemHeader, ItemMark, ItemSize,
    ItemVariant, Label, LabelTag, LinkedItem, LinkedItems, Markdown, Menu, MenuItem, MergeBox, Person, RelativeTime,
    ReviewState, Reviewer, Segment, Tag, TagVariant, TextLink, TimelineEvent,
};

#[expect(clippy::too_many_lines, reason = "one entry per story, read top to bottom")]
pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Item",
            name: "item-variants",
            size: size(rems(36.), rems(31.)),
            render: item_variants,
        },
        Story {
            component: "Item",
            name: "item-sizes",
            size: size(rems(36.), rems(17.)),
            render: item_sizes,
        },
        Story {
            component: "ItemGroup",
            name: "item-group",
            size: size(rems(32.), rems(12.)),
            render: item_group,
        },
        Story {
            component: "TextLink",
            name: "text-links",
            size: size(rems(36.), rems(4.)),
            render: text_links,
        },
        Story {
            component: "TextLink",
            name: "text-link-cut-focused",
            size: size(rems(24.), rems(9.)),
            render: text_link_cut_focused,
        },
        Story {
            component: "ItemHeader",
            name: "item-headers",
            size: size(rems(32.), rems(22.)),
            render: item_headers,
        },
        Story {
            component: "ItemHeader",
            name: "item-header-state-tooltip",
            size: size(rems(32.), rems(22.)),
            render: item_headers,
        },
        Story {
            component: "ItemHeader",
            name: "item-header-long-reference",
            size: size(rems(30.), rems(15.)),
            render: item_header_long_reference,
        },
        Story {
            component: "ItemHeader",
            name: "item-header-long-reference-tooltip",
            size: size(rems(30.), rems(15.)),
            render: item_header_long_reference,
        },
        Story {
            component: "ItemHeader",
            name: "item-header-author-avatar",
            size: size(rems(32.), rems(16.)),
            render: item_header_author_avatar,
        },
        Story {
            component: "ItemHeader",
            name: "item-header-without-reference",
            size: size(rems(32.), rems(25.)),
            render: item_header_without_reference,
        },
        Story {
            component: "LinkedItems",
            name: "linked-items-section",
            size: size(rems(32.), rems(16.)),
            render: linked_items_section,
        },
        Story {
            component: "LinkedItems",
            name: "linked-items-suggested",
            size: size(rems(32.), rems(15.)),
            render: linked_items_suggested,
        },
        Story {
            component: "LinkedItem",
            name: "linked-items-untitled",
            size: size(rems(32.), rems(12.)),
            render: linked_items_untitled,
        },
        Story {
            component: "LinkedItems",
            name: "linked-items-empty",
            size: size(rems(32.), rems(5.)),
            render: linked_items_empty,
        },
        Story {
            component: "MergeBox",
            name: "merge-boxes",
            size: size(rems(32.), rems(25.)),
            render: merge_boxes,
        },
        Story {
            component: "Reviewer",
            name: "reviewers",
            size: size(rems(32.), rems(12.)),
            render: reviewers,
        },
        Story {
            component: "Reviewer",
            name: "reviewer-long-name",
            size: size(rems(24.), rems(4.)),
            render: reviewer_long_name,
        },
        Story {
            component: "Collapsible",
            name: "checks-section",
            size: size(rems(32.), rems(17.)),
            render: checks_section,
        },
        Story {
            component: "Comment",
            name: "discussion",
            size: size(rems(32.), rems(22.)),
            render: discussion,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor",
            size: size(rems(32.), rems(9.)),
            render: comment_editor,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-focused",
            size: size(rems(32.), rems(9.)),
            render: comment_editor_focused,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-people",
            size: size(rems(40.), rems(20.)),
            render: comment_editor_people,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-searching",
            size: size(rems(40.), rems(20.)),
            render: comment_editor_searching,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-found",
            size: size(rems(40.), rems(20.)),
            render: comment_editor_found,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-found-named",
            size: size(rems(40.), rems(20.)),
            render: comment_editor_found_named,
        },
        Story {
            component: "CommentEditor",
            name: "comment-editor-items",
            size: size(rems(40.), rems(20.)),
            render: comment_editor_items,
        },
        Story {
            component: "DescriptionList",
            name: "facts-with-elements",
            size: size(rems(32.), rems(14.)),
            render: facts_with_elements,
        },
    ]
}

fn item_variants(_: &mut Window, _: &mut App) -> AnyElement {
    let item = |id: &'static str, variant| {
        Item::new(id)
            .variant(variant)
            .media(Avatar::new((ElementId::from(id), "avatar"), "Ada Lovelace").size(ControlSize::Md))
            .title("Ada Lovelace")
            .description("Maintainer of acme/widget; reviews the reader and its cache.")
            .action(Button::new((ElementId::from(id), "action"), "Request review").size(ControlSize::Sm))
    };
    column()
        .w(Width::Dialog)
        .gap(Space::Md)
        .child(item("default", ItemVariant::Default))
        .child(item("outline", ItemVariant::Outline))
        .child(item("muted", ItemVariant::Muted))
        .child(
            Item::new("with-parts")
                .variant(ItemVariant::Outline)
                .size(ItemSize::Sm)
                .header(Tag::new("header-tag", "Suggested by Claude").variant(TagVariant::Info))
                .media(Icon::new(IconName::GitBranch))
                .title("update-1.3.x-files → 1.3.x")
                .description("2 commits · +17 −17 in 5 files")
                .action(tool("with-parts-copy", IconName::Copy, "Copy the branch name"))
                .actions_on_hover(true)
                .footer(Label::secondary("Actions show on hover and on keyboard focus")),
        )
        .into_any_element()
}

fn item_sizes(_: &mut Window, _: &mut App) -> AnyElement {
    let item = |id: &'static str, size| {
        Item::new(id)
            .variant(ItemVariant::Outline)
            .size(size)
            .media(ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB))
            .title("Add a cache in front of the notifications reader")
            .description("acme/widget#42 · Ada Lovelace · 2 hours ago")
            .on_click(|_, _, _| {})
            .context_menu(item_menu)
    };
    column()
        .w(Width::Dialog)
        .gap(Space::Md)
        .child(item("size-default", ItemSize::Default))
        .child(item("size-sm", ItemSize::Sm))
        .child(
            Item::new("size-xs")
                .size(ItemSize::Xs)
                .variant(ItemVariant::Outline)
                .media(ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB))
                .title("Add a cache in front of the notifications reader")
                .on_click(|_, _, _| {}),
        )
        .child(
            Item::new("size-xs-selected")
                .size(ItemSize::Xs)
                .media(ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
                .title("Notifications are read twice after a restart")
                .selected(true)
                .on_click(|_, _, _| {}),
        )
        .into_any_element()
}

fn linked(index: usize) -> LinkedItem {
    let rows = [
        (
            ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            "acme/infra!88",
            "",
            "Add the 1.3 release files",
        ),
        (
            ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
            "KEY-1288",
            "part of",
            "Release the extension for 1.3",
        ),
        (
            ItemMark::new(ItemType::MergeRequest, ItemState::Draft, samples::GITLAB),
            "acme/infra!103",
            "needs",
            "Update the pipeline references",
        ),
        (
            ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB),
            "acme/widget#42",
            "fixed by",
            "Add a cache in front of the notifications reader",
        ),
    ];
    let (mark, reference, relation, title) = rows[index].clone();
    let item = LinkedItem::new(("linked", index), mark, reference, title)
        .on_click(|_, _, _| {})
        .context_menu(item_menu);
    if relation.is_empty() {
        item
    } else {
        item.relation(relation)
    }
}

fn item_group(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::Margin)
        .child(
            ItemGroup::new("group", "Linked items")
                .item(linked(0).selected(true))
                .item(linked(1))
                .item(linked(2))
                .item(linked(3)),
        )
        .into_any_element()
}

/// The menu of a person, on every name.
pub(super) fn person_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Show their open work").icon(IconName::CircleUser))
        .item(MenuItem::new("Ask the agent about them").icon(IconName::Sparkles))
        .item(MenuItem::new("Copy the name").icon(IconName::Copy))
}

/// The menu of a check.
pub(super) fn check_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Open the log").icon(IconName::FileText))
        .item(MenuItem::new("Run again").icon(IconName::Repeat))
        .item(MenuItem::new("Ask the agent why it failed").icon(IconName::Sparkles))
        .separator()
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
}

/// A person named in a line of text.
pub(super) fn person(id: &'static str, name: &'static str) -> TextLink {
    TextLink::new(id, name).on_click(|_, _, _| {}).context_menu(person_menu)
}

/// A branch named in a line of text.
pub(super) fn branch(id: &'static str, name: &'static str) -> TextLink {
    TextLink::new(id, name).mono(true).on_click(|_, _, _| {})
}

/// A line of words and links, wrapping.
pub(super) fn line() -> Div {
    div().flex().flex_wrap().items_center().gap_x(Space::Xs)
}

fn text_links(_: &mut Window, _: &mut App) -> AnyElement {
    line()
        .child(person("tl-ada", "Ada Lovelace"))
        .child(Label::secondary("wants to merge 2 commits into"))
        .child(branch("tl-branch", "1.3.x"))
        .child(Label::secondary("from"))
        .child(branch("tl-from", "update-1.3.x-files"))
        .into_any_element()
}

/// A link that gives way to the tool after it ([`TextLink::cut`]), focused from the keyboard: its
/// ring shows whole around it, short or cut, and cut, its tooltip says it whole.
fn text_link_cut_focused(_: &mut Window, _: &mut App) -> AnyElement {
    let row = |[id, open]: [&'static str; 2], reference: &'static str| {
        div()
            .w(Width::Side)
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(
                TextLink::new(id, reference)
                    .cut(crate::Cut::Middle)
                    .on_click(|_, _, _| {})
                    .show_focus(true),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_shrink_0()
                    .child(tool(open, IconName::ExternalLink, "Open in browser")),
            )
    };
    column()
        .gap(Space::Lg)
        .child(row(["tl-short", "tl-short-open"], "acme/infra!88"))
        .child(row(
            ["tl-long", "tl-long-open"],
            "podman-desktop/extension-kubernetes-dashboard#1633",
        ))
        .into_any_element()
}

/// A label colour, as a forge sends it (a value of the data, not of the theme).
pub(super) fn forge_color(hue: f32) -> Hsla {
    Hsla {
        h: hue,
        s: 0.65,
        l: 0.5,
        a: 1.,
    }
}

/// A reference longer than its line, as wide as the margin then as a side panel: it gives way,
/// cut in its middle so its owner and number show, and its tools keep their room. A real public
/// pull request of podman-desktop; `item-header-long-reference-tooltip` rests the pointer on the
/// reference, which shows whole.
fn item_header_long_reference(_: &mut Window, _: &mut App) -> AnyElement {
    let header = |[id, open, more]: [&'static str; 3]| {
        ItemHeader::new(
            id,
            ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
            "podman-desktop/extension-kubernetes-dashboard#1633",
            "chore(deps): bump cronstrue from 3.3.0 to 3.4.0",
        )
        .on_reference(|_, _, _| {})
        .context_menu(item_menu)
        .tool(tool(open, IconName::ExternalLink, "Open in browser"))
        .tool(DropdownMenu::new(tool(more, IconName::Ellipsis, "More"), item_menu))
    };
    column()
        .gap(Space::Xl)
        .child(
            div()
                .w(Width::Margin)
                .child(header(["long-margin", "long-margin-open", "long-margin-more"])),
        )
        .child(
            div()
                .w(Width::Side)
                .child(header(["long-side", "long-side-open", "long-side-more"])),
        )
        .into_any_element()
}

/// Who opened it, by their small avatar at the start of the byline: real public pull requests
/// of podman-desktop. dependabot\[bot\]'s picture (its public avatar, a file the app keeps) is
/// loaded; the other author's is not there, so their initials show.
fn item_header_author_avatar(_: &mut Window, _: &mut App) -> AnyElement {
    let dependabot: &std::path::Path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/stories/data/dependabot.png").as_ref();
    column()
        .w(Width::Margin)
        .gap(Space::Xl)
        .child(
            ItemHeader::new(
                "header-dependabot",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                "podman-desktop/podman-desktop#20522",
                "chore(deps): bump tar from 8.1.4 to 8.1.5",
            )
            .on_reference(|_, _, _| {})
            .author("dependabot[bot]", Some(dependabot.into()))
            .byline(
                line()
                    .child(person("header-dependabot-name", "dependabot[bot]"))
                    .child(Label::secondary("wants to merge 1 commit into"))
                    .child(branch("header-dependabot-base", "main"))
                    .child(Label::secondary("· 7 hours ago")),
            ),
        )
        .child(
            ItemHeader::new(
                "header-author",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                "podman-desktop/podman-desktop#20504",
                "fix(renderer): refresh containers when the start request completes",
            )
            .on_reference(|_, _, _| {})
            .author(
                "DeviceDidWhat",
                Some(std::path::Path::new("/nonexistent/gargouille/avatars/DeviceDidWhat.png").into()),
            )
            .byline(
                line()
                    .child(person("header-author-name", "DeviceDidWhat"))
                    .child(Label::secondary("wants to merge 2 commits into"))
                    .child(branch("header-author-base", "main"))
                    .child(Label::secondary("· 1 day ago")),
            ),
        )
        .into_any_element()
}

/// The same item's header with its reference line, then without it, as under a Linked list
/// that shows it already: the title first, its tools at the end of its first line. Real
/// public pull requests of podman-desktop: a long title with its byline and label, as in a
/// session's margin, and a title that fits on one line.
fn item_header_without_reference(_: &mut Window, _: &mut App) -> AnyElement {
    const LONG: &str =
        "fix(extension/podman): warn when WSL is too old for the installed Podman version (backport #20063)";
    let header = |[id, state, open, more]: [&'static str; 4], number: u32, title: &'static str| {
        ItemHeader::new(
            id,
            ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB)
                .label(state, "Merged pull request"),
            format!("podman-desktop/podman-desktop#{number}"),
            title,
        )
        .on_reference(|_, _, _| {})
        .context_menu(item_menu)
        .tool(tool(open, IconName::ExternalLink, "Open in browser"))
        .tool(DropdownMenu::new(tool(more, IconName::Ellipsis, "More"), item_menu))
    };
    column()
        .w(Width::Margin)
        .gap(Space::Xl)
        .child(header(
            [
                "unreferenced-with",
                "unreferenced-with-state",
                "unreferenced-with-open",
                "unreferenced-with-more",
            ],
            20170,
            LONG,
        ))
        .child(
            header(
                [
                    "unreferenced-long",
                    "unreferenced-long-state",
                    "unreferenced-long-open",
                    "unreferenced-long-more",
                ],
                20170,
                LONG,
            )
            .without_reference()
            .author("mergify[bot]", None)
            .byline(
                line()
                    .child(person("unreferenced-long-author", "mergify[bot]"))
                    .child(Label::secondary("merged 2 commits into"))
                    .child(branch("unreferenced-long-base", "1.30.x")),
            )
            .label_tag(LabelTag::new(
                "unreferenced-long-label",
                "domain/containers/reviewed",
                forge_color(0.33),
            )),
        )
        .child(
            header(
                [
                    "unreferenced-short",
                    "unreferenced-short-state",
                    "unreferenced-short-open",
                    "unreferenced-short-more",
                ],
                15878,
                "chore: update SECURITY.md",
            )
            .without_reference(),
        )
        .into_any_element()
}

fn item_headers(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .w(Width::Margin)
        .gap(Space::Xl)
        .child(
            ItemHeader::new(
                "header-pr",
                ItemMark::new(ItemType::PullRequest, ItemState::Draft, samples::GITHUB)
                    .label("header-pr-state", "Draft pull request"),
                "acme/widget#42",
                "Add a cache in front of the notifications reader",
            )
            .on_reference(|_, _, _| {})
            .context_menu(item_menu)
            .tool(tool("header-pr-open", IconName::ExternalLink, "Open in browser"))
            .tool(DropdownMenu::new(
                tool("header-pr-more", IconName::Ellipsis, "More"),
                item_menu,
            ))
            .byline(
                line()
                    .child(person("header-pr-author", "Ada Lovelace"))
                    .child(Label::secondary("wants to merge 3 commits into"))
                    .child(branch("header-pr-base", "main"))
                    .child(Label::secondary("· 2 hours ago")),
            )
            .label_tag(LabelTag::new("header-pr-perf", "performance", forge_color(0.08)))
            .label_tag(LabelTag::new("header-pr-reader", "reader", forge_color(0.55)))
            .action(
                Button::new("header-pr-ready", "Ready for review")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Sm),
            )
            .action(
                Button::new("header-pr-review", "Review code")
                    .leading_icon(IconName::FileDiff)
                    .size(ControlSize::Sm),
            ),
        )
        .child(
            ItemHeader::new(
                "header-ticket",
                ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA)
                    .label("header-ticket-state", "In progress ticket"),
                "KEY-1288",
                "Release the extension for the 1.3 stream",
            )
            .on_reference(|_, _, _| {})
            .tool(tool("header-ticket-open", IconName::ExternalLink, "Open in browser"))
            .byline(
                line()
                    .child(Label::secondary("Story · reported by"))
                    .child(person("header-ticket-reporter", "Grace Hopper")),
            ),
        )
        .into_any_element()
}

fn linked_items_section(_: &mut Window, cx: &mut App) -> AnyElement {
    let danger = cx.theme().danger;
    div()
        .w(Width::Margin)
        .child(
            LinkedItems::new("linked-section", "Linked")
                .action(tool("linked-add", IconName::Plus, "Link an item"))
                .item(linked(0).selected(true))
                .item(linked(1))
                .item(linked(2).action(Icon::new(IconName::CircleX).text_color(danger)))
                .done("Merged or closed", [linked(3)]),
        )
        .into_any_element()
}

/// What the session found and the item does not link yet, under what it links: Link or Dismiss.
fn linked_items_suggested(_: &mut Window, _: &mut App) -> AnyElement {
    let offered = |id: &'static str, mark, reference: &'static str, found: &'static str| {
        LinkedItem::new(id, mark, reference, found)
            .on_click(|_, _, _| {})
            .suggestion(
                format!("Link {reference}"),
                |_, _, _| {},
                format!("Dismiss {reference}"),
                |_, _, _| {},
            )
    };
    div()
        .w(Width::Margin)
        .child(
            LinkedItems::new("linked-offered", "Linked")
                .action(tool("linked-offered-add", IconName::Plus, "Link an item"))
                .item(linked(0).selected(true))
                .item(linked(1))
                .suggested(
                    "Suggested by the session",
                    [
                        offered(
                            "offered-7",
                            ItemMark::new(ItemType::Issue, ItemState::Unknown, samples::GITHUB),
                            "acme/widget#7",
                            "opened by the agent",
                        ),
                        offered(
                            "offered-1290",
                            ItemMark::new(ItemType::Ticket, ItemState::Unknown, samples::JIRA),
                            "KEY-1290",
                            "named in a prompt",
                        ),
                    ],
                ),
        )
        .into_any_element()
}

/// Links whose item is not read yet: only its key, its title loading, or why there is none.
fn linked_items_untitled(_: &mut Window, _: &mut App) -> AnyElement {
    let mark = |item_type| ItemMark::new(item_type, ItemState::Unknown, samples::GITHUB);
    div()
        .w(Width::Margin)
        .child(
            LinkedItems::new("linked-untitled", "Linked")
                .item(linked(0))
                .item(
                    LinkedItem::untitled("untitled-bare", mark(ItemType::Issue), "acme/widget#9")
                        .on_click(|_, _, _| {}),
                )
                .item(
                    LinkedItem::untitled("untitled-loading", mark(ItemType::PullRequest), "acme/widget#51")
                        .loading("Loading")
                        .on_click(|_, _, _| {}),
                )
                .item(
                    LinkedItem::untitled(
                        "untitled-missing",
                        ItemMark::new(ItemType::Ticket, ItemState::Unknown, samples::JIRA),
                        "KEY-1301",
                    )
                    .relation("part of")
                    .missing("Not found, or no access")
                    .on_click(|_, _, _| {}),
                ),
        )
        .into_any_element()
}

fn linked_items_empty(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::Margin)
        .child(
            LinkedItems::new("linked-none", "Linked")
                .action(tool("linked-none-add", IconName::Plus, "Link an item"))
                .empty("Nothing linked yet. Items the agent opens are linked here."),
        )
        .into_any_element()
}

fn merge_boxes(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .w(Width::Margin)
        .gap(Space::Md)
        .child(
            MergeBox::new("merge-blocked", CheckState::Failure, "Merging is blocked")
                .description("1 approval needed: yours was reset by a new commit")
                .requirement(CheckState::Failure, "1 of 2 approvals")
                .requirement(CheckState::Pending, "Checks running: 1 of 12")
                .requirement(CheckState::Success, "No conflicts with 1.3.x")
                .action(
                    Button::new("merge-blocked-auto", "Merge when ready")
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm),
                ),
        )
        .child(
            MergeBox::new("merge-ready", CheckState::Success, "Ready to merge")
                .description("Squash 3 commits into main")
                .action(
                    Button::new("merge-ready-merge", "Squash and merge")
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm),
                )
                .action(DropdownMenu::new(
                    Button::new("merge-ready-method", "Method").size(ControlSize::Sm),
                    |_, _| {
                        Menu::new()
                            .item(MenuItem::new("Squash and merge").checked(true))
                            .item(MenuItem::new("Rebase and merge"))
                            .item(MenuItem::new("Create a merge commit"))
                    },
                )),
        )
        .into_any_element()
}

pub(super) fn reviewer(id: &'static str, name: &'static str, state: ReviewState, label: &'static str) -> Reviewer {
    Reviewer::new(id, name, state, label)
        .on_click(|_, _, _| {})
        .context_menu(person_menu)
}

/// A reviewer named as GitLab names a project's bot, as narrow as a side panel: the name gives
/// way, cut at its end, and where they stand keeps its room.
fn reviewer_long_name(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::Side)
        .child(ItemGroup::new("long-reviewers", "Reviewers").item(reviewer(
            "rev-bot",
            "group_191354_bot_7efa53e22c1fdd8684781a8522a1658d",
            ReviewState::Approved,
            "approved",
        )))
        .into_any_element()
}

fn reviewers(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::Margin)
        .child(
            ItemGroup::new("reviewers", "Reviewers")
                .item(
                    reviewer("rev-you", "You", ReviewState::Dismissed, "reset by a push")
                        .action(Button::new("rev-you-again", "Approve again").size(ControlSize::Sm)),
                )
                .item(reviewer("rev-grace", "Grace Hopper", ReviewState::Approved, "approved").note("code owner"))
                .item(reviewer(
                    "rev-alan",
                    "Alan Turing",
                    ReviewState::ChangesRequested,
                    "changes requested",
                ))
                .item(reviewer("rev-ada", "Ada Lovelace", ReviewState::Commented, "commented"))
                .item(reviewer(
                    "rev-linus",
                    "Linus Torvalds",
                    ReviewState::Pending,
                    "requested",
                )),
        )
        .into_any_element()
}

/// A check of a change, clickable to its log, with its menu.
pub(super) fn check(id: &'static str, state: CheckState, name: &'static str, detail: &'static str) -> CheckRow {
    CheckRow::new(id, state, name)
        .detail(detail)
        .on_click(|_, _, _| {})
        .context_menu(check_menu)
}

fn checks_section(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::Margin)
        .child(
            Collapsible::new("checks", "Checks")
                .count(12)
                .description("1 failed, 1 running, 10 passed")
                .open(true)
                .trailing(tool("checks-rerun", IconName::Repeat, "Run the failed ones again"))
                .content(
                    column()
                        .gap(Space::Xxs)
                        .child(
                            check(
                                "ck-test",
                                CheckState::Failure,
                                "test (windows-2025)",
                                "failed at Run tests · 6m 03s",
                            )
                            .steps([
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Skipped,
                                Segment::Failed,
                                Segment::Waiting,
                            ]),
                        )
                        .child(
                            check("ck-visual", CheckState::Pending, "visual", "~1m 40s left").steps([
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Running(0.55),
                                Segment::Waiting,
                                Segment::Waiting,
                            ]),
                        )
                        .child(
                            Collapsible::new("checks-passed", "Passed")
                                .count(10)
                                .content(column().child(check("ck-lint", CheckState::Success, "lint", "1m 52s"))),
                        ),
                ),
        )
        .into_any_element()
}

fn discussion(_: &mut Window, cx: &mut App) -> AnyElement {
    super::live::install(cx);
    let home = super::live::key("acme/widget#42");
    column()
        .w(Width::Margin)
        .gap(Space::Md)
        .child(
            Comment::new("disc-grace", "Grace Hopper")
                .size(ControlSize::Sm)
                .role("Maintainer")
                .time(RelativeTime::new("disc-grace-time", "1d", "3 December 2026, 09:40"))
                .action(tool("disc-grace-reply", IconName::Reply, "Reply"))
                .action(DropdownMenu::new(
                    tool("disc-grace-more", IconName::Ellipsis, "More"),
                    person_menu,
                ))
                .body(
                    Markdown::new(
                        "disc-grace-body",
                        "Can the cache be dropped on each sync round? Otherwise #40's pages go stale.",
                    )
                    .home(home.clone()),
                ),
        )
        .child(
            TimelineEvent::new(
                "disc-push",
                IconName::GitCommitHorizontal,
                "Ada Lovelace",
                "pushed 2 commits",
            )
            .size(ControlSize::Sm)
            .time(RelativeTime::new("disc-push-time", "20h", "3 December 2026, 18:26")),
        )
        .child(
            Comment::new("disc-ada", "Ada Lovelace")
                .size(ControlSize::Sm)
                .time(RelativeTime::new("disc-ada-time", "20h", "3 December 2026, 18:30"))
                .body(
                    Markdown::new(
                        "disc-ada-body",
                        "Done: the cache is **dropped on every sync round**, and fixes #7.",
                    )
                    .home(home),
                ),
        )
        .into_any_element()
}

fn facts_with_elements(_: &mut Window, cx: &mut App) -> AnyElement {
    let added = cx.theme().success;
    div()
        .w(Width::Margin)
        .child(
            DescriptionList::new("facts-elements", "Details")
                .entry(
                    "Assignee",
                    line()
                        .gap_x(Space::Sm)
                        .child(Avatar::new("fact-avatar", "Ada Lovelace").size(ControlSize::Sm))
                        .child(person("fact-assignee", "Ada Lovelace")),
                )
                .entry(
                    "Reviewers",
                    AvatarGroup::new("fact-reviewers", "Reviewers")
                        .size(ControlSize::Md)
                        .child(Avatar::new("fact-r1", "Grace Hopper"))
                        .child(Avatar::new("fact-r2", "Alan Turing"))
                        .child(Avatar::new("fact-r3", "Linus Torvalds")),
                )
                .entry(
                    "Labels",
                    line()
                        .gap(Space::Xs)
                        .child(LabelTag::new("fact-perf", "performance", forge_color(0.08)))
                        .child(LabelTag::new("fact-reader", "reader", forge_color(0.55))),
                )
                .entry("Branch", branch("fact-branch", "cache-reader"))
                .item("Milestone", "1.3")
                .entry(
                    "Changes",
                    line()
                        .child(Label::new("+212").id("fact-plus").text_color(added))
                        .child(Label::new("−18 in 7 files").id("fact-minus")),
                ),
        )
        .into_any_element()
}

/// The people of an item, who `@` offers.
pub(super) fn participants() -> Vec<Person> {
    vec![
        Person::new("grace", "Grace Hopper"),
        Person::new("ada", "Ada Lovelace"),
        Person::new("alan", "Alan Turing"),
        Person::new("linus", "Linus Torvalds"),
    ]
}

/// A comment editor's state, `text` typed into it, its caret at the end.
pub(super) fn editor_with(
    key: &'static str,
    home: &'static str,
    text: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CommentEditorState> {
    super::live::install(cx);
    let state = window.use_keyed_state(key, cx, |window, cx| {
        CommentEditorState::new("Leave a comment", window, cx)
            .home(super::live::key(home))
            .people(participants())
    });
    if !text.is_empty() && state.read(cx).is_empty(cx) {
        state.update(cx, |state, cx| {
            state.input().update(cx, |input, cx| {
                input.set_value(text, window, cx);
                let end = u32::try_from(text.encode_utf16().count()).unwrap_or_default();
                input.set_cursor_position(Position::new(0, end), window, cx);
            });
            state.changed(window, cx);
        });
    }
    state
}

/// The comment editor of an item's discussion.
pub(super) fn editor(id: &'static str, state: &Entity<CommentEditorState>) -> CommentEditor {
    CommentEditor::new(id, state, "Comment", "Comment")
        .hint("@ people · # items")
        .action(
            Button::new((ElementId::from(id), "draft"), "Draft with Claude")
                .leading_icon(IconName::Sparkles)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
        )
}

fn comment_editor(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = editor_with("comment-editor-state", "acme/widget#42", "", window, cx);
    div()
        .w(Width::Margin)
        .child(editor("comment-editor", &state))
        .into_any_element()
}

/// The comment editor focused, empty: the field's ring, as every text field's.
fn comment_editor_focused(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = editor_with("comment-editor-focused-state", "acme/widget#42", "", window, cx);
    let focus = gpui_kit::Focusable::focus_handle(state.read(cx).input().read(cx), cx);
    super::forms::focus_first(&focus, window, cx);
    div()
        .w(Width::Margin)
        .child(editor("comment-editor-focused", &state))
        .into_any_element()
}

fn comment_editor_people(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = editor_with(
        "comment-editor-people-state",
        "acme/widget#42",
        "Thanks! Could @",
        window,
        cx,
    );
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(div().w(Width::Margin).child(editor("comment-editor-people", &state)))
        .into_any_element()
}

/// An editor whose `@` is followed by `typed`, its owner looking for people: `found` once they
/// came, else the searching row.
fn editor_looking(
    key: &'static str,
    typed: &'static str,
    found: Option<Vec<Person>>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CommentEditorState> {
    let state = editor_with(key, "acme/widget#42", typed, window, cx);
    // The owner answers once, as an owner does when what follows the `@` changes.
    let answered = window.use_keyed_state(gpui_kit::SharedString::from(format!("{key}-answered")), cx, |_, _| {
        false
    });
    if !*answered.read(cx) {
        answered.update(cx, |answered, _| *answered = true);
        let query = typed.rsplit_once('@').map_or("", |(_, query)| query);
        state.update(cx, |state, cx| match found {
            Some(people) => state.found(query, people, cx),
            None => state.searching(query, "Searching GitHub…", cx),
        });
    }
    state
}

/// `@ad` typed: Ada, known, at once; GitHub searched under her.
fn comment_editor_searching(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = editor_looking("comment-editor-searching-state", "Thanks! Could @ad", None, window, cx);
    bottom(editor("comment-editor-searching", &state))
}

/// The people GitHub found, under Ada, the selection still on her.
fn comment_editor_found(window: &mut Window, cx: &mut App) -> AnyElement {
    let found = vec![
        Person::new("ada", "Ada Lovelace"),
        Person::new("adamwathan", "Adam Wathan"),
        Person::new("addyosmani", "Addy Osmani"),
    ];
    let state = editor_looking(
        "comment-editor-found-state",
        "Thanks! Could @ad",
        Some(found),
        window,
        cx,
    );
    bottom(editor("comment-editor-found", &state))
}

/// On Jira Cloud people have no handle anyone reads: each is shown by their name, and picked,
/// their mention (`[~accountid:…]`) goes into the comment.
fn comment_editor_found_named(window: &mut Window, cx: &mut App) -> AnyElement {
    let found = vec![
        Person::named("Adi Shamir", "[~accountid:5b10ac8d82e05b22cc7d4ef5]"),
        Person::named("Nadia Heninger", "[~accountid:5b10a2844c20165700f1d2c3]"),
    ];
    let state = editor_looking(
        "comment-editor-found-named-state",
        "Thanks! Could @adi",
        Some(found),
        window,
        cx,
    );
    bottom(editor("comment-editor-found-named", &state))
}

/// `element` at the bottom of the story, the margin's width, so its list opens upwards.
fn bottom(element: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(div().w(Width::Margin).child(element))
        .into_any_element()
}

fn comment_editor_items(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = editor_with("comment-editor-items-state", "acme/widget#42", "Same as #", window, cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(div().w(Width::Margin).child(editor("comment-editor-items", &state)))
        .into_any_element()
}
