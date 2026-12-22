//! An image small at the end of a line of text.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, DevicePixels, ElementId, MouseButton, Pixels, Rems, RenderImage, Role, SharedString, Size,
    TestSupportExt as _, Window, div, size,
};

use super::markdown::{pixels, side};
use crate::keyboard;
use crate::tokens::{Radius, Typography};

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type LoadPixels = Rc<dyn Fn(Size<DevicePixels>, &mut Window, &mut App) -> Option<Arc<RenderImage>>>;

/// How much wider than tall it is, whatever its image, which is cropped to it.
const ASPECT: f32 = 1.6;

/// An image, small, as tall as a line of body text: beside the words that name it. A button that
/// opens it: a tab stop, a click, Enter or Space. Its pixels are asked for at the size it draws
/// at, once it is on screen or near.
#[derive(IntoElement)]
pub struct ImageThumbnail {
    id: ElementId,
    label: SharedString,
    natural: Size<DevicePixels>,
    pixels: LoadPixels,
    on_open: Handler,
}

impl ImageThumbnail {
    /// The image of `natural` size, its pixels from `pixels` (as
    /// [`ImageLoader::pixels`](crate::ImageLoader::pixels)); `label` says what `on_open` does
    /// ("Preview shot.png").
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        natural: Size<DevicePixels>,
        pixels: impl Fn(Size<DevicePixels>, &mut Window, &mut App) -> Option<Arc<RenderImage>> + 'static,
        on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            natural,
            pixels: Rc::new(pixels),
            on_open: Rc::new(on_open),
        }
    }
}

impl std::fmt::Debug for ImageThumbnail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageThumbnail")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl RenderOnce for ImageThumbnail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tall = Typography::Md.line_height();
        let wide = Rems(tall.0 * ASPECT);
        let room = size(wide, tall).map(|side| side.to_pixels(window.rem_size()));
        let drawn = covering(self.natural, room);
        let (load, id) = (self.pixels, self.id.clone());
        let shown = div()
            .flex_none()
            .w(wide)
            .h(tall)
            .flex()
            .items_center()
            .justify_center()
            .rounded(Radius::Sm.get(cx))
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted)
            .child(
                div()
                    .flex_none()
                    .w(drawn.width)
                    .h(drawn.height)
                    .child(pixels((id, "pixels"), move |size, window, cx| load(size, window, cx))),
            );
        opens(shown, self.id, self.label, self.on_open, window, cx)
    }
}

/// How large an image of `natural` size is drawn to cover `room`, its aspect kept.
pub(crate) fn covering(natural: Size<DevicePixels>, room: Size<Pixels>) -> Size<Pixels> {
    let (width, height) = (side(natural.width).max(1.), side(natural.height).max(1.));
    let scale = (f32::from(room.width) / width).max(f32::from(room.height) / height);
    size(Pixels::from(width * scale), Pixels::from(height * scale))
}

/// Makes the small image `shown` a button named `label` that opens it. A press leaves the focus
/// where it is (a field being written in).
pub(crate) fn opens(
    shown: gpui_kit::Div,
    id: ElementId,
    label: SharedString,
    handler: Handler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let (focus, ring) = keyboard::tab_stop(&id, window, cx);
    shown
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |event, window, cx| handler(event, window, cx))
        .when(ring, |shown| shown.focus_ring_style(window, cx))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "a test's sizes, not the interface's")]
mod tests {
    use gpui_kit::px;

    use super::*;

    #[test]
    fn an_image_covers_its_thumbnail_whatever_its_shape() {
        let room = size(px(32.), px(20.));
        let drawn = |width: i32, height: i32| covering(size(width.into(), height.into()), room);
        assert_eq!(drawn(1280, 800), room, "of the same shape");
        assert_eq!(drawn(400, 100), size(px(80.), px(20.)), "wider: its sides cropped");
        assert_eq!(drawn(100, 100), size(px(32.), px(32.)), "taller: its top and foot");
    }
}
