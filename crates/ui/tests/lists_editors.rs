//! The list editors (`KeyValueList`, `ArgumentList`), a masked value (`SecretValue`), a row's
//! value (`Item::value`) and an invalid `Input`, as assistive technology and the keys use them.

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_ui::tokens::Width;
use gargouille_ui::{ArgumentList, ArgumentRow, InputState, Item, ItemSize, KeyValueList, KeyValueRow, SecretValue};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, Entity, Role, TestAppContext, VisualTestContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

/// The text drawn last in the element `id` (its innermost identified element), as displayed.
fn text_of(window: &Window, id: impl Into<ElementId>) -> Option<String> {
    let id = id.into();
    gpui_kit::base::test_support::texts(window)
        .into_iter()
        .rev()
        .find(|text| text.path().last() == Some(&id))
        .map(|text| text.text().to_owned())
}

fn id(name: &str) -> ElementId {
    ElementId::Name(name.to_owned().into())
}

/// What the lists' handlers were called with.
#[derive(Debug, Default, PartialEq)]
struct Calls {
    added: usize,
    removed: Vec<usize>,
    reset: Vec<usize>,
    moved: Vec<(usize, usize)>,
}

type Shared = Rc<RefCell<Calls>>;

struct Variables {
    rows: Vec<(Entity<InputState>, Entity<InputState>)>,
    calls: Shared,
}

impl Variables {
    fn new(window: &mut Window, cx: &mut Context<Self>, calls: Shared) -> Self {
        let pair =
            |name: &'static str, value: &'static str, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
                (
                    cx.new(|cx| InputState::new(window, cx).default_value(name)),
                    cx.new(|cx| InputState::new(window, cx).masked(masked).default_value(value)),
                )
            };
        let rows = vec![
            pair("TODO_TOOLS", "0", false, window, cx),
            pair("CONFIG_DIR", "/home/ada/.config", false, window, cx),
            pair("API_KEY", "FAKE-KEY", true, window, cx),
            pair("2FA", "", false, window, cx),
        ];
        Self { rows, calls }
    }
}

impl Render for Variables {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (add, remove, reset) = (self.calls.clone(), self.calls.clone(), self.calls.clone());
        let [todo, dir, key, invalid] = [0, 1, 2, 3].map(|index| &self.rows[index]);
        div().w(Width::Reading).child(
            KeyValueList::new("env", "Environment variables", "Name", "Value")
                .row(
                    KeyValueRow::new(&todo.0, &todo.1)
                        .fixed_name(true)
                        .note("Turns on the todo tools")
                        .origin("Changed from the built-in")
                        .modified(true),
                )
                .row(KeyValueRow::new(&dir.0, &dir.1).origin("Added by you"))
                .row(KeyValueRow::new(&key.0, &key.1).secret(true))
                .row(KeyValueRow::new(&invalid.0, &invalid.1).name_error("Letters, digits and _ only"))
                .on_add("Add a variable", move |_, _, _| add.borrow_mut().added += 1)
                .on_remove("Remove", move |index, _, _| remove.borrow_mut().removed.push(index))
                .on_reset("Reset to the built-in", move |index, _, _| {
                    reset.borrow_mut().reset.push(index);
                })
                .reveal_labels("Show the value", "Hide the value"),
        )
    }
}

fn open_variables(cx: &mut TestAppContext) -> (Entity<Variables>, Shared, &mut VisualTestContext) {
    init(cx);
    let calls = Shared::default();
    let shared = calls.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| Variables::new(window, cx, shared));
    cx.update(|window, cx| window.render_frame(cx));
    (view, calls, cx)
}

#[gpui_kit::test]
fn a_key_value_list_is_a_group_of_rows_named_by_their_names(cx: &mut TestAppContext) {
    let (_, _, cx) = open_variables(cx);
    cx.update(|window, _| {
        let list = window.find("env");
        assert_eq!(list.role(), Some(Role::Group));
        assert_eq!(list.label(), Some("Environment variables"));
        let row = window.find(id("env-1"));
        assert_eq!(row.role(), Some(Role::Group));
        assert_eq!(row.label(), Some("CONFIG_DIR"), "a row is named by its name");
        assert_eq!(window.find(id("env-1-name")).label(), Some("Name"));
        assert_eq!(window.find(id("env-1-value")).label(), Some("Value"));
    });
}

