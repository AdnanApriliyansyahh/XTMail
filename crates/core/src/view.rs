//! Data untuk tampilan membaca email dan daftar email.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    html::{self, Document},
    parse::Address,
    reminders,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHead {
    pub id: i64,
    pub account_id: i64,
    pub role: String,
    pub subject: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub date: i64,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachments: bool,
    pub snippet: String,
}

pub(crate) const HEAD: &str = "m.id, m.account_id, f.role, m.subject, m.from_name, m.from_addr, \
     m.to_list, m.cc_list, m.date, m.seen, m.flagged, m.has_attachments, m.snippet";

pub(crate) fn addresses(json: &str) -> Vec<Address> {
    serde_json::from_str(json).unwrap_or_default()
}

pub(crate) fn head(r: &Row) -> rusqlite::Result<MessageHead> {
    Ok(MessageHead {
        id: r.get(0)?,
        account_id: r.get(1)?,
        role: r.get(2)?,
        subject: r.get(3)?,
        from: Address { name: r.get(4)?, addr: r.get(5)? },
        to: addresses(&r.get::<_, String>(6)?),
        cc: addresses(&r.get::<_, String>(7)?),
        date: r.get(8)?,
        seen: r.get(9)?,
        flagged: r.get(10)?,
        has_attachments: r.get(11)?,
        snippet: r.get(12)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Inbox,
    Sent,
    Drafts,
    Junk,
    Trash,
    Starred,
    Archive,
    /// Folder lain di server, sesuai `ListQuery::folder`.
    Folder,
    /// Email terkirim yang belum dibalas sampai waktu pengingatnya.
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    All,
    Unread,
    Attachments,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListQuery {
    pub place: Place,
    /// `None` berarti semua akun.
    pub account: Option<i64>,
    #[serde(default)]
    pub folder: Option<i64>,
    pub filter: Filter,
    #[serde(default)]
    pub search: String,
    pub limit: u32,
}

/// Satu percakapan di daftar. `latest` adalah email terbarunya.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadRow {
    pub latest: MessageHead,
    pub ids: Vec<i64>,
    /// Jumlah email yang berbeda. `ids` bisa memuat salinannya di folder lain.
    pub count: i64,
    pub unread: i64,
    pub flagged: bool,
    pub attachments: bool,
}

/// Draf server yang sedang dilanjutkan tampil sebagai draf lokalnya, bukan dua kali.
const CONTINUED: &str = "AND m.id NOT IN (SELECT source_draft FROM outbox \
     WHERE source_draft IS NOT NULL AND status <> 'sent')";

/// Tiap kata harus cocok dengan awal sebuah kata pada pengirim, subjek, atau isi.
fn fts_query(search: &str) -> String {
    search
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn threads(conn: &Connection, q: &ListQuery) -> Result<Vec<ThreadRow>> {
    let search = fts_query(&q.search);
    if search.is_empty() && !q.search.trim().is_empty() {
        return Ok(Vec::new());
    }
    let everywhere = "role NOT IN ('junk', 'trash')";
    // Pencarian menjangkau semua folder, kecuali Spam dan Sampah yang harus dibuka dulu.
    let roles = match q.place {
        Place::Junk => "role = 'junk'",
        Place::Trash => "role = 'trash'",
        Place::Starred => everywhere,
        _ if !search.is_empty() => everywhere,
        Place::Inbox => "role = 'inbox'",
        Place::Sent | Place::Waiting => "role = 'sent'",
        Place::Drafts => "role = 'drafts'",
        Place::Archive => "role = 'archive'",
        Place::Folder => "role = 'other'",
    };
    // Tanpa folder yang dipilih, tidak ada yang cocok.
    let folder = (q.place == Place::Folder && search.is_empty()).then(|| q.folder.unwrap_or(0));
    let waiting = format!("AND {}", reminders::condition());
    let only = match q.place {
        Place::Starred => "AND m.flagged",
        Place::Drafts => CONTINUED,
        Place::Waiting if search.is_empty() => &waiting,
        _ => "",
    };
    let matching = match search.is_empty() {
        true => "AND ?2 = ''",
        false => "AND m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?2)",
    };
    let having = match q.filter {
        Filter::All => "",
        Filter::Unread => "HAVING sum(NOT m.seen) > 0",
        Filter::Attachments => "HAVING sum(m.has_attachments) > 0",
    };
    // Dengan satu-satunya max(), SQLite mengambil m.id dari baris yang paling baru.
    let mut stmt = conn.prepare_cached(&format!(
        "WITH page AS (
             SELECT m.id AS id, max(m.date) AS date, sum(NOT m.seen) AS unread,
                 sum(m.flagged) AS flagged, sum(m.has_attachments) AS files,
                 group_concat(m.id) AS ids
             FROM messages m
             WHERE m.folder_id IN (SELECT id FROM folders
                 WHERE {roles} AND (?1 IS NULL OR account_id = ?1)
                     AND (?4 IS NULL OR id = ?4)) {only} {matching}
             GROUP BY m.thread_id {having} ORDER BY 2 DESC, 1 DESC LIMIT ?3)
         SELECT {HEAD}, p.unread, p.flagged > 0, p.files > 0, p.ids
         FROM page p JOIN messages m ON m.id = p.id JOIN folders f ON f.id = m.folder_id
         ORDER BY p.date DESC, p.id DESC"
    ))?;
    let rows = stmt.query_map(params![q.account, search, q.limit, folder], |r| {
        let ids: Vec<i64> =
            r.get::<_, String>(16)?.split(',').filter_map(|n| n.parse().ok()).collect();
        Ok(ThreadRow {
            latest: head(r)?,
            unread: r.get(13)?,
            flagged: r.get(14)?,
            attachments: r.get(15)?,
            count: ids.len() as i64,
            ids,
        })
    })?;
    let mut rows: Vec<ThreadRow> = rows.collect::<rusqlite::Result<_>>()?;
    let mut distinct = conn.prepare_cached(
        "SELECT count(DISTINCT coalesce(m.message_id, m.id)) FROM json_each(?1) j
         JOIN messages m ON m.id = j.value",
    )?;
    for row in rows.iter_mut().filter(|r| r.ids.len() > 1) {
        let ids = serde_json::to_string(&row.ids).expect("angka selalu bisa ditulis");
        row.count = distinct.query_row([ids], |r| r.get(0))?;
    }
    Ok(rows)
}

/// Folder lain di server, untuk panel kiri dan tujuan pemindahan.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolderInfo {
    pub id: i64,
    pub account: i64,
    pub name: String,
    pub unread: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Counts {
    /// Email belum dibaca di inbox tiap akun.
    pub inbox: HashMap<i64, i64>,
    pub junk: i64,
    pub drafts: i64,
    pub outbox: i64,
    /// Bagian dari `outbox` yang gagal dan menunggu keputusan pengguna.
    pub failed: i64,
    /// Email terkirim yang belum dibalas dan sudah waktunya diingatkan.
    pub waiting: i64,
    /// Semua akun, urut nama.
    pub folders: Vec<FolderInfo>,
}

pub(crate) fn counts(conn: &Connection, account: Option<i64>) -> Result<Counts> {
    let mut counts = Counts::default();
    let mut stmt = conn.prepare_cached(
        "SELECT f.account_id, f.role, (SELECT count(*) FROM messages m
             WHERE m.folder_id = f.id AND m.seen = 0), f.id, f.name
         FROM folders f WHERE f.role IN ('inbox', 'junk', 'other')
         ORDER BY f.name COLLATE NOCASE, f.id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let (id, role, unread): (i64, String, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        if role == "inbox" {
            counts.inbox.insert(id, unread);
        } else if role == "other" {
            let (folder, name) = (row.get(3)?, row.get(4)?);
            counts.folders.push(FolderInfo { id: folder, account: id, name, unread });
        } else if account.is_none_or(|a| a == id) {
            counts.junk += unread;
        }
    }
    (counts.drafts, counts.outbox, counts.failed) = conn
        .prepare_cached(
            "SELECT count(*) FILTER (WHERE status = 'draft'),
                 count(*) FILTER (WHERE status NOT IN ('draft', 'sent')),
                 count(*) FILTER (WHERE status IN ('failed', 'uncertain'))
             FROM outbox WHERE kind = 'mail' AND (?1 IS NULL OR account_id = ?1)",
        )?
        .query_row([account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    counts.drafts += conn
        .prepare_cached(&format!(
            "SELECT count(*) FROM messages m JOIN folders f ON f.id = m.folder_id
             WHERE f.role = 'drafts' AND (?1 IS NULL OR f.account_id = ?1) {CONTINUED}"
        ))?
        .query_row([account], |r| r.get::<_, i64>(0))?;
    counts.waiting = reminders::count(conn, account)?;
    Ok(counts)
}

/// Semua email dalam percakapan yang sama, dari yang paling lama. Email di Spam dan
/// Sampah hanya ikut jika percakapan dibuka dari sana. Email yang ada di beberapa folder
/// tampil sekali: yang dibuka, atau yang sefolder dengannya.
pub(crate) fn conversation(conn: &Connection, id: i64) -> Result<Vec<MessageHead>> {
    let mut stmt = conn.prepare_cached(&format!(
        "WITH start AS (SELECT m.thread_id, m.folder_id, f.role IN ('junk', 'trash') AS apart
             FROM messages m JOIN folders f ON f.id = m.folder_id WHERE m.id = ?1)
         SELECT {HEAD}, row_number() OVER (PARTITION BY coalesce(m.message_id, m.id)
             ORDER BY m.id <> ?1, m.folder_id <> s.folder_id, m.id) AS copy
         FROM start s JOIN messages m ON m.thread_id = s.thread_id
         JOIN folders f ON f.id = m.folder_id
         WHERE iif(s.apart, m.folder_id = s.folder_id, f.role NOT IN ('junk', 'trash'))
         ORDER BY m.date, m.id"
    ))?;
    let mut rows = stmt.query([id])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>("copy")? == 1 {
            found.push(head(row)?);
        }
    }
    Ok(found)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteImages {
    None,
    Blocked,
    Shown,
}

#[derive(Debug, Clone, Serialize)]
pub struct AttachmentInfo {
    pub id: i64,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub dangerous: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessageDetail {
    pub images: RemoteImages,
    pub attachments: Vec<AttachmentInfo>,
    /// Waktu pengingat, jika email terkirim ini belum dibalas.
    pub reminder: Option<i64>,
}

struct Body {
    html: String,
    plain: bool,
    blocked: bool,
    allowed: bool,
}

fn body(conn: &Connection, id: i64) -> Result<Body> {
    let (text, source, allowed): (String, Option<String>, bool) = conn
        .query_row(
            "SELECT b.text, b.html, m.images_allowed FROM bodies b JOIN messages m ON m.id = b.message_id
             WHERE m.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    let Some(source) = source else {
        return Ok(Body { html: html::from_text(&text), plain: true, blocked: false, allowed });
    };
    let mut stmt = conn.prepare_cached(
        "SELECT lower(content_id), id FROM attachments WHERE message_id = ?1 AND inline",
    )?;
    let images: HashMap<String, i64> =
        stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let cleaned = html::clean(&source, images, allowed);
    Ok(Body { html: cleaned.html, plain: false, blocked: cleaned.blocked, allowed })
}

pub(crate) fn document(conn: &Connection, id: i64) -> Result<Document> {
    let body = body(conn, id)?;
    Ok(html::document(&body.html, body.plain, body.allowed))
}

pub(crate) fn detail(conn: &Connection, id: i64) -> Result<MessageDetail> {
    let body = body(conn, id)?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, filename, mime, size FROM attachments WHERE message_id = ?1 AND NOT inline
         ORDER BY id",
    )?;
    let rows = stmt.query_map([id], |r| {
        let filename: String = r.get(1)?;
        Ok(AttachmentInfo {
            id: r.get(0)?,
            dangerous: is_dangerous(&filename),
            filename,
            mime: r.get(2)?,
            size: r.get(3)?,
        })
    })?;
    let images = match (body.blocked, body.allowed) {
        (true, _) => RemoteImages::Blocked,
        (false, true) => RemoteImages::Shown,
        (false, false) => RemoteImages::None,
    };
    Ok(MessageDetail {
        images,
        attachments: rows.collect::<rusqlite::Result<_>>()?,
        reminder: reminders::of(conn, id)?,
    })
}

pub(crate) fn allow_images(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE messages SET images_allowed = 1 WHERE id = ?1", params![id])?;
    Ok(())
}

pub(crate) fn attachment_name(conn: &Connection, id: i64) -> Result<String> {
    conn.query_row("SELECT filename FROM attachments WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(Error::NotFound)
}

/// File yang bisa menjalankan program di Windows atau Linux, termasuk dokumen bermakro (IN-8).
pub(crate) fn is_dangerous(filename: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "ade",
        "adp",
        "appimage",
        "appinstaller",
        "application",
        "appref-ms",
        "appx",
        "appxbundle",
        "bat",
        "chm",
        "cmd",
        "com",
        "cpl",
        "csh",
        "deb",
        "desktop",
        "dll",
        "docm",
        "dotm",
        "exe",
        "gadget",
        "hta",
        "htm",
        "html",
        "img",
        "inf",
        "ins",
        "iso",
        "jar",
        "js",
        "jse",
        "ksh",
        "library-ms",
        "lnk",
        "msc",
        "msi",
        "msix",
        "msixbundle",
        "msp",
        "mst",
        "one",
        "pif",
        "potm",
        "ppam",
        "ppsm",
        "pptm",
        "ps1",
        "ps1xml",
        "psc1",
        "psd1",
        "psm1",
        "py",
        "pyw",
        "rdp",
        "reg",
        "rpm",
        "run",
        "scf",
        "scr",
        "sct",
        "search-ms",
        "settingcontent-ms",
        "sh",
        "shb",
        "shs",
        "sldm",
        "svg",
        "sys",
        "url",
        "vb",
        "vbe",
        "vbs",
        "vhd",
        "vhdx",
        "wsc",
        "wsf",
        "wsh",
        "xlam",
        "xll",
        "xlsm",
        "xltm",
    ];
    filename
        .rsplit_once('.')
        .is_some_and(|(_, ext)| EXTENSIONS.contains(&ext.trim().to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{
        Database,
        key::DbKey,
        parse::{Body, Headers},
        store::{self, Flags, Found, NewMessage, Role},
    };

    fn query(place: Place, search: &str) -> ListQuery {
        ListQuery {
            place,
            account: None,
            folder: None,
            filter: Filter::All,
            search: search.into(),
            limit: 100,
        }
    }

    /// Target PRD: daftar tampil di bawah 1 detik dengan 50.000 email.
    #[test]
    fn lists_stay_fast_with_fifty_thousand_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.db");
        let key = DbKey::generate().unwrap();
        let db = Database::open(&path, &key).unwrap();
        let conn = db.conn();
        for account in 1..=5 {
            conn.execute(
                "INSERT INTO accounts (id, email, name, username, password, imap_host, imap_port,
                     imap_security, smtp_host, smtp_port, smtp_security, color)
                 VALUES (?1, ?1 || '@x.id', '', '', '', '', 1, 'tls', '', 1, 'tls', 0)",
                [account],
            )
            .unwrap();
            let inbox = Found { role: Role::Inbox, path: "INBOX".into(), name: String::new() };
            store::set_folders(conn, account, &[inbox]).unwrap();
        }
        let tx = conn.unchecked_transaction().unwrap();
        let filler = "Dengan hormat, berikut penawaran kamar dan ruang rapat kami. ".repeat(20);
        for n in 0..50_000i64 {
            let account = n % 5 + 1;
            let folder = store::folder_id(&tx, account, Role::Inbox).unwrap().unwrap();
            let message = NewMessage {
                report: None,
                uid: Some(n as u32 + 1),
                flags: Flags { seen: n % 10 != 0, flagged: n % 100 == 0 },
                received: Some(1_700_000_000 + n),
                headers: Headers {
                    message_id: Some(format!("m{n}@x")),
                    refs: if n % 3 == 0 && n > 15 {
                        vec![format!("m{}@x", n - 15)]
                    } else {
                        vec![]
                    },
                    subject: format!("Surat nomor{n}"),
                    from: Some(Address { name: "Klien".into(), addr: format!("k{n}@x.id") }),
                    ..Headers::default()
                },
                body: Body { text: format!("{filler} kode{n}"), ..Body::default() },
            };
            store::insert(&tx, account, folder, &message).unwrap();
        }
        tx.commit().unwrap();
        drop(db);

        // Dibuka ulang, supaya tidak dibantu data yang masih ada di memori.
        let db = Database::open(&path, &key).unwrap();
        let timed = |name: &str, work: &dyn Fn() -> usize| {
            let start = Instant::now();
            let rows = work();
            let took = start.elapsed();
            println!("{name}: {rows} baris, {took:?}");
            assert!(took.as_millis() < 1000, "{name}: {took:?}");
            rows
        };
        let run = |q: ListQuery| threads(db.conn(), &q).unwrap().len();
        assert_eq!(timed("semua inbox", &|| run(query(Place::Inbox, ""))), 100);
        let unread = ListQuery { filter: Filter::Unread, ..query(Place::Inbox, "") };
        assert_eq!(timed("belum dibaca", &|| run(unread.clone())), 100);
        assert_eq!(timed("cari satu", &|| run(query(Place::Inbox, "kode4321"))), 11);
        assert_eq!(timed("cari kata umum", &|| run(query(Place::Inbox, "penawaran"))), 100);
        timed("hitungan", &|| counts(db.conn(), None).unwrap().inbox.len());
    }

    #[test]
    fn search_text_cannot_break_the_query() {
        assert_eq!(fts_query("  budi  \"harga\" "), "\"budi\"* \"\"\"harga\"\"\"*");
        assert_eq!(fts_query("* - ( \""), "");
    }
}
