//! The tree in a window: a click opens and never closes, the keys are any tree's, and its owner
//! hears the row chosen once per change and can choose, replace and filter its rows.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gargouille_ui::tokens::Width;
use gargouille_ui::{IconName, Input, InputState, Tree, TreeEvent, TreeRow, TreeState, theme};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, ElementId, Entity, Focusable as _, Role, Subscription, TestAppContext, VisualTestContext, Window, div,
};

const LONG: &str = "a-very-long-name-that-no-narrow-tree-shows-whole.example";

struct Pages {
    tree: Entity<TreeState>,
    heard: Rc<RefCell<Vec<String>>>,
    _events: Subscription,
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(Width::Sidebar)
            .h_full()
            .flex()
            .flex_col()
            .child(Tree::new("pages", "Pages", &self.tree))
    }
}

/// Fruits (apple, a long name that is wrong), bread, tools (saw, quiet).
fn rows() -> Vec<TreeRow> {
    vec![
        TreeRow::new("fruits", "Fruits").children([
            TreeRow::new("apple", "Apple"),
            TreeRow::new("long", LONG).mark("Rotten"),
        ]),
        TreeRow::new("bread", "Bread"),
        TreeRow::new("tools", "Tools").child(TreeRow::new("saw", "Saw").quiet("Not there")),
    ]
}

fn open(cx: &mut TestAppContext, rows: Vec<TreeRow>) -> (Entity<Pages>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let tree = cx.new(|cx| TreeState::new(rows, cx));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let log = heard.clone();
        let events = cx.subscribe(&tree, move |_, _, event: &TreeEvent, _| {
            let TreeEvent::Chosen(id) = event;
            log.borrow_mut().push(id.to_string());
        });
        Pages {
            tree,
            heard,
            _events: events,
        }
    });
    cx.run_until_parked();
    (view, cx)
}

/// The row `id`.
fn row(id: &str) -> ElementId {
    (ElementId::from("pages"), id.to_owned()).into()
}

/// A part of the row `id`.
fn part(id: &str, part: &'static str) -> ElementId {
    (row(id), part).into()
}

fn click(cx: &mut VisualTestContext, id: ElementId) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Does `act` with the tree, as its owner.
fn owner<R>(
    cx: &mut VisualTestContext,
    view: &Entity<Pages>,
    act: impl FnOnce(&mut TreeState, &mut Context<TreeState>) -> R,
) -> R {
    let done = cx.update(|_, cx| {
        let tree = view.read(cx).tree.clone();
        tree.update(cx, act)
    });
    cx.run_until_parked();
    done
}

fn chosen(cx: &mut VisualTestContext, view: &Entity<Pages>) -> Option<String> {
    owner(cx, view, |tree, _| tree.chosen().map(ToString::to_string))
}

/// What the owner heard since it last asked.
fn heard(cx: &mut VisualTestContext, view: &Entity<Pages>) -> Vec<String> {
    cx.read(|cx| view.read(cx).heard.take())
}

