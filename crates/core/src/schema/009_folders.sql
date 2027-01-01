-- Arsip dan folder lain di server. SQLite tidak bisa mengubah CHECK dan UNIQUE, jadi tabelnya
-- dibuat ulang. Ini hanya aman selagi foreign_keys mati, yang diatur `Database::open`.
CREATE TABLE folders_new (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id     INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    path           TEXT NOT NULL,
    role           TEXT NOT NULL
        CHECK (role IN ('inbox', 'sent', 'drafts', 'junk', 'trash', 'archive', 'other')),
    -- Nama yang bisa dibaca. Hanya diisi untuk role 'other'.
    name           TEXT NOT NULL DEFAULT '',
    uid_validity   INTEGER,
    -- Posisi saat terakhir kali folder ini tersinkron penuh.
    uid_next       INTEGER,
    highest_modseq INTEGER
) STRICT;
INSERT INTO folders_new (id, account_id, path, role, uid_validity, uid_next, highest_modseq)
    SELECT id, account_id, path, role, uid_validity, uid_next, highest_modseq FROM folders;
DROP TABLE folders;
ALTER TABLE folders_new RENAME TO folders;
CREATE UNIQUE INDEX folders_role ON folders (account_id, role) WHERE role <> 'other';
CREATE UNIQUE INDEX folders_path ON folders (account_id, path) WHERE role = 'other';

-- Balasan siap pakai (TL-7). Isinya HTML yang sudah dibersihkan, tanpa gambar sisipan.
CREATE TABLE replies (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL COLLATE NOCASE UNIQUE,
    html       TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
