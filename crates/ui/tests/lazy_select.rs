//! A select whose options come once it opens, in a window: its owner told once each time it
//! opens and asked for the options once, a loading row while they come (said, and drawn alone
//! when there is no option yet), then the options, the choice kept and the arrows on it, the
//! keys moving through them before and after.

use gargouille_ui::tokens::Width;
use gargouille_ui::{
    IndexPath, Label, LazySelectEvent, LazySelectState, SearchableListItem, SearchableVec, Select, SelectEvent,
    SelectGroup, SelectState,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, Context, Entity, Role, SharedString, TestAppContext, VisualTestContext, Window, div};

const WAITING: &str = "Looking for fonts…";

/// A font among the options, drawn with a kit label so the test sees it painted.
#[derive(Clone)]
struct Font(&'static str);

impl SearchableListItem for Font {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.0.into()
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Label::new(self.0).id(self.0)
    }

    fn value(&self) -> &&'static str {
        &self.0
    }
}

fn fonts(names: &[&'static str]) -> SearchableVec<Font> {
    SearchableVec::new(names.iter().copied().map(Font).collect::<Vec<_>>())
}

type Fonts = LazySelectState<SearchableVec<Font>>;

/// The owner of a lazy select: every event it heard.
struct Owner {
    fonts: Entity<Fonts>,
    heard: Vec<LazySelectEvent>,
    chosen: Vec<Option<&'static str>>,
    /// The trigger's width, and its popup's when it is not the trigger's.
    widths: (Width, Option<Width>),
}

impl Owner {
    /// Knowing `known`, `chosen` (an index into them) chosen.
    fn new(
        known: &[&'static str],
        chosen: Option<usize>,
        searchable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fonts = cx.new(|cx| {
            LazySelectState::new(fonts(known), WAITING, window, cx, |options, window, cx| {
                SelectState::new(options, chosen.map(|row| IndexPath::default().row(row)), window, cx)
                    .searchable(searchable)
            })
        });
        Self::of(fonts, cx)
    }

    /// Already knowing all its options, the last chosen.
    fn loaded(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fonts = cx.new(|cx| {
            LazySelectState::loaded(fonts(&ALL), WAITING, window, cx, |options, window, cx| {
                SelectState::new(options, Some(IndexPath::default().row(ALL.len() - 1)), window, cx)
            })
        });
        Self::of(fonts, cx)
    }

    fn of(fonts: Entity<Fonts>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&fonts, |owner, _, event: &LazySelectEvent, _| owner.heard.push(*event))
            .detach();
        let select = fonts.read(cx).select().clone();
        cx.subscribe(&select, |owner, _, event: &SelectEvent<_>, _| {
            let SelectEvent::Confirm(value) = event;
            owner.chosen.push(*value);
        })
        .detach();
        Self {
            fonts,
            heard: Vec::new(),
            chosen: Vec::new(),
            widths: (Width::ListPane, None),
        }
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (trigger, popup) = self.widths;
        let select = Select::lazy("font", self.fonts.read(cx), "Code font");
        div()
            .size_full()
            .p(gargouille_ui::tokens::Space::Lg)
            .child(div().w(trigger).child(match popup {
                Some(popup) => select.popup_width(popup),
                None => select,
            }))
    }
}

const ALL: [&str; 5] = [
    "Cascadia Code",
    "DejaVu Sans Mono",
    "Fira Code",
    "JetBrains Mono",
    "Source Code Pro",
];

/// A window with a select knowing `known`, `chosen` chosen, its trigger focused.
fn open_window<'a>(
    cx: &'a mut TestAppContext,
    known: Vec<&'static str>,
    chosen: Option<usize>,
    searchable: bool,
) -> (Entity<Owner>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (owner, cx) = cx.add_window_view(move |window, cx| Owner::new(&known, chosen, searchable, window, cx));
    focus_trigger(&owner, cx);
    (owner, cx)
}

