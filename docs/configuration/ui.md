# `ui.toml`

```toml
version = 1
side_panel_width = 30.0     # the list's and the details' width, in rems (30 × 14 px = 420 px)
side_panel_collapsed = true # the place's list hidden (the rail stays); left out when shown
briefs_off_dismissed = true # "briefs are off" no longer said; left out until dismissed
```

With no model for the briefs (Settings › AI providers), the inbox says it is sorted by its rules
only, and an item's page says briefs are off, where its brief would be; dismissing either stops
both (`briefs_off_dismissed`), written as the list collapsed is.

The list is collapsed from its header's button or with Ctrl+B (Cmd+B on macOS), and shown again by
the same shortcut or a click on a place in the rail. Written half a second after the user stops
resizing a side panel or collapses or shows the list (at once when the window closes
before that; nothing when the width is back to what the file says; a failed write is tried again
on the next resize), read at start; the width is kept between the narrowest and widest a side
panel may be. A file without a `version`, or with one there is none of (`version = 0`), is not
read: the window starts as it comes and the file is written anew. A file written by a newer
Gargouille is not read either, and left as it is; so is a file that cannot be read. Keys this
version does not know are logged and left out.
