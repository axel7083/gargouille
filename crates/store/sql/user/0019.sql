-- User data, nineteenth migration: a session not listed while it starts. Builds on the third
-- (the sessions).
--
-- A session its first message starts (`Engine::start_with_message`) is stored as it starts, but
-- is its starter's only once kept: `starting` is 1 until then, and lists leave it out. One left
-- starting (the app quit meanwhile) is deleted, with what was made for it, at the next start.
ALTER TABLE sessions ADD COLUMN starting INTEGER NOT NULL DEFAULT 0 CHECK (starting IN (0, 1));
