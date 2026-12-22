//! Images previewed over the window: one, or several stepped through.

mod zoom;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::dialog::{Confirm, Dialog as KitDialog};
use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, DevicePixels, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, Rems, RenderImage, Role, ScrollEvent,
    ScrollHandle, SharedString, Size, TestSupportExt as _, Window, canvas, div, linear_color_stop, linear_gradient,
    point, size,
};

use self::zoom::{Placed, Sizes, Zoom};
use super::layer::{close_dialog, enter_presses};
use crate::display::{CutText, pixels, side};
use crate::keyboard;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Width, content_pixels};
use crate::{Button, ButtonVariant, Icon, IconName, IconTone, ImageLoad, Label, Spinner};

type Load = Rc<dyn Fn(&mut Window, &mut App) -> ImageLoad>;
type LoadPixels = Rc<dyn Fn(Size<DevicePixels>, &mut Window, &mut App) -> Option<Arc<RenderImage>>>;
type Detail = Rc<dyn Fn(&App) -> Option<SharedString>>;
type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// How much of the window the preview takes, each way: large, the page still in sight around it.
const SHARE: f32 = 0.85;

/// How tall the thumbnails are, in pixels at the base.
const THUMBNAIL: f32 = 32.;

/// How much wider than tall a thumbnail is, whatever its image, which is cropped to it.
const THUMBNAIL_ASPECT: f32 = 1.6;

/// An image of an [`ImagePreview`]: its name, where it comes from, what can be done with it.
#[derive(Clone)]
pub struct PreviewImage {
    name: SharedString,
    detail: Option<Detail>,
    load: Load,
    pixels: LoadPixels,
    on_ask: Option<Handler>,
    on_copy: Option<Handler>,
    on_save: Option<Handler>,
    on_browser: Option<Handler>,
}

impl PreviewImage {
    /// An image named `name` (its alt text, else its file name), as `load` has it now, its pixels
    /// from `pixels` for the size it is drawn at. Both are called while drawing, for the image
    /// shown and the thumbnails in sight, and do what an [`ImageLoader`](crate::ImageLoader)'s
    /// [`image`](crate::ImageLoader::image) and [`pixels`](crate::ImageLoader::pixels) do: they
    /// never wait, and draw the view that asked again once there is more.
    pub fn new(
        name: impl Into<SharedString>,
        load: impl Fn(&mut Window, &mut App) -> ImageLoad + 'static,
        pixels: impl Fn(Size<DevicePixels>, &mut Window, &mut App) -> Option<Arc<RenderImage>> + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            detail: None,
            load: Rc::new(load),
            pixels: Rc::new(pixels),
            on_ask: None,
            on_copy: None,
            on_save: None,
            on_browser: None,
        }
    }

    /// What is said after its size in pixels, as it is known now: its weight ("113 KB"), once it
    /// is read. Asked while drawing.
    #[must_use]
    pub fn detail(mut self, detail: impl Fn(&App) -> Option<SharedString> + 'static) -> Self {
        self.detail = Some(Rc::new(detail));
        self
    }

    /// Reads it, for one its owner reads only when asked ([`ImageLoad::Waiting`]).
    #[must_use]
    pub fn on_ask(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_ask = Some(Rc::new(handler));
        self
    }

    /// Copies the image. Offered once it is here; not offered without this.
    #[must_use]
    pub fn on_copy(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(handler));
        self
    }

    /// Saves the image to a file. Offered once it is here; not offered without this.
    #[must_use]
    pub fn on_save(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_save = Some(Rc::new(handler));
        self
    }

    /// Opens the image in the browser. Offered in every state; not offered without this, as for
    /// an image with no address on the web.
    #[must_use]
    pub fn on_browser(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_browser = Some(Rc::new(handler));
        self
    }
}

