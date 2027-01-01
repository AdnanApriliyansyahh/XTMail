mod common;

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
};

use common::*;
use mail_core::{
    Result,
    backup::{self, Opened},
    campaigns::{Audience, CampaignInput},
    contacts::{ContactInput, ContactQuery, Status},
    key::{DbKey, KeyStore},
    outbox::{Compose, DraftInput, Format},
    view::{Filter, ListQuery, Place},
};
use rusqlite::Connection;
use serde_json::json;
use tempfile::{TempDir, tempdir};

const EMAIL: &str = "budi@contoh.id";
const PASSWORD: &str = "kuda 'biru' minum kopi";

#[derive(Default)]
struct Keys(RefCell<Option<Vec<u8>>>);

impl Keys {
    fn holding(key: &[u8]) -> Self {
        Self(RefCell::new(Some(key.to_vec())))
    }
}

impl KeyStore for Keys {
    fn load(&self) -> Result<Option<DbKey>> {
        self.0.borrow().as_deref().map(DbKey::from_bytes).transpose()
    }
    fn save(&self, key: &DbKey) -> Result<()> {
        *self.0.borrow_mut() = Some(key.as_bytes().to_vec());
        Ok(())
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    all
}

/// Membuat backup dan mengembalikan filenya.
fn back_up(app: &App, folder: &Path) -> PathBuf {
    let before = files(folder);
    app.mail.set_backup(Some(folder), Some(PASSWORD)).unwrap();
    app.mail.back_up().unwrap();
    files(folder).into_iter().find(|f| !before.contains(f)).unwrap()
}

fn open(file: &Path) -> Opened {
    backup::open(file, PASSWORD).unwrap()
}

/// Memulihkan di "komputer lain": belum ada database maupun kunci.
fn elsewhere(file: &Path) -> App {
    let dir = tempdir().unwrap();
    let keys = Keys::default();
    backup::restore(&open(file), &dir.path().join("mail.db"), &keys, || ()).unwrap();
    assert_eq!(files(dir.path()).len(), 1, "tidak ada sisa file sementara");
    let key = keys.0.take().unwrap();
    App::existing(dir, key)
}

fn refused(result: Result<Opened>) -> String {
    match result {
        Ok(_) => panic!("seharusnya ditolak"),
        Err(e) => e.to_string(),
    }
}

fn add_contact(app: &App, name: &str, email: &str) -> i64 {
    let input = ContactInput { name: name.into(), email: email.into(), ..Default::default() };
    app.mail.save_contact(&input).unwrap()
}

fn sql(app: &App, sql: &str) {
    app.peek().conn().execute_batch(sql).unwrap();
}

async fn ready(app: &App) {
    until("akun siap", || {
        app.mail.accounts().unwrap().iter().all(|a| a.state == "ok").then_some(())
    })
    .await;
}

fn campaign(app: &App, account: i64) -> i64 {
    let c = app.mail.create_campaign().unwrap();
    let input = CampaignInput {
        id: c.id,
        name: "Promo".into(),
        account_id: account,
        audience: Audience { all: true, ..Default::default() },
        daily_limit: 300,
        delay_seconds: 45,
        scheduled_at: None,
        subject_b: String::new(),
        follow_days: 0,
    };
    app.mail.save_campaign(&input).unwrap();
    let content = DraftInput {
        remind_days: 0,
        blocks: String::new(),
        id: c.content_id.unwrap(),
        account_id: account,
        to: String::new(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Promo".into(),
        body: String::new(),
        format: Format::Rich,
        html: "<p>Halo</p>".into(),
    };
    app.mail.save_draft(&content).unwrap();
    c.id
}

#[test]
fn a_backup_opens_only_with_its_password_and_contains_no_logins() {
    let app = App::start();
    let id = add_contact(&app, "Ibu Rahasia", "rahasia@tamu.id");
    sql(
        &app,
        "INSERT INTO accounts (id, email, name, username, password, imap_host, imap_port,
             imap_security, smtp_host, smtp_port, smtp_security, color, auth, refresh_token,
             access_token, token_expires)
         VALUES (1, 'a@x.id', 'A', 'a@x.id', 'sandi-a', 'h', 1, 'tls', 'h', 1, 'tls', 0, 'password', NULL, NULL, NULL),
                (2, 'b@x.id', 'B', 'b@x.id', '', 'h', 1, 'tls', 'h', 1, 'tls', 0, 'google', 'segar', 'akses', 9);",
    );
    let folder = tempdir().unwrap();
    assert!(app.mail.set_backup(Some(folder.path()), Some("pendek")).is_err());
    assert!(app.mail.set_backup(None, Some(PASSWORD)).is_err(), "folder wajib");
    assert_eq!(app.mail.backup_status().unwrap().folder, None);
    assert!(app.mail.back_up().is_err());
    let file = back_up(&app, folder.path());

    let bytes = fs::read(&file).unwrap();
    for text in ["Rahasia", "rahasia@tamu.id", "SQLite format 3", "CREATE TABLE", "sandi-a"] {
        assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()), "{text} terbaca");
    }
    for wrong in ["", "kuda 'biru' minum kop", "KUDA 'BIRU' MINUM KOPI"] {
        assert!(refused(backup::open(&file, wrong)).contains("Password pemulihan salah"));
    }

    // Bisa dibuka alat SQLCipher biasa, jadi data tidak terkunci di aplikasi ini.
    let plain = Connection::open(&file).unwrap();
    plain.pragma_update(None, "key", PASSWORD).unwrap();
    let secrets: i64 = plain
        .query_row(
            "SELECT count(*) FROM accounts WHERE password <> '' OR refresh_token IS NOT NULL
                 OR access_token IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(secrets, 0);
    let state: i64 = plain
        .query_row("SELECT count(*) FROM settings WHERE key = 'backup'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(state, 0, "kunci backup tidak ikut");
    drop(plain);

    let info = open(&file).info().clone();
    assert_eq!((info.accounts.len(), info.contacts, info.campaigns), (2, 1, 0));

    let other = elsewhere(&file);
    assert_eq!(other.mail.contact(id).unwrap().name, "Ibu Rahasia");
    assert!(other.mail.accounts().unwrap().iter().all(|a| a.state == "auth"));
    assert_eq!(other.mail.backup_status().unwrap().folder, None, "folder komputer lama tidak ikut");
    // Nomor baru tidak memakai ulang nomor lama.
    assert!(add_contact(&other, "Baru", "baru@tamu.id") > id);
}

#[tokio::test(flavor = "multi_thread")]
async fn restoring_on_another_computer_keeps_everything_but_sends_nothing() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let input = server.account(EMAIL, "modern");
    for i in 0..3 {
        server.append(
            EMAIL,
            &format!(
                "From: Tamu <t{i}@x.id>\nTo: {EMAIL}\nSubject: Reservasi {i}\n\
                 Message-ID: <r{i}@x.id>\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=b\n\n\
                 --b\nContent-Type: text/plain\n\nkamar unik{i}\n--b\nContent-Type: application/pdf\n\
                 Content-Disposition: attachment; filename=a.pdf\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQgdWpp\n--b--\n"
            ),
        );
    }
    let account = app.add(input).await;
    ready(&app).await;
    app.until_count("SELECT count(*) FROM bodies", 3).await;
    let file_id = app.count("SELECT min(id) FROM attachments");
    let dir = tempdir().unwrap();
    app.mail.save_attachment(file_id, &dir.path().join("a.pdf")).await.unwrap();

    for i in 0..3 {
        add_contact(&app, "", &format!("k{i}@tamu.id"));
    }
    app.mail.unsubscribe("k2@tamu.id").unwrap();
    let id = campaign(&app, account);
    app.mail.start_campaign(id).unwrap();
    until("satu terkirim", || (app.mail.campaign(id).unwrap().tally.sent == 1).then_some(())).await;
    let draft = app.mail.compose(Compose::New, None, None).await.unwrap();
    let text = DraftInput {
        remind_days: 0,
        blocks: String::new(),
        id: draft.id,
        account_id: account,
        to: "tamu@x.id".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Antre".into(),
        body: "Halo".into(),
        format: Format::Text,
        html: String::new(),
    };
    app.mail.save_draft(&text).unwrap();
    app.mail.send(draft.id).unwrap();

    let folder = tempdir().unwrap();
    let file = back_up(&app, folder.path());
    app.mail.stop();
    let sent = server.call("smtp", json!({})).as_array().unwrap().len();

    let other = elsewhere(&file);
    assert_eq!(other.count("SELECT count(*) FROM attachments WHERE content IS NOT NULL"), 0);
    other.mail.start().unwrap();
    until("perlu login", || (other.mail.accounts().unwrap()[0].state == "auth").then_some(()))
        .await;
    let c = other.mail.campaign(id).unwrap();
    assert_eq!((c.status.as_str(), c.tally.sent, c.tally.pending), ("paused", 1, 1));
    assert!(c.note.unwrap().contains("Dipulihkan dari backup"));
    let waiting = other.mail.outbox(None).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(serde_json::to_value(&waiting[0]).unwrap()["status"], "uncertain");
    let query = ContactQuery { search: "k2".into(), ..Default::default() };
    assert!(other.mail.contacts(&query).unwrap().rows[0].status == Status::Unsubscribed);

    // Pencarian bekerja tanpa membangun ulang indeks.
    let search = |text: &str| ListQuery {
        place: Place::Inbox,
        account: None,
        folder: None,
        filter: Filter::All,
        search: text.into(),
        limit: 50,
    };
    let found = other.mail.threads(&search("unik1")).unwrap();
    assert_eq!(found.len(), 1);

    // Setelah login ulang, email dilanjutkan, bukan diunduh dari awal.
    let mut again = server_input(&other, account);
    again.password = None;
    let refused = other.mail.save_account(Some(account), again.clone()).await.unwrap_err();
    assert!(refused.to_string().contains("Kata sandi belum diisi"));
    again.password = Some("sandi-uji".into());
    let known = other.count("SELECT max(id) FROM messages");
    assert!(other.mail.save_account(Some(account), again).await.unwrap().report.ok());
    ready(&other).await;
    server.append(
        EMAIL,
        "From: b@x.id\nTo: budi@contoh.id\nSubject: Baru\nMessage-ID: <baru@x.id>\n\nunikbaru\n",
    );
    other.mail.sync_now();
    until("email baru", || {
        (other.mail.threads(&search("unikbaru")).unwrap().len() == 1).then_some(())
    })
    .await;
    assert_eq!(
        other.count("SELECT count(*) FROM messages WHERE message_id LIKE '%r%@x.id%'"),
        3 + 1
    );
    assert!(other.count(&format!("SELECT count(*) FROM messages WHERE id <= {known}")) >= 3);
    other.mail.save_attachment(file_id, &dir.path().join("lagi.pdf")).await.unwrap();
    other.mail.delete(&found[0].ids).unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(server.call("smtp", json!({})).as_array().unwrap().len(), sent);
}

