//! Backup terenkripsi (BK-1 sampai BK-4) dan pemulihannya.
//!
//! Satu backup adalah satu database SQLCipher yang kuncinya diturunkan dari password
//! pemulihan, jadi bisa dibuka di komputer mana pun tanpa Credential Manager. Kata sandi
//! dan token akun tidak pernah ikut.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Local};
use openssl::{hash::MessageDigest, pkcs5::pbkdf2_hmac};
use rusqlite::{Connection, ErrorCode, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    Database, Error, Result,
    db::{self, Access},
    key::{DbKey, KeyStore, hex},
    pin, settings,
    store::now,
    t,
};

pub const EXTENSION: &str = "xtbackup";
pub const MIN_PASSWORD: usize = 10;
/// Jumlah backup buatan aplikasi ini yang disimpan. Yang lebih lama dihapus.
const KEEP: usize = 7;
const OVERDUE: i64 = 7 * 24 * 3600;
const RETRY: i64 = 3600;
/// Sama dengan bawaan SQLCipher 4, jadi file backup tetap bisa dibuka alat SQLCipher lain.
const ITERATIONS: usize = 256_000;
const SALT_LEN: usize = 16;

/// Tempat pengaturan backup di tabel `settings`. Memuat kunci, jadi tidak ikut dicadangkan.
const STATE: &str = "backup";
/// Penanda di dalam file backup: kapan dibuat.
const MARKER: &str = "asal_backup";

/// Kunci file backup dalam bentuk SQLCipher: kunci lalu salt. Sengaja tanpa `Debug`.
struct BackupKey(Zeroizing<String>);

impl BackupKey {
    fn derive(password: &str, salt: &[u8; SALT_LEN]) -> Result<Self> {
        let mut key = Zeroizing::new([0u8; 32]);
        pbkdf2_hmac(password.as_bytes(), salt, ITERATIONS, MessageDigest::sha512(), key.as_mut())
            .map_err(|_| Error::EncryptionUnavailable)?;
        let (key, salt) = (hex(key.as_ref()), hex(salt));
        Ok(Self(Zeroizing::new(format!("x'{}{}'", key.as_str(), salt.as_str()))))
    }

    fn new(password: &str) -> Result<Self> {
        let mut salt = [0; SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| Error::Random)?;
        Self::derive(password, &salt)
    }
}

/// Yang disimpan di database. Password pemulihannya sendiri tidak disimpan.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    folder: String,
    key: Zeroizing<String>,
    /// Kapan backup diaktifkan.
    since: i64,
    last_at: Option<i64>,
    last_size: u64,
    tried_at: Option<i64>,
    error: Option<String>,
    /// Hanya file di daftar ini yang boleh dihapus otomatis. Folder yang sama bisa berisi
    /// backup dari komputer lain.
    files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    /// `None` jika backup belum diatur.
    pub folder: Option<String>,
    pub last_at: Option<i64>,
    pub last_size: u64,
    pub error: Option<String>,
    /// Sudah lebih dari 7 hari tanpa backup baru (BK-3).
    pub overdue: bool,
    pub keep: usize,
}

