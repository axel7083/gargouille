//! The Notifications page, as round 8 chose it ("Notifications A"): what Gargouille does in the
//! background, each a row with its switch, and pausing notifications. What the desktop refused
//! shows under them.

use std::time::Duration;

use gargouille_ui::tokens::ControlSize;
use gargouille_ui::{
    Alert, AlertVariant, Button, DropdownMenu, Empty, IconName, Item, ItemGroup, ItemSize, Menu, MenuItem, Switch,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, TestSupportExt as _, div};

use super::layout::{form_section, page, surface};
use super::page::eid;
use crate::background::Background;
use crate::notifications::{NotificationSettings, OnClose};
use crate::text;

/// A row: its title, what it means when `described`, a switch that changes the settings as
/// `change` does.
fn switch_row(
    id: &'static str,
    described: bool,
    background: &Entity<Background>,
    on: bool,
    enabled: bool,
    change: impl Fn(NotificationSettings, bool) -> NotificationSettings + 'static,
) -> Item {
    let title = text(&format!("settings.notifications.{id}"));
    let row = Item::new(eid("notifications", id))
        .size(ItemSize::Sm)
        .title(title.clone());
    let row = if described {
        // macOS says Cmd+Q, and the menu bar.
        let key = if cfg!(target_os = "macos") && id == "keep_running" {
            format!("settings.notifications.{id}.description_mac")
        } else {
            format!("settings.notifications.{id}.description")
        };
        row.description(text(&key))
    } else {
        row
    };
    let background = background.clone();
    row.action(
        Switch::new(eid("notifications-switch", id), title)
            .label_hidden(true)
            .checked(on)
            .disabled(!enabled)
            .on_change(move |on, _, cx| {
                background.update(cx, |background, cx| {
                    let settings = change(background.notifications(), *on);
                    background.set_notifications(settings, cx);
                });
            }),
    )
}

/// The Notifications page.
pub(super) fn notifications(cx: &App) -> AnyElement {
    let Some(background) = Background::global(cx) else {
        return Empty::new(
            "notifications-none",
            IconName::Bell,
            text("settings.section.notifications"),
        )
        .into_any_element();
    };
    let running = background.read(cx);
    let settings = running.notifications();
    let rows = ItemGroup::new("background-rows", text("settings.notifications.background"))
        .item(switch_row(
            "keep_running",
            true,
            &background,
            settings.keeps_running(),
            true,
            |settings, on| NotificationSettings {
                on_close: if on { OnClose::KeepRunning } else { OnClose::Quit },
                ..settings
            },
        ))
        .item(switch_row(
            "open_at_login",
            false,
            &background,
            settings.open_at_login,
            true,
            |settings, on| NotificationSettings {
                open_at_login: on,
                ..settings
            },
        ))
        .item(switch_row(
            "start_in_background",
            true,
            &background,
            settings.start_in_background,
            settings.open_at_login,
            |settings, on| NotificationSettings {
                start_in_background: on,
                ..settings
            },
        ))
        .item(switch_row(
            "tray",
            true,
            &background,
            settings.tray,
            true,
            |settings, on| NotificationSettings { tray: on, ..settings },
        ));
    let mut in_background = div()
        .flex()
        .flex_col()
        .gap(gargouille_ui::tokens::Space::Sm)
        .child(surface(
            "background",
            text("settings.notifications.background"),
            rows,
            cx,
        ));
    if let Some(refused) = refusal(running, settings) {
        in_background = in_background.child(warning("background-refused", refused));
    }

    let delivery = ItemGroup::new("delivery-rows", text("settings.notifications.delivery"))
        .item(pause_row(&background, running.is_paused()));

    let file = (!running.notifications_saved()).then(|| {
        warning(
            "notifications-file-refused",
            text("settings.notifications.file_refused"),
        )
    });
    page(
        "notifications-page",
        text("settings.section.notifications"),
        file.into_iter().chain([
            form_section("background", text("settings.notifications.background"), in_background),
            form_section(
                "delivery",
                text("settings.notifications.delivery"),
                surface("delivery", text("settings.notifications.delivery"), delivery, cx),
            ),
        ]),
    )
    .into_any_element()
}

/// A warning on the page, `said`. The kit's alert says nothing to assistive technology: its
/// wrapper does.
pub(super) fn warning(id: &'static str, said: SharedString) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Alert)
        .aria_label(said.clone())
        .child(Alert::new(eid(id, "alert"), AlertVariant::Warning, said))
        .into_any_element()
}

/// Pausing notifications: what is paused, and a menu to pause or resume.
fn pause_row(background: &Entity<Background>, paused: bool) -> Item {
    let background = background.clone();
    let pause = DropdownMenu::new(
        Button::new(
            "notifications-pause-value",
            if paused {
                text("settings.notifications.paused")
            } else {
                text("settings.notifications.not_paused")
            },
        )
        .size(ControlSize::Sm),
        move |_, _| {
            let pause = |label: &str, how_long: Option<Duration>| {
                let background = background.clone();
                MenuItem::new(text(label)).on_click(move |_, _, cx| {
                    background.update(cx, |background, cx| background.pause(how_long, cx));
                })
            };
            let menu = Menu::new()
                .item(pause("tray.pause.hour", Some(Duration::from_hours(1))))
                .item(pause("tray.pause.hours", Some(Duration::from_hours(8))));
            if paused {
                menu.item(pause("tray.resume", None))
            } else {
                menu
            }
        },
    );
    Item::new("notifications-pause")
        .size(ItemSize::Sm)
        .title(text("settings.notifications.pause"))
        .description(text("settings.notifications.pause.description"))
        .action(pause)
}

/// What the desktop did not allow, as the page says it: nothing when it allowed what was asked,
/// or was not asked yet.
fn refusal(background: &Background, settings: NotificationSettings) -> Option<SharedString> {
    match background.grant()? {
        Err(error) => Some(
            rust_i18n::t!("settings.notifications.unasked", error = error)
                .into_owned()
                .into(),
        ),
        Ok(grant) if !grant.background && settings.runs_in_background() => Some(text("settings.notifications.refused")),
        Ok(grant) if settings.open_at_login && !grant.at_login => Some(text("settings.notifications.no_login")),
        Ok(_) => None,
    }
}