/// A window with a select made with all its options, the last chosen, its trigger focused.
fn open_loaded_window(cx: &mut TestAppContext) -> (Entity<Owner>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (owner, cx) = cx.add_window_view(Owner::loaded);
    focus_trigger(&owner, cx);
    (owner, cx)
}

fn focus_trigger(owner: &Entity<Owner>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let select = owner.read(cx).fonts.read(cx).select().clone();
        let trigger = gpui_kit::Focusable::focus_handle(select.read(cx), cx);
        window.focus(&trigger, cx);
        window.render_frame(cx);
    });
}

fn heard(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> Vec<LazySelectEvent> {
    cx.update(|_, cx| owner.read(cx).heard.clone())
}

/// Whether the loading row shows, said by its spinner's name.
fn loading_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::ProgressIndicator)
            .iter()
            .any(|spinner| spinner.label() == Some(WAITING))
    })
}

fn painted(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect()
    })
}

/// How many options the list shows (a row's text is recorded as it is measured too).
fn options(cx: &mut VisualTestContext) -> usize {
    let painted = painted(cx);
    let shown: std::collections::BTreeSet<_> = painted
        .iter()
        .filter(|text| ALL.contains(&text.as_str()) || *text == "Bundled")
        .collect();
    shown.len()
}

/// Gives the select all the fonts.
fn give_all(owner: &Entity<Owner>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let fonts = owner.read(cx).fonts.clone();
        fonts.update(cx, |fonts, cx| fonts.set_options(self::fonts(&ALL), window, cx));
    });
    cx.run_until_parked();
}

fn cursor(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> Option<IndexPath> {
    cx.update(|_, cx| {
        let select = owner.read(cx).fonts.read(cx).select().clone();
        select.read(cx).selected_index(cx)
    })
}

#[gpui_kit::test]
fn each_opening_is_told_once_and_only_the_first_asks_for_the_options(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    assert!(heard(&owner, cx).is_empty(), "closed, nothing is asked");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(heard(&owner, cx), [LazySelectEvent::Opened, LazySelectEvent::Load]);
    assert!(cx.update(|_, cx| owner.read(cx).fonts.read(cx).is_open()));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| owner.read(cx).fonts.read(cx).is_open()));
    assert_eq!(heard(&owner, cx).len(), 2, "closing tells nothing");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(
        heard(&owner, cx),
        [LazySelectEvent::Opened, LazySelectEvent::Load, LazySelectEvent::Opened],
        "opened again, by an arrow: told, nothing asked twice"
    );
}

