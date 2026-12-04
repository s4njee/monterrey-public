ALTER TABLE user_books ADD COLUMN status_updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_books ADD COLUMN opened_updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_books ADD COLUMN progress_received_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_books ADD COLUMN progress_device_id INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_books ADD COLUMN progress_device_name TEXT NOT NULL DEFAULT '';

-- Keep the latest revision of each object. Replacing it advances the cursor.
CREATE TABLE sync_items (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    book_id    TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL CHECK (kind IN ('book', 'highlight', 'collection')),
    item_id    TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    payload    TEXT NOT NULL,
    UNIQUE (user_id, book_id, kind, item_id)
);
CREATE INDEX sync_items_cursor ON sync_items (user_id, seq);
CREATE INDEX sync_items_book ON sync_items (book_id);

-- M1 recorded shelf status and last-opened time before the feed existed.
INSERT INTO sync_items (user_id, book_id, kind, item_id, updated_at, payload)
SELECT user_id, book_id, 'book', '', 0, json_object(
    'status', COALESCE(status, ''),
    'locator', json(locator),
    'totalProgression', total_progression,
    'lastOpenedAt', last_opened_at,
    'progressUpdatedAt', COALESCE(progress_updated_at, 0),
    'statusUpdatedAt', 0,
    'openedUpdatedAt', 0
) FROM user_books;