#[gpui_kit::test]
fn a_fixed_row_resets_and_a_free_one_is_removed(cx: &mut TestAppContext) {
    let (_, calls, cx) = open_variables(cx);
    cx.update(|window, cx| {
        assert!(
            window.try_find(id("env-0-remove")).is_none(),
            "a fixed name is never removed"
        );
        assert_eq!(window.find(id("env-0-reset")).label(), Some("Reset to the built-in"));
        assert!(
            window.try_find(id("env-1-reset")).is_none(),
            "an unmodified row has no reset"
        );
        assert_eq!(window.find(id("env-1-remove")).label(), Some("Remove"));
        window.click(id("env-0-reset"), cx);
        window.click(id("env-1-remove"), cx);
        window.click(id("env-add"), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        *calls.borrow(),
        Calls {
            added: 1,
            removed: vec![1],
            reset: vec![0],
            moved: Vec::new(),
        }
    );
}

#[gpui_kit::test]
fn a_secret_row_shows_and_hides_its_value(cx: &mut TestAppContext) {
    let (view, _, cx) = open_variables(cx);
    let masked =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.rows[2].1.read(cx).presentation().is_masked());
    assert!(masked(cx), "masked to start with");
    cx.update(|window, cx| {
        let eye = window.find(id("env-2-reveal"));
        assert_eq!(eye.role(), Some(Role::Button));
        assert_eq!(eye.label(), Some("Show the value"));
        window.click(id("env-2-reveal"), cx);
    });
    cx.run_until_parked();
    assert!(!masked(cx), "shown");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(id("env-2-reveal")).label(), Some("Hide the value"));
    });
}

#[gpui_kit::test]
fn a_row_says_its_note_its_origin_and_its_error(cx: &mut TestAppContext) {
    let (_, _, cx) = open_variables(cx);
    cx.update(|window, _| {
        assert_eq!(
            text_of(window, id("env-0-note")).as_deref(),
            Some("Turns on the todo tools")
        );
        assert_eq!(
            text_of(window, id("env-0-origin")).as_deref(),
            Some("Changed from the built-in")
        );
        assert_eq!(
            text_of(window, id("env-3-error")).as_deref(),
            Some("Letters, digits and _ only")
        );
    });
}

struct Arguments {
    rows: Vec<Entity<InputState>>,
    calls: Shared,
}

impl Render for Arguments {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (add, moved, removed) = (self.calls.clone(), self.calls.clone(), self.calls.clone());
        div().w(Width::Reading).child(
            ArgumentList::new("args", "Arguments")
                .argument(ArgumentRow::new(&self.rows[0]).note("Added by you"))
                .argument(ArgumentRow::new(&self.rows[1]).note("Built in").removable(false))
                .preview("opencode --print-logs acp")
                .on_add("Add an argument", move |_, _, _| add.borrow_mut().added += 1)
                .on_move("Move up", "Move down", move |from, to, _, _| {
                    moved.borrow_mut().moved.push((from, to));
                })
                .on_remove("Remove", move |index, _, _| removed.borrow_mut().removed.push(index)),
        )
    }
}

fn open_arguments(cx: &mut TestAppContext) -> (Entity<Arguments>, Shared, &mut VisualTestContext) {
    init(cx);
    let calls = Shared::default();
    let shared = calls.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| Arguments {
        rows: vec![
            cx.new(|cx| InputState::new(window, cx).default_value("--print-logs")),
            cx.new(|cx| InputState::new(window, cx).default_value("acp")),
        ],
        calls: shared,
    });
    cx.update(|window, cx| window.render_frame(cx));
    (view, calls, cx)
}

