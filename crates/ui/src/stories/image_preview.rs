//! An image opened from an item, over the window: the images are two of
//! axel7083/gargouille#986's screenshots, one in each theme.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, RenderImage, SharedString, Window, div, rems, size};

use super::Story;
use crate::{ImageLoad, ImagePreview, ImagePreviewLabels, PreviewImage};

const DARK: &[u8] = include_bytes!("data/preview/provider-menu-signed-in-dark.png");
const LIGHT: &[u8] = include_bytes!("data/preview/provider-menu-signed-in-light.png");

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "ImagePreview",
        name,
        size: size(rems(1280. / 14.), rems(800. / 14.)),
        render,
    };
    vec![
        Story {
            size: super::frame::window_size(),
            ..story("image-preview", |window, cx| several(12, None, window, cx))
        },
        story("image-preview-small-window", |window, cx| several(12, None, window, cx)),
        story("image-preview-zoomed", |window, cx| several(12, Some(2.5), window, cx)),
        story("image-preview-many", |window, cx| several(40, None, window, cx)),
        story("image-preview-single", |window, cx| several(1, None, window, cx)),
        story("image-preview-loading", |window, cx| {
            state(ImageLoad::Loading("Loading image".into()), window, cx)
        }),
        story("image-preview-failed", |window, cx| {
            state(ImageLoad::Failed("Too large to show".into()), window, cx)
        }),
        story("image-preview-ask-first", |window, cx| {
            state(ImageLoad::Waiting("This image is on another site".into()), window, cx)
        }),
    ]
}

/// The words of a preview, as an app gives them.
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

/// The dark screenshot, then the light one, decoded once.
fn shots(window: &mut Window, cx: &mut App) -> [Arc<RenderImage>; 2] {
    window
        .use_keyed_state("preview-shots", cx, |_, cx| {
            [DARK, LIGHT].map(|bytes| {
                gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes.to_vec())
                    .to_image_data(cx.svg_renderer())
                    .expect("a screenshot of the story")
            })
        })
        .read(cx)
        .clone()
}

/// Here, as large as the screenshots.
fn ready() -> ImageLoad {
    ImageLoad::Ready(size(1280.into(), 800.into()))
}

/// An image with everything that can be done with it.
fn image(name: impl Into<SharedString>, load: ImageLoad, shot: &Arc<RenderImage>) -> PreviewImage {
    let shot = shot.clone();
    PreviewImage::new(name, move |_, _| load.clone(), move |_, _, _| Some(shot.clone()))
        .on_ask(|_, _| {})
        .on_copy(|_, _| {})
        .on_save(|_, _| {})
        .on_browser(|_, _| {})
}

/// `count` images, one in the middle shown, of the other theme than the window's: it stands out.
fn several(count: usize, scale: Option<f32>, window: &mut Window, cx: &mut App) -> AnyElement {
    let shots = shots(window, cx);
    let images = (0..count.max(2))
        .map(|index| {
            let (name, detail) = if index % 2 == 0 {
                ("provider-menu-signed-in-dark", "113 KB")
            } else {
                ("provider-menu-signed-in-light", "109 KB")
            };
            image(name, ready(), &shots[index % 2]).detail(move |_| Some(detail.into()))
        })
        .collect::<Vec<_>>();
    let light = usize::from(cx.theme().mode.is_dark());
    if count == 1 {
        return over_a_window(vec![images[light].clone()], 0, scale, window, cx);
    }
    let at = if count > 12 { count / 2 } else { 2 };
    over_a_window(images, at + light, scale, window, cx)
}

/// An image that isn't here, between two that are.
fn state(load: ImageLoad, window: &mut Window, cx: &mut App) -> AnyElement {
    let [dark, light] = shots(window, cx);
    let images = vec![
        image("provider-menu-signed-in-dark", ready(), &dark),
        image("Screenshot of the menu", load, &dark),
        image("provider-menu-signed-in-light", ready(), &light),
    ];
    over_a_window(images, 1, None, window, cx)
}

/// The preview over a window, which stays in sight around it.
fn over_a_window(
    images: Vec<PreviewImage>,
    at: usize,
    scale: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let page = super::views::a_list(window, cx);
    let preview = window.use_keyed_state("preview", cx, |_, cx| {
        ImagePreview::sample(images, at, scale, labels(), cx)
    });
    let dialog = ImagePreview::preview(&preview, window, cx);
    div().size_full().child(page).child(dialog).into_any_element()
}
