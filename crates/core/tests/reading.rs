mod common;

use common::*;
use mail_core::view::RemoteImages;
use serde_json::json;

const EMAIL: &str = "budi@contoh.id";
const ALL: &str = "SELECT count(*) FROM messages WHERE uid IS NOT NULL";
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn rich() -> String {
    let extra = "MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=luar\n";
    let body = format!(
        "--luar\nContent-Type: multipart/related; boundary=dalam\n\n\
         --dalam\nContent-Type: multipart/alternative; boundary=alt\n\n\
         --alt\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\n\
         Harga kamar =E2=82=AC 100\n\
         --alt\nContent-Type: text/html; charset=iso-8859-1\nContent-Transfer-Encoding: quoted-printable\n\n\
         <p onclick=3D\"jahat()\">Caf=E9</p><script>jahat()</script><img src=3D\"cid:logo@x\"><img src=3D\"https://lacak.id/a.gif\">\n\
         --alt--\n\
         --dalam\nContent-Type: image/png; name=logo.png\nContent-ID: <logo@x>\nContent-Transfer-Encoding: base64\n\n{PNG}\n\
         --dalam--\n\
         --luar\nContent-Type: application/pdf\nContent-Disposition: attachment; filename*=utf-8''Penawaran%20%E2%82%AC.pdf\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQgdWpp\n\
         --luar\nContent-Type: application/octet-stream; name=\"=?utf-8?Q?..=5Ctagihan.pdf.exe?=\"\nContent-Transfer-Encoding: base64\n\nTVqQAA==\n\
         --luar\nContent-Type: text/plain\n\nCatatan kaki <milis>\n\
         --luar--"
    );
    email("Klien <k@x.id>", "Penawaran", "p@x", extra, &body)
}

#[tokio::test(flavor = "multi_thread")]
async fn rich_mail_is_read_safely_and_files_load_on_demand() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.append(EMAIL, &rich());
    app.add(account).await;
    app.until_count(ALL, 1).await;
    let id = app.ids("1")[0];

    let page = app.mail.document(id).unwrap();
    assert!(page.html.contains("Café") && page.html.contains("Catatan kaki"), "{}", page.html);
    for bad in ["jahat", "<script", "lacak.id", "Harga kamar"] {
        assert!(!page.html.contains(bad), "{bad}: {}", page.html);
    }
    assert!(page.csp.contains("script-src 'none'"));

    let detail = app.mail.message(id).unwrap();
    assert_eq!(detail.images, RemoteImages::Blocked);
    let names: Vec<_> =
        detail.attachments.iter().map(|a| (a.filename.as_str(), a.dangerous)).collect();
    assert_eq!(names, [("Penawaran €.pdf", false), ("tagihan.pdf.exe", true)]);
    assert_eq!(app.count("SELECT count(*) FROM attachments WHERE content IS NOT NULL"), 0);

    app.mail.allow_images(id).unwrap();
    assert!(app.mail.document(id).unwrap().html.contains("https://lacak.id/a.gif"));
    assert_eq!(app.mail.message(id).unwrap().images, RemoteImages::Shown);

    let inline = app.count("SELECT id FROM attachments WHERE inline");
    let (mime, image) = app.mail.inline_image(inline).await.unwrap();
    assert_eq!((mime.as_str(), &image[1..4]), ("image/png", &b"PNG"[..]));
    // Lampiran biasa tidak bisa diminta lewat jalur gambar.
    let pdf = detail.attachments[0].id;
    assert!(app.mail.inline_image(pdf).await.is_err());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    app.mail.save_attachment(pdf, &path).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"%PDF-1.4 uji");
    #[cfg(windows)]
    {
        let zone = std::fs::read_to_string(dir.path().join("a.pdf:Zone.Identifier")).unwrap();
        assert!(zone.contains("ZoneId=3"));
    }

    // Setelah diunduh sekali, tetap tersedia saat offline. Yang belum memberi alasan jelas.
    server.call("stop", json!({ "email": EMAIL }));
    app.mail.save_attachment(pdf, &path).await.unwrap();
    let error = app.mail.save_attachment(detail.attachments[1].id, &path).await.unwrap_err();
    assert!(error.to_string().contains("Server"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unusual_mail_does_not_block_the_others() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    for (n, (extra, body)) in [
        ("", "Biasa"),
        (
            "Content-Type: application/pdf; name=satu.pdf\nContent-Transfer-Encoding: base64\n",
            "JVBERg==",
        ),
        ("Content-Type: multipart/mixed; boundary=x\n", "tanpa batas"),
        ("Content-Type: text/html\n", "<p>Hanya <b>HTML</b></p>"),
        (
            "Content-Type: multipart/mixed; boundary=x\n",
            "--x\nContent-Type: message/rfc822\n\nSubject: Dalam\n\nIsi dalam\n--x--",
        ),
        ("Content-Type: text/plain; charset=tidak-ada\n", "Karakter"),
        ("Subject: ganda\nX-Rusak\n", ""),
    ]
    .into_iter()
    .enumerate()
    {
        server.append(
            EMAIL,
            &email("k@x.id", &format!("Surat {n}"), &format!("u{n}@x"), extra, body),
        );
    }
    server.append(EMAIL, "");
    server.append(EMAIL, "tanpa header sama sekali");
    app.add(account).await;
    app.until_count(ALL, 9).await;
    for id in app.ids("1") {
        app.mail.document(id).unwrap();
        app.mail.message(id).unwrap();
    }
    let single = app.ids("m.subject = 'Surat 1'")[0];
    let file = &app.mail.message(single).unwrap().attachments[0];
    let dir = tempfile::tempdir().unwrap();
    app.mail.save_attachment(file.id, &dir.path().join("x")).await.unwrap();
    assert_eq!(std::fs::read(dir.path().join("x")).unwrap(), b"%PDF");
    assert_eq!(
        app.count("SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'hanya AND html'"),
        1,
        "email HTML ikut bisa dicari"
    );
    until("tidak ada akun bermasalah", || {
        (app.mail.accounts().unwrap()[0].state == "ok").then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_unreadable_message_does_not_block_the_rest() {
    let server = MailServer::start();
    let app = App::start();
    let account = server.account(EMAIL, "modern");
    server.append(EMAIL, &email("A <a@x.id>", "Awal", "1@x", "", "Isi awal"));
    server.append(EMAIL, &email("B <b@x.id>", "Aneh", "2@x", "X-Rusak: ya\n", "Isi aneh"));
    server.append(EMAIL, &email("C <c@x.id>", "Akhir", "3@x", "", "Isi akhir"));
    app.add(account).await;
    app.until_count(ALL, 3).await;
    let id = app.ids("m.subject = 'Aneh'")[0];
    assert!(app.mail.document(id).unwrap().html.contains("Isi aneh"));
}
