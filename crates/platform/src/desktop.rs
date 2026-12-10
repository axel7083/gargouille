//! What Gargouille asks of the desktop to run in the background: its tray icon, whether the
//! desktop shows one, running with no window and starting at login. The app asks through [`Desktop`], so its tests use a fake.

use std::future::Future;
use std::pin::Pin;

use crate::AppIdentity;
use crate::login::{self, Grant};
use crate::tray::{SystemTray, Tray, TrayError};

/// A future the app awaits off its UI thread.
pub type Asked<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What is chosen in the tray: an entry's id, or `None` for a click on the icon itself.
pub type Chosen = Box<dyn Fn(Option<String>) + Send + Sync>;

/// The desktop Gargouille runs on.
pub trait Desktop: Send + Sync {
    /// Shows the tray icon named `name`; what the user chooses reaches `chosen`, from any thread.
    /// Called on the thread of the app's event loop.
    ///
    /// # Errors
    ///
    /// When the platform refuses the icon.
    fn tray(&self, name: &str, chosen: Chosen) -> Result<Box<dyn Tray>, TrayError>;

    /// Whether the desktop shows tray icons now: always on macOS and Windows; on Linux when a
    /// `StatusNotifierWatcher` runs (KDE; GNOME with the `AppIndicator` extension).
    fn tray_shown(&self) -> Asked<bool>;

    /// Asks to run with no window (the Background portal on Linux, which lists Gargouille under
    /// the system's background apps), and to start at login or not; `reason` is what the portal
    /// shows. Resolves to what the desktop allows.
    fn run_in_background(&self, at_login: bool, reason: String) -> Asked<Result<Grant, String>>;
}

/// The desktop the app runs on.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemDesktop;

impl Desktop for SystemDesktop {
    fn tray(&self, name: &str, chosen: Chosen) -> Result<Box<dyn Tray>, TrayError> {
        Ok(Box::new(SystemTray::new(name, chosen)?))
    }

    fn tray_shown(&self) -> Asked<bool> {
        Box::pin(tray_shown())
    }

    fn run_in_background(&self, at_login: bool, reason: String) -> Asked<Result<Grant, String>> {
        Box::pin(async move { login::run_in_background(&AppIdentity::GARGOUILLE, at_login, &reason).await })
    }
}

/// Whether a `StatusNotifierWatcher` owns its name on the session bus.
#[cfg(target_os = "linux")]
async fn tray_shown() -> bool {
    use ashpd::zbus;
    let Ok(bus) = zbus::Connection::session().await else {
        return false;
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(&bus).await else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher") else {
        return false;
    };
    dbus.name_has_owner(name).await.unwrap_or(false)
}

/// macOS and Windows always show tray icons: nothing to ask.
#[cfg(not(target_os = "linux"))]
fn tray_shown() -> std::future::Ready<bool> {
    std::future::ready(true)
}
