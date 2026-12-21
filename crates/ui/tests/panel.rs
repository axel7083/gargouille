//! An item's panel in a window: a group of items is one tab stop the arrows move in, its sections
//! fold by click and by keyboard, the merged or closed linked items start folded, and the comment
//! editor mentions people, posts, and takes new people while a comment is typed: it tells its
//! owner what follows `@`, takes the people found later under a searching row without moving
//! its selection, and inserts a person's mention.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{
    Collapsible, CommentEditor, CommentEditorEvent, CommentEditorState, ItemGroup, ItemMark, Label, LinkedItem,
    LinkedItems, Person, samples,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Entity, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

fn linked(index: usize, opened: &Rc<Cell<Option<usize>>>, state: ItemState) -> LinkedItem {
    let opened = opened.clone();
    LinkedItem::new(
        ("linked", index),
        ItemMark::new(ItemType::PullRequest, state, samples::GITHUB),
        format!("acme/widget#{index}"),
        "A change",
    )
    .on_click(move |_, _, _| opened.set(Some(index)))
}

struct Panel {
    opened: Rc<Cell<Option<usize>>>,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                ItemGroup::new("group", "Linked items")
                    .item(linked(0, &self.opened, ItemState::Open))
                    .item(linked(1, &self.opened, ItemState::Open))
                    .item(linked(2, &self.opened, ItemState::Open)),
            )
            .child(
                Collapsible::new("section", "Checks")
                    .open(true)
                    .content(Label::new("lint passed").id("section-content")),
            )
            .child(
                LinkedItems::new("links", "Linked")
                    .item(linked(3, &self.opened, ItemState::Open))
                    .done("Merged or closed", [linked(4, &self.opened, ItemState::Merged)]),
            )
    }
}

fn group_item(index: usize) -> ElementId {
    ElementId::from(("linked", index))
}

#[gpui_kit::test]
fn a_group_of_items_is_one_tab_stop_the_arrows_move_in(cx: &mut TestAppContext) {
    init(cx);
    let opened = Rc::new(Cell::new(None));
    let (_, cx) = cx.add_window_view({
        let opened = opened.clone();
        move |_, _| Panel { opened }
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let group = window.find("group");
        assert_eq!(group.role(), Some(gpui_kit::Role::ListBox));
        assert_eq!(window.find(group_item(0)).role(), Some(gpui_kit::Role::ListBoxOption));
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, _| assert_eq!(window.find("group").focused(), Some(true), "Tab reaches the group"));

    cx.simulate_keystrokes("down down enter");
    assert_eq!(opened.get(), Some(2), "Down twice, then Enter, opens the third");
    cx.simulate_keystrokes("up space");
    assert_eq!(opened.get(), Some(1), "Up, then Space, opens the second");
    cx.simulate_keystrokes("home enter");
    assert_eq!(opened.get(), Some(0), "Home goes to the first");

    // The next Tab leaves the group: its items are not tab stops of their own.
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    cx.update(|window, _| {
        assert_eq!(window.find("group").focused(), Some(false));
        assert_ne!(window.find(group_item(1)).focused(), Some(true));
    });

    // A click opens its item too.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(group_item(1), cx);
    });
    assert_eq!(opened.get(), Some(1));
}

fn header(id: &'static str) -> ElementId {
    (ElementId::from(id), "header").into()
}

#[gpui_kit::test]
fn a_section_folds_on_a_click_and_on_the_keyboard(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Panel { opened: Rc::default() });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header("section")).expanded(), Some(true));
        assert!(window.try_find("section-content").is_some());
        window.click(header("section"), cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(header("section")).expanded(),
            Some(false),
            "a click folds it"
        );
        assert!(window.try_find("section-content").is_none());
    });
}

#[gpui_kit::test]
fn tab_reaches_a_section_and_enter_folds_it(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Panel { opened: Rc::default() });
    cx.run_until_parked();
    // Tab: the group of items, then the section's header.
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.focus_next(cx);
        });
        cx.run_until_parked();
    }
    cx.update(|window, _| {
        assert_eq!(
            window.find(header("section")).focused(),
            Some(true),
            "Tab reaches the header"
        );
    });
    gargouille_ui::test_support::press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header("section")).expanded(), Some(false), "Enter folds it");
    });
    gargouille_ui::test_support::press(cx, "space");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(header("section")).expanded(),
            Some(true),
            "Space unfolds it"
        );
    });
}

#[gpui_kit::test]
fn merged_or_closed_linked_items_start_folded(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Panel { opened: Rc::default() });
    cx.run_until_parked();
    let done: ElementId = (ElementId::from("links"), "done").into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(group_item(3)).is_some(), "open work shows");
        assert!(window.try_find(group_item(4)).is_none(), "what is over is folded");
        assert_eq!(window.find((done.clone(), "header")).expanded(), Some(false));
        window.click((done.clone(), "header"), cx);
        window.render_frame(cx);
        assert!(window.try_find(group_item(4)).is_some(), "a click shows what is over");
    });
}

struct Discussion {
    editor: Entity<CommentEditorState>,
    posted: Vec<String>,
    /// What the editor told was typed after `@`, in order: `None` once it stopped.
    asked: Vec<Option<String>>,
}

impl Render for Discussion {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(CommentEditor::new("editor", &self.editor, "Comment", "Comment"))
    }
}