fn load(conn: &Connection) -> Result<Option<Saved>> {
    let text = settings::read(conn, STATE)?.map(Zeroizing::new);
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

fn save(conn: &Connection, saved: &Saved) -> Result<()> {
    let text = Zeroizing::new(serde_json::to_string(saved).expect("selalu bisa ditulis"));
    settings::write(conn, STATE, &text)
}

pub(crate) fn status(conn: &Connection) -> Result<BackupStatus> {
    let saved = load(conn)?;
    let on = saved.is_some();
    let saved = saved.unwrap_or_default();
    Ok(BackupStatus {
        overdue: on && now() - saved.last_at.unwrap_or(saved.since) > OVERDUE,
        folder: on.then_some(saved.folder),
        last_at: saved.last_at,
        last_size: saved.last_size,
        error: saved.error,
        keep: KEEP,
    })
}

/// Mengaktifkan backup, atau mengubah folder dan passwordnya. Bagian yang `None` tetap.
pub(crate) fn configure(
    conn: &Connection,
    folder: Option<&Path>,
    password: Option<&str>,
) -> Result<()> {
    let existing = load(conn)?;
    let mut saved = existing.unwrap_or_else(|| Saved { since: now(), ..Saved::default() });
    if let Some(folder) = folder {
        let text = folder
            .to_str()
            .ok_or_else(|| Error::invalid(t!("Nama folder ini tidak bisa dipakai.")))?;
        if saved.folder != text {
            // Backup di folder lama dibiarkan, dan tidak lagi dirapikan otomatis.
            saved.files.clear();
            text.clone_into(&mut saved.folder);
        }
    }
    if let Some(password) = password {
        if password.chars().count() < MIN_PASSWORD {
            return Err(Error::invalid(t!(
                "Password pemulihan minimal {MIN_PASSWORD} karakter.",
                MIN_PASSWORD
            )));
        }
        saved.key = BackupKey::new(password)?.0;
    }
    if saved.folder.is_empty() {
        return Err(Error::invalid(t!("Pilih folder backup dulu.")));
    }
    if saved.key.is_empty() {
        return Err(Error::invalid(t!("Isi password pemulihan dulu.")));
    }
    (saved.error, saved.tried_at) = (None, None);
    save(conn, &saved)
}

/// File backup yang sudah ada tidak disentuh.
pub(crate) fn turn_off(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM settings WHERE key = ?1", [STATE])?;
    Ok(())
}

fn local(at: i64) -> DateTime<Local> {
    DateTime::from_timestamp(at, 0).unwrap_or_default().with_timezone(&Local)
}

/// Sekali tiap hari kalender. Laptop sering mati, jadi tidak menunggu genap 24 jam.
fn is_due(saved: &Saved, now: i64) -> bool {
    let today = saved.last_at.is_some_and(|at| local(at).date_naive() == local(now).date_naive());
    !today && saved.tried_at.is_none_or(|at| now - at >= RETRY || at > now)
}

pub(crate) fn due(conn: &Connection) -> Result<bool> {
    Ok(load(conn)?.is_some_and(|saved| is_due(&saved, now())))
}

/// Pekerjaan membuat satu backup. Tidak memakai sambungan utama, jadi aplikasi tetap bisa
/// dipakai selama backup dibuat.
pub(crate) struct Job {
    source: PathBuf,
    source_key: DbKey,
    folder: PathBuf,
    key: BackupKey,
}

impl Job {
    pub fn new(db: &Database) -> Result<Self> {
        let saved =
            load(db.conn())?.ok_or_else(|| Error::invalid(t!("Backup otomatis belum diatur.")))?;
        let (source, source_key) = db.source()?;
        Ok(Self { source, source_key, folder: saved.folder.into(), key: BackupKey(saved.key) })
    }

    /// Mengembalikan file yang sudah jadi dan sudah diperiksa.
    pub fn run(&self) -> Result<PathBuf> {
        if !self.folder.is_dir() {
            return Err(Error::invalid(t!(
                "Folder backup tidak ditemukan. Sambungkan lagi drive-nya atau pilih folder lain."
            )));
        }
        self.write().map_err(explain)
    }

    fn write(&self) -> Result<PathBuf> {
        let at = now();
        let name = format!("XTMail {}", local(at).format("%Y-%m-%d %H.%M"));
        let target = (1..)
            .map(|n| match n {
                1 => self.folder.join(format!("{name}.{EXTENSION}")),
                n => self.folder.join(format!("{name} ({n}).{EXTENSION}")),
            })
            .find(|path| !path.exists())
            .expect("selalu ada nama yang belum dipakai");
        let temp = Temp::new(target.with_extension("tmp"))?;
        {
            let version = db::VERSION;
            let conn = db::blank(&temp.0, &self.key.0, version)?;
            attach(&conn, &self.source, &self.source_key.to_sqlcipher(), "asal")?;
            let tx = conn.unchecked_transaction()?;
            copy_tables(&tx, true)?;
            settings::write(&tx, MARKER, &at.to_string())?;
            tx.commit()?;
        }
        inspect(&temp.0, &self.key)?;
        fs::OpenOptions::new().write(true).open(&temp.0)?.sync_all()?;
        fs::rename(&temp.0, &target)?;
        Ok(target)
    }
}

/// Penyebab kegagalan yang bisa diperbaiki pengguna.
fn explain(error: Error) -> Error {
    let full = t!("Ruang di folder backup tidak cukup.");
    let denied = t!("Folder backup tidak bisa ditulisi.");
    let text = match &error {
        Error::Sqlite(e) => match e.sqlite_error_code() {
            Some(ErrorCode::DiskFull) => full,
            Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly | ErrorCode::SystemIoFailure) => {
                denied
            }
            _ => return error,
        },
        Error::Io(e) if e.kind() == io::ErrorKind::StorageFull => full,
        Error::Io(_) => denied,
        Error::WrongKeyOrCorrupt => t!("File backup yang baru dibuat rusak, jadi tidak dipakai."),
        _ => return error,
    };
    Error::invalid(text)
}

