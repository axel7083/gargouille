//! Gargouille's icon in the system tray, with its native menu: a status item on macOS, a
//! notification-area icon on Windows, a `StatusNotifierItem` on Linux where the desktop shows one
//! (KDE; GNOME with the `AppIndicator` extension), its menu over `DBusMenu`.
//!
//! What the menu holds is a plain description ([`TrayMenu`]); what the user chooses comes back as
//! the entry's id. The app keeps both, so its tests use a fake ([`Tray`]).

use std::fmt;

/// One line of the tray's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEntry {
    /// A line it can't choose: a count, a state.
    Header(String),
    /// A line that does something: `id` comes back when chosen.
    Action {
        /// What comes back.
        id: String,
        /// What it says.
        text: String,
    },
    /// A line that opens more.
    Submenu {
        /// What it says.
        text: String,
        /// What it opens.
        entries: Vec<TrayEntry>,
    },
    /// A rule between groups.
    Separator,
}

/// What the tray shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayMenu {
    /// Its menu.
    pub entries: Vec<TrayEntry>,
    /// What hovering the icon says after the app's name: what needs the user, whether it is
    /// offline; empty when there is nothing to say.
    pub status: String,
    /// Something needs the user: the icon has a dot.
    pub needs_you: bool,
}

/// The tray icon, shown while this lives.
pub trait Tray {
    /// Shows `menu`, in place of what it showed.
    ///
    /// # Errors
    ///
    /// When the platform refuses the icon; the menu is shown anyway.
    fn show(&mut self, menu: &TrayMenu) -> Result<(), TrayError>;
}

/// Why the tray icon could not be shown.
#[derive(Debug)]
pub struct TrayError(String);

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TrayError {}

/// The dot's colour: the app's accent (`gargouille-ui`'s primary).
const ACCENT: [u8; 4] = [0x38, 0x71, 0xe1, 0xff];

/// The icon: the app's, small.
const ICON: &[u8] = include_bytes!("../assets/tray.png");

/// The icon's pixels, RGBA, and its side; with a dot in its corner when something needs the user.
fn icon_pixels(needs_you: bool) -> Result<(Vec<u8>, u32), TrayError> {
    let decoder = png::Decoder::new(std::io::Cursor::new(ICON));
    let mut reader = decoder.read_info().map_err(|error| TrayError(error.to_string()))?;
    let mut pixels = vec![0; reader.output_buffer_size().unwrap_or_default()];
    let info = reader
        .next_frame(&mut pixels)
        .map_err(|error| TrayError(error.to_string()))?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight || info.width != info.height {
        return Err(TrayError("the tray icon is not square 8-bit RGBA".to_owned()));
    }
    pixels.truncate(info.buffer_size());
    if needs_you {
        dot(&mut pixels, info.width);
    }
    Ok((pixels, info.width))
}

/// The dot that says something needs the user: a quarter of the icon across, in its top right
/// corner, the app's accent in a white ring so it reads on dark and light bars.
fn dot(pixels: &mut [u8], side: u32) {
    let side = i64::from(side);
    let radius = side / 8;
    let ring = radius + side / 32 + 1;
    let (cx, cy) = (side - ring - 1, ring + 1);
    for y in 0..side {
        for x in 0..side {
            let distance = (x - cx).pow(2) + (y - cy).pow(2);
            let colour: Option<[u8; 4]> = if distance <= radius.pow(2) {
                Some(ACCENT)
            } else if distance <= ring.pow(2) {
                Some([0xff, 0xff, 0xff, 0xff])
            } else {
                None
            };
            if let Some(colour) = colour {
                let at = usize::try_from((y * side + x) * 4).unwrap_or_default();
                if let Some(pixel) = pixels.get_mut(at..at + 4) {
                    pixel.copy_from_slice(&colour);
                }
            }
        }
    }
}

/// The system's tray.
pub struct SystemTray {
    icon: tray_icon::TrayIcon,
    /// The app's name, which the tooltip starts with.
    name: String,
    /// What the tray shows, once all of it was taken: a change not taken is tried again.
    shown: Option<TrayMenu>,
}

/// What hovering the icon says: the app's name, then `status`. A `StatusNotifierItem`'s tooltip
/// (`linux`) has the name as its title already: `status` alone.
fn tooltip(name: &str, status: &str, linux: bool) -> String {
    match (linux, status.is_empty()) {
        (true, _) => status.to_owned(),
        (false, true) => name.to_owned(),
        (false, false) => format!("{name} · {status}"),
    }
}

impl fmt::Debug for SystemTray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemTray").finish_non_exhaustive()
    }
}

