mod common;

use common::*;
use mail_core::{Event, Role, contacts::ContactInput};
use serde_json::json;

const EMAIL: &str = "budi@contoh.id";
const ALL: &str = "SELECT count(*) FROM messages WHERE uid IS NOT NULL";

async fn both_kinds(test: impl AsyncFn(&str)) {
    futures_join(test("modern"), test("sederhana")).await;
}

async fn futures_join(a: impl Future<Output = ()>, b: impl Future<Output = ()>) {
    tokio::join!(a, b);
}

/// Memaksa pemeriksaan sampai keadaan tercapai, untuk server tanpa IDLE.
async fn sync_until(app: &App, sql: &str, expected: i64) {
    until(&format!("{sql} = {expected}"), || {
        app.mail.sync_now();
        std::thread::sleep(std::time::Duration::from_millis(50));
        (app.count(sql) == expected).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_travel_both_ways() {
    both_kinds(async |kind| {
        let (sent, trash) = match kind {
            "modern" => ("Terkirim", "Sampah"),
            _ => ("INBOX.Sent", "INBOX.Trash"),
        };
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        for n in 1..=4 {
            server.append(
                EMAIL,
                &email("Klien <k@x.id>", &format!("Surat {n}"), &format!("{n}@x"), "", "Isi"),
            );
        }
        let raw = crlf(&email("budi@contoh.id", "Terkirim lama", "s@x", "", "Isi"));
        server.call(
            "append",
            json!({ "email": EMAIL, "path": sent, "raw": raw, "flags": ["\\Seen"] }),
        );
        app.add(account).await;
        app.until_count(ALL, 5).await;
        assert_eq!(app.ids("f.role = 'sent' AND m.seen").len(), 1, "{kind}");
        assert_eq!(app.ids("f.role = 'inbox' AND NOT m.seen").len(), 4, "{kind}");

        // Dari sini ke server.
        let inbox = app.ids("f.role = 'inbox'");
        let by_subject = |n: usize| app.ids(&format!("m.subject = 'Surat {n}'"))[0];
        let (first, second, third) = (by_subject(1), by_subject(2), by_subject(3));
        app.mail.set_seen(&[first], true).unwrap();
        app.mail.set_flagged(&[first], true).unwrap();
        app.mail.delete(&[second]).unwrap();
        until("bendera dan pindah sampai di server", || {
            let list = server.list(EMAIL, "INBOX");
            let shown = list.iter().filter(|m| !has_flag(m, "\\Deleted")).count();
            let flagged = list.iter().any(|m| has_flag(m, "\\Seen") && has_flag(m, "\\Flagged"));
            (shown == 3 && flagged && server.list(EMAIL, trash).len() == 1).then_some(())
        })
        .await;
        // Email yang dipindah tetap satu baris yang sama, tidak diunduh ulang.
        app.until_count("SELECT count(*) FROM pending_ops", 0).await;
        app.until_count(ALL, 5).await;
        assert_eq!(app.ids("f.role = 'trash' AND m.uid IS NOT NULL"), [second], "{kind}");

        // Hapus permanen dari Sampah.
        app.mail.delete(&[second]).unwrap();
        until("hapus permanen", || {
            let left = server.list(EMAIL, trash);
            left.iter().all(|m| has_flag(m, "\\Deleted")).then_some(())
        })
        .await;

        // Dari webmail ke sini.
        let index = server
            .list(EMAIL, "INBOX")
            .iter()
            .position(|m| m["raw"].as_str().unwrap().contains("Surat 3"))
            .unwrap();
        server.call("flags", json!({ "email": EMAIL, "index": index, "flags": ["\\Seen"] }));
        sync_until(&app, &format!("SELECT seen FROM messages WHERE id = {third}"), 1).await;
        server.call("remove", json!({ "email": EMAIL, "index": index }));
        sync_until(&app, &format!("SELECT count(*) FROM messages WHERE id = {third}"), 0).await;
        assert_eq!(
            app.count("SELECT count(*) FROM bodies"),
            app.count("SELECT count(*) FROM messages")
        );
        assert!(inbox.len() == 4);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_mail_arrives_by_itself() {
    let server = MailServer::start();
    let app = App::start();
    app.add(server.account(EMAIL, "modern")).await;
    until("akun siap", || (app.mail.accounts().unwrap()[0].state == "ok").then_some(())).await;
    for n in 0..3 {
        server.append(EMAIL, &email("k@x.id", "Baru", &format!("b{n}@x"), "", "Isi"));
        app.until_count(ALL, n + 1).await;
    }
}

/// Pengirim, subjek, dan akun dari semua email yang diumumkan sejak panggilan terakhir.
fn announced(app: &App) -> Vec<(String, String, String)> {
    let events = app.events.lock().unwrap();
    let arrived = events.try_iter().filter_map(|e| match e {
        Event::Arrived(list) => Some(list),
        _ => None,
    });
    arrived.flatten().map(|a| (a.from, a.subject, a.account)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_new_unread_inbox_mail_is_announced() {
    both_kinds(async |kind| {
        let (sent, trash) = match kind {
            "modern" => ("Terkirim", "Sampah"),
            _ => ("INBOX.Sent", "INBOX.Trash"),
        };
        let mail = |n: &str| email("Klien <k@x.id>", n, &format!("{n}@x"), "", "Isi");
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        server.append(EMAIL, &mail("Lama"));
        server.append(EMAIL, &mail("Lama 2"));
        app.add(account).await;
        app.until_count(ALL, 2).await;
        app.until_count("SELECT count(*) FROM accounts WHERE state = 'ok'", 1).await;
        assert_eq!(announced(&app), [], "{kind}: unduhan awal");

        // Pindah folder mengosongkan sebagian catatan posisi. Email baru tetap dikenali.
        app.mail.delete(&app.ids("m.subject = 'Lama 2'")).unwrap();
        until("terhapus", || (server.list(EMAIL, trash).len() == 1).then_some(())).await;
        let flags = |path: &str, n: &str, flags: &[&str]| {
            let raw = crlf(&mail(n));
            server.call(
                "append",
                json!({ "email": EMAIL, "path": path, "raw": raw, "flags": flags }),
            );
        };
        flags("INBOX", "Sudah dibaca", &["\\Seen"]);
        flags(sent, "Di folder lain", &[]);
        server.append(EMAIL, &mail("Baru"));
        sync_until(&app, ALL, 5).await;
        let expected = [("Klien".to_owned(), "Baru".to_owned(), EMAIL.to_owned())];
        assert_eq!(announced(&app), expected, "{kind}");

        // Yang datang selagi aplikasi mati diumumkan sekali saat dibuka lagi.
        app.mail.stop();
        server.append(EMAIL, &email("tanpa-nama@x.id", "Menyusul", "m@x", "", "Isi"));
        let app = app.restart();
        app.until_count(ALL, 6).await;
        let expected = ("tanpa-nama@x.id".to_owned(), "Menyusul".to_owned(), EMAIL.to_owned());
        assert_eq!(announced(&app), [expected], "{kind}");
        let app = app.restart();
        app.until_count("SELECT count(*) FROM accounts WHERE state = 'ok'", 1).await;
        app.mail.sync_now();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(announced(&app), [], "{kind}: tidak diulang");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_server_never_empties_the_local_copy() {
    both_kinds(async |kind| {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        for n in 1..=3 {
            server.append(
                EMAIL,
                &email("k@x.id", &format!("Surat {n}"), &format!("{n}@x"), "", "Isi"),
            );
        }
        app.add(account).await;
        sync_until(&app, ALL, 3).await;
        let ids = app.ids("1");
        let state = async |expected: &str| {
            until(&format!("{kind}: akun {expected}"), || {
                app.mail.sync_now();
                std::thread::sleep(std::time::Duration::from_millis(50));
                (app.mail.accounts().unwrap()[0].state == expected).then_some(())
            })
            .await;
        };
        for trouble in ["putus", "tolak"] {
            state("ok").await;
            server.call("trouble", json!({ "email": EMAIL, "kind": trouble }));
            server.append(EMAIL, &email("k@x.id", trouble, &format!("{trouble}@x"), "", "Isi"));
            state("offline").await;
            assert_eq!(app.ids("m.subject LIKE 'Surat %'"), ids, "{kind}: {trouble}");
            server.call("trouble", json!({ "email": EMAIL, "kind": null }));
            sync_until(
                &app,
                &format!("SELECT count(*) FROM messages WHERE subject = '{trouble}'"),
                1,
            )
            .await;
        }
        assert_eq!(app.ids("m.subject LIKE 'Surat %'"), ids, "{kind}: bukan unduhan ulang");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_changes_survive_restart() {
    let server = MailServer::start();
    let mut app = App::start();
    let account = server.account(EMAIL, "modern");
    for n in 1..=3 {
        server.append(EMAIL, &email("k@x.id", &format!("Surat {n}"), &format!("{n}@x"), "", "Isi"));
    }
    app.add(account).await;
    app.until_count(ALL, 3).await;

    server.call("stop", json!({ "email": EMAIL }));
    until("terlihat offline", || {
        (app.mail.accounts().unwrap()[0].state == "offline").then_some(())
    })
    .await;
    let ids = app.ids("1");
    app.mail.set_seen(&ids[..1], true).unwrap();
    app.mail.move_to(&ids[1..2], Role::Junk).unwrap();
    // Dipindah dua kali sebelum tersambung: hanya tujuan terakhir yang dikirim.
    app.mail.move_to(&ids[1..2], Role::Trash).unwrap();
    // Dipindah lalu dikembalikan: tidak ada yang dikirim.
    app.mail.delete(&ids[2..]).unwrap();
    app.mail.move_to(&ids[2..], Role::Inbox).unwrap();
    assert_eq!(app.count("SELECT count(*) FROM pending_ops"), 2);

    app = app.restart();
    assert_eq!(app.count("SELECT count(*) FROM messages"), 3, "tetap terbaca saat offline");
    server.call("start", json!({ "email": EMAIL }));
    app.mail.sync_now();
    app.until_count("SELECT count(*) FROM pending_ops", 0).await;
    assert_eq!(server.list(EMAIL, "Sampah").len(), 1);
    assert_eq!(server.list(EMAIL, "Spam").len(), 0);
    let inbox = server.list(EMAIL, "INBOX");
    assert_eq!(inbox.len(), 2);
    assert_eq!(inbox.iter().filter(|m| has_flag(m, "\\Seen")).count(), 1);
    app.until_count(ALL, 3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn large_mailbox_resumes_and_uidvalidity_change_rebuilds() {
    let server = MailServer::start();
    let mut app = App::start();
    let account = server.account(EMAIL, "modern");
    server.call("bulk", json!({ "email": EMAIL, "count": 700 }));
    app.add(account).await;
    until("sebagian terunduh", || (app.count(ALL) >= 100).then_some(())).await;
    // Yang terbaru datang lebih dulu.
    assert_eq!(app.ids("m.subject = 'Massal 700'").len(), 1);
    app = app.restart();
    app.until_count(ALL, 700).await;
    assert_eq!(app.count("SELECT count(DISTINCT message_id) FROM messages"), 700);

    server.call("uidvalidity", json!({ "email": EMAIL }));
    let old = app.count("SELECT max(id) FROM messages");
    sync_until(&app, &format!("SELECT count(*) FROM messages WHERE id > {old}"), 700).await;
    assert_eq!(app.count("SELECT count(*) FROM messages"), 700);
}

#[tokio::test(flavor = "multi_thread")]
async fn conversations_join_in_any_order() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    // Unduhan dimulai dari yang terbaru, jadi balasan selalu datang sebelum asalnya.
    server.append(EMAIL, &email("a@x.id", "Harga", "1@x", "", "Isi"));
    server.append(EMAIL, &email("b@x.id", "Re: Harga", "2@x", "In-Reply-To: <1@x>\n", "Isi"));
    server.append(EMAIL, &email("c@x.id", "Lain", "3@x", "", "Isi"));
    server.append(EMAIL, &email("a@x.id", "Re: Harga", "4@x", "References: <1@x> <2@x>\n", "Isi"));
    app.add(account).await;
    app.until_count(ALL, 4).await;
    assert_eq!(app.count("SELECT count(DISTINCT thread_id) FROM messages"), 2);
    assert_eq!(
        app.count("SELECT count(DISTINCT thread_id) FROM messages WHERE subject LIKE '%Harga'"),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_an_account_removes_everything_local() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.append(EMAIL, &email("a@x.id", "Harga", "1@x", "", "Isi rahasia"));
    let id = app.add(account).await;
    app.until_count(ALL, 1).await;
    app.mail.delete_account(id).unwrap();
    for table in ["accounts", "folders", "messages", "bodies", "thread_refs", "pending_ops"] {
        assert_eq!(app.count(&format!("SELECT count(*) FROM {table}")), 0, "{table}");
    }
    assert_eq!(
        app.count("SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'rahasia'"),
        0
    );
    assert_eq!(server.list(EMAIL, "INBOX").len(), 1, "email di server tidak disentuh");
}

#[tokio::test(flavor = "multi_thread")]
async fn moves_can_be_undone_after_reaching_the_server() {
    both_kinds(async |kind| {
        let server = MailServer::start();
        let app = App::start();
        let account = server.account(EMAIL, kind);
        for n in 1..=4 {
            let raw = email("k@x.id", &format!("Surat {n}"), &format!("{n}@x"), "", "Isi");
            server.append(EMAIL, &raw);
        }
        app.add(account).await;
        app.until_count(ALL, 4).await;
        let ids = app.ids("1");
        let inbox = || app.ids("f.role = 'inbox'").len();
        // Server sederhana hanya menandai yang sudah dipindah.
        let on_server =
            || server.list(EMAIL, "INBOX").iter().filter(|m| !has_flag(m, "\\Deleted")).count();

        // Langsung diurungkan: pemindahannya bisa belum, sedang, atau sudah dikirim.
        let moved = app.mail.delete(&ids).unwrap();
        assert_eq!((moved.len(), inbox()), (4, 0), "{kind}");
        app.mail.restore(&moved).await.unwrap();
        assert_eq!(inbox(), 4, "{kind}");
        // Email yang baru dipindah belum bisa dipindah lagi sampai nomor barunya ditemukan.
        let unsettled = "SELECT (SELECT count(*) FROM pending_ops)
            + (SELECT count(*) FROM messages WHERE uid IS NULL)";
        app.until_count(unsettled, 0).await;

        // Sudah sampai ke server.
        let moved = app.mail.move_to(&ids[..2], Role::Junk).unwrap();
        until("sampai di Spam", || {
            (app.count("SELECT count(*) FROM pending_ops") == 0 && on_server() == 2).then_some(())
        })
        .await;
        app.mail.restore(&moved).await.unwrap();
        until("kembali di server", || (on_server() == 4).then_some(())).await;
        app.until_count(ALL, 4).await;
        assert_eq!((app.ids("1"), inbox()), (ids.clone(), 4), "{kind}: tanpa kembaran");

        // Yang dihapus permanen tidak ditawarkan untuk diurungkan.
        app.until_count(unsettled, 0).await;
        app.mail.delete(&ids[..1]).unwrap();
        app.until_count(ALL, 4).await;
        assert!(app.mail.delete(&ids[..1]).unwrap().is_empty(), "{kind}");
        assert!(app.mail.restore(&moved).await.is_err(), "{kind}: sudah tidak ada");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recipients_are_suggested_from_contacts_and_mail() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.append(EMAIL, &email("Rina Kartika <rina@tamu.id>", "Halo", "1@x", "", "Isi"));
    server.append(EMAIL, &email("Rina Kontak <BUDI@tamu.id>", "Halo", "2@x", "", "Isi"));
    server.append(EMAIL, &email("Rina Promo <no-reply@toko.id>", "Promo", "3@x", "", "Isi"));
    app.add(account).await;
    app.until_count(ALL, 3).await;
    let contact = |name: &str, email: &str, company: &str| {
        let input = ContactInput {
            name: name.into(),
            email: email.into(),
            company: company.into(),
            ..Default::default()
        };
        app.mail.save_contact(&input).unwrap();
    };
    contact("Budi", "budi@tamu.id", "PT Rina Jaya");
    contact("Rini 100%", "rini@tamu.id", "");
    let found = |text: &str| -> Vec<String> {
        app.mail.suggest_recipients(text).unwrap().into_iter().map(|r| r.email).collect()
    };
    assert_eq!(found("rina"), ["budi@tamu.id", "rina@tamu.id"], "tanpa kembaran dan no-reply");
    assert_eq!(found("rin")[0], "rini@tamu.id", "awalan nama lebih dulu");
    assert_eq!(found("0%"), ["rini@tamu.id"], "tanda % dicari apa adanya");
    assert!(found(" ").is_empty());
}