#[gpui_kit::test]
fn a_reload_asks_again_at_the_next_opening_or_at_once_when_open(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    give_all(&owner, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    let fonts = cx.update(|_, cx| owner.read(cx).fonts.clone());
    cx.update(|_, cx| fonts.update(cx, |fonts, cx| fonts.reload(cx)));
    assert_eq!(
        heard(&owner, cx).len(),
        2,
        "closed, the reload waits for the next opening"
    );
    assert!(cx.update(|_, cx| fonts.read(cx).is_loading()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(heard(&owner, cx)[2..], [LazySelectEvent::Opened, LazySelectEvent::Load]);
    assert!(loading_shown(cx), "the loading row is back over the options it has");

    cx.update(|_, cx| fonts.update(cx, |fonts, cx| fonts.reload(cx)));
    assert_eq!(heard(&owner, cx)[4..], [LazySelectEvent::Load], "open, asked at once");
}

#[gpui_kit::test]
fn the_loading_row_shows_and_is_said_until_the_options_come(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    assert!(!loading_shown(cx), "closed, no list");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(loading_shown(cx));
    let painted_now = painted(cx);
    assert!(painted_now.iter().any(|text| text == WAITING), "{painted_now:?}");
    assert_eq!(options(cx), 1, "the known option under it");
    assert!(
        cx.update(|window, _| {
            window
                .find_all_by_role(Role::Status)
                .iter()
                .any(|region| region.label() == Some(WAITING))
        }),
        "said to assistive technology as it shows"
    );

    give_all(&owner, cx);
    assert!(!loading_shown(cx), "the options came: the row is gone");
    assert_eq!(options(cx), ALL.len());
    assert!(!cx.update(|_, cx| owner.read(cx).fonts.read(cx).is_loading()));
}

#[gpui_kit::test]
fn with_no_option_yet_the_loading_row_is_alone(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, Vec::new(), None, false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(loading_shown(cx), "drawn where the options will be");
    give_all(&owner, cx);
    assert!(!loading_shown(cx));
    assert_eq!(options(cx), ALL.len());
}

#[gpui_kit::test]
fn the_choice_stays_and_the_arrows_land_on_it_when_the_options_come(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cursor(&owner, cx), Some(IndexPath::default()), "on the only option");

    give_all(&owner, cx);
    let jetbrains = IndexPath::default().row(3);
    assert_eq!(
        cursor(&owner, cx),
        Some(jetbrains),
        "the arrows on the choice, now fourth"
    );
    assert_eq!(
        cx.update(|_, cx| owner
            .read(cx)
            .fonts
            .read(cx)
            .select()
            .read(cx)
            .selected_value()
            .copied()),
        Some("JetBrains Mono"),
        "still chosen"
    );
    assert!(cx.update(|_, cx| owner.read(cx).fonts.read(cx).is_open()), "still open");
    assert!(
        cx.update(|_, cx| owner.read(cx).chosen.is_empty()),
        "nothing chosen by it"
    );

    cx.simulate_keystrokes("down");
    assert_eq!(cursor(&owner, cx), Some(IndexPath::default().row(4)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| owner.read(cx).chosen.clone()),
        [Some("Source Code Pro")]
    );
    assert!(!cx.update(|_, cx| owner.read(cx).fonts.read(cx).is_open()));
}

#[gpui_kit::test]
fn the_keys_move_through_the_known_options_while_the_others_come(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["Bundled", "Fira Code"], Some(0), false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    assert_eq!(
        cursor(&owner, cx),
        Some(IndexPath::default().row(1)),
        "the loading row is not stepped on"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| owner.read(cx).chosen.clone()), [Some("Fira Code")]);
}

#[gpui_kit::test]
fn with_no_choice_what_is_typed_finds_among_the_options_that_come(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, Vec::new(), None, true);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("code");
    cx.run_until_parked();
    give_all(&owner, cx);
    assert_eq!(
        options(cx),
        3,
        "Cascadia Code, Fira Code, Source Code Pro: found by what is typed"
    );
}

/// Models grouped by provider, their options coming.
struct Models {
    models: Entity<LazySelectState<SearchableVec<SelectGroup<&'static str>>>>,
}

impl Render for Models {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .w(Width::ListPane)
                .child(Select::lazy("model", self.models.read(cx), "Model")),
        )
    }
}

#[gpui_kit::test]
fn grouped_the_loading_row_ends_the_first_heading(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Models {
        models: cx.new(|cx| {
            LazySelectState::new(
                SearchableVec::new(vec![
                    SelectGroup::new("Acme LiteLLM").items(["claude-haiku-5-5"]),
                    SelectGroup::new("Ollama").items(["qwen3"]),
                ]),
                WAITING,
                window,
                cx,
                |options, window, cx| SelectState::new(options, Some(IndexPath::default().section(1)), window, cx),
            )
        }),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let select = view.read(cx).models.read(cx).select().clone();
        let trigger = gpui_kit::Focusable::focus_handle(select.read(cx), cx);
        window.focus(&trigger, cx);
        window.render_frame(cx);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(loading_shown(cx));
    cx.update(|window, _| {
        let title = window.find(("lazy-title", 0usize)).bounds();
        let row = window
            .find_all_by_role(Role::Status)
            .into_iter()
            .find(|region| region.label() == Some(WAITING))
            .expect("the loading row")
            .bounds();
        assert!(
            row.top() < title.bottom() && title.top() < row.bottom(),
            "on the first group's heading line"
        );
        assert!(row.left() > title.right(), "after its title");
    });
    cx.simulate_keystrokes("up enter");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| view
            .read(cx)
            .models
            .read(cx)
            .select()
            .read(cx)
            .selected_value()
            .copied()),
        Some("claude-haiku-5-5"),
        "the arrows go across the groups, over the headings"
    );
}

