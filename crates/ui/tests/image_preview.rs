//! Images previewed over a window: stepped through by the keys, the buttons and the thumbnails,
//! zoomed and dragged within their room, closed with the focus back where it was.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gargouille_ui::test_support::press;
use gargouille_ui::{Button, ImageLoad, ImagePreviewLabels, PreviewImage, open_image_preview};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Bounds, Context, ElementId, FocusHandle, Modifiers, MouseButton, Pixels, Point, RenderImage, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, Window, div, point, size,
};

/// 1280 × 800.
const SHOT: &[u8] = include_bytes!("../src/stories/data/preview/provider-menu-signed-in-dark.png");

/// What the preview's owner was asked: "copy 1", "ask 2".
type Asked = Rc<RefCell<Vec<String>>>;

/// The images whose pixels were asked for, and how wide.
type Pixeled = Rc<RefCell<Vec<(usize, i32)>>>;

/// A page with a button that opens the preview.
struct Page {
    open: FocusHandle,
    images: Vec<ImageLoad>,
    at: usize,
    asked: Asked,
    /// The images whose load was asked for.
    drawn: Rc<RefCell<Vec<usize>>>,
    /// The images whose pixels were asked for, and how wide.
    pixels: Pixeled,
    shot: Arc<RenderImage>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (images, at, asked, drawn) = (self.images.clone(), self.at, self.asked.clone(), self.drawn.clone());
        let (pixels, shot) = (self.pixels.clone(), self.shot.clone());
        div().size_full().child(
            Button::new("open", "Open")
                .track_focus(&self.open)
                .on_click(move |_, window, cx| {
                    let images = images
                        .iter()
                        .enumerate()
                        .map(|(index, load)| {
                            let (load, drawn) = (load.clone(), drawn.clone());
                            let says = |what: &'static str| {
                                let asked = asked.clone();
                                move |_: &mut Window, _: &mut gpui_kit::App| {
                                    asked.borrow_mut().push(format!("{what} {index}"));
                                }
                            };
                            let (pixels, shot) = (pixels.clone(), shot.clone());
                            PreviewImage::new(
                                format!("shot {index}"),
                                move |_, _| {
                                    drawn.borrow_mut().push(index);
                                    load.clone()
                                },
                                move |size, _, _| {
                                    pixels.borrow_mut().push((index, size.width.into()));
                                    Some(shot.clone())
                                },
                            )
                            .on_ask(says("ask"))
                            .on_copy(says("copy"))
                            .on_save(says("save"))
                            .on_browser(says("browser"))
                        })
                        .collect();
                    open_image_preview(window, cx, images, at, labels());
                }),
        )
    }
}

fn labels() -> ImagePreviewLabels {
    ImagePreviewLabels {
        zoom: Rc::new(|percent| format!("{percent}%").into()),
        zoom_out: "Zoom out".into(),
        zoom_in: "Zoom in".into(),
        actual_size: "Actual size".into(),
        fit: "Fit".into(),
        place: Rc::new(|at, of| format!("{at} of {of}").into()),
        previous: "Previous image".into(),
        next: "Next image".into(),
        images: "Images".into(),
        copy: "Copy the image".into(),
        save: "Save as…".into(),
        browser: "Open in browser".into(),
        close: "Close".into(),
        load: "Load image".into(),
    }
}

/// Here, as large as the screenshot.
fn ready() -> ImageLoad {
    ImageLoad::Ready(size(1280.into(), 800.into()))
}

/// The screenshot, decoded.
fn shot(cx: &mut TestAppContext) -> Arc<RenderImage> {
    cx.update(|cx| {
        gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, SHOT.to_vec())
            .to_image_data(cx.svg_renderer())
            .expect("a PNG")
    })
}

/// What a test looks at beside the window.
struct Seen {
    asked: Asked,
    drawn: Rc<RefCell<Vec<usize>>>,
    pixels: Pixeled,
}