#[gpui_kit::test]
fn the_comment_editor_mentions_people_and_posts(cx: &mut TestAppContext) {
    init(cx);
    let (discussion, cx) = cx.add_window_view(|window, cx| {
        let editor = cx.new(|cx| {
            CommentEditorState::new("Leave a comment", window, cx).people(vec![
                Person::new("grace", "Grace Hopper"),
                Person::new("ada", "Ada Lovelace"),
            ])
        });
        cx.subscribe(
            &editor,
            |discussion: &mut Discussion, _, event: &CommentEditorEvent, _| {
                if let CommentEditorEvent::Submit(text) = event {
                    discussion.posted.push(text.clone());
                }
            },
        )
        .detach();
        Discussion {
            editor,
            posted: Vec::new(),
            asked: Vec::new(),
        }
    });
    cx.update(|window, cx| {
        let input = discussion.read(cx).editor.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();

    cx.simulate_input("Thanks @gr");
    cx.run_until_parked();
    cx.read(|cx| assert!(discussion.read(cx).editor.read(cx).is_choosing(), "@ lists people"));
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    cx.read(|cx| {
        let editor = discussion.read(cx).editor.read(cx);
        assert!(!editor.is_choosing(), "Enter picks and closes the list");
        assert_eq!(editor.input().read(cx).value().as_ref(), "Thanks @grace ");
        assert!(discussion.read(cx).posted.is_empty(), "picking posts nothing");
    });

    gargouille_ui::test_support::press(cx, "enter");
    cx.simulate_input("done");
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(
            discussion.read(cx).posted,
            ["Thanks @grace \ndone"],
            "Ctrl+Enter (Cmd+Enter on macOS) posts"
        );
        assert!(discussion.read(cx).editor.read(cx).is_empty(cx));
    });
}

#[gpui_kit::test]
fn the_people_offered_change_while_text_is_typed(cx: &mut TestAppContext) {
    init(cx);
    let (discussion, cx) = cx.add_window_view(|window, cx| Discussion {
        editor: cx.new(|cx| {
            CommentEditorState::new("Leave a comment", window, cx).people(vec![Person::new("grace", "Grace Hopper")])
        }),
        posted: Vec::new(),
        asked: Vec::new(),
    });
    cx.update(|window, cx| {
        let input = discussion.read(cx).editor.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();

    cx.simulate_input("Thanks @ad");
    cx.run_until_parked();
    cx.read(|cx| assert!(!discussion.read(cx).editor.read(cx).is_choosing(), "no Ada yet"));

    // The item's participants arrive while the comment is being written.
    cx.update(|_, cx| {
        let editor = discussion.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_people(
                vec![Person::new("grace", "Grace Hopper"), Person::new("ada", "Ada Lovelace")],
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let editor = discussion.read(cx).editor.read(cx);
        assert_eq!(editor.input().read(cx).value().as_ref(), "Thanks @ad", "the text stays");
        assert!(editor.is_choosing(), "the new people are offered at once");
    });
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(
            discussion.read(cx).editor.read(cx).input().read(cx).value().as_ref(),
            "Thanks @ada ",
            "a new person can be picked"
        );
    });

    // Typed after the change, `@` offers the new list too, and fewer people close the list.
    cx.simulate_input("and @gr");
    cx.run_until_parked();
    cx.read(|cx| assert!(discussion.read(cx).editor.read(cx).is_choosing()));
    cx.update(|_, cx| {
        let editor = discussion.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_people(vec![Person::new("ada", "Ada Lovelace")], cx);
        });
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let editor = discussion.read(cx).editor.read(cx);
        assert!(!editor.is_choosing(), "Grace is no longer offered");
        assert_eq!(editor.input().read(cx).value().as_ref(), "Thanks @ada and @gr");
    });

    // A list the user closed stays closed when the people change; typing opens it again.
    cx.simulate_input("a");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let editor = discussion.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_people(vec![Person::new("grace", "Grace Hopper")], cx);
        });
    });
    cx.run_until_parked();
    cx.read(|cx| assert!(discussion.read(cx).editor.read(cx).is_choosing()));
    gargouille_ui::test_support::press(cx, "escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let editor = discussion.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_people(
                vec![
                    Person::new("grace", "Grace Hopper"),
                    Person::new("grant", "Grant Imahara"),
                ],
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.read(|cx| assert!(!discussion.read(cx).editor.read(cx).is_choosing(), "Escape is kept"));
    cx.simulate_input("n");
    cx.run_until_parked();
    cx.read(|cx| assert!(discussion.read(cx).editor.read(cx).is_choosing(), "typing offers again"));
}

/// A discussion whose editor offers `people`, every event it sends kept, its field focused.
fn discussion(cx: &mut TestAppContext, people: Vec<Person>) -> (Entity<Discussion>, &mut VisualTestContext) {
    init(cx);
    let (discussion, cx) = cx.add_window_view(|window, cx| {
        let editor = cx.new(|cx| CommentEditorState::new("Leave a comment", window, cx).people(people));
        cx.subscribe(
            &editor,
            |discussion: &mut Discussion, _, event: &CommentEditorEvent, _| match event {
                CommentEditorEvent::Submit(text) => discussion.posted.push(text.clone()),
                CommentEditorEvent::Mention(query) => discussion.asked.push(query.clone()),
            },
        )
        .detach();
        Discussion {
            editor,
            posted: Vec::new(),
            asked: Vec::new(),
        }
    });
    cx.update(|window, cx| {
        let input = discussion.read(cx).editor.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    (discussion, cx)
}

/// The editor's state, to change as its owner does.
fn editor_of(discussion: &Entity<Discussion>, cx: &mut VisualTestContext) -> Entity<CommentEditorState> {
    cx.read(|cx| discussion.read(cx).editor.clone())
}

/// The choices the list shows, by their accessible names, and the one selected.
fn offered(cx: &mut VisualTestContext) -> (Vec<String>, Option<String>) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let options = window.find_all_by_role(gpui_kit::Role::ListBoxOption);
        let names = options
            .iter()
            .map(|option| option.label().unwrap_or_default().to_owned())
            .collect();
        let selected = options
            .iter()
            .find(|option| option.selected() == Some(true))
            .map(|option| option.label().unwrap_or_default().to_owned());
        (names, selected)
    })
}

