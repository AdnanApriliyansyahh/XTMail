//! Database SQLCipher: membuka, memeriksa kunci, dan migrasi skema.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};

use crate::{
    Error, Result,
    key::{DbKey, KeyStore},
    t,
};

/// Tiap entri menaikkan versi skema satu angka. Hanya boleh ditambah di akhir;
/// entri yang sudah dirilis tidak boleh diubah.
const MIGRATIONS: &[&str] = &[
    include_str!("schema/001_settings.sql"),
    include_str!("schema/002_accounts.sql"),
    include_str!("schema/003_messages.sql"),
    include_str!("schema/004_outbox.sql"),
    include_str!("schema/005_oauth.sql"),
    include_str!("schema/006_html.sql"),
    include_str!("schema/007_marketing.sql"),
    include_str!("schema/008_label.sql"),
    include_str!("schema/009_folders.sql"),
    include_str!("schema/010_bcc.sql"),
    include_str!("schema/011_follow_up.sql"),
    include_str!("schema/012_campaign_tools.sql"),
];

/// Versi skema yang dipakai aplikasi ini.
pub(crate) const VERSION: usize = MIGRATIONS.len();

pub struct Database {
    conn: Connection,
    /// Untuk membuka sambungan kedua. `None` setelah ditutup.
    source: Option<(PathBuf, DbKey)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Create,
    Write,
    Read,
}

/// Membuka file terenkripsi dan memastikan kuncinya cocok. `key` dalam bentuk SQLCipher.
pub(crate) fn connect(path: &Path, key: &str, access: Access) -> Result<Connection> {
    let mode = match access {
        Access::Create => OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        Access::Write => OpenFlags::SQLITE_OPEN_READ_WRITE,
        Access::Read => OpenFlags::SQLITE_OPEN_READ_ONLY,
    };
    let conn = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    // Error asli dibuang karena bisa memuat teks SQL yang berisi kunci.
    conn.pragma_update(None, "key", key).map_err(|_| Error::WrongKeyOrCorrupt)?;

    // SQLite biasa mengabaikan `PRAGMA key` dan akan menulis tanpa enkripsi.
    if cipher_version(&conn)?.is_none() {
        return Err(Error::EncryptionUnavailable);
    }
    // Kunci baru diperiksa SQLCipher saat halaman pertama dibaca.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|e| {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase) => Error::WrongKeyOrCorrupt,
            _ => Error::Sqlite(e),
        }
    })?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // File sementara SQLite tidak dienkripsi, jadi simpan di memori saja.
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(conn)
}

/// Database baru dengan skema versi tertentu, untuk diisi sekaligus. Tanpa jurnal: jika
/// gagal di tengah jalan, filenya dibuang.
pub(crate) fn blank(path: &Path, key: &str, version: usize) -> Result<Connection> {
    let mut conn = connect(path, key, Access::Create)?;
    conn.pragma_update(None, "journal_mode", "OFF")?;
    conn.pragma_update(None, "synchronous", "OFF")?;
    conn.pragma_update(None, "foreign_keys", false)?;
    migrate(&mut conn, &MIGRATIONS[..version])?;
    Ok(conn)
}

