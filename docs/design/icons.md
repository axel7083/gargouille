# Icons

Part of the [design system](../design.md).

gpui-kit embeds the icons its own components use. The others come from the same Lucide set,
selected one by one in `gargouille_ui::Assets` (`icon_assets!`), so the app embeds only what it
draws. Register `gargouille_ui::Assets`, never gpui-kit's alone.

One icon per action, everywhere: `Pencil` renames (a session, a view), `Power` ends a session for
good (closing it, not stopping a turn), `Trash` deletes, `Close` closes a tab or a dialog.
