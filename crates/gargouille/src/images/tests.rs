//! Decoding within bounds, and keeping images decoded without reading one on screen again.

use std::sync::Arc;

use gargouille_engine::ImageFormat;
use gargouille_ui::ImageLoad;
use gpui_kit::{EntityId, RenderImage};

use super::{DECODED_IMAGE, MAX_FRAMES, Read, Slots, decode};

/// A GIF on a `width`×`height` canvas, of `frames` frames of one pixel each: a few bytes each,
/// a whole canvas each decoded.
fn gif(width: u16, height: u16, frames: usize) -> Vec<u8> {
    let mut bytes = b"GIF89a".to_vec();
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    // A global table of two colours, black and white.
    bytes.extend_from_slice(&[0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff]);
    for _ in 0..frames {
        // Shown a tenth of a second, then a 1×1 image at the corner.
        bytes.extend_from_slice(&[0x21, 0xf9, 0x04, 0x00, 0x0a, 0x00, 0x00, 0x00]);
        bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        bytes.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00]);
    }
    bytes.push(0x3b);
    bytes
}

/// The CRC-32 of a PNG chunk's type and data.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG's signature and header saying `width`×`height`, and no pixels: what a decoder reads
/// before it allocates.
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut chunk = b"IHDR".to_vec();
    chunk.extend_from_slice(&width.to_be_bytes());
    chunk.extend_from_slice(&height.to_be_bytes());
    chunk.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&13_u32.to_be_bytes());
    bytes.extend_from_slice(&chunk);
    bytes.extend_from_slice(&crc32(&chunk).to_be_bytes());
    bytes
}

#[test]
fn an_animation_is_decoded_within_its_budget_every_frame_counted() {
    // 1024×1024: 4 MB a frame decoded.
    let within = DECODED_IMAGE / (1024 * 1024 * 4);
    let frames = decode(ImageFormat::Gif, &gif(1024, 1024, within)).expect("within the budget");
    assert_eq!(frames.len(), within);
    assert_eq!(
        decode(ImageFormat::Gif, &gif(1024, 1024, within + 1)).err(),
        Some("too large decoded"),
        "one frame more goes past it: refused"
    );
    assert!(
        decode(ImageFormat::Gif, &gif(1, 1, MAX_FRAMES + 1)).is_err(),
        "too many frames"
    );
    assert_eq!(
        decode(ImageFormat::Gif, &gif(1, 1, 3)).map(|frames| frames.len()),
        Ok(3)
    );
}

#[test]
fn an_image_too_large_decoded_is_refused_by_its_size_before_it_is_decoded() {
    // 9000×9000: 324 MB decoded, from a header alone.
    assert!(decode(ImageFormat::Png, &png_header(9000, 9000)).is_err());
    assert!(decode(ImageFormat::Gif, &gif(20_000, 20_000, 1)).is_err());
}

/// A decoded image of `side`×`side` pixels: `side * side * 4` bytes.
fn image(side: u32) -> Arc<RenderImage> {
    let pixels = image::RgbaImage::new(side, side);
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

fn view(id: u64) -> EntityId {
    EntityId::from(id)
}

/// Draws `url` in `view`, and when it is to be read, settles it with `read`.
fn draw(slots: &mut Slots, url: &str, read: impl FnOnce() -> Read) -> ImageLoad {
    let now = slots.now(url, view(1));
    if now.read {
        slots.settle(url, read());
        return slots.now(url, view(1)).load;
    }
    now.load
}

#[test]
fn an_image_larger_than_the_room_fails_once_and_is_not_read_again() {
    let mut slots = Slots {
        bound: 100 * 100 * 4,
        ..Slots::default()
    };
    assert!(matches!(
        draw(&mut slots, "big", || Read::Image(image(200))),
        ImageLoad::Failed
    ));
    // Drawn again: failed, not read again (no loop).
    let now = slots.now("big", view(1));
    assert!(matches!(now.load, ImageLoad::Failed) && !now.read);
    assert_eq!(slots.weight, 0);
}

#[test]
fn an_image_on_screen_is_never_let_go_to_make_room() {
    // Room for two images of 10×10.
    let mut slots = Slots {
        bound: 2 * 10 * 10 * 4,
        ..Slots::default()
    };
    assert!(matches!(
        draw(&mut slots, "a", || Read::Image(image(10))),
        ImageLoad::Loaded(_)
    ));
    assert!(matches!(
        draw(&mut slots, "b", || Read::Image(image(10))),
        ImageLoad::Loaded(_)
    ));
    // A frame draws both, and asks for a third: no room beside them.
    let _ = slots.now("a", view(1));
    let _ = slots.now("b", view(1));
    let third = slots.now("c", view(1));
    assert!(third.read);
    let settled = slots.settle("c", Read::Image(image(10)));
    assert!(settled.dropped.is_empty(), "neither image on screen is let go");
    assert!(
        matches!(slots.now("c", view(1)).load, ImageLoad::Failed),
        "the third fails"
    );
    assert!(matches!(slots.now("a", view(1)).load, ImageLoad::Loaded(_)));
    assert!(matches!(slots.now("b", view(1)).load, ImageLoad::Loaded(_)));

    // Scrolled: only `b` is drawn since; `d` takes `a`'s room.
    slots.settle("e", Read::Failed);
    let _ = slots.now("b", view(1));
    assert!(slots.now("d", view(1)).read);
    let settled = slots.settle("d", Read::Image(image(10)));
    assert_eq!(settled.dropped.len(), 1, "`a`, not drawn since, goes");
    assert!(matches!(slots.now("b", view(1)).load, ImageLoad::Loaded(_)));
    assert!(matches!(slots.now("d", view(1)).load, ImageLoad::Loaded(_)));
}

#[test]
fn an_image_waiting_to_be_asked_shows_its_alt_text_and_is_not_read_again() {
    let mut slots = Slots::default();
    assert!(matches!(
        draw(&mut slots, "other", || Read::AskFirst),
        ImageLoad::Failed
    ));
    let now = slots.now("other", view(1));
    assert!(
        matches!(now.load, ImageLoad::Failed) && !now.read,
        "drawn again: not read unasked"
    );
}