fn chosen_value(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> Option<&'static str> {
    cx.update(|_, cx| {
        owner
            .read(cx)
            .fonts
            .read(cx)
            .select()
            .read(cx)
            .selected_value()
            .copied()
    })
}

#[gpui_kit::test]
fn what_is_typed_stays_when_the_options_come_and_the_choice_matches_it(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), true);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("mono");
    cx.run_until_parked();
    give_all(&owner, cx);
    assert_eq!(
        options(cx),
        2,
        "DejaVu Sans Mono and JetBrains Mono: still found by what is typed"
    );
    assert_eq!(
        cursor(&owner, cx),
        Some(IndexPath::default().row(1)),
        "the arrows on the choice"
    );
    assert_eq!(chosen_value(&owner, cx), Some("JetBrains Mono"));
}

#[gpui_kit::test]
fn a_choice_the_search_hides_empties_it_rather_than_be_lost(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), true);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("fira");
    cx.run_until_parked();
    give_all(&owner, cx);
    assert_eq!(
        chosen_value(&owner, cx),
        Some("JetBrains Mono"),
        "the choice kept (#771)"
    );
    assert_eq!(options(cx), ALL.len());
    assert_eq!(cursor(&owner, cx), Some(IndexPath::default().row(3)));
}

#[gpui_kit::test]
fn options_given_before_it_opens_are_not_asked_for_again(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    give_all(&owner, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        heard(&owner, cx),
        [LazySelectEvent::Opened],
        "no Load: the options are here"
    );
    assert!(!loading_shown(cx));
}

#[gpui_kit::test]
fn a_press_on_it_opens_it_and_is_told(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    let at = cx.update(|window, _| window.find("font").bounds().center());
    cx.simulate_click(at, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(heard(&owner, cx), [LazySelectEvent::Opened, LazySelectEvent::Load]);
    assert!(loading_shown(cx));
}

#[gpui_kit::test]
fn a_choice_far_down_is_scrolled_into_view_when_the_options_come(cx: &mut TestAppContext) {
    const MANY: [&str; 40] = [
        "Font 00", "Font 01", "Font 02", "Font 03", "Font 04", "Font 05", "Font 06", "Font 07", "Font 08", "Font 09",
        "Font 10", "Font 11", "Font 12", "Font 13", "Font 14", "Font 15", "Font 16", "Font 17", "Font 18", "Font 19",
        "Font 20", "Font 21", "Font 22", "Font 23", "Font 24", "Font 25", "Font 26", "Font 27", "Font 28", "Font 29",
        "Font 30", "Font 31", "Font 32", "Font 33", "Font 34", "Font 35", "Font 36", "Font 37", "Font 38", "Font 39",
    ];
    let (owner, cx) = open_window(cx, vec!["Font 35"], Some(0), false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let fonts = owner.read(cx).fonts.clone();
        fonts.update(cx, |fonts, cx| fonts.set_options(self::fonts(&MANY), window, cx));
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let window_bottom = window.bounds().size.height;
        let chosen = window.try_find("Font 35").expect("the choice is drawn");
        assert!(chosen.bounds().bottom() <= window_bottom, "in view");
        assert!(window.try_find("Font 00").is_none(), "the list scrolled to it");
    });
    assert_eq!(cursor(&owner, cx), Some(IndexPath::default().row(35)));
}