/// Gives the tree the focus.
fn focus(cx: &mut VisualTestContext, view: &Entity<Pages>) {
    cx.update(|window, cx| {
        let focus = view.read(cx).tree.focus_handle(cx);
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
}

/// Whether the row `id` is drawn whole inside the tree.
fn in_view(cx: &mut VisualTestContext, id: &str) -> bool {
    let id = row(id);
    for _ in 0..2 {
        cx.update(|window, cx| window.render_frame(cx));
        cx.run_until_parked();
    }
    cx.update(|window, _| {
        let tree = window.find("pages").bounds();
        window.try_find(id).is_some_and(|row| {
            let row = row.bounds();
            row.top() >= tree.top() && row.bottom() <= tree.bottom()
        })
    })
}

/// Whether the long label's tooltip is drawn, once the frames asked for are.
fn tip_shows(cx: &mut VisualTestContext) -> bool {
    in_view(cx, "long");
    cx.update(|window, _| window.try_find("pages-long-label-tip").is_some())
}

#[gpui_kit::test]
fn a_click_chooses_and_opens_and_only_the_arrow_closes(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    click(cx, row("fruits"));
    assert_eq!(chosen(cx, &view).as_deref(), Some("fruits"));
    click(cx, row("fruits"));
    assert!(
        owner(cx, &view, |tree, _| tree.is_open("fruits")),
        "a click never closes"
    );
    assert_eq!(heard(cx, &view), ["fruits"], "chosen once");

    click(cx, part("tools", "arrow"));
    assert!(!owner(cx, &view, |tree, _| tree.is_open("tools")));
    assert_eq!(
        chosen(cx, &view).as_deref(),
        Some("fruits"),
        "the arrow chooses nothing"
    );
    assert_eq!(heard(cx, &view), Vec::<String>::new());
    click(cx, row("tools"));
    assert!(owner(cx, &view, |tree, _| tree.is_open("tools")), "a click opens");
    assert_eq!(heard(cx, &view), ["tools"]);
}

#[gpui_kit::test]
fn closing_the_parent_of_the_row_chosen_chooses_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    click(cx, row("apple"));
    click(cx, part("fruits", "arrow"));
    assert_eq!(chosen(cx, &view).as_deref(), Some("fruits"));
    assert_eq!(heard(cx, &view), ["apple", "fruits"]);

    owner(cx, &view, |tree, cx| tree.choose("saw", cx));
    owner(cx, &view, |tree, cx| tree.set_open("tools", false, cx));
    assert_eq!(heard(cx, &view), ["tools"], "closed by the owner too");
}

#[gpui_kit::test]
fn it_is_one_tab_stop_with_a_trees_keys(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("pages").focused(), Some(true), "Tab reaches the tree");
    });
    for (keys, expected) in [
        ("down", "fruits"),
        ("right", "apple"),
        ("left", "fruits"),
        ("end", "saw"),
        ("up", "tools"),
        ("home", "fruits"),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(chosen(cx, &view).as_deref(), Some(expected), "{keys}");
    }
    assert_eq!(
        heard(cx, &view),
        ["fruits", "apple", "fruits", "saw", "tools", "fruits"]
    );
    cx.simulate_keystrokes("left");
    assert!(!owner(cx, &view, |tree, _| tree.is_open("fruits")), "Left closes");
    cx.simulate_keystrokes("enter");
    assert!(owner(cx, &view, |tree, _| tree.is_open("fruits")), "Enter opens");
    cx.simulate_keystrokes("enter space");
    assert!(
        owner(cx, &view, |tree, _| tree.is_open("fruits")),
        "and closes no more than a click"
    );
    assert_eq!(heard(cx, &view), Vec::<String>::new(), "the same row stays chosen");
}

#[gpui_kit::test]
fn each_row_says_what_it_is(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    owner(cx, &view, |tree, cx| tree.choose("apple", cx));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let tree = window.find("pages");
        assert_eq!((tree.role(), tree.label()), (Some(Role::Tree), Some("Pages")));
        let fruits = window.find(row("fruits"));
        assert_eq!(fruits.role(), Some(Role::TreeItem));
        assert_eq!((fruits.expanded(), fruits.selected()), (Some(true), Some(false)));
        assert_eq!(fruits.description(), None, "open, the row under it says what is wrong");
        let apple = window.find(row("apple"));
        assert_eq!((apple.expanded(), apple.selected()), (None, Some(true)));
        let long = window.find(row("long"));
        assert_eq!((long.label(), long.description()), (Some(LONG), Some("Rotten")));
        assert_eq!(window.find(row("saw")).description(), Some("Not there"));
        assert!(window.try_find(part("fruits", "mark")).is_none());
        assert!(window.try_find(part("long", "mark")).is_some());
    });
    owner(cx, &view, |tree, cx| tree.set_open("fruits", false, cx));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let fruits = window.find(row("fruits"));
        assert_eq!((fruits.expanded(), fruits.description()), (Some(false), Some("Rotten")));
        assert!(
            window.try_find(part("fruits", "mark")).is_some(),
            "closed, it shows its children's mark"
        );
    });
}

