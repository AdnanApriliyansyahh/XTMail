//! Draf, balasan, dan Kotak Keluar (TL-1 sampai TL-6).

use std::{collections::HashMap, fs, path::Path, sync::Arc, time::Duration};

use chrono::{Datelike, Local, TimeZone, Timelike};
use lettre::{
    Message,
    message::{
        Attachment, Mailbox, MultiPart, SinglePart,
        header::{ContentType, Header, HeaderName, HeaderValue},
    },
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::{
    Error, Language, Result, accounts, attachments, blocks, campaigns, html, lang, oauth,
    parse::{self, Address},
    reminders,
    service::{Event, Inner},
    settings,
    smtp::{self, SendError},
    store::{self, Flags, NewMessage, Role, now},
    t, view,
};

/// Batas umum penyedia, dihitung sebelum base64.
const MAX_ATTACHMENTS: u64 = 18 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Compose {
    New,
    Reply,
    ReplyAll,
    Forward,
    /// Melanjutkan draf yang ada di folder Draf server.
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Text,
    /// HTML dari editor berformat.
    Rich,
    /// HTML yang ditulis pengguna. Disimpan apa adanya, dibersihkan saat dikirim.
    Code,
}

impl Format {
    fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Rich => "rich",
            Self::Code => "code",
        }
    }

    fn from_db(value: &str) -> Self {
        match value {
            "rich" => Self::Rich,
            "code" => Self::Code,
            _ => Self::Text,
        }
    }
}

/// Hasil mengubah isi ke format lain.
#[derive(Debug, Clone, Serialize)]
pub struct Converted {
    pub content: String,
    /// Yang dibuang karena tidak aman atau tidak didukung email.
    pub removed: Vec<&'static str>,
}

/// Mengubah isi antarformat. Tempelan dari luar juga lewat sini, sebagai Code ke Rich.
pub fn convert(content: &str, from: Format, to: Format) -> Converted {
    let mut removed = Vec::new();
    let content = match (from, to) {
        (Format::Text, Format::Text) => content.to_owned(),
        (Format::Text, _) => html::text_to_html(content),
        (_, Format::Text) => html::to_text(content),
        (_, Format::Code) => content.to_owned(),
        (_, Format::Rich) => {
            removed = html::removed(content);
            html::outgoing(content, false, |id| Some(format!("cid:{id}")))
        }
    };
    Converted { content, removed }
}

pub fn render_blocks(design: &str) -> Result<String> {
    Ok(blocks::render(&blocks::parse(design)?))
}

/// Pemeriksaan sebelum pratinjau.
#[derive(Debug, Clone, Serialize)]
pub struct DraftCheck {
    pub removed: Vec<&'static str>,
    pub remote: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    pub id: i64,
    pub account_id: i64,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    /// Hanya dipakai untuk format teks. Selain itu dibuat dari `html`.
    pub body: String,
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub html: String,
    /// Rancangan editor blok. Jika diisi, `html` dibuat darinya dan formatnya `Code`.
    #[serde(default)]
    pub blocks: String,
    /// Ingatkan jika belum dibalas setelah sekian hari. 0 berarti tidak.
    #[serde(default)]
    pub remind_days: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub id: i64,
    pub account_id: i64,
    pub status: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub format: Format,
    pub html: String,
    pub blocks: String,
    pub remind_days: i64,
    pub error: Option<String>,
    pub send_at: Option<i64>,
    pub updated_at: i64,
    pub attachments: Vec<DraftFile>,
    pub images: Vec<DraftImage>,
}