/// Mencatat hasil dan menghapus backup lama. Dipanggil hanya setelah backup baru terbukti utuh.
pub(crate) fn record(conn: &Connection, result: &Result<PathBuf>) -> Result<()> {
    let Some(mut saved) = load(conn)? else { return Ok(()) };
    saved.tried_at = Some(now());
    match result {
        Ok(path) => {
            saved.error = None;
            saved.last_at = Some(now());
            saved.last_size = fs::metadata(path).map_or(0, |m| m.len());
            saved.files.extend(path.file_name().and_then(|n| n.to_str()).map(str::to_owned));
            let extra = saved.files.len().saturating_sub(KEEP);
            for name in saved.files.drain(..extra) {
                let _ = fs::remove_file(Path::new(&saved.folder).join(name));
            }
        }
        Err(e) => saved.error = Some(e.to_string()),
    }
    save(conn, &saved)
}

/// File sementara yang dihapus jika pekerjaannya tidak selesai.
struct Temp(PathBuf);

impl Temp {
    fn new(path: PathBuf) -> Result<Self> {
        remove(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        for suffix in SUFFIXES {
            let _ = fs::remove_file(with_suffix(&self.0, suffix));
        }
    }
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Database dan file pendampingnya.
const SUFFIXES: [&str; 3] = ["-wal", "-shm", ""];

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn attach(conn: &Connection, path: &Path, key: &str, name: &str) -> Result<()> {
    let path = path.to_str().ok_or_else(|| Error::invalid(t!("Lokasi file tidak bisa dibaca.")))?;
    conn.execute(&format!("ATTACH DATABASE ?1 AS {name} KEY ?2"), [path, key])
        .map_err(|_| Error::WrongKeyOrCorrupt)?;
    Ok(())
}

/// Menyalin semua tabel `asal`, termasuk isi indeks pencarian, ke database yang skemanya
/// sama. `public` membuang data login dan lampiran unduhan, yang bisa diunduh lagi.
fn copy_tables(conn: &Connection, public: bool) -> Result<()> {
    // sqlite_sequence paling akhir, karena berubah sendiri selama tabel lain diisi.
    let names: Vec<String> = conn
        .prepare(
            "SELECT name FROM asal.sqlite_schema WHERE type = 'table' AND rootpage > 0
                 AND name NOT LIKE 'sqlite_stat%' ORDER BY name = 'sqlite_sequence', rowid",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for table in names {
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info(?1, 'asal')")?
            .query_map([&table], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let values: Vec<&str> = columns
            .iter()
            .map(|column| match (public, table.as_str(), column.as_str()) {
                (true, "accounts", "password") => "''",
                (true, "accounts", "refresh_token" | "access_token" | "token_expires") => "NULL",
                (true, "attachments", "content") => "NULL",
                _ => column,
            })
            .collect();
        let filter = match (public, table.as_str()) {
            (true, "settings") => format!("WHERE key NOT IN ('{STATE}', '{}')", pin::KEY),
            _ => String::new(),
        };
        conn.execute_batch(&format!(
            "DELETE FROM main.{table};
             INSERT INTO main.{table} ({}) SELECT {} FROM asal.{table} {filter};",
            columns.join(", "),
            values.join(", ")
        ))?;
    }
    Ok(())
}

// ---------------------------------------------------------------- memulihkan

/// Isi sebuah backup, untuk diperiksa pengguna sebelum memulihkan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub at: i64,
    pub accounts: Vec<String>,
    pub contacts: i64,
    pub campaigns: i64,
    pub messages: i64,
}

/// Backup yang passwordnya sudah cocok dan isinya sudah diperiksa.
pub struct Opened {
    path: PathBuf,
    key: BackupKey,
    version: usize,
    info: BackupInfo,
}

impl Opened {
    pub fn info(&self) -> &BackupInfo {
        &self.info
    }
}

fn not_ours() -> Error {
    Error::invalid(t!("File ini bukan backup XTMail."))
}

/// Membaca seluruh file, jadi kerusakan ketahuan sebelum ada data yang diganti.
fn inspect(path: &Path, key: &BackupKey) -> Result<(usize, BackupInfo)> {
    let conn = db::connect(path, &key.0, Access::Read)?;
    let version = db::schema_version(&conn)?;
    if version > db::VERSION {
        return Err(Error::SchemaTooNew { found: version, supported: db::VERSION });
    }
    let damaged = conn.prepare("PRAGMA cipher_integrity_check")?.exists([])?;
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if damaged || check != "ok" {
        return Err(Error::WrongKeyOrCorrupt);
    }
    if !conn.table_exists(None, "campaigns")? {
        return Err(not_ours());
    }
    let at = settings::read(&conn, MARKER)?.and_then(|t| t.parse().ok()).ok_or_else(not_ours)?;
    let count = |table: &str| {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0))
    };
    let accounts = conn
        .prepare("SELECT email FROM accounts ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let info = BackupInfo {
        at,
        accounts,
        contacts: count("contacts")?,
        campaigns: count("campaigns")?,
        messages: count("messages")?,
    };
    Ok((version, info))
}

