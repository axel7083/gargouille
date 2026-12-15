//! The images of the Markdown the app shows (descriptions, comments, agents' messages): the
//! kit's [`ImageLoader`] on the engine ([`Engine::image`]), which reads them in the background
//! with the right credentials, keeps them and checks them. Here they are decoded off the UI
//! thread and kept decoded, [`DECODED_BYTES`] at most; the view that asked is drawn again once
//! one has come or failed, as gpui's assets do. A click opens the image in the browser.
//!
//! [`install`] sets the global when an engine starts, and takes it away before the next one (or
//! when none starts): it holds the engine, which stops only once nothing holds it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use gargouille_engine::{Engine, IMAGE_RETRY, ImageFormat};
use gargouille_model::ItemKey;
use gargouille_ui::{ImageLoad, ImageLoader};
use gpui_kit::{App, AppContext as _, EntityId, Global, RenderImage, SharedUri, Window};

/// What the images kept decoded may weigh together, at most (bytes): the least recently drawn
/// go first, read again from the engine's cache when shown again.
pub const DECODED_BYTES: usize = 256 * 1024 * 1024;

/// The app's images, while an engine runs ([`install`]).
#[derive(Debug)]
pub struct Images(pub Arc<AppImages>);

impl Global for Images {}

/// A [`Markdown`](gargouille_ui::Markdown)'s loader for text about `home` (its connections'
/// attachments read with their token first), or about no item: `None` when no engine runs.
pub fn loader(home: Option<&ItemKey>, cx: &App) -> Option<Arc<dyn ImageLoader>> {
    let images = cx.try_global::<Images>()?;
    Some(Arc::new(Loader {
        images: Arc::clone(&images.0),
        home: home.cloned(),
    }))
}

/// Sets the global on `engine`, or takes it away (`None`: no engine runs).
pub fn install(engine: Option<Arc<Engine>>, cx: &mut App) {
    match engine {
        Some(engine) => cx.set_global(Images(Arc::new(AppImages::new(engine)))),
        None if cx.has_global::<Images>() => {
            cx.remove_global::<Images>();
        }
        None => {}
    }
}

/// The images asked for, by URL, and the engine that reads them.
pub struct AppImages {
    engine: Arc<Engine>,
    slots: Mutex<Slots>,
}

impl std::fmt::Debug for AppImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppImages").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Slots {
    by_url: HashMap<String, Slot>,
    /// What the decoded images weigh together.
    weight: usize,
    clock: u64,
}

enum Slot {
    /// Being read: the views to draw again once it has come or failed.
    Loading(Vec<EntityId>),
    /// Here, decoded, with when it was last drawn.
    Loaded(Arc<RenderImage>, u64),
    /// It can't be had: not asked again for [`IMAGE_RETRY`].
    Failed(Instant),
}

/// What a decoded image weighs.
fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .map(|frame| image.as_bytes(frame).map_or(0, <[u8]>::len))
        .sum()
}

impl AppImages {
    fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            slots: Mutex::default(),
        }
    }

    /// The image at `url` now; when it is to be read, `view` waits for it.
    fn now(&self, url: &str, view: EntityId) -> (ImageLoad, bool) {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        slots.clock += 1;
        let clock = slots.clock;
        match slots.by_url.get_mut(url) {
            Some(Slot::Loaded(image, used)) => {
                *used = clock;
                return (ImageLoad::Loaded(Arc::clone(image)), false);
            }
            Some(Slot::Failed(at)) if at.elapsed() < IMAGE_RETRY => return (ImageLoad::Failed, false),
            Some(Slot::Loading(waiting)) => {
                if !waiting.contains(&view) {
                    waiting.push(view);
                }
                return (ImageLoad::Loading, false);
            }
            Some(Slot::Failed(_)) | None => {}
        }
        slots.by_url.insert(url.to_owned(), Slot::Loading(vec![view]));
        (ImageLoad::Loading, true)
    }

    /// Keeps what reading `url` gave: the views that waited for it, and the images no longer
    /// kept (to take off the GPU).
    fn settle(&self, url: &str, image: Option<Arc<RenderImage>>) -> (Vec<EntityId>, Vec<Arc<RenderImage>>) {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        slots.clock += 1;
        let clock = slots.clock;
        let slot = match image {
            Some(image) => {
                slots.weight += weight(&image);
                Slot::Loaded(image, clock)
            }
            None => Slot::Failed(Instant::now()),
        };
        let waiting = match slots.by_url.insert(url.to_owned(), slot) {
            Some(Slot::Loading(waiting)) => waiting,
            Some(Slot::Loaded(previous, _)) => {
                slots.weight -= weight(&previous);
                Vec::new()
            }
            _ => Vec::new(),
        };
        let mut dropped = Vec::new();
        while slots.weight > DECODED_BYTES {
            let oldest = slots
                .by_url
                .iter()
                .filter_map(|(url, slot)| match slot {
                    Slot::Loaded(_, used) => Some((*used, url.clone())),
                    _ => None,
                })
                .min();
            let Some((_, oldest)) = oldest else {
                break;
            };
            if let Some(Slot::Loaded(image, _)) = slots.by_url.remove(&oldest) {
                slots.weight -= weight(&image);
                dropped.push(image);
            }
        }
        (waiting, dropped)
    }
}

/// One Markdown's loader: the app's images, for text about `home`.
struct Loader {
    images: Arc<AppImages>,
    home: Option<ItemKey>,
}

impl ImageLoader for Loader {
    fn image(&self, url: &SharedUri, window: &mut Window, cx: &mut App) -> ImageLoad {
        let (load, read) = self.images.now(url, window.current_view());
        if read {
            let (images, url) = (Arc::clone(&self.images), url.to_string());
            let reading = self.images.engine.image(url.clone(), self.home.clone());
            let svg = cx.svg_renderer();
            #[allow(clippy::disallowed_methods, reason = "one-shot read; it settles its slot either way")]
            cx.spawn(async move |cx| {
                // Read by the engine, decoded here: never on the UI thread.
                let decoded = cx
                    .background_spawn(async move {
                        let image = reading.await.ok()?;
                        let format = match image.format {
                            ImageFormat::Png => gpui_kit::ImageFormat::Png,
                            ImageFormat::Jpeg => gpui_kit::ImageFormat::Jpeg,
                            ImageFormat::Gif => gpui_kit::ImageFormat::Gif,
                            ImageFormat::Webp => gpui_kit::ImageFormat::Webp,
                        };
                        gpui_kit::Image::from_bytes(format, image.bytes.to_vec())
                            .to_image_data(svg)
                            .ok()
                    })
                    .await;
                let (waiting, dropped) = images.settle(&url, decoded);
                cx.update(|cx| {
                    for view in waiting {
                        cx.notify(view);
                    }
                    for image in dropped {
                        cx.drop_image(image, None);
                    }
                });
            })
            .detach();
        }
        load
    }

    fn open(&self, url: &SharedUri, _window: &mut Window, cx: &mut App) {
        cx.open_url(url);
    }
}
