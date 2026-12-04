-- Libraries are configured roots; rows are kept in sync with config at startup.
CREATE TABLE libraries (
    id                 INTEGER PRIMARY KEY,
    name               TEXT NOT NULL UNIQUE,
    root               TEXT NOT NULL,
    scan_started_at    INTEGER,
    scan_finished_at   INTEGER,
    scan_error         TEXT
);

CREATE TABLE books (
    id                 TEXT PRIMARY KEY,           -- stable random id; survives renames via fingerprint
    library_id         INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    rel_path           TEXT NOT NULL,
    format             TEXT NOT NULL CHECK (format IN ('epub', 'cbz')),
    size               INTEGER NOT NULL,
    mtime              INTEGER NOT NULL,           -- unix nanoseconds
    fingerprint        TEXT NOT NULL,
    title              TEXT NOT NULL,
    sort_title         TEXT NOT NULL,
    subtitle           TEXT,
    authors            TEXT NOT NULL DEFAULT '[]', -- JSON [{name, sort}]
    sort_author        TEXT NOT NULL DEFAULT '',
    series             TEXT,
    series_index       REAL,
    year               INTEGER,
    language           TEXT,
    description        TEXT,
    publisher          TEXT,
    identifiers        TEXT NOT NULL DEFAULT '[]', -- JSON [string]
    page_count         INTEGER NOT NULL DEFAULT 0, -- EPUB: Readium positions; CBZ: pages
    print_page_count   INTEGER,                    -- EPUB page-list length, when present
    word_count         INTEGER NOT NULL DEFAULT 0,
    reading_direction  TEXT NOT NULL DEFAULT 'ltr',
    toc                TEXT NOT NULL DEFAULT '[]', -- JSON nested [{title, href, children}]
    spine              TEXT NOT NULL DEFAULT '[]', -- JSON [{href, positions, words}] (EPUB)
    pages              TEXT NOT NULL DEFAULT '[]', -- JSON [{name, width, height, spread}] (CBZ)
    has_cover          INTEGER NOT NULL DEFAULT 0,
    added_at           INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL,
    missing_since      INTEGER,
    UNIQUE (library_id, rel_path)
);
CREATE INDEX books_fingerprint ON books (fingerprint);
CREATE INDEX books_added ON books (added_at);

-- Library search (title / author / series).
CREATE VIRTUAL TABLE books_fts USING fts5 (book_id UNINDEXED, title, authors, series, tokenize = 'unicode61 remove_diacritics 2');

-- Files that could not be opened; kept so the scan does not retry unchanged files.
CREATE TABLE scan_errors (
    library_id         INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    rel_path           TEXT NOT NULL,
    size               INTEGER NOT NULL,
    mtime              INTEGER NOT NULL,
    error              TEXT NOT NULL,
    seen_at            INTEGER NOT NULL,
    PRIMARY KEY (library_id, rel_path)
);

CREATE TABLE users (
    id                 INTEGER PRIMARY KEY,
    username           TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash      TEXT NOT NULL,
    is_admin           INTEGER NOT NULL DEFAULT 0,
    disabled           INTEGER NOT NULL DEFAULT 0,
    created_at         INTEGER NOT NULL
);

-- Device tokens (mobile) and web sessions. Only a SHA-256 of the secret is stored.
CREATE TABLE tokens (
    id                 INTEGER PRIMARY KEY,
    user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind               TEXT NOT NULL CHECK (kind IN ('device', 'session')),
    token_hash         TEXT NOT NULL UNIQUE,
    name               TEXT NOT NULL DEFAULT '',
    platform           TEXT NOT NULL DEFAULT '',
    created_at         INTEGER NOT NULL,
    last_used_at       INTEGER,
    expires_at         INTEGER,
    revoked_at         INTEGER
);
CREATE INDEX tokens_user ON tokens (user_id);

-- Optional per-user library access. No rows for a user = all libraries.
CREATE TABLE user_libraries (
    user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    library_id         INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, library_id)
);

-- Per-user reading state. Progress sync arrives in M3; listing filters use it now.
CREATE TABLE user_books (
    user_id            INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    book_id            TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    status             TEXT CHECK (status IN ('reading', 'want', 'finished')),
    locator            TEXT,                       -- Readium Locator JSON
    total_progression  REAL NOT NULL DEFAULT 0,
    progress_updated_at INTEGER,
    last_opened_at     INTEGER,
    PRIMARY KEY (user_id, book_id)
);
CREATE INDEX user_books_opened ON user_books (user_id, last_opened_at);
