-- Pengingat email yang belum dibalas (TL-11). Dipasang saat email terkirim.
ALTER TABLE outbox ADD COLUMN remind_days INTEGER NOT NULL DEFAULT 0;
CREATE TABLE reminders (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- Message-ID, bukan id baris, karena barisnya bisa diunduh ulang dari server.
    message_id TEXT NOT NULL,
    sent_at    INTEGER NOT NULL,
    due_at     INTEGER NOT NULL,
    notified   INTEGER NOT NULL DEFAULT 0,
    UNIQUE (account_id, message_id)
) STRICT;

-- Segmen (KT-8): saringan bernama yang selalu dihitung ulang. Syarat yang NULL tidak dipakai.
-- Daftar yang dihapus ikut menghapus segmennya, supaya penerimanya tidak diam-diam melebar.
CREATE TABLE segments (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL COLLATE NOCASE UNIQUE,
    list_id   INTEGER REFERENCES lists (id) ON DELETE CASCADE,
    tag       TEXT COLLATE NOCASE,
    status    TEXT CHECK (status IN ('active', 'unsubscribed', 'bounced')),
    -- within: dihubungi dalam `days` hari terakhir. quiet: tidak, termasuk yang belum pernah.
    contacted TEXT CHECK (contacted IN ('within', 'quiet')),
    days      INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX segments_list ON segments (list_id);
