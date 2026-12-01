//! The main window, driven like a user would: through roles, labels and key presses.

use gargouille::{Quit, Workspace};
use gpui_kit::AppContext as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, Role, TestAppContext, WindowHandle, base::Root};

fn open(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<Workspace>) {
    cx.update(|cx| {
        gargouille::init(cx).expect("the app sets up");
        let (window, workspace) = gargouille::open_main_window(cx).expect("the main window opens");
        (window.downcast::<Root>().expect("a gpui-kit Root"), workspace)
    })
}

#[gpui_kit::test]
fn the_main_window_shows_the_app_name_and_an_empty_workspace(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);

        let name = window.find("app-name");
        assert_eq!(name.role(), Some(Role::Label));
        assert_eq!(name.value(), Some("Gargouille"));

        let empty = window.find("workspace-empty");
        assert_eq!(empty.role(), Some(Role::Label));
        assert_eq!(empty.value(), Some("Nothing here yet."));
    })
    .unwrap();
}

#[gpui_kit::test]
fn every_label_comes_from_the_translations(cx: &mut TestAppContext) {
    // A missing key is shown as the key itself (`app.name`): no label may look like one.
    let (window, _) = open(cx);
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        for id in ["app-name", "workspace-empty"] {
            let value = window.find(id).value().map_or_else(String::new, str::to_owned);
            assert!(!value.is_empty(), "{id} has no accessible text");
            assert!(
                value.contains(' ') || !value.contains('.'),
                "{id} shows {value:?}, a missing translation key"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn quit_is_bound_to_the_platform_shortcut(cx: &mut TestAppContext) {
    let _ = open(cx);
    let bound = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings_for_action(&Quit)
            .any(|binding| format!("{:?}", binding.keystrokes()).contains('q'))
    });
    assert!(bound, "Quit has no key binding");
}
