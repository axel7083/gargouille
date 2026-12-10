-- User data, twelfth migration: the views the user made. A view is a saved query over what the
-- feeds bring; what it keeps and how it shows it is JSON the engine reads (versioned there), so
-- that a new filter needs no migration. `changes` already allows 'view' (key: its id).

CREATE TABLE views (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,                 -- never reused: a deleted view's id stays its own
  name       TEXT NOT NULL CHECK (name <> ''),
  place      TEXT NOT NULL CHECK (place <> ''),                 -- the group of the Views place it is listed in
  definition TEXT NOT NULL CHECK (json_valid(definition) AND json_type(definition) = 'object'),
  created_at INTEGER NOT NULL,                                  -- Unix ms
  updated_at INTEGER NOT NULL
) STRICT;
