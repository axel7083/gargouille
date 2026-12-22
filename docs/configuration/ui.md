# `ui.toml`

```toml
version = 1
side_panel_width = 30.0     # the list's and the details' width, in rems (30 × 14 px = 420 px)
side_panel_collapsed = true # the place's list hidden (the rail stays); left out when shown
briefs_off_dismissed = true # "briefs are off" no longer said; left out until dismissed

[[tabs]]                    # an open tab, in the tab bar's order
kind = "item"
item = "github:github.com/acme/widget!12"

[[tabs]]
kind = "session"
session = 7
active = true               # the one in front
```

Each tab says its `kind`, and what names it:

| `kind` | Key | Shows |
|---|---|---|
| `item`, `review` | `item` | An item with its conversation; a pull or merge request's review |
| `session` | `session` | A session, by its number |
| `review_requests`, `authored`, `assigned` | | A built-in view |
| `list`, `board` | `feed` | A feed's view, by the feed's id |
| `view` | `view` | A view of the user's, by its number |
| `settings` | `section` | A section of the settings |
| `connection`, `agent` | `connection`, `agent` | A connection's or an agent's settings, by its id |

The tabs come back when Gargouille starts, when its window opens again, and when a change in the
settings starts the engine again. Only the one in front is read then, the others once selected; a
session's conversation shows without starting its agent. A tab whose session, view or connection is
gone does not come back. A new session not started yet is not kept. A tab this version does not
understand is logged and left out, the others kept.

With no model for the briefs (Settings › AI providers), the inbox says it is sorted by its rules
only, and an item's page says briefs are off, where its brief would be; dismissing either stops
both (`briefs_off_dismissed`), written as the list collapsed is.

The list is collapsed from its header's button or with Ctrl+B (Cmd+B on macOS), and shown again by
the same shortcut or a click on a place in the rail. Written half a second after the user stops
resizing a side panel, collapses or shows the list, or opens, closes or selects a tab (at once when the window closes
before that; nothing when the width is back to what the file says; a failed write is tried again
on the next change), read at start; the width is kept between the narrowest and widest a side
panel may be. A file without a `version`, or with one there is none of (`version = 0`), is not
read: the window starts as it comes and the file is written anew. A file written by a newer
Gargouille is not read either, and left as it is; so is a file that cannot be read. Keys this
version does not know are logged and left out.
