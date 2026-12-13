//! The command palette in a window: its keys put the focus in its field and open its results
//! (pressed again, they keep where Escape goes), Escape empties the field then brings the focus
//! back where it was; the field shows the keys that reach it, Escape's while open.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::{
    Button, CommandPalette, FocusCommandPalette, IconName, SearchListLabels, SearchListRow, SearchListSection,
    SearchListState,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, Entity, FocusHandle, KeyBinding, Keystroke, TestAppContext, VisualTestContext, Window, div};

struct Shell {
    palette: Entity<SearchListState>,
    before: FocusHandle,
    /// How many times its keys reached the palette.
    pressed: Rc<Cell<usize>>,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette.clone();
        let pressed = self.pressed.clone();
        div()
            .size_full()
            .on_action(move |_: &FocusCommandPalette, window, cx| {
                pressed.set(pressed.get() + 1);
                palette.update(cx, |palette, cx| palette.focus(window, cx));
            })
            .child(
                div().w(gargouille_ui::tokens::Width::Dock.rems()).child(
                    CommandPalette::new("palette", &self.palette, labels())
                        .shortcut(Keystroke::parse("ctrl-k").expect("a keystroke"))
                        .section(
                            SearchListSection::new("commands")
                                .title("Commands")
                                .row(SearchListRow::new("Go to the inbox").icon(IconName::Inbox)),
                        )
                        .status("1 result"),
                ),
            )
            .child(div().track_focus(&self.before).child(Button::new("before", "Before")))
    }
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Search commands and items".into(),
        results: "Results".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
        cx.bind_keys([KeyBinding::new("ctrl-k", FocusCommandPalette, None)]);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell {
        palette: cx.new(|cx| SearchListState::new("Type a command or an item", window, cx)),
        before: cx.focus_handle(),
        pressed: Rc::default(),
    });
    cx.update(|window, cx| {
        // In front, as the platform puts a window just opened: focus changes are told.
        window.activate_window();
        let before = shell.read(cx).before.clone();
        window.focus(&before, cx);
    });
    cx.run_until_parked();
    (shell, cx)
}

#[gpui_kit::test]
fn its_keys_put_the_focus_in_the_field_and_escape_brings_it_back(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    cx.update(|window, _| {
        assert!(
            window
                .try_find((gpui_kit::ElementId::from("palette"), "shortcut"))
                .is_some(),
            "closed, the field shows its keys"
        );
    });
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let palette = shell.read(cx).palette.read(cx);
        assert!(palette.is_open(), "the results open");
        assert!(palette.focus_handle(cx).is_focused(window), "the field has the focus");
        assert!(
            window
                .try_find((gpui_kit::ElementId::from("palette"), "escape"))
                .is_some(),
            "open, it shows Escape"
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(!shell.read(cx).palette.read(cx).is_open(), "Escape closes them");
        assert!(
            shell.read(cx).before.is_focused(window),
            "the focus is back where it was"
        );
    });
}

#[gpui_kit::test]
fn its_keys_again_keep_where_escape_goes_and_escape_empties_first(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("inbox");
    // Pressed again while in the field: Escape still goes back where the focus was first.
    cx.simulate_keystrokes("ctrl-k");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| shell.read(cx).pressed.get()),
        2,
        "both presses reached it"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let palette = shell.read(cx).palette.read(cx);
        assert!(palette.query(cx).is_empty(), "the first Escape empties the field");
        assert!(palette.focus_handle(cx).is_focused(window), "and stays in it");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(!shell.read(cx).palette.read(cx).is_open());
        assert!(
            shell.read(cx).before.is_focused(window),
            "back where it was before the first press"
        );
    });
}

#[gpui_kit::test]
fn a_click_into_the_field_and_escape_brings_the_focus_back(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    let at = cx.update(|window, _| {
        window
            .try_find((gpui_kit::ElementId::from("palette"), "field"))
            .expect("the field is drawn")
            .bounds()
            .center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let palette = shell.read(cx).palette.read(cx);
        assert!(
            palette.focus_handle(cx).is_focused(window),
            "the click put the focus in it"
        );
        assert!(palette.is_open());
    });
    cx.simulate_input("inbox");
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(!shell.read(cx).palette.read(cx).is_open());
        assert!(
            shell.read(cx).before.is_focused(window),
            "back where it was before the click"
        );
    });
}
