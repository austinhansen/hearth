-- The Homarr model: a catalogue of apps and integrations shared by any number of boards,
-- each board a list of sections holding a grid of items (widgets), and users in groups with
-- permissions. Replaces the single-board tables from 0001.

DROP TABLE IF EXISTS apps;
DROP TABLE IF EXISTS sections;
DROP TABLE IF EXISTS sessions;
DROP TABLE IF EXISTS settings;

-- --- people ------------------------------------------------------------------------------

CREATE TABLE users (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL UNIQUE COLLATE NOCASE,
    email         TEXT,
    password_hash TEXT NOT NULL,
    home_board_id TEXT REFERENCES boards (id) ON DELETE SET NULL,
    created_at    INTEGER NOT NULL
);

CREATE TABLE groups (
    id       TEXT PRIMARY KEY,
    name     TEXT NOT NULL UNIQUE COLLATE NOCASE,
    position INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE group_members (
    group_id TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    user_id  TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
);

-- Global permissions such as 'board-create' or 'admin' (see src/permissions.rs).
CREATE TABLE group_permissions (
    group_id   TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    PRIMARY KEY (group_id, permission)
);

CREATE TABLE sessions (
    token      TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
);

-- --- catalogue ---------------------------------------------------------------------------

CREATE TABLE apps (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    icon_url    TEXT NOT NULL DEFAULT '',
    href        TEXT NOT NULL DEFAULT '',
    ping_url    TEXT NOT NULL DEFAULT ''
);

CREATE TABLE integrations (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    kind         TEXT NOT NULL,
    url          TEXT NOT NULL,
    external_url TEXT NOT NULL DEFAULT '',
    -- The app this integration belongs to, if any (shown together on the board).
    app_id       TEXT REFERENCES apps (id) ON DELETE SET NULL
);

-- Encrypted with the server's key (see src/crypto.rs). `kind` is apiKey, username, ...
CREATE TABLE integration_secrets (
    integration_id TEXT NOT NULL REFERENCES integrations (id) ON DELETE CASCADE,
    kind           TEXT NOT NULL,
    value          TEXT NOT NULL,
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (integration_id, kind)
);

-- 'use', 'interact' or 'full', for one user or one group.
CREATE TABLE integration_permissions (
    integration_id TEXT NOT NULL REFERENCES integrations (id) ON DELETE CASCADE,
    user_id        TEXT REFERENCES users (id) ON DELETE CASCADE,
    group_id       TEXT REFERENCES groups (id) ON DELETE CASCADE,
    permission     TEXT NOT NULL,
    CHECK ((user_id IS NULL) <> (group_id IS NULL))
);
CREATE UNIQUE INDEX integration_permissions_unique
    ON integration_permissions (integration_id, COALESCE(user_id, ''), COALESCE(group_id, ''), permission);

CREATE TABLE search_engines (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    short          TEXT NOT NULL UNIQUE COLLATE NOCASE,
    icon_url       TEXT NOT NULL DEFAULT '',
    description    TEXT NOT NULL DEFAULT '',
    -- 'generic' uses url_template (with %s); 'integration' searches through integration_id.
    type           TEXT NOT NULL DEFAULT 'generic',
    url_template   TEXT NOT NULL DEFAULT '',
    integration_id TEXT REFERENCES integrations (id) ON DELETE CASCADE
);

-- --- boards ------------------------------------------------------------------------------

CREATE TABLE boards (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    is_public  INTEGER NOT NULL DEFAULT 0,
    creator_id TEXT REFERENCES users (id) ON DELETE SET NULL,
    -- Title, logo, favicon, scene, glass, columns, custom CSS... (see src/boards.rs)
    appearance TEXT NOT NULL DEFAULT '{}'
);

-- 'view', 'modify' or 'full', for one user or one group.
CREATE TABLE board_permissions (
    board_id   TEXT NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    user_id    TEXT REFERENCES users (id) ON DELETE CASCADE,
    group_id   TEXT REFERENCES groups (id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    CHECK ((user_id IS NULL) <> (group_id IS NULL))
);
CREATE UNIQUE INDEX board_permissions_unique
    ON board_permissions (board_id, COALESCE(user_id, ''), COALESCE(group_id, ''), permission);

-- 'empty' sections hold items directly; 'category' sections have a title and can collapse.
CREATE TABLE board_sections (
    id        TEXT PRIMARY KEY,
    board_id  TEXT NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    kind      TEXT NOT NULL,
    name      TEXT NOT NULL DEFAULT '',
    position  INTEGER NOT NULL DEFAULT 0,
    collapsed INTEGER NOT NULL DEFAULT 0
);

-- A widget placed on the grid. Positions are in grid cells of the board's column count.
CREATE TABLE items (
    id               TEXT PRIMARY KEY,
    board_id         TEXT NOT NULL REFERENCES boards (id) ON DELETE CASCADE,
    section_id       TEXT NOT NULL REFERENCES board_sections (id) ON DELETE CASCADE,
    kind             TEXT NOT NULL,
    options          TEXT NOT NULL DEFAULT '{}',
    advanced_options TEXT NOT NULL DEFAULT '{}',
    x                INTEGER NOT NULL DEFAULT 0,
    y                INTEGER NOT NULL DEFAULT 0,
    w                INTEGER NOT NULL DEFAULT 1,
    h                INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX items_board ON items (board_id, section_id);

CREATE TABLE item_integrations (
    item_id        TEXT NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    integration_id TEXT NOT NULL REFERENCES integrations (id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, integration_id)
);

-- --- server ------------------------------------------------------------------------------

CREATE TABLE server_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
