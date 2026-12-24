# Design

The app looks the same everywhere because features never draw their own components: they use
`gargouille-ui`, which builds on gpui-kit and its theme. A component missing from here is added
here, with its stories, before a feature uses it.

## References

- **Quality bar:** [shadcn-svelte](https://www.shadcn-svelte.com/docs/components). Each component
  names the shadcn-svelte page it follows.
- **Rules and tokens:** [gpui-kit's design guide](https://gpui-kit.com/docs/design-guides/) and
  its token scales.
- **Names:** gpui-kit's when it has the component, shadcn-svelte's otherwise.

## Topics

- [Foundations](design/foundations.md): tokens (space, type, radius, width), text by use, fonts, theme, colours, motion
- [Rules](design/rules.md): what every component follows and what enforces it; read before any component change
- [Actions](design/components/actions.md): `Button`, `Toggle`, `Kbd`, links
- [Display](design/components/display.md): labels, avatars, badges, markdown, loading and empty states
- [Forms](design/components/forms.md): inputs, selects, checkboxes, search lists
- [Overlays](design/components/overlays.md): popovers, menus, dialogs, sheets, tooltips, notifications
- [Navigation](design/components/navigation.md): tabs, rail, sidebar, lists, tree, a page's part found, selection
- [Layout](design/components/layout.md): the window, title bar, panels, documents, resizing
- [Items](design/components/items.md): an item's icon, state, row, details, linked items
- [Conversation](design/components/conversation.md): messages, composer, trace, plan, questions
- [Review](design/components/review.md): diff, file tree, threads, finishing a review
- [Icons](design/icons.md): which icon means what, how icons are registered

## Where to start for a task

- A new component: [rules](design/rules.md), [foundations](design/foundations.md), then its family.
- A layout or sizing bug: [foundations](design/foundations.md), [rules](design/rules.md), then the component's family.
- A new screen: the families it draws from, with [layout](design/components/layout.md).
- Colours, fonts, theme or motion: [foundations](design/foundations.md).
- An icon: [icons](design/icons.md).

## Components

Each component follows a shadcn-svelte page and builds on gpui-kit. A control takes the density's
`ControlSize` unless given one; a component that has a name takes it as its accessible label.
Every component has a row, in its family's file, with its known gaps.
