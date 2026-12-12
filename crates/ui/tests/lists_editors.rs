//! The list editors (`KeyValueList`, `ArgumentList`), a masked value (`SecretValue`), a row's
//! value (`Item::value`) and an invalid `Input`, as assistive technology and the keys use them.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::tokens::Width;
use gargouille_ui::{
    ArgumentList, ArgumentRow, Input, InputState, Item, ItemGroup, ItemSize, KeyValueItem, KeyValueList, KeyValueRow,
    Menu, MenuItem, SecretLabels, SecretValue,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, ElementId, Entity, Focusable as _, Role, SharedString, TestAppContext, VisualTestContext, Window, div,
};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

/// The text drawn last in the element `id`, as displayed.
fn text_of(window: &Window, id: impl Into<ElementId>) -> Option<String> {
    let id = id.into();
    gpui_kit::base::test_support::texts(window)
        .into_iter()
        .rev()
        .find(|text| text.path().contains(&id))
        .map(|text| text.text().to_owned())
}

/// The id of a part of the row whose state is `state` in the list `list`.
fn part(list: &str, state: &Entity<InputState>, name: &str) -> ElementId {
    ElementId::Name(format!("{list}-{}-{name}", state.entity_id()).into())
}

/// The id of the row whose state is `state` in the list `list`.
fn row(list: &str, state: &Entity<InputState>) -> ElementId {
    ElementId::Name(format!("{list}-{}", state.entity_id()).into())
}

/// A key pressed and released, as a button hears it.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui_kit::Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn labels() -> SecretLabels {
    SecretLabels::new("Show the value", "Hide the value", "Hidden")
}

fn focused(cx: &mut VisualTestContext, state: &Entity<InputState>) -> bool {
    cx.update(|window, cx| state.read(cx).focus_handle(cx).is_focused(window))
}

/// Variables, kept by their owner, who removes and resets them when told.
struct Variables {
    rows: Vec<(Entity<InputState>, Entity<InputState>)>,
    added: usize,
    reset: Vec<usize>,
}

impl Variables {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pair = |name: &'static str, value: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            (
                cx.new(|cx| InputState::new(window, cx).default_value(name)),
                // Not masked by its owner, even the secret one: the list masks it.
                cx.new(|cx| InputState::new(window, cx).default_value(value)),
            )
        };
        let rows = vec![
            pair("TODO_TOOLS", "0", window, cx),
            pair("CONFIG_DIR", "/home/ada/.config", window, cx),
            pair("API_KEY", "FAKE-KEY", window, cx),
            pair("2FA", "", window, cx),
        ];
        Self {
            rows,
            added: 0,
            reset: Vec::new(),
        }
    }
}

impl Render for Variables {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (add, remove, reset) = (
            cx.entity().downgrade(),
            cx.entity().downgrade(),
            cx.entity().downgrade(),
        );
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|(name, value)| {
                let row = KeyValueRow::new(name, value);
                match name.read(cx).value().as_ref() {
                    "TODO_TOOLS" => row
                        .fixed_name(true)
                        .note("Turns on the todo tools")
                        .origin("Changed from the built-in")
                        .modified(true),
                    "CONFIG_DIR" => row.origin("Added by you"),
                    "API_KEY" => row.secret(labels()),
                    _ => row
                        .name_error("Letters, digits and _ only")
                        .value_error("A value is needed"),
                }
            })
            .collect();
        div().w(Width::Reading).child(
            KeyValueList::new("env", "Environment variables", "Name", "Value")
                .rows(rows)
                .on_add("Add a variable", move |_, _, cx| {
                    add.update(cx, |view, _| view.added += 1).ok();
                })
                .on_remove("Remove", move |index, _, cx| {
                    remove
                        .update(cx, |view, cx| {
                            view.rows.remove(index);
                            cx.notify();
                        })
                        .ok();
                })
                .on_reset("Reset to the built-in", move |index, _, cx| {
                    reset.update(cx, |view, _| view.reset.push(index)).ok();
                }),
        )
    }
}

