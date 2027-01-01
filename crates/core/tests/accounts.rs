mod common;

use common::*;
use mail_core::net::{NetErrorKind, Security};

#[tokio::test(flavor = "multi_thread")]
async fn real_login_is_required_before_saving() {
    let server = MailServer::start();
    let app = App::start();
    let good = server.account("budi@contoh.id", "modern");

    let mut wrong = good.clone();
    wrong.password = Some("salah".into());
    let outcome = app.mail.save_account(None, wrong).await.unwrap();
    assert!(outcome.id.is_none());
    assert_eq!(outcome.report.imap.kind, Some(NetErrorKind::Auth));
    assert_eq!(outcome.report.smtp.kind, Some(NetErrorKind::Auth));
    assert!(!outcome.report.imap.message.contains("salah)"));
    assert!(app.mail.accounts().unwrap().is_empty());

    let id = app.add(good.clone()).await;
    assert!(app.mail.save_account(None, good.clone()).await.is_err(), "email yang sama");

    // Mengubah akun tanpa mengisi kata sandi memakai yang tersimpan.
    let mut edit = good;
    edit.password = None;
    edit.name = "Budi".into();
    assert_eq!(app.mail.save_account(Some(id), edit).await.unwrap().id, Some(id));
    let accounts = app.mail.accounts().unwrap();
    assert_eq!((accounts.len(), accounts[0].name.as_str()), (1, "Budi"));
    assert!(!serde_json::to_string(&accounts).unwrap().contains("sandi-uji"));

    app.mail.delete_account(id).unwrap();
    assert!(app.mail.accounts().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn each_failure_has_its_own_cause() {
    let server = MailServer::start();
    let app = App::start();
    let good = server.account("budi@contoh.id", "modern");
    let test = async |change: &dyn Fn(&mut mail_core::accounts::AccountInput)| {
        let mut input = good.clone();
        change(&mut input);
        app.mail.test_account(None, input).await.unwrap()
    };

    let report = test(&|_| {}).await;
    assert!(report.ok(), "{report:?}");

    // Port 1 di komputer lokal tertutup.
    let report = test(&|a| (a.imap.port, a.smtp.port) = (1, 1)).await;
    assert_eq!(report.imap.kind, Some(NetErrorKind::Refused), "{report:?}");
    assert_eq!(report.smtp.kind, Some(NetErrorKind::Refused), "{report:?}");

    let report = test(&|a| {
        a.imap.host = "tidak-ada.invalid".into();
        a.smtp.host = "tidak-ada.invalid".into();
    })
    .await;
    assert_eq!(report.imap.kind, Some(NetErrorKind::Dns), "{report:?}");
    assert_eq!(report.smtp.kind, Some(NetErrorKind::Dns), "{report:?}");

    // Sertifikat buatan sendiri harus ditolak, lewat TLS langsung maupun STARTTLS.
    let report = test(&|a| {
        a.imap = local(server.port("imapTls"), Security::Tls);
        a.smtp = local(server.port("smtpTls"), Security::Tls);
    })
    .await;
    assert_eq!(report.imap.kind, Some(NetErrorKind::Certificate), "{report:?}");
    assert_eq!(report.smtp.kind, Some(NetErrorKind::Certificate), "{report:?}");
    let report = test(&|a| {
        a.imap = local(server.port("imapStartTls"), Security::StartTls);
        a.smtp = local(server.port("smtpStartTls"), Security::StartTls);
    })
    .await;
    assert_eq!(report.imap.kind, Some(NetErrorKind::Certificate), "{report:?}");
    assert_eq!(report.smtp.kind, Some(NetErrorKind::Certificate), "{report:?}");

    // STARTTLS diminta tetapi server tidak punya: tidak boleh turun ke tanpa enkripsi.
    let report = test(&|a| {
        a.imap.security = Security::StartTls;
        a.smtp.security = Security::StartTls;
    })
    .await;
    assert_eq!(report.imap.kind, Some(NetErrorKind::NoStartTls), "{report:?}");
    assert_eq!(report.smtp.kind, Some(NetErrorKind::NoStartTls), "{report:?}");
}

#[tokio::test]
async fn input_is_checked_before_connecting() {
    let app = App::start();
    for (email, host, password) in [
        ("bukan-email", "mail.contoh.id", Some("x")),
        ("a@contoh.id", "  ", Some("x")),
        ("a@contoh.id", "mail.contoh.id", None),
    ] {
        let mut account = input(email, 993, 465);
        account.imap.host = host.into();
        account.password = password.map(Into::into);
        assert!(app.mail.test_account(None, account).await.is_err(), "{email} {host}");
    }
}

/// Menghubungi server sungguhan dengan akun palsu: TLS harus berhasil, loginnya ditolak.
/// Jalankan dengan `cargo test -p mail-core --test accounts -- --ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "memerlukan internet"]
async fn public_providers_reach_the_login_step() {
    let app = App::start();
    for email in ["tidak-ada@yahoo.com", "tidak-ada@gmail.com", "tidak-ada@outlook.com"] {
        let suggestion = mail_core::accounts::suggest(email).unwrap();
        let mut account = input("tidak-ada@example.com", 1, 1);
        account.imap = suggestion.imap;
        account.smtp = suggestion.smtp;
        let report = app.mail.test_account(None, account).await.unwrap();
        println!("{email}: {report:?}");
        assert_eq!(report.imap.kind, Some(NetErrorKind::Auth), "{email}: {report:?}");
        assert_eq!(report.smtp.kind, Some(NetErrorKind::Auth), "{email}: {report:?}");
    }
}
