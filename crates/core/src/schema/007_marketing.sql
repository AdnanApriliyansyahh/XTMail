CREATE TABLE contacts (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    email          TEXT NOT NULL COLLATE NOCASE UNIQUE,
    name           TEXT NOT NULL DEFAULT '',
    company        TEXT NOT NULL DEFAULT '',
    title          TEXT NOT NULL DEFAULT '',
    phone          TEXT NOT NULL DEFAULT '',
    notes          TEXT NOT NULL DEFAULT '',
    -- Asal izin kontak (KM-8), misalnya "Kartu nama pameran 2026".
    consent        TEXT NOT NULL DEFAULT '',
    last_contacted INTEGER,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
) STRICT;
CREATE INDEX contacts_name ON contacts (name COLLATE NOCASE, id);

CREATE TABLE lists (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE
) STRICT;
CREATE TABLE list_members (
    list_id    INTEGER NOT NULL REFERENCES lists (id) ON DELETE CASCADE,
    contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE,
    PRIMARY KEY (list_id, contact_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX list_members_contact ON list_members (contact_id);
CREATE TABLE contact_tags (
    contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE,
    tag        TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (contact_id, tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX contact_tags_tag ON contact_tags (tag);

-- Sengaja tidak merujuk contacts: larangan kirim tetap berlaku walau kontaknya dihapus
-- lalu diimpor lagi. Status kontak selalu dibaca dari sini, tidak disimpan di contacts.
CREATE TABLE suppressions (
    email  TEXT PRIMARY KEY NOT NULL COLLATE NOCASE,
    reason TEXT NOT NULL CHECK (reason IN ('unsubscribed', 'bounced')),
    at     INTEGER NOT NULL
) STRICT;

-- Isi kampanye memakai baris outbox yang tidak pernah masuk antrean email biasa.
ALTER TABLE outbox ADD COLUMN kind TEXT NOT NULL DEFAULT 'mail' CHECK (kind IN ('mail', 'campaign'));

CREATE TABLE templates (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL COLLATE NOCASE UNIQUE,
    subject    TEXT NOT NULL,
    body       TEXT NOT NULL,
    format     TEXT NOT NULL,
    html       TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE TABLE template_files (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    template_id INTEGER NOT NULL REFERENCES templates (id) ON DELETE CASCADE,
    filename    TEXT NOT NULL,
    mime        TEXT NOT NULL,
    content     BLOB NOT NULL,
    content_id  TEXT
) STRICT;
CREATE INDEX template_files_template ON template_files (template_id);

CREATE TABLE campaigns (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL,
    -- NULL jika akunnya sudah dihapus. sender tetap mencatat alamatnya.
    account_id    INTEGER REFERENCES accounts (id) ON DELETE SET NULL,
    sender        TEXT NOT NULL,
    content_id    INTEGER REFERENCES outbox (id) ON DELETE SET NULL,
    status        TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'scheduled', 'running', 'paused', 'done', 'cancelled')),
    -- JSON: {"all": bool, "lists": [id], "tags": [teks]}
    audience      TEXT NOT NULL,
    daily_limit   INTEGER NOT NULL,
    delay_seconds INTEGER NOT NULL,
    scheduled_at  INTEGER,
    started_at    INTEGER,
    finished_at   INTEGER,
    -- Paling cepat boleh mengirim lagi.
    next_at       INTEGER,
    -- Alasan sedang menunggu atau dijeda.
    note          TEXT,
    -- Jumlah kegagalan yang sudah dimaklumi pengguna saat melanjutkan (KP-10).
    accepted      INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX campaigns_due ON campaigns (status, next_at);
CREATE INDEX campaigns_account ON campaigns (account_id);
CREATE INDEX campaigns_content ON campaigns (content_id);

CREATE TABLE campaign_recipients (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id) ON DELETE CASCADE,
    contact_id  INTEGER REFERENCES contacts (id) ON DELETE SET NULL,
    email       TEXT NOT NULL COLLATE NOCASE,
    -- sending disimpan sebelum SMTP dipanggil. Jika aplikasi mati saat itu, statusnya
    -- menjadi uncertain dan tidak dikirim ulang otomatis (PRD bagian 5).
    status      TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'sending', 'sent', 'failed', 'skipped', 'uncertain')),
    -- Kode acak di Message-ID dan di permintaan berhenti langganan.
    code        TEXT NOT NULL UNIQUE,
    attempts    INTEGER NOT NULL DEFAULT 0,
    next_at     INTEGER NOT NULL DEFAULT 0,
    error       TEXT,
    sent_at     INTEGER,
    UNIQUE (campaign_id, email)
) STRICT;
CREATE INDEX campaign_recipients_status ON campaign_recipients (campaign_id, status, next_at);
CREATE INDEX campaign_recipients_contact ON campaign_recipients (contact_id);
CREATE INDEX campaign_recipients_email ON campaign_recipients (email);

CREATE TABLE campaign_events (
    recipient_id INTEGER NOT NULL REFERENCES campaign_recipients (id) ON DELETE CASCADE,
    kind         TEXT NOT NULL CHECK (kind IN ('bounce', 'reply', 'unsubscribe')),
    at           INTEGER NOT NULL,
    PRIMARY KEY (recipient_id, kind)
) STRICT, WITHOUT ROWID;

-- Satu baris per penerima, untuk batas harian gabungan kampanye dan email biasa.
CREATE TABLE send_log (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    at         INTEGER NOT NULL
) STRICT;
CREATE INDEX send_log_account ON send_log (account_id, at);

CREATE INDEX messages_from ON messages (from_addr COLLATE NOCASE, date);
