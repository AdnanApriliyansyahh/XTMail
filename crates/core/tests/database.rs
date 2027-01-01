use std::{cell::RefCell, fs, path::Path};

use mail_core::{
    Database, Error, Result,
    key::{DbKey, KeyStore, WindowsKeyStore},
};
use rusqlite::Connection;
use tempfile::tempdir;

#[derive(Default)]
struct MemoryKeys(RefCell<Option<Vec<u8>>>);

impl KeyStore for MemoryKeys {
    fn load(&self) -> Result<Option<DbKey>> {
        self.0.borrow().as_deref().map(DbKey::from_bytes).transpose()
    }
    fn save(&self, key: &DbKey) -> Result<()> {
        *self.0.borrow_mut() = Some(key.as_bytes().to_vec());
        Ok(())
    }
}

const SECRET: &str = "RAHASIA-penawaran-kamar-hotel";

fn put(db: &Database) {
    db.conn().execute("INSERT INTO settings VALUES ('uji', ?1)", [SECRET]).unwrap();
}

fn get(db: &Database) -> String {
    db.conn().query_row("SELECT value FROM settings WHERE key = 'uji'", [], |r| r.get(0)).unwrap()
}

fn assert_no_plaintext(dir: &Path) {
    let mut checked = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        // Berkas -shm hanya indeks WAL dan terkunci selama database terbuka.
        if path.extension().is_some_and(|e| e == "db-shm") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        for needle in [SECRET.as_bytes(), b"SQLite format 3", b"CREATE TABLE"] {
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "teks asli ditemukan di {path:?}"
            );
        }
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn data_survives_reopen_with_same_key() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("baru").join("mail.db");
    let keys = MemoryKeys::default();
    put(&Database::open_or_create(&path, &keys).unwrap());
    let db = Database::open_or_create(&path, &keys).unwrap();
    assert_eq!(get(&db), SECRET);
    assert!(db.schema_version().unwrap() >= 1);
    assert!(!db.cipher_version().unwrap().is_empty());
}

#[test]
fn file_and_wal_contain_no_plaintext() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let db = Database::open_or_create(&path, &MemoryKeys::default()).unwrap();
    put(&db);
    assert!(fs::metadata(dir.path().join("mail.db-wal")).unwrap().len() > 0);
    assert_no_plaintext(dir.path());
    drop(db);
    assert_no_plaintext(dir.path());
}

#[test]
fn cannot_open_without_key_or_with_wrong_key() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let keys = MemoryKeys::default();
    put(&Database::open_or_create(&path, &keys).unwrap());

    let plain = Connection::open(&path).unwrap();
    assert!(plain.prepare("SELECT * FROM sqlite_master").is_err());
    drop(plain);

    let wrong = DbKey::generate().unwrap();
    assert!(matches!(Database::open(&path, &wrong), Err(Error::WrongKeyOrCorrupt)));

    // Percobaan yang gagal tidak merusak data.
    assert_eq!(get(&Database::open_or_create(&path, &keys).unwrap()), SECRET);
}

#[test]
fn missing_key_never_replaces_existing_data() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    put(&Database::open_or_create(&path, &MemoryKeys::default()).unwrap());
    let before = fs::read(&path).unwrap();

    let empty = MemoryKeys::default();
    assert!(matches!(Database::open_or_create(&path, &empty), Err(Error::KeyMissing)));
    assert!(empty.0.borrow().is_none(), "kunci baru tidak boleh dibuat");
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn full_text_search_works_encrypted() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let db = Database::open_or_create(&path, &MemoryKeys::default()).unwrap();
    db.conn()
        .execute_batch(
            "CREATE VIRTUAL TABLE cari USING fts5(isi);
             INSERT INTO cari VALUES ('RAHASIA-penawaran-kamar-hotel'), ('laporan bulanan');",
        )
        .unwrap();
    let hits: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM cari WHERE cari MATCH 'penawaran'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(hits, 1);
    assert_no_plaintext(dir.path());
}

/// Memakai Credential Manager sungguhan dengan nama khusus tes, lalu dihapus.
#[test]
fn windows_credential_manager_round_trip() {
    struct Cleanup(WindowsKeyStore);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.delete();
        }
    }
    let service = format!("rust-my-mail-test-{}", std::process::id());
    let keys = Cleanup(WindowsKeyStore::new(&service).unwrap());
    assert!(keys.0.load().unwrap().is_none());

    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    put(&Database::open_or_create(&path, &keys.0).unwrap());

    let again = WindowsKeyStore::new(&service).unwrap();
    assert_eq!(get(&Database::open_or_create(&path, &again).unwrap()), SECRET);

    keys.0.delete().unwrap();
    assert!(again.load().unwrap().is_none());
}
