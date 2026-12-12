-- User data, sixteenth migration: a folder made for its session.
--
-- A session started with several items chosen together (the inbox's selection) works in a new
-- empty folder Gargouille made for it under the root `settings.toml` names; `own_folder` says so
-- (1), so that deleting the session removes that folder while it is still empty. 0 for a folder
-- of the user's: never removed.
ALTER TABLE sessions ADD COLUMN own_folder INTEGER NOT NULL DEFAULT 0 CHECK (own_folder IN (0, 1));