fn open_variables(cx: &mut TestAppContext) -> (Entity<Variables>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(Variables::new);
    cx.update(|window, cx| window.render_frame(cx));
    (view, cx)
}

fn variable(
    cx: &mut VisualTestContext,
    view: &Entity<Variables>,
    index: usize,
) -> (Entity<InputState>, Entity<InputState>) {
    view.read_with(cx, |view, _| view.rows[index].clone())
}

#[gpui_kit::test]
fn a_key_value_list_is_a_group_of_rows_named_by_their_names(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (_, dir) = variable(cx, &view, 1);
    cx.update(|window, _| {
        let list = window.find("env");
        assert_eq!(list.role(), Some(Role::Group));
        assert_eq!(list.label(), Some("Environment variables"));
        let group = window.find(row("env", &dir));
        assert_eq!(group.role(), Some(Role::Group));
        assert_eq!(group.label(), Some("CONFIG_DIR"), "a row is named by its name");
        assert_eq!(window.find(part("env", &dir, "name")).label(), Some("Name"));
        assert_eq!(window.find(part("env", &dir, "value")).label(), Some("Value"));
    });
}

#[gpui_kit::test]
fn a_given_name_is_read_only_not_disabled(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (todo, todo_value) = variable(cx, &view, 0);
    cx.update(|window, cx| {
        assert_ne!(
            window.find(part("env", &todo_value, "name")).disabled(),
            Some(true),
            "not disabled"
        );
        assert!(todo.read(cx).presentation().is_readonly(), "read only");
    });
}

#[gpui_kit::test]
fn a_fixed_row_resets_with_the_focus_on_its_value(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (_, todo) = variable(cx, &view, 0);
    let (_, dir) = variable(cx, &view, 1);
    cx.update(|window, cx| {
        assert!(
            window.try_find(part("env", &todo, "remove")).is_none(),
            "a fixed name is never removed"
        );
        assert_eq!(
            window.find(part("env", &todo, "reset")).label(),
            Some("Reset to the built-in")
        );
        assert!(
            window.try_find(part("env", &dir, "reset")).is_none(),
            "an unmodified row has no reset"
        );
        window.click("env-add", cx);
        window.click(part("env", &todo, "reset"), cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.reset, vec![0]);
        assert_eq!(view.added, 1);
    });
    assert!(focused(cx, &todo), "reset, the focus is on its value");
}

#[gpui_kit::test]
fn removing_a_row_gives_the_focus_to_the_next_then_the_previous(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (_, dir) = variable(cx, &view, 1);
    let (key_name, _) = variable(cx, &view, 2);
    let (_, last) = variable(cx, &view, 3);
    cx.update(|window, cx| window.click(part("env", &dir, "remove"), cx));
    cx.run_until_parked();
    assert!(focused(cx, &key_name), "the next row's name");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(part("env", &last, "remove"), cx);
    });
    cx.run_until_parked();
    assert!(focused(cx, &key_name), "the last gone, the previous row's name");
}

