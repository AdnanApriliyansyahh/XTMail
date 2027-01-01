mod common;

use common::*;
use mail_core::{
    outbox::{Compose, Draft, DraftInput, Format, convert},
    settings::{Settings, Theme},
};
use serde_json::json;

const EMAIL: &str = "budi@contoh.id";

fn input_of(d: &Draft) -> DraftInput {
    DraftInput {
        id: d.id,
        account_id: d.account_id,
        to: d.to.clone(),
        cc: d.cc.clone(),
        bcc: d.bcc.clone(),
        subject: d.subject.clone(),
        body: d.body.clone(),
        format: d.format,
        html: d.html.clone(),
        remind_days: d.remind_days,
        blocks: d.blocks.clone(),
    }
}

/// Mengirim tanpa menunggu 10 detik masa urungkan.
fn send_now(app: &App, id: i64) {
    app.mail.send(id).unwrap();
    app.peek().conn().execute("UPDATE outbox SET send_at = 0 WHERE id = ?1", [id]).unwrap();
}

async fn write(app: &App, to: &str, subject: &str) -> i64 {
    let draft = app.mail.compose(Compose::New, None, None).await.unwrap();
    let input = DraftInput {
        to: to.into(),
        subject: subject.into(),
        body: "Halo".into(),
        format: Format::Text,
        ..input_of(&draft)
    };
    app.mail.save_draft(&input).unwrap();
    draft.id
}