#[gpui_kit::test]
fn a_select_made_loaded_asks_for_nothing_until_a_reload(cx: &mut TestAppContext) {
    let (owner, cx) = open_loaded_window(cx);
    let fonts = cx.update(|_, cx| owner.read(cx).fonts.clone());
    assert!(!cx.update(|_, cx| fonts.read(cx).is_loading()), "loaded from the start");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(heard(&owner, cx), [LazySelectEvent::Opened], "opened: nothing asked");
    assert!(!loading_shown(cx), "no loading row");
    assert_eq!(options(cx), ALL.len());
    assert_eq!(
        cursor(&owner, cx),
        Some(IndexPath::default().row(ALL.len() - 1)),
        "the arrows on the choice"
    );

    cx.update(|_, cx| fonts.update(cx, |fonts, cx| fonts.reload(cx)));
    assert_eq!(heard(&owner, cx)[1..], [LazySelectEvent::Load], "a reload asks, open");
    assert!(loading_shown(cx), "the loading row over the options it has");
}

#[gpui_kit::test]
fn a_select_made_loaded_and_reloaded_while_closed_asks_as_it_opens(cx: &mut TestAppContext) {
    let (owner, cx) = open_loaded_window(cx);
    let fonts = cx.update(|_, cx| owner.read(cx).fonts.clone());
    cx.update(|_, cx| fonts.update(cx, |fonts, cx| fonts.reload(cx)));
    assert!(
        heard(&owner, cx).is_empty(),
        "closed, the reload waits for the next opening"
    );
    assert!(cx.update(|_, cx| fonts.read(cx).is_loading()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        heard(&owner, cx),
        [LazySelectEvent::Opened, LazySelectEvent::Load],
        "as one made with `new` does"
    );
    assert!(loading_shown(cx), "the loading row over the options it has");
}

/// The bounds of the first row of the list the select opened, its loading row's: the list's
/// width, inside the popup's padding.
fn popup(cx: &mut VisualTestContext) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(("lazy-heading", 0_usize)).bounds()
    })
}

#[gpui_kit::test]
#[expect(
    clippy::disallowed_methods,
    reason = "a test's text sizes and rounding, not sizes drawn"
)]
fn a_narrow_triggers_popup_can_be_wider_still_at_its_trigger(cx: &mut TestAppContext) {
    let (owner, cx) = open_window(cx, vec!["JetBrains Mono"], Some(0), false);
    cx.update(|_, cx| owner.update(cx, |owner, _| owner.widths = (Width::RowBrief, None)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let trigger = cx.update(|window, _| window.find("font").bounds());
    let narrow = popup(cx);
    assert!(
        narrow.size.width <= trigger.size.width,
        "by default as wide as its trigger: {narrow:?} under {trigger:?}"
    );
    let note = cx.update(|window, _| window.find("loading").bounds());
    assert!(
        note.right() <= narrow.right(),
        "its loading row is cut to it, as its options are, never past its edge: {note:?}"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    cx.update(|_, cx| owner.update(cx, |owner, _| owner.widths = (Width::RowBrief, Some(Width::Sidebar))));
    for size in [12., 14., 18.] {
        cx.update(|window, cx| {
            gargouille_ui::theme::set_text_size(gpui_kit::px(size), cx);
            window.render_frame(cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let trigger = cx.update(|window, _| window.find("font").bounds());
        let wide = popup(cx);
        let sidebar = cx.update(|window, _| Width::Sidebar.rems().to_pixels(window.rem_size()));
        // The popup is the width asked; its rows, inside its padding, a little less.
        let inset = wide.left() - trigger.left();
        assert!(
            wide.size.width > trigger.size.width && (sidebar - wide.size.width - inset * 2.).abs() < gpui_kit::px(1.),
            "at {size} px, as wide as asked: {wide:?} beside {trigger:?}"
        );
        let note = cx.update(|window, _| window.find("loading").bounds());
        assert!(
            note.right() <= wide.right(),
            "at {size} px, the loading row fits: {note:?}"
        );
        assert!(wide.top() >= trigger.bottom(), "under its trigger");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}
