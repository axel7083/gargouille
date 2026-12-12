-- User data, fifteenth migration: the order of a session's links.
--
-- `session_links` (the seventh) holds any item linked to a session, not only the pull and merge
-- requests a turn opened or pushed: a session started with several items chosen together (the
-- inbox's selection) is linked to each by the user (`found = 'user'`) from the start, in the
-- order they were chosen; `position` keeps it (0, 1…). NULL for a link found or made later: those
-- come after, by item.
ALTER TABLE session_links ADD COLUMN position INTEGER CHECK (position IS NULL OR position >= 0);