impl std::fmt::Debug for PreviewImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewImage")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The words of an [`ImagePreview`], from its owner.
#[derive(Clone)]
pub struct ImagePreviewLabels {
    /// Its zoom, in percent: "68%".
    pub zoom: Rc<dyn Fn(u32) -> SharedString>,
    /// "Zoom out".
    pub zoom_out: SharedString,
    /// "Zoom in".
    pub zoom_in: SharedString,
    /// What the zoom's own button does: "Actual size".
    pub actual_size: SharedString,
    /// "Fit".
    pub fit: SharedString,
    /// Where an image is among the others, counted from 1: "4 of 12".
    pub place: Rc<dyn Fn(usize, usize) -> SharedString>,
    /// "Previous image".
    pub previous: SharedString,
    /// "Next image".
    pub next: SharedString,
    /// The name of the thumbnails: "Images".
    pub images: SharedString,
    /// "Copy the image".
    pub copy: SharedString,
    /// "Save as…".
    pub save: SharedString,
    /// "Open in browser".
    pub browser: SharedString,
    /// "Close".
    pub close: SharedString,
    /// The button that reads an image waiting to be asked for: "Load image".
    pub load: SharedString,
}

impl std::fmt::Debug for ImagePreviewLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePreviewLabels").finish_non_exhaustive()
    }
}

/// What a button or a key of the preview does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Show(usize),
    ZoomOut,
    ZoomIn,
    Fit,
    Actual,
}

/// The pointer holding the image.
#[derive(Debug, Clone, Copy)]
struct Hold {
    /// Where the pointer was last.
    from: Point<Pixels>,
    /// Whether it moved: a press that didn't is a click.
    moved: bool,
}

/// Images over the window, in a large modal: one shown, zoomed and dragged, the others of the
/// same text a step away. Opened with [`open_image_preview`].
///
/// It opens fitted, never enlarged past the image's own size. Ctrl (Cmd on macOS) and the wheel,
/// a pinch, `+` and `-` zoom; `0` fits; a double click goes between fitted and actual size.
/// Larger than its room, it is dragged, scrolled, or moved with Shift and the arrows. The arrows,
/// Home and End, the buttons at its sides or a thumbnail show another image, fitted. Escape, or a
/// click beside the image, closes it, the focus back where it was.
///
/// Follows [shadcn-svelte's dialog](https://www.shadcn-svelte.com/docs/components/dialog) and
/// [carousel](https://www.shadcn-svelte.com/docs/components/carousel).
pub struct ImagePreview {
    images: Vec<PreviewImage>,
    labels: ImagePreviewLabels,
    at: usize,
    placed: Placed,
    /// The size of the image shown, in its own pixels, once it is here.
    natural: Option<(f32, f32)>,
    hold: Option<Hold>,
    /// Where the image's room was last drawn, the thumbnails' part of it included.
    stage: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
    thumbnails: FocusHandle,
    scroll: ScrollHandle,
    /// The image, and the strip's width, its thumbnail was last brought to the middle for: again
    /// when either changes, not while the user scrolls the strip.
    centred: Option<(usize, Pixels)>,
}

impl ImagePreview {
    fn new(images: Vec<PreviewImage>, at: usize, labels: ImagePreviewLabels, cx: &mut Context<Self>) -> Self {
        Self {
            at: at.min(images.len().saturating_sub(1)),
            images,
            labels,
            placed: Placed::default(),
            natural: None,
            hold: None,
            stage: Rc::default(),
            focus: cx.focus_handle(),
            thumbnails: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            centred: None,
        }
    }

    /// For the stories: drawn at `scale` of the image's size.
    #[cfg(feature = "stories")]
    pub(crate) fn sample(
        images: Vec<PreviewImage>,
        at: usize,
        scale: Option<f32>,
        labels: ImagePreviewLabels,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut preview = Self::new(images, at, labels, cx);
        if let Some(scale) = scale {
            preview.placed.zoom = Zoom::Scale(scale);
        }
        preview
    }

    /// The preview in its modal.
    fn into_kit(preview: &Entity<Self>, dialog: KitDialog, window: &Window, cx: &App) -> KitDialog {
        let frame = frame(window);
        let preview = preview.clone();
        dialog
            .w(frame.width)
            .max_w(frame.width)
            .h(frame.height)
            .centered()
            .close_button(false)
            .p_0()
            .overflow_hidden()
            .rounded(Radius::Xl.get(cx))
            .bg(cx.surfaces().canvas)
            // Enter closes nothing: each button takes it for itself (`enter_presses`).
            .on_ok(|_, _, _| false)
            .content(move |content, _, _| content.p_0().size_full().child(preview.clone()))
    }