/// Whether a status saying `label` is in sight.
fn status_says(label: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(gpui_kit::Role::Status)
            .iter()
            .any(|status| status.label() == Some(label) && status.visible())
    })
}

fn value(discussion: &Entity<Discussion>, cx: &mut VisualTestContext) -> String {
    cx.read(|cx| discussion.read(cx).editor.read(cx).input().read(cx).value().to_string())
}

#[gpui_kit::test]
fn the_comment_editor_tells_its_owner_what_follows_at(cx: &mut TestAppContext) {
    let (discussion, cx) = discussion(cx, vec![Person::new("grace", "Grace Hopper")]);
    let asked = |cx: &mut VisualTestContext| cx.read(|cx| discussion.read(cx).asked.clone());
    let some = |text: &str| Some(text.to_owned());

    cx.simulate_input("Hi @gr");
    cx.run_until_parked();
    assert_eq!(
        asked(cx),
        [some(""), some("g"), some("gr")],
        "each change of what follows @, once, from the @ alone"
    );

    // New people offered tell nothing: the text after @ did not change.
    let editor = editor_of(&discussion, cx);
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_people(vec![Person::new("gregory", "Gregory")], cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(asked(cx).len(), 3);

    gargouille_ui::test_support::press(cx, "escape");
    cx.run_until_parked();
    assert_eq!(
        asked(cx).last(),
        Some(&None),
        "Escape closes the list: the owner can stop"
    );
    cx.simulate_input("e");
    cx.run_until_parked();
    assert_eq!(asked(cx).last(), Some(&some("gre")), "typing again asks again");
    cx.simulate_input(" and");
    cx.run_until_parked();
    assert_eq!(asked(cx)[4..], [some("gre"), None], "a space ends the @, told once");
    cx.simulate_input(" @");
    cx.run_until_parked();
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(value(&discussion, cx), "Hi @gre and @gregory ");
    assert_eq!(asked(cx)[6..], [some(""), None], "picking a person ends the @");
}

#[gpui_kit::test]
fn people_found_later_join_the_known_ones_under_a_searching_row(cx: &mut TestAppContext) {
    let (discussion, cx) = discussion(
        cx,
        vec![
            Person::new("grace", "Grace Hopper"),
            Person::new("grant", "Grant Imahara"),
        ],
    );
    let editor = editor_of(&discussion, cx);
    cx.simulate_input("cc @gr");
    cx.run_until_parked();
    assert_eq!(offered(cx).0, ["@grace", "@grant"], "the known people at once");
    assert!(!status_says("Searching…", cx));

    cx.update(|_, cx| editor.update(cx, |editor, cx| editor.searching("gr", "Searching…", cx)));
    cx.run_until_parked();
    assert!(status_says("Searching…", cx), "a searching row, said as a status");
    assert_eq!(offered(cx).0, ["@grace", "@grant"], "the known people stay");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(offered(cx).1.as_deref(), Some("@grant"));

    // Results of an earlier text come too late: they are not this @'s.
    cx.update(|_, cx| editor.update(cx, |editor, cx| editor.found("g", vec![Person::new("gus", "Gus")], cx)));
    cx.run_until_parked();
    assert_eq!(offered(cx).0, ["@grace", "@grant"]);
    assert!(status_says("Searching…", cx), "still searching");

    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found(
                "gr",
                vec![
                    Person::new("grant", "Grant Imahara"),
                    Person::new("gregory", "Gregory House"),
                ],
                cx,
            );
        });
    });
    cx.run_until_parked();
    let (names, selected) = offered(cx);
    assert_eq!(
        names,
        ["@grace", "@grant", "@gregory"],
        "under the known people, once each"
    );
    assert_eq!(selected.as_deref(), Some("@grant"), "the selection stays where it was");
    assert!(!status_says("Searching…", cx), "the searching row goes");

    // The known people change: the selection follows its person, not its place.
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_people(
                vec![
                    Person::new("grant", "Grant Imahara"),
                    Person::new("grace", "Grace Hopper"),
                ],
                cx,
            );
        });
    });
    cx.run_until_parked();
    let (names, selected) = offered(cx);
    assert_eq!(names, ["@grant", "@grace", "@gregory"]);
    assert_eq!(selected.as_deref(), Some("@grant"));
    cx.simulate_keystrokes("down down");
    cx.run_until_parked();
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(value(&discussion, cx), "cc @gregory ", "a person found can be picked");

    // A new text forgets what was found for the last one.
    cx.simulate_input("@gr");
    cx.run_until_parked();
    assert_eq!(offered(cx).0, ["@grant", "@grace"]);
}

