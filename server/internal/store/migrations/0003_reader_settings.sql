-- Reading settings (theme, warmth, type, layout) shared by a user's devices.
-- Last write wins by the client's updated_at (Unix ms).
CREATE TABLE user_settings (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    payload    TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Measured reading speed: one row per accepted sample (words read / minutes on
-- the page). The user's speed is the median of the most recent samples.
CREATE TABLE reading_samples (
    id               INTEGER PRIMARY KEY,
    user_id          INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    words_per_minute REAL NOT NULL,
    recorded_at      INTEGER NOT NULL
);
CREATE INDEX reading_samples_user ON reading_samples (user_id, id);