/// The preview of `images` open on the one `at`, from the keyboard on the page's button.
fn open(images: Vec<ImageLoad>, at: usize, cx: &mut TestAppContext) -> (Seen, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let seen = Seen {
        asked: Rc::default(),
        drawn: Rc::default(),
        pixels: Rc::default(),
    };
    let shot = shot(cx);
    let (asked, drawn, pixels) = (seen.asked.clone(), seen.drawn.clone(), seen.pixels.clone());
    let button = Rc::new(Cell::new(None));
    let focus = button.clone();
    let window = cx.add_window(move |window, cx| {
        let view = cx.new(|cx| {
            let open = cx.focus_handle();
            focus.set(Some(open.clone()));
            Page {
                open,
                images,
                at,
                asked,
                drawn,
                pixels,
                shot,
            }
        });
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    settle(cx);
    let button: FocusHandle = button.take().expect("the page");
    cx.update(|window, cx| window.focus(&button, cx));
    press(cx, "enter");
    settle(cx);
    assert!(drawn_at(cx, "image-preview").is_some(), "the preview is open");
    (seen, cx)
}

/// `count` screenshots, the preview open on the one `at`.
fn shots(count: usize, at: usize, cx: &mut TestAppContext) -> (Seen, &mut VisualTestContext) {
    open(vec![ready(); count], at, cx)
}

/// Draws what changed, and lets the dialog's transitions end.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
        });
    }
    cx.run_until_parked();
}

fn drawn_at(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<Bounds<Pixels>> {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|element| element.bounds())
    })
}

fn image_at(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    drawn_at(cx, "image-preview-image").expect("the image is drawn")
}

fn stage(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    drawn_at(cx, "image-preview-stage").expect("the preview is open")
}

/// What the preview says it shows.
fn caption(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find("image-preview-caption")
            .label()
            .expect("a caption")
            .to_string()
    })
}

/// Whether the drawn element `id` has the focus.
fn focused(cx: &mut VisualTestContext, id: &'static str) -> bool {
    let id = ElementId::from(id);
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .iter()
            .any(|element| element.focused() == Some(true) && element.path().last() == Some(&id))
    })
}

fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let at = drawn_at(cx, id).expect("drawn").center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

fn near(a: Pixels, b: Pixels) -> bool {
    f32::from(a - b).abs() < 1.5
}

#[gpui_kit::test]
fn the_keys_step_through_the_images_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (_, cx) = shots(3, 1, cx);
    assert!(caption(cx).starts_with("shot 1, 2 of 3"), "{}", caption(cx));
    press(cx, "right");
    assert!(caption(cx).starts_with("shot 2, 3 of 3"));
    press(cx, "right");
    assert!(caption(cx).starts_with("shot 2"), "no wrapping around");
    press(cx, "home");
    assert!(caption(cx).starts_with("shot 0, 1 of 3"));
    press(cx, "left");
    assert!(caption(cx).starts_with("shot 0"));
    press(cx, "end");
    assert!(caption(cx).starts_with("shot 2"));
}

#[gpui_kit::test]
fn the_buttons_and_the_thumbnails_show_another_image(cx: &mut TestAppContext) {
    let (_, cx) = shots(3, 0, cx);
    click(cx, "image-preview-next");
    assert!(caption(cx).starts_with("shot 1"));
    click(cx, ("image-preview-thumbnail", 2_usize));
    assert!(caption(cx).starts_with("shot 2"));
    click(cx, "image-preview-next");
    assert!(caption(cx).starts_with("shot 2"), "the last one's button does nothing");
    click(cx, "image-preview-previous");
    assert!(caption(cx).starts_with("shot 1"));
}

#[gpui_kit::test]
fn a_button_that_reaches_the_end_leaves_the_keys_working(cx: &mut TestAppContext) {
    let (_, cx) = shots(2, 0, cx);
    for _ in 0..12 {
        if focused(cx, "image-preview-next") {
            break;
        }
        press(cx, "tab");
    }
    assert!(focused(cx, "image-preview-next"), "Tab reaches it");
    press(cx, "enter");
    settle(cx);
    assert!(
        caption(cx).starts_with("shot 1"),
        "Enter presses it, and closes nothing"
    );
    press(cx, "left");
    assert!(caption(cx).starts_with("shot 0"), "disabled, it doesn't keep the focus");
}

#[gpui_kit::test]
fn an_image_alone_has_no_thumbnails_and_no_side_buttons(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    assert!(drawn_at(cx, "image-preview-thumbnails").is_none());
    assert!(drawn_at(cx, "image-preview-next").is_none());
    assert_eq!(caption(cx), "shot 0, 1280 × 800");
}