    /// Drawn open in place, over a dimmed backdrop: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(preview: &Entity<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        let dialog = KitDialog::new(cx);
        Self::into_kit(preview, dialog, window, cx).into_any_element()
    }

    /// How much of the image's room the thumbnails take, at its foot: a fitted image keeps clear
    /// of them, a larger one goes under them.
    fn foot(&self) -> Rems {
        if self.images.len() > 1 {
            thumbnail_height() + Space::Md.rems() + Space::Md.rems()
        } else {
            Space::Sm.rems()
        }
    }

    /// The image's size and its room, once the image is here.
    fn sizes(&self, window: &Window) -> Option<Sizes> {
        let (width, height) = self.natural?;
        let rem = window.rem_size();
        let frame = frame(window);
        let around = (Space::Xs.rems() + Space::Sm.rems()).to_pixels(rem) * 2.;
        let above = (bar_height() + Space::Sm.rems() + self.foot() + Space::Xs.rems()).to_pixels(rem);
        Some(Sizes {
            natural: size(
                content_pixels(width).to_pixels(rem),
                content_pixels(height).to_pixels(rem),
            ),
            room: size(
                (frame.width - around).max(Pixels::ZERO),
                (frame.height - above).max(Pixels::ZERO),
            ),
        })
    }

    /// Where `position` is from the centre of the image's room.
    fn offset_from_centre(&self, position: Point<Pixels>, window: &Window) -> Point<Pixels> {
        let Some(stage) = self.stage.get() else {
            return Point::default();
        };
        // The room is the stage without its padding: `Space::Sm` over it, the foot under it.
        let shift = (Space::Sm.rems().to_pixels(window.rem_size()) - self.foot().to_pixels(window.rem_size())) / 2.;
        position - stage.center() - point(Pixels::ZERO, shift)
    }

    /// Whether `position` is on the image shown.
    fn on_image(&self, position: Point<Pixels>, window: &Window) -> bool {
        let Some(sizes) = self.sizes(window) else { return false };
        let (from, drawn) = (self.offset_from_centre(position, window), sizes.drawn(self.placed.zoom));
        let from = from - self.placed.offset;
        from.x.abs() <= drawn.width / 2. && from.y.abs() <= drawn.height / 2.
    }

    /// Whether `act` would change something.
    fn can(&self, act: Act, window: &Window) -> bool {
        let sizes = self.sizes(window);
        let zoom = self.placed.zoom;
        match act {
            Act::Show(at) => at < self.images.len() && at != self.at,
            Act::ZoomOut => sizes.is_some_and(|sizes| sizes.smaller(zoom).is_some()),
            Act::ZoomIn => sizes.is_some_and(|sizes| sizes.larger(zoom).is_some()),
            Act::Fit => zoom != Zoom::Fit,
            Act::Actual => sizes.is_some_and(|sizes| !sizes.is_actual(zoom)),
        }
    }

    /// Does `act`, if it changes something.
    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(act, window) {
            return;
        }
        let sizes = self.sizes(window);
        let zoom_to = |scale: Option<f32>, placed: Placed| match (sizes, scale) {
            (Some(sizes), Some(scale)) => sizes.zoomed(placed, scale, Point::default()),
            _ => placed,
        };
        match act {
            Act::Show(at) => {
                self.at = at;
                self.placed = Placed::default();
                self.natural = None;
                self.hold = None;
            }
            Act::ZoomOut => {
                self.placed = zoom_to(sizes.and_then(|sizes| sizes.smaller(self.placed.zoom)), self.placed);
            }
            Act::ZoomIn => {
                self.placed = zoom_to(sizes.and_then(|sizes| sizes.larger(self.placed.zoom)), self.placed);
            }
            Act::Fit => self.placed = Placed::default(),
            Act::Actual => self.placed = zoom_to(Some(1.), self.placed),
        }
        cx.notify();
    }

    /// Does `act` for the button pressed. A button with nothing left to do is disabled, and a
    /// disabled one holds no focus: the preview takes it, so the keys still reach it.
    fn press(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.act(act, window, cx);
        let spent = match act {
            Act::Show(at) => at == 0 || at + 1 >= self.images.len(),
            Act::ZoomOut | Act::ZoomIn | Act::Fit | Act::Actual => !self.can(act, window),
        };
        if spent {
            window.focus(&self.focus, cx);
        }
    }

    /// Moves the image by `by`. Whether it moved.
    fn pan(&mut self, by: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(sizes) = self.sizes(window) else { return false };
        let moved = sizes.moved(self.placed, by);
        let changed = moved != self.placed;
        if changed {
            self.placed = moved;
            cx.notify();
        }
        changed
    }

    /// Zooms by `factor`, what is at `position` staying there.
    fn zoom_by(&mut self, factor: f32, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(sizes) = self.sizes(window) else { return };
        let scale = sizes.scale(self.placed.zoom) * factor;
        self.placed = sizes.zoomed(self.placed, scale, self.offset_from_centre(position, window));
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers == gpui_kit::Modifiers::shift() {
            let step = Space::Xxl.rems().to_pixels(window.rem_size()) * 2.;
            let by = match keystroke.key.as_str() {
                "left" => point(step, Pixels::ZERO),
                "right" => point(-step, Pixels::ZERO),
                "up" => point(Pixels::ZERO, step),
                "down" => point(Pixels::ZERO, -step),
                // `+` is Shift and another key on many layouts.
                "+" | "=" => {
                    cx.stop_propagation();
                    return self.act(Act::ZoomIn, window, cx);
                }
                _ => return,
            };
            cx.stop_propagation();
            self.pan(by, window, cx);
            return;
        }
        let act = if let Some(step) = keyboard::moves_across(event) {
            Act::Show(step.from(self.at, self.images.len()))
        } else if modifiers.modified() {
            return;
        } else {
            match keystroke.key.as_str() {
                "+" | "=" => Act::ZoomIn,
                "-" => Act::ZoomOut,
                "0" => Act::Fit,
                _ => return,
            }
        };
        cx.stop_propagation();
        self.act(act, window, cx);
    }

    fn on_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        cx.stop_propagation();
        if event.modifiers.secondary(cx) {
            // A notch of a wheel, three lines, is about a quarter more or less.
            let lines = delta.y / window.line_height();
            self.zoom_by((lines * 0.08).exp(), event.position, window, cx);
        } else {
            self.pan(delta, window, cx);
        }
    }

    fn on_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let on_image = self.on_image(event.position, window);
        if event.click_count == 2 && on_image {
            self.hold = None;
            if self.placed.zoom != Zoom::Fit {
                self.act(Act::Fit, window, cx);
            } else if let Some(sizes) = self.sizes(window) {
                // One that fits at its own size is doubled: there is no other size to go to.
                let scale = if sizes.is_actual(Zoom::Fit) { 2. } else { 1. };
                self.placed = sizes.zoomed(self.placed, scale, self.offset_from_centre(event.position, window));
                cx.notify();
            }
            return;
        }
        self.hold = Some(Hold {
            from: event.position,
            moved: false,
        });
        cx.notify();
    }

    fn on_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = self.hold else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.hold = None;
            cx.notify();
            return;
        }
        if event.position != hold.from {
            self.hold = Some(Hold {
                from: event.position,
                moved: true,
            });
            self.pan(event.position - hold.from, window, cx);
        }
    }

    fn on_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = self.hold.take() else { return };
        cx.notify();
        // A click beside the image closes the preview, as one beside the modal does. Not before
        // the image is here: there is nothing to be beside.
        if !hold.moved && self.natural.is_some() && !self.on_image(event.position, window) {
            close_dialog(window, cx);
        }
    }

    /// A button of the preview, doing `press`, pressed by a click, Enter or Space.
    fn button(button: Button, press: impl Fn(&mut Window, &mut App) + 'static) -> gpui_kit::Div {
        let press: Handler = Rc::new(press);
        let click = press.clone();
        enter_presses(div().flex_none(), press).child(button.on_click(move |_, window, cx| click(window, cx)))
    }

    /// A button of the bar: an icon, its name and its key in its tooltip.
    fn tool(id: &'static str, icon: IconName, label: &SharedString, key: Option<&str>) -> Button {
        let button = Button::icon(id, icon, label.clone())
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm);
        match key {
            Some(key) => button.tooltip(format!("{label} ({key})")),
            None => button,
        }
    }

    /// What the image shown is: its name, its place among the others, its size. Said again when
    /// another shows.
    fn caption(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let labels = &self.labels;
        let image = &self.images[self.at];
        let mut facts = Vec::new();
        if self.images.len() > 1 {
            facts.push((labels.place)(self.at + 1, self.images.len()).to_string());
        }
        if let Some((width, height)) = self.natural {
            facts.push(format!("{width} × {height}"));
        }
        facts.extend(image.detail.as_ref().and_then(|detail| detail(cx)).map(String::from));
        let facts = facts.join(" · ");
        let name = image.name.clone();
        let said = if facts.is_empty() {
            name.clone()
        } else {
            format!("{name}, {facts}").into()
        };
        div()
            .id("image-preview-caption")
            .test_support()
            .role(Role::Status)
            .aria_label(said)
            .flex()
            .items_center()
            .gap(Space::Sm)
            .min_w_0()
            .child(CutText::new("image-preview-name", name.clone()).label(
                move |id| Label::new(name.clone()).id(id).font_weight(FontWeight::SEMIBOLD),
                window,
                cx,
            ))
            .child(
                Label::secondary(facts)
                    .id("image-preview-facts")
                    .flex_shrink_0()
                    .whitespace_nowrap(),
            )
    }

    /// The bar over the image: what it is, then what can be done with it.
    fn bar(&self, loaded: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let labels = &self.labels;
        let image = &self.images[self.at];
        let caption = self.caption(window, cx);
        let this = cx.entity();
        let act = |button: Button, act: Act| {
            let this = this.clone();
            Self::button(button.disabled(!self.can(act, window)), move |window, cx| {
                this.update(cx, |this, cx| this.press(act, window, cx));
            })
        };
        let scale = self.sizes(window).map(|sizes| sizes.scale(self.placed.zoom));
        let group = || div().flex().items_center().gap(Space::Xs);
        let zoom = scale.map(|scale| {
            group()
                .child(act(
                    Self::tool("image-preview-zoom-out", IconName::ZoomOut, &labels.zoom_out, Some("-")),
                    Act::ZoomOut,
                ))
                .child(act(
                    Button::new("image-preview-zoom", (labels.zoom)(percent(scale)))
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .tooltip(labels.actual_size.clone()),
                    Act::Actual,
                ))
                .child(act(
                    Self::tool("image-preview-zoom-in", IconName::ZoomIn, &labels.zoom_in, Some("+")),
                    Act::ZoomIn,
                ))
                .child(act(
                    Self::tool("image-preview-fit", IconName::Scan, &labels.fit, Some("0")),
                    Act::Fit,
                ))
        });
        let offered = |id, icon, label: &SharedString, handler: &Option<Handler>| {
            handler.clone().map(|handler| {
                Self::button(Self::tool(id, icon, label, None), move |window, cx| {
                    handler(window, cx);
                })
            })
        };
        let elsewhere = group()
            .when(loaded, |group| {
                group
                    .children(offered(
                        "image-preview-copy",
                        IconName::Copy,
                        &labels.copy,
                        &image.on_copy,
                    ))
                    .children(offered(
                        "image-preview-save",
                        IconName::Download,
                        &labels.save,
                        &image.on_save,
                    ))
            })
            .children(offered(
                "image-preview-browser",
                IconName::ExternalLink,
                &labels.browser,
                &image.on_browser,
            ));
        let close = Self::button(
            Self::tool("image-preview-close", IconName::Close, &labels.close, Some("Esc")),
            close_dialog,
        );
        div()
            .flex_none()
            .h(bar_height())
            .flex()
            .items_center()
            .justify_between()
            .gap(Space::Lg)
            .pl(Space::Lg)
            .pr(Space::Sm)
            .rounded_t(Radius::Xl.get(cx))
            .bg(cx.surfaces().island)
            .child(caption)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(Space::Lg)
                    .children(zoom)
                    .child(elsewhere)
                    .child(close),
            )
    }

    /// The image shown, or what stands for it.
    fn picture(&self, load: &ImageLoad, window: &Window) -> AnyElement {
        let labels = &self.labels;
        let image = &self.images[self.at];
        let said = |label: &SharedString| Label::new(label.clone()).id("image-preview-state").muted(true);
        let state = || {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(Space::Md)
                .max_w(Width::Dialog)
        };
        match (load, self.sizes(window)) {
            (ImageLoad::Ready(_), Some(sizes)) => {
                let load = image.pixels.clone();
                let drawn = sizes.drawn(self.placed.zoom);
                div()
                    .id("image-preview-image")
                    .test_support()
                    .role(Role::Image)
                    .aria_label(image.name.clone())
                    .relative()
                    .flex_none()
                    .left(self.placed.offset.x)
                    .top(self.placed.offset.y)
                    .w(drawn.width)
                    .h(drawn.height)
                    .child(pixels("image-preview-pixels", move |size, window, cx| {
                        load(size, window, cx)
                    }))
                    .into_any_element()
            }
            (ImageLoad::Loading(words), _) => state()
                .child(Spinner::new("image-preview-loading", words.clone()))
                .child(said(words))
                .into_any_element(),
            (ImageLoad::Waiting(words), _) => state()
                .child(said(words))
                .children(image.on_ask.clone().map(|ask| {
                    Self::button(
                        Button::new("image-preview-load", labels.load.clone()).leading_icon(IconName::Download),
                        move |window, cx| ask(window, cx),
                    )
                }))
                .into_any_element(),
            // Of no size: nothing to draw.
            (ImageLoad::Ready(_), None) => state().into_any_element(),
            (ImageLoad::Failed(words), _) => state()
                .child(Icon::new(IconName::ImageOff).tone(IconTone::Muted))
                .child(said(words))
                .children(image.on_browser.clone().map(|open| {
                    Self::button(
                        Button::new("image-preview-failed-browser", labels.browser.clone())
                            .leading_icon(IconName::ExternalLink),
                        move |window, cx| open(window, cx),
                    )
                }))
                .into_any_element(),
        }
    }

    /// The button at a side of the room, showing the image `to`.
    fn step(
        &self,
        to: Option<usize>,
        before: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let labels = &self.labels;
        let (id, icon, label, key) = if before {
            ("image-preview-previous", IconName::ChevronLeft, &labels.previous, "←")
        } else {
            ("image-preview-next", IconName::ChevronRight, &labels.next, "→")
        };
        let act = Act::Show(to.unwrap_or(usize::MAX));
        let this = cx.entity();
        let button = Self::tool(id, icon, label, Some(key))
            .size(ControlSize::Lg)
            .disabled(!self.can(act, window));
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .map(|side| {
                if before {
                    side.left(Space::Lg)
                } else {
                    side.right(Space::Lg)
                }
            })
            .child(
                div()
                    .occlude()
                    .p(Space::Xs)
                    .rounded(Radius::Full.get(cx))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.surfaces().island)
                    .child(Self::button(button, move |window, cx| {
                        this.update(cx, |this, cx| this.press(act, window, cx));
                    })),
            )
    }

    /// The thumbnail of the image `index`: the image, cropped, when it is here; `load` is `None`
    /// out of sight.
    fn thumbnail(
        &self,
        index: usize,
        load: Option<&ImageLoad>,
        slot: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let image = &self.images[index];
        let shown = index == self.at;
        let this = cx.entity();
        let room = size(content_pixels(THUMBNAIL * THUMBNAIL_ASPECT), content_pixels(THUMBNAIL))
            .map(|side| side.to_pixels(window.rem_size()));
        div()
            .id(("image-preview-thumbnail", index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(image.name.clone())
            .aria_selected(shown)
            .flex_none()
            .w(slot)
            .h(thumbnail_height())
            .p(Space::Xxs)
            .border_2()
            .rounded(Radius::Md.get(cx))
            .border_color(if shown {
                cx.theme().primary
            } else {
                cx.theme().transparent
            })
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.act(Act::Show(index), window, cx));
            })
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Radius::Sm.get(cx))
                    .overflow_hidden()
                    // An edge and a ground of its own, to show over any image.
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .map(|thumbnail| match load {
                        // As large as it covers the thumbnail, which crops it: its pixels are
                        // asked for that size, not its own.
                        Some(ImageLoad::Ready(size)) => thumbnail.children(natural(*size).map(|natural| {
                            let drawn = covering(natural, room);
                            let load = image.pixels.clone();
                            div().flex_none().w(drawn.width).h(drawn.height).child(pixels(
                                ("image-preview-thumbnail-pixels", index),
                                move |size, window, cx| load(size, window, cx),
                            ))
                        })),
                        Some(ImageLoad::Failed(_)) => {
                            thumbnail.child(Icon::new(IconName::ImageOff).tone(IconTone::Muted))
                        }
                        Some(ImageLoad::Waiting(_)) => {
                            thumbnail.child(Icon::new(IconName::Download).tone(IconTone::Muted))
                        }
                        Some(ImageLoad::Loading(_)) | None => thumbnail,
                    }),
            )
    }

    /// The thumbnails, over the foot of the room, on nothing of their own: at most a reading
    /// column wide, the one shown (`shown`, as it is now) kept at their middle. Only those in sight
    /// draw their image.
    fn strip(&mut self, shown: &ImageLoad, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rem = window.rem_size();
        let slot = slot_width(window);
        let count = self.images.len();
        #[expect(clippy::cast_precision_loss, reason = "a count of images, far below 2^24")]
        let along = |index: usize| slot * index as f32;
        let whole = along(count);
        // Clear of the buttons at the sides of a narrow window.
        let sides = (ControlSize::Lg.height() + Space::Xxl.rems()).to_pixels(rem) * 2.;
        let width = whole
            .min(Width::Reading.rems().to_pixels(rem))
            .min(frame(window).width - sides)
            .max(slot);
        let last = (whole - width).max(Pixels::ZERO);
        if self.centred != Some((self.at, width)) {
            self.centred = Some((self.at, width));
            let middle = along(self.at) + slot / 2. - width / 2.;
            self.scroll
                .set_offset(point(-middle.max(Pixels::ZERO).min(last), Pixels::ZERO));
        }
        let scrolled = -self.scroll.offset().x;
        let ring = self.thumbnails.is_focused(window) && window.last_input_was_keyboard();
        let thumbnails: Vec<_> = self
            .images
            .iter()
            .enumerate()
            .map(|(index, image)| {
                let start = along(index) - scrolled;
                let in_sight = start + slot > Pixels::ZERO && start < width;
                // The one shown was asked for already.
                let load = in_sight.then(|| {
                    if index == self.at {
                        shown.clone()
                    } else {
                        (image.load)(window, cx)
                    }
                });
                self.thumbnail(index, load.as_ref(), slot, window, cx)
            })
            .collect();
        let ground = cx.surfaces().canvas;
        let fade = |angle| {
            div().absolute().top_0().bottom_0().w(Space::Xxl).bg(linear_gradient(
                angle,
                linear_color_stop(ground, 0.),
                linear_color_stop(ground.opacity(0.), 1.),
            ))
        };
        // Over an image larger than its room, there is no ground to fade into.
        let fades = self.placed.zoom == Zoom::Fit;
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(Space::Md)
            .flex()
            .justify_center()
            .child(
                div()
                    .relative()
                    .occlude()
                    .w(width)
                    .rounded(Radius::Md.get(cx))
                    .when(ring, |strip| strip.focus_ring_style(window, cx))
                    .child(
                        div()
                            .id("image-preview-thumbnails")
                            .test_support()
                            .role(Role::ListBox)
                            .aria_label(self.labels.images.clone())
                            .track_focus(&self.thumbnails)
                            .w_full()
                            .flex()
                            .overflow_x_scroll()
                            .track_scroll(&self.scroll)
                            .children(thumbnails),
                    )
                    .when(fades && scrolled > Pixels::ZERO, |strip| {
                        strip.child(fade(90.).left_0())
                    })
                    .when(fades && scrolled < last, |strip| strip.child(fade(270.).right_0())),
            )
    }
}