#[gpui_kit::test]
fn a_person_is_inserted_as_their_mention_and_shown_by_name(cx: &mut TestAppContext) {
    let (discussion, cx) = discussion(cx, Vec::new());
    let editor = editor_of(&discussion, cx);
    cx.simulate_input("@ada");
    cx.run_until_parked();
    assert!(!cx.read(|cx| editor.read(cx).is_choosing()), "no one known");

    cx.update(|_, cx| editor.update(cx, |editor, cx| editor.searching("ada", "Searching Jira…", cx)));
    cx.run_until_parked();
    assert!(
        cx.read(|cx| editor.read(cx).is_choosing()),
        "the searching row alone opens the list"
    );
    assert!(status_says("Searching Jira…", cx));
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(
        value(&discussion, cx),
        "@ada",
        "Enter with nothing to pick starts no line"
    );
    assert!(cx.read(|cx| editor.read(cx).is_choosing()), "and keeps the list");

    // Jira Cloud: no handle anyone reads, a mention by account id.
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found(
                "ada",
                vec![
                    Person::named("Ada Lovelace", "[~accountid:5b10ac8d82e05b22cc7d4ef5]"),
                    Person::new("adam", "Adam Smith").mention("[~adam]"),
                ],
                cx,
            );
        });
    });
    cx.run_until_parked();
    let (names, selected) = offered(cx);
    assert_eq!(
        names,
        ["Ada Lovelace", "@adam"],
        "a name, or a handle, never an account id"
    );
    assert_eq!(selected.as_deref(), Some("Ada Lovelace"));
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(
        value(&discussion, cx),
        "[~accountid:5b10ac8d82e05b22cc7d4ef5] ",
        "the person's mention, as the source reads it"
    );
    cx.read(|cx| {
        let input = editor.read(cx).input().read(cx);
        let shown: Vec<_> = input
            .tokens()
            .iter()
            .map(|span| span.token().label().to_string())
            .collect();
        assert_eq!(shown, ["@Ada Lovelace"], "the field shows the person by name");
    });
    cx.simulate_input("and @ad");
    cx.run_until_parked();
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found("ad", vec![Person::new("adam", "Adam Smith").mention("[~adam]")], cx);
        });
    });
    cx.run_until_parked();
    gargouille_ui::test_support::press(cx, "enter");
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    assert_eq!(
        cx.read(|cx| discussion.read(cx).posted.clone()),
        ["[~accountid:5b10ac8d82e05b22cc7d4ef5] and [~adam] "],
        "posted with the mentions"
    );
}

#[gpui_kit::test]
fn people_found_stay_while_the_text_after_at_grows(cx: &mut TestAppContext) {
    let (discussion, cx) = discussion(cx, vec![Person::new("grace", "Grace Hopper")]);
    let editor = editor_of(&discussion, cx);
    cx.simulate_input("@gr");
    cx.run_until_parked();
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found(
                "gr",
                vec![
                    Person::new("gregory", "Gregory House"),
                    Person::new("grant", "Grant Imahara"),
                ],
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(offered(cx).1.as_deref(), Some("@gregory"));

    // The owner's search for "gre" is on its way: those found for "gr" that still match stay.
    cx.simulate_input("e");
    cx.run_until_parked();
    let (names, selected) = offered(cx);
    assert_eq!(names, ["@gregory"], "still matching, until the new answer");
    assert_eq!(selected.as_deref(), Some("@gregory"));
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found("gre", vec![Person::new("greta", "Greta Garbo")], cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(offered(cx).0, ["@greta"], "the new answer replaces them");

    // A shorter text is another search: nothing kept.
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(offered(cx).0, ["@grace"]);
}

#[gpui_kit::test]
fn the_searching_row_is_outside_the_list_and_its_scroll(cx: &mut TestAppContext) {
    let many: Vec<Person> = (0..12)
        .map(|index| Person::new(format!("ada{index}"), format!("Ada {index}")))
        .collect();
    let (discussion, cx) = discussion(cx, many.clone());
    let editor = editor_of(&discussion, cx);
    cx.simulate_input("@ada");
    cx.run_until_parked();
    cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor.found("ada", many[6..].to_vec(), cx);
            editor.searching("ada", "Searching…", cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(offered(cx).0.len(), 12, "more than the list shows at once");
    cx.update(|window, cx| {
        window.render_frame(cx);
        let lists = window.find_all_by_role(gpui_kit::Role::ListBox);
        assert_eq!(lists.len(), 1);
        let list = lists[0].clone();
        let status = window
            .find_all_by_role(gpui_kit::Role::Status)
            .into_iter()
            .find(|status| status.label() == Some("Searching…"))
            .expect("the searching row");
        let list_id = list.path().last().expect("the list's id").clone();
        assert!(
            !status.path().contains(&list_id),
            "a status is no option of the list box"
        );
        assert!(
            status.bounds().top() >= list.bounds().bottom(),
            "under the choices, in sight however they scroll: {:?} under {:?}",
            status.bounds(),
            list.bounds()
        );
    });
}

#[gpui_kit::test]
fn leaving_the_at_by_the_caret_or_the_field_ends_it(cx: &mut TestAppContext) {
    let (discussion, cx) = discussion(cx, vec![Person::new("grace", "Grace Hopper")]);
    // Focus events are told only in the active window.
    cx.update(|window, _| window.activate_window());
    let editor = editor_of(&discussion, cx);
    let asked = |cx: &mut VisualTestContext| cx.read(|cx| discussion.read(cx).asked.clone());
    cx.simulate_input("cc @gr");
    cx.run_until_parked();
    assert!(cx.read(|cx| editor.read(cx).is_choosing()));

    cx.simulate_keystrokes("left left left left");
    cx.run_until_parked();
    assert_eq!(asked(cx).last(), Some(&None), "the caret left the @");
    assert!(!cx.read(|cx| editor.read(cx).is_choosing()), "and its list closed");
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert_eq!(
        asked(cx).last(),
        Some(&Some("gr".to_owned())),
        "back at its end, the @ is looked for again"
    );
    assert!(cx.read(|cx| editor.read(cx).is_choosing()));

    // The focus moves on, to the Comment button.
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    assert_eq!(asked(cx).last(), Some(&None), "leaving the field ends it");
    assert!(!cx.read(|cx| editor.read(cx).is_choosing()));
}

struct Row;

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(gargouille_ui::TextLink::new("plain-name", "Ada Lovelace"))
            .child(
                gargouille_ui::Item::new("row")
                    .title("update-1.3.x-files")
                    .on_click(|_, _, _| {})
                    .actions_on_hover(true)
                    .action(Label::new("Copy").id("row-action")),
            )
    }
}

#[gpui_kit::test]
fn the_keyboard_shows_an_items_actions_and_skips_a_plain_name(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("plain-name").role(),
            Some(gpui_kit::Role::Label),
            "no click, no link"
        );
        assert!(
            !window.find((gpui_kit::ElementId::from("row"), "actions")).visible(),
            "hidden until hover or focus"
        );
        // The first tab stop is the item: the name without a click is not one.
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("row").focused(), Some(true));
        assert!(
            window.find((gpui_kit::ElementId::from("row"), "actions")).visible(),
            "the focus shows the actions, as hover does"
        );
    });
}

