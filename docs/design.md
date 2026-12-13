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
| `Width` | `Sidebar` 240, `Side` 320 (the list beside the rail), `Margin` 400, `ListPane` 420, `Dialog` 480, `Sheet` 560, `Reading` 760 (about 80 characters a line), `Page` 1100 (a page of rows: settings, a form), `RowTitle` 360, `RowSummary` 200 and `RowBrief` 120 (the narrowest a row's lines, and the agent's headline on it, get before its facts give way) | Regions of the window, dialogs and sheets; a row's narrowest |
| `ControlSize` | `Sm`, `Md`, `Lg` | A control's text, icon, padding and hit target together |
| `Tone` | `Default`, `Muted`, `Primary`, `Success`, `Warning`, `Danger`, `Info`, `Done` (merged, the colour of a merged change) | What a colour says, the same on an icon (`IconTone`), a word or a mark: a theme role; a word takes `text_color` (the accent as the link's colour, which reads as small text) |
| `Density` | `Compact` (default), `Comfortable` | The controls' default `ControlSize` (`Md`, `Lg`) and row heights: `OneLine` 28 or 32, `TwoLines` 44 or 52 |

Text, by use:

| Use | Step | Weight |
|---|---|---|
| Body text | `Md` | normal |
| Secondary text: who, when, where from (`Label::secondary`) | `Sm` | normal, muted foreground |
| A label above a field, a column header | `Sm` | medium |
| A section title | `Md` | semibold |
| A panel or dialog title | `Lg` | semibold |
| A page title | `Xl` | semibold |
| Identifiers, shortcuts, code | `Mono`, in the user's code font: `Label::code(text)`, `.code_font(cx)` | normal |

The fonts are bundled, so no system font changes how it looks: Inter Regular, Medium and SemiBold,
JetBrains Mono, and Gargouille Emoji, a subset of Noto Color Emoji for reactions
(`crates/ui/assets/fonts`, SIL Open Font License). The code font is the user's choice
(`theme::set_code_font`, any installed monospace family: `theme::monospace_families`), JetBrains
Mono by default. On macOS, Core Text refuses a font of colour
bitmaps only, so reactions there are in the system's Apple Color Emoji.

The look is JetBrains' Islands: the window is a canvas, and each region of it (the list, an
item, a dock) is an `Island` on it, rounded (`Radius::Xl`), without a border, `Space::Xs` from
the next. The status bar and the window's own toolbars sit on the canvas, without borders. The
colours are the Islands Dark and Light themes' (intellij-community, Apache-2.0): a canvas lighter
than the islands in dark, darker in light; selection and the chosen tab in a tinted blue; one
accent blue. `gargouille_ui::theme` sets them on gpui-kit's theme roles, and keeps the canvas and
island colours gpui-kit has no role for (`ActiveSurfaces`).

Colours are the theme's roles, in background and foreground pairs (`primary`,
`primary_foreground`; `muted`, `muted_foreground`; …). A colour Gargouille adds is a theme role
too, never a literal. The app reads the roles it draws with itself (a status line, a failure's
text) through `ActiveColors` (`cx.colors().danger`), never gpui-kit's `ActiveTheme`. Shadows only for what floats above the window: popovers, menus,
notifications, dialogs, sheets.

Motion follows the system's reduced-motion setting by default: `gpui_kit::init` reads it on
macOS (`NSWorkspace.accessibilityDisplayShouldReduceMotion`) and Windows
(`SPI_GETCLIENTAREAANIMATION`) when the app starts, and on Linux follows the XDG portal's
`org.freedesktop.appearance` `reduced-motion` live. The user's choice over it is
`theme::set_reduce_motion_preference` (`ReduceMotionPreference::System`, `Reduce`, `Allow`,
re-exported from gpui-kit's Base): `System` follows the desktop again, the others override it even
when the value is the same. What moves reads `cx.reduce_motion()`; `cx.set_reduce_motion` is for
tests, as a direct call cannot tell a choice equal to the system's from the system's. Every
animation reads it: gpui's animation element (a `Spinner` and the marker of a row with work
running, a `Skeleton`'s shimmer, a menu or a select opening, a `Sheet`, a `Dialog`, a
`Notification`, a tooltip), Base's springs and transitions, and scroll bounce. With it on, each
shows its end state from its first frame and asks for no other: a spinner holds still, named as
when it turns. The one exception is a text caret's blink, which follows the theme's
`cursor_blink`. The kit adds no motion of its own: a new animation goes through gpui's element
too. The `-moving` stories are drawn with motion on (`stories::moving`), beside their still
twins.

## Rules