impl SystemTray {
    /// Shows the icon, its menu empty until [`Tray::show`]. What the user chooses in the menu,
    /// and a click on the icon (`None`), reach `chosen`, from any thread.
    ///
    /// Call it on the thread running the app's event loop (macOS and Windows need it).
    ///
    /// # Errors
    ///
    /// When the platform refuses the icon.
    pub fn new(name: &str, chosen: impl Fn(Option<String>) + Send + Sync + 'static) -> Result<Self, TrayError> {
        let chosen = std::sync::Arc::new(chosen);
        let on_menu = std::sync::Arc::clone(&chosen);
        tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(
            move |event: tray_icon::menu::MenuEvent| on_menu(Some(event.id.0)),
        )));
        // A StatusNotifierItem's primary click opens the window, as the desktop expects; on macOS
        // and Windows a click opens the menu.
        tray_icon::TrayIconEvent::set_event_handler(Some(move |event: tray_icon::TrayIconEvent| {
            if cfg!(target_os = "linux")
                && let tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = event
            {
                chosen(None);
            }
        }));
        let (pixels, side) = icon_pixels(false)?;
        let icon = tray_icon::Icon::from_rgba(pixels, side, side).map_err(|error| TrayError(error.to_string()))?;
        let builder =
            tray_icon::TrayIconBuilder::new()
                .with_id(name)
                .with_tooltip(tooltip(name, "", cfg!(target_os = "linux")));
        // A StatusNotifierItem's title names the app (its tooltip's title); on macOS a title
        // would be drawn beside the icon in the menu bar.
        let builder = if cfg!(target_os = "linux") {
            builder.with_title(name)
        } else {
            builder
        };
        let icon = builder
            .with_icon(icon)
            .with_menu(Box::new(tray_icon::menu::Menu::new()))
            // The menu opens on a click, as a status item's does (macOS, Windows).
            .with_menu_on_left_click(!cfg!(target_os = "linux"))
            .build()
            .map_err(|error| TrayError(error.to_string()))?;
        Ok(Self {
            icon,
            name: name.to_owned(),
            shown: None,
        })
    }
}

impl Tray for SystemTray {
    fn show(&mut self, menu: &TrayMenu) -> Result<(), TrayError> {
        if self.shown.as_ref() == Some(menu) {
            return Ok(());
        }
        let dot_changed = self
            .shown
            .as_ref()
            .is_none_or(|shown| shown.needs_you != menu.needs_you);
        let built = tray_icon::menu::Menu::new();
        for entry in &menu.entries {
            append(&built, entry);
        }
        self.icon.set_menu(Some(Box::new(built)));
        self.icon
            .set_tooltip(Some(tooltip(&self.name, &menu.status, cfg!(target_os = "linux"))))
            .map_err(|error| TrayError(error.to_string()))?;
        if dot_changed {
            let (pixels, side) = icon_pixels(menu.needs_you)?;
            let icon = tray_icon::Icon::from_rgba(pixels, side, side).map_err(|error| TrayError(error.to_string()))?;
            self.icon
                .set_icon(Some(icon))
                .map_err(|error| TrayError(error.to_string()))?;
        }
        // Only now: a tooltip or an icon refused is tried again with the next menu.
        self.shown = Some(menu.clone());
        Ok(())
    }
}

/// Adds `entry` to `menu`.
fn append(menu: &dyn Container, entry: &TrayEntry) {
    use tray_icon::menu::{MenuItem, PredefinedMenuItem, Submenu};
    match entry {
        TrayEntry::Header(text) => menu.add(&MenuItem::new(text, false, None)),
        TrayEntry::Action { id, text } => menu.add(&MenuItem::with_id(id.as_str(), text, true, None)),
        TrayEntry::Separator => menu.add(&PredefinedMenuItem::separator()),
        TrayEntry::Submenu { text, entries } => {
            let submenu = Submenu::new(text, true);
            for entry in entries {
                append(&submenu, entry);
            }
            menu.add(&submenu);
        }
    }
}

/// A menu or a submenu, which entries are added to.
trait Container {
    fn add(&self, item: &dyn tray_icon::menu::IsMenuItem);
}

impl Container for tray_icon::menu::Menu {
    fn add(&self, item: &dyn tray_icon::menu::IsMenuItem) {
        let _ = self.append(item);
    }
}

impl Container for tray_icon::menu::Submenu {
    fn add(&self, item: &dyn tray_icon::menu::IsMenuItem) {
        let _ = self.append(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tooltip_names_the_app_once() {
        assert_eq!(tooltip("Gargouille", "", false), "Gargouille");
        assert_eq!(tooltip("Gargouille", "2 need you", false), "Gargouille · 2 need you");
        // A StatusNotifierItem's tooltip has the app's name as its title already.
        assert_eq!(tooltip("Gargouille", "2 need you", true), "2 need you");
    }

    #[test]
    fn the_icon_is_square_rgba_and_the_dot_marks_its_corner() {
        let (plain, side) = icon_pixels(false).unwrap();
        assert_eq!(plain.len(), (side * side * 4) as usize);
        let (dotted, _) = icon_pixels(true).unwrap();
        assert_ne!(plain, dotted, "the dot shows");
        let corner = |pixels: &[u8]| {
            let (x, y) = (side - side / 8 - 3, side / 8 + 3);
            let at = ((y * side + x) * 4) as usize;
            pixels[at..at + 4].to_vec()
        };
        assert_eq!(corner(&dotted), ACCENT, "the dot is in the top right corner");
        let bottom_left = ((side - 1) * side * 4) as usize;
        assert_eq!(
            plain[bottom_left..bottom_left + 4],
            dotted[bottom_left..bottom_left + 4],
            "the rest is the icon"
        );
    }
}