/// Membuka backup dengan password pemulihannya. Tidak mengubah apa pun.
pub fn open(path: &Path, password: &str) -> Result<Opened> {
    let mut salt = [0; SALT_LEN];
    let read = fs::File::open(path).and_then(|mut f| io::Read::read_exact(&mut f, &mut salt));
    match read {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Err(not_ours()),
        Err(_) => return Err(Error::invalid(t!("File backup tidak bisa dibaca."))),
    }
    let key = BackupKey::derive(password, &salt)?;
    let (version, info) = inspect(path, &key).map_err(|e| match e {
        Error::WrongKeyOrCorrupt | Error::Sqlite(_) => Error::invalid(t!(
            "Password pemulihan salah, atau file ini rusak atau bukan backup XTMail."
        )),
        e => e,
    })?;
    Ok(Opened { path: path.to_owned(), key, version, info })
}

/// Mengganti database di `target` dengan isi backup.
///
/// Database pengganti disiapkan lengkap di file lain. Baru setelah itu `close` dipanggil
/// untuk menutup database lama, dan nilainya ditahan sampai penggantian selesai. Data lama
/// tidak dihapus, hanya diganti namanya.
pub fn restore<G>(
    backup: &Opened,
    target: &Path,
    keys: &dyn KeyStore,
    close: impl FnOnce() -> G,
) -> Result<()> {
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    let stored = keys.load()?;
    let (key, fresh) = match stored {
        Some(key) => (key, false),
        None => (DbKey::generate()?, true),
    };
    let temp = Temp::new(target.with_extension("pulih-tmp"))?;
    {
        let conn = db::blank(&temp.0, &key.to_sqlcipher(), backup.version)?;
        attach(&conn, &backup.path, &backup.key.0, "asal")?;
        let tx = conn.unchecked_transaction()?;
        copy_tables(&tx, false)?;
        tx.commit()?;
    }
    // Membuka seperti biasa sekaligus menaikkan skema backup lama.
    let db = Database::open(&temp.0, &key)?;
    make_safe(db.conn(), backup.info.at)?;

    let _closed = close();
    if !fresh {
        keep_recent(db.conn(), target, &key)?;
    }
    db.conn().query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    drop(db);
    fs::OpenOptions::new().write(true).open(&temp.0)?.sync_all()?;
    if fresh {
        keys.save(&key)?;
    }
    let ready = ready(target);
    remove(&ready)?;
    fs::rename(&temp.0, &ready)?;
    finish(target).inspect_err(|_| {
        // Penggantian batal, jadi tidak boleh terjadi sendiri saat aplikasi dibuka lagi.
        let _ = fs::remove_file(&ready);
    })
}

/// Yang terjadi setelah backup dibuat tidak tercatat di dalamnya. Karena itu tidak ada email
/// yang boleh terkirim sendiri setelah dipulihkan (PRD bagian 5).
fn make_safe(conn: &Connection, at: i64) -> Result<()> {
    let when = local(at).format("%d-%m-%Y %H.%M");
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [MARKER, STATE])?;
    tx.execute(
        "UPDATE outbox SET status = 'uncertain', error = ?1
         WHERE kind = 'mail' AND status IN ('queued', 'sending')",
        [t!(
            "Dipulihkan dari backup {when}. Email ini mungkin sudah terkirim. Periksa folder \
             Terkirim sebelum mengirim ulang.",
            when
        )],
    )?;
    tx.execute(
        "UPDATE campaign_recipients SET status = 'uncertain', error = ?1 WHERE status = 'sending'",
        [t!("Dipulihkan dari backup {when} saat email ini sedang dikirim.", when)],
    )?;
    tx.execute(
        "UPDATE campaigns SET status = 'paused', next_at = NULL, note = ?1
         WHERE status IN ('scheduled', 'running', 'paused')",
        [t!(
            "Dipulihkan dari backup {when}. Email kampanye yang terkirim setelah itu tidak \
             tercatat, jadi sebagian penerima bisa menerima dua kali. Periksa folder Terkirim \
             sebelum melanjutkan.",
            when
        )],
    )?;
    tx.execute(
        "UPDATE accounts SET state = 'auth', last_sync = NULL,
             last_error = ?1",
        [t!("Dipulihkan dari backup. Masuk lagi untuk melanjutkan.")],
    )?;
    Ok(tx.commit()?)
}