| Rule | Enforced by |
|---|---|
| Colours come from theme roles (`cx.theme().border`); no `px`, `rems` or raw colour outside the tokens | clippy `disallowed-methods` |
| Sizes come from the tokens, never from numbered helpers (`p_4`, `gap_2`, `w_64`, `text_sm`, `rounded_md`) | `cargo xtask check-ui` |
| The app uses gpui-kit's components only through `gargouille-ui` | `cargo xtask check-ui`; the app's files not moved yet are listed in `xtask/src/ui_check.rs`, exempt from this rule and the one above until they move |
| Code is drawn in the user's code font (`code_font(cx)`, `Label::code`), never `.typography(Typography::Mono)`, which keeps the bundled family | `cargo xtask check-ui`; the app's files not moved yet are listed in `xtask/src/ui_check.rs` (`MONO_NOT_YET_MOVED`) |
| Every component renders with an element id, an accessibility role and, when it has a name, a label: the interaction tests find elements by them | review, interaction tests |
| Every container and control takes a caller's style (`Styled`): sizing, flex and margins land on its root, as shadcn's `class` does, without a wrapper | review |
| What shows on hover also shows on keyboard focus, and a disabled interaction drops its role and cursor | review, interaction tests |
| A control a click activates is a tab stop that Enter and Space activate, with gpui-kit's focus ring when the keyboard focused it (`keyboard::tab_stop`, `keyboard::activates`). A list is one tab stop, arrows move within (WAI-ARIA listbox pattern): a `ListBox`, the selected option highlighted while it has the keyboard | review, interaction tests |
| Every component has stories for its variants, sizes and states; the visual tests compare each with a reviewed image, light and dark | test `every_component_has_a_story`, `cargo xtask visual` (a missing or orphan image fails) |
| Components know no source by name: a source is data (`SourceIdentity`) given by its crate, so a new source needs no change here | review |
| Every string a user sees comes from `locales/ui.yml` | interaction test `every_label_comes_from_the_translations` |
| An item's kind and state become a picture in one place: `ItemIcon`; its state becomes a word in one place: `StateTag` | review |
| A component showing an item takes its key and reads its entity from the `ItemDirectory` (`live::snapshot`) while it draws, so a change of the item redraws every view showing it and no other; items found in text come from the one `ReferenceResolver` | review, test `live` |
| Every Markdown is a `Markdown`, so a reference reads the same in a conversation, a description and a comment | review |
| Every hover is a `HoverCard`, and an item's is its `ItemCard` | review |
| A part of a conversation that folds (`Trace`, `TraceLine`) keeps its own state from `default_open`, so a long conversation needs no state of its owner's | interaction test `turns` |

## Components

Each component follows a shadcn-svelte page and builds on gpui-kit. A control takes the density's
`ControlSize` unless given one; a component that has a name takes it as its accessible label.

