mod common;

use common::*;
use mail_core::view::{Filter, ListQuery, Place};

fn query(place: Place) -> ListQuery {
    ListQuery {
        place,
        account: None,
        folder: None,
        filter: Filter::All,
        search: String::new(),
        limit: 50,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn all_inboxes_filters_and_search() {
    let server = MailServer::start();
    let app = App::start();
    let one = server.account("sales@contoh.id", "modern");
    let two = server.account("budi@contoh.id", "sederhana");
    server.append(
        "sales@contoh.id",
        &email("Klien A <a@x.id>", "Harga kamar", "1@x", "Content-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n", "Caf=C3=A9 di lobi"),
    );
    server.append(
        "sales@contoh.id",
        &email(
            "Klien A <a@x.id>",
            "Re: Harga kamar",
            "2@x",
            "In-Reply-To: <1@x>\n",
            "Terima kasih",
        ),
    );
    server.append("budi@contoh.id", &email("Bu Rina <rina@hotel.id>", "Rapat", "3@x",
        "Content-Type: multipart/mixed; boundary=b\n",
        "--b\nContent-Type: text/plain\n\nAgenda\n--b\nContent-Type: application/pdf; name=a.pdf\n\nx\n--b--"));
    let sales = app.add(one).await;
    let budi = app.add(two).await;
    app.until_count("SELECT count(*) FROM messages", 3).await;

    let rows = app.mail.threads(&query(Place::Inbox)).unwrap();
    assert_eq!(rows.len(), 2, "dua percakapan dari dua akun");
    let thread = rows.iter().find(|r| r.latest.account_id == sales).unwrap();
    assert_eq!((thread.ids.len(), thread.unread), (2, 2));

    let only = ListQuery { account: Some(budi), ..query(Place::Inbox) };
    assert_eq!(app.mail.threads(&only).unwrap().len(), 1);
    let files = ListQuery { filter: Filter::Attachments, ..query(Place::Inbox) };
    assert_eq!(app.mail.threads(&files).unwrap()[0].latest.subject, "Rapat");

    // Pengirim, subjek, isi, awalan kata, dan tanpa memedulikan aksen.
    for (text, expected) in [
        ("rina", 1),
        ("rina@hotel.id", 1),
        ("har", 1),
        ("CAFE lobi", 1),
        ("agenda harga", 0),
        ("\" OR *", 0),
    ] {
        let found = ListQuery { search: text.into(), ..query(Place::Inbox) };
        assert_eq!(app.mail.threads(&found).unwrap().len(), expected, "{text}");
    }

    app.mail.set_seen(&thread.ids, true).unwrap();
    app.mail.set_flagged(&thread.ids[..1], true).unwrap();
    let unread = ListQuery { filter: Filter::Unread, ..query(Place::Inbox) };
    assert_eq!(app.mail.threads(&unread).unwrap().len(), 1);
    assert_eq!(app.mail.threads(&query(Place::Starred)).unwrap().len(), 1);
    let counts = app.mail.counts(None).unwrap();
    assert_eq!((counts.inbox[&sales], counts.inbox[&budi]), (0, 1));

    // Yang dibuang tidak muncul lagi di pencarian biasa.
    app.mail.delete(&thread.ids).unwrap();
    let found = ListQuery { search: "harga".into(), ..query(Place::Inbox) };
    assert!(app.mail.threads(&found).unwrap().is_empty());
    let trash = ListQuery { search: "harga".into(), ..query(Place::Trash) };
    assert_eq!(app.mail.threads(&trash).unwrap().len(), 1);
}