/// Memulihkan di atas data yang masih ada: larangan kirim dan catatan pengiriman yang lebih
/// baru tidak boleh hilang, dan akun yang sama tidak perlu login ulang.
fn keep_recent(conn: &Connection, old: &Path, key: &DbKey) -> Result<()> {
    let same = db::connect(old, &key.to_sqlcipher(), Access::Write)
        .and_then(|c| db::schema_version(&c))
        .is_ok_and(|version| version == db::VERSION);
    // Data lama yang tidak bisa dibuka justru alasan utama memulihkan backup.
    if !same {
        return Ok(());
    }
    attach(conn, old, &key.to_sqlcipher(), "lama")?;
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "INSERT INTO suppressions (email, reason, at) SELECT email, reason, at FROM lama.suppressions
             WHERE true ON CONFLICT (email) DO UPDATE SET reason = excluded.reason, at = excluded.at
             WHERE suppressions.reason = 'bounced' AND excluded.reason = 'unsubscribed';
         UPDATE campaign_recipients SET status = l.status, attempts = l.attempts, error = l.error,
                 sent_at = l.sent_at
             FROM lama.campaign_recipients l
             WHERE l.code = campaign_recipients.code AND l.status <> 'pending';
         UPDATE campaign_recipients SET status = 'uncertain',
                 error = 'Backup dipulihkan saat email ini sedang dikirim.'
             WHERE status = 'sending';
         UPDATE accounts SET password = l.password, refresh_token = l.refresh_token,
                 access_token = l.access_token, token_expires = l.token_expires,
                 state = 'new', last_error = NULL
             FROM lama.accounts l
             WHERE l.email = accounts.email AND l.auth = accounts.auth
                 AND l.username = accounts.username AND l.imap_host = accounts.imap_host
                 AND l.smtp_host = accounts.smtp_host;",
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO settings (key, value)
         SELECT key, value FROM lama.settings WHERE key IN (?1, ?2)",
        params![STATE, pin::KEY],
    )?;
    tx.commit()?;
    conn.execute_batch("DETACH DATABASE lama")?;
    Ok(())
}

fn ready(target: &Path) -> PathBuf {
    target.with_extension("pulih")
}

/// Memasang database hasil pemulihan yang sudah siap. Dipanggil juga sebelum database dibuka,
/// untuk menyelesaikan pemulihan yang terputus karena aplikasi atau komputer mati.
pub fn finish(target: &Path) -> Result<()> {
    let ready = ready(target);
    if !ready.exists() {
        return Ok(());
    }
    let stamp = Local::now().format("%Y-%m-%d %H.%M.%S");
    let old = target.with_file_name(format!("mail sebelum dipulihkan {stamp}.db"));
    let mut moved = Vec::new();
    let result = (|| {
        for suffix in SUFFIXES {
            let (from, to) = (with_suffix(target, suffix), with_suffix(&old, suffix));
            if from.exists() {
                fs::rename(&from, &to)?;
                moved.push((from, to));
            }
        }
        fs::rename(&ready, target)
    })();
    result.map_err(|e| {
        for (from, to) in moved {
            let _ = fs::rename(to, from);
        }
        e.into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_once_per_calendar_day_and_retries_hourly() {
        let day = |d: u32, h: u32| {
            use chrono::TimeZone;
            Local.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap().timestamp()
        };
        let mut saved = Saved::default();
        assert!(is_due(&saved, day(28, 9)), "belum pernah");
        saved.last_at = Some(day(28, 9));
        saved.tried_at = saved.last_at;
        assert!(!is_due(&saved, day(28, 23)), "sudah hari ini");
        assert!(is_due(&saved, day(29, 8)), "hari baru, walau belum 24 jam");
        saved.tried_at = Some(day(29, 8));
        assert!(!is_due(&saved, day(29, 8) + 600), "baru saja gagal");
        assert!(is_due(&saved, day(29, 9)));
    }
}
