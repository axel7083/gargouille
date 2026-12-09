-- User data, eighth migration: a move by hand lasts until the source changes the item.

-- items.updated_at when the user set `care`: newer activity hands the item back to the rules, as
-- `done_version` brings a done item back.
ALTER TABLE item_state ADD COLUMN care_version INTEGER;
