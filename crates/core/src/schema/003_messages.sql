CREATE TABLE folders (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id     INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    path           TEXT NOT NULL,
    role           TEXT NOT NULL CHECK (role IN ('inbox', 'sent', 'drafts', 'junk', 'trash')),
    uid_validity   INTEGER,
    -- Posisi saat terakhir kali folder ini tersinkron penuh.
    uid_next       INTEGER,
    highest_modseq INTEGER,
    UNIQUE (account_id, role)
) STRICT;

-- Isi email dipisah ke `bodies` supaya daftar inbox tetap cepat.
CREATE TABLE messages (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    folder_id       INTEGER NOT NULL REFERENCES folders (id) ON DELETE CASCADE,
    -- NULL: baru dipindah atau dikirim dari sini dan belum terlihat di folder server.
    uid             INTEGER,
    thread_id       INTEGER NOT NULL,
    message_id      TEXT,
    refs            TEXT NOT NULL,
    subject         TEXT NOT NULL,
    from_name       TEXT NOT NULL,
    from_addr       TEXT NOT NULL,
    to_list         TEXT NOT NULL,
    cc_list         TEXT NOT NULL,
    reply_to        TEXT NOT NULL,
    date            INTEGER NOT NULL,
    seen            INTEGER NOT NULL,
    flagged         INTEGER NOT NULL,
    has_attachments INTEGER NOT NULL,
    images_allowed  INTEGER NOT NULL DEFAULT 0,
    snippet         TEXT NOT NULL,
    UNIQUE (folder_id, uid)
) STRICT;
-- Memuat semua kolom yang dibutuhkan daftar, jadi tabelnya sendiri tidak dibaca.
CREATE INDEX messages_list ON messages
    (folder_id, thread_id, date, seen, flagged, has_attachments, account_id);
CREATE INDEX messages_unread ON messages (folder_id) WHERE seen = 0;
CREATE INDEX messages_thread ON messages (thread_id);
CREATE INDEX messages_account ON messages (account_id);
CREATE INDEX messages_unplaced ON messages (folder_id, message_id) WHERE uid IS NULL;

CREATE TABLE bodies (
    message_id INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    text       TEXT NOT NULL,
    html       TEXT
) STRICT;

CREATE TABLE attachments (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    -- Nomor bagian IMAP, misalnya '2.1'.
    part       TEXT NOT NULL,
    filename   TEXT NOT NULL,
    mime       TEXT NOT NULL,
    size       INTEGER NOT NULL,
    content_id TEXT,
    -- Gambar yang tampil di dalam isi email, bukan di daftar lampiran.
    inline     INTEGER NOT NULL,
    -- NULL sampai diunduh.
    content    BLOB
) STRICT;
CREATE INDEX attachments_message ON attachments (message_id);

-- Setiap Message-ID yang pernah disebut, dan percakapan pemiliknya.
CREATE TABLE thread_refs (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    ref        TEXT NOT NULL,
    thread_id  INTEGER NOT NULL,
    PRIMARY KEY (account_id, ref)
) STRICT, WITHOUT ROWID;
CREATE INDEX thread_refs_thread ON thread_refs (thread_id);

-- Perubahan lokal yang belum sampai ke server.
CREATE TABLE pending_ops (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('seen', 'flagged', 'move', 'delete')),
    -- Tidak memakai REFERENCES: hapus harus tetap dikirim setelah baris emailnya hilang.
    message_row INTEGER NOT NULL,
    -- Letak email di server saat perubahan dibuat. uid NULL: tunggu sampai diketahui.
    folder_id   INTEGER NOT NULL REFERENCES folders (id) ON DELETE CASCADE,
    uid         INTEGER,
    -- seen/flagged: 0 atau 1. move: folder tujuan.
    value       INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX pending_ops_message ON pending_ops (message_row);
CREATE INDEX pending_ops_folder ON pending_ops (folder_id, uid);

CREATE VIRTUAL TABLE messages_fts USING fts5 (
    sender, subject, body,
    content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    DELETE FROM messages_fts WHERE rowid = old.id;
END;