#[gpui_kit::test]
fn arguments_move_remove_and_add_by_their_buttons(cx: &mut TestAppContext) {
    let (_, calls, cx) = open_arguments(cx);
    cx.update(|window, cx| {
        let list = window.find("args");
        assert_eq!(list.role(), Some(Role::List));
        assert_eq!(list.label(), Some("Arguments"));
        assert_eq!(window.find(id("args-0")).role(), Some(Role::ListItem));
        assert_eq!(window.find(id("args-0-input")).label(), Some("Arguments 1"));
        assert_eq!(
            window.find(id("args-0-up")).disabled(),
            Some(true),
            "the first can't go up"
        );
        assert_eq!(
            window.find(id("args-1-down")).disabled(),
            Some(true),
            "the last can't go down"
        );
        assert!(window.try_find(id("args-1-remove")).is_none(), "a fixed one is kept");
        assert_eq!(
            text_of(window, id("args-preview")).as_deref(),
            Some("opencode --print-logs acp")
        );
        window.click(id("args-0-down"), cx);
        window.click(id("args-1-up"), cx);
        window.click(id("args-0-remove"), cx);
        window.click(id("args-add"), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        *calls.borrow(),
        Calls {
            added: 1,
            removed: vec![0],
            reset: Vec::new(),
            moved: vec![(0, 1), (1, 0)],
        }
    );
}

#[gpui_kit::test]
fn alt_and_the_arrows_move_the_argument_being_edited(cx: &mut TestAppContext) {
    let (view, calls, cx) = open_arguments(cx);
    cx.update(|window, cx| {
        let first = view.read(cx).rows[0].clone();
        first.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-down");
    cx.simulate_keystrokes("alt-up");
    cx.run_until_parked();
    assert_eq!(calls.borrow().moved, vec![(0, 1)], "the first can go down, not up");
}

struct Secret {
    revealed: Rc<RefCell<Vec<bool>>>,
}

impl Render for Secret {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let revealed = self.revealed.clone();
        div()
            .child(SecretValue::new("own", "FAKE-KEY", "Show the value", "Hide the value"))
            .child(
                SecretValue::new("owned", "FAKE-KEY", "Show the value", "Hide the value")
                    .revealed(false)
                    .on_toggle(move |shown, _, _| revealed.borrow_mut().push(*shown)),
            )
    }
}

#[gpui_kit::test]
fn a_secret_value_is_masked_until_shown(cx: &mut TestAppContext) {
    init(cx);
    let revealed = Rc::new(RefCell::new(Vec::new()));
    let shared = revealed.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Secret { revealed: shared });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let value = text_of(window, (ElementId::from("own"), "value")).expect("its value is drawn");
        assert!(!value.contains("FAKE"), "masked, nothing of it shows");
        assert_eq!(
            window.find((ElementId::from("own"), "toggle")).label(),
            Some("Show the value")
        );
        window.click((ElementId::from("own"), "toggle"), cx);
        window.click((ElementId::from("owned"), "toggle"), cx);
    });
    cx.run_until_parked();
    assert_eq!(*revealed.borrow(), vec![true], "with an owner, the owner is told");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find((ElementId::from("own"), "toggle")).label(),
            Some("Hide the value")
        );
        assert_eq!(
            text_of(window, (ElementId::from("own"), "value")).as_deref(),
            Some("FAKE-KEY"),
            "without an owner, it keeps its own state"
        );
        assert_eq!(
            window.find((ElementId::from("own"), "toggle")).label(),
            Some("Hide the value")
        );
    });
    assert_eq!(*revealed.borrow(), vec![true], "with an owner, the owner is told");
}

struct Valued;

impl Render for Valued {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(Width::Dialog).child(
            Item::new("row")
                .size(ItemSize::Sm)
                .title("Command")
                .value("/usr/local/bin/a-very-long-name-of-a-program-that-does-not-fit")
                .action(gargouille_ui::Button::new("edit", "Edit")),
        )
    }
}

#[gpui_kit::test]
fn a_row_value_sits_before_its_actions_and_gives_way(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Valued);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let value = window.find((ElementId::from("row"), "value"));
        let edit = window.find("edit");
        let row = window.find("row");
        assert!(value.bounds().right() <= edit.bounds().left(), "before the actions");
        assert!(edit.bounds().right() <= row.bounds().right(), "the actions stay in");
        assert!(
            value.bounds().size.width < row.bounds().size.width / 2.,
            "a long value is cut, not the row"
        );
    });
}