impl Render for ImagePreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(image) = self.images.get(self.at) else {
            return div().into_any_element();
        };
        let load = (image.load.clone())(window, cx);
        self.natural = match &load {
            ImageLoad::Ready(size) => natural(*size),
            ImageLoad::Loading(_) | ImageLoad::Waiting(_) | ImageLoad::Failed(_) => None,
        };
        if let Some(sizes) = self.sizes(window) {
            // The room follows the window.
            self.placed = sizes.kept(self.placed);
        }
        let several = self.images.len() > 1;
        let movable = self.placed.zoom != Zoom::Fit;
        let name = self.images[self.at].name.clone();
        let label = if several {
            format!("{name}, {}", (self.labels.place)(self.at + 1, self.images.len())).into()
        } else {
            name
        };
        let bar = self.bar(self.natural.is_some(), window, cx).into_any_element();
        let picture = self.picture(&load, window);
        let sides = several.then(|| {
            [
                self.step(self.at.checked_sub(1), true, window, cx).into_any_element(),
                self.step(Some(self.at + 1), false, window, cx).into_any_element(),
            ]
        });
        let strip = several.then(|| self.strip(&load, window, cx).into_any_element());
        let stage = self.stage.clone();
        div()
            .id("image-preview")
            .test_support()
            .role(Role::Group)
            .aria_label(label)
            .track_focus(&self.focus)
            .on_action(|_: &Confirm, _, _| {})
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                // Set in from the modal's rounded corners: what is drawn is clipped to a box.
                div()
                    .id("image-preview-stage")
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(Space::Xs)
                    .mb(Space::Xs)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .pt(Space::Sm)
                    .pb(self.foot())
                    .when(movable, |stage| {
                        if self.hold.is_some() {
                            stage.cursor_grabbing()
                        } else {
                            stage.cursor_grab()
                        }
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_down))
                    .on_mouse_move(cx.listener(Self::on_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.hold.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll(cx.listener(Self::on_wheel))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
                        cx.stop_propagation();
                        this.zoom_by(1. + event.delta, event.position, window, cx);
                    }))
                    .child(
                        canvas(move |bounds, _, _| stage.set(Some(bounds)), |_, (), _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                    .child(picture)
                    .children(sides.into_iter().flatten())
                    .children(strip),
            )
            .into_any_element()
    }
}

