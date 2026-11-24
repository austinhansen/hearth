-- API tokens: for scripts and the `hearth` command line. A token acts as its user, with that
-- user's permissions. Only a SHA-256 hash of the token is kept.
CREATE TABLE api_tokens (
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
);

CREATE INDEX api_tokens_user ON api_tokens (user_id);
