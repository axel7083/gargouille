# Overlays

Part of the [design system](../../design.md). Components follow a shadcn-svelte page and build on gpui-kit; read the [rules](../rules.md) first.

Every menu of the app is a `Menu`, shown by a `DropdownMenu` or a `ContextMenu`, so they all look
and behave the same. Every link and card has a `ContextMenu`.

A popup opened from a button (a `DropdownMenu`'s menu, a `Popover`) stays inside the window and at
its button: on the side it prefers (under it, or over it for `PopoverSide::Above`) where it fits,
on the other side where it fits only there or has more room there; along the button's edge, it is
shifted into the window where it would cross it (shadcn-svelte's `avoidCollisions`: flip, then
shift). Its side is chosen as it opens, from its measured size, and kept while it is open, so it
doesn't jump as it changes; it is no taller than the room on that side, and what it holds scrolls
(a window made smaller while it is open shifts it, over its button if it must). gpui-kit's popup
host can't flip on its own yet: the kit chooses the side for it
([#841](https://github.com/axel7083/gargouille/issues/841)). A `ContextMenu` opens at the pointer and is shifted into the window. A
popover its owner anchors (`Popover::anchored`) is placed by its owner, `within` its room.

Whatever floats over other content takes the pointer over all of its box (what it holds, the room
between, its padding): what is under it gets no hover, click, right click or wheel. gpui-kit's
popups, menus, dialogs, sheets and notifications do it themselves; what the kit lays over content
on its own (the `SelectionBar` over its list's foot, a `SearchList`'s results hanging under its
field) occludes its box (gpui's `occlude`), never a check of the pointer's position in what is
under it. A tooltip, which holds nothing to act on, and a decoration (a strip's fade, a badge's
mark) take nothing.

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Menu`, `MenuItem` | The entries of a menu: an icon, a label, its key binding | [Dropdown Menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu) | header (a title over the entries after it, not an entry itself: no `menuitem` role, named by its text), separator, checked (the check in the icon's place; at the end of every entry of a menu where an option has an icon, which would hide it), disabled, destructive, link, submenu, switch (a setting on or off: its label, then a switch; choosing it switches it), description (a second, quieter line: what it does, or why it can't be used; a long one wraps at the side panel's width (`Width::Side`), the menu widening up to it; a described entry's label longer than the menu still runs past it, [#861](https://github.com/axel7083/gargouille/issues/861); drawn only, not yet its accessible description, [#706](https://github.com/axel7083/gargouille/issues/706)) |
| `DropdownMenu` | A `Button` opening a `Menu` (a caret unless it is an icon alone) | [Dropdown Menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu) | under its button, its start edges aligned; placed as every popup is (above) |
| `ContextMenu` | A `Menu` on right click, and on Shift+F10 when what it wraps has the focus, or is the selected option of a focused `ListBox` | [Context Menu](https://www.shadcn-svelte.com/docs/components/context-menu) | |
| `CommandPalette`, `FocusCommandPalette` | The field that finds commands and items, in the title bar's middle (`TitleBar::center`), always in sight | [Command](https://www.shadcn-svelte.com/docs/components/command), VS Code's command center | a `SearchList` hanging from its field, over the window, nothing dimmed, never lower than the window (the list scrolls, the count stays in sight); its keys at the field's end while closed, Esc's while open. The app binds its keys (Ctrl+K, Ctrl+Shift+P; Cmd on macOS) to `FocusCommandPalette`. Escape empties, then leaves, the focus back where it was before the keys or the click; when a result opens something (an item in a tab), its owner closes it with `SearchListState::dismiss_to`, the focus on what opened. The `TitleBar` holds it on every platform, and the app draws it in every window |
| `Popover` | Content floating by a `Button`: a small form, display options | [Popover](https://www.shadcn-svelte.com/docs/components/popover) | anchored (opened by its owner at a place); kept `within` a room of the window, no wider than it; its surface (the theme's popover look, `Space::Md` around what it holds) is the kit's own, so it is measured as it opens; placed as every popup is (above) |
| `SuggestionList`, `Suggestion` | Choices offered for what is typed in a field: items after `@`, commands after `/`, people | The list of a [Combobox](https://www.shadcn-svelte.com/docs/components/combobox), in an anchored `Popover` at the trigger | each choice an `Item` of size `Xs` that is an `option`: the field keeps the focus and its arrows move the selection; a click picks; more on their way (`waiting`): a row under the choices, outside their list box and its scroll, a spinner and a muted text, a status; a hint under it; past eight choices, they scroll; over its field's island, no wider than it; an item's source mark beside its icon |
| `InfoTip` | What a count or a label leaves out: an ⓘ, muted, with a tooltip ("1 of them ruled out by your rules") | [Tooltip](https://www.shadcn-svelte.com/docs/components/tooltip) | at rest, hovered, focused; a toggletip: one tab stop, a button named by its text, its tooltip on hover and while it has the focus, from the keyboard or a click (touch has no hover), Escape hides it; a click goes no further; the tooltip wraps at the side panel's width |
| `HoverCard` | What something is, while the pointer rests on it: an item's `ItemCard` over its reference | [Hover Card](https://www.shadcn-svelte.com/docs/components/hover-card) | one open and close delay for the whole app; a menu opening in its window (a context menu or a `DropdownMenu`, its trigger's or another, from the pointer or the keyboard) closes the card at once, and none opens while one is open; once it closes, none comes back by itself: a card opens as any does, the pointer moving onto its trigger and resting there for the delay (after a key, gpui hovers nothing until the pointer moves). Its open state is its own, on gpui-kit's `Popup`, until gpui-kit's hover card can be closed from outside ([#915](https://github.com/axel7083/gargouille/issues/915)) |
| `Dialog` (`open_dialog`) | A task that needs the window alone | [Dialog](https://www.shadcn-svelte.com/docs/components/dialog) | a description, a body, actions (the primary one last). Enter on a focused action closes it without running that action, until it takes `AlertDialog`'s fix ([#785](https://github.com/axel7083/gargouille/issues/785)) |
| `AlertDialog` (`open_alert_dialog`) | A question to answer before going on: a title, the consequence, Cancel and a verb | [Alert Dialog](https://www.shadcn-svelte.com/docs/components/alert-dialog) | destructive. Enter or Space on a focused button presses it (Cancel cancels); Enter elsewhere in it confirms, Escape cancels. Closed, at once, the focus goes back to what had it when it opened ([WAI-ARIA dialog](https://www.w3.org/WAI/ARIA/apg/patterns/alertdialog/)), its ring when a key closed it; a confirm that removes that (a row's Delete) names where the focus goes instead (`after_confirm_focus`), and a confirm handler that moves the focus keeps it there |
| `Sheet` (`open_sheet`) | A panel over the side of the window | [Sheet](https://www.shadcn-svelte.com/docs/components/sheet) | |
| `Notification` (`push_notification`) | A message that comes and goes; one that must stay is an `Alert` | [Sonner](https://www.shadcn-svelte.com/docs/components/sonner) | `Info`, `Success`, `Warning`, `Destructive`; a title |