async fn ready(app: &App) {
    until("akun siap", || {
        app.mail.accounts().unwrap().iter().all(|a| a.state == "ok").then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sent_mail_is_stored_once_on_both_kinds_of_server() {
    for (kind, sent) in [("modern", "Terkirim"), ("sederhana", "INBOX.Sent")] {
        let server = MailServer::start();
        let app = App::start();
        app.mail.start().unwrap();
        app.add(server.account(EMAIL, kind)).await;
        ready(&app).await;
        let id = write(&app, "Tamu <tamu@x.id>, tamu2@x.id", "Penawaran — kamar").await;
        let mut draft = input_of(&app.mail.draft(id).unwrap());
        draft.bcc = "rahasia@x.id".into();
        app.mail.save_draft(&draft).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Daftar harga €.pdf");
        std::fs::write(&path, b"%PDF uji").unwrap();
        app.mail.attach_file(id, &path).unwrap();
        send_now(&app, id);

        until("salinan di Terkirim", || (server.list(EMAIL, sent).len() == 1).then_some(())).await;
        app.until_count("SELECT count(*) FROM outbox", 0).await;
        app.mail.sync_now();
        app.until_count("SELECT count(*) FROM messages WHERE uid IS NOT NULL", 1).await;
        assert_eq!(app.count("SELECT count(*) FROM messages"), 1, "{kind}: tanpa duplikat");

        let log = server.call("smtp", json!({}));
        let mail = &log[0];
        assert_eq!(log.as_array().unwrap().len(), 1);
        assert_eq!(mail["to"], json!(["tamu@x.id", "tamu2@x.id", "rahasia@x.id"]));
        let raw = mail["raw"].as_str().unwrap();
        assert!(!raw.contains("rahasia"), "Bcc tidak boleh terlihat");
        assert!(has_flag(&server.list(EMAIL, sent)[0], "\\Seen"));

        // Nama lampiran dan subjek tetap utuh setelah bolak-balik.
        let message = app.ids("f.role = 'sent'")[0];
        let file = &app.mail.message(message).unwrap().attachments[0];
        assert_eq!(file.filename, "Daftar harga €.pdf");
        assert_eq!(app.mail.conversation(message).unwrap()[0].subject, "Penawaran — kamar");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_use_the_receiving_account() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account("sales@contoh.id", "modern")).await;
    let mut second = server.account(EMAIL, "sederhana");
    second.signature = "Budi\nHotel Contoh".into();
    let budi = app.add(second).await;
    let raw = "From: Klien <klien@x.id>\nTo: budi@contoh.id, Sales <sales@contoh.id>, lain@x.id\n\
               Cc: \"Manajer, Klien\" <bos@x.id>\nSubject: Tanya harga\nMessage-ID: <q@x>\n\
               References: <awal@x>\nDate: Sat, 26 Dec 2026 08:30:00 +0700\n\nBerapa?\nTerima kasih\n";
    server.append(EMAIL, raw);
    app.mail.sync_now();
    let id = until("email masuk", || app.ids("m.subject = 'Tanya harga'").first().copied()).await;

    let reply = app.mail.compose(Compose::Reply, Some(id), None).await.unwrap();
    assert_eq!(
        (reply.account_id, reply.to.as_str(), reply.cc.as_str()),
        (budi, "Klien <klien@x.id>", "")
    );
    assert_eq!(reply.subject, "Re: Tanya harga");
    assert!(
        reply.body.starts_with("\n\n-- \nBudi\nHotel Contoh\n\nPada 26 Desember 2026"),
        "{}",
        reply.body
    );
    assert!(reply.body.ends_with("> Berapa?\n> Terima kasih\n"), "{}", reply.body);

    let all = app.mail.compose(Compose::ReplyAll, Some(id), None).await.unwrap();
    assert_eq!(all.cc, "lain@x.id, \"Manajer, Klien\" <bos@x.id>");

    send_now(&app, reply.id);
    until("balasan sampai", || (server.call("smtp", json!({}))[0]["from"] == EMAIL).then_some(()))
        .await;
    let raw = server.call("smtp", json!({}))[0]["raw"].as_str().unwrap().replace("\r\n ", " ");
    assert!(
        raw.contains("In-Reply-To: <q@x>") && raw.contains("References: <awal@x> <q@x>"),
        "{raw}"
    );
    app.until_count("SELECT count(*) FROM outbox WHERE status = 'sent'", 0).await;
    assert_eq!(app.mail.conversation(id).unwrap().len(), 2, "balasan masuk percakapan yang sama");
}

#[tokio::test(flavor = "multi_thread")]
async fn forwarding_carries_the_attachments_or_stops() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    for n in 0..2 {
        server.append(EMAIL, &email("k@x.id", "Nota", &format!("n{n}@x"),
            "Content-Type: multipart/mixed; boundary=b\n",
            "--b\nContent-Type: text/plain\n\nTerlampir\n--b\nContent-Type: application/pdf; name=nota.pdf\n\nPDF\n--b--"));
    }
    app.add(account).await;
    app.until_count("SELECT count(*) FROM messages", 2).await;
    let ids = app.ids("1");
    let forward = app.mail.compose(Compose::Forward, Some(ids[0]), None).await.unwrap();
    assert_eq!((forward.to.as_str(), forward.attachments[0].filename.as_str()), ("", "nota.pdf"));
    assert!(forward.body.contains("Dari: k@x.id") && forward.body.contains("Terlampir"));

    server.call("stop", json!({ "email": EMAIL }));
    assert!(app.mail.compose(Compose::Forward, Some(ids[1]), None).await.is_err());
    assert_eq!(app.mail.drafts(None).unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_stay_in_the_outbox_with_a_reason() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;

    let empty = write(&app, " ", "Tanpa penerima").await;
    assert!(app.mail.send(empty).unwrap_err().to_string().contains("penerima"));
    app.mail.delete_draft(empty).unwrap();

    let refused = write(&app, "tolak@x.id", "Ditolak").await;
    send_now(&app, refused);
    let lost = write(&app, "putus@x.id", "Putus").await;
    send_now(&app, lost);
    let state = |id| {
        let d = app.mail.draft(id).unwrap();
        (!matches!(d.status.as_str(), "queued" | "sending")).then_some(d)
    };
    let refused = until("ditolak", || state(refused)).await;
    assert_eq!(refused.status, "failed");
    assert!(refused.error.as_ref().unwrap().contains("550"), "{:?}", refused.error);
    // Server mungkin sudah menerima, jadi tidak boleh dianggap gagal biasa.
    let lost = until("putus", || state(lost)).await;
    assert_eq!(lost.status, "uncertain", "{:?}", lost.error);
    assert_eq!(app.mail.outbox(None).unwrap().len(), 2);
    assert_eq!(server.call("smtp", json!({})).as_array().unwrap().len(), 1);

    // Diperbaiki lalu dicoba lagi.
    let mut fixed = input_of(&refused);
    fixed.to = "tamu@x.id".into();
    app.mail.save_draft(&fixed).unwrap();
    send_now(&app, refused.id);
    until("terkirim", || {
        (server.call("smtp", json!({})).as_array().unwrap().len() == 2).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn drafts_survive_a_crash_and_nothing_is_sent_twice() {
    let server = MailServer::start();
    let mut app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;
    ready(&app).await;
    let draft = write(&app, "tamu@x.id", "Belum selesai").await;
    let undone = write(&app, "tamu@x.id", "Diurungkan").await;
    app.mail.send(undone).unwrap();
    app.mail.undo_send(undone).unwrap();
    // Meniru aplikasi yang mati tepat setelah status `sending` tersimpan.
    let interrupted = write(&app, "tamu@x.id", "Terputus").await;
    app.peek()
        .conn()
        .execute("UPDATE outbox SET status = 'sending' WHERE id = ?1", [interrupted])
        .unwrap();

    app = app.restart();
    assert_eq!(app.mail.draft(draft).unwrap().body, "Halo");
    assert_eq!(app.mail.draft(undone).unwrap().status, "draft");
    let after = app.mail.draft(interrupted).unwrap();
    assert_eq!(after.status, "uncertain");
    assert!(after.error.unwrap().contains("Periksa folder Terkirim"));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(server.call("smtp", json!({})).as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn server_draft_is_replaced_after_sending() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = server.account(EMAIL, "modern");
    let raw = crlf(
        "From: budi@contoh.id\nTo: Tamu <tamu@x.id>\nBcc: Bos <bos@x.id>\nSubject: Dari webmail\nMessage-ID: <d@x>\n\nIsi draf\n",
    );
    server.call(
        "append",
        json!({ "email": EMAIL, "path": "Konsep", "raw": raw, "flags": ["\\Draft"] }),
    );
    app.add(account).await;
    let id = until("draf terlihat", || app.ids("f.role = 'drafts'").first().copied()).await;
    let draft = app.mail.compose(Compose::Edit, Some(id), None).await.unwrap();
    assert_eq!((draft.to.as_str(), draft.body.trim()), ("Tamu <tamu@x.id>", "Isi draf"));
    assert_eq!(draft.bcc, "Bos <bos@x.id>");
    send_now(&app, draft.id);
    until("draf server hilang", || server.list(EMAIL, "Konsep").is_empty().then_some(())).await;
    until("tersimpan di Terkirim", || (server.list(EMAIL, "Terkirim").len() == 1).then_some(()))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sent_mail_that_cannot_be_recorded_is_not_offered_as_failed() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;
    ready(&app).await;
    // Meniru disk penuh tepat setelah server menerima email.
    let full = "CREATE TRIGGER penuh BEFORE INSERT ON messages
                BEGIN SELECT RAISE(ABORT, 'disk penuh'); END";
    app.peek().conn().execute_batch(full).unwrap();
    let id = write(&app, "tamu@x.id", "Sekali saja").await;
    send_now(&app, id);
    let status = until("selesai dicoba", || {
        let status = app.mail.draft(id).unwrap().status;
        (!matches!(status.as_str(), "queued" | "sending")).then_some(status)
    })
    .await;
    assert_eq!(server.call("smtp", json!({})).as_array().unwrap().len(), 1);
    assert_eq!(status, "uncertain");
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_mail_waits_for_its_time() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;
    ready(&app).await;
    let now = app.count("SELECT unixepoch()");
    let id = write(&app, "tamu@x.id", "Besok").await;
    assert!(app.mail.send_at(id, Some(now - 5)).is_err());
    assert!(app.mail.send_at(id, Some(now + 400 * 86_400)).is_err());
    assert_eq!(app.mail.draft(id).unwrap().status, "draft");

    assert_eq!(app.mail.send_at(id, Some(now + 86_400)).unwrap(), now + 86_400);
    app.mail.undo_send(id).unwrap();
    assert_eq!(app.mail.draft(id).unwrap().status, "draft");
    app.mail.send_at(id, Some(now + 86_400)).unwrap();
    // Email biasa tidak tertahan oleh jadwal yang masih lama.
    let other = write(&app, "tamu@x.id", "Sekarang").await;
    send_now(&app, other);
    until("yang biasa terkirim", || app.mail.draft(other).is_err().then_some(())).await;
    assert_eq!(app.mail.draft(id).unwrap().status, "queued");
    assert_eq!(server.call("smtp", json!({})).as_array().unwrap().len(), 1);

    let app = app.restart();
    app.mail.start().unwrap();
    assert_eq!(app.mail.outbox(None).unwrap()[0].send_at, Some(now + 86_400));
    app.peek().conn().execute("UPDATE outbox SET send_at = 1 WHERE id = ?1", [id]).unwrap();
    // Membangunkan antrean, seperti saat aplikasi baru dibuka.
    let _ = app.mail.send(other);
    let app = app.restart();
    app.mail.start().unwrap();
    until("terkirim saat waktunya", || {
        (server.call("smtp", json!({})).as_array().unwrap().len() == 2).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unanswered_mail_is_brought_up_once_until_a_reply_arrives() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;
    ready(&app).await;
    let id = write(&app, "Tamu <tamu@x.id>", "Penawaran").await;
    let draft = DraftInput { remind_days: 3, ..input_of(&app.mail.draft(id).unwrap()) };
    app.mail.save_draft(&draft).unwrap();
    send_now(&app, id);
    until("terkirim", || app.mail.draft(id).is_err().then_some(())).await;
    let sent = app.ids("f.role = 'sent'")[0];
    assert!(app.mail.message(sent).unwrap().reminder.is_some());
    assert_eq!(app.mail.counts(None).unwrap().waiting, 0, "belum waktunya");
    let due = "UPDATE reminders SET due_at = sent_at - 1";
    app.peek().conn().execute(due, []).unwrap();
    app.peek().conn().execute("UPDATE accounts SET last_sync = 0", []).unwrap();
    assert_eq!(app.mail.counts(None).unwrap().waiting, 0, "belum tersinkron");
    app.peek().conn().execute("UPDATE accounts SET last_sync = unixepoch()", []).unwrap();
    assert_eq!(app.mail.counts(None).unwrap().waiting, 1);

    let told = |app: &App| {
        app.mail.check_reminders().unwrap();
        let events = app.events.lock().unwrap();
        let all: Vec<_> = events
            .try_iter()
            .filter_map(|e| match e {
                mail_core::Event::Unanswered(list) => Some(list),
                _ => None,
            })
            .flatten()
            .collect();
        all
    };
    let first = told(&app);
    assert_eq!((first.len(), &*first[0].from, &*first[0].subject), (1, "Tamu", "Penawaran"));
    assert!(told(&app).is_empty(), "hanya sekali");

    let message_id = server.call("smtp", json!({}))[0]["raw"]
        .as_str()
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Message-ID: "))
        .unwrap()
        .to_owned();
    // Laporan gagal kirim bukan balasan. Jam pengirim yang salah tidak menyembunyikan balasan.
    let put = |from: &str, id: &str| {
        let extra = format!("In-Reply-To: {message_id}\n");
        let raw = crlf(&email(from, "Re: Penawaran", id, &extra, "Isi"));
        server.call("append", json!({ "email": EMAIL, "raw": raw }));
    };
    put("MAILER-DAEMON@x.id", "b1@x");
    until("laporan masuk", || (app.ids("f.role = 'inbox'").len() == 1).then_some(())).await;
    assert_eq!(app.mail.counts(None).unwrap().waiting, 1);
    put("Tamu <tamu@x.id>", "b2@x");
    until("balasan masuk", || (app.mail.counts(None).unwrap().waiting == 0).then_some(())).await;
    assert_eq!(app.mail.message(sent).unwrap().reminder, None);
    told(&app);
    assert_eq!(app.count("SELECT count(*) FROM reminders"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_persist_and_set_the_undo_time() {
    let server = MailServer::start();
    let app = App::start();
    assert_eq!(app.mail.settings().unwrap(), Settings::default());
    app.add(server.account(EMAIL, "modern")).await;
    let id = write(&app, "tamu@x.id", "Lama urungkan").await;
    let wait = |app: &App| {
        let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let wait = app.mail.send(id).unwrap() - now;
        app.mail.undo_send(id).unwrap();
        wait
    };
    assert!((9..=10).contains(&wait(&app)));

    let changed =
        Settings { undo_seconds: 30, theme: Theme::Dark, notify: false, ..Settings::default() };
    app.mail.save_settings(&changed).unwrap();
    assert!(app.mail.save_settings(&Settings { undo_seconds: 0, ..changed.clone() }).is_err());
    assert!(app.mail.first_time("petunjuk").unwrap());
    let app = app.restart();
    assert_eq!(app.mail.settings().unwrap(), changed);
    assert!((29..=30).contains(&wait(&app)));
    assert!(!app.mail.first_time("petunjuk").unwrap());

    // Pengaturan yang rusak tidak boleh menghalangi pengiriman.
    app.peek().conn().execute("UPDATE settings SET value = '{' WHERE key = 'umum'", []).unwrap();
    assert_eq!(app.mail.settings().unwrap(), Settings::default());
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nuji";

fn sent_raw(server: &MailServer) -> Option<String> {
    server.call("smtp", json!({}))[0]["raw"].as_str().map(|r| r.replace("=\r\n", ""))
}

#[tokio::test(flavor = "multi_thread")]
async fn html_mail_carries_text_images_and_files() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account(EMAIL, "modern")).await;
    ready(&app).await;
    let draft = app.mail.compose(Compose::New, None, None).await.unwrap();
    assert_eq!(draft.format, Format::Rich);
    let used = app.mail.attach_image(draft.id, PNG).unwrap();
    let unused = app.mail.attach_image(draft.id, PNG).unwrap();
    assert!(app.mail.attach_image(draft.id, b"<svg onload=alert(1)>").is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("harga.pdf");
    std::fs::write(&path, b"%PDF uji").unwrap();
    app.mail.attach_file(draft.id, &path).unwrap();
    let input = DraftInput {
        to: "tamu@x.id".into(),
        subject: "Promo".into(),
        html: format!(
            "<style>.a{{color:red}}</style><p class=\"a\" onclick=\"jahat()\">Halo <b>tamu</b></p>\
             <script>jahat()</script><img src=\"cid:{}\"><img src=\"https://x.id/a.png\">",
            used.cid
        ),
        format: Format::Code,
        ..input_of(&draft)
    };
    app.mail.save_draft(&input).unwrap();
    let check = app.mail.check_draft(draft.id).unwrap();
    assert!(check.remote && check.removed == ["script"]);
    let page = app.mail.draft_preview(draft.id, false).unwrap();
    assert!(page.html.contains(&format!("{}/draft-image/{}", mail_core::html::ORIGIN, used.id)));
    assert!(!page.html.contains("jahat") && !page.csp.contains("https:"));

    // Tertutup paksa: kode yang ditulis pengguna tetap utuh, tidak ditulis ulang.
    let app = app.restart();
    let saved = app.mail.draft(draft.id).unwrap();
    assert_eq!((saved.html.as_str(), saved.format), (input.html.as_str(), Format::Code));
    assert_eq!((saved.images.len(), saved.attachments.len()), (2, 1));
    assert_eq!(saved.body.trim(), "Halo tamu");

    send_now(&app, draft.id);
    let raw = until("terkirim", || sent_raw(&server)).await;
    let at = |what: &str| raw.find(what).unwrap_or_else(|| panic!("{what} tidak ada:\n{raw}"));
    let order = [
        at("multipart/mixed"),
        at("multipart/alternative"),
        at("text/plain"),
        at("multipart/related"),
        at("text/html"),
        at(&format!("Content-ID: <{}>", used.cid)),
        at("application/pdf"),
    ];
    assert!(order.is_sorted(), "{order:?}\n{raw}");
    assert!(raw.contains(".a{color:red}") && !raw.contains("jahat"), "{raw}");
    assert!(!raw.contains(&unused.cid), "gambar yang tidak dipakai tidak ikut");

    // Salinan di Terkirim tampil lengkap dengan gambarnya.
    let id = until("salinan", || app.ids("f.role = 'sent'").first().copied()).await;
    let shown = app.mail.document(id).unwrap().html;
    assert!(
        shown.contains("<b>tamu</b>")
            && shown.contains(&format!("{}/image/", mail_core::html::ORIGIN)),
        "{shown}"
    );
    assert_eq!(app.mail.message(id).unwrap().attachments.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn html_replies_keep_the_look_without_trackers() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let mut account = server.account(EMAIL, "modern");
    account.signature = "Budi <Sales>".into();
    app.add(account).await;
    server.append(
        EMAIL,
        &email(
            "Klien <k@x.id>",
            "Desain",
            "d@x",
            "Content-Type: text/html\n",
            "<p style=\"color:#333\">Lihat <b>ini</b></p><img src=\"https://x.id/lacak.gif\">\
             <script>jahat()</script><img src=x onerror=jahat()>",
        ),
    );
    let id = until("email masuk", || app.ids("m.subject = 'Desain'").first().copied()).await;
    let reply = app.mail.compose(Compose::Reply, Some(id), None).await.unwrap();
    assert_eq!(reply.format, Format::Rich);
    for kept in ["color:#333", "<b>ini</b>", "<blockquote", "Budi &lt;Sales&gt;", "k@x.id"] {
        assert!(reply.html.contains(kept), "{kept}: {}", reply.html);
    }
    for bad in ["lacak", "jahat", "script"] {
        assert!(!reply.html.contains(bad), "{bad}: {}", reply.html);
    }
    app.mail.allow_images(id).unwrap();
    let forward = app.mail.compose(Compose::Forward, Some(id), None).await.unwrap();
    assert!(forward.html.contains("lacak.gif") && !forward.html.contains("jahat"));

    // Email teks juga bisa dibalas dengan format, dan isinya tidak dianggap HTML.
    server.append(EMAIL, &email("k@x.id", "Teks", "t@x", "", "1 < 2 <b>bukan tebal</b>"));
    let id = until("email teks", || app.ids("m.subject = 'Teks'").first().copied()).await;
    let reply = app.mail.compose(Compose::Reply, Some(id), None).await.unwrap();
    assert!(reply.html.contains("1 &lt; 2 &lt;b&gt;bukan"), "{}", reply.html);
}

#[test]
fn formats_convert_both_ways() {
    let html = convert("Baris 1\n<b>", Format::Text, Format::Rich).content;
    assert_eq!(html, "Baris 1<br>&lt;b&gt;");
    assert_eq!(convert(&html, Format::Rich, Format::Text).content, "Baris 1\n<b>");
    let pasted = "<style>p{color:red}</style><p onclick=x()>Halo</p><iframe src=//x></iframe>";
    let out = convert(pasted, Format::Code, Format::Rich);
    assert_eq!(out.content, "<p>Halo</p>");
    assert_eq!(out.removed, ["script", "video, SVG, atau halaman yang disematkan"]);
}