#[gpui_kit::test]
fn an_image_opens_fitted_clear_of_the_thumbnails(cx: &mut TestAppContext) {
    let (_, cx) = shots(12, 0, cx);
    let (image, stage) = (image_at(cx), stage(cx));
    let thumbnails = drawn_at(cx, "image-preview-thumbnails").expect("the thumbnails");
    assert!(
        image.left() >= stage.left() && image.right() <= stage.right(),
        "{image:?} in {stage:?}"
    );
    assert!(image.top() >= stage.top() && image.bottom() <= thumbnails.top());
    assert!(
        (image.size.width / image.size.height - 1.6).abs() < 0.01,
        "its aspect is kept"
    );
}

#[gpui_kit::test]
fn the_zoom_keys_and_buttons_go_between_fitted_and_larger(cx: &mut TestAppContext) {
    let (_, cx) = shots(2, 0, cx);
    let fitted = image_at(cx);
    press(cx, "+");
    assert!(image_at(cx).size.width > fitted.size.width);
    press(cx, "-");
    assert_eq!(image_at(cx), fitted, "back to fitted, no smaller");
    press(cx, "-");
    assert_eq!(image_at(cx), fitted);
    click(cx, "image-preview-zoom");
    let actual = image_at(cx).size.width;
    click(cx, "image-preview-zoom-in");
    assert!(near(image_at(cx).size.width, actual * 1.25), "the stop after 100%");
    press(cx, "0");
    assert_eq!(image_at(cx), fitted);
}

#[gpui_kit::test]
fn another_image_opens_fitted(cx: &mut TestAppContext) {
    let (_, cx) = shots(2, 0, cx);
    let fitted = image_at(cx);
    press(cx, "+");
    press(cx, "right");
    assert_eq!(image_at(cx), fitted);
}

#[gpui_kit::test]
fn the_wheel_zooms_around_the_pointer_with_the_secondary_key_and_moves_without(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    let before = image_at(cx);
    // A quarter into the image.
    let pointer = before.origin + point(before.size.width / 4., before.size.height / 4.);
    let modifiers = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let wheel = |position: Point<Pixels>, lines: f32, modifiers| ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., lines)),
        modifiers,
        ..ScrollEvent::default()
    };
    cx.simulate_event(wheel(pointer, 12., modifiers));
    let after = image_at(cx);
    assert!(after.size.width > before.size.width * 1.5, "{after:?}");
    let share = (pointer.x - after.left()) / after.size.width;
    assert!(
        (share - 0.25).abs() < 0.02,
        "what was under the pointer still is: {share}"
    );
    cx.simulate_event(wheel(pointer, -2., Modifiers::none()));
    let moved = image_at(cx);
    assert!(moved.top() < after.top(), "scrolled down");
    assert_eq!(moved.size, after.size);
}

#[gpui_kit::test]
fn a_larger_image_is_dragged_and_never_leaves_its_room(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    for _ in 0..6 {
        press(cx, "+");
    }
    let (before, stage) = (image_at(cx), stage(cx));
    let from = stage.center();
    let far = point(stage.size.width / 3., stage.size.height / 3.);
    let drag = |cx: &mut VisualTestContext, by: Point<Pixels>| {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(from + by, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(from + by, MouseButton::Left, Modifiers::none());
        settle(cx);
    };
    drag(cx, far);
    let after = image_at(cx);
    assert!(near(after.left() - before.left(), far.x), "{before:?} to {after:?}");
    for _ in 0..20 {
        drag(cx, far);
    }
    let end = image_at(cx);
    assert!(
        end.left() <= stage.left() + stage.size.width / 20.,
        "{end:?} over {stage:?}"
    );
    assert!(end.top() <= stage.top() + stage.size.height / 10.);
    assert!(drawn_at(cx, "image-preview").is_some(), "a drag is no click beside");
    press(cx, "shift-right");
    assert!(image_at(cx).left() < end.left(), "Shift and the arrows move it too");
    assert_eq!(caption(cx), "shot 0, 1280 × 800");
}

#[gpui_kit::test]
fn a_double_click_goes_between_fitted_and_larger(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    let fitted = image_at(cx);
    let double = |cx: &mut VisualTestContext| {
        let position = image_at(cx).center();
        for click_count in [1, 2] {
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count,
                ..gpui_kit::MouseDownEvent::default()
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count,
                ..gpui_kit::MouseUpEvent::default()
            });
        }
        settle(cx);
    };
    double(cx);
    assert!(image_at(cx).size.width > fitted.size.width);
    double(cx);
    assert_eq!(image_at(cx), fitted);
}

