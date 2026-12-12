//! Measuring an element at its natural size, for the parts that cut, fold or shorten what they
//! show when it doesn't fit.

use gpui_kit::{AnyElement, App, AvailableSpace, ElementId, Pixels, SharedString, Window, size};

/// The size `element` takes at its natural size, on one line.
pub(crate) fn natural(element: &mut AnyElement, window: &mut Window, cx: &mut App) -> gpui_kit::Size<Pixels> {
    element.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MaxContent), window, cx)
}

/// What a part's natural width was measured for (its text, the rem size) and that width.
type Natural = Option<(SharedString, Pixels, Pixels)>;

/// The width of the `part` of the element `id` saying `text`, built by `build`, at its natural
/// width on one line: measured again only when its text or the rem size changes.
pub(crate) fn natural_width(
    id: &ElementId,
    part: &'static str,
    text: &SharedString,
    build: impl FnOnce(&mut Window, &mut App) -> AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let rem = window.rem_size();
    let kept = window.use_keyed_state((id.clone(), part), cx, |_, _| Natural::None);
    if let Some((measured, at, width)) = kept.read(cx).clone()
        && measured == *text
        && at == rem
    {
        return width;
    }
    let width = natural(&mut build(window, cx), window, cx).width;
    kept.update(cx, |kept, _| *kept = Some((text.clone(), rem, width)));
    width
}
