//! Folder lain di server, arsip, dan balasan siap pakai.

mod common;

use common::*;
use mail_core::{
    Event, Role, Target,
    view::{Filter, ListQuery, Place, ThreadRow},
};
use serde_json::json;

const EMAIL: &str = "budi@contoh.id";
const PLACED: &str = "SELECT count(*) FROM messages WHERE uid IS NOT NULL";
const WAITING: &str = "SELECT count(*) FROM pending_ops";

fn list(app: &App, place: Place, folder: Option<i64>, search: &str) -> Vec<ThreadRow> {
    let search = search.into();
    let query = ListQuery { place, account: None, folder, filter: Filter::All, search, limit: 50 };
    app.mail.threads(&query).unwrap()
}

fn put(server: &MailServer, path: &str, subject: &str, id: &str, labels: &[&str]) {
    let raw = crlf(&email("Klien <k@x.id>", subject, id, "", "Isi surat"));
    server.call("append", json!({ "email": EMAIL, "path": path, "raw": raw, "labels": labels }));
}

/// Yang masih ada di folder server. Server sederhana hanya menandai yang sudah dipindah.
fn kept(server: &MailServer, path: &str) -> usize {
    server.list(EMAIL, path).iter().filter(|m| !has_flag(m, "\\Deleted")).count()
}