struct Options;

impl Render for Options {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                gargouille_ui::Item::new("option")
                    .title("reader.rs")
                    .option()
                    .selected(true),
            )
            .child(gargouille_ui::Item::new("button").title("Open").on_click(|_, _, _| {}))
    }
}

#[gpui_kit::test]
fn an_option_is_one_without_a_click_and_never_a_tab_stop(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Options);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let option = window.find("option");
        assert_eq!(
            option.role(),
            Some(gpui_kit::Role::ListBoxOption),
            "an option, with or without a click"
        );
        assert_eq!(option.selected(), Some(true));
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("button").focused(), Some(true), "Tab passes the option by");
    });
}

/// A comment with a Reply action, then a button after it.
struct Thread {
    replied: usize,
}

impl Render for Thread {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            // Away from the window's corner, where the pointer rests: not hovered.
            .pt(gargouille_ui::tokens::Space::Xxl)
            .child(
                gargouille_ui::Comment::new("comment", "Ada Lovelace")
                    .body(Label::new("Could this be shorter?"))
                    .action(
                        gargouille_ui::Button::icon("reply", gargouille_ui::IconName::Reply, "Reply to Ada Lovelace")
                            .on_click(cx.listener(|thread, _, _, cx| {
                                thread.replied += 1;
                                cx.notify();
                            })),
                    ),
            )
            .child(gargouille_ui::Button::new("after", "After"))
    }
}

#[gpui_kit::test]
fn tab_reaches_a_comments_action_and_enter_takes_it(cx: &mut TestAppContext) {
    init(cx);
    let (thread, cx) = cx.add_window_view(|_, _| Thread { replied: 0 });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let comment = window.find("comment");
        assert_eq!(comment.role(), Some(gpui_kit::Role::Comment));
        assert_eq!(comment.label(), Some("Ada Lovelace"));
        assert_eq!(window.find("reply").label(), Some("Reply to Ada Lovelace"));
        assert!(
            !window.find((gpui_kit::ElementId::from("comment"), "actions")).visible(),
            "hidden at rest"
        );
        // The first tab stop is the comment's action, hidden at rest as it is.
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let reply = window.find("reply");
        assert_eq!(reply.focused(), Some(true), "Tab reaches the action at rest");
        assert!(
            window.find((gpui_kit::ElementId::from("comment"), "actions")).visible(),
            "the focus shows it, as hover does"
        );
    });
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(cx.read_entity(&thread, |thread, _| thread.replied), 1, "Enter replies");
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("after").focused(),
            Some(true),
            "then Tab leaves the comment"
        );
    });
}

/// A bot's comment its owner folds and unfolds, with a Reply action, between two buttons.
struct Folding {
    folded: bool,
}

impl Render for Folding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            // Away from the window's corner, where the pointer rests: not hovered.
            .pt(gargouille_ui::tokens::Space::Xxl)
            .child(gargouille_ui::Button::new("before", "Before"))
            .child(
                gargouille_ui::Comment::new("bot", "codecov[bot]")
                    .role("Bot")
                    .excerpt("All modified and coverable lines are covered by tests.")
                    .body(Label::new("All modified and coverable lines are covered by tests.").id("bot-text"))
                    .action(gargouille_ui::Button::icon(
                        "reply",
                        gargouille_ui::IconName::Reply,
                        "Reply to codecov[bot]",
                    ))
                    .folded(self.folded)
                    .on_fold(
                        "Show codecov[bot]'s comment",
                        "Fold codecov[bot]'s comment",
                        cx.listener(|folding, folded: &bool, _, cx| {
                            folding.folded = *folded;
                            cx.notify();
                        }),
                    ),
            )
            .child(gargouille_ui::Button::new("after", "After"))
    }
}

/// The comment's header, the one button that folds and unfolds it.
fn toggle() -> (gpui_kit::ElementId, &'static str) {
    (gpui_kit::ElementId::from("bot"), "toggle")
}

#[gpui_kit::test]
fn a_comment_folds_and_unfolds_by_click(cx: &mut TestAppContext) {
    init(cx);
    let (folding, cx) = cx.add_window_view(|_, _| Folding { folded: true });
    let folded = |cx: &mut gpui_kit::VisualTestContext| cx.read_entity(&folding, |folding, _| folding.folded);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find(toggle());
        assert_eq!(
            (head.role(), head.label(), head.expanded()),
            (
                Some(gpui_kit::Role::Button),
                Some("Show codecov[bot]'s comment"),
                Some(false)
            )
        );
        assert!(window.try_find("bot-text").is_none(), "folded: no body");
        assert!(window.try_find("reply").is_none(), "folded: no actions");
        window.click(toggle(), cx);
    });
    cx.run_until_parked();
    assert!(!folded(cx), "a click on the folded line unfolds it");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("bot-text").is_some(), "unfolded: its body");
        let head = window.find(toggle());
        assert_eq!(
            (head.label(), head.expanded()),
            (Some("Fold codecov[bot]'s comment"), Some(true)),
            "the same button, now folding it"
        );
        window.click(toggle(), cx);
    });
    cx.run_until_parked();
    assert!(folded(cx), "a click on the header folds it");
}