### Actions

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Button` | An action: a label, an icon and a label, or an icon alone (its label becomes the tooltip) | [Button](https://www.shadcn-svelte.com/docs/components/button) | `Primary` (the one commitment of a place), `Secondary`, `Outline` (default), `Ghost`, `Destructive`, `Link`; `Sm`, `Md`, `Lg`; disabled, loading, selected; `shortcut`: the keys bound to an action, after its tooltip in the platform's symbols ("Hide the inbox  Ctrl+B"), a rebinding shown without more; `track_focus`: its owner's focus handle, so the owner can give it the focus (the action of an empty place once the tab that had it closed): a handle the button alone tracks, kept in the owner's state, not made per render nor tracked by another element |
| `ButtonGroup` | Buttons joined into one control | [Button Group](https://www.shadcn-svelte.com/docs/components/button-group) | horizontal or vertical |
| `Toggle` | A button that stays pressed: a filter, a view option | [Toggle](https://www.shadcn-svelte.com/docs/components/toggle) | ghost or outline; checked, disabled; icon alone |
| `ToggleGroup` | Several filters, or one choice among a few | [Toggle Group](https://www.shadcn-svelte.com/docs/components/toggle-group) | single, segmented, outline |
| `Kbd` | A keyboard shortcut, as the platform writes it | [Kbd](https://www.shadcn-svelte.com/docs/components/kbd) | |
| `Link` | A way out of the app: a web page, documentation. Inside the app, a `Button` | [Button, link](https://www.shadcn-svelte.com/docs/components/button) | |
| `TextLink` | Something named in a line of text, leading to it inside the app: a person, a branch, a reference | The inline anchor of [Typography](https://www.shadcn-svelte.com/docs/components/typography) | the text's step, a step heavier; `mono` for identifiers; underlined on hover and keyboard focus; a tab stop, Enter opens it (a link: Space does not); its `context_menu` on right click; without a click, plain text out of the tab order |

### Display

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Label` | Text, in a step of the type scale | [Typography](https://www.shadcn-svelte.com/docs/components/typography) | any `Typography` step and weight; muted |
| `Tag` | A short fact in a pill: a state, a kind | [Badge](https://www.shadcn-svelte.com/docs/components/badge) | `Primary`, `Secondary` (default), `Outline`, `Destructive`, `Success`, `Warning`, `Info`; `Sm`, `Md`, `Lg` |
| `Badge` | A count or a dot on top of something | gpui-kit's badge | count (99+ beyond), dot |
| `Avatar`, `AvatarGroup` | A person, or several overlapping | [Avatar](https://www.shadcn-svelte.com/docs/components/avatar) | initials or a picture (a file on this computer the app keeps), the initials shown until the picture loads and if it cannot; decorative beside a written name; `Sm`, `Md`, `Lg`; a limit before an ellipsis |
| `Separator` | A line between groups | [Separator](https://www.shadcn-svelte.com/docs/components/separator) | horizontal, vertical, with a word |
| `Skeleton` | The shape of something loading | [Skeleton](https://www.shadcn-svelte.com/docs/components/skeleton) | a line of text, a block |
| `Icon` | An icon on its own, in a semantic colour: before a row's problem, on a feed's row | [Lucide](https://lucide.dev) icons, as shadcn-svelte draws them | `Sm`, `Md`, `Lg`; a tone (muted, success, warning, danger…); decorative unless it has a label |
| `Spinner` | Something running for an unknown time; with reduced motion the same mark, still, its name unchanged | [Spinner](https://www.shadcn-svelte.com/docs/components/spinner) | `Sm`, `Md`, `Lg` |
| `Progress` | How far something has got | [Progress](https://www.shadcn-svelte.com/docs/components/progress) | a value, or indeterminate; warning |
| `Empty` | A place with nothing in it, and what to do about it | [Empty](https://www.shadcn-svelte.com/docs/components/empty) | with a description, with an action, with shortcuts (`shortcut`, repeatable: a muted label then its `Kbd`, one centred block under the action; a long label wraps flush left, no wider than the place; a `List` of rows named "label, keys", not tab stops) |
| `Alert` | A message that stays until it no longer applies | [Alert](https://www.shadcn-svelte.com/docs/components/alert) | `Info`, `Success`, `Warning`, `Destructive`; a title, a banner, closable |
| `Hint` | A quiet line about something the user may want to know and can act on, not an error that stops them: what is off and how to turn it on, work that failed and can be tried again | [Alert](https://www.shadcn-svelte.com/docs/components/alert) (`default`) | Not an `Alert` variant: no colour, no wash, no border, muted text and icon (the icon in a `tone` if given: warning for a failure), and an action (`on_action`) beside the close (`on_close`, `{id}-close` as on `Alert`); its text keeps the width, the action wraps under it; a `Status` |
| `SecretValue` | A value kept from sight until asked for: a key, a token | The reveal button of a password [Input](https://www.shadcn-svelte.com/docs/components/input) | dots of a fixed length (its length not told), kept out of the accessibility tree, the group saying it is hidden (`SecretLabels`); an eye asking to show it and to hide it, a tab stop named by what it does; its owner gives the value only once asked (`value`, `on_toggle`), so a secret is read when the user asks to see it; a group named by its value's name; never in `Debug` |
| `KeyValueItem` | One name and its value read on a settings row: an environment variable, a header | An `Item` of size `Sm` (it becomes one for an `ItemGroup`) | its name in the monospace font; under it its note and origin, as a `KeyValueList` row draws them (warning once `modified`); its value at its end (a `SecretValue` for a secret); its reset in sight while modified; its menu in a ⋯ button and on right click |
| `DescriptionList` | Facts as names and values | gpui-kit's description list | beside or above, columns, bordered; a value is a text (`item`) or an element (`entry`: people, labels, links); beside, a name and its value share one height; a text value wraps inside its column (inside a word where it must), its first line beside its name |
| `Item`, `ItemGroup` | A row of content: media, a title and a description (`description`, also its accessible description, said after its name: where a reason its action is off goes), actions at its end, a header above, a footer under it. A list's row, a card, a link | [Item](https://www.shadcn-svelte.com/docs/components/item) | `Default`, `Outline`, `Muted`; `Default`, `Sm`, `Xs` (one line, the row height at least); in the kit (`LinkedItem`), one density row high: one line, small controls, centred without padding above and under; a value at its end before its actions (`value`: monospace, at most half the row, cut and whole in its tooltip, over the row (covering none of the rows after it), on hover and while the keyboard is on the row; `value_element`: a `SecretValue`, a muted word); clickable (a button, or a link), selected, an `option` of a list whose keys are elsewhere (no tab stop), `highlighted` (the focus ring of the option the keys are on), a context menu, actions on hover and focus (all of them, or `hover_action`s after the others, their place kept). Alone and clickable, a tab stop: Enter activates it, Space too when it is a button; in an `ItemGroup`, the group is a list box: one tab stop, Up, Down, Home, End move, Enter or Space activates |
| `Diff` (`unified_patch`, `line_changes`) | A change to files, line by line | gpui-kit's diff, in the tokens | one column or side by side; scrolls past 16 lines; its patch from the old and new text |
| `DiffStat` | A file a change touches: its name, lines added and removed | | given its patch, a click or Enter shows the `Diff` under it; `default_open` |
| `Markdown` | Text written in Markdown: a description, a comment, what an agent says. The items it names show as `ItemChip`s; code, escapes and links with words stay as written. Untrusted: only `http(s)` links open, images show as their alt text, HTML as text (but `<details>`, which folds) | [Typography](https://www.shadcn-svelte.com/docs/components/typography), on gpui-kit's `TextView` | `home`: the item bare references (`#12`, `!7`) are read against |

### Forms

The state of an input, a select or a combobox (`InputState`, `SelectState`, `ComboboxState`) lives
in the view that owns the form; `gargouille-ui` re-exports those types.

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Field` | A control with a label above, a description or an error under it | [Field](https://www.shadcn-svelte.com/docs/components/field) | required, error |
| `FormSection` | A titled part of a form or a settings page: a quiet label with a rule to its right, then its body | [Field set](https://www.shadcn-svelte.com/docs/components/field) and its legend | a group named by its label |
| `FieldRow` | Fields side by side on one row of a form: a board's owner and number | [Field](https://www.shadcn-svelte.com/docs/components/field) | equal shares or one per field; wraps when narrow |
| `Form` | Fields one under the other, and the actions that submit them (the primary one last) | [Field](https://www.shadcn-svelte.com/docs/components/field) | |
| `Input` | One line of text; an icon before, an element after | [Input](https://www.shadcn-svelte.com/docs/components/input), [Input Group](https://www.shadcn-svelte.com/docs/components/input-group) | placeholder, filled, disabled, read only (its look and tab stop kept), secret (masked until its own show and hide button, the mask its own), invalid (its border in the danger colour, what is wrong said by its `Field`, an alert its group also says); `Sm`, `Md`, `Lg` |
| `Textarea` | Several lines of text | [Textarea](https://www.shadcn-svelte.com/docs/components/textarea) | disabled; prose (Tab and Shift+Tab move the focus instead of indenting) |
| `Select` | One choice among many, in a menu: every such choice in the app | [Select](https://www.shadcn-svelte.com/docs/components/select) | placeholder, chosen, disabled; disabled for a reason: the reason is the description of its row (`Item::description`), in sight and said after the row's name, never on hover only. A disabled select takes no focus, so Tab doesn't say it yet ([#723](https://github.com/axel7083/gargouille/issues/723)) |
| `Combobox` | One or several choices found by typing | [Combobox](https://www.shadcn-svelte.com/docs/components/combobox) | single, multiple |
| `Checkbox` | Options that can all be on | [Checkbox](https://www.shadcn-svelte.com/docs/components/checkbox) | checked, indeterminate, disabled |
| `Switch` | An on or off that takes effect at once | [Switch](https://www.shadcn-svelte.com/docs/components/switch) | checked, disabled; its label hidden (named only) when the row it ends says what it switches |
| `RadioGroup` | One choice among a few, all visible | [Radio Group](https://www.shadcn-svelte.com/docs/components/radio-group) | vertical, horizontal |
| `RadioCards`, `RadioCard` | One choice among a few, each a card with a picture of what it chooses: the theme | The choice cards of [Radio Group](https://www.shadcn-svelte.com/docs/components/radio-group), on gpui-kit's headless radio group | side by side, sharing the width; a picture (`preview`, decorative), a line under the name (`description`, also the accessible description); the WAI-ARIA radio group: one tab stop on the chosen card, the arrows move and pick (wrapping, swapped right to left), Space, Enter or a click picks, the chosen card again does nothing; each a radio named by its name, its place in the set, the group horizontal |
| `ThemePreview` | A small picture of the window in a theme, for the card that chooses it | | light, dark (`ThemeMode`) or the system's (`None`, half each); a page and lines in that theme's colours whatever the theme in use; decorative |
| `KeyValueList`, `KeyValueRow` | Names and their values, edited: environment variables, headers | Rows of [Input](https://www.shadcn-svelte.com/docs/components/input)s under column heads | a group named by its label, each row a group named by its name; under a row its note and origin (in the warning colour once `modified`), or what is wrong (its field outlined); at its end reset (modified) or remove (not a `fixed_name`, whose name is read only); a `secret` value masked by the list until its button shows it; add under the rows; every field and button a tab stop, each part's id keyed by its row's state so it keeps its row (and the focus) as rows move; removed, a row gives the focus to the next row, else the previous, else add; reset, to its value; what is wrong an alert its row also says; its owner keeps the states, each handler given the row's index |
| `ArgumentList`, `ArgumentRow` | Words given in order, edited: a command's arguments | Rows of [Input](https://www.shadcn-svelte.com/docs/components/input)s | a list named by its label, each argument a list item, its field named by the label and its place; move up, move down (Alt+Up, Alt+Down in its field, the focus staying; a move button keeps its argument), remove (unless it stays; the focus to the next, else the previous, else add), its note; add, then the line they make (`preview`); its owner reorders the states |
| `ChoiceCard` | One choice as a card: its mark, label, what it means, the key that picks it | The choices of [Questionnaire](https://www.shadcn-svelte.com/docs/components/questionnaire) | one (a dot) or several (a box); selected; a tab stop, Enter or Space picks it |

### Overlays

Every menu of the app is a `Menu`, shown by a `DropdownMenu` or a `ContextMenu`, so they all look
and behave the same. Every link and card has a `ContextMenu`.

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `Menu`, `MenuItem` | The entries of a menu: an icon, a label, its key binding | [Dropdown Menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu) | header, separator, checked, disabled, destructive, link, submenu, switch (a setting on or off: its label, then a switch; choosing it switches it), description (a second, quieter line: what it does, or why it can't be used; drawn only, not yet its accessible description, [#706](https://github.com/axel7083/gargouille/issues/706)) |
| `DropdownMenu` | A `Button` opening a `Menu` (a caret unless it is an icon alone) | [Dropdown Menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu) | |
| `ContextMenu` | A `Menu` on right click, and on Shift+F10 when what it wraps has the focus, or is the selected option of a focused `ListBox` | [Context Menu](https://www.shadcn-svelte.com/docs/components/context-menu) | |
| `Popover` | Content floating by a `Button`: a small form, display options | [Popover](https://www.shadcn-svelte.com/docs/components/popover) | anchored (opened by its owner at a place); kept `within` a room of the window, no wider than it |
| `SuggestionList`, `Suggestion` | Choices offered for what is typed in a field: items after `@`, commands after `/`, people | The list of a [Combobox](https://www.shadcn-svelte.com/docs/components/combobox), in an anchored `Popover` at the trigger | each choice an `Item` of size `Xs` that is an `option`: the field keeps the focus and its arrows move the selection; a click picks; a hint under it; past eight choices, they scroll; over its field's island, no wider than it; an item's source mark beside its icon |
| `InfoTip` | What a count or a label leaves out: an ⓘ, muted, with a tooltip ("1 of them ruled out by your rules") | [Tooltip](https://www.shadcn-svelte.com/docs/components/tooltip) | at rest, hovered, focused; a toggletip: one tab stop, a button named by its text, its tooltip on hover and while it has the focus, from the keyboard or a click (touch has no hover), Escape hides it; a click goes no further; the tooltip wraps at the side panel's width |
| `HoverCard` | What something is, while the pointer rests on it: an item's `ItemCard` over its reference | [Hover Card](https://www.shadcn-svelte.com/docs/components/hover-card) | one open and close delay for the whole app |
| `Dialog` (`open_dialog`) | A task that needs the window alone | [Dialog](https://www.shadcn-svelte.com/docs/components/dialog) | a description, a body, actions (the primary one last) |
| `AlertDialog` (`open_alert_dialog`) | A question to answer before going on: a title, the consequence, Cancel and a verb | [Alert Dialog](https://www.shadcn-svelte.com/docs/components/alert-dialog) | destructive |
| `Sheet` (`open_sheet`) | A panel over the side of the window | [Sheet](https://www.shadcn-svelte.com/docs/components/sheet) | |
| `Notification` (`push_notification`) | A message that comes and goes; one that must stay is an `Alert` | [Sonner](https://www.shadcn-svelte.com/docs/components/sonner) | `Info`, `Success`, `Warning`, `Destructive`; a title |

### Navigation and layout

| Component | For | Follows | Variants and states |
|---|---|---|---|
| `TabBar`, `Tab` | The open things of a window, or the views of a panel; a tab has an icon, a suffix (a count) and a close button | [Tabs](https://www.shadcn-svelte.com/docs/components/tabs) | `Editor`, `Underline` (a few views side by side, joined, are a `ViewSwitch`). A tab list named by its label; every variant follows the [WAI-ARIA tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/), the choice following the keys: the chosen tab is the bar's one tab stop (its close buttons, small round marks, are not tab stops: the chosen tab shows its own, the others while hovered or focused), Left, Right, Home, End choose and focus a tab, Delete (and Backspace on macOS) closes the one focused, the focus staying in the bar: a tab with the focus closed, however (Delete, its close button, its menu), the chosen tab takes it. Given a key (`Tab::key`), a tab keeps its focus when tabs before it close or its menu moves it. A tab keeps its title's width up to `Width::Sidebar`, the title then truncated and whole in its tooltip; past the bar's width the strip scrolls (wheel, Shift+wheel, trackpad) behind a fade at the cut edge, the chosen tab brought into view when the choice changes, the trailing part pinned |
| `ViewSwitch` | A few views of one thing, one shown: a segmented control (Conversation \| Changes) | [Tabs](https://www.shadcn-svelte.com/docs/components/tabs), its list | A tab list named by its label, each view a tab `{id}-{index}`, the shown one selected; the [WAI-ARIA tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/), the choice following the keys: the shown view is the one tab stop, Left, Right, Home, End show and focus a view. Drawn here: gpui-kit's segmented tabs have numbered ids |
| `Rail`, `RailItem` | The places of a window: icons with their names under them, a dot when something waits | JetBrains' tool window bar | active, a dot; one tab stop for the rail, on the place shown: Up, Down, Home, End move among the places that go somewhere (links), their ring when the keyboard focused them, Enter goes there |
| `Sidebar`, `SidebarGroup`, `SidebarItem` | The navigation of a window: a header, groups of entries with counts, a footer | [Sidebar](https://www.shadcn-svelte.com/docs/components/sidebar) | active, a count, a group's trailing action; one tab stop (a sidebar, or a group on its own, named by its title), the arrows move among the entries that go somewhere, Enter goes there; an entry elsewhere (a `GroupedList`'s row) leaves the keyboard to its list; an entry's `context_menu` opens on a right click and on Shift+F10 or the Menu key (from its list, on the active entry), Escape gives the focus back, no group around it |
| `Breadcrumb` | Where the user is, as a path | [Breadcrumb](https://www.shadcn-svelte.com/docs/components/breadcrumb) | |
| `Collapsible` | A titled part that opens and closes, the chevron before the title: a group of a list, a section of an item's details | [Collapsible](https://www.shadcn-svelte.com/docs/components/collapsible) | open, a count, something right after the count (`after_count`: an `InfoTip`, its own control, a click or a key on it does not fold the part), a description ("1 failed · 10 passed"), trailing actions, a status after the description (a spinner while it works). Without `on_toggle` it keeps its own state, starting from `open`. Its header is a disclosure: a tab stop (the chevron, the title and the count), Enter or Space folds it; the band from the chevron to the trailing actions is hovered and clicked as one, but for what follows the count |
| `Toolbar` | Controls at the top of a panel, at its start and end | gpui-kit's toolbar | |
| `PanelHeader` | A panel's title and count, and a status after the count that always shows (a `Spinner` while briefs are written); its actions and collapse button show only while the pointer is over the panel or the focus is in it | JetBrains' tool windows | shown at rest for a story. Hidden, the actions stay tab stops; they show while one of them has the focus, and a `SidePanel` shows them while anything in it has the focus. The collapse button's tooltip says its keys (`collapse_shortcut`) |
| `ListBox` | A list the keyboard moves a selection through: an inbox, a list of sessions | [WAI-ARIA listbox](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/), the selection following the keys | one tab stop (its owner's focus handle); Up, Down, Home, End select, Enter or Space select again, Shift+F10 opens the menu of the option selected, by the keys or a click (at its corner, the focus back on the list once closed), modified keys left to the shortcuts; holds what draws the options (rows, a virtual list) and knows only their count; without a focus handle, no keys. With `multi_select` (its owner's options chosen, the WAI-ARIA multi-selection, its recommended keys): a focus of its own apart from the option selected, kept by row key, Space or Ctrl/Cmd+click toggle, Shift+arrows, Shift+Space or Shift+click choose a range, Shift+Ctrl/Cmd+click adds one, Ctrl/Cmd+arrows move the focus alone, Ctrl/Cmd+A chooses all (again none), Escape clears, Enter or a plain key or click selects one and clears those chosen; only the focused option offers its menu to Shift+F10; the option selected counts as chosen while none is |
| `GroupedList`, `ListGroup` | A list in groups that fold, each with its count, an ⓘ after it (`ListGroup::after_count`) and a trailing note: the agent's groups, a task's status, what a change waits on, views by group | | open, closed, empty; a `ListBox`, its rows options: with `keys`, one tab stop whose arrows move the selection through the rows of the open groups; with `multi_select`, several rows chosen by their keys (`ListGroup::row_keys`), kept as the rows change (keys of rows gone drop out, those of folded groups stay), each row told whether it is chosen, focused or the open one (`ListOption::choice`: chosen tinted, focused a ring with no tint, the open row an outline while others are chosen) |
| `SelectionBar` | What to do with the rows chosen: "3 selected" with a × (Clear selection) at the top right, its actions under it, the primary last | A floating action bar (Gmail, Linear) | always two lines, at the side panel's width too: the `primary` action takes what is left, its label shortened, and then its whole label in a tooltip on hover and on keyboard focus (over the bar, its right edge on the bar's, so that it covers none of it; under it at the window's top; Escape hides it), its accessible name the whole label; a `Toolbar` role named by its count, the count a status; the × and an action that ends the selection give the focus back to the list; over its `GroupedList`'s foot while two or more rows are chosen (`GroupedList::selection_bar`), on a popover's surface, the list leaving room under its last row and keeping a row the keys reach above it |
| `AppFrame` | The window: the title bar (where the app draws it), the rail, the side panel on the left (`SidePanelWidth`, resized by dragging its edge; collapsed when left out), the centre, the status bar. What is chosen shows in the margin of what is open (`Document::margin`) | JetBrains' Islands frame | side panel collapsed; the centre is the main landmark, named (`center_label`) |
| `SidePanel` | A side panel: an `Island` under its `PanelHeader`, its content scrolling | | A `notice` under the header, at the header's inset: a `Hint` |
| `Document` | What is open, as a page: its head, its reading column (to `Reading`; `wide` for a view's list or board), its margin beside it (`Margin` wide), centred together | GitHub's pull request, Linear's issue: the conversation and its facts side by side | the margin is a complementary landmark, named: the linked items on top, always in place, so choosing one moves nothing; the chosen one's facts under them, scrolling on their own; `margin_item` when it links nothing: the item alone, no strip nor rule above it |
| `DocumentHead` | The head of the centre: the open tabs, where the open thing lives, the agent's state, then a rule | an editor's tab bar and breadcrumb | the row of parts, status and trailing actions is always a small control tall, even empty, so a session's actions arriving or a switch to a tab without any (Settings) move nothing |
| `TitleBar`, `WindowControlLabels` | The top of a window the app decorates itself: the app's icon, the title, the window's buttons, and maybe something in its middle (`center`: the command palette's field) | gpui-kit's title bar, JetBrains' frame | on the canvas; dragging moves the window, a double click maximises. Its window buttons are ours (gpui-kit's are not named nor tab stops): named, tab stops, a press is theirs, never a move. The middle is the window's middle; in a narrow window the title gives way first, then the middle shrinks, never over the icon or the buttons; a press there is its own, never a move. On Linux they follow the desktop's layout and the window's capabilities; on macOS the system's stay. Only where the window has client-side decorations |
| `StatusBar` | The line at the bottom of the window | gpui-kit's status bar | |
| `Resizable` | Panels with handles between them | [Resizable](https://www.shadcn-svelte.com/docs/components/resizable) | horizontal, vertical |

### Items

Gargouille's own components, built from the catalogue only.

| Component | For | Notes |
|---|---|---|
| `ItemIcon` | What an item is, in the colour of its state: the one place an item's kind and state become a picture | Pull request or merge request (open, draft, merged, closed), issue (open, done, closed), ticket; with a `label`, an image of that name |
| `StateTag` | An item's state as a word: the one place a state becomes a word | Outlined, in the forges' colours; role `Status` |
| `ItemRow` | One item in a list: its `ItemMark` (kind and source), title, then its `ChecksStatus` and `CommentCount`; under them its author's avatar, where it is (`reference_label`, short, else `reference`; muted), why it is there (`reason`, a word in a `Tone`) and the agent's headline, its labels, and when it changed | An `Item` of size `Xs`, an `option` of its list, the density's `TwoLines` height so virtual lists can draw only what is visible; unread (a bold title), selected, done (dimmed); a context menu; its full reference in the title's tooltip and its accessible name, while the second line draws `reference_label`: a shorter form still unique in the list, written by its source (`widget#42`, `KEY-7`). Its accessible name: title, kind and state (`state_label`), the work on it (`pending` or `failed`), reason, author, reference, checks, comments, time. Narrow, the comment count wraps out of sight once the title would go under `Width::RowTitle`, then the avatar once the second line would go under `Width::RowSummary`, then the agent's headline, whole, once it would go under `Width::RowBrief`; the reference, checks and time stay. Narrower still, nothing runs past the row: the reason is cut first, and goes whole, with its dot, once the reference fills the line; then the reference is cut with an ellipsis. A row told only `meta` cuts that line at its end. highlighted (the focus ring) while its `ListBox` has the keyboard; rows take no focus of their own, their list does; pending (`pending`): a small `Spinner` at the end of what the agent says, before the time, while work on it runs (a brief being written); failed (`failed`): a small warning `CircleAlert` in its place, named by its label and with it as tooltip; the last of `pending` and `failed` given wins |
| `SessionRow` | One session with an agent: what it is about, its name, the agent's state, what it said last | An `Item` of size `Xs`, an `option` of its list, the `TwoLines` height; unread (its name in bold, nothing else), muted (ended); selected, highlighted while its `ListBox` has the keyboard; a context menu |
| `ChecksStatus` | How a change's checks stand, at a glance: the icon of `CheckState` and, when some failed, how many | An image named in words ("4 checks failing"); failing, running, passing |
| `CommentCount` | How many comments something has: a speech bubble and the count | An image named in words ("5 comments"); nothing at zero |
| `LabelTag` | A label of an item: a dot of the forge's colour and its name | The colour is a value of the data. Never wider than its line: a longer name is cut with an ellipsis, its dot whole, the whole name in a tooltip while cut (under the pointer; from the keyboard is #668) |
| `RelativeTime` | When: short, with the full date as tooltip | Role `Time` |
| `CheckRow` | One check of a change: its state, name, a detail at the end (how long, how long left), an action; its job's steps as a bar | Success, failure, pending (with the usual duration), skipped; with `on_click` a link to its log (a tab stop), its `context_menu` on right click |
| `Comment` | What someone wrote: avatar, name, role, when, the text (a `Markdown`) | Actions at the end of its first line on hover and focus (reply, its menu); `Sm` in a narrow panel. `folded`: one line (avatar, name, role, when, the body's first line from `Markdown::excerpt`); with `on_fold` its header is a disclosure (one tab stop in both states, `aria-expanded`, a chevron), named by its owner; the owner keeps the state |
| `TimelineEvent` | Something that happened, on one line: icon, who, what, when | `Sm` lines up with a small `Comment` |
| `SourceMark` | Where an item comes from, at a glance: a source's mark in its colour | The source is data (`SourceIdentity`: name, mark, colours), given by its crate; no component knows a source by name |
| `AgentStatus` | What an agent is doing: a dot and a word | Needs you, working, done, failed, idle (not running, nothing to show: waiting for a prompt, detached, closed; muted) |
| `Brief` | What the agent made of an item, written onto it: headline, summary, why, suggested actions, who wrote it, 👍/👎 | In the agent's colours; nothing it suggests runs before a click; with `Brief::what_was_wrong`, 👎 opens a popover at its button asking what was wrong (a field, Skip, Send and its Ctrl+Enter; the 👎 counts as it opens, the field has the focus); pending (`Brief::pending`, a `PendingBrief`): the same card saying "Writing the brief…" over two skeleton lines, no actions, a `Status`; off (`Brief::off`, a `BriefOff`): the same card without the agent's colours, a `Hint`'s line saying briefs are off, a button to the settings and a close, a `Status`; failed (`Brief::failed`, a `BriefFailed`): the same card, a `Hint`'s line with a warning-toned `CircleAlert` saying the brief couldn't be written, a Retry button (`{id}-action`) its owner handles, a `Status` |
| `Message` | One message of a conversation with an agent | [Message](https://www.shadcn-svelte.com/docs/components/message), [Bubble](https://www.shadcn-svelte.com/docs/components/bubble), on gpui-kit's. The user's in a muted bubble at the end; the agent's under its name, the full width, its parts one under the other (`Markdown`, `Trace`, `Plan`, `Confirmation`). Its actions (copy, rate) show on hover, in a row kept for them so nothing moves |
| `Conversation` | A conversation, scrolling: its rows centred at the reading width | [Message Scroller](https://www.shadcn-svelte.com/docs/components/message-scroller), on gpui-kit's: follows the end while the reader is there, a button jumps back to it, draws only what is visible; a tab stop, Home and End scroll to its start and its latest; with `earlier`, the first thing above the oldest message is a button that loads older messages, scrolling with it (`earlier_loading` while they load; pressed, it gives the focus to the conversation, which keeps the reader's place); `shows_start` tells whether the start is in view, to load them without a click |
| `Composer`, `ComposerState` | Where the user writes to the agent | The prompt input of shadcn-svelte's AI elements, on gpui-kit's textarea. Grows with the text (Enter sends, Shift+Enter starts a line); items mentioned inline as `ItemChip`s (`@` lists them from the directory, a reference typed in full becomes one); `/` at the start lists the agent's commands; attachments above the text (`AttachmentChip`s, or the items a session is about as `ContextChip`s), on two lines at most, each line as tall as its tallest chip and each chip half the row at most (two a line): the last line ends with a "+N more" button (the count in its name, a tab stop, expanded or not) that shows them all, then "Show fewer" folds them back; the chip before it is cut to the room left rather than leave the button alone; a chip is never cut by the fold, and the hidden ones are not tab stops: a pasted image or copied files, and files dropped on it, go to its owner as `ComposerEvent::Attach` once it says it takes attachments (`takes_attachments`; off, a paste is text and nothing can be dropped), and the owner decides what it takes; an attach button slot (`attach_button`) first in the toolbar; the agent, its settings (`ConfigPicker`) and `ContextUsage` in the toolbar; send, or stop while the agent works (Escape too). Up writes the last message again. `ComposerState::set_placeholder` changes the placeholder ("Ask Claude" once the agent is known). `ComposerStatus`: ready, working, waiting for an answer in the conversation, unavailable (why, and what fixes it). In a session, the open item is never attached: the session is about it already. Where an item's own conversation starts (`ConversationStart`), it is attached with the items it links, each removable, as the items of a session started with several are |
| `ConfigPicker` | One of a session's config options (model, mode, effort…) | A menu of the agent's values (in groups when it gives some), showing the current one; a toggle for one that is on or off |
| `ConfigMenu` | A session's config options but its model, in one menu of the composer's toolbar | A button saying the first option's value and the switches on ("Auto · Ultracode"), opening a section per option with values (its current value checked, lines between sections), then the options on or off as switches; the model keeps its `ConfigPicker` |
| `ContextUsage` | How full a session's context is, and what it cost | A small bar, the share, the cost; in the warning colour from a share in percent (`warn_at`, 80 by default) |
| `ContextChip` | What the agent reads as context: an item, a task (what is attached to a message is an `AttachmentChip`) | Its mark and name, a name longer than its room (half a composer's row) cut in its middle (a reference keeps its owner and number), whole in its accessible name and a tooltip (on hover, and while its × has the focus from the keyboard; Escape hides it); the chip itself takes no focus, a click on it leaves the focus where it is; its × a tab stop with a tooltip (Enter, Space, Backspace or Delete removes it), shared with `Tag` and `AttachmentChip` |
| `AttachmentChip` | What is attached to a message before it is sent: an image, a file | shadcn-svelte's AI prompt input attachments: an image as its thumbnail, a file as its icon, its name and what it is ("PNG · 240 KB"), or what keeps it from being sent ("This agent doesn't take images", in the warning colour, its edge too, wrapped, never cut short); a named group, its × a tab stop with a tooltip (Enter, Space, Backspace or Delete removes it) |
| `ConversationStart` | Where a conversation starts, before its first message | JetBrains' new agent session: the composer in the middle of the reading column (three lines tall at least), what the agent reads above it (removable `ContextChip`s), right under it the session's settings (`SessionSetting`s: the agent first, then where it runs and how; a group named by `settings_label`, reached by Tab after the composer, wrapping when narrow), then a few things to ask; a named group. On a start the agent is a setting, not in the composer's toolbar. Once a message is sent, the conversation takes its place, the composer at its foot, the agent back in its toolbar |
| `SessionSetting` | One setting of a session not started yet: what it sets, its icon, its value, a menu of values | JetBrains' new agent session | a small ghost button with a caret; its value cut in its middle past `Width::RowTitle`, whole in its tooltip; named "Worktree: New worktree" |
| `BackgroundTasks`, `BackgroundTask` | A session's background work (a command left running, a sub-task), on a card of its own just above the composer | triagebay's floating card: one line that folds, "Background" and where the work stands ("2 running · 1 failed", a spinner while anything runs), folded by default; open, a row a task: its state, name and a quieter detail, Output, and Stop while it runs. The header is a disclosure; the actions are buttons |
| `ItemMark` | What an item is and where it comes from: its icon, its source's mark at the corner | On tabs, linked items, rows; the disc under the mark in the colour of what it sits `on` (a selected row); `beside` the icon in suggestions |
| `LinkedItem` | An item linked to the one on screen: mark, reference, relation, title; what to know now at its end | An `Item` of size `Xs`, a link, always one `Row::OneLine` high (one line, small controls, a spinner): selected, its context menu, `hover_action`s (Open in the browser, ⋯) shown on hover, focus and the list's keys; one line each, not behind a "+N"; a reference longer than the row cut (…) in its middle, before its end and its actions, so its owner and number both show; what the row says whole in its tooltip (only while it is cut; over the row, covering none of the rows after it, the ones Down moves to; on hover and while the keyboard is on the row, not on a click; Escape, handled by what holds the keys, hides it until the keys move) and its accessible name; with only its key: loading (a spinner and its words) or missing (why) |
| `LinkedItems` | The items linked to one, at the top of its details: the one shown under it selected | A `Collapsible` with its count and actions (link an item): the open ones in an `ItemGroup`, the merged or closed ones folded under them; empty, a sentence; suggestions (Link, Dismiss) last, so nothing above moves |
| `ItemHeader` | The head of an item's details: mark, reference (a `TextLink` with the item's menu), state, tools; the title; who and when (`TextLink`s), after the author's small avatar, decorative (`author`); labels; actions | Its state only where the mark's colour does not say it; `without_reference` under a list that shows the item already: no mark or reference line, the title first, the state and tools at the end of its first line, the reference still in its accessible name, before the title as every item says itself |
| `MergeBox` | Whether a change can merge: its state and why, each requirement (approvals, checks, conflicts) with its state, the merge actions | GitHub's merge box and GitLab's merge widget in one shape; states are `CheckState`s |
| `Reviewer` | A reviewer: avatar, name, a note, where they stand in a word and an icon, actions | Approved, changes requested, commented, pending, dismissed (`ReviewState`, the one place a review becomes a picture). An `Item` of size `Xs`: in an `ItemGroup`, one tab stop |
| `CommentEditor`, `CommentEditorState` | Where the user writes a comment on an item, in Markdown | The composer's blocks: `@` lists people (`Person`, given by the owner), `#` items (issues, pull requests, Jira tickets), `!` merge requests, in a `SuggestionList` anchored at the trigger; Enter picks, Escape closes, Ctrl+Enter posts; a reference typed in full becomes an `ItemChip`; buttons before the submit one (a draft by the agent) |
| `ItemChip` | An item named in a text, as it is now: its icon in its state's colour, its source's mark, and its reference | Live: reads the item from the `ItemDirectory`. Click opens it, hover shows its `ItemCard`, right click its menu (the directory's, the same everywhere); an unknown item stays text. A link in a text: a tab stop, Enter opens it; plain, out of the tab order. |
| `ItemCard` | What an item is, at a glance: mark, reference, state over its title | The content of an item's `HoverCard` |
| `Trace` | What an agent did in a turn, line by line | [Trace](https://www.shadcn-svelte.com/docs/components/trace). Running: its summary shimmers and its lines show; over: folded into its summary, a click opens it. Its header is a disclosure: a tab stop, Enter or Space folds it. |
| `TraceLine` | One line of a turn: a thought, a tool call, a step; what it gave folds under it | Pending, running (shimmering), paused, done, failed, cancelled. `TraceLine::tool_call` draws the agent's tool call: its kind's icon (`tool_icon`, the one place a tool kind becomes a picture), its files, its command and words as `Markdown`, its changes as `DiffStat`s. A line with a detail is a disclosure: a tab stop, Enter or Space shows it. |
| `Plan` | What the agent plans to do, step by step, and how far it is | The plan of shadcn-svelte's AI elements: pending, in progress, done |
| `Confirmation` | The agent asks to run something and waits: the tool call, the agent's options | The confirmation of shadcn-svelte's AI elements. Allowing once is the primary option; answered, it says what was chosen |
| `Marker` | Something that happened in a conversation, on a line; a divider; what the agent is doing | [Marker](https://www.shadcn-svelte.com/docs/components/marker), on gpui-kit's: an icon or an avatar, the text, when; `divider`; `working` (a spinner, a status); `on_click` makes it a button ("Scroll up for earlier messages"): as wide as its text, a tab stop, Enter or Space |
| `Questionnaire` | A question an agent asks: choices with keys, an answer of one's own | [Questionnaire](https://www.shadcn-svelte.com/docs/components/questionnaire) |
| `QuestionForm`, `QuestionFormState` | A question an agent asks, as a form, from the agent model: text, numbers, yes or no, choices; the agent's own check of the answer | Each field with its catalogue control (`Input`, `Switch`, `ChoiceCard`s); errors under their fields; send, decline, dismiss; a field this version cannot show leaves only declining; answered, what was sent |
| `Card` | A bordered group of related content | Role `Group`, labelled |

## Icons

gpui-kit embeds the icons its own components use. The others come from the same Lucide set,
selected one by one in `gargouille_ui::Assets` (`icon_assets!`), so the app embeds only what it
draws. Register `gargouille_ui::Assets`, never gpui-kit's alone.

One icon per action, everywhere: `Pencil` renames (a session, a view), `Power` ends a session for
good (closing it, not stopping a turn), `Trash` deletes, `Close` closes a tab or a dialog.