fn server_input(app: &App, id: i64) -> mail_core::accounts::AccountInput {
    let a = app.mail.accounts().unwrap().into_iter().find(|a| a.id == id).unwrap();
    input(&a.email, a.imap.port, a.smtp.port)
}

#[test]
fn restoring_over_existing_data_keeps_what_is_newer() {
    let app = App::start();
    let keep = add_contact(&app, "Lama", "lama@tamu.id");
    add_contact(&app, "Dua", "dua@tamu.id");
    sql(
        &app,
        "INSERT INTO accounts (id, email, name, username, password, imap_host, imap_port,
             imap_security, smtp_host, smtp_port, smtp_security, color)
         VALUES (1, 'a@x.id', 'A', 'a@x.id', 'sandi-a', 'h', 1, 'tls', 'h', 1, 'tls', 0);
         INSERT INTO campaigns (id, name, account_id, sender, status, audience, daily_limit,
             delay_seconds, created_at, updated_at)
         VALUES (1, 'P', 1, 'a@x.id', 'running', '{\"all\":true,\"lists\":[],\"tags\":[]}', 9, 9, 0, 0);
         INSERT INTO campaign_recipients (campaign_id, email, code)
         VALUES (1, 'lama@tamu.id', 'k1'), (1, 'dua@tamu.id', 'k2');",
    );
    let folder = tempdir().unwrap();
    let file = back_up(&app, folder.path());

    // Terjadi setelah backup dibuat.
    app.mail.set_pin(None, "2468").unwrap();
    sql(&app, "UPDATE campaign_recipients SET status = 'sent', sent_at = 5 WHERE code = 'k1'");
    app.mail.unsubscribe("dua@tamu.id").unwrap();
    sql(&app, "DELETE FROM contacts WHERE email = 'lama@tamu.id'");

    let (path, keys) = (app.db_path(), Keys::holding(app.key()));
    let opened = open(&file);
    backup::restore(&opened, &path, &keys, || app.mail.close()).unwrap();
    assert!(app.mail.accounts().is_err(), "database lama sudah dilepas");
    let app = app.restart_only();

    assert_eq!(app.mail.contact(keep).unwrap().name, "Lama");
    let query = ContactQuery { search: "dua".into(), ..Default::default() };
    assert!(app.mail.contacts(&query).unwrap().rows[0].status == Status::Unsubscribed);
    let c = app.mail.campaign(1).unwrap();
    assert_eq!((c.status.as_str(), c.tally.sent, c.tally.pending), ("paused", 1, 1));
    assert_eq!(
        app.count("SELECT count(*) FROM accounts WHERE password = 'sandi-a' AND state = 'new'"),
        1
    );
    let status = app.mail.backup_status().unwrap();
    assert_eq!(status.folder.as_deref(), folder.path().to_str(), "backup harian tetap jalan");
    app.mail.back_up().unwrap();
    // Memulihkan backup lama tidak boleh menjadi jalan melewati PIN, tetapi PIN tidak ikut
    // terbawa ke komputer lain.
    assert!(app.mail.pin_enabled().unwrap());
    let latest = files(folder.path()).into_iter().max().unwrap();
    assert!(!elsewhere(&latest).mail.pin_enabled().unwrap());

    // Data sebelum dipulihkan masih ada dan bisa dibuka dengan kunci yang sama.
    let dir = path.parent().unwrap();
    let old = files(dir).into_iter().find(|f| f.to_str().unwrap().contains("sebelum")).unwrap();
    let old = mail_core::Database::open(&old, &DbKey::from_bytes(app.key()).unwrap()).unwrap();
    let left: i64 =
        old.conn().query_row("SELECT count(*) FROM contacts", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 1);
}

