CREATE TABLE outbox (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id   INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- sending disimpan sebelum SMTP dipanggil. Jika aplikasi mati saat itu, statusnya
    -- menjadi uncertain dan tidak dikirim ulang otomatis.
    -- sent: sudah terkirim, tinggal disalin ke folder Terkirim di server.
    status       TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'queued', 'sending', 'failed', 'uncertain', 'sent')),
    to_list      TEXT NOT NULL DEFAULT '',
    cc_list      TEXT NOT NULL DEFAULT '',
    bcc_list     TEXT NOT NULL DEFAULT '',
    subject      TEXT NOT NULL DEFAULT '',
    body         TEXT NOT NULL DEFAULT '',
    -- Message-ID email yang dibalas, dipisah spasi, yang terakhir adalah yang dibalas.
    refs         TEXT NOT NULL DEFAULT '',
    -- Draf di server yang digantikan, dihapus setelah email ini terkirim.
    source_draft INTEGER REFERENCES messages (id) ON DELETE SET NULL,
    send_at      INTEGER,
    message_id   TEXT,
    raw          BLOB,
    error        TEXT,
    updated_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX outbox_status ON outbox (status, send_at);
CREATE INDEX outbox_source ON outbox (source_draft);

CREATE TABLE outbox_attachments (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    outbox_id INTEGER NOT NULL REFERENCES outbox (id) ON DELETE CASCADE,
    filename  TEXT NOT NULL,
    mime      TEXT NOT NULL,
    content   BLOB NOT NULL
) STRICT;
CREATE INDEX outbox_attachments_outbox ON outbox_attachments (outbox_id);
