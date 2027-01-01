CREATE TABLE accounts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    email         TEXT NOT NULL COLLATE NOCASE UNIQUE,
    name          TEXT NOT NULL,
    username      TEXT NOT NULL,
    password      TEXT NOT NULL,
    imap_host     TEXT NOT NULL,
    imap_port     INTEGER NOT NULL,
    imap_security TEXT NOT NULL CHECK (imap_security IN ('tls', 'starttls', 'none')),
    smtp_host     TEXT NOT NULL,
    smtp_port     INTEGER NOT NULL,
    smtp_security TEXT NOT NULL CHECK (smtp_security IN ('tls', 'starttls', 'none')),
    signature     TEXT NOT NULL DEFAULT '',
    color         INTEGER NOT NULL,
    -- new: belum pernah sinkron, ok, offline: akan dicoba lagi, auth: perlu login ulang
    state         TEXT NOT NULL DEFAULT 'new' CHECK (state IN ('new', 'ok', 'offline', 'auth')),
    last_error    TEXT,
    last_sync     INTEGER
) STRICT;
