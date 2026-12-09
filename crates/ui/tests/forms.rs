//! Forms as assistive technology reads them, and as they lay out.

use gargouille_ui::tokens::Width;
use gargouille_ui::{Field, FieldRow, FormSection, Label};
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
