//! Bahasa berlaku untuk seluruh proses, jadi semuanya satu tes di berkasnya sendiri.

mod common;

use common::*;
use mail_core::{
    Language,
    campaigns::{Audience, CampaignInput},
    contacts::{ContactInput, Status},
    lang,
    outbox::{Compose, DraftInput, Format},
    settings::Settings,
};
use serde_json::json;

const SALES: &str = "sales@hotel.id";

#[tokio::test(flavor = "multi_thread")]
async fn english_reaches_messages_and_outgoing_email() {
    let server = MailServer::start();
    let app = App::start();

    // Data baru mengikuti bahasa Windows, dan pilihannya bertahan.
    assert_eq!(app.mail.settle_language(Language::English).unwrap(), Language::English);
    assert_eq!(app.mail.settle_language(Language::Indonesian).unwrap(), Language::English);
    assert_eq!(lang::current(), Language::English);

    app.mail.start().unwrap();
    let account = app.add(server.account(SALES, "modern")).await;
    server.append(SALES, &email("Ana <ana@tamu.id>", "Question", "q1@x", "", "Is it open?"));
    app.mail.sync_now();
    app.until_count("SELECT count(*) FROM messages WHERE subject = 'Question'", 1).await;
    let message = app.ids("m.subject = 'Question'")[0];
    let reply = app.mail.compose(Compose::Reply, Some(message), None).await.unwrap();
    assert!(reply.body.contains("On 26 December 2026 "), "{}", reply.body);
    assert!(reply.body.contains("Ana <ana@tamu.id> wrote:"), "{}", reply.body);
    let forward = app.mail.compose(Compose::Forward, Some(message), None).await.unwrap();
    assert!(forward.body.contains("From: Ana <ana@tamu.id>\nDate: 26 December"));

    // Variabel Inggris mengisi data yang sama, dan yang kosong disebut dengan nama Inggrisnya.
    let contact = ContactInput { email: "budi@tamu.id".into(), ..Default::default() };
    let contact = app.mail.save_contact(&contact).unwrap();
    let c = app.mail.create_campaign().unwrap();
    let input = CampaignInput {
        id: c.id,
        name: String::new(),
        account_id: account,
        audience: Audience { all: true, ..Default::default() },
        daily_limit: 300,
        delay_seconds: 45,
        scheduled_at: None,
        subject_b: String::new(),
        follow_days: 0,
    };
    app.mail.save_campaign(&input).unwrap();
    app.mail
        .save_draft(&DraftInput {
            remind_days: 0,
            blocks: String::new(),
            id: c.content_id.unwrap(),
            account_id: account,
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Hello {{name|there}}".into(),
            body: String::new(),
            format: Format::Rich,
            html: "<p>Offer for {{company}} and {{perusahaan|you}}</p>".into(),
        })
        .unwrap();
    let review = app.mail.review_campaign(c.id).unwrap();
    assert_eq!(review.problems, ["Enter the campaign name."]);
    assert_eq!(review.missing[0].name, "company");
    assert_eq!(app.mail.campaign_sample(c.id).unwrap().subject, "Hello there");

    app.mail.save_campaign(&CampaignInput { name: "Promo".into(), ..input }).unwrap();
    app.mail.start_campaign(c.id).unwrap();
    until("terkirim", || (app.mail.campaign(c.id).unwrap().status == "done").then_some(())).await;
    let sent = server.call("smtp", json!({}));
    let raw = sent[0]["raw"].as_str().unwrap().replace("=\r\n", "");
    assert!(raw.contains("This email was sent by"), "{raw}");
    assert!(raw.contains("subject=3DUnsubscribe%20") || raw.contains("subject=Unsubscribe%20"));

    // Permintaan berhenti dikenali dari kodenya, apa pun bahasa subjeknya.
    let code: String = app
        .peek()
        .conn()
        .query_row("SELECT code FROM campaign_recipients", [], |r| r.get(0))
        .unwrap();
    server.append(SALES, &email("budi@tamu.id", &format!("Unsubscribe {code}"), "u1@x", "", ""));
    app.mail.sync_now();
    until("berhenti", || {
        (app.mail.contact(contact).unwrap().status == Status::Unsubscribed).then_some(())
    })
    .await;

    // Pengaturan dari versi lama belum menyebut bahasa: tetap bahasa Indonesia.
    app.peek()
        .conn()
        .execute("UPDATE settings SET value = '{\"undoSeconds\":20}' WHERE key = 'umum'", [])
        .unwrap();
    assert_eq!(app.mail.settle_language(Language::English).unwrap(), Language::Indonesian);
    assert_eq!(app.mail.settings().unwrap().undo_seconds, 20);

    let english = Settings { language: Some(Language::English), ..Settings::default() };
    app.mail.save_settings(&english).unwrap();
    assert_eq!(lang::current(), Language::English);
}