#[gpui_kit::test]
fn a_secret_row_is_masked_by_the_list_until_shown(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (_, key) = variable(cx, &view, 2);
    let masked = |cx: &mut VisualTestContext| key.read_with(cx, |state, _| state.presentation().is_masked());
    assert!(masked(cx), "masked, though its owner did not mask it");
    cx.update(|window, cx| {
        let eye = window.find((part("env", &key, "value"), "reveal"));
        assert_eq!(eye.role(), Some(Role::Button));
        assert_eq!(eye.label(), Some("Show the value"));
        window.click((part("env", &key, "value"), "reveal"), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!masked(cx), "shown");
    cx.update(|window, cx| {
        assert_eq!(
            window.find((part("env", &key, "value"), "reveal")).label(),
            Some("Hide the value")
        );
        window.click((part("env", &key, "value"), "reveal"), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(masked(cx), "hidden again");
}

#[gpui_kit::test]
fn a_row_says_its_note_its_origin_and_each_error(cx: &mut TestAppContext) {
    let (view, cx) = open_variables(cx);
    let (_, todo) = variable(cx, &view, 0);
    let (_, wrong) = variable(cx, &view, 3);
    cx.update(|window, _| {
        assert_eq!(
            text_of(window, part("env", &todo, "note")).as_deref(),
            Some("Turns on the todo tools")
        );
        assert_eq!(
            text_of(window, part("env", &todo, "origin")).as_deref(),
            Some("Changed from the built-in")
        );
        assert_eq!(
            window.find((part("env", &wrong, "name-error"), "alert")).role(),
            Some(Role::Alert),
            "said as it appears"
        );
        assert_eq!(
            text_of(window, part("env", &wrong, "name-error")).as_deref(),
            Some("Letters, digits and _ only")
        );
        assert_eq!(
            text_of(window, part("env", &wrong, "value-error")).as_deref(),
            Some("A value is needed"),
            "both errors show"
        );
        assert_eq!(
            window.find(row("env", &wrong)).description(),
            Some("Letters, digits and _ only A value is needed"),
            "and the row says them as the focus enters it"
        );
    });
}

/// Arguments, kept and reordered by their owner.
struct Arguments {
    rows: Vec<Entity<InputState>>,
    added: usize,
}

impl Render for Arguments {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (add, moved, removed) = (
            cx.entity().downgrade(),
            cx.entity().downgrade(),
            cx.entity().downgrade(),
        );
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|state| {
                let row = ArgumentRow::new(state);
                if state.read(cx).value().as_ref() == "acp" {
                    row.note("Built in").removable(false)
                } else {
                    row
                }
            })
            .collect();
        div().w(Width::Reading).child(
            ArgumentList::new("args", "Arguments")
                .arguments(rows)
                .preview("opencode --print-logs acp")
                .on_add("Add an argument", move |_, _, cx| {
                    add.update(cx, |view, _| view.added += 1).ok();
                })
                .on_move("Move up", "Move down", move |from, to, _, cx| {
                    moved
                        .update(cx, |view, cx| {
                            view.rows.swap(from, to);
                            cx.notify();
                        })
                        .ok();
                })
                .on_remove("Remove", move |index, _, cx| {
                    removed
                        .update(cx, |view, cx| {
                            view.rows.remove(index);
                            cx.notify();
                        })
                        .ok();
                }),
        )
    }
}

fn open_arguments(cx: &mut TestAppContext) -> (Entity<Arguments>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(move |window, cx| Arguments {
        rows: ["--print-logs", "--port=4096", "acp"]
            .into_iter()
            .map(|value| cx.new(|cx| InputState::new(window, cx).default_value(value)))
            .collect(),
        added: 0,
    });
    cx.update(|window, cx| window.render_frame(cx));
    (view, cx)
}

fn order(cx: &mut VisualTestContext, view: &Entity<Arguments>) -> Vec<SharedString> {
    view.read_with(cx, |view, cx| {
        view.rows.iter().map(|row| row.read(cx).value()).collect()
    })
}

#[gpui_kit::test]
fn arguments_are_a_list_of_numbered_fields(cx: &mut TestAppContext) {
    let (view, cx) = open_arguments(cx);
    let rows = view.read_with(cx, |view, _| view.rows.clone());
    cx.update(|window, _| {
        let list = window.find("args");
        assert_eq!(list.role(), Some(Role::List));
        assert_eq!(list.label(), Some("Arguments"));
        assert_eq!(window.find(row("args", &rows[0])).role(), Some(Role::ListItem));
        assert_eq!(
            window.find(part("args", &rows[0], "input")).label(),
            Some("Arguments 1")
        );
        assert_eq!(
            window.find(part("args", &rows[0], "up")).disabled(),
            Some(true),
            "the first can't go up"
        );
        assert_eq!(
            window.find(part("args", &rows[2], "down")).disabled(),
            Some(true),
            "the last can't go down"
        );
        assert!(
            window.try_find(part("args", &rows[2], "remove")).is_none(),
            "a fixed one is kept"
        );
        assert_eq!(
            text_of(window, "args-preview").as_deref(),
            Some("opencode --print-logs acp")
        );
    });
}

#[gpui_kit::test]
fn a_move_button_keeps_its_argument_so_it_moves_on(cx: &mut TestAppContext) {
    let (view, cx) = open_arguments(cx);
    let first = view.read_with(cx, |view, _| view.rows[0].clone());
    // From its field, Tab reaches its move down (move up, disabled, is not a stop).
    cx.update(|window, cx| first.update(cx, |input, cx| input.focus(window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find(part("args", &first, "down")).focused(), Some(true));
    });
    press(cx, "space");
    assert_eq!(order(cx, &view), ["--port=4096", "--print-logs", "acp"]);
    // The focused button is still the moved argument's: Space moves it on.
    cx.update(|window, cx| window.render_frame(cx));
    press(cx, "space");
    assert_eq!(order(cx, &view), ["--port=4096", "acp", "--print-logs"]);
}

#[gpui_kit::test]
fn removing_an_argument_gives_the_focus_on_and_adding_is_offered(cx: &mut TestAppContext) {
    let (view, cx) = open_arguments(cx);
    let rows = view.read_with(cx, |view, _| view.rows.clone());
    cx.update(|window, cx| window.click(part("args", &rows[1], "remove"), cx));
    cx.run_until_parked();
    assert!(focused(cx, &rows[2]), "the next argument's field");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("args-add", cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert_eq!(view.added, 1));
}

#[gpui_kit::test]
fn alt_and_the_arrows_move_the_argument_being_edited(cx: &mut TestAppContext) {
    let (view, cx) = open_arguments(cx);
    let first = view.read_with(cx, |view, _| view.rows[0].clone());
    cx.update(|window, cx| first.update(cx, |input, cx| input.focus(window, cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-up");
    cx.run_until_parked();
    assert_eq!(
        order(cx, &view),
        ["--print-logs", "--port=4096", "acp"],
        "the first can't go up"
    );
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    assert_eq!(order(cx, &view), ["--port=4096", "acp", "--print-logs"]);
    assert!(focused(cx, &first), "the focus stays in it");
}

/// A secret its owner shows only once asked.
struct Secret {
    shown: bool,
}

impl Render for Secret {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        div().child(
            SecretValue::new("key", labels())
                .label("API_KEY")
                .value(self.shown.then(|| "FAKE-KEY".into()))
                .on_toggle(move |shown, _, cx| {
                    this.update(cx, |view, cx| {
                        view.shown = *shown;
                        cx.notify();
                    })
                    .ok();
                }),
        )
    }
}

#[gpui_kit::test]
fn a_secret_value_is_given_only_once_shown(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Secret { shown: false });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let group = window.find("key");
        assert_eq!(group.label(), Some("API_KEY"));
        assert_eq!(group.description(), Some("Hidden"), "says it is hidden");
        let value = window.find((ElementId::from("key"), "value"));
        assert!(value.value().is_none(), "the dots stay out of the accessibility tree");
        let dots = text_of(window, (ElementId::from("key"), "value")).unwrap_or_default();
        assert!(!dots.contains("FAKE"), "nothing of it shows");
        assert_eq!(
            window.find((ElementId::from("key"), "toggle")).label(),
            Some("Show the value")
        );
        window.click((ElementId::from("key"), "toggle"), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            text_of(window, (ElementId::from("key"), "value")).as_deref(),
            Some("FAKE-KEY")
        );
        assert_eq!(
            window.find((ElementId::from("key"), "toggle")).label(),
            Some("Hide the value")
        );
        assert_eq!(window.find("key").description(), None);
    });
}

#[gpui_kit::test]
fn a_secret_value_is_never_in_debug(_: &mut TestAppContext) {
    let shown = SecretValue::new("key", labels()).value(Some("FAKE-KEY".into()));
    assert!(!format!("{shown:?}").contains("FAKE"), "Debug leaves the value out");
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
        assert_eq!(
            window.find((ElementId::from("row"), "value-label")).value(),
            Some("/usr/local/bin/a-very-long-name-of-a-program-that-does-not-fit"),
            "assistive technology reads it whole"
        );
    });
}