/// Gambar di dalam isi, dirujuk `html` sebagai `cid:<cid>`.
#[derive(Debug, Clone, Serialize)]
pub struct DraftImage {
    pub id: i64,
    pub cid: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DraftFile {
    pub id: i64,
    pub filename: String,
    pub size: i64,
}

const COLUMNS: &str = "id, account_id, status, to_list, cc_list, bcc_list, subject, body, error, \
     send_at, updated_at, format, html, remind_days, blocks";

fn from_row(r: &Row) -> rusqlite::Result<Draft> {
    Ok(Draft {
        id: r.get(0)?,
        account_id: r.get(1)?,
        status: r.get(2)?,
        to: r.get(3)?,
        cc: r.get(4)?,
        bcc: r.get(5)?,
        subject: r.get(6)?,
        body: r.get(7)?,
        error: r.get(8)?,
        send_at: r.get(9)?,
        updated_at: r.get(10)?,
        format: Format::from_db(&r.get::<_, String>(11)?),
        html: r.get(12)?,
        remind_days: r.get(13)?,
        blocks: r.get(14)?,
        attachments: Vec::new(),
        images: Vec::new(),
    })
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Draft> {
    let sql = format!("SELECT {COLUMNS} FROM outbox WHERE id = ?1 AND status <> 'sent'");
    let mut draft = conn.query_row(&sql, [id], from_row).optional()?.ok_or(Error::NotFound)?;
    draft.attachments = files(conn, id)?;
    draft.images = images(conn, id)?;
    Ok(draft)
}

fn images(conn: &Connection, id: i64) -> Result<Vec<DraftImage>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, content_id FROM outbox_attachments
         WHERE outbox_id = ?1 AND content_id IS NOT NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([id], |r| Ok(DraftImage { id: r.get(0)?, cid: r.get(1)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn files(conn: &Connection, id: i64) -> Result<Vec<DraftFile>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, filename, length(content) FROM outbox_attachments
         WHERE outbox_id = ?1 AND content_id IS NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(DraftFile { id: r.get(0)?, filename: r.get(1)?, size: r.get(2)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Draf lokal, atau isi Kotak Keluar.
pub(crate) fn list(conn: &Connection, drafts: bool, account: Option<i64>) -> Result<Vec<Draft>> {
    let status = if drafts { "= 'draft'" } else { "NOT IN ('draft', 'sent')" };
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM outbox WHERE kind = 'mail' AND status {status}
             AND (?1 IS NULL OR account_id = ?1)
         ORDER BY updated_at DESC, id DESC"
    ))?;
    let mut list = stmt.query_map([account], from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    for draft in &mut list {
        draft.attachments = files(conn, draft.id)?;
    }
    Ok(list)
}

// ---------------------------------------------------------------- menyusun

pub(crate) async fn compose(
    inner: &Inner,
    kind: Compose,
    message: Option<i64>,
    account: Option<i64>,
) -> Result<Draft> {
    let id = {
        let db = inner.db();
        let tx = db.conn().unchecked_transaction()?;
        let id = match (kind, message) {
            (Compose::New, _) => {
                let account = match account {
                    Some(id) => accounts::get(&tx, id)?,
                    None => accounts::list(&tx)?
                        .into_iter()
                        .next()
                        .ok_or_else(|| Error::invalid(t!("Tambahkan akun lebih dulu.")))?,
                };
                create(
                    &tx,
                    account.id,
                    &Prefill {
                        body: signature(&account),
                        format: Format::Rich,
                        html: signature_html(&account),
                        ..Prefill::default()
                    },
                )?
            }
            (_, Some(message)) => from_message(&tx, kind, message)?,
            _ => return Err(Error::NotFound),
        };
        tx.commit()?;
        id
    };
    if let (Compose::Reply | Compose::ReplyAll, Some(message)) = (kind, message) {
        // Gambar kutipan yang belum pernah diunduh dilewati, supaya membalas tidak menunggu.
        inner.db().conn().execute(
            "INSERT INTO outbox_attachments (outbox_id, filename, mime, content, content_id)
             SELECT ?1, filename, mime, content, content_id FROM attachments
             WHERE message_id = ?2 AND inline AND content IS NOT NULL ORDER BY id",
            [id, message],
        )?;
    }
    if let (Compose::Forward | Compose::Edit, Some(message)) = (kind, message)
        && let Err(e) = copy_attachments(inner, message, id).await
    {
        // Jangan meneruskan email yang diam-diam kehilangan lampirannya.
        delete(inner.db().conn(), id)?;
        return Err(e);
    }
    get(inner.db().conn(), id)
}

#[derive(Default)]
struct Prefill {
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    body: String,
    format: Format,
    html: String,
    refs: String,
    source_draft: Option<i64>,
}

fn create(conn: &Connection, account: i64, p: &Prefill) -> Result<i64> {
    conn.execute(
        "INSERT INTO outbox (account_id, to_list, cc_list, bcc_list, subject, body, refs,
             source_draft, updated_at, format, html)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            account,
            p.to,
            p.cc,
            p.bcc,
            p.subject,
            p.body,
            p.refs,
            p.source_draft,
            now(),
            p.format.as_str(),
            p.html
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn signature(account: &accounts::Account) -> String {
    match account.signature.is_empty() {
        true => String::new(),
        false => format!("\n\n-- \n{}", account.signature),
    }
}

/// Kelasnya dipakai editor untuk mengganti tanda tangan saat akun pengirim diganti.
fn signature_html(account: &accounts::Account) -> String {
    match account.signature.is_empty() {
        true => String::new(),
        false => format!(
            "<br><br><div class=\"tanda-tangan\">-- <br>{}</div>",
            html::text_to_html(&account.signature)
        ),
    }
}

fn from_message(conn: &Connection, kind: Compose, id: i64) -> Result<i64> {
    let head = conn
        .query_row(
            &format!(
                "SELECT {} FROM messages m JOIN folders f ON f.id = m.folder_id WHERE m.id = ?1",
                view::HEAD
            ),
            [id],
            view::head,
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    type Source = (String, String, Option<String>, String, Option<String>, bool);
    let (reply_to, refs, message_id, text, source, allowed): Source = conn.query_row(
        "SELECT m.reply_to, m.refs, m.message_id, b.text, b.html, m.images_allowed FROM messages m
             JOIN bodies b ON b.message_id = m.id WHERE m.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;
    let quoted = source.as_ref().map(|s| html::quote(s, allowed));
    // Balasan selalu memakai akun yang menerima email ini (TL-2).
    let account = accounts::get(conn, head.account_id)?;
    if kind == Compose::Edit {
        let bcc: String =
            conn.query_row("SELECT bcc_list FROM messages WHERE id = ?1", [id], |r| r.get(0))?;
        let prefill = Prefill {
            to: join(&head.to),
            cc: join(&head.cc),
            bcc: join(&view::addresses(&bcc)),
            subject: head.subject,
            body: text,
            format: if quoted.is_some() { Format::Rich } else { Format::Text },
            html: quoted.unwrap_or_default(),
            refs,
            source_draft: Some(id),
        };
        return create(conn, account.id, &prefill);
    }

    let from = display(&head.from);
    let when = long_date(head.date);
    let sign = signature(&account);
    let sign_html = signature_html(&account);
    let quoted = quoted.unwrap_or_else(|| html::text_to_html(text.trim_end()));
    let refs = refs.split(' ').map(str::to_owned).chain(message_id).filter(|r| !r.is_empty());
    let refs = refs.collect::<Vec<_>>().join(" ");
    let prefill = if kind == Compose::Forward {
        Prefill {
            subject: prefixed("Fwd: ", &["fwd:", "fw:", "trs:"], &head.subject),
            body: format!(
                "{sign}\n\n{}\n\n{text}",
                forwarded(&from, &when, &head.subject, &join(&head.to)).join("\n")
            ),
            format: Format::Rich,
            html: format!(
                "{sign_html}<br><br><div>{}</div><br><div>{quoted}</div>",
                forwarded(&from, &when, &head.subject, &join(&head.to))
                    .map(|line| html::escape(&line))
                    .join("<br>"),
            ),
            ..Prefill::default()
        }
    } else {
        let own: Vec<String> =
            accounts::list(conn)?.into_iter().map(|a| a.email.to_lowercase()).collect();
        let is_own = |a: &Address| own.contains(&a.addr.to_lowercase());
        let mut to: Vec<Address> = view::addresses(&reply_to);
        if is_own(&head.from) {
            // Membalas email sendiri berarti melanjutkan ke penerima semula.
            to.clone_from(&head.to);
        } else if to.is_empty() {
            to.push(head.from.clone());
        }
        let mut cc = Vec::new();
        if kind == Compose::ReplyAll {
            for address in head.to.iter().chain(&head.cc) {
                let known = |list: &[Address]| {
                    list.iter().any(|a| a.addr.eq_ignore_ascii_case(&address.addr))
                };
                if !is_own(address) && !known(&to) && !known(&cc) {
                    cc.push(address.clone());
                }
            }
        }
        let quote: String = text.trim_end().lines().map(|l| format!("> {l}\n")).collect();
        Prefill {
            to: join(&to),
            cc: join(&cc),
            subject: prefixed("Re: ", &["re:", "bls:"], &head.subject),
            body: format!("{sign}\n\n{}\n{quote}", wrote(&when, &from)),
            format: Format::Rich,
            html: format!(
                "{sign_html}<br><br><div>{}</div>\
                 <blockquote style=\"margin:0 0 0 8px;padding-left:12px;\
                 border-left:2px solid #999999\">{quoted}</blockquote>",
                html::escape(&wrote(&when, &from)),
            ),
            refs,
            ..Prefill::default()
        }
    };
    create(conn, account.id, &prefill)
}

fn prefixed(prefix: &str, known: &[&str], subject: &str) -> String {
    let lower = subject.to_lowercase();
    match known.iter().any(|k| lower.starts_with(k)) {
        true => subject.to_owned(),
        false => format!("{prefix}{subject}"),
    }
}

fn wrote(when: &str, from: &str) -> String {
    t!("Pada {when}, {from} menulis:", when, from)
}

/// Kepala kutipan pada email yang diteruskan.
fn forwarded(from: &str, when: &str, subject: &str, to: &str) -> [String; 5] {
    [
        format!("---------- {} ----------", t!("Email diteruskan")),
        format!("{}: {from}", t!("Dari")),
        format!("{}: {when}", t!("Tanggal")),
        format!("{}: {subject}", t!("Subjek")),
        format!("{}: {to}", t!("Kepada")),
    ]
}

fn long_date(timestamp: i64) -> String {
    let months = [
        t!("Januari"),
        t!("Februari"),
        t!("Maret"),
        t!("April"),
        t!("Mei"),
        t!("Juni"),
        t!("Juli"),
        t!("Agustus"),
        t!("September"),
        t!("Oktober"),
        t!("November"),
        t!("Desember"),
    ];
    let Some(d) = Local.timestamp_opt(timestamp, 0).single() else { return String::new() };
    let month = months[d.month0() as usize];
    let separator = if lang::current() == Language::English { ':' } else { '.' };
    format!("{} {month} {} {:02}{separator}{:02}", d.day(), d.year(), d.hour(), d.minute())
}

fn display(address: &Address) -> String {
    match address.name.is_empty() {
        true => address.addr.clone(),
        false => format!("{} <{}>", address.name, address.addr),
    }
}

/// Daftar alamat yang bisa dibaca lagi oleh `parse_list`. Alamat rusak dilewati.
fn join(list: &[Address]) -> String {
    list.iter()
        .filter_map(|a| {
            let name = (!a.name.is_empty()).then(|| a.name.clone());
            Some(Mailbox::new(name, a.addr.parse().ok()?).to_string())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_list(text: &str) -> Result<Vec<Mailbox>> {
    let mut entries = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        if !quoted && matches!(c, ',' | ';' | '\n') {
            entries.push(String::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        entries.last_mut().expect("selalu ada satu").push(c);
    }
    entries
        .iter()
        .map(|e| e.trim())
        .filter(|e| !e.is_empty())
        .map(|entry| {
            let bad = || Error::invalid(t!("Alamat \"{entry}\" tidak valid.", entry));
            let (name, address) = match entry.strip_suffix('>').and_then(|e| e.rsplit_once('<')) {
                Some((name, address)) => (name.trim(), address.trim()),
                None => ("", entry),
            };
            let name = match name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) {
                Some(inner) => inner.replace("\\\"", "\"").replace("\\\\", "\\"),
                None => name.to_owned(),
            };
            let name = parse::clean_line(&name);
            Ok(Mailbox::new(
                (!name.is_empty()).then_some(name),
                address.parse().map_err(|_| bad())?,
            ))
        })
        .collect()
}

async fn copy_attachments(inner: &Inner, message: i64, draft: i64) -> Result<()> {
    let ids: Vec<(i64, Option<String>)> = {
        let db = inner.db();
        let mut stmt = db.conn().prepare_cached(
            "SELECT id, iif(inline, content_id, NULL) FROM attachments WHERE message_id = ?1
             ORDER BY id",
        )?;
        stmt.query_map([message], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (id, cid) in ids {
        let file = attachments::load(inner, id).await?;
        let cid = cid.as_deref();
        attach(inner.db().conn(), draft, &file.filename, &file.mime, &file.content, cid)?;
    }
    Ok(())
}

fn attach(
    conn: &Connection,
    id: i64,
    filename: &str,
    mime: &str,
    content: &[u8],
    cid: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO outbox_attachments (outbox_id, filename, mime, content, content_id)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, filename, mime, content, cid],
    )?;
    Ok(())
}

/// Memastikan masih bisa ditambah `size` byte.
fn room_for(conn: &Connection, id: i64, size: u64) -> Result<()> {
    editable(conn, id)?;
    let used: i64 = conn.query_row(
        "SELECT coalesce(sum(length(content)), 0) FROM outbox_attachments WHERE outbox_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    if size + used as u64 > MAX_ATTACHMENTS {
        return Err(Error::invalid(t!(
            "Total lampiran dan gambar melebihi 18 MB, batas aman sebagian besar penyedia."
        )));
    }
    Ok(())
}

pub(crate) fn attach_image_file(conn: &Connection, id: i64, path: &Path) -> Result<DraftImage> {
    room_for(conn, id, fs::metadata(path)?.len())?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    attach_image(conn, id, &name, &fs::read(path)?)
}

/// Jenis gambar dikenali dari isinya, bukan dari nama atau pengakuan pengirimnya.
pub(crate) fn attach_image(
    conn: &Connection,
    id: i64,
    name: &str,
    content: &[u8],
) -> Result<DraftImage> {
    room_for(conn, id, content.len() as u64)?;
    let (mime, extension) = match content {
        [0x89, b'P', b'N', b'G', ..] => ("image/png", "png"),
        [0xff, 0xd8, 0xff, ..] => ("image/jpeg", "jpg"),
        [b'G', b'I', b'F', b'8', ..] => ("image/gif", "gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ("image/webp", "webp"),
        _ => {
            return Err(Error::invalid(t!("Pakai gambar PNG, JPG, GIF, atau WebP.")));
        }
    };
    let name = if name.is_empty() { format!("gambar.{extension}") } else { name.to_owned() };
    let cid = new_message_id("gambar@gambar")?;
    attach(conn, id, &name, mime, content, Some(&cid))?;
    Ok(DraftImage { id: conn.last_insert_rowid(), cid })
}

pub(crate) fn image(conn: &Connection, id: i64) -> Result<(String, Vec<u8>)> {
    conn.query_row(
        "SELECT mime, content FROM outbox_attachments WHERE id = ?1 AND content_id IS NOT NULL",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
    )
    .optional()?
    .filter(|(mime, _)| html::is_safe_image(mime))
    .ok_or(Error::NotFound)
}

pub(crate) fn attach_file(conn: &Connection, id: i64, path: &Path) -> Result<()> {
    room_for(conn, id, fs::metadata(path)?.len())?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    attach(conn, id, &name, mime_for(&name), &fs::read(path)?, None)
}

fn mime_for(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

pub(crate) fn detach(conn: &Connection, id: i64, file: i64) -> Result<()> {
    editable(conn, id)?;
    conn.execute("DELETE FROM outbox_attachments WHERE id = ?1 AND outbox_id = ?2", [file, id])?;
    Ok(())
}

fn status(conn: &Connection, id: i64) -> Result<String> {
    conn.query_row("SELECT status FROM outbox WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(Error::NotFound)
}

fn editable(conn: &Connection, id: i64) -> Result<()> {
    let sent: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM campaigns k LEFT JOIN campaigns p ON p.id = k.parent_id
             WHERE k.content_id = ?1 AND coalesce(p.status, k.status) <> 'draft')",
        [id],
        |r| r.get(0),
    )?;
    if sent {
        return Err(Error::invalid(t!(
            "Kampanye ini sudah dijadwalkan atau dikirim, jadi isinya tidak bisa diubah."
        )));
    }
    match status(conn, id)?.as_str() {
        "draft" | "failed" | "uncertain" => Ok(()),
        _ => Err(Error::invalid(t!("Email ini sudah mulai dikirim, jadi tidak bisa diubah."))),
    }
}

/// Dipanggil berkali-kali selama mengetik. Email gagal yang diubah kembali menjadi draf.
pub(crate) fn save(conn: &Connection, d: &DraftInput) -> Result<()> {
    editable(conn, d.id)?;
    accounts::get(conn, d.account_id)?;
    let design = (!d.blocks.is_empty()).then(|| blocks::parse(&d.blocks)).transpose()?;
    let format = if design.is_some() { Format::Code } else { d.format };
    let (body, html) = match format {
        Format::Code if let Some(design) = &design => {
            let html = blocks::render(design);
            (html::to_text(&html), html)
        }
        Format::Text => (d.body.clone(), String::new()),
        Format::Rich => {
            let html = convert(&d.html, Format::Rich, Format::Rich).content;
            (html::to_text(&html), html)
        }
        Format::Code => (html::to_text(&d.html), d.html.clone()),
    };
    conn.execute(
        "UPDATE outbox SET account_id = ?2, to_list = ?3, cc_list = ?4, bcc_list = ?5, subject = ?6,
             body = ?7, status = 'draft', error = NULL, message_id = NULL, raw = NULL, updated_at = ?8,
             format = ?9, html = ?10, remind_days = ?11, blocks = ?12
         WHERE id = ?1",
        params![
            d.id,
            d.account_id,
            d.to,
            d.cc,
            d.bcc,
            d.subject,
            body,
            now(),
            format.as_str(),
            html,
            d.remind_days.clamp(0, reminders::MAX_DAYS),
            d.blocks
        ],
    )?;
    Ok(())
}

/// Isi kampanye hanya dikirim dan dihapus lewat kampanyenya.
fn ordinary(conn: &Connection, id: i64) -> Result<()> {
    let kind: Option<String> =
        conn.query_row("SELECT kind FROM outbox WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    kind.filter(|k| k == "mail").map(drop).ok_or(Error::NotFound)
}

pub(crate) fn delete(conn: &Connection, id: i64) -> Result<()> {
    ordinary(conn, id)?;
    if status(conn, id)? != "queued" {
        editable(conn, id)?;
    }
    conn.execute("DELETE FROM outbox WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- mengirim

struct Built {
    message: Message,
    id: String,
}

/// Cara berhenti langganan pada email kampanye. Tanpa server sendiri, permintaannya
/// berupa email ke pengirim dengan kode acak milik penerima di subjeknya.
pub(crate) struct Unsubscribe {
    pub sender: String,
    pub email: String,
    pub subject: String,
}

impl Unsubscribe {
    fn link(&self) -> String {
        format!("mailto:{}?subject={}", self.email, self.subject.replace(' ', "%20"))
    }

    /// Nama tidak ditulis dua kali jika akunnya belum diberi nama.
    fn from(&self) -> String {
        match self.sender.trim() {
            name if name.is_empty() || name == self.email => self.email.clone(),
            name => format!("{name} ({})", self.email),
        }
    }

    fn html(&self) -> String {
        format!(
            "<div style=\"margin-top:32px;padding-top:12px;border-top:1px solid #d2cfc6;\
             font-family:Arial,sans-serif;font-size:12px;line-height:1.5;color:#5f615b\">\
             {}<br><a href=\"{}\" style=\"color:#5f615b\">{}</a></div>",
            html::escape(&t!("Email ini dikirim oleh {sender}.", sender = self.from())),
            html::escape(&self.link()),
            t!("Berhenti berlangganan"),
        )
    }

    fn text(&self) -> String {
        format!(
            "\n\n--\n{}\n{}\n{}\n",
            t!("Email ini dikirim oleh {sender}.", sender = self.from()),
            t!(
                "Untuk berhenti berlangganan, kirim email ke {email} dengan subjek:",
                email = self.email
            ),
            self.subject
        )
    }
}

#[derive(Clone)]
struct ListUnsubscribe(String);

impl Header for ListUnsubscribe {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str("List-Unsubscribe")
    }

    fn parse(value: &str) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(value.to_owned()))
    }

    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), self.0.clone())
    }
}

/// Halaman HTML draf. `address` menerima gambar dan mengembalikan alamatnya.
fn page(
    draft: &Draft,
    unsubscribe: Option<&Unsubscribe>,
    address: fn(&DraftImage) -> String,
) -> String {
    let known: HashMap<String, String> =
        draft.images.iter().map(|i| (i.cid.to_lowercase(), address(i))).collect();
    let find = move |cid: &str| known.get(&cid.to_lowercase()).cloned();
    let mut body = html::outgoing(&draft.html, true, find);
    body.push_str(&unsubscribe.map(Unsubscribe::html).unwrap_or_default());
    html::page(&body, draft.format == Format::Rich)
}

fn image_address(image: &DraftImage) -> String {
    format!("{}/draft-image/{}", html::ORIGIN, image.id)
}

/// Pratinjau email kampanye yang sudah berisi data satu penerima.
pub(crate) fn preview_of(
    draft: &Draft,
    unsubscribe: &Unsubscribe,
    allow_remote: bool,
) -> html::Document {
    if draft.format == Format::Text {
        let text = format!("{}{}", draft.body, unsubscribe.text());
        return html::document(&html::from_text(&text), true, false);
    }
    html::preview(&page(draft, Some(unsubscribe), image_address), allow_remote)
}

pub(crate) fn preview(conn: &Connection, id: i64, allow_remote: bool) -> Result<html::Document> {
    let page = page(&get(conn, id)?, None, image_address);
    Ok(html::preview(&page, allow_remote))
}

pub(crate) fn check(conn: &Connection, id: i64) -> Result<DraftCheck> {
    let html = get(conn, id)?.html;
    Ok(DraftCheck { removed: html::removed(&html), remote: html::has_remote_image(&html) })
}

fn build(conn: &Connection, id: i64) -> Result<Built> {
    let draft = get(conn, id)?;
    let account = accounts::get(conn, draft.account_id)?;
    let (refs, saved_id): (String, Option<String>) =
        conn.query_row("SELECT refs, message_id FROM outbox WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let message_id = match saved_id {
        // Percobaan ulang memakai ID yang sama, supaya penerima bisa mengenali duplikat.
        Some(id) => id,
        None => new_message_id(&account.email)?,
    };
    let message = assemble(conn, &draft, &account, &message_id, &refs, None)?;
    Ok(Built { message, id: message_id })
}

pub(crate) fn assemble(
    conn: &Connection,
    draft: &Draft,
    account: &accounts::Account,
    message_id: &str,
    refs: &str,
    unsubscribe: Option<&Unsubscribe>,
) -> Result<Message> {
    let page = page(draft, unsubscribe, |i| format!("cid:{}", i.cid));
    let sender =
        account.email.parse().map_err(|_| Error::invalid(t!("Alamat pengirim tidak valid.")))?;
    let mut builder = Message::builder()
        .from(Mailbox::new(Some(account.name.clone()), sender))
        .date_now()
        .message_id(Some(format!("<{message_id}>")))
        .subject(parse::clean_line(&draft.subject));
    if let Some(unsubscribe) = unsubscribe {
        builder = builder.header(ListUnsubscribe(format!("<{}>", unsubscribe.link())));
    }
    let mut recipients = 0;
    for mailbox in parse_list(&draft.to)? {
        recipients += 1;
        builder = builder.to(mailbox);
    }
    for mailbox in parse_list(&draft.cc)? {
        recipients += 1;
        builder = builder.cc(mailbox);
    }
    for mailbox in parse_list(&draft.bcc)? {
        recipients += 1;
        builder = builder.bcc(mailbox);
    }
    if recipients == 0 {
        return Err(Error::invalid(t!("Isi minimal satu penerima.")));
    }
    if let Some(last) = refs.split(' ').rfind(|r| !r.is_empty()) {
        let all: Vec<String> = refs.split(' ').map(|r| format!("<{r}>")).collect();
        builder = builder.in_reply_to(format!("<{last}>")).references(all.join(" "));
    }
    let broken = |_| Error::invalid(t!("Email ini tidak bisa disusun."));
    // Gambar yang sudah dihapus dari isi tidak ikut terkirim.
    let (mut files, mut images) = (Vec::new(), Vec::new());
    let mut stmt = conn.prepare_cached(
        "SELECT filename, mime, content, content_id FROM outbox_attachments WHERE outbox_id = ?1
         ORDER BY id",
    )?;
    let mut rows = stmt.query([draft.id])?;
    while let Some(row) = rows.next()? {
        let mime = ContentType::parse(&row.get::<_, String>(1)?).unwrap_or_else(|_| {
            ContentType::parse("application/octet-stream").expect("jenis bawaan valid")
        });
        let (name, cid): (String, Option<String>) = (row.get(0)?, row.get(3)?);
        match cid {
            None => files.push(Attachment::new(name).body(row.get::<_, Vec<u8>>(2)?, mime)),
            Some(cid) if draft.format != Format::Text && page.contains(&format!("cid:{cid}")) => {
                let image = Attachment::new_inline_with_name(cid, name);
                images.push(image.body(row.get::<_, Vec<u8>>(2)?, mime));
            }
            Some(_) => {}
        }
    }
    let footer = unsubscribe.map(Unsubscribe::text).unwrap_or_default();
    let text = SinglePart::plain(format!("{}{footer}", draft.body));
    if draft.format == Format::Text {
        match files.is_empty() {
            true => builder.singlepart(text),
            false => builder.multipart(
                files.into_iter().fold(MultiPart::mixed().singlepart(text), MultiPart::singlepart),
            ),
        }
    } else {
        // Versi teks selalu ikut, dan ditaruh lebih dulu (RFC 2046).
        let parts = MultiPart::alternative().singlepart(text);
        let html = SinglePart::html(page);
        let body = match images.is_empty() {
            true => parts.singlepart(html),
            false => parts.multipart(
                images
                    .into_iter()
                    .fold(MultiPart::related().singlepart(html), MultiPart::singlepart),
            ),
        };
        match files.is_empty() {
            true => builder.multipart(body),
            false => builder.multipart(
                files.into_iter().fold(MultiPart::mixed().multipart(body), MultiPart::singlepart),
            ),
        }
    }
    .map_err(broken)
}

fn new_message_id(email: &str) -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Random)?;
    let random: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let domain = email.rsplit_once('@').map_or("localhost", |(_, d)| d);
    Ok(format!("{random}@{domain}"))
}

/// Memasukkan ke antrean, untuk sekarang atau untuk waktu `at` (TL-10). Mengembalikan waktu
/// kirim; sebelum itu masih bisa diurungkan.
pub(crate) fn queue(conn: &Connection, id: i64, at: Option<i64>) -> Result<i64> {
    ordinary(conn, id)?;
    editable(conn, id)?;
    // Kesalahan isian harus terlihat sekarang, bukan setelah jendela tulis ditutup.
    build(conn, id)?;
    let soonest = now() + i64::from(settings::get(conn)?.undo_seconds);
    if at.is_some_and(|at| at <= now()) {
        return Err(Error::invalid(t!("Waktu yang dipilih sudah lewat.")));
    }
    if at.is_some_and(|at| at > now() + 366 * 86_400) {
        return Err(Error::invalid(t!("Jadwal kirim paling lama satu tahun dari sekarang.")));
    }
    let send_at = at.unwrap_or(soonest).max(soonest);
    conn.execute(
        "UPDATE outbox SET status = 'queued', error = NULL, send_at = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, send_at, now()],
    )?;
    Ok(send_at)
}

pub(crate) fn undo(conn: &Connection, id: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE outbox SET status = 'draft', send_at = NULL WHERE id = ?1 AND status = 'queued'",
        [id],
    )?;
    match changed {
        0 => Err(Error::invalid(t!("Email sudah terlanjur dikirim."))),
        _ => Ok(()),
    }
}

/// Email yang sedang dikirim saat aplikasi mati tidak pernah dikirim ulang otomatis.
pub(crate) fn recover(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET status = 'uncertain', error = 'Aplikasi tertutup saat email ini \
         sedang dikirim. Periksa folder Terkirim sebelum mengirim ulang.' WHERE status = 'sending'",
        [],
    )?;
    Ok(())
}

pub(crate) async fn run(inner: Arc<Inner>, wake: Arc<Notify>) {
    loop {
        let next: rusqlite::Result<Option<(i64, i64)>> = inner
            .db()
            .conn()
            .query_row(
                "SELECT id, send_at FROM outbox WHERE status = 'queued' ORDER BY send_at, id LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional();
        let wait = match next {
            Ok(Some((id, at))) if at <= now() => {
                if let Err(e) = send(&inner, id).await {
                    let _ = fail(inner.db().conn(), id, "failed", &e.to_string());
                }
                inner.emit(Event::Mail);
                continue;
            }
            // Jadwal yang masih lama cukup diperiksa sesekali. Jam komputer bisa berubah.
            Ok(Some((_, at))) => Duration::from_secs((at - now()).clamp(1, 30) as u64),
            _ => Duration::from_secs(3600),
        };
        let _ = tokio::time::timeout(wait, wake.notified()).await;
    }
}

fn fail(conn: &Connection, id: i64, status: &str, error: &str) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET status = ?2, error = ?3, updated_at = ?4
         WHERE id = ?1 AND status IN ('queued', 'sending')",
        params![id, status, error, now()],
    )?;
    Ok(())
}

async fn send(inner: &Inner, id: i64) -> Result<()> {
    let (account, envelope, raw) = {
        let db = inner.db();
        let conn = db.conn();
        let built = build(conn, id)?;
        let raw = built.message.formatted();
        // Harus tersimpan sebelum SMTP dipanggil.
        let claimed = conn.execute(
            "UPDATE outbox SET status = 'sending', message_id = ?2, raw = ?3
             WHERE id = ?1 AND status = 'queued'",
            params![id, built.id, raw],
        )?;
        if claimed == 0 {
            return Ok(());
        }
        let account: i64 =
            conn.query_row("SELECT account_id FROM outbox WHERE id = ?1", [id], |r| r.get(0))?;
        (account, built.message.envelope().clone(), raw)
    };
    inner.emit(Event::Mail);

    let open = |login| async move { smtp::login(&login).await };
    let mut smtp = match oauth::connect(inner, account, open).await {
        Ok((_, smtp)) => smtp,
        Err(e) => {
            if matches!(&e, Error::Net(e) if e.needs_login()) {
                accounts::set_state(inner.db().conn(), account, "auth", Some(&e.to_string()))?;
                inner.emit(Event::Accounts);
            }
            return Err(e);
        }
    };
    match smtp.send(&envelope, &raw).await {
        Ok(()) => {
            {
                let db = inner.db();
                // Email biasa ikut mengurangi batas harian kampanye (PRD bagian 5 nomor 6).
                let recorded = finish(db.conn(), id, account, &raw)
                    .and_then(|()| campaigns::log_sends(db.conn(), account, envelope.to().len()));
                if let Err(e) = recorded {
                    // Emailnya sudah diterima server, jadi tidak boleh ditawarkan sebagai gagal.
                    let text = t!(
                        "Email sudah terkirim, tetapi tidak bisa dicatat di komputer ini. {e} \
                         Jangan dikirim ulang.",
                        e
                    );
                    return fail(db.conn(), id, "uncertain", &text);
                }
            }
            inner.wake_account(account);
            smtp.quit().await;
            Ok(())
        }
        Err(SendError::Refused(e)) => Err(e.into()),
        Err(SendError::Unknown(e)) => {
            let text = t!(
                "{e} Email mungkin sudah terkirim. Periksa folder Terkirim sebelum mengirim ulang.",
                e
            );
            fail(inner.db().conn(), id, "uncertain", &text)
        }
    }
}

/// Terkirim: tampil di folder Terkirim saat itu juga, sebelum salinan di server ada.
fn finish(conn: &Connection, id: i64, account: i64, raw: &[u8]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    if let Some(folder) = store::folder_id(&tx, account, Role::Sent)? {
        let message = NewMessage {
            uid: None,
            flags: Flags { seen: true, flagged: false },
            received: Some(now()),
            headers: parse::headers(raw),
            body: parse::whole(raw),
            report: None,
        };
        store::insert(&tx, account, folder, &message)?;
    }
    let (source, message_id, remind): (Option<i64>, String, i64) = tx.query_row(
        "SELECT source_draft, message_id, remind_days FROM outbox WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if remind > 0 {
        reminders::add(&tx, account, &message_id, remind)?;
    }
    tx.execute("DELETE FROM outbox_attachments WHERE outbox_id = ?1", [id])?;
    tx.execute("UPDATE outbox SET status = 'sent', error = NULL WHERE id = ?1", [id])?;
    tx.commit()?;
    if let Some(source) = source {
        // Gagal menghapus draf lama tidak membuat email yang terkirim menjadi gagal.
        let _ = store::delete(conn, &[source], &Default::default());
    }
    Ok(())
}

/// Email terkirim yang belum dipastikan ada di folder Terkirim server (TL-5).
pub(crate) struct SentCopy {
    pub id: i64,
    pub message_id: String,
    pub raw: Vec<u8>,
}

pub(crate) fn next_copy(conn: &Connection, account: i64) -> Result<Option<SentCopy>> {
    Ok(conn
        .query_row(
            "SELECT id, message_id, raw FROM outbox WHERE account_id = ?1 AND status = 'sent'
             ORDER BY id LIMIT 1",
            [account],
            |r| Ok(SentCopy { id: r.get(0)?, message_id: r.get(1)?, raw: r.get(2)? }),
        )
        .optional()?)
}

pub(crate) fn copied(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM outbox WHERE id = ?1 AND status = 'sent'", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_lists_accept_common_forms() {
        let list = parse_list("a@x.id; \"Budi, S.E.\" <b@x.id>,\n Hotel Satu <c@x.id>, ").unwrap();
        let show: Vec<_> = list.iter().map(|m| (m.name.as_deref(), m.email.to_string())).collect();
        assert_eq!(show[0], (None, "a@x.id".into()));
        assert_eq!(show[1], (Some("Budi, S.E."), "b@x.id".into()));
        assert_eq!(show[2], (Some("Hotel Satu"), "c@x.id".into()));
        for bad in ["bukan alamat", "a@x.id b@x.id", "Budi <b@x.id", "a@x.id sisa"] {
            assert!(parse_list(bad).is_err(), "{bad}");
        }
        let hostile = Address { name: "A\" <x@y.id>, \"B".into(), addr: "b@x.id".into() };
        assert_eq!(parse_list(&join(&[hostile])).unwrap().len(), 1);
    }

    #[test]
    fn subjects_are_prefixed_once() {
        assert_eq!(prefixed("Re: ", &["re:"], "Harga"), "Re: Harga");
        assert_eq!(prefixed("Re: ", &["re:"], "RE: Harga"), "RE: Harga");
    }
}
