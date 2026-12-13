//! A session's settings in one menu: its button says what is set, its values and switches set
//! the options, with the pointer and with the keyboard.

use gargouille_model::agent::{ConfigCategory, ConfigChoice, ConfigChoices, ConfigKind, ConfigOption, ConfigValue};
use gargouille_ui::{ConfigMenu, ConfigPicker};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Role, TestAppContext, VisualTestContext, Window, div};

struct Session {
    set: Vec<(String, ConfigValue)>,
}

fn options() -> Vec<ConfigOption> {
    let choice = |value: &str, name: &str| ConfigChoice {
        value: value.into(),
        name: name.into(),
        description: None,
    };
    vec![
        ConfigOption {
            id: "mode".into(),
            name: "Mode".into(),
            description: None,
            category: Some(ConfigCategory::Mode),
            kind: ConfigKind::Select {
                current: "auto".into(),
                options: ConfigChoices::Flat(vec![choice("plan", "Plan"), choice("auto", "Auto")]),
            },
        },
        ConfigOption {
            id: "fast".into(),
            name: "Fast mode".into(),
            description: None,
            category: Some(ConfigCategory::Speed),
            kind: ConfigKind::Boolean { current: false },
        },
        ConfigOption {
            id: "ultracode".into(),
            name: "Ultracode".into(),
            description: None,
            category: None,
            kind: ConfigKind::Boolean { current: true },
        },
    ]
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(ConfigMenu::new("settings", "Session settings", options(), {
                let session = cx.entity().downgrade();
                move |id, value, _, cx| {
                    let _ = session.update(cx, |session, cx| {
                        session.set.push((id.to_owned(), value.clone()));
                        cx.notify();
                    });
                }
            }))
    }
}

fn session(cx: &mut TestAppContext) -> (Entity<Session>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    cx.add_window_view(|_, _| Session { set: Vec::new() })
}

fn set(cx: &mut VisualTestContext, session: &Entity<Session>) -> Vec<(String, ConfigValue)> {
    cx.read_entity(session, |session, _| session.set.clone())
}

/// Opens the menu with a click on its button.
fn open(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("settings", cx);
    });
    cx.run_until_parked();
}

/// Clicks the menu's entry `label`.
fn choose(cx: &mut VisualTestContext, label: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let entry = window
            .find_all_by_label(label)
            .into_iter()
            .find(|entry| entry.role() == Some(Role::MenuItem))
            .unwrap_or_else(|| panic!("an entry {label}"));
        let id = entry.path().last().expect("an id").clone();
        window.click(id, cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_button_says_the_mode_and_the_switches_on(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("settings").label(), Some("Auto · Ultracode"));
    });
}

#[gpui_kit::test]
fn a_value_of_the_menu_sets_its_option(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    open(cx);
    choose(cx, "Plan");
    assert_eq!(set(cx, &session), [("mode".to_owned(), ConfigValue::Id("plan".into()))]);
}

#[gpui_kit::test]
fn a_switch_of_the_menu_switches_its_option(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    open(cx);
    choose(cx, "Fast mode");
    assert_eq!(set(cx, &session), [("fast".to_owned(), ConfigValue::Boolean(true))]);
    open(cx);
    choose(cx, "Ultracode");
    assert_eq!(
        set(cx, &session)[1],
        ("ultracode".to_owned(), ConfigValue::Boolean(false))
    );
}

/// A key down and up: gpui-kit's button acts as the key comes up.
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

#[gpui_kit::test]
fn the_keyboard_opens_the_menu_and_switches_an_option(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("settings").focused(), Some(true), "a tab stop");
    });
    press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Plan").is_some(), "Enter opens the menu");
    });
    // From the top: Plan, Auto, Fast mode.
    for _ in 0..3 {
        press(cx, "down");
    }
    press(cx, "enter");
    assert_eq!(set(cx, &session), [("fast".to_owned(), ConfigValue::Boolean(true))]);
}

#[gpui_kit::test]
fn tab_does_not_stop_on_a_switch_of_the_open_menu(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    open(cx);
    // What Tab does: the next tab stop, round the window.
    for _ in 0..4 {
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.render_frame(cx);
            for label in ["Fast mode", "Ultracode"] {
                let switch = window
                    .find_all_by_label(label)
                    .into_iter()
                    .find(|element| element.role() == Some(Role::Switch))
                    .unwrap_or_else(|| panic!("a switch {label}"));
                assert_ne!(
                    switch.focused(),
                    Some(true),
                    "{label}'s switch takes no focus: the menu keeps it"
                );
            }
        });
    }
}

/// A picker of the mode alone, in the composer's toolbar.
struct Picker;

impl Render for Picker {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(ConfigPicker::new("mode", options().remove(0), |_, _, _| {}))
    }
}

#[gpui_kit::test]
fn a_picker_says_which_option_it_sets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Picker);
    cx.update(|window, cx| {
        window.render_frame(cx);
        // Its label is what it shows, too (the `config-pickers` story).
        assert_eq!(window.find("mode").label(), Some("Mode: Auto"));
    });
}

/// Settings rows: one whose select is disabled for a reason its description says, one whose
/// description is made of parts, one with no description.
struct Language {
    state: Entity<gargouille_ui::SelectState<gargouille_ui::SearchableVec<&'static str>>>,
}

impl Render for Language {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(
                gargouille_ui::Item::new("language")
                    .title("Language")
                    .description("More languages will come.")
                    .action(gargouille_ui::Select::new("language-select", &self.state, "Language").disabled(true)),
            )
            .child(
                gargouille_ui::Item::new("parts")
                    .title("Parts")
                    .description_element(gargouille_ui::Label::new("A part")),
            )
            .child(gargouille_ui::Item::new("bare").title("Bare"))
    }
}

#[gpui_kit::test]
fn a_rows_description_says_why_its_select_is_off(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| Language {
        state: cx.new(|cx| {
            gargouille_ui::SelectState::new(
                gargouille_ui::SearchableVec::new(vec!["Same as the system (English)"]),
                Some(gargouille_ui::IndexPath::default()),
                window,
                cx,
            )
        }),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let row = window.find("language");
        assert_eq!(row.label(), Some("Language"), "the row is named by its title");
        assert_eq!(
            row.description(),
            Some("More languages will come."),
            "a screen reader says the reason after the row's name"
        );
        assert!(
            gpui_kit::base::test_support::texts(window)
                .iter()
                .any(|text| text.visible() && text.text() == "More languages will come."),
            "the same string is in sight, not on hover"
        );
        let select = window.find("language-select");
        assert_eq!(select.role(), Some(Role::ComboBox));
        assert_eq!(select.label(), Some("Language"));
        assert_eq!(select.disabled(), Some(true), "it can't be changed");
        // A disabled select is no tab stop, so Tab doesn't say the reason yet: #723.
        assert_eq!(window.find("parts").description(), None, "its parts say themselves");
        assert_eq!(window.find("bare").description(), None);
    });
}
