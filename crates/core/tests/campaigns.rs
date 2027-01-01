mod common;

use common::*;
use mail_core::{
    campaigns::{Audience, Campaign, CampaignInput, RecipientQuery, Tally},
    contacts::{Bulk, ContactInput, Status},
    outbox::{DraftInput, Format},
};
use serde_json::json;

const SALES: &str = "sales@hotel.id";
const BUDI: &str = "budi@contoh.id";
const EVENT: &str = "event@hotel.id";

fn add_contact(app: &App, name: &str, email: &str) -> i64 {
    let input = ContactInput { name: name.into(), email: email.into(), ..Default::default() };
    app.mail.save_contact(&input).unwrap()
}

async fn ready(app: &App) {
    until("akun siap", || {
        app.mail.accounts().unwrap().iter().all(|a| a.state == "ok").then_some(())
    })
    .await;
}

fn everyone() -> Audience {
    Audience { all: true, ..Default::default() }
}

/// Kampanye yang siap dimulai, tanpa jeda antar email supaya tesnya cepat.
fn prepare(app: &App, account: i64, audience: Audience, html: &str) -> i64 {
    let c = app.mail.create_campaign().unwrap();
    app.mail.save_campaign(&settings(&c, account, audience)).unwrap();
    write(app, &c, account, "Promo untuk {{nama|Bapak/Ibu}}", html);
    app.peek()
        .conn()
        .execute("UPDATE campaigns SET delay_seconds = 0 WHERE id = ?1", [c.id])
        .unwrap();
    c.id
}

fn settings(c: &Campaign, account: i64, audience: Audience) -> CampaignInput {
    CampaignInput {
        id: c.id,
        name: "Promo Q1".into(),
        account_id: account,
        audience,
        daily_limit: 300,
        delay_seconds: 45,
        scheduled_at: None,
        subject_b: String::new(),
        follow_days: 0,
    }
}

fn write(app: &App, c: &Campaign, account: i64, subject: &str, html: &str) {
    app.mail
        .save_draft(&DraftInput {
            remind_days: 0,
            blocks: String::new(),
            id: c.content_id.unwrap(),
            account_id: account,
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: subject.into(),
            body: String::new(),
            format: Format::Rich,
            html: html.into(),
        })
        .unwrap();
}

async fn until_status(app: &App, id: i64, status: &str) -> Campaign {
    until(status, || Some(app.mail.campaign(id).unwrap()).filter(|c| c.status == status)).await
}

fn sql(app: &App, sql: &str) {
    app.peek().conn().execute_batch(sql).unwrap();
}

fn sent_to(server: &MailServer) -> Vec<(String, String)> {
    let log = server.call("smtp", json!({}));
    log.as_array()
        .unwrap()
        .iter()
        .map(|m| (m["to"][0].as_str().unwrap().to_owned(), m["raw"].as_str().unwrap().to_owned()))
        .collect()
}

fn code_of(app: &App, email: &str) -> String {
    let sql = "SELECT code FROM campaign_recipients WHERE email = ?1 ORDER BY id DESC LIMIT 1";
    app.peek().conn().query_row(sql, [email], |r| r.get(0)).unwrap()
}

async fn sync(app: &App, folder_count: i64) {
    app.mail.sync_now();
    app.until_count(
        "SELECT count(*) FROM messages m JOIN folders f ON f.id = m.folder_id WHERE f.role = 'inbox'",
        folder_count,
    )
    .await;
}

