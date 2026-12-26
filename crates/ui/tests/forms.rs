//! Forms as assistive technology reads them, and as they lay out.

use gargouille_ui::tokens::Width;
use gargouille_ui::{Field, FieldRow, FormSection, Label, RadioGroup};
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, VisualTestContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

struct Section;

impl Render for Section {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        FormSection::new("account", "Account")
            .child(Label::new("Signed in as octocat").id("who"))
            .child(gargouille_ui::Switch::new("login", "Start at login").label_hidden(true))
    }
}

#[gpui_kit::test]
fn a_section_is_a_group_named_by_its_label(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Section);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let section = window.find("account");
        assert_eq!(section.role(), Some(Role::Group));
        assert_eq!(section.label(), Some("Account"));
        assert_eq!(window.find_all_by_role(Role::Group).len(), 1);
        assert_eq!(
            window.find_all_by_label("Start at login").len(),
            1,
            "a switch whose label is hidden is still named, once"
        );
    });
}

/// Two fields on a row `width` wide.
struct Row {
    width: Width,
}

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(self.width).child(
            FieldRow::new("board")
                .field(Field::new("owner", "Project owner").error(Some("Required".into())))
                .field_share(Field::new("number", "Number").description("From the address."), 2.),
        )
    }
}

fn bounds(cx: &mut VisualTestContext, id: &'static str) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

#[gpui_kit::test]
fn fields_share_a_wide_row_by_their_shares(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row { width: Width::Dialog });
    let (owner, number) = (bounds(cx, "owner"), bounds(cx, "number"));
    assert_eq!(owner.origin.y, number.origin.y, "side by side");
    assert!(owner.origin.x < number.origin.x);
    let ratio = number.size.width / owner.size.width;
    assert!((ratio - 2.).abs() < 0.05, "a share of 2 is twice as wide: {ratio}");
    cx.update(|window, _| {
        assert!(
            window
                .find((gpui_kit::ElementId::from("owner"), "error"))
                .bounds()
                .size
                .width
                > gpui_kit::Pixels::ZERO,
            "each keeps its error"
        );
        assert!(
            window
                .find((gpui_kit::ElementId::from("number"), "description"))
                .bounds()
                .size
                .width
                > gpui_kit::Pixels::ZERO,
            "and its description"
        );
    });
}

#[gpui_kit::test]
fn fields_wrap_on_a_narrow_row(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row { width: Width::Sidebar });
    let (owner, number) = (bounds(cx, "owner"), bounds(cx, "number"));
    assert!(number.origin.y > owner.origin.y, "one under the other");
}

/// A field whose share is zero, and one whose share is infinite, beside a plain one.
struct Odd;

impl Render for Odd {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(Width::Page).child(
            FieldRow::new("odd")
                .field_share(Field::new("zero", "Zero"), 0.)
                .field_share(Field::new("infinite", "Infinite"), f32::INFINITY)
                .field(Field::new("plain", "Plain")),
        )
    }
}

#[gpui_kit::test]
fn a_share_that_is_not_a_positive_number_counts_as_one(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Odd);
    let widths = ["zero", "infinite", "plain"].map(|id| bounds(cx, id).size.width);
    assert!(
        widths.iter().all(|width| *width > gpui_kit::Pixels::ZERO),
        "every field shows: {widths:?}"
    );
    assert_eq!(widths[0], widths[2], "zero counts as one");
    assert_eq!(widths[1], widths[2], "infinity counts as one");
}

/// Where an agent works: three choices, two of them described.
struct Where {
    chosen: Option<usize>,
}

impl Render for Where {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        div().child(
            RadioGroup::new("where", "Where the agent works")
                .option_with_description("In a worktree", "A checkout of its own, beside the clone.")
                .option("In the clone")
                .option_with_description("In the folder", "Without git.")
                .selected(Some(0))
                .on_change(move |index, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.chosen = Some(*index);
                        cx.notify();
                    });
                }),
        )
    }
}

#[gpui_kit::test]
fn each_radio_has_an_id_of_its_group_and_place(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, _| Where { chosen: None });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let options: Vec<_> = ["where-0", "where-1", "where-2"]
            .into_iter()
            .map(|id| {
                let radio = window.find(id);
                (radio.role(), radio.label().map(str::to_owned), radio.checked())
            })
            .collect();
        assert_eq!(
            options,
            [
                (Some(Role::RadioButton), Some("In a worktree".to_owned()), Some(true)),
                (Some(Role::RadioButton), Some("In the clone".to_owned()), Some(false)),
                (Some(Role::RadioButton), Some("In the folder".to_owned()), Some(false)),
            ]
        );
        window.click("where-2", cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.read_entity(&view, |view, _| view.chosen), Some(2));
}