#[gpui_kit::test]
fn escape_closes_it_and_the_focus_goes_back(cx: &mut TestAppContext) {
    let (_, cx) = shots(2, 0, cx);
    assert!(focused(cx, "image-preview"), "the keys work at once");
    press(cx, "escape");
    settle(cx);
    assert!(drawn_at(cx, "image-preview").is_none());
    assert!(focused(cx, "open"));
}

#[gpui_kit::test]
fn a_click_beside_the_image_closes_it_and_one_on_it_does_not(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    click(cx, "image-preview-image");
    assert!(drawn_at(cx, "image-preview").is_some());
    let (image, stage) = (image_at(cx), stage(cx));
    let beside = if image.left() - stage.left() > image.top() - stage.top() {
        point((stage.left() + image.left()) / 2., stage.center().y)
    } else {
        point(stage.center().x, (stage.top() + image.top()) / 2.)
    };
    cx.simulate_click(beside, Modifiers::none());
    settle(cx);
    assert!(drawn_at(cx, "image-preview").is_none());
    assert!(focused(cx, "open"));
}

#[gpui_kit::test]
fn enter_presses_the_focused_button_and_closes_nothing(cx: &mut TestAppContext) {
    let (seen, cx) = shots(1, 0, cx);
    press(cx, "enter");
    assert!(
        drawn_at(cx, "image-preview").is_some(),
        "Enter on the image does nothing"
    );
    for _ in 0..12 {
        if focused(cx, "image-preview-copy") {
            break;
        }
        press(cx, "tab");
    }
    press(cx, "enter");
    settle(cx);
    assert_eq!(*seen.asked.borrow(), ["copy 0"], "once");
    assert!(drawn_at(cx, "image-preview").is_some());
}

#[gpui_kit::test]
fn an_image_on_another_site_is_read_only_when_asked(cx: &mut TestAppContext) {
    let waiting = ImageLoad::Waiting("On another site".into());
    let (seen, cx) = open(vec![ready(), waiting, ready()], 0, cx);
    press(cx, "right");
    assert!(drawn_at(cx, "image-preview-copy").is_none(), "nothing to copy yet");
    press(cx, "right");
    press(cx, "left");
    assert!(seen.asked.borrow().is_empty(), "stepping past it asks nothing");
    click(cx, "image-preview-load");
    assert_eq!(*seen.asked.borrow(), ["ask 1"]);
}

#[gpui_kit::test]
fn an_image_that_failed_still_opens_in_the_browser(cx: &mut TestAppContext) {
    let (seen, cx) = open(vec![ImageLoad::Failed("Too large to show".into())], 0, cx);
    assert!(drawn_at(cx, "image-preview-zoom-in").is_none(), "nothing to zoom");
    click(cx, "image-preview-failed-browser");
    assert_eq!(*seen.asked.borrow(), ["browser 0"]);
}

#[gpui_kit::test]
fn only_the_thumbnails_in_sight_ask_for_their_image(cx: &mut TestAppContext) {
    let (seen, cx) = shots(200, 100, cx);
    seen.drawn.borrow_mut().clear();
    settle(cx);
    let drawn = seen.drawn.borrow().clone();
    assert!(drawn.contains(&100) && drawn.contains(&98) && drawn.contains(&102));
    assert!(!drawn.contains(&0) && !drawn.contains(&199), "{drawn:?}");
    assert!(is_at_the_middle(100, cx));
}

/// Whether the thumbnail `index` is at the strip's middle.
fn is_at_the_middle(index: usize, cx: &mut VisualTestContext) -> bool {
    let strip = drawn_at(cx, "image-preview-thumbnails").expect("the strip");
    let shown = drawn_at(cx, ("image-preview-thumbnail", index)).expect("the one shown");
    near(shown.center().x, strip.center().x)
}