#[gpui_kit::test]
fn a_long_label_gives_way_to_the_mark_and_shows_whole_to_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    for size in [12., 14., 18.] {
        cx.update(|window, cx| {
            #[expect(clippy::disallowed_methods, reason = "a text size the user chooses, in pixels")]
            theme::set_text_size(gpui_kit::px(size), cx);
            window.render_frame(cx);
            window.render_frame(cx);
            let line = window.find(row("long")).bounds();
            let label = window.find((part("long", "label"), "cut")).bounds();
            let mark = window.find(part("long", "mark")).bounds();
            assert!(label.right() <= mark.left(), "at {size}: {label:?}, {mark:?}");
            assert!(mark.right() <= line.right(), "at {size}: {mark:?} in {line:?}");
            assert_eq!(mark.size.width, mark.size.height, "at {size}: the mark keeps its room");
        });
    }
    assert!(!tip_shows(cx));
    owner(cx, &view, |tree, cx| tree.choose("apple", cx));
    focus(cx, &view);
    cx.simulate_keystrokes("down");
    assert_eq!(chosen(cx, &view).as_deref(), Some("long"));
    assert!(tip_shows(cx), "the keyboard on it shows it whole");
    cx.simulate_keystrokes("escape");
    assert!(!tip_shows(cx), "Escape hides it");
    cx.simulate_keystrokes("up down");
    assert!(tip_shows(cx), "until the keys come back");
}

#[gpui_kit::test]
fn what_the_owner_chooses_or_replaces_says_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    owner(cx, &view, |tree, cx| {
        tree.set_open("tools", false, cx);
        tree.choose("saw", cx);
    });
    assert!(in_view(cx, "saw"), "its parent opens");
    assert_eq!(chosen(cx, &view).as_deref(), Some("saw"));

    // A row more: what is open and chosen stays.
    owner(cx, &view, |tree, cx| {
        tree.set_open("fruits", false, cx);
        let mut more = rows();
        more.push(TreeRow::new("water", "Water"));
        tree.set_rows(more, cx);
    });
    assert_eq!(chosen(cx, &view).as_deref(), Some("saw"));
    assert!(!owner(cx, &view, |tree, _| tree.is_open("fruits")));

    // The row chosen goes: the owner chooses another.
    owner(cx, &view, |tree, cx| {
        tree.set_rows([TreeRow::new("bread", "Bread")], cx);
        assert_eq!(tree.chosen(), None);
        tree.choose("bread", cx);
    });
    assert_eq!(chosen(cx, &view).as_deref(), Some("bread"));
    assert_eq!(heard(cx, &view), Vec::<String>::new());
}

#[gpui_kit::test]
fn other_rows_show_for_a_while_moved_through_without_the_focus(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, rows());
    owner(cx, &view, |tree, cx| {
        tree.choose("bread", cx);
        tree.set_open("fruits", false, cx);
        let found = TreeRow::new("fruits", "Fruits").child(TreeRow::new("apple", "Apple"));
        tree.set_filtered(Some(vec![found]), cx);
    });
    assert!(in_view(cx, "apple"), "all open");
    assert!(!in_view(cx, "bread"));
    owner(cx, &view, TreeState::choose_next);
    owner(cx, &view, TreeState::choose_next);
    owner(cx, &view, TreeState::choose_next);
    assert_eq!(heard(cx, &view), ["fruits", "apple"], "the last stays, unheard");
    owner(cx, &view, TreeState::choose_previous);
    assert_eq!(heard(cx, &view), ["fruits"]);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("pages").focused(), Some(false), "the focus stayed away");
    });

    // What its owner chooses is said when it asks for it.
    let live = |cx: &mut VisualTestContext| owner(cx, &view, |tree, _| tree.announced().to_string());
    owner(cx, &view, |tree, cx| tree.choose("apple", cx));
    assert_eq!(live(cx), "");
    owner(cx, &view, TreeState::announce);
    assert_eq!(live(cx), "Apple, Fruits");
    owner(cx, &view, |tree, cx| tree.choose("bread", cx));
    assert!(
        !owner(cx, &view, |tree, _| tree.shows_chosen()),
        "chosen in its own rows"
    );
    owner(cx, &view, |tree, cx| tree.choose("fruits", cx));
    assert!(owner(cx, &view, |tree, _| tree.shows_chosen()));

    owner(cx, &view, |tree, cx| tree.set_filtered(None, cx));
    assert!(in_view(cx, "bread"));
    assert!(!in_view(cx, "apple"), "closed as before");
    assert_eq!(chosen(cx, &view).as_deref(), Some("fruits"));
    assert_eq!(heard(cx, &view), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_row_chosen_is_scrolled_into_view(cx: &mut TestAppContext) {
    let many = (0..2000).map(|at| TreeRow::new(format!("row-{at}"), format!("Row {at}")));
    let (view, cx) = open(cx, many.collect());
    assert!(in_view(cx, "row-0"));
    assert!(!in_view(cx, "row-1999"), "only the rows in view are drawn");
    focus(cx, &view);
    cx.simulate_keystrokes("end");
    assert!(in_view(cx, "row-1999"), "by a key");
    owner(cx, &view, |tree, cx| tree.choose("row-3", cx));
    assert!(in_view(cx, "row-3"), "by the owner");
    owner(cx, &view, |tree, cx| tree.choose("row-1500", cx));
    owner(cx, &view, TreeState::choose_next);
    assert!(in_view(cx, "row-1501"), "by the owner, moving on");
}

/// A field over a tree, which Up and Down go through.
struct Searched {
    field: Entity<InputState>,
    tree: Entity<TreeState>,
    /// The Escapes that reached what is around the field.
    escapes: Rc<Cell<usize>>,
}

impl Render for Searched {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (up, down, escapes) = (self.tree.clone(), self.tree.clone(), self.escapes.clone());
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_action(move |_: &gpui_kit::component::input::Escape, _, _| escapes.set(escapes.get() + 1))
            .child(
                Input::new("field", &self.field, "Search")
                    .leading_icon(IconName::Search)
                    .cleanable(true)
                    .on_up(move |_, cx| up.update(cx, TreeState::choose_previous))
                    .on_down(move |_, cx| down.update(cx, TreeState::choose_next)),
            )
            .child(Tree::new("pages", "Pages", &self.tree))
    }
}