#[gpui_kit::test]
fn a_radio_says_its_description(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Where { chosen: None });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("where-0").description(),
            Some("A checkout of its own, beside the clone.")
        );
        assert_eq!(window.find("where-1").description(), None);
        let painted: Vec<String> = gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect();
        assert!(painted.iter().any(|text| text == "Without git."), "{painted:?}");
    });
}

/// Models grouped by provider, with only `gargouille_ui`'s types.
struct Models {
    state: gpui_kit::Entity<
        gargouille_ui::SelectState<gargouille_ui::SearchableVec<gargouille_ui::SelectGroup<&'static str>>>,
    >,
}

impl Render for Models {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(Width::ListPane)
            .child(gargouille_ui::Select::new("models", &self.state, "Model"))
    }
}

#[gpui_kit::test]
fn a_grouped_select_chooses_across_groups(cx: &mut TestAppContext) {
    use gargouille_ui::{IndexPath, SearchableVec, SelectGroup, SelectState};
    init(cx);
    let (models, cx) = cx.add_window_view(|window, cx| Models {
        state: cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(vec![
                    SelectGroup::new("Acme LiteLLM").items(["claude-haiku-5-5", "gpt-5.4-mini"]),
                    SelectGroup::new("Ollama").items(["qwen3", "llama4"]),
                ]),
                Some(IndexPath::default().section(1)),
                window,
                cx,
            )
            .searchable(true)
        }),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let select = window.find("models");
        assert_eq!(select.label(), Some("Model"));
        let state = models.read(cx).state.clone();
        assert_eq!(
            state.read(cx).selected_value(),
            Some(&"qwen3"),
            "the second group's first"
        );
        state.update(cx, |state, cx| state.set_selected_value(&"gpt-5.4-mini", window, cx));
        assert_eq!(
            state.read(cx).selected_index(cx),
            Some(IndexPath::new(1).section(0)),
            "a model of the first group"
        );
    });
}

/// The theme's cards, the chosen one kept by the view, as Settings keeps it; each pick counted.
struct Themes {
    chosen: Rc<Cell<usize>>,
    picks: Rc<Cell<usize>>,
}

impl Render for Themes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (chosen, picks, view) = (self.chosen.clone(), self.picks.clone(), cx.entity().downgrade());
        div().child(
            gargouille_ui::RadioCards::new("theme", "Theme")
                .card(
                    gargouille_ui::RadioCard::new("System")
                        .description("Follows the desktop")
                        .preview(gargouille_ui::ThemePreview::new(None)),
                )
                .card(gargouille_ui::RadioCard::new("Light"))
                .card(gargouille_ui::RadioCard::new("Dark"))
                .selected(Some(self.chosen.get()))
                .on_change(move |index, _, cx| {
                    chosen.set(*index);
                    picks.set(picks.get() + 1);
                    view.update(cx, |_, cx| cx.notify()).ok();
                }),
        )
    }
}

fn themes(cx: &mut TestAppContext) -> (Rc<Cell<usize>>, Rc<Cell<usize>>, &mut VisualTestContext) {
    init(cx);
    let (chosen, picks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (_, cx) = cx.add_window_view({
        let (chosen, picks) = (chosen.clone(), picks.clone());
        |_, _| Themes { chosen, picks }
    });
    cx.update(|window, cx| window.render_frame(cx));
    (chosen, picks, cx)
}

/// The card ids of the theme's group, in order.
fn card(index: usize) -> gpui_kit::ElementId {
    (gpui_kit::ElementId::from("theme"), index.to_string()).into()
}

/// Presses `key` in the window and draws the next frame.
fn press_key(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| {
        window.press(key, cx);
        window.render_frame(cx);
    });
}

/// The card with the focus, if any.
fn focused_card(cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|window, _| (0..3).find(|index| window.find(card(*index)).focused() == Some(true)))
}