impl std::fmt::Debug for ImagePreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePreview")
            .field("images", &self.images)
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

/// Opens `images` in an [`ImagePreview`] over the window, the one `at` shown first. As it closes,
/// the focus goes back to what had it. Without an image, it opens nothing.
pub fn open_image_preview(
    window: &mut Window,
    cx: &mut App,
    images: Vec<PreviewImage>,
    at: usize,
    labels: ImagePreviewLabels,
) {
    if images.is_empty() {
        return;
    }
    let preview = cx.new(|cx| ImagePreview::new(images, at, labels, cx));
    let focus = preview.read(cx).focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        ImagePreview::into_kit(&preview, dialog, window, cx)
    });
    // On the preview rather than its first button: the arrows and the zoom keys work at once.
    window.focus(&focus, cx);
}

/// How large the modal is in `window`.
fn frame(window: &Window) -> Size<Pixels> {
    window.viewport_size().map(|side| side * SHARE)
}

/// How tall the bar over the image is.
fn bar_height() -> Rems {
    ControlSize::Sm.height() + Space::Sm.rems() + Space::Sm.rems()
}

/// How tall a thumbnail is, the edge that marks the one shown and the room in it included.
fn thumbnail_height() -> Rems {
    content_pixels(THUMBNAIL) + Space::Sm.rems()
}

/// How wide a thumbnail is, its edge and room included: a whole number of the screen's pixels, as
/// it is laid out, so the last of many is where the strip counts it.
fn slot_width(window: &Window) -> Pixels {
    let width = (content_pixels(THUMBNAIL * THUMBNAIL_ASPECT) + Space::Sm.rems()).to_pixels(window.rem_size());
    let scale = window.scale_factor();
    Pixels::from((f32::from(width) * scale).round() / scale)
}

/// An image's `size` in its own pixels; `None` for one of no size.
fn natural(size: Size<DevicePixels>) -> Option<(f32, f32)> {
    let (width, height) = (side(size.width), side(size.height));
    (width > 0. && height > 0.).then_some((width, height))
}

/// How large an image of `natural` size is drawn to cover `room`, its aspect kept.
fn covering(natural: (f32, f32), room: Size<Pixels>) -> Size<Pixels> {
    let scale = (f32::from(room.width) / natural.0).max(f32::from(room.height) / natural.1);
    size(Pixels::from(natural.0 * scale), Pixels::from(natural.1 * scale))
}

/// `scale` in percent, rounded.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a zoom is between 0 and 800%"
)]
fn percent(scale: f32) -> u32 {
    (scale * 100.).round() as u32
}