fn report(code: &str, to: &str, action: &str, status: &str, reason: &str) -> String {
    format!(
        "From: Mail Delivery Subsystem <mailer-daemon@hotel.id>\nTo: {SALES}\n\
         Subject: Delivery Status Notification\nMessage-ID: <dsn-{code}-{action}@hotel.id>\n\
         Date: Sun, 27 Dec 2026 08:30:00 +0700\nMIME-Version: 1.0\n\
         Content-Type: multipart/report; report-type=delivery-status; boundary=\"b\"\n\n\
         --b\nContent-Type: text/plain\n\nTidak terkirim.\n\
         --b\nContent-Type: message/delivery-status\n\nReporting-MTA: dns; hotel.id\n\n\
         Final-Recipient: rfc822; {to}\nAction: {action}\nStatus: {status}\n\
         Diagnostic-Code: smtp; {reason}\n\
         --b\nContent-Type: text/rfc822-headers\n\nMessage-ID: <{code}@hotel.id>\n\n--b--\n"
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn every_recipient_gets_one_personal_email_and_the_report_matches_the_log() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    let budi = add_contact(&app, "Budi <i>Santoso</i>", "budi@tamu.id");
    let anonymous = add_contact(&app, "", "info@tamu.id");
    add_contact(&app, "Berhenti", "henti@tamu.id");
    add_contact(&app, "Salah", "tolak@tamu.id");
    add_contact(&app, "Di luar daftar", "luar@tamu.id");
    app.mail.unsubscribe("henti@tamu.id").unwrap();
    let list = app.mail.save_list(None, "Klien").unwrap();
    let members = app.peek();
    let all: Vec<i64> = {
        let mut stmt = members
            .conn()
            .prepare("SELECT id FROM contacts WHERE email <> 'luar@tamu.id'")
            .unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    app.mail.change_contacts(&all, &Bulk::AddToList { list }).unwrap();
    app.mail.change_contacts(&[budi, anonymous], &Bulk::AddTag { tag: "MICE".into() }).unwrap();

    // Cocok lewat daftar dan tag sekaligus tetap dihitung satu kali.
    let audience =
        Audience { all: false, lists: vec![list], tags: vec!["mice".into()], ..Default::default() };
    let size = app.mail.audience_size(&audience).unwrap();
    assert_eq!((size.active, size.unsubscribed, size.bounced), (3, 1, 0));

    let id = prepare(&app, account, audience, "<p>Yth. {{nama|Bapak/Ibu}} ({{perusahaan}})</p>");
    let review = app.mail.review_campaign(id).unwrap();
    assert!(review.problems.is_empty(), "{:?}", review.problems);
    assert_eq!((review.missing[0].name.as_str(), review.missing[0].count), ("perusahaan", 3));
    // Isi kampanye bukan draf email biasa.
    let content = app.mail.campaign(id).unwrap().content_id.unwrap();
    assert!(app.mail.drafts(None).unwrap().is_empty());
    assert_eq!(app.mail.counts(None).unwrap().drafts, 0);
    assert!(app.mail.send(content).is_err() && app.mail.delete_draft(content).is_err());

    app.mail.start_campaign(id).unwrap();
    let done = until_status(&app, id, "done").await;
    let expected = Tally { total: 3, sent: 2, failed: 1, bounced: 1, ..Default::default() };
    assert_eq!(done.tally, expected);

    let sent = sent_to(&server);
    assert_eq!(
        sent.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
        ["budi@tamu.id", "info@tamu.id"]
    );
    let raw = &sent[0].1;
    let code = code_of(&app, "budi@tamu.id");
    let unfolded = raw.replace("\r\n ", " ");
    let header =
        format!("List-Unsubscribe: <mailto:{SALES}?subject=Berhenti%20berlangganan%20{code}>");
    assert!(unfolded.contains(&header), "{raw}");
    assert!(raw.contains(&format!("Message-ID: <{code}@hotel.id>")));
    assert!(raw.contains("text/plain") && raw.contains("text/html"));
    let plain = raw.replace("=\r\n", "").replace("=3D", "=");
    assert!(plain.contains("Yth. &lt;i&gt;") || plain.contains("Yth. Budi &lt;i&gt;"), "{plain}");
    assert!(plain.contains("Berhenti berlangganan</a>"));
    assert!(sent[1].1.contains("Subject: Promo untuk Bapak/Ibu"));

    // Alamat yang ditolak permanen langsung berubah statusnya (UB-4).
    assert_eq!(
        app.count(
            "SELECT count(*) FROM suppressions WHERE email = 'tolak@tamu.id' AND reason = 'bounced'"
        ),
        1
    );
    assert!(app.mail.contact(budi).unwrap().last_contacted.is_some());

    let report = app.mail.report(None).unwrap();
    let count = |state: &str| {
        let query = RecipientQuery { campaign: id, state: state.into(), ..Default::default() };
        i64::from(app.mail.campaign_recipients(&query).unwrap().total)
    };
    let t = report.total;
    assert_eq!(t, report.campaigns[0].tally);
    for (state, number) in [
        ("", t.total),
        ("sent", t.sent),
        ("failed", t.failed),
        ("bounced", t.bounced),
        ("replied", t.replied),
        ("unsubscribed", t.unsubscribed),
        ("skipped", t.skipped),
    ] {
        assert_eq!(count(state), number, "{state}");
    }
    let dir = tempfile::tempdir().unwrap();
    app.mail.export_report(None, &dir.path().join("laporan.xlsx")).unwrap();
    app.mail.export_recipients(id, &dir.path().join("log.csv")).unwrap();
    let log = std::fs::read_to_string(dir.path().join("log.csv")).unwrap();
    assert!(log.contains("tolak@tamu.id;;Bounce;"), "{log}");
    assert!(app.mail.delete_campaign(id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_in_the_middle_never_sends_twice() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    for i in 0..12 {
        add_contact(&app, "", &format!("k{i}@tamu.id"));
    }
    add_contact(&app, "", "putus@tamu.id");
    let id = prepare(&app, account, everyone(), "<p>Halo</p>");
    app.mail.start_campaign(id).unwrap();
    until("sebagian terkirim", || (sent_to(&server).len() >= 4).then_some(())).await;
    // Ditutup paksa kapan pun, termasuk saat sedang mengirim.
    let app = app.restart();
    ready(&app).await;
    let done = until_status(&app, id, "done").await;
    let sent = sent_to(&server);
    let mut unique: Vec<_> = sent.iter().map(|s| s.0.clone()).collect();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), sent.len(), "tidak ada email ganda");
    let t = done.tally;
    assert_eq!((t.total, t.sent + t.uncertain), (13, 13), "{t:?}");
    assert!(t.uncertain >= 1, "sambungan yang putus tidak pasti hasilnya");
    assert!(sent.len() as i64 >= t.sent);

    // Pengguna yang memutuskan: anggap terkirim, atau kirim ulang.
    let query = RecipientQuery { campaign: id, state: "uncertain".into(), ..Default::default() };
    for r in app.mail.campaign_recipients(&query).unwrap().rows {
        app.mail.resolve_recipient(r.id, false).unwrap();
        assert!(app.mail.resolve_recipient(r.id, true).is_err());
    }
    assert_eq!(app.mail.campaign(id).unwrap().tally.sent, 13);
    assert_eq!(sent_to(&server).len(), sent.len());

    // Mati tepat setelah status `sending` tersimpan.
    sql(&app, "UPDATE campaign_recipients SET status = 'sending' WHERE email = 'k0@tamu.id'");
    let app = app.restart();
    assert_eq!(app.mail.campaign(id).unwrap().tally.uncertain, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn unsubscribing_from_one_account_stops_campaigns_from_all() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let sales = app.add(server.account(SALES, "modern")).await;
    let event = app.add(server.account(EVENT, "sederhana")).await;
    ready(&app).await;
    let budi = add_contact(&app, "Budi", "budi@tamu.id");
    let sari = add_contact(&app, "Sari", "sari@tamu.id");
    let first = prepare(&app, sales, everyone(), "<p>Halo</p>");
    app.mail.start_campaign(first).unwrap();
    until_status(&app, first, "done").await;

    // Kampanye kedua sudah punya antrean sebelum permintaan berhenti datang.
    let second = prepare(&app, event, everyone(), "<p>Undangan</p>");
    app.mail.start_campaign(second).unwrap();
    app.mail.pause_campaign(second).unwrap();
    let before = app.mail.campaign(second).unwrap().tally.pending;
    let code = code_of(&app, "budi@tamu.id");
    let first_code: String = app
        .peek()
        .conn()
        .query_row(
            "SELECT code FROM campaign_recipients WHERE campaign_id = ?1 AND email = 'budi@tamu.id'",
            [first],
            |r| r.get(0),
        )
        .unwrap();
    assert_ne!(code, first_code);
    let request =
        email("orang.lain@tamu.id", &format!("Berhenti berlangganan {first_code}"), "u1@x", "", "");
    server.append(SALES, &request);
    sync(&app, 1).await;
    until("berhenti", || {
        (app.mail.contact(budi).unwrap().status == Status::Unsubscribed).then_some(())
    })
    .await;
    assert_eq!(app.mail.campaign(first).unwrap().tally.unsubscribed, 1);

    if before == 2 {
        app.mail.resume_campaign(second).unwrap();
        let done = until_status(&app, second, "done").await;
        assert_eq!((done.tally.sent, done.tally.skipped), (1, 1));
    }
    assert_eq!(app.mail.audience_size(&everyone()).unwrap().active, 1);

    // Diaktifkan lagi oleh pengguna: email lama yang diunduh ulang tidak membatalkannya.
    app.mail.reactivate("budi@tamu.id").unwrap();
    server.call("uidvalidity", json!({ "email": SALES }));
    app.mail.sync_now();
    app.until_count("SELECT count(*) FROM folders WHERE role = 'inbox' AND uid_validity > 1000", 1)
        .await;
    app.until_count("SELECT count(*) FROM messages WHERE subject LIKE 'Berhenti%'", 1).await;
    assert_eq!(app.mail.contact(budi).unwrap().status, Status::Active);

    // Satu klik untuk balasan biasa yang meminta berhenti (UB-5).
    server.append(
        SALES,
        &email("Sari <sari@tamu.id>", "Tolong stop", "s1@x", "", "Jangan kirim lagi"),
    );
    sync(&app, 2).await;
    let message = app.ids("m.subject = 'Tolong stop'")[0];
    let (address, status) = app.mail.campaign_sender(message).unwrap().unwrap();
    assert_eq!(status, Status::Active);
    app.mail.unsubscribe(&address).unwrap();
    assert_eq!(app.mail.contact(sari).unwrap().status, Status::Unsubscribed);
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_and_returned_mail_are_recognised() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    for name in ["balas", "cuti", "hilang", "penuh", "tunda", "spam"] {
        add_contact(&app, name, &format!("{name}@tamu.id"));
    }
    let id = prepare(&app, account, everyone(), "<p>Halo</p>");
    app.mail.start_campaign(id).unwrap();
    app.until_count("SELECT count(*) FROM campaign_recipients WHERE status = 'sent'", 6).await;
    // Masih berjalan, supaya penolakan sementara bisa dijadwalkan ulang.
    until_status(&app, id, "done").await;
    sql(&app, "UPDATE campaigns SET status = 'paused'");

    let reply = |name: &str, extra: &str| {
        let refs = format!(
            "In-Reply-To: <{}@hotel.id>\n{extra}",
            code_of(&app, &format!("{name}@tamu.id"))
        );
        email(&format!("{name}@tamu.id"), "Re: Promo", &format!("r-{name}@x"), &refs, "Ya")
    };
    server.append(SALES, &reply("balas", ""));
    server.append(SALES, &reply("cuti", "Auto-Submitted: auto-replied\n"));
    let dsn = |name: &str, action: &str, status: &str, reason: &str| {
        let to = format!("{name}@tamu.id");
        server.append(SALES, &report(&code_of(&app, &to), &to, action, status, reason));
    };
    dsn("hilang", "failed", "5.1.1", "550-5.1.1 The email account does not exist");
    dsn("penuh", "failed", "4.2.2", "452-4.2.2 Mailbox full");
    dsn("tunda", "delayed", "4.4.1", "451 Belum tersambung");
    dsn("spam", "failed", "5.7.1", "550 5.7.1 Rejected as spam");
    sync(&app, 6).await;
    app.until_count("SELECT count(*) FROM campaign_events", 3).await;

    let status = |name: &str| {
        let query =
            RecipientQuery { campaign: id, search: format!("{name}@"), ..Default::default() };
        app.mail.campaign_recipients(&query).unwrap().rows.remove(0)
    };
    assert!(status("balas").replied_at.is_some() && status("cuti").replied_at.is_none());
    assert_eq!(status("hilang").status, "failed");
    assert!(status("hilang").error.unwrap().contains("does not exist"));
    assert_eq!(status("penuh").status, "pending", "penolakan sementara dicoba lagi");
    assert_eq!(status("tunda").status, "sent");
    assert_eq!(status("spam").status, "failed");
    // Hanya alamat yang memang tidak ada yang dilarang untuk kampanye berikutnya.
    assert_eq!(app.count("SELECT count(*) FROM suppressions"), 1);
    assert_eq!(app.count("SELECT count(*) FROM suppressions WHERE email = 'hilang@tamu.id'"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_bounces_and_unread_inboxes_hold_a_campaign_back() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    for i in 0..4 {
        add_contact(&app, "", &format!("k{i}@tamu.id"));
    }
    // Email biasa ikut mengurangi batas harian.
    sql(
        &app,
        &format!("INSERT INTO send_log (account_id, at) VALUES ({account}, unixepoch() - 7200)"),
    );
    let id = prepare(&app, account, everyone(), "<p>Halo</p>");
    sql(&app, "UPDATE campaigns SET daily_limit = 3");
    app.mail.start_campaign(id).unwrap();
    let c = until("batas harian", || {
        let c = app.mail.campaign(id).unwrap();
        c.note.as_deref().is_some_and(|n| n.contains("Batas harian")).then_some(c)
    })
    .await;
    assert_eq!((c.status.as_str(), c.tally.sent, c.tally.pending), ("running", 2, 2));
    let wait = c.next_at.unwrap() - chrono::Utc::now().timestamp();
    assert!((79_100..=79_200).contains(&wait), "lanjut 24 jam setelah email tertua: {wait}");

    // Inbox yang lama tidak tersinkron berarti permintaan berhenti terbaru belum terbaca (UB-3).
    app.mail.pause_campaign(id).unwrap();
    sql(&app, "UPDATE campaigns SET daily_limit = 300; UPDATE accounts SET state = 'offline'");
    app.mail.resume_campaign(id).unwrap();
    until("menunggu inbox", || {
        app.mail.campaign(id).unwrap().note.filter(|n| n.contains("belum tersinkron"))
    })
    .await;
    let other = prepare(&app, account, everyone(), "<p>Lain</p>");
    assert!(app.mail.start_campaign(other).unwrap_err().to_string().contains("belum tersinkron"));
    assert_eq!(sent_to(&server).len(), 2);
    app.mail.cancel_campaign(id).unwrap();
    let c = app.mail.campaign(id).unwrap();
    assert_eq!((c.status.as_str(), c.tally.skipped), ("cancelled", 2));

    // 3 bounce dari 50 lebih dari 5%.
    sql(&app, "UPDATE accounts SET state = 'ok', last_sync = unixepoch()");
    app.mail.start_campaign(other).unwrap();
    app.mail.pause_campaign(other).unwrap();
    sql(
        &app,
        &format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60)
             INSERT INTO campaign_recipients (campaign_id, email, code, attempts, status)
             SELECT {other}, 'x' || i || '@y.id', 'uji' || i, 1, iif(i <= 4, 'failed', 'sent') FROM n;
             INSERT INTO campaign_events SELECT id, 'bounce', 1 FROM campaign_recipients
             WHERE campaign_id = {other} AND status = 'failed';
             UPDATE campaigns SET status = 'running', next_at = 0 WHERE id = {other}"
        ),
    );
    app.mail.pause_campaign(id).unwrap(); // hanya membangunkan mesinnya
    let c = until_status(&app, other, "paused").await;
    assert!(c.note.unwrap().contains("bounce, lebih dari 5%"));
    // Melanjutkan adalah keputusan pengguna, jadi tidak langsung berhenti lagi.
    app.mail.resume_campaign(other).unwrap();
    let c = until_status(&app, other, "done").await;
    assert_eq!(c.tally.pending, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn schedules_templates_and_tests() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    let c = app.mail.create_campaign().unwrap();
    assert_eq!(app.mail.review_campaign(c.id).unwrap().problems.len(), 4);
    write(&app, &c, account, "Halo {{nmaa}}", "<p>Isi</p>");
    let problems = app.mail.review_campaign(c.id).unwrap().problems;
    assert!(problems.iter().any(|p| p == "Variabel {{nmaa}} tidak dikenal."), "{problems:?}");
    assert!(app.mail.start_campaign(c.id).is_err());

    let png = [0x89, b'P', b'N', b'G', 1, 2, 3];
    let image = app.mail.attach_image(c.content_id.unwrap(), &png).unwrap();
    let html = format!("<p>Halo {{{{nama}}}}</p><img src=\"cid:{}\">", image.cid);
    write(&app, &c, account, "Halo", &html);
    app.mail.save_template(c.id, "Promo").unwrap();
    app.mail.save_template(c.id, "promo").unwrap();
    assert_eq!(app.mail.templates().unwrap().len(), 1);

    let second = app.mail.create_campaign().unwrap();
    app.mail.use_template(second.id, app.mail.templates().unwrap()[0].id).unwrap();
    let content = app.mail.draft(second.content_id.unwrap()).unwrap();
    assert_eq!((content.subject.as_str(), content.images.len()), ("Halo", 1));

    add_contact(&app, "Budi", "budi@tamu.id");
    let soon = chrono::Utc::now().timestamp() + 2;
    let mut input = settings(&second, account, everyone());
    input.scheduled_at = Some(soon);
    app.mail.save_campaign(&input).unwrap();
    assert!(app.mail.campaign_preview(second.id, false).unwrap().html.contains("Halo Budi"));

    // Email tes hanya ke akun sendiri dan tidak mengubah apa pun pada penerimanya.
    app.mail.send_test(second.id, account).await.unwrap();
    let test = &sent_to(&server)[0];
    assert_eq!(test.0, SALES);
    assert!(test.1.contains("Subject: [Tes] Halo") && test.1.contains("multipart/related"));

    app.mail.start_campaign(second.id).unwrap();
    assert_eq!(app.mail.campaign(second.id).unwrap().status, "scheduled");
    assert!(app.mail.save_campaign(&input).is_err());
    assert!(app.mail.attach_image(second.content_id.unwrap(), &png).is_err());
    assert!(app.mail.delete_account(account).unwrap_err().to_string().contains("Promo Q1"));
    app.mail.cancel_campaign(second.id).unwrap();
    assert_eq!(app.mail.campaign(second.id).unwrap().status, "draft");
    input.scheduled_at = Some(chrono::Utc::now().timestamp() + 2);
    app.mail.save_campaign(&input).unwrap();
    app.mail.start_campaign(second.id).unwrap();
    let done = until_status(&app, second.id, "done").await;
    assert!(done.started_at.unwrap() >= input.scheduled_at.unwrap());
    assert_eq!(done.tally.sent, 1);
}

fn follow_up_of(app: &App, id: i64) -> (i64, i64) {
    let found = app.mail.campaign(id).unwrap().follow_up.unwrap();
    (found.id, found.content_id.unwrap())
}

fn write_content(app: &App, content: i64, account: i64, html: &str) {
    let draft = app.mail.draft(content).unwrap();
    app.mail
        .save_draft(&DraftInput {
            remind_days: 0,
            blocks: String::new(),
            id: content,
            account_id: account,
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: draft.subject,
            body: String::new(),
            format: Format::Rich,
            html: html.into(),
        })
        .unwrap();
}

/// Kampanye dengan follow-up setelah tiga hari, tanpa jeda antar email.
fn prepare_follow_up(app: &App, account: i64) -> (i64, i64) {
    let id = prepare(app, account, everyone(), "<p>Undangan</p>");
    let c = app.mail.campaign(id).unwrap();
    app.mail
        .save_campaign(&CampaignInput { follow_days: 3, ..settings(&c, account, everyone()) })
        .unwrap();
    let (follow_up, content) = follow_up_of(app, id);
    assert!(app.mail.start_campaign(id).unwrap_err().to_string().contains("follow-up"));
    write_content(app, content, account, "<p>Apakah {{nama|Anda}} sudah melihatnya?</p>");
    sql(app, "UPDATE campaigns SET delay_seconds = 0");
    (id, follow_up)
}

/// Seolah-olah hari follow-up sudah tiba.
fn follow_up_is_due(app: &App, follow_up: i64) {
    sql(
        app,
        &format!(
            "UPDATE campaign_recipients SET next_at = 0 WHERE campaign_id = {follow_up};
             UPDATE campaigns SET next_at = 0 WHERE id = {follow_up};"
        ),
    );
    // Melanjutkan membangunkan pengirim, jadi tidak perlu menunggu gilirannya.
    app.mail.pause_campaign(follow_up).unwrap();
    app.mail.resume_campaign(follow_up).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_people_who_did_not_answer_get_the_follow_up() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    for name in ["diam", "balas", "baru", "stop", "tolak"] {
        add_contact(&app, name, &format!("{name}@tamu.id"));
    }
    let (id, follow_up) = prepare_follow_up(&app, account);
    assert_eq!(app.mail.campaigns().unwrap().len(), 1, "follow-up yang belum mulai tidak tampil");
    app.mail.start_campaign(id).unwrap();
    // Setelah dimulai, isi follow-up juga tidak bisa diubah.
    let (_, content) = follow_up_of(&app, id);
    assert!(app.mail.attach_image(content, &[0x89, b'P', b'N', b'G']).is_err());
    until_status(&app, id, "done").await;
    assert_eq!(app.mail.campaigns().unwrap().len(), 2);
    let waiting = app.mail.campaign(follow_up).unwrap();
    assert_eq!((waiting.status.as_str(), waiting.tally.pending), ("running", 4));
    assert!(waiting.name.ends_with("(follow-up)"));
    let days = |at: i64| (at - chrono::Local::now().timestamp()) as f64 / 86_400.0;
    assert!((2.9..3.1).contains(&days(waiting.estimate.unwrap())));
    assert_eq!(sent_to(&server).len(), 4);

    let code = code_first(&app, id, "balas@tamu.id");
    let reply = format!("References: <{code}@hotel.id>\n");
    server.append(SALES, &email("balas@tamu.id", "Re: Promo", "b1@x", &reply, "Ya"));
    // Email baru yang tidak menyebut kampanyenya tetap berarti orangnya sudah menghubungi.
    let new = email("baru@tamu.id", "Tanya kamar", "b2@x", "", "Halo");
    server.append(SALES, &new.replace("Sat, 26 Dec 2026", "26 Dec 2099"));
    sync(&app, 2).await;
    app.mail.unsubscribe("stop@tamu.id").unwrap();
    until("balasan tercatat", || (app.mail.campaign(id).unwrap().tally.replied == 1).then_some(()))
        .await;

    follow_up_is_due(&app, follow_up);
    let done = until_status(&app, follow_up, "done").await;
    assert_eq!((done.tally.sent, done.tally.skipped), (1, 3));
    let sent = sent_to(&server);
    assert_eq!(sent.len(), 5);
    let (to, raw) = &sent[4];
    assert_eq!(to, "diam@tamu.id");
    let first = code_first(&app, id, "diam@tamu.id");
    assert!(raw.contains("Subject: Re: Promo untuk diam"), "{raw}");
    assert!(raw.contains(&format!("In-Reply-To: <{first}@hotel.id>")), "{raw}");
    assert!(raw.contains("List-Unsubscribe:") && raw.contains("Apakah diam sudah"));

    // Balasan atas follow-up menyebut kedua kode, dan dihitung untuk yang terakhir dikirim.
    let second = code_first(&app, follow_up, "diam@tamu.id");
    sql(
        &app,
        &format!("UPDATE campaign_recipients SET sent_at = sent_at - 60 WHERE code = '{first}'"),
    );
    let reply = format!("References: <{first}@hotel.id> <{second}@hotel.id>\n");
    server.append(SALES, &email("diam@tamu.id", "Re: Promo", "b3@x", &reply, "Maaf, baru lihat"));
    sync(&app, 3).await;
    until("balasan follow-up", || {
        (app.mail.campaign(follow_up).unwrap().tally.replied == 1).then_some(())
    })
    .await;
    assert_eq!(app.mail.campaign(id).unwrap().tally.replied, 1);
}

fn code_first(app: &App, campaign: i64, email: &str) -> String {
    let sql = "SELECT code FROM campaign_recipients WHERE campaign_id = ?1 AND email = ?2";
    app.peek().conn().query_row(sql, (campaign, email), |r| r.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_follow_up_stops_with_its_campaign() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    add_contact(&app, "", "a@tamu.id");
    let (id, follow_up) = prepare_follow_up(&app, account);
    app.mail.start_campaign(id).unwrap();
    until_status(&app, id, "done").await;
    assert!(app.mail.delete_account(account).is_err(), "follow-up masih menunggu");
    app.mail.cancel_campaign(follow_up).unwrap();
    assert_eq!(app.mail.campaign(follow_up).unwrap().tally.skipped, 1);

    // Kampanye pertama yang dibatalkan ikut membatalkan follow-up yang sudah menunggu.
    add_contact(&app, "", "b@tamu.id");
    let (id, follow_up) = prepare_follow_up(&app, account);
    sql(&app, &format!("UPDATE campaigns SET delay_seconds = 3600 WHERE id = {id}"));
    app.mail.start_campaign(id).unwrap();
    until("satu terkirim", || (app.mail.campaign(id).unwrap().tally.sent == 1).then_some(())).await;
    app.mail.cancel_campaign(id).unwrap();
    assert_eq!(app.mail.campaign(follow_up).unwrap().status, "cancelled");

    // Draf yang dihapus tidak meninggalkan isi follow-up.
    let (id, _) = prepare_follow_up(&app, account);
    let before = app.count("SELECT count(*) FROM outbox WHERE kind = 'campaign'");
    app.mail.delete_campaign(id).unwrap();
    assert_eq!(app.count("SELECT count(*) FROM outbox WHERE kind = 'campaign'"), before - 2);
    app.mail.delete_account(account).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_subjects_are_split_and_reported_apart() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    for i in 0..6 {
        add_contact(&app, "", &format!("k{i}@tamu.id"));
    }
    add_contact(&app, "", "salah@gmial.com");
    app.mail.unsubscribe("salah@gmial.com").unwrap();
    let id = prepare(&app, account, everyone(), "<p>Halo</p>");
    let c = app.mail.campaign(id).unwrap();
    let with = |subject_b: &str| {
        let input =
            CampaignInput { subject_b: subject_b.into(), ..settings(&c, account, everyone()) };
        app.mail.save_campaign(&input).unwrap();
        app.mail.review_campaign(id).unwrap()
    };
    assert!(with("promo untuk {{nama|bapak/ibu}}").problems[0].contains("sama"));
    assert!(with("Halo {{kota}}").problems[0].contains("kota"));
    let review = with("GRATIS MENGINAP!!! KLIK DI SINI");
    assert_eq!(review.spam.unwrap().level, mail_core::Level::High);
    assert_eq!(review.mistyped, 0, "yang berhenti tidak dihitung");
    app.mail.reactivate("salah@gmial.com").unwrap();
    assert_eq!(with("Undangan khusus").mistyped, 1);
    app.mail.unsubscribe("salah@gmial.com").unwrap();
    sql(&app, "UPDATE campaigns SET delay_seconds = 0");
    app.mail.start_campaign(id).unwrap();
    let done = until_status(&app, id, "done").await;
    let test = done.test.unwrap();
    assert_eq!((test.a.tally.sent, test.b.tally.sent, test.better), (3, 3, None));
    let b = sent_to(&server).iter().filter(|s| s.1.contains("Subject: Undangan khusus")).count();
    assert_eq!(b, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_design_is_stored_rendered_and_kept_in_templates() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    ready(&app).await;
    add_contact(&app, "Budi", "budi@tamu.id");
    let id = prepare(&app, account, everyone(), "<p>lama</p>");
    let content = app.mail.campaign(id).unwrap().content_id.unwrap();
    let image = app.mail.attach_image(content, b"\x89PNG\r\n\x1a\nisi").unwrap();
    let blocks = format!(
        r#"{{"color":"{}","blocks":[{{"kind":"heading","text":"Halo {{{{nama}}}}"}},
            {{"kind":"image","cid":"{}"}},{{"kind":"button","text":"Pesan","link":"hotel.id"}}]}}"#,
        "#a63232", image.cid
    );
    let input = |blocks: &str| DraftInput {
        remind_days: 0,
        blocks: blocks.into(),
        id: content,
        account_id: account,
        to: String::new(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Promo".into(),
        body: String::new(),
        format: Format::Rich,
        html: "<p>diabaikan</p>".into(),
    };
    assert!(app.mail.save_draft(&input("bukan json")).is_err());
    app.mail.save_draft(&input(&blocks)).unwrap();
    let draft = app.mail.draft(content).unwrap();
    assert_eq!((draft.format, draft.blocks.as_str()), (Format::Code, blocks.as_str()));
    assert!(draft.html.contains("https://hotel.id") && !draft.html.contains("diabaikan"));
    app.mail.save_template(id, "Blok").unwrap();
    let other = app.mail.create_campaign().unwrap();
    app.mail.use_template(other.id, app.mail.templates().unwrap()[0].id).unwrap();
    assert_eq!(app.mail.draft(other.content_id.unwrap()).unwrap().blocks, blocks);

    app.mail.start_campaign(id).unwrap();
    until_status(&app, id, "done").await;
    let raw = sent_to(&server)[0].1.replace("=\r\n", "").replace("=3D", "=");
    assert!(raw.contains("Halo Budi") && raw.contains(&format!("cid:{}", image.cid)), "{raw}");
    assert!(raw.contains("text/plain") && raw.contains("image/png"));
}

#[tokio::test(flavor = "multi_thread")]
async fn campaign_drafts_do_not_hold_an_account() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    let sales = app.add(server.account(SALES, "modern")).await;
    let budi = app.add(server.account(BUDI, "modern")).await;
    ready(&app).await;
    add_contact(&app, "", "a@tamu.id");
    let (id, follow_up) = prepare_follow_up(&app, sales);
    let contents = "SELECT count(*) FROM outbox WHERE kind = 'campaign'";
    let before = app.count(contents);

    // Draf beserta follow-up dan isinya berpindah ke akun yang tersisa.
    app.mail.delete_account(sales).unwrap();
    for campaign in [id, follow_up] {
        let c = app.mail.campaign(campaign).unwrap();
        assert_eq!((c.account_id, c.sender.as_str()), (Some(budi), BUDI));
        assert_eq!(app.mail.draft(c.content_id.unwrap()).unwrap().account_id, budi);
    }
    assert_eq!(app.count(contents), before);

    // Akun terakhir: drafnya ikut terhapus, tanpa sisa.
    app.mail.delete_account(budi).unwrap();
    assert!(app.mail.campaigns().unwrap().is_empty());
    assert_eq!(app.count("SELECT count(*) FROM campaigns") + app.count(contents), 0);
}