#[test]
fn a_database_that_cannot_be_opened_is_replaced_but_kept() {
    let app = App::start();
    add_contact(&app, "A", "a@tamu.id");
    let folder = tempdir().unwrap();
    let file = back_up(&app, folder.path());

    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    fs::write(&path, vec![7; 9000]).unwrap();
    fs::write(dir.path().join("mail.db-wal"), b"sisa").unwrap();
    let keys = Keys::default();
    backup::restore(&open(&file), &path, &keys, || ()).unwrap();
    let kept = files(dir.path());
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(kept.iter().any(|f| fs::read(f).unwrap() == vec![7; 9000]));
    let key = keys.0.take().unwrap();
    assert_eq!(App::existing(dir, key).mail.contact_groups().unwrap().total, 1);
}

#[test]
fn an_interrupted_restore_is_finished_on_the_next_start() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mail.db");
    backup::finish(&path).unwrap();
    // Mati setelah database lama dipindah, sebelum yang baru dipasang.
    fs::write(dir.path().join("mail.pulih"), b"baru").unwrap();
    fs::write(dir.path().join("mail.db-wal"), b"wal lama").unwrap();
    backup::finish(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"baru");
    assert!(!dir.path().join("mail.db-wal").exists(), "WAL lama tidak boleh menempel");
    assert!(!dir.path().join("mail.pulih").exists());
}