#[gpui_kit::test]
fn the_keyboard_stays_on_a_comments_fold_button(cx: &mut TestAppContext) {
    init(cx);
    let (folding, cx) = cx.add_window_view(|_, _| Folding { folded: true });
    let folded = |cx: &mut gpui_kit::VisualTestContext| cx.read_entity(&folding, |folding, _| folding.folded);
    let focused = |cx: &mut gpui_kit::VisualTestContext, id: gpui_kit::ElementId, message: &str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find(id).focused(), Some(true), "{message}");
        });
    };
    let tab = |cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.focus_next(cx);
        });
        cx.run_until_parked();
    };
    tab(cx);
    focused(cx, "before".into(), "the button before");
    tab(cx);
    focused(cx, toggle().into(), "Tab reaches the folded comment's line");
    gargouille_ui::test_support::press(cx, "enter");
    cx.run_until_parked();
    assert!(!folded(cx), "Enter unfolds it");
    focused(cx, toggle().into(), "unfolded, the focus is still on it");
    tab(cx);
    focused(cx, "reply".into(), "then Tab reaches its action");
    tab(cx);
    focused(cx, "after".into(), "then leaves the comment");

    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_prev(cx);
        window.render_frame(cx);
        window.focus_prev(cx);
    });
    cx.run_until_parked();
    focused(cx, toggle().into(), "Shift+Tab comes back to the header");
    gargouille_ui::test_support::press(cx, "space");
    cx.run_until_parked();
    assert!(folded(cx), "Space folds it");
    focused(cx, toggle().into(), "folded, the focus is still on it");
    tab(cx);
    focused(cx, "after".into(), "folded, Tab goes past it: no hidden action");
}

/// Every place a person's picture shows, each given the same file on this computer once there
/// is one, and an avatar whose file is missing.
struct Pictures {
    file: Option<std::path::PathBuf>,
}

impl Render for Pictures {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let file: Option<std::sync::Arc<std::path::Path>> = self.file.as_deref().map(Into::into);
        let missing: Option<std::sync::Arc<std::path::Path>> =
            self.file.as_ref().map(|file| file.with_file_name("missing.png").into());
        let src = |avatar: gargouille_ui::Avatar, file: &Option<std::sync::Arc<std::path::Path>>| match file {
            Some(file) => avatar.src(file.clone()),
            None => avatar,
        };
        let reviewer = gargouille_ui::Reviewer::new(
            "reviewer",
            "Ada Lovelace",
            gargouille_ui::ReviewState::Approved,
            "approved",
        );
        let comment = gargouille_ui::Comment::new("comment", "Grace Hopper");
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .child(
                gargouille_ui::ItemHeader::new(
                    "head",
                    ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                    "podman-desktop/podman-desktop#20522",
                    "chore(deps): bump tar from 8.1.4 to 8.1.5",
                )
                .author("dependabot[bot]", file.clone())
                .byline(Label::new("dependabot[bot] wants to merge 1 commit into main")),
            )
            .child(match &file {
                Some(file) => reviewer.avatar(file.clone()),
                None => reviewer,
            })
            .child(match &file {
                Some(file) => comment.avatar(file.clone()),
                None => comment,
            })
            .child(
                gargouille_ui::AvatarGroup::new("group", "Participants")
                    .child(src(gargouille_ui::Avatar::new("member", "Kathryn Yetter"), &file)),
            )
            .child(src(gargouille_ui::Avatar::new("lost", "Mary Somerville"), &missing))
    }
}

#[gpui_kit::test]
fn avatars_show_a_local_file_and_their_initials_until_then(cx: &mut TestAppContext) {
    init(cx);
    // A 2×2 picture, written in full before it is given.
    let dir = std::env::temp_dir().join(format!("gargouille-avatars-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let file = dir.join("picture.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 40, 40, 255]))
        .save(&file)
        .expect("a PNG written");
    let (pictures, cx) = cx.add_window_view(|_, _| Pictures { file: None });

    // Whether each avatar paints its initials: their tinted disc, inside its circle (a picture
    // is a sprite, not a quad). The group holds one avatar.
    let avatars = [
        ElementId::from((ElementId::from("head"), "author-avatar")),
        ElementId::from((ElementId::from("reviewer"), "avatar")),
        ElementId::from((ElementId::from("comment"), "avatar")),
        ElementId::from("group"),
        ElementId::from("lost"),
    ];
    let initials = |window: &mut Window| -> Vec<bool> {
        let painted = window.painted_quads();
        avatars
            .iter()
            .map(|id| {
                let circle = window.find(id.clone()).bounds().scale(window.scale_factor());
                painted
                    .iter()
                    .any(|quad| circle.contains(&quad.bounds.center()) && quad.bounds.size.width < circle.size.width)
            })
            .collect()
    };

    // Given the file, not read yet: every avatar shows its initials.
    cx.update(|window, cx| {
        pictures.update(cx, |pictures, cx| {
            pictures.file = Some(file.clone());
            cx.notify();
        });
        window.draw(cx).clear(cx);
        assert_eq!(initials(window), [true; 5], "the initials until the picture is read");
    });

    // Read and decoded: each avatar given the file draws the picture instead (gpui-kit paints a
    // picture it is given; its own tests count the sprites); the missing file keeps the initials.
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(
            initials(window),
            [false, false, false, false, true],
            "the picture, but where the file is missing"
        );

        // The author's avatar is only for the eye: the byline names them.
        let author = window.find((ElementId::from("head"), "author-avatar"));
        assert_eq!((author.role(), author.label()), (None, None));
        let lost = window.find("lost");
        assert_eq!(
            (lost.role(), lost.label()),
            (Some(gpui_kit::Role::Image), Some("Mary Somerville"))
        );
    });
    std::fs::remove_dir_all(&dir).ok();
}

/// An item's header without its reference line, as under a list that shows the item already:
/// its tools, a long title.
struct Unreferenced;

impl Render for Unreferenced {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(gargouille_ui::tokens::Width::Margin).child(
            gargouille_ui::ItemHeader::new(
                "head",
                ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB)
                    .label("head-mark", "Merged pull request"),
                "podman-desktop/podman-desktop#20170",
                "fix(extension/podman): warn when WSL is too old for the installed Podman version (backport #20063)",
            )
            .without_reference()
            .tool(gargouille_ui::Button::icon(
                "head-open",
                gargouille_ui::IconName::ExternalLink,
                "Open in the browser",
            )),
        )
    }
}