async fn sync_until(app: &App, what: &str, mut check: impl FnMut() -> bool) {
    until(what, || {
        app.mail.sync_now();
        // Permintaan berikutnya memulai putaran baru, jadi beri waktu sampai folder lain terbaca.
        std::thread::sleep(std::time::Duration::from_millis(200));
        check().then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn other_folders_are_listed_searched_and_used_as_targets() {
    for (kind, path) in [("modern", "Tamu &- Rapat"), ("sederhana", "INBOX.Tamu &- Rapat")] {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        server.call("createFolder", json!({ "email": EMAIL, "path": path }));
        put(&server, path, "Rapat lama", "1@x", &[]);
        put(&server, "INBOX", "Surat baru", "2@x", &[]);
        app.add(account).await;
        app.until_count(PLACED, 2).await;

        let folders = app.mail.counts(None).unwrap().folders;
        assert_eq!(folders.len(), 1, "{kind}: {folders:?}");
        assert_eq!((&*folders[0].name, folders[0].unread), ("Tamu & Rapat", 1), "{kind}");
        let folder = folders[0].id;
        assert_eq!(list(&app, Place::Folder, Some(folder), "").len(), 1);
        assert_eq!(list(&app, Place::Folder, None, "").len(), 0);
        assert_eq!(list(&app, Place::Inbox, None, "").len(), 1);
        assert_eq!(list(&app, Place::Inbox, None, "rapat").len(), 1, "pencarian semua folder");

        let ids = app.ids("f.role = 'inbox'");
        let moved = app.mail.move_to(&ids, Target::Folder(folder)).unwrap();
        until("sampai di server", || (kept(&server, path) == 2).then_some(())).await;
        until("hilang dari inbox server", || (kept(&server, "INBOX") == 0).then_some(())).await;
        app.mail.restore(&moved).await.unwrap();
        until("kembali di server", || (kept(&server, "INBOX") == 1).then_some(())).await;
        app.until_count(WAITING, 0).await;

        // Email baru di folder lain tampil tanpa notifikasi.
        put(&server, path, "Rapat baru", "3@x", &[]);
        sync_until(&app, "email baru di folder", || {
            list(&app, Place::Folder, Some(folder), "").len() == 2
        })
        .await;
        let events = app.events.lock().unwrap();
        assert!(!events.try_iter().any(|e| matches!(e, Event::Arrived(_))), "{kind}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_target_must_belong_to_the_same_account() {
    let server = MailServer::start();
    let app = App::start();
    let first = server.account(EMAIL, "modern");
    let second = server.account("sari@contoh.id", "modern");
    server.call("createFolder", json!({ "email": "sari@contoh.id", "path": "Klien" }));
    put(&server, "INBOX", "Surat", "1@x", &[]);
    app.add(first).await;
    app.add(second).await;
    app.until_count(PLACED, 1).await;
    app.until_count("SELECT count(*) FROM folders WHERE role = 'other'", 1).await;
    let folder = app.mail.counts(None).unwrap().folders[0].id;
    let error = app.mail.move_to(&app.ids("1"), Target::Folder(folder)).unwrap_err();
    assert!(error.to_string().contains("bukan milik"), "{error}");
    assert_eq!(app.ids("f.role = 'inbox'").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn archiving_creates_the_folder_when_the_server_has_none() {
    for (kind, path) in [("modern", "Archive"), ("sederhana", "INBOX.Archive")] {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        put(&server, "INBOX", "Pertama", "1@x", &[]);
        put(&server, "INBOX", "Kedua", "2@x", &[]);
        app.add(account).await;
        app.until_count(PLACED, 2).await;
        app.until_count("SELECT count(*) FROM accounts WHERE state = 'ok'", 1).await;
        assert_eq!(app.count("SELECT count(*) FROM folders WHERE role = 'archive'"), 0);

        // Saat offline pun langsung terlihat di Arsip, dan bertahan sampai tersambung lagi.
        server.call("stop", json!({ "email": EMAIL }));
        let first = app.ids("m.subject = 'Pertama'");
        let moved = app.mail.move_to(&first, Role::Archive).unwrap();
        assert_eq!(list(&app, Place::Archive, None, "").len(), 1);
        let app = app.restart();
        server.call("start", json!({ "email": EMAIL }));
        app.mail.sync_now();
        app.until_count(WAITING, 0).await;
        app.until_count(PLACED, 2).await;
        let on_server = server.call("list", json!({ "email": EMAIL, "path": path }));
        assert_eq!(on_server.as_array().unwrap().len(), 1, "{kind}");
        assert_eq!(app.ids("f.role = 'archive'"), first, "{kind}: baris yang sama, bukan unduhan");

        app.mail.restore(&moved).await.unwrap();
        until("kembali ke inbox", || (kept(&server, "INBOX") == 2).then_some(())).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_creates_the_trash_when_the_server_has_none() {
    for (kind, had, path) in
        [("modern", "Sampah", "Trash"), ("sederhana", "INBOX.Trash", "INBOX.Trash")]
    {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        server.call("deleteFolder", json!({ "email": EMAIL, "path": had }));
        put(&server, "INBOX", "Penting", "1@x", &[]);
        app.add(account).await;
        app.until_count(PLACED, 1).await;
        app.until_count("SELECT count(*) FROM accounts WHERE state = 'ok'", 1).await;
        assert_eq!(app.count("SELECT count(*) FROM folders WHERE role = 'trash'"), 0, "{kind}");

        let moved = app.mail.delete(&app.ids("1")).unwrap();
        assert_eq!(moved.len(), 1, "{kind}: dipindah, bukan dihapus permanen");
        assert_eq!(list(&app, Place::Trash, None, "").len(), 1, "{kind}");
        app.until_count(WAITING, 0).await;
        app.until_count(PLACED, 1).await;
        assert_eq!((kept(&server, "INBOX"), kept(&server, path)), (0, 1), "{kind}");
        app.mail.restore(&moved).await.unwrap();
        until("kembali ke inbox", || (kept(&server, "INBOX") == 1).then_some(())).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_is_created_on_the_server() {
    for kind in ["modern", "sederhana"] {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        put(&server, "INBOX", "Surat", "1@x", &[]);
        let account = app.add(account).await;
        app.until_count(PLACED, 1).await;
        let folder = app.mail.create_folder(account, "  Klien é & Co ").await.unwrap();
        let folders = app.mail.counts(None).unwrap().folders;
        assert_eq!((folders.len(), folders[0].id), (1, folder), "{kind}");
        assert_eq!(folders[0].name, "Klien é & Co", "{kind}");
        for bad in ["", "a/b", "a*", "klien É & co", "Inbox"] {
            assert!(app.mail.create_folder(account, bad).await.is_err(), "{kind}: {bad}");
        }
        app.mail.move_to(&app.ids("1"), Target::Folder(folder)).unwrap();
        app.until_count(WAITING, 0).await;
        app.until_count(PLACED, 1).await;
        assert_eq!(kept(&server, "INBOX"), 0, "{kind}");
        assert_eq!(app.mail.counts(None).unwrap().folders[0].id, folder, "{kind}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_returns_when_its_target_folder_disappeared() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.call("createFolder", json!({ "email": EMAIL, "path": "Klien" }));
    put(&server, "INBOX", "Surat", "1@x", &[]);
    app.add(account).await;
    app.until_count(PLACED, 1).await;
    let folder = app.mail.counts(None).unwrap().folders[0].id;
    server.call("stop", json!({ "email": EMAIL }));
    app.mail.move_to(&app.ids("1"), Target::Folder(folder)).unwrap();
    server.call("deleteFolder", json!({ "email": EMAIL, "path": "Klien" }));
    server.call("start", json!({ "email": EMAIL }));
    app.mail.sync_now();
    app.until_count("SELECT count(*) FROM folders WHERE role = 'other'", 0).await;
    app.until_count(WAITING, 0).await;
    assert_eq!(app.ids("f.role = 'inbox' AND m.uid IS NOT NULL").len(), 1);
    assert_eq!(kept(&server, "INBOX"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forbidden_folder_does_not_stop_the_account() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.call("createFolder", json!({ "email": EMAIL, "path": "Terlarang" }));
    server.call("createFolder", json!({ "email": EMAIL, "path": "Umum" }));
    put(&server, "Umum", "Terbaca", "1@x", &[]);
    app.add(account).await;
    app.until_count(PLACED, 1).await;
    put(&server, "INBOX", "Menyusul", "2@x", &[]);
    app.until_count(PLACED, 2).await;
    assert_eq!(app.count("SELECT count(*) FROM accounts WHERE state = 'ok'"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn gmail_shows_only_archived_mail_and_no_duplicates() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "gmail");
    server.call("createFolder", json!({ "email": EMAIL, "path": "Klien" }));
    // Email yang sama ada di inbox, di label Klien, dan di Semua.
    put(&server, "INBOX", "Di inbox", "1@x", &[]);
    put(&server, "Klien", "Di inbox", "1@x", &[]);
    put(&server, "Semua", "Di inbox", "1@x", &["\\Inbox", "Klien"]);
    put(&server, "Semua", "Terkirim saja", "2@x", &["\\Sent"]);
    put(&server, "Semua", "Sudah diarsipkan", "3@x", &[]);
    app.add(account).await;
    app.until_count(PLACED, 3).await;
    app.until_count("SELECT count(*) FROM accounts WHERE state = 'ok'", 1).await;

    let names: Vec<_> =
        app.mail.counts(None).unwrap().folders.into_iter().map(|f| f.name).collect();
    // Folder "Arsip" milik pengguna hanyalah label biasa di Gmail.
    assert_eq!(names, ["Arsip", "Klien"]);
    let archive = list(&app, Place::Archive, None, "");
    assert_eq!(archive.len(), 1);
    assert_eq!(archive[0].latest.subject, "Sudah diarsipkan");

    let found = list(&app, Place::Inbox, None, "inbox");
    assert_eq!((found.len(), found[0].ids.len(), found[0].count), (1, 2, 1));
    let inbox = app.ids("f.role = 'inbox'");
    let open = app.mail.conversation(inbox[0]).unwrap();
    assert_eq!((open.len(), open[0].id), (1, inbox[0]));
    app.mail.set_seen(&inbox, true).unwrap();
    assert_eq!(app.ids("m.message_id = '1@x' AND m.seen").len(), 2, "salinannya ikut dibaca");

    app.mail.move_to(&inbox, Role::Archive).unwrap();
    app.until_count(WAITING, 0).await;
    assert_eq!(kept(&server, "INBOX"), 0);
    assert_eq!(kept(&server, "Klien"), 1, "labelnya tetap");
}

#[tokio::test]
async fn canned_replies_are_cleaned_and_unique() {
    let app = App::start();
    let html =
        "<p onclick=\"x()\">Terima <b>kasih</b></p><script>x()</script><img src=\"cid:a\">\n\n";
    let id = app.mail.save_reply(None, "  Terima kasih ", html).unwrap();
    let saved = app.mail.replies().unwrap();
    assert_eq!((&*saved[0].name, &*saved[0].preview), ("Terima kasih", "Terima kasih"));
    assert!(saved[0].html.contains("<b>kasih</b>"));
    assert_eq!(saved[0].html.trim(), saved[0].html);
    for bad in ["script", "onclick", "cid:"] {
        assert!(!saved[0].html.contains(bad), "{}", saved[0].html);
    }
    assert!(app.mail.save_reply(None, "terima KASIH", "<p>Lain</p>").is_err());
    assert!(app.mail.save_reply(None, "", "<p>Lain</p>").is_err());
    assert!(app.mail.save_reply(None, "Kosong", "<p> </p>").is_err());
    app.mail.save_reply(Some(id), "Ucapan", "<p>Baru</p>").unwrap();
    let saved = app.mail.replies().unwrap();
    assert_eq!((saved.len(), &*saved[0].name, &*saved[0].preview), (1, "Ucapan", "Baru"));
    app.mail.delete_reply(id).unwrap();
    assert!(app.mail.replies().unwrap().is_empty());
}
