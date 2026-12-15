//! The images of the Markdown the app shows (descriptions, comments, agents' messages): the
//! kit's [`ImageLoader`] on the engine ([`Engine::image`]), which reads them in the background
//! with the right credentials, keeps them and checks them.
//!
//! An image a connection claims as its attachment comes as soon as it is shown; one on another
//! host shows its alt text until the user activates it (a click, Enter), which reads that one
//! ([`ImageOutcome::AskFirst`]: the engine's one policy). Activating an image that is here opens
//! it in the browser.
//!
//! Each is decoded here off the UI thread, within [`DECODED_IMAGE`] (every frame of an animation
//! counted, refused past it before it is all decoded), and kept decoded, [`DECODED_BYTES`] at
//! most. The view that asked is drawn again once one has come or failed, as gpui's assets do. To
//! make room, only images not drawn since the last one came are let go: an image on screen is
//! never dropped to be read again at once; one that does not fit beside them fails (for
//! [`IMAGE_RETRY`]).
//!
//! [`install`] sets the global when an engine starts, and takes it away before the next one (or
//! when none starts): it holds the engine, which stops only once nothing holds it.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use gargouille_engine::{Engine, IMAGE_RETRY, ImageFormat, ImageOutcome};
use gargouille_model::ItemKey;
use gargouille_ui::{ImageLoad, ImageLoader};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, EntityId, Global, RenderImage, SharedUri, Window};
use image::{AnimationDecoder as _, ImageDecoder as _};

/// What the images kept decoded may weigh together, at most (bytes).
pub const DECODED_BYTES: usize = 256 * 1024 * 1024;

/// What one image may weigh decoded, every frame together, at most (bytes): a 4K screenshot is
/// about 33 MB. Well under [`DECODED_BYTES`], so one always fits.
pub const DECODED_IMAGE: usize = 64 * 1024 * 1024;

/// The longest side of an image decoded, in pixels.
const MAX_SIDE: u32 = 16_384;

/// The frames of an animation decoded, at most.
const MAX_FRAMES: usize = 1_000;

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

/// The images by URL, what they weigh decoded, and which were drawn since the last one came.
struct Slots {
    by_url: HashMap<String, Slot>,
    weight: usize,
    /// Bumped each time an image comes: an image drawn since (stamped with the current one) is
    /// taken as on screen.
    epoch: u64,
    /// Bumped each time an image is drawn: the least recently drawn go first.
    clock: u64,
    /// What they may weigh together.
    bound: usize,
}

impl Default for Slots {
    fn default() -> Self {
        Self {
            by_url: HashMap::new(),
            weight: 0,
            epoch: 0,
            clock: 0,
            bound: DECODED_BYTES,
        }
    }
}

enum Slot {
    /// Being read: the views to draw again once it has come or failed, and the windows to, when
    /// the user asked for it (before any view drew it loading).
    Loading(Vec<EntityId>, Vec<AnyWindowHandle>),
    /// Here, decoded: when it was last drawn (epoch, clock).
    Loaded(Arc<RenderImage>, u64, u64),
    /// It can't be had: not asked again for [`IMAGE_RETRY`].
    Failed(Instant),
    /// On another host than a connection's: its alt text until the user asks for it.
    AskFirst,
}

/// What a decoded image weighs.
fn weight(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .map(|frame| image.as_bytes(frame).map_or(0, <[u8]>::len))
        .sum()
}

/// What drawing an image found: what to draw, and whether to read it (asked by the user or not).
#[derive(Debug)]
struct Now {
    load: ImageLoad,
    read: bool,
}

impl Slots {
    /// The image at `url` now, drawn by `view`; when it is to be read, `view` waits for it.
    fn now(&mut self, url: &str, view: EntityId) -> Now {
        self.clock += 1;
        let (epoch, clock) = (self.epoch, self.clock);
        let load = match self.by_url.get_mut(url) {
            Some(Slot::Loaded(image, drawn, used)) => {
                (*drawn, *used) = (epoch, clock);
                ImageLoad::Loaded(Arc::clone(image))
            }
            Some(Slot::Failed(at)) if at.elapsed() < IMAGE_RETRY => ImageLoad::Failed,
            Some(Slot::AskFirst) => ImageLoad::Failed,
            Some(Slot::Loading(views, _)) => {
                if !views.contains(&view) {
                    views.push(view);
                }
                ImageLoad::Loading
            }
            Some(Slot::Failed(_)) | None => {
                self.by_url
                    .insert(url.to_owned(), Slot::Loading(vec![view], Vec::new()));
                return Now {
                    load: ImageLoad::Loading,
                    read: true,
                };
            }
        };
        Now { load, read: false }
    }