/// A secret field, its state not masked by its owner.
struct SecretField {
    state: Entity<InputState>,
}

impl Render for SecretField {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(Width::Dialog)
            .child(Input::new("value", &self.state, "Value").secret(labels()))
    }
}

#[gpui_kit::test]
fn a_secret_input_masks_its_value_until_shown(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|window, cx| SecretField {
        state: cx.new(|cx| InputState::new(window, cx).default_value("FAKE-KEY")),
    });
    let state = view.read_with(cx, |view, _| view.state.clone());
    let masked = |cx: &mut VisualTestContext| state.read_with(cx, |state, _| state.presentation().is_masked());
    cx.update(|window, cx| window.render_frame(cx));
    assert!(masked(cx), "masked, though its owner did not mask it");
    cx.update(|window, cx| {
        let eye = window.find((ElementId::from("value"), "reveal"));
        assert_eq!(eye.label(), Some("Show the value"));
        window.click((ElementId::from("value"), "reveal"), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!masked(cx), "shown");
    cx.update(|window, _| {
        assert_eq!(
            window.find((ElementId::from("value"), "reveal")).label(),
            Some("Hide the value")
        );
    });
}

/// Variables read on rows: one given and changed, one added.
struct ReadRows {
    reset: Rc<Cell<usize>>,
}

impl Render for ReadRows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let reset = self.reset.clone();
        let menu = |_: &mut Window, _: &mut gpui_kit::App| Menu::new().item(MenuItem::new("Edit…"));
        div().w(Width::Reading).child(
            ItemGroup::new("rows", "Environment variables")
                .item(
                    KeyValueItem::new("todo", "TODO_TOOLS")
                        .value("0")
                        .note("Turns on the todo tools")
                        .origin("Changed from the built-in")
                        .modified(true)
                        .on_reset("Reset", move |_, _, _| reset.set(reset.get() + 1))
                        .menu("More", menu),
                )
                .item(
                    KeyValueItem::new("dir", "CONFIG_DIR")
                        .value("/home/ada/.config")
                        .origin("Added by you")
                        .on_reset("Reset", |_, _, _| {})
                        .menu("More", menu),
                ),
        )
    }
}

#[gpui_kit::test]
fn a_key_value_item_says_its_name_note_origin_and_value(cx: &mut TestAppContext) {
    init(cx);
    let reset = Rc::new(Cell::new(0));
    let count = reset.clone();
    let (_, cx) = cx.add_window_view(move |_, _| ReadRows { reset: count });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("todo").label(), Some("TODO_TOOLS"), "named by its name");
        assert_eq!(text_of(window, "todo-name").as_deref(), Some("TODO_TOOLS"));
        assert_eq!(text_of(window, "todo-note").as_deref(), Some("Turns on the todo tools"));
        assert_eq!(
            text_of(window, "todo-origin").as_deref(),
            Some("Changed from the built-in")
        );
        assert_eq!(
            text_of(window, (ElementId::from("todo"), "value-label")).as_deref(),
            Some("0")
        );
        assert_eq!(window.find("todo-more").label(), Some("More"));
        assert!(window.try_find("dir-reset").is_none(), "no reset while it is as given");
        window.click("todo-reset", cx);
    });
    cx.run_until_parked();
    assert_eq!(reset.get(), 1, "reset while modified");
}