#[gpui_kit::test]
fn the_preview_follows_the_window(cx: &mut TestAppContext) {
    let (_, cx) = shots(200, 100, cx);
    for _ in 0..3 {
        press(cx, "right");
    }
    settle(cx);
    assert!(is_at_the_middle(103, cx), "the strip follows the image shown");
    let before = stage(cx);
    let window = cx.update(|window, _| window.viewport_size());
    cx.simulate_resize(window.map(|side| side / 2.));
    settle(cx);
    let after = stage(cx);
    assert!(after.size.width < before.size.width * 0.55, "{before:?} to {after:?}");
    let image = image_at(cx);
    assert!(
        image.left() >= after.left() && image.right() <= after.right(),
        "fitted again"
    );
    assert!(is_at_the_middle(103, cx), "a narrower strip is centred again");
}

#[gpui_kit::test]
fn a_zoomed_image_the_window_grows_to_fit_is_fitted(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    let window = cx.update(|window, _| window.viewport_size());
    let resize = |cx: &mut VisualTestContext, by: f32| {
        cx.simulate_resize(window.map(|side| side * by));
        settle(cx);
    };
    resize(cx, 0.5);
    let fitted = image_at(cx);
    press(cx, "+");
    assert!(image_at(cx).size.width > fitted.size.width);
    resize(cx, 2.);
    // Fitted for good, not only for as long as the window is large.
    resize(cx, 0.5);
    assert_eq!(image_at(cx), fitted);
}

#[gpui_kit::test]
fn the_image_shown_is_asked_for_once_a_frame(cx: &mut TestAppContext) {
    let (seen, cx) = shots(3, 1, cx);
    seen.drawn.borrow_mut().clear();
    cx.update(|window, cx| {
        window.refresh();
        window.render_frame(cx);
    });
    let drawn = seen.drawn.borrow().clone();
    let times = |index| drawn.iter().filter(|drawn| **drawn == index).count();
    assert_eq!(times(1), times(0), "the one shown and its thumbnail: {drawn:?}");
}

#[gpui_kit::test]
fn pixels_are_asked_for_the_size_an_image_is_drawn_at(cx: &mut TestAppContext) {
    let (seen, cx) = shots(3, 1, cx);
    // The widest asked for of the image `index` in a frame drawn now, in the window's pixels.
    let widest = |index: usize, cx: &mut VisualTestContext| {
        seen.pixels.borrow_mut().clear();
        let scale = cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
            window.scale_factor()
        });
        let asked = seen.pixels.borrow();
        let widest = asked
            .iter()
            .filter(|(of, _)| *of == index)
            .map(|(_, width)| *width)
            .max();
        #[expect(clippy::cast_precision_loss, reason = "a width on a screen")]
        widest.map(|width| width as f32 / scale)
    };
    let fitted = f32::from(image_at(cx).size.width);
    let asked = widest(1, cx).expect("the image shown");
    assert!((asked - fitted).abs() < 2., "{asked} for {fitted}");
    assert!(widest(0, cx).expect("a thumbnail") < 60., "a thumbnail asks for little");
    press(cx, "+");
    let zoomed = f32::from(image_at(cx).size.width);
    let asked = widest(1, cx).expect("the image shown");
    assert!(zoomed > fitted && (asked - zoomed).abs() < 2., "{asked} for {zoomed}");
}

#[gpui_kit::test]
fn an_image_that_failed_says_why(cx: &mut TestAppContext) {
    let (_, cx) = open(vec![ImageLoad::Failed("Too large to show".into())], 0, cx);
    let said: Vec<String> = cx.update(|window, cx| {
        window.render_frame(cx);
        gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect()
    });
    assert!(said.iter().any(|text| text == "Too large to show"), "{said:?}");
}

#[gpui_kit::test]
fn over_a_dialog_it_dims_it(cx: &mut TestAppContext) {
    let (_, cx) = shots(1, 0, cx);
    assert!(drawn_at(cx, "dialog-dim").is_none(), "alone, it dims nothing more");
    press(cx, "escape");
    settle(cx);
    let shot = shot(cx);
    cx.update(|window, cx| {
        gargouille_ui::open_dialog(window, cx, |_, _| gargouille_ui::Dialog::new("Under it"));
        let image = PreviewImage::new("over", |_, _| ready(), move |_, _, _| Some(shot.clone()));
        open_image_preview(window, cx, vec![image], 0, labels());
    });
    settle(cx);
    assert!(drawn_at(cx, "dialog-dim").is_some(), "the dialog under it is dimmed");
}