    /// The user asked for the image at `url`, in `window`: whether it is to be read now (it was
    /// waiting to be asked for).
    fn ask(&mut self, url: &str, window: AnyWindowHandle) -> bool {
        if !matches!(self.by_url.get(url), Some(Slot::AskFirst)) {
            return false;
        }
        self.by_url
            .insert(url.to_owned(), Slot::Loading(Vec::new(), vec![window]));
        true
    }

    /// Keeps what reading `url` gave: the views and windows that waited for it, and the images
    /// let go (to take off the GPU). An image that does not fit beside those drawn since the last
    /// one came fails.
    fn settle(&mut self, url: &str, read: Read) -> Settled {
        let mut dropped = Vec::new();
        let slot = match read {
            Read::Image(image) if self.make_room(url, weight(&image), &mut dropped) => {
                self.weight += weight(&image);
                Slot::Loaded(image, self.epoch, self.clock)
            }
            Read::Image(_) | Read::Failed => Slot::Failed(Instant::now()),
            Read::AskFirst => Slot::AskFirst,
        };
        self.epoch += 1;
        let (views, windows) = match self.by_url.insert(url.to_owned(), slot) {
            Some(Slot::Loading(views, windows)) => (views, windows),
            Some(Slot::Loaded(previous, ..)) => {
                self.weight -= weight(&previous);
                (Vec::new(), Vec::new())
            }
            _ => (Vec::new(), Vec::new()),
        };
        Settled {
            views,
            windows,
            dropped,
        }
    }

    /// Lets go of the least recently drawn images not drawn since the last one came (never
    /// `url`'s) until `needed` more fits; whether it does. Nothing is let go when it can't.
    fn make_room(&mut self, url: &str, needed: usize, dropped: &mut Vec<Arc<RenderImage>>) -> bool {
        let mut candidates: Vec<(u64, String, usize)> = self
            .by_url
            .iter()
            .filter_map(|(at, slot)| match slot {
                Slot::Loaded(image, drawn, used) if *drawn < self.epoch && at != url => {
                    Some((*used, at.clone(), weight(image)))
                }
                _ => None,
            })
            .collect();
        let free = candidates.iter().map(|(_, _, weight)| weight).sum::<usize>();
        if self.weight.saturating_sub(free) + needed > self.bound {
            return false;
        }
        candidates.sort();
        for (_, at, _) in candidates {
            if self.weight + needed <= self.bound {
                break;
            }
            if let Some(Slot::Loaded(image, ..)) = self.by_url.remove(&at) {
                self.weight -= weight(&image);
                dropped.push(image);
            }
        }
        true
    }
}

/// What reading an image gave.
enum Read {
    Image(Arc<RenderImage>),
    Failed,
    AskFirst,
}

/// What settling a read leaves to do.
struct Settled {
    views: Vec<EntityId>,
    windows: Vec<AnyWindowHandle>,
    dropped: Vec<Arc<RenderImage>>,
}

impl AppImages {
    fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            slots: Mutex::default(),
        }
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the image at `url` (about `home`, `asked` by the user or not) in the background,
    /// decodes it off the UI thread, then keeps it and draws again who waited.
    fn read(self: &Arc<Self>, url: String, home: Option<ItemKey>, asked: bool, cx: &mut App) {
        let reading = self.engine.image(url.clone(), home, asked);
        let images = Arc::clone(self);
        #[allow(clippy::disallowed_methods, reason = "one-shot read; it settles its slot either way")]
        cx.spawn(async move |cx| {
            let read = cx
                .background_spawn(async move {
                    match reading.await {
                        Ok(ImageOutcome::Image(image)) => decode(image.format, &image.bytes)
                            .map_or(Read::Failed, |frames| Read::Image(Arc::new(RenderImage::new(frames)))),
                        Ok(ImageOutcome::AskFirst) => Read::AskFirst,
                        Err(_) => Read::Failed,
                    }
                })
                .await;
            let settled = images.slots().settle(&url, read);
            cx.update(|cx| {
                for view in settled.views {
                    cx.notify(view);
                }
                for window in settled.windows {
                    let _ = window.update(cx, |_, window, _| window.refresh());
                }
                for image in settled.dropped {
                    cx.drop_image(image, None);
                }
            });
        })
        .detach();
    }
}