impl Database {
    /// Membuka database, atau membuatnya pada pemakaian pertama.
    ///
    /// Kunci disimpan sebelum database dibuat, dan kunci baru tidak pernah dibuat
    /// jika database sudah berisi: itu akan membuat data lama hilang selamanya.
    pub fn open_or_create(path: &Path, keys: &dyn KeyStore) -> Result<Self> {
        let has_data = match fs::metadata(path) {
            Ok(meta) => meta.len() > 0,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        let key = match keys.load()? {
            Some(key) => key,
            None if has_data => return Err(Error::KeyMissing),
            None => {
                keys.save(&DbKey::generate()?)?;
                // Pakai hasil baca ulang, supaya kunci pasti sudah tersimpan benar.
                keys.load()?.ok_or(Error::KeyMissing)?
            }
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        Self::open(path, &key)
    }

    pub fn open(path: &Path, key: &DbKey) -> Result<Self> {
        let mut conn = connect(path, &key.to_sqlcipher(), Access::Create)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // FULL: status `mengirim` harus sudah di disk sebelum SMTP dipanggil.
        conn.pragma_update(None, "synchronous", "FULL")?;
        // Mati selama migrasi: menghapus tabel lama yang sedang diganti akan ikut menghapus
        // semua baris yang menunjuk ke sana. Pragma ini tidak berlaku di dalam transaksi.
        conn.pragma_update(None, "foreign_keys", false)?;
        migrate(&mut conn, MIGRATIONS)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { conn, source: Some((path.to_owned(), DbKey::from_bytes(key.as_bytes())?)) })
    }

    /// Pengganti database yang sudah dilepas filenya.
    pub(crate) fn closed() -> Self {
        let conn = Connection::open_in_memory().expect("database kosong di memori");
        Self { conn, source: None }
    }

    pub(crate) fn source(&self) -> Result<(PathBuf, DbKey)> {
        let (path, key) =
            self.source.as_ref().ok_or_else(|| Error::invalid(t!("Database sudah ditutup.")))?;
        Ok((path.clone(), DbKey::from_bytes(key.as_bytes())?))
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn schema_version(&self) -> Result<usize> {
        schema_version(&self.conn)
    }

    pub fn cipher_version(&self) -> Result<String> {
        cipher_version(&self.conn)?.ok_or(Error::EncryptionUnavailable)
    }
}

fn cipher_version(conn: &Connection) -> Result<Option<String>> {
    match conn.query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0)) {
        Ok(v) => Ok(Some(v).filter(|v| !v.is_empty())),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn schema_version(conn: &Connection) -> Result<usize> {
    let v: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    Ok(v as usize)
}

fn migrate(conn: &mut Connection, migrations: &[&str]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = schema_version(&tx)?;
    let supported = migrations.len();
    if found > supported {
        return Err(Error::SchemaTooNew { found, supported });
    }
    if found == supported {
        return Ok(());
    }
    for sql in &migrations[found..] {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", supported as u32)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_from_before_html_stay_plain_text() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn, &MIGRATIONS[..5]).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO outbox (account_id, body, updated_at) VALUES (1, 'Isi <lama>', 0);",
        )
        .unwrap();
        migrate(&mut conn, MIGRATIONS).unwrap();
        let row: (String, String, String) = conn
            .query_row("SELECT format, body, html FROM outbox", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!(row, ("text".into(), "Isi <lama>".into(), String::new()));
    }

    /// Tabel folder dibuat ulang. Email di dalamnya tidak boleh ikut terhapus.
    #[test]
    fn rebuilding_folders_keeps_every_message() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let key = DbKey::generate().unwrap();
        let old = blank(&path, &key.to_sqlcipher(), 8).unwrap();
        old.execute_batch(
            "INSERT INTO accounts (id, email, name, username, password, imap_host, imap_port,
                 imap_security, smtp_host, smtp_port, smtp_security, color)
             VALUES (1, 'a@x.id', '', '', '', '', 1, 'tls', '', 1, 'tls', 0);
             INSERT INTO folders (id, account_id, path, role, uid_validity, uid_next)
             VALUES (7, 1, 'INBOX', 'inbox', 5, 9), (8, 1, 'Drafts', 'drafts', 5, 9);
             INSERT INTO messages (id, account_id, folder_id, uid, thread_id, refs, subject,
                 from_name, from_addr, to_list, cc_list, reply_to, date, seen, flagged,
                 has_attachments, snippet)
             VALUES (3, 1, 7, 8, 3, '', 'Lama', '', '', '[]', '[]', '[]', 0, 0, 0, 0, '');
             INSERT INTO bodies VALUES (3, 'isi', NULL);
             INSERT INTO pending_ops (account_id, kind, message_row, folder_id, uid, value)
             VALUES (1, 'seen', 3, 7, 8, 1);",
        )
        .unwrap();
        drop(old);

        let db = Database::open(&path, &key).unwrap();
        let count = |sql: &str| db.conn().query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT uid_next FROM folders WHERE id = 7 AND role = 'inbox'"), 9);
        for table in ["messages", "bodies", "pending_ops"] {
            assert_eq!(count(&format!("SELECT count(*) FROM {table}")), 1, "{table}");
        }
        assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
        // Hanya draf yang dibaca ulang, supaya Bcc-nya ikut.
        assert_eq!(count("SELECT id FROM folders WHERE uid_validity IS NULL"), 8);
        // Hubungannya masih berlaku setelah tabelnya diganti.
        db.conn().execute("DELETE FROM folders WHERE id = 7", []).unwrap();
        assert_eq!(count("SELECT count(*) FROM messages"), 0);
    }

    #[test]
    fn migrations_apply_once_and_roll_back_on_failure() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn, &["CREATE TABLE a (x)"]).unwrap();
        migrate(&mut conn, &["CREATE TABLE a (x)"]).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 1);

        let broken = ["CREATE TABLE a (x)", "CREATE TABLE b (x)", "BUKAN SQL"];
        assert!(migrate(&mut conn, &broken).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 1);
        assert!(conn.prepare("SELECT * FROM b").is_err());
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 13).unwrap();
        assert!(matches!(
            migrate(&mut conn, MIGRATIONS),
            Err(Error::SchemaTooNew { found: 13, .. })
        ));
    }
}