#[gpui_kit::test]
fn an_item_header_without_its_reference_starts_with_its_title(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Unreferenced);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let part = |name: &'static str| ElementId::from((ElementId::from("head"), name));
        assert!(window.try_find(part("reference")).is_none(), "no reference line");
        let (head, title) = (window.find("head").bounds(), window.find(part("title")).bounds());
        assert_eq!(title.top(), head.top(), "the title comes first");
        let line = title.top()
            + gargouille_ui::tokens::Typography::Lg
                .line_height()
                .to_pixels(window.rem_size());
        let middle = title.top() + (line - title.top()) / 2.;
        let tool = window.find("head-open").bounds();
        assert!(
            (tool.center().y - middle).abs() < gpui_kit::Pixels::from(1.) && tool.left() >= title.right(),
            "its tool keeps its place, centred on the title's first line, after it"
        );
        assert!(
            title.size.height >= line - title.top() + line - title.top(),
            "the long title wraps"
        );
        assert_eq!(
            window.find("head").label(),
            Some(
                "podman-desktop/podman-desktop#20170, \
                 fix(extension/podman): warn when WSL is too old for the installed Podman version (backport #20063), \
                 Merged pull request"
            ),
            "its name still says the reference, and its mark not drawn, the state"
        );
    });
}

/// An item's header: its state in its mark's colour, no state word beside it.
struct Stated;

impl Render for Stated {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(gargouille_ui::tokens::Width::Margin)
            .child(gargouille_ui::ItemHeader::new(
                "head",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB)
                    .label("head-mark", "Open pull request"),
                "podman-desktop/podman-desktop#20522",
                "chore(deps): bump tar from 8.1.4 to 8.1.5",
            ))
    }
}

#[gpui_kit::test]
fn an_item_header_says_its_state_by_its_mark_alone(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Stated);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.find_all_by_role(gpui_kit::Role::Status).is_empty(),
            "no state badge"
        );
        let mark = window.find("head-mark");
        assert_eq!(
            (mark.role(), mark.label()),
            (Some(gpui_kit::Role::Image), Some("Open pull request")),
            "the mark says the kind and the state"
        );
    });
    // Its tooltip, the pointer resting on it: the story `item-header-state-tooltip`.
}

/// A reference longer than its line, a public one, and a bot's name as GitLab gives them.
const LONG_REFERENCE: &str = "podman-desktop/extension-kubernetes-dashboard#1633";
const LONG_AUTHOR: &str = "group_191354_bot_7efa53e22c1fdd8684781a8522a1658d";

/// Whether the tooltip `tip` is drawn, once the frames asked for are.
fn tip_shows(cx: &mut VisualTestContext, tip: &'static str) -> bool {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
    cx.update(|window, _| window.try_find(tip).is_some())
}

/// Moves the focus to the next tab stop.
fn tab(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
    });
    cx.run_until_parked();
}

/// Whether `inner` is drawn whole inside `outer`.
fn inside(inner: gpui_kit::Bounds<gpui_kit::Pixels>, outer: gpui_kit::Bounds<gpui_kit::Pixels>) -> bool {
    inner.left() >= outer.left() && inner.right() <= outer.right()
}

/// An item's header as narrow as a side panel: a long reference before its tools.
struct LongReferenceHeader;

impl Render for LongReferenceHeader {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(gargouille_ui::tokens::Width::Side).child(
            gargouille_ui::ItemHeader::new(
                "head",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                LONG_REFERENCE,
                "chore(deps): update dependency @kubernetes/client-node to v1",
            )
            .on_reference(|_, _, _| {})
            .tool(gargouille_ui::Button::icon(
                "head-open",
                gargouille_ui::IconName::ExternalLink,
                "Open in the browser",
            ))
            .tool(gargouille_ui::Button::icon(
                "head-more",
                gargouille_ui::IconName::Ellipsis,
                "More",
            )),
        )
    }
}

#[gpui_kit::test]
fn a_long_reference_gives_way_to_the_headers_tools(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LongReferenceHeader);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find("head").bounds();
        let reference = window.find((ElementId::from("head"), "reference"));
        for tool in ["head-open", "head-more"] {
            let bounds = window.find(tool).bounds();
            assert!(
                inside(bounds, head),
                "{tool} stays inside the header: {bounds:?} in {head:?}"
            );
            assert_eq!(bounds.size.width, bounds.size.height, "{tool} keeps its room");
            assert!(
                reference.bounds().right() <= bounds.left(),
                "the reference ends before {tool}: {:?}, {bounds:?}",
                reference.bounds()
            );
        }
        assert_eq!(reference.label(), Some(LONG_REFERENCE), "said whole");
    });
    assert!(!tip_shows(cx, "head-reference-tip"), "no tooltip at rest");
    tab(cx);
    // A key: the focus came from the keyboard.
    gargouille_ui::test_support::press(cx, "right");
    assert!(
        tip_shows(cx, "head-reference-tip"),
        "the keyboard on the cut reference shows it whole"
    );
    cx.simulate_keystrokes("escape");
    assert!(!tip_shows(cx, "head-reference-tip"), "Escape hides it");
}

/// A bot's comment with a long name as narrow as a side panel, open then folded: its time, its
/// fold chevron and its action after the name.
struct LongAuthor {
    folded: bool,
}

