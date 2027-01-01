mod common;

use common::*;
use mail_core::{
    net::NetErrorKind,
    oauth::Kind,
    outbox::{Compose, DraftInput},
};
use serde_json::json;

const EMAIL: &str = "budi@contoh.id";

/// Meniru browser: membuka alamat dan mengikuti pengalihannya sampai kembali ke aplikasi.
fn browser(url: &str) -> Result<(), String> {
    tokio::spawn(reqwest::get(url.to_owned()));
    Ok(())
}

fn setup(kind: Kind) -> (MailServer, App) {
    let server = MailServer::start();
    let imap = server.account(EMAIL, "modern").imap.port;
    server.call("oauth", json!({ "email": EMAIL }));
    let app = App::with_browser_login(vec![server.provider(kind, imap)]);
    (server, app)
}

async fn send(app: &App, subject: &str) {
    let draft = app.mail.compose(Compose::New, None, None).await.unwrap();
    let input = DraftInput {
        remind_days: 0,
        blocks: String::new(),
        id: draft.id,
        account_id: draft.account_id,
        to: "rina@klien.id".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.into(),
        body: "Halo".into(),
        format: Default::default(),
        html: String::new(),
    };
    app.mail.save_draft(&input).unwrap();
    app.mail.send(draft.id).unwrap();
    app.peek().conn().execute("UPDATE outbox SET send_at = 0", []).unwrap();
}

fn state(app: &App) -> (String, Option<String>) {
    let account = app.mail.accounts().unwrap().remove(0);
    (account.state, account.last_error)
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_login_reads_sends_and_renews() {
    for kind in [Kind::Google, Kind::Microsoft] {
        let (server, app) = setup(kind);
        server.call("oauth", json!({ "rotate": kind == Kind::Microsoft }));
        app.mail.start().unwrap();
        server.append(EMAIL, &email("A <a@x.id>", "Pertama", "1@x", "", "Halo"));
        let id = app.mail.browser_login(kind, None, browser).await.unwrap().id.unwrap();
        app.until_count("SELECT count(*) FROM messages", 1).await;
        let account = app.mail.accounts().unwrap().remove(0);
        assert_eq!((account.email.as_str(), account.name.as_str()), (EMAIL, "Nama Uji"));
        let shown = serde_json::to_string(&account).unwrap();
        assert!(!shown.contains("akses-") && !shown.contains("segar-"));

        let asked = server.call("oauth", json!({}))["authorize"].clone();
        assert_eq!(asked["code_challenge_method"], "S256");
        let host = if kind == Kind::Google { "http://127.0.0.1:" } else { "http://localhost:" };
        assert!(asked["redirect_uri"].as_str().unwrap().starts_with(host), "{asked}");

        send(&app, "Lewat token").await;
        until("terkirim", || {
            (server.call("smtp", json!({})).as_array().unwrap().len() == 1).then_some(())
        })
        .await;

        // Token habis saat aplikasi tertutup: diperbarui sendiri, tanpa login ulang.
        app.peek().conn().execute("UPDATE accounts SET token_expires = 0", []).unwrap();
        let app = app.restart();
        server.append(EMAIL, &email("A <a@x.id>", "Kedua", "2@x", "", "Halo"));
        app.until_count("SELECT count(*) FROM messages WHERE subject = 'Kedua'", 1).await;
        assert_eq!(server.call("oauth", json!({}))["refreshed"], 1, "cukup sekali");

        // Token ditolak sebelum waktunya: dicoba lagi dengan token baru, termasuk di SMTP.
        server.call("revoke", json!({}));
        send(&app, "Token baru").await;
        until("terkirim lagi", || {
            (server.call("smtp", json!({})).as_array().unwrap().len() == 2).then_some(())
        })
        .await;

        // Izin dicabut: minta login ulang, lalu pulih tanpa kehilangan email.
        server.call("revoke", json!({ "all": true }));
        let app = app.restart();
        until("perlu login", || (state(&app).0 == "auth").then_some(())).await;
        assert!(state(&app).1.unwrap().contains("Login ulang lewat browser"));
        app.mail.rename_account(id, "Budi", "Salam", " Sales ").unwrap();
        let again = app.mail.browser_login(kind, Some(id), browser).await.unwrap();
        assert_eq!(again.id, Some(id));
        until("pulih", || (state(&app).0 == "ok").then_some(())).await;
        assert_eq!(app.count("SELECT count(*) FROM messages WHERE subject = 'Pertama'"), 1);
        let account = app.mail.accounts().unwrap().remove(0);
        assert_eq!((&*account.signature, &*account.label), ("Salam", "Sales"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn incomplete_logins_save_nothing() {
    let (server, app) = setup(Kind::Google);
    let login = async || match app.mail.browser_login(Kind::Google, None, browser).await {
        Ok(outcome) => format!("{outcome:?}"),
        Err(e) => e.to_string(),
    };
    server.call("oauth", json!({ "deny": true }));
    assert_eq!(login().await, "Login dibatalkan di browser.");
    server.call("oauth", json!({ "deny": false, "scope": "openid email" }));
    assert!(login().await.contains("centang izin Gmail"));

    // Browser ditutup: pengguna membatalkan dari aplikasi.
    let waiting = app.mail.browser_login(Kind::Google, None, |_| Ok(()));
    let cancel = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        app.mail.cancel_browser_login();
    };
    assert_eq!(tokio::join!(waiting, cancel).0.unwrap_err().to_string(), "Login dibatalkan.");

    // Token diterima, tetapi server email menolak akunnya.
    server.call("oauth", json!({ "scope": null, "email": "lain@contoh.id" }));
    let outcome = app.mail.browser_login(Kind::Google, None, browser).await.unwrap();
    assert!(outcome.id.is_none());
    assert_eq!(outcome.report.imap.kind, Some(NetErrorKind::Auth), "{outcome:?}");

    assert!(app.mail.browser_login(Kind::Microsoft, None, browser).await.is_err());
    assert!(app.mail.accounts().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn password_account_switches_to_browser_login() {
    let server = MailServer::start();
    let account = server.account(EMAIL, "modern");
    server.call("oauth", json!({ "email": EMAIL }));
    let app = App::with_browser_login(vec![server.provider(Kind::Google, account.imap.port)]);
    let id = app.add(account.clone()).await;
    let outcome = app.mail.browser_login(Kind::Google, None, browser).await.unwrap();
    assert_eq!(outcome.id, Some(id), "akun yang sama, bukan akun kedua");
    assert_eq!(
        app.count("SELECT count(*) FROM accounts WHERE password = '' AND auth = 'google'"),
        1
    );
    assert!(app.mail.save_account(Some(id), account).await.is_err());

    // Login ulang dengan akun lain tidak boleh menimpa akun ini.
    server.account("lain@contoh.id", "modern");
    server.call("oauth", json!({ "email": "lain@contoh.id" }));
    let error = app.mail.browser_login(Kind::Google, Some(id), browser).await.unwrap_err();
    assert!(error.to_string().contains("lain@contoh.id"), "{error}");
}
