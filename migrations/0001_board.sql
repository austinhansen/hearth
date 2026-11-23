-- Hearth's own state: one settings document, the board, and login sessions.

CREATE TABLE settings (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL
);

CREATE TABLE sections (
    id       INTEGER PRIMARY KEY,
    name     TEXT    NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    -- 'apps' (cards) or 'bookmarks' (a compact list of links)
    kind     TEXT    NOT NULL DEFAULT 'apps',
    -- spans the full width of the board instead of sitting in a column
    wide     INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE apps (
    id              INTEGER PRIMARY KEY,
    section_id      INTEGER NOT NULL REFERENCES sections (id) ON DELETE CASCADE,
    position        INTEGER NOT NULL DEFAULT 0,
    name            TEXT    NOT NULL,
    url             TEXT    NOT NULL DEFAULT '',
    icon            TEXT    NOT NULL DEFAULT '',
    description     TEXT    NOT NULL DEFAULT '',
    -- check whether the app answers, and show it as a coloured dot
    ping            INTEGER NOT NULL DEFAULT 1,
    -- address to check instead of `url` (e.g. an internal address)
    ping_url        TEXT    NOT NULL DEFAULT '',
    -- which service API to read stats from ('' for none)
    integration     TEXT    NOT NULL DEFAULT '',
    integration_url TEXT    NOT NULL DEFAULT '',
    username        TEXT    NOT NULL DEFAULT '',
    -- API key, token or password for the integration
    secret          TEXT    NOT NULL DEFAULT ''
);

CREATE INDEX apps_section ON apps (section_id, position);

CREATE TABLE sessions (
    token      TEXT    PRIMARY KEY,
    created_at INTEGER NOT NULL
);