impl Render for LongAuthor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("column")
            .test_support()
            .w(gargouille_ui::tokens::Width::Side)
            // Away from the window's corner, where the pointer rests: not hovered.
            .mt(gargouille_ui::tokens::Space::Xxl)
            .child(
                gargouille_ui::Comment::new("bot", LONG_AUTHOR)
                    .size(gargouille_ui::tokens::ControlSize::Sm)
                    .role("Bot")
                    .time(gargouille_ui::RelativeTime::new(
                        "bot-time",
                        "5d",
                        "10 December 2026, 09:12",
                    ))
                    .excerpt("Integration test for pr group passed")
                    .body(Label::new("Integration test for pr group passed"))
                    .action(gargouille_ui::Button::icon(
                        "reply",
                        gargouille_ui::IconName::Reply,
                        "Reply",
                    ))
                    .folded(self.folded)
                    .on_fold(
                        "Show the bot's comment",
                        "Fold the bot's comment",
                        cx.listener(|this, folded: &bool, _, cx| {
                            this.folded = *folded;
                            cx.notify();
                        }),
                    ),
            )
    }
}

#[gpui_kit::test]
fn a_long_author_gives_way_to_the_comments_time_and_actions(cx: &mut TestAppContext) {
    init(cx);
    let (this, cx) = cx.add_window_view(|_, _| LongAuthor { folded: false });
    tab(cx);
    // A key: the focus came from the keyboard.
    gargouille_ui::test_support::press(cx, "right");
    let check = |cx: &mut VisualTestContext, parts: &[&'static str], state: &str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let column = window.find("column").bounds();
            let author = window.find((ElementId::from("bot"), "author")).bounds();
            for &part in parts {
                let at = match part {
                    "time" => ElementId::from("bot-time"),
                    "reply" => ElementId::from("reply"),
                    part => ElementId::from((ElementId::from("bot"), part)),
                };
                let element = window.find(at);
                let bounds = element.bounds();
                assert!(element.visible(), "{state}: {part} shows");
                assert!(
                    inside(bounds, column),
                    "{state}: {part} stays inside: {bounds:?} in {column:?}"
                );
                assert!(
                    author.right() <= bounds.left(),
                    "{state}: the name ends before {part}: {author:?}, {bounds:?}"
                );
            }
            assert_eq!(window.find("bot").label(), Some(LONG_AUTHOR), "{state}: said whole");
        });
    };
    check(cx, &["time", "chevron", "reply"], "open, focused");
    assert!(
        tip_shows(cx, "bot-author-tip"),
        "the keyboard on its head shows the cut name whole"
    );
    cx.simulate_keystrokes("escape");
    assert!(!tip_shows(cx, "bot-author-tip"), "Escape hides it");
    cx.update(|_, cx| {
        this.update(cx, |this, cx| {
            this.folded = true;
            cx.notify();
        });
    });
    check(cx, &["time", "chevron"], "folded");
}

/// A panel's header and a reviewer as narrow as a side panel, each with a long name before what
/// follows it: the header's count and actions, the reviewer's state.
struct LongNames;

impl Render for LongNames {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("column")
            .test_support()
            .w(gargouille_ui::tokens::Width::Side)
            .child(
                gargouille_ui::PanelHeader::new(
                    "panel",
                    "Review requests on podman-desktop/extension-kubernetes-dashboard",
                )
                .count(12)
                .show_actions(true)
                .action(gargouille_ui::Button::icon(
                    "panel-filter",
                    gargouille_ui::IconName::ListFilter,
                    "Filter",
                )),
            )
            .child(gargouille_ui::Reviewer::new(
                "reviewer",
                LONG_AUTHOR,
                gargouille_ui::ReviewState::Approved,
                "approved",
            ))
    }
}

#[gpui_kit::test]
fn a_long_title_or_name_gives_way_to_what_follows_it(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LongNames);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let column = window.find("column").bounds();
        let title = window.find((ElementId::from("panel"), "title")).bounds();
        for id in [
            ElementId::from((ElementId::from("panel"), "count")),
            ElementId::from("panel-filter"),
        ] {
            let bounds = window.find(id.clone()).bounds();
            assert!(inside(bounds, column), "{id:?} stays inside: {bounds:?} in {column:?}");
            assert!(title.right() <= bounds.left(), "the title ends before {id:?}");
        }
        let filter = window.find("panel-filter").bounds();
        assert_eq!(filter.size.width, filter.size.height, "the action keeps its room");
        let name = window.find((ElementId::from("reviewer"), "name")).bounds();
        let state = window.find((ElementId::from("reviewer"), "state")).bounds();
        assert!(inside(state, column), "the state stays inside: {state:?} in {column:?}");
        assert!(name.right() <= state.left(), "the name ends before the state");
    });
}

/// A reviewer with a long name in its list, as narrow as a side panel: one a click opens, so
/// the list's keys reach it.
struct LongReviewer;

impl Render for LongReviewer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(gargouille_ui::tokens::Width::Side)
            // Away from the window's corner, where the pointer rests: not hovered.
            .mt(gargouille_ui::tokens::Space::Xxl)
            .child(
                ItemGroup::new("reviewers", "Reviewers").item(
                    gargouille_ui::Reviewer::new(
                        "reviewer",
                        LONG_AUTHOR,
                        gargouille_ui::ReviewState::Approved,
                        "approved",
                    )
                    .on_click(|_, _, _| {}),
                ),
            )
    }
}

#[gpui_kit::test]
fn the_keyboard_on_a_cut_reviewer_shows_its_name_whole_until_escape(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LongReviewer);
    assert!(!tip_shows(cx, "reviewer-title-tip"), "no tooltip at rest");
    tab(cx);
    // A key: the keys of the list are on the row.
    gargouille_ui::test_support::press(cx, "home");
    assert!(
        tip_shows(cx, "reviewer-title-tip"),
        "the keyboard on the cut reviewer shows the name whole"
    );
    cx.simulate_keystrokes("escape");
    assert!(!tip_shows(cx, "reviewer-title-tip"), "Escape hides it");
}