#[test]
fn damaged_or_foreign_files_never_touch_existing_data() {
    let app = App::start();
    for i in 0..200 {
        add_contact(&app, "Nama yang agak panjang", &format!("k{i}@tamu.id"));
    }
    let folder = tempdir().unwrap();
    let file = back_up(&app, folder.path());
    let good = fs::read(&file).unwrap();

    let bad = folder.path().join("rusak.xtbackup");
    let mut flipped = good.clone();
    let last = flipped.len() - 2000;
    flipped[last] ^= 1;
    for content in [&flipped[..], &good[..good.len() / 2], &good[..8], b"", &[0; 5000]] {
        fs::write(&bad, content).unwrap();
        refused(backup::open(&bad, PASSWORD));
    }
    // Database SQLCipher lain dengan password yang sama.
    fs::remove_file(&bad).unwrap();
    let other = Connection::open(&bad).unwrap();
    other.pragma_update(None, "key", PASSWORD).unwrap();
    other.execute_batch("CREATE TABLE a (x)").unwrap();
    drop(other);
    assert!(refused(backup::open(&bad, PASSWORD)).contains("bukan backup XTMail"));

    // Rusak setelah diperiksa: data yang ada tetap utuh dan tetap terbuka.
    let opened = open(&file);
    fs::write(&file, &good[..good.len() / 2]).unwrap();
    let keys = Keys::holding(app.key());
    let mut closed = false;
    assert!(backup::restore(&opened, &app.db_path(), &keys, || closed = true).is_err());
    assert!(!closed);
    assert_eq!(app.mail.contact_groups().unwrap().total, 200);
}

