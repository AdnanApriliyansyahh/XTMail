mod common;

use std::{path::Path, time::Instant};

use common::*;
use mail_core::{
    Contacted, Segment,
    campaigns::Audience,
    contacts::{Bulk, ContactInput, ContactQuery, Status},
    import::{Field, ImportOptions},
};

fn person(name: &str, email: &str) -> ContactInput {
    ContactInput { name: name.into(), email: email.into(), ..Default::default() }
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

#[test]
fn ten_thousand_contacts_import_without_blocking_the_app() {
    let app = App::start();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("klien.csv");
    let mut text = String::from("Nama;Email;Perusahaan;No HP;Kota\r\n");
    for i in 0..10_000 {
        text += &format!("Klien {i};k{i}@contoh.id;PT {i};0812{i:06};Makassar\r\n");
    }
    text += "Rusak;bukan-alamat;;;\r\nKembar;K5@contoh.id;;;\r\n";
    write(&path, &text);
    let info = app.mail.open_import(&path).unwrap();
    assert_eq!(info.total, 10_002);
    assert_eq!(
        info.columns,
        [Some(Field::Name), Some(Field::Email), Some(Field::Company), Some(Field::Phone), None]
    );
    let options = ImportOptions {
        columns: info.columns,
        new_list: "Pameran".into(),
        tag: "MICE".into(),
        consent: "Kartu nama".into(),
        ..Default::default()
    };
    let plan = app.mail.plan_import(&options).unwrap();
    assert_eq!((plan.new, plan.existing, plan.rejected.len()), (10_000, 0, 2));
    assert_eq!(app.count("SELECT count(*) FROM contacts"), 0, "pratinjau tidak mengubah apa pun");

    let mail = app.mail.clone();
    let import = std::thread::spawn(move || mail.run_import(&options).unwrap());
    let (mut slowest, mut reads) = (0, 0);
    while !import.is_finished() {
        let start = Instant::now();
        app.mail.contact_groups().unwrap();
        slowest = slowest.max(start.elapsed().as_millis());
        reads += 1;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let done = import.join().unwrap();
    assert_eq!(
        (done.new, done.rejected[1].reason.as_str()),
        (10_000, "Sama dengan baris 7 di file ini.")
    );
    assert!(reads > 3 && slowest < 2_000, "{reads} kali dibaca, paling lama {slowest} ms");

    let query =
        ContactQuery { search: "pt 99".into(), tag: Some("mice".into()), ..Default::default() };
    let page = app.mail.contacts(&query).unwrap();
    assert_eq!((page.total, page.rows.len()), (111, 50));
    assert_eq!(app.mail.contact_groups().unwrap().lists[0].count, 10_000);
    assert_eq!(page.rows[0].consent, "Kartu nama");
}

#[test]
fn importing_again_never_reactivates_and_respects_the_choice() {
    let app = App::start();
    let id = app
        .mail
        .save_contact(&ContactInput { phone: "0811".into(), ..person("Budi", "Budi@Contoh.id") })
        .unwrap();
    app.mail.unsubscribe("budi@contoh.id").unwrap();
    // Dihapus lalu diimpor lagi pun tetap berhenti langganan.
    app.mail.change_contacts(&[id], &Bulk::Delete).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ulang.csv");
    write(&path, "Nama,Email,Telepon\nBudi Baru,BUDI@contoh.id,\nSari,sari@contoh.id,0822\n");
    let import = |update| {
        let columns = app.mail.open_import(&path).unwrap().columns;
        let options = ImportOptions { columns, update, ..Default::default() };
        app.mail.run_import(&options).unwrap()
    };
    let done = import(false);
    assert_eq!((done.new, done.inactive), (2, 1));
    let find = |email: &str| {
        let query = ContactQuery { search: email.into(), ..Default::default() };
        app.mail.contacts(&query).unwrap().rows.remove(0)
    };
    assert_eq!(find("budi@").status, Status::Unsubscribed);

    write(&path, "Nama,Email,Telepon\nNama Lain,sari@contoh.id,\n");
    assert_eq!(import(false).existing, 1);
    assert_eq!(find("sari@").name, "Sari");
    import(true);
    let sari = find("sari@");
    assert_eq!((sari.name.as_str(), sari.phone.as_str()), ("Nama Lain", "0822"));

    // Mengganti alamat juga tidak membatalkan permintaan berhenti.
    let budi = find("budi@");
    let input = ContactInput { id: Some(budi.id), ..person("Budi", "budi.baru@contoh.id") };
    app.mail.save_contact(&input).unwrap();
    assert_eq!(app.mail.contact(budi.id).unwrap().status, Status::Unsubscribed);
    app.mail.reactivate("budi.baru@contoh.id").unwrap();
    assert_eq!(app.mail.contact(budi.id).unwrap().status, Status::Active);
    assert!(app.mail.save_contact(&person("Kembar", "SARI@contoh.id")).is_err());
}

#[test]
fn exported_files_can_be_imported_again() {
    let app = App::start();
    let list = app.mail.save_list(None, "Klien Korporat").unwrap();
    assert!(app.mail.save_list(None, "klien korporat").is_err());
    let budi = ContactInput {
        company: "=HYPERLINK(\"http://jahat\")".into(),
        phone: "+62 812".into(),
        tags: vec!["MICE".into(), "Meeting".into(), "mice".into()],
        lists: vec![list],
        ..person("Budi; Santoso", "budi@contoh.id")
    };
    app.mail.save_contact(&budi).unwrap();
    app.mail.save_contact(&person("Sari", "sari@contoh.id")).unwrap();
    let query = ContactQuery { list: Some(list), ..Default::default() };
    for name in ["hasil.xlsx", "hasil.csv"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        assert_eq!(app.mail.export_contacts(&query, &path).unwrap(), 1);
        if name.ends_with("csv") {
            assert!(std::fs::read_to_string(&path).unwrap().contains("'=HYPERLINK"));
        }
        let other = App::start();
        let columns = other.mail.open_import(&path).unwrap().columns;
        let options = ImportOptions { columns, ..Default::default() };
        assert_eq!(other.mail.run_import(&options).unwrap().new, 1, "{name}");
        let found = other.mail.contacts(&ContactQuery::default()).unwrap().rows.remove(0);
        assert_eq!(found.name, "Budi; Santoso");
        assert_eq!(found.company, budi.company);
        assert_eq!(found.phone, "+62 812");
        assert_eq!(found.tags, ["Meeting", "MICE"]);
    }
    let bad = tempfile::tempdir().unwrap().path().join("x.pdf");
    assert!(app.mail.open_import(&bad).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn history_shows_mail_in_both_directions() {
    let server = MailServer::start();
    let app = App::start();
    app.mail.start().unwrap();
    app.add(server.account("budi@contoh.id", "modern")).await;
    server
        .append("budi@contoh.id", &email("Tamu <Tamu@x.id>", "Tanya kamar", "t1@x.id", "", "Halo"));
    let sent = email("budi@contoh.id", "Jawaban", "t2@x.id", "", "Ya")
        .replace("To: budi@contoh.id", "To: tamu@x.id");
    server.call(
        "append",
        serde_json::json!({ "email": "budi@contoh.id", "path": "Terkirim", "raw": crlf(&sent) }),
    );
    app.mail.sync_now();
    app.until_count("SELECT count(*) FROM messages", 2).await;
    let id = app.mail.save_contact(&person("Tamu", "tamu@x.id")).unwrap();
    let kinds: Vec<_> = app.mail.contact_history(id).unwrap().into_iter().map(|h| h.kind).collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&"in".into()) && kinds.contains(&"out".into()));
    assert!(app.mail.contact(id).unwrap().last_contacted.is_some());
}

#[test]
fn segments_follow_the_contacts() {
    let app = App::start();
    let add = |email: &str| app.mail.save_contact(&person("", email)).unwrap();
    let (a, b, c, d) = (add("a@x.id"), add("b@x.id"), add("c@x.id"), add("d@x.id"));
    let list = app.mail.save_list(None, "Klien").unwrap();
    app.mail.change_contacts(&[a, b, d], &Bulk::AddToList { list }).unwrap();
    app.mail.change_contacts(&[a, c], &Bulk::AddTag { tag: "MICE".into() }).unwrap();
    app.mail.unsubscribe("d@x.id").unwrap();
    let day = 86_400;
    for (id, ago) in [(a, 10 * day), (b, 100 * day)] {
        app.peek()
            .conn()
            .execute(
                "UPDATE contacts SET last_contacted = unixepoch() - ?2 WHERE id = ?1",
                [id, ago],
            )
            .unwrap();
    }
    let save = |s: Segment| app.mail.save_segment(&s);
    let named = |name: &str| Segment { name: name.into(), ..Default::default() };
    let found = |id: i64| -> Vec<String> {
        let query = ContactQuery { segment: Some(id), ..Default::default() };
        let mut all: Vec<_> =
            app.mail.contacts(&query).unwrap().rows.into_iter().map(|c| c.email).collect();
        all.sort();
        all
    };
    let quiet = Some(Contacted::Quiet);
    let cases = [
        (Segment { list: Some(list), ..named("daftar") }, vec!["a@x.id", "b@x.id", "d@x.id"]),
        (Segment { tag: Some("mice".into()), ..named("tag") }, vec!["a@x.id", "c@x.id"]),
        (Segment { status: Some(Status::Unsubscribed), ..named("status") }, vec!["d@x.id"]),
        (Segment { contacted: Some(Contacted::Within), days: 30, ..named("baru") }, vec!["a@x.id"]),
        (
            Segment { contacted: quiet, days: 30, ..named("lama") },
            vec!["b@x.id", "c@x.id", "d@x.id"],
        ),
        (
            Segment {
                list: Some(list),
                contacted: quiet,
                days: 30,
                status: Some(Status::Active),
                ..named("gabungan")
            },
            vec!["b@x.id"],
        ),
    ];
    let mut last = 0;
    for (segment, expected) in cases {
        let name = segment.name.clone();
        last = save(segment).unwrap();
        assert_eq!(found(last), expected, "{name}");
        let groups = app.mail.contact_groups().unwrap();
        let row = groups.segments.iter().find(|s| s.id == last).unwrap();
        assert_eq!(row.count as usize, expected.len(), "{name}");
    }

    // Isinya ikut berubah saat kontaknya berubah.
    let e = add("e@x.id");
    app.mail.change_contacts(&[e], &Bulk::AddToList { list }).unwrap();
    assert_eq!(found(last), ["b@x.id", "e@x.id"]);
    let audience = Audience { segments: vec![last], ..Default::default() };
    assert_eq!(app.mail.audience_size(&audience).unwrap().active, 2);

    assert!(save(named("tanpa syarat")).is_err());
    assert!(save(Segment { list: Some(list), ..named(" ") }).is_err());
    assert!(save(Segment { list: Some(list), ..named("TAG") }).is_err());
    assert!(save(Segment { contacted: quiet, days: 0, ..named("x") }).is_err());

    // Segmen tanpa daftarnya akan melebar ke semua kontak, jadi ikut dihapus.
    app.mail.delete_list(list).unwrap();
    let left: Vec<_> =
        app.mail.contact_groups().unwrap().segments.into_iter().map(|s| s.name).collect();
    assert_eq!(left, ["baru", "lama", "status", "tag"]);
    assert_eq!(app.mail.audience_size(&audience).unwrap().active, 0);
    assert!(found(last).is_empty());
}

#[test]
fn a_sender_is_found_among_the_contacts() {
    let app = App::start();
    let id = app.mail.save_contact(&person("Tamu", "tamu@x.id")).unwrap();
    assert_eq!(app.mail.contact_by_email("Tamu@X.id").unwrap(), Some(id));
    assert_eq!(app.mail.contact_by_email("lain@x.id").unwrap(), None);
}

#[test]
fn merging_keeps_everything_and_never_revives_an_unsubscribe() {
    let app = App::start();
    let list = app.mail.save_list(None, "Klien").unwrap();
    let main = app
        .mail
        .save_contact(&ContactInput {
            company: "PT Maju".into(),
            tags: vec!["VIP".into()],
            notes: "Suka kopi".into(),
            ..person("Budi Santoso", "budi@maju.id")
        })
        .unwrap();
    let second = app
        .mail
        .save_contact(&ContactInput {
            company: "pt  maju".into(),
            title: "Manajer".into(),
            phone: "0812-3456-789".into(),
            tags: vec!["vip".into(), "MICE".into()],
            lists: vec![list],
            ..person("budi santoso", "budi.s@gmail.com")
        })
        .unwrap();
    let third = app
        .mail
        .save_contact(&ContactInput {
            phone: "+62 812 3456 789".into(),
            ..person("Kantor Depan", "depan@maju.id")
        })
        .unwrap();
    app.mail.save_contact(&person("Sari", "sari@maju.id")).unwrap();
    app.mail.unsubscribe("budi.s@gmail.com").unwrap();

    let found = app.mail.duplicates().unwrap();
    let shown: Vec<_> = found
        .iter()
        .map(|d| (d.reason, d.sure, d.contacts.iter().map(|c| c.id).collect::<Vec<_>>()))
        .collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert_eq!((shown[0].0, shown[0].1), ("name", true));
    assert_eq!((shown[1].0, shown[1].1), ("phone", false), "bisa saja telepon kantor");

    assert!(app.mail.merge_contacts(main, &[main]).is_err());
    app.mail.merge_contacts(main, &[second]).unwrap();
    let kept = app.mail.contact(main).unwrap();
    assert_eq!((kept.name.as_str(), kept.company.as_str()), ("Budi Santoso", "PT Maju"));
    assert_eq!((kept.title.as_str(), kept.phone.as_str()), ("Manajer", "0812-3456-789"));
    assert_eq!(kept.notes, "Suka kopi\nAlamat lain: budi.s@gmail.com");
    assert_eq!((kept.tags.len(), kept.lists.len()), (2, 1));
    assert_eq!(kept.status, Status::Unsubscribed);
    assert!(app.mail.contact(second).is_err());
    // Alamat yang hilang dari kontak tetap terlarang jika diimpor lagi.
    let again = app.mail.save_contact(&person("", "budi.s@gmail.com")).unwrap();
    assert_eq!(app.mail.contact(again).unwrap().status, Status::Unsubscribed);
    assert!(app.mail.contact(third).is_ok());
}
