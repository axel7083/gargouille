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

## Foundations

Every size comes from `gargouille_ui::tokens`. Tokens are written in pixels at the base font size
and stored in rems, so the whole interface scales with the base.

| Token | Values (pixels at the base) | Use |
|---|---|---|
| Base font size | 14 | The rem: the theme's font size, every window's rem |
| `Space` | `Xxs` 2, `Xs` 4, `Sm` 8, `Md` 12, `Lg` 16, `Xl` 24, `Xxl` 32 | Padding, gaps, margins: `.p(Space::Lg).gap(Space::Sm)` |
| `Typography` | `Xs` 11/16, `Sm` 12/16, `Md` 14/20, `Lg` 16/24, `Xl` 20/28, `Mono` 13/20 (size/line height) | `.typography(Typography::Md)`; the weight is set where the text is used (below) |
| `Radius` | `Sm` 3, `Md` 4, `Lg` 8, `Xl` 10, `Full` | `Sm` inside controls, `Md` controls, `Lg` cards, popovers and menus, `Xl` islands and dialogs, `Full` pills and circles only |
| `Width` | `ListPane` 420 | Regions of the window |
| `Density` | `Compact` (default), `Comfortable` | The components' default `Size` (`Medium`, `Large`) and row heights: `OneLine` 28 or 32, `TwoLines` 44 or 52 |

Text, by use:

| Use | Step | Weight |
|---|---|---|
| Body text | `Md` | normal |
| Secondary text: who, when, where from | `Sm` | normal, muted foreground |
| A label above a field, a column header | `Sm` | medium |
| A section title | `Md` | semibold |
| A panel or dialog title | `Lg` | semibold |
| A page title | `Xl` | semibold |
| Identifiers, shortcuts, code | `Mono` | normal |

The fonts are bundled, so no system font changes how it looks: Inter Regular, Medium and SemiBold,
and JetBrains Mono (`crates/ui/assets/fonts`, SIL Open Font License).

The look is JetBrains' Islands: the window is a canvas, and each region of it (the list, an
item, a dock) is an `Island` on it, rounded (`Radius::Xl`), without a border, `Space::Xs` from
the next. The status bar and the window's own toolbars sit on the canvas, without borders. The
colours are the Islands Dark and Light themes' (intellij-community, Apache-2.0): a canvas lighter
than the islands in dark, darker in light; selection and the chosen tab in a tinted blue; one
accent blue. `gargouille_ui::theme` sets them on gpui-kit's theme roles, and keeps the canvas and
island colours gpui-kit has no role for (`ActiveSurfaces`).

Colours are the theme's roles, in background and foreground pairs (`primary`,
`primary_foreground`; `muted`, `muted_foreground`; …). A colour Gargouille adds is a theme role
too, never a literal. Shadows only for what floats above the window: popovers, menus,
notifications, dialogs, sheets.

## Rules

| Rule | Enforced by |
|---|---|
| Colours come from theme roles (`cx.theme().border`); no `px`, `rems` or raw colour outside the tokens | clippy `disallowed-methods` |
| Sizes come from the tokens, never from numbered helpers (`p_4`, `gap_2`, `w_64`, `text_sm`, `rounded_md`) | `cargo xtask check-ui` |
| The app uses gpui-kit's components only through `gargouille-ui` | `cargo xtask check-ui`; the app's files not moved yet are listed in `xtask/src/ui_check.rs`, exempt from this rule and the one above until they move |
| Every component renders with an element id, an accessibility role and, when it has a name, a label: the interaction tests find elements by them | review, interaction tests |
| Every component has stories for its variants, sizes and states; the visual tests compare each with a reviewed image, light and dark | test `every_component_has_a_story`, `cargo xtask visual` (a missing or orphan image fails) |
| Every string a user sees comes from `locales/ui.yml` | interaction test `every_label_comes_from_the_translations` |
| An item's kind and state become a picture in one place: `ItemIcon`; its state becomes a word in one place: `StateBadge` | review |

## Components

The components below come before the catalogue and are being rebuilt on the foundations
([#110](https://github.com/axel7083/gargouille/issues/110)).

| Component | For | Notes |
|---|---|---|
| `Card` | A bordered group of related content: an item's sections | Role `Group`, labelled |
| `MetaLabel` | Secondary text: who, when, where from | `Typography::Sm`, muted |
| `ListRow` | One row of a list: icon, title, a meta line, trailing badges | The density's `TwoLines` height, so virtual lists can draw only what is visible; role `ListItem`, selected state for assistive technology |
| `ItemIcon` | What an item is, in the colour of its state | Pull request (open, draft, merged, closed), issue, ticket |
| `StateBadge` | An item's state as a word | Role `Status` |
| `EmptyState` | A place with nothing in it, and what to do about it | Role `Status` |

## Icons

gpui-kit embeds the icons its own components use. The others come from the same Lucide set,
selected one by one in `gargouille_ui::Assets` (`icon_assets!`), so the app embeds only what it
draws. Register `gargouille_ui::Assets`, never gpui-kit's alone.