#[gpui_kit::test]
fn radio_cards_are_a_named_group_of_radios(cx: &mut TestAppContext) {
    let (_, _, cx) = themes(cx);
    // The group's role, name and orientation are gpui-kit's radio group's, which the test queries
    // can't observe (a composed element): its radios are.
    cx.update(|window, _| {
        let cards: Vec<_> = (0..3)
            .map(|index| {
                let card = window.find(card(index));
                assert_eq!(card.role(), Some(Role::RadioButton));
                (card.label().map(str::to_owned), card.checked(), card.selected())
            })
            .collect();
        assert_eq!(
            cards,
            [
                (Some("System".to_owned()), Some(true), Some(true)),
                (Some("Light".to_owned()), Some(false), Some(false)),
                (Some("Dark".to_owned()), Some(false), Some(false)),
            ],
            "each card named, the chosen one checked and selected"
        );
        assert_eq!(window.find(card(0)).description(), Some("Follows the desktop"));
    });
}

#[gpui_kit::test]
fn arrows_move_and_pick_radio_cards_as_every_radio_group(cx: &mut TestAppContext) {
    let (chosen, _, cx) = themes(cx);
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
    });
    assert_eq!(focused_card(cx), Some(0), "Tab lands on the chosen card");
    press_key(cx, "right");
    assert_eq!((focused_card(cx), chosen.get()), (Some(1), 1), "Right moves and picks");
    press_key(cx, "down");
    assert_eq!((focused_card(cx), chosen.get()), (Some(2), 2), "Down too");
    press_key(cx, "right");
    assert_eq!(
        (focused_card(cx), chosen.get()),
        (Some(0), 0),
        "past the last, the first"
    );
    press_key(cx, "left");
    assert_eq!((focused_card(cx), chosen.get()), (Some(2), 2), "Left back, wrapping");
    press_key(cx, "up");
    assert_eq!((focused_card(cx), chosen.get()), (Some(1), 1), "Up too");
}

#[gpui_kit::test]
fn space_enter_and_a_click_pick_a_radio_card_once(cx: &mut TestAppContext) {
    let (chosen, picks, cx) = themes(cx);
    cx.update(|window, cx| window.click(card(2), cx));
    assert_eq!((chosen.get(), picks.get()), (2, 1), "a click picks");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(card(2), cx);
    });
    assert_eq!(picks.get(), 1, "the chosen card again: nothing");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.press("space", cx);
        window.press("enter", cx);
    });
    assert_eq!(picks.get(), 1, "Space and Enter on the chosen card: nothing");
}

#[gpui_kit::test]
fn radio_cards_are_one_tab_stop(cx: &mut TestAppContext) {
    let (_, _, cx) = themes(cx);
    let reached: Vec<Option<usize>> = (0..3)
        .map(|_| {
            cx.update(|window, cx| {
                window.focus_next(cx);
                window.render_frame(cx);
            });
            focused_card(cx)
        })
        .collect();
    assert!(
        reached.iter().all(|focused| *focused == Some(0)),
        "Tab only ever reaches the chosen card, the window's one stop: {reached:?}"
    );
}

/// Two fields sized and placed alike, the second taking Up and Down for something else.
struct Sized {
    plain: gpui_kit::Entity<gargouille_ui::InputState>,
    stepped: gpui_kit::Entity<gargouille_ui::InputState>,
}

impl Render for Sized {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let sized = |input: gargouille_ui::Input| input.w(Width::Sidebar).h(Width::Rail);
        div()
            .flex()
            .child(sized(gargouille_ui::Input::new("plain", &self.plain, "Plain")))
            .child(sized(
                gargouille_ui::Input::new("stepped", &self.stepped, "Stepped").on_down(|_, _| {}),
            ))
    }
}

#[gpui_kit::test]
fn a_field_whose_arrows_do_something_else_is_as_large_as_any(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|window, cx| Sized {
        plain: cx.new(|cx| gargouille_ui::InputState::new(window, cx)),
        stepped: cx.new(|cx| gargouille_ui::InputState::new(window, cx)),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let [plain, stepped] = ["plain", "stepped"].map(|id| window.find(id).bounds());
        assert_eq!(plain.size, stepped.size);
        // To the pixel it is drawn at.
        let width = Width::Sidebar.rems().to_pixels(window.rem_size());
        assert!(
            (plain.size.width - width).abs() < gpui_kit::Pixels::from(1.),
            "{:?}",
            plain.size
        );
        assert_eq!(plain.top(), stepped.top());
    });
}