#[gpui_kit::test]
fn a_field_over_it_goes_through_its_rows_and_empties_before_escape_leaves(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Searched {
        field: cx.new(|cx| InputState::new(window, cx).placeholder("Search…").clean_on_escape()),
        tree: cx.new(|cx| TreeState::new(rows(), cx)),
        escapes: Rc::default(),
    });
    let read = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            let view = view.read(cx);
            let field = view.field.read(cx);
            assert!(field.focus_handle(cx).is_focused(window), "the field keeps the focus");
            (
                field.value().to_string(),
                field.cursor(),
                view.tree.read(cx).chosen().map(ToString::to_string),
                view.escapes.get(),
            )
        })
    };
    cx.update(|window, cx| {
        let focus = view.read(cx).field.focus_handle(cx);
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    cx.simulate_input("app");
    cx.simulate_keystrokes("left down down");
    assert_eq!(read(cx), ("app".into(), 2, Some("apple".into()), 0), "the caret stays");
    cx.simulate_keystrokes("up");
    assert_eq!(read(cx), ("app".into(), 2, Some("fruits".into()), 0));
    cx.simulate_keystrokes("escape");
    assert_eq!(
        read(cx),
        (String::new(), 0, Some("fruits".into()), 0),
        "emptied, no more"
    );
    cx.simulate_keystrokes("escape");
    assert_eq!(read(cx).3, 1, "empty, Escape is for what is around");
}

#[gpui_kit::test]
fn a_label_with_matches_is_cut_and_shown_whole_as_any(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, vec![TreeRow::new("long", LONG), TreeRow::new("bread", "Bread")]);
    let label: ElementId = part("long", "label");
    let natural = |cx: &mut VisualTestContext| {
        in_view(cx, "long");
        cx.update(|window, _| {
            let cut = window.find((label.clone(), "cut")).bounds();
            assert!(cut.right() <= window.find(row("long")).bounds().right());
            window.find(label.clone()).bounds().size
        })
    };
    let plain = natural(cx);
    // Matches change while it is drawn, one of them not in the label.
    owner(cx, &view, |tree, cx| {
        let long = TreeRow::new("long", LONG).matches([12..16, 2..6, 0..900]);
        tree.set_filtered(Some(vec![long, TreeRow::new("bread", "Bread")]), cx);
    });
    assert_eq!(natural(cx), plain, "as high and as wide as without");
    focus(cx, &view);
    cx.simulate_keystrokes("down");
    assert!(tip_shows(cx), "whole in its tooltip");
    cx.update(|window, _| assert_eq!(window.find(row("long")).label(), Some(LONG)));
}
