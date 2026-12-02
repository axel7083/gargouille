# Design

The app looks the same everywhere because features never draw their own components: they use
`gargouille-ui`, which builds on gpui-kit and its theme. A component missing from here is added
here, with its story, before a feature uses it.

## Rules

| Rule | Enforced by |
|---|---|
| Colours come from theme roles (`cx.theme().border`), sizes from rem helpers (`p_4`, `gap_2`) | clippy `disallowed-methods` |
| Every component renders with an element id, an accessibility role and, when it has a name, a label: the interaction tests find elements by them | review, interaction tests |
| Every component state has a story; the visual tests compare it with a reviewed image, light and dark | `cargo xtask visual` |
| Every string a user sees comes from `locales/ui.yml` | interaction test `every_label_comes_from_the_translations` |
| An item's kind and state become a picture in one place: `ItemIcon`; its state becomes a word in one place: `StateBadge` | review |

## Components

| Component | For | Notes |
|---|---|---|
| `Card` | A bordered group of related content: an item's sections | Role `Group`, labelled |
| `MetaLabel` | Secondary text: who, when, where from | Muted, extra small |
| `ListRow` | One row of a list: icon, title, a meta line, trailing badges | Always `LIST_ROW_HEIGHT` rems high, so virtual lists can draw only what is visible; role `ListItem`, selected state for assistive technology |
| `ItemIcon` | What an item is, in the colour of its state | Pull request (open, draft, merged, closed), issue, ticket |
| `StateBadge` | An item's state as a word | Role `Status` |
| `EmptyState` | A place with nothing in it, and what to do about it | Role `Status` |

## Icons

gpui-kit embeds the icons its own components use. The others come from the same Lucide set,
selected one by one in `gargouille_ui::Assets` (`icon_assets!`), so the app embeds only what it
draws. Register `gargouille_ui::Assets`, never gpui-kit's alone.
