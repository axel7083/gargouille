# Actions

Part of the [design system](../../design.md). Components follow a shadcn-svelte page and build on gpui-kit; read the [rules](../rules.md) first.

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Button` | An action: a label, an icon and a label, or an icon alone (its label becomes the tooltip) | [Button](https://www.shadcn-svelte.com/docs/components/button) | `Primary` (the one commitment of a place), `Secondary`, `Outline` (default), `Ghost`, `Destructive`, `Link`; `Sm`, `Md`, `Lg`; disabled, loading, selected; `shortcut`: the keys bound to an action, after its tooltip in the platform's symbols ("Hide the inbox  Ctrl+B"), a rebinding shown without more; `track_focus`: its owner's focus handle, so the owner can give it the focus (the action of an empty place once the tab that had it closed): a handle the button alone tracks, kept in the owner's state, not made per render nor tracked by another element |
| `ButtonGroup` | Buttons joined into one control | [Button Group](https://www.shadcn-svelte.com/docs/components/button-group) | horizontal or vertical |
| `Toggle` | A button that stays pressed: a filter, a view option | [Toggle](https://www.shadcn-svelte.com/docs/components/toggle) | ghost or outline; checked, disabled; icon alone |
| `ToggleGroup` | Several filters, or one choice among a few | [Toggle Group](https://www.shadcn-svelte.com/docs/components/toggle-group) | single, segmented, outline |
| `Kbd` | A keyboard shortcut, as the platform writes it | [Kbd](https://www.shadcn-svelte.com/docs/components/kbd) | |
| `Link` | A way out of the app: a web page, documentation. Inside the app, a `Button` | [Button, link](https://www.shadcn-svelte.com/docs/components/button) | |
| `TextLink` | Something named in a line of text, leading to it inside the app: a person, a branch, a reference | The inline anchor of [Typography](https://www.shadcn-svelte.com/docs/components/typography) | the text's step, a step heavier; `mono` for identifiers; underlined on hover and keyboard focus; a tab stop, Enter opens it (a link: Space does not); its `context_menu` on right click; without a click, plain text out of the tab order; `cut`: it gives way to what follows it on its line, cut where its `Cut` says, whole in a tooltip under the pointer and while the keyboard is on it (Escape hides it); its text is clipped inside it, so its focus ring shows whole (story `text-link-cut-focused`) |
