//! The part of a page a search found, in a window: brought into view from the page's first frame,
//! once, whatever it is, the page then the user's to scroll.

use gargouille_ui::tokens::{Space, Width};
use gargouille_ui::{Found, FoundPage, FoundState, Item, ItemGroup, ItemVariant, theme};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, Entity, Pixels, Role, ScrollDelta, ScrollEvent, TestAppContext, TestSupportExt as _, VisualTestContext,
    Window, div, point, px,
};

/// How many rows the page has: far more than show.
const ROWS: usize = 60;

/// A page of rows on a surface, then a box; `shown` false, nothing.
struct View {
    found: Entity<FoundState>,
    shown: bool,
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = (0..ROWS).fold(ItemGroup::new("rows", "Rows"), |rows, at| {
            let id = format!("row-{at}");
            rows.item(
                Item::new(gpui_kit::ElementId::Name(id.clone().into()))
                    .title(format!("Row {at}"))
                    .found(&self.found, id),
            )
        });
        let page = FoundPage::new("page", "Page", &self.found)
            .w(Width::Dialog)
            .h(Width::Side)
            .child(Item::new("surface").variant(ItemVariant::Muted).header(rows))
            .child(Found::new(&self.found, "box").child(div().id("box").test_support().h(Space::Xxl).flex_shrink_0()));
        // Lower than the window's top, so a place in the page is not one in the window.
        div().pt(Space::Xxl).children(self.shown.then_some(page))
    }
}

fn open(cx: &mut TestAppContext, shown: bool) -> (Entity<View>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::set_mode(ThemeMode::Light, cx);
    });
    cx.add_window_view(|_, cx| View {
        found: cx.new(|_| FoundState::new()),
        shown,
    })
}

/// Finds `key` (nothing with `None`), showing the page, and draws one frame.
fn find(cx: &mut VisualTestContext, view: &Entity<View>, key: Option<&'static str>) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.shown = true;
            view.found.update(cx, |found, cx| match key {
                Some(key) => found.show(key, cx),
                None => found.clear(cx),
            });
            cx.notify();
        });
        window.render_frame(cx);
    });
}

/// Where `id` is drawn from the page's top, as the last frame drew it, and whether it shows whole.
fn place(cx: &mut VisualTestContext, id: &'static str) -> (Pixels, bool) {
    cx.update(|window, _| {
        let (page, part) = (window.find("page").bounds(), window.find(id).bounds());
        (
            part.top() - page.top(),
            part.top() >= page.top() && part.bottom() <= page.bottom(),
        )
    })
}

fn redraw(cx: &mut VisualTestContext, view: &Entity<View>) {
    cx.update(|window, cx| {
        view.update(cx, |_, cx| cx.notify());
        window.render_frame(cx);
    });
    cx.run_until_parked();
}

fn wheel(cx: &mut VisualTestContext, by: f32) {
    let position = cx.update(|window, _| window.find("page").bounds().center());
    #[expect(clippy::disallowed_methods, reason = "how far a wheel turns, not a size drawn")]
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn it_shows_in_the_first_frame_of_its_page(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, false);
    find(cx, &view, Some("row-40"));
    let (top, whole) = place(cx, "row-40");
    assert!(whole, "drawn at {top:?} at once");
    redraw(cx, &view);
    assert_eq!(place(cx, "row-40").0, top, "and it stays there");
}

#[gpui_kit::test]
fn it_is_brought_into_view_once_then_the_user_scrolls(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, true);
    find(cx, &view, Some("row-40"));
    assert!(place(cx, "row-40").1);
    wheel(cx, 5000.);
    assert_eq!(place(cx, "row-0").0, place(cx, "surface").0 + place_in_surface(cx));
    assert!(place(cx, "row-0").1, "scrolled to the top");
    redraw(cx, &view);
    find(cx, &view, Some("row-40"));
    assert!(place(cx, "row-0").1, "the same found again, redrawn: left where it is");

    find(cx, &view, Some("row-20"));
    assert!(place(cx, "row-20").1, "another: brought into view");
    let before = place(cx, "row-20").0;
    find(cx, &view, Some("row-19"));
    assert!(place(cx, "row-19").1);
    assert_eq!(place(cx, "row-20").0, before, "in view already: nothing moves");
    find(cx, &view, None);
    assert_eq!(place(cx, "row-20").0, before, "nothing found: nothing moves");
    find(cx, &view, Some("row-2"));
    assert!(place(cx, "row-2").1, "back up");
}

/// How far the first row is from the surface's top.
fn place_in_surface(cx: &mut VisualTestContext) -> Pixels {
    cx.update(|window, _| window.find("row-0").bounds().top() - window.find("surface").bounds().top())
}

#[gpui_kit::test]
fn anything_can_be_found_and_nothing_moves_for_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, true);
    cx.update(|window, cx| window.render_frame(cx));
    let size = |cx: &mut VisualTestContext| cx.update(|window, _| window.find("box").bounds().size);
    let before = size(cx);
    find(cx, &view, Some("box"));
    assert!(place(cx, "box").1, "at the page's end");
    assert_eq!(size(cx), before);
    find(cx, &view, Some("row-3"));
    cx.update(|window, _| {
        let page = window.find("page");
        assert_eq!((page.role(), page.label()), (Some(Role::Region), Some("Page")));
        assert_eq!(window.find("row-3").selected(), Some(false), "found is not selected");
    });
}

/// A page shorter than what it holds, given straight to it.
struct Short;

impl Render for Short {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let found = window.use_keyed_state("found", cx, |_, _| FoundState::new());
        let part = |id: &'static str| {
            div()
                .id(id)
                .test_support()
                .overflow_hidden()
                .child(div().h(Width::Sidebar))
        };
        FoundPage::new("page", "Page", &found)
            .w(Width::Dialog)
            .h(Width::Side)
            .p(Space::Sm)
            .gap(Space::Lg)
            .children([part("first"), part("second"), part("third")])
    }
}

#[gpui_kit::test]
fn what_it_holds_keeps_its_height_in_a_short_page(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Short);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let rem = window.rem_size();
        let (tall, gap) = (Width::Sidebar.rems().to_pixels(rem), Space::Lg.rems().to_pixels(rem));
        let [first, second, third] = ["first", "second", "third"].map(|id| window.find(id).bounds());
        // To the pixel they are drawn at.
        let near = |a: Pixels, b: Pixels| (a - b).abs() < Pixels::from(1.);
        for part in [first, second, third] {
            assert!(near(part.size.height, tall), "{part:?}");
        }
        assert!(near(second.top() - first.bottom(), gap) && near(third.top() - second.bottom(), gap));
    });
}