/// Decodes an image of `format` within [`DECODED_IMAGE`] and [`MAX_SIDE`]: its frames, in the
/// GPU's order (BGRA). Refused before it is decoded when its size says it is too large, and as
/// soon as its frames together go past it; an animation of more than [`MAX_FRAMES`] too.
fn decode(format: ImageFormat, bytes: &[u8]) -> Result<Vec<image::Frame>, &'static str> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(DECODED_IMAGE as u64);
    let invalid = |_| "not an image that decodes";
    match format {
        ImageFormat::Png | ImageFormat::Jpeg => {
            let format = match format {
                ImageFormat::Png => image::ImageFormat::Png,
                _ => image::ImageFormat::Jpeg,
            };
            let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
            reader.limits(limits);
            still(reader.into_decoder().map_err(invalid)?)
        }
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(invalid)?;
            decoder.set_limits(limits).map_err(|_| "too large")?;
            let canvas = frame_weight(decoder.dimensions())?;
            frames(decoder.into_frames(), canvas)
        }
        ImageFormat::Webp => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(invalid)?;
            decoder.set_limits(limits).map_err(|_| "too large")?;
            if decoder.has_animation() {
                let _ = decoder.set_background_color(image::Rgba([0, 0, 0, 0]));
                let canvas = frame_weight(decoder.dimensions())?;
                frames(decoder.into_frames(), canvas)
            } else {
                still(decoder)
            }
        }
    }
}

/// What one frame of `dimensions` weighs decoded (RGBA); refused past [`DECODED_IMAGE`].
fn frame_weight((width, height): (u32, u32)) -> Result<usize, &'static str> {
    let weight = usize::try_from(u64::from(width) * u64::from(height) * 4).map_err(|_| "too large")?;
    if weight == 0 || weight > DECODED_IMAGE || width > MAX_SIDE || height > MAX_SIDE {
        return Err("too large");
    }
    Ok(weight)
}

/// A still image's one frame, its orientation applied.
fn still(mut decoder: impl image::ImageDecoder) -> Result<Vec<image::Frame>, &'static str> {
    frame_weight(decoder.dimensions())?;
    let orientation = decoder.orientation().map_err(|_| "not an image that decodes")?;
    let mut still = image::DynamicImage::from_decoder(decoder).map_err(|_| "not an image that decodes")?;
    still.apply_orientation(orientation);
    let mut pixels = still.into_rgba8();
    to_bgra(&mut pixels);
    Ok(vec![image::Frame::new(pixels)])
}

/// An animation's frames, each `canvas` bytes decoded: refused as soon as the next would go past
/// [`DECODED_IMAGE`] or [`MAX_FRAMES`].
fn frames(decoded: image::Frames<'_>, canvas: usize) -> Result<Vec<image::Frame>, &'static str> {
    let mut frames = Vec::new();
    for frame in decoded {
        if frames.len() >= MAX_FRAMES || (frames.len() + 1).saturating_mul(canvas) > DECODED_IMAGE {
            return Err("too large decoded");
        }
        let mut frame = frame.map_err(|_| "not an image that decodes")?;
        to_bgra(frame.buffer_mut());
        frames.push(frame);
    }
    if frames.is_empty() {
        return Err("no frame");
    }
    Ok(frames)
}

/// RGBA to the GPU's BGRA.
fn to_bgra(pixels: &mut image::RgbaImage) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

/// One Markdown's loader: the app's images, for text about `home`.
struct Loader {
    images: Arc<AppImages>,
    home: Option<ItemKey>,
}

impl ImageLoader for Loader {
    fn image(&self, url: &SharedUri, window: &mut Window, cx: &mut App) -> ImageLoad {
        let now = self.images.slots().now(url, window.current_view());
        if now.read {
            self.images.read(url.to_string(), self.home.clone(), false, cx);
        }
        now.load
    }

    /// Asked for while it waits to be: read, in place. Otherwise opened in the browser.
    fn open(&self, url: &SharedUri, window: &mut Window, cx: &mut App) {
        let asked = self.images.slots().ask(url, window.window_handle());
        if asked {
            self.images.read(url.to_string(), self.home.clone(), true, cx);
        } else {
            cx.open_url(url);
        }
    }
}

#[cfg(test)]
mod tests;