#[test]
fn old_backups_are_tidied_without_touching_other_files() {
    let app = App::start();
    let folder = tempdir().unwrap();
    let foreign = folder.path().join("XTMail 2020-01-01 09.00.xtbackup");
    fs::write(&foreign, b"komputer lain").unwrap();
    app.mail.set_backup(Some(folder.path()), Some(PASSWORD)).unwrap();
    for _ in 0..9 {
        app.mail.back_up().unwrap();
    }
    let kept = files(folder.path());
    assert_eq!(kept.len(), 7 + 1, "{kept:?}");
    assert!(foreign.exists());
    let status = app.mail.backup_status().unwrap();
    assert!(status.last_at.is_some() && status.last_size > 0 && !status.overdue);

    // Drive dicabut: alasannya tercatat, backup terakhir tetap terlihat.
    let moved = TempDir::new().unwrap();
    app.mail.set_backup(Some(&moved.path().join("tidak ada")), None).unwrap();
    assert!(app.mail.back_up().unwrap_err().to_string().contains("tidak ditemukan"));
    let status = app.mail.backup_status().unwrap();
    assert!(status.error.unwrap().contains("tidak ditemukan"));
    assert!(status.last_at.is_some());

    app.mail.turn_off_backup().unwrap();
    assert_eq!(app.mail.backup_status().unwrap().folder, None);
    assert_eq!(files(folder.path()).len(), 8);
}

#[test]
fn a_week_without_backup_is_a_warning() {
    let app = App::start();
    let folder = tempdir().unwrap();
    back_up(&app, folder.path());
    for (days, overdue) in [(6, false), (8, true)] {
        sql(
            &app,
            &format!(
                "UPDATE settings SET value = json_set(value, '$.last_at', unixepoch() - {days} * 86400)
                 WHERE key = 'backup'"
            ),
        );
        assert_eq!(app.mail.backup_status().unwrap().overdue, overdue, "{days} hari");
    }
}
