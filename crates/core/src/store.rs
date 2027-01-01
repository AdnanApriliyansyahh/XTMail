//! Penyimpanan email lokal dan antrean perubahan untuk server.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    parse::{Body, Headers},
    t,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Inbox,
    Sent,
    Drafts,
    Junk,
    Trash,
    Archive,
    /// Folder lain di server. Satu akun bisa punya banyak, jadi disebut lewat id-nya.
    #[serde(skip)]
    Other,
}

impl Role {
    /// Hanya ada satu di tiap akun.
    pub(crate) const SPECIAL: [Self; 6] =
        [Self::Inbox, Self::Sent, Self::Drafts, Self::Junk, Self::Trash, Self::Archive];

    /// Arsip dan folder lain bisa sangat besar, jadi disinkronkan setelah folder harian.
    pub(crate) fn is_daily(self) -> bool {
        !matches!(self, Self::Archive | Self::Other)
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Sent => "sent",
            Self::Drafts => "drafts",
            Self::Junk => "junk",
            Self::Trash => "trash",
            Self::Archive => "archive",
            Self::Other => "other",
        }
    }

    fn from_str(name: &str) -> Self {
        Self::SPECIAL.into_iter().find(|r| r.as_str() == name).unwrap_or(Self::Other)
    }
}

/// Tujuan pemindahan email.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Role(Role),
    Folder(i64),
}

impl From<Role> for Target {
    fn from(role: Role) -> Self {
        Self::Role(role)
    }
}

/// Folder yang ditemukan di server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub role: Role,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Folder {
    pub id: i64,
    pub role: Role,
    pub path: String,
    pub uid_validity: Option<u32>,
    pub uid_next: Option<u32>,
    pub highest_modseq: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Flags {
    pub seen: bool,
    pub flagged: bool,
}

pub(crate) struct NewMessage {
    pub uid: Option<u32>,
    pub flags: Flags,
    pub received: Option<i64>,
    pub headers: Headers,
    pub body: Body,
    /// Email utuh, hanya diunduh untuk laporan gagal kirim.
    pub report: Option<Vec<u8>>,
}

/// Nama folder yang dibuatkan di server jika akunnya belum punya.
pub(crate) fn path_to_create(role: Role) -> Option<&'static str> {
    match role {
        Role::Archive => Some("Archive"),
        Role::Trash => Some("Trash"),
        _ => None,
    }
}

// ---------------------------------------------------------------- folder

/// Menyamakan folder lokal dengan server. Folder yang hilang dihapus beserta isinya.
pub(crate) fn set_folders(conn: &Connection, account: i64, found: &[Found]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let mut kept = HashSet::new();
    for Found { role, path, name } in found {
        // Folder biasa yang baru ditandai server, misalnya sebagai arsip, tidak perlu
        // diunduh ulang.
        let id: Option<i64> = tx
            .prepare_cached(
                "SELECT id FROM folders WHERE account_id = ?1
                     AND (role = ?2 AND role <> 'other' OR role = 'other' AND path = ?3)
                 ORDER BY role = 'other' LIMIT 1",
            )?
            .query_row(params![account, role.as_str(), path], |r| r.get(0))
            .optional()?;
        kept.insert(match id {
            Some(id) => {
                tx.prepare_cached(
                    "UPDATE folders SET role = ?2, name = ?4, path = ?3,
                         uid_validity = iif(path = ?3, uid_validity, NULL) WHERE id = ?1",
                )?
                .execute(params![id, role.as_str(), path, name])?;
                id
            }
            None => {
                tx.prepare_cached(
                    "INSERT INTO folders (account_id, role, path, name) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![account, role.as_str(), path, name])?;
                tx.last_insert_rowid()
            }
        });
    }
    for gone in folders(&tx, account)?.iter().filter(|f| !kept.contains(&f.id)) {
        // Yang belum sempat dipindah ke sana kembali ke folder asalnya, bukan ikut terhapus.
        tx.execute(
            "UPDATE messages SET folder_id = o.folder_id, uid = o.uid FROM pending_ops o
             WHERE o.message_row = messages.id AND o.kind = 'move' AND o.value = ?1",
            [gone.id],
        )?;
        tx.execute("DELETE FROM pending_ops WHERE kind = 'move' AND value = ?1", [gone.id])?;
        tx.execute("DELETE FROM folders WHERE id = ?1", [gone.id])?;
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn folders(conn: &Connection, account: i64) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, role, path, uid_validity, uid_next, highest_modseq FROM folders
         WHERE account_id = ?1
         ORDER BY CASE role WHEN 'inbox' THEN 0 WHEN 'sent' THEN 1 WHEN 'drafts' THEN 2
                  WHEN 'junk' THEN 3 WHEN 'trash' THEN 4 WHEN 'archive' THEN 5 ELSE 6 END, name",
    )?;
    let rows = stmt.query_map([account], |r| {
        Ok(Folder {
            id: r.get(0)?,
            role: Role::from_str(&r.get::<_, String>(1)?),
            path: r.get(2)?,
            uid_validity: r.get(3)?,
            uid_next: r.get(4)?,
            highest_modseq: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Arsip atau Sampah yang menunggu email dari sini, jadi harus ada di server.
pub(crate) fn awaited(conn: &Connection, account: i64) -> Result<Vec<Role>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT f.role FROM pending_ops o JOIN folders f ON f.id = o.value
         WHERE o.kind = 'move' AND f.account_id = ?1 AND f.role IN ('archive', 'trash')",
    )?;
    let roles = stmt.query_map([account], |r| Ok(Role::from_str(&r.get::<_, String>(0)?)))?;
    Ok(roles.collect::<rusqlite::Result<_>>()?)
}

/// Folder tujuan di akun tertentu. Akun tanpa Arsip atau Sampah dibuatkan: di sini langsung,
/// di server saat pemindahannya dikirim.
fn target_folder(conn: &Connection, account: i64, target: Target) -> Result<i64> {
    match target {
        Target::Role(role) => match (folder_id(conn, account, role)?, path_to_create(role)) {
            (Some(id), _) => Ok(id),
            (None, Some(path)) => {
                conn.execute(
                    "INSERT INTO folders (account_id, role, path) VALUES (?1, ?2, ?3)",
                    params![account, role.as_str(), path],
                )?;
                Ok(conn.last_insert_rowid())
            }
            (None, None) => Err(Error::invalid(t!("Akun ini tidak punya folder tujuan tersebut."))),
        },
        Target::Folder(id) => conn
            .prepare_cached("SELECT id FROM folders WHERE id = ?1 AND account_id = ?2")?
            .query_row([id, account], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::invalid(t!("Folder tujuan itu bukan milik akun email ini."))),
    }
}

pub(crate) fn folder_id(conn: &Connection, account: i64, role: Role) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM folders WHERE account_id = ?1 AND role = ?2")?
        .query_row(params![account, role.as_str()], |r| r.get(0))
        .optional()?)
}

/// UIDVALIDITY berubah berarti semua UID lama tidak berlaku lagi.
pub(crate) fn reset_folder(
    conn: &Connection,
    folder: i64,
    uid_validity: Option<u32>,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM pending_ops WHERE folder_id = ?1", [folder])?;
    tx.execute("DELETE FROM messages WHERE folder_id = ?1 AND uid IS NOT NULL", [folder])?;
    tx.execute(
        "UPDATE folders SET uid_validity = ?2, uid_next = NULL, highest_modseq = NULL WHERE id = ?1",
        params![folder, uid_validity],
    )?;
    tx.commit()?;
    Ok(())
}

/// Folder sudah lengkap sampai posisi ini. Baris tanpa UID yang tidak ditemukan
/// di server dan tidak menunggu apa pun berarti sudah tidak ada.
pub(crate) fn finish_folder(
    conn: &Connection,
    folder: i64,
    uid_next: Option<u32>,
    modseq: Option<i64>,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM messages WHERE folder_id = ?1 AND uid IS NULL
             AND NOT EXISTS (SELECT 1 FROM pending_ops o
                 WHERE o.message_row = messages.id AND o.kind = 'move')
             AND NOT EXISTS (SELECT 1 FROM outbox o
                 WHERE o.status = 'sent' AND o.message_id = messages.message_id)",
        [folder],
    )?;
    tx.execute(
        "UPDATE folders SET uid_next = ?2, highest_modseq = ?3 WHERE id = ?1",
        params![folder, uid_next, modseq],
    )?;
    tx.commit()?;
    Ok(())
}

/// Memaksa folder diperiksa penuh pada sinkronisasi berikutnya.
pub(crate) fn forget_position(conn: &Connection, folder: i64) -> Result<()> {
    conn.execute("UPDATE folders SET highest_modseq = NULL WHERE id = ?1", [folder])?;
    Ok(())
}

pub(crate) fn count_placed(conn: &Connection, folder: i64) -> Result<u32> {
    Ok(conn.query_row(
        "SELECT count(*) FROM messages WHERE folder_id = ?1 AND uid IS NOT NULL",
        [folder],
        |r| r.get(0),
    )?)
}

/// Menyamakan bendera dan email yang terhapus, lalu mengembalikan UID yang belum
/// dimiliki, dari yang terbaru.
pub(crate) fn reconcile(
    conn: &Connection,
    folder: i64,
    server: &HashMap<u32, Flags>,
) -> Result<Vec<u32>> {
    let tx = conn.unchecked_transaction()?;
    let mut have = HashSet::new();
    {
        let mut stmt = tx.prepare_cached(
            "SELECT id, uid, seen, flagged FROM messages WHERE folder_id = ?1 AND uid IS NOT NULL",
        )?;
        let mut rows = stmt.query([folder])?;
        while let Some(row) = rows.next()? {
            let (id, uid): (i64, u32) = (row.get(0)?, row.get(1)?);
            let local = Flags { seen: row.get(2)?, flagged: row.get(3)? };
            match server.get(&uid) {
                None => {
                    tx.prepare_cached("DELETE FROM messages WHERE id = ?1")?.execute([id])?;
                }
                Some(flags) => {
                    have.insert(uid);
                    if *flags != local {
                        apply_flags(&tx, id, *flags)?;
                    }
                }
            }
        }
        // Sedang dipindah atau dihapus dari sini: jangan diunduh lagi.
        let mut stmt = tx.prepare_cached(
            "SELECT uid FROM pending_ops
             WHERE folder_id = ?1 AND uid IS NOT NULL AND kind IN ('move', 'delete')",
        )?;
        for uid in stmt.query_map([folder], |r| r.get(0))? {
            have.insert(uid?);
        }
    }
    tx.commit()?;
    let mut missing: Vec<u32> = server.keys().filter(|uid| !have.contains(uid)).copied().collect();
    missing.sort_unstable_by(|a, b| b.cmp(a));
    Ok(missing)
}

/// Perubahan lokal yang belum terkirim lebih baru daripada keadaan di server.
fn apply_flags(conn: &Connection, id: i64, flags: Flags) -> Result<()> {
    conn.prepare_cached(
        "UPDATE messages SET
             seen = iif(EXISTS (SELECT 1 FROM pending_ops
                 WHERE message_row = ?1 AND kind = 'seen'), seen, ?2),
             flagged = iif(EXISTS (SELECT 1 FROM pending_ops
                 WHERE message_row = ?1 AND kind = 'flagged'), flagged, ?3)
         WHERE id = ?1",
    )?
    .execute(params![id, flags.seen, flags.flagged])?;
    Ok(())
}

// ---------------------------------------------------------------- email

/// Memasangkan email yang dipindah atau dikirim dari sini dengan UID barunya di server.
pub(crate) fn adopt(
    conn: &Connection,
    folder: i64,
    uid: u32,
    message_id: &str,
    flags: Flags,
) -> Result<bool> {
    let row: Option<i64> = conn
        .prepare_cached(
            "SELECT id FROM messages WHERE folder_id = ?1 AND uid IS NULL AND message_id = ?2
                 AND NOT EXISTS (SELECT 1 FROM pending_ops o
                     WHERE o.message_row = messages.id AND o.kind = 'move')
             LIMIT 1",
        )?
        .query_row(params![folder, message_id], |r| r.get(0))
        .optional()?;
    let Some(row) = row else { return Ok(false) };
    conn.execute("UPDATE messages SET uid = ?2 WHERE id = ?1", params![row, uid])?;
    apply_flags(conn, row, flags)?;
    Ok(true)
}

pub(crate) fn insert(
    conn: &Connection,
    account: i64,
    folder: i64,
    message: &NewMessage,
) -> Result<i64> {
    let NewMessage { uid, flags, received, headers: h, body, .. } = message;
    let json = |list: &Vec<_>| serde_json::to_string(list).expect("alamat selalu bisa ditulis");
    let now = now();
    let date = h.date.filter(|d| (0..=now + 86_400).contains(d)).or(*received).unwrap_or(now);
    let from = h
        .from
        .clone()
        .unwrap_or(crate::parse::Address { name: String::new(), addr: String::new() });
    conn.prepare_cached(
        "INSERT INTO messages (account_id, folder_id, uid, thread_id, message_id, refs, subject,
             from_name, from_addr, to_list, cc_list, reply_to, date, seen, flagged,
             has_attachments, snippet, bcc_list)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
    )?
    .execute(params![
        account,
        folder,
        uid,
        h.message_id,
        h.refs.join(" "),
        h.subject,
        from.name,
        from.addr,
        json(&h.to),
        json(&h.cc),
        json(&h.reply_to),
        date,
        flags.seen,
        flags.flagged,
        body.attachments.iter().any(|a| !a.inline),
        body.snippet(),
        json(&h.bcc),
    ])?;
    let id = conn.last_insert_rowid();
    if folder_id(conn, account, Role::Sent)? == Some(folder) {
        for to in &h.to {
            crate::contacts::contacted(conn, &to.addr, date)?;
        }
    }
    let thread = thread_for(conn, account, id, h)?;
    conn.prepare_cached("UPDATE messages SET thread_id = ?2 WHERE id = ?1")?
        .execute([id, thread])?;
    conn.prepare_cached("INSERT INTO bodies (message_id, text, html) VALUES (?1, ?2, ?3)")?
        .execute(params![id, body.text, body.html])?;
    conn.prepare_cached(
        "INSERT INTO messages_fts (rowid, sender, subject, body) VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![id, format!("{} {}", from.name, from.addr), h.subject, body.text])?;
    for a in &body.attachments {
        conn.prepare_cached(
            "INSERT INTO attachments (message_id, part, filename, mime, size, content_id, inline,
                 content) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            id,
            a.part,
            a.filename,
            a.mime,
            a.size,
            a.content_id,
            a.inline,
            a.content
        ])?;
    }
    Ok(id)
}

/// Mencari percakapan lewat semua Message-ID yang disebut. Balasan bisa datang lebih
/// dulu daripada email asalnya, jadi beberapa percakapan bisa perlu digabung.
fn thread_for(conn: &Connection, account: i64, row: i64, headers: &Headers) -> Result<i64> {
    let ids: Vec<&String> = headers.refs.iter().chain(&headers.message_id).collect();
    let mut threads: Vec<i64> = Vec::new();
    for id in &ids {
        let found: Option<i64> = conn
            .prepare_cached("SELECT thread_id FROM thread_refs WHERE account_id = ?1 AND ref = ?2")?
            .query_row(params![account, id], |r| r.get(0))
            .optional()?;
        threads.extend(found.filter(|t| !threads.contains(t)));
    }
    let thread = threads.first().copied().unwrap_or(row);
    for other in threads.iter().skip(1) {
        conn.prepare_cached("UPDATE messages SET thread_id = ?2 WHERE thread_id = ?1")?
            .execute([*other, thread])?;
        conn.prepare_cached("UPDATE thread_refs SET thread_id = ?2 WHERE thread_id = ?1")?
            .execute([*other, thread])?;
    }
    for id in ids {
        conn.prepare_cached("INSERT OR IGNORE INTO thread_refs VALUES (?1, ?2, ?3)")?
            .execute(params![account, id, thread])?;
    }
    Ok(thread)
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---------------------------------------------------------------- perubahan lokal

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flag {
    Seen,
    Flagged,
}

impl Flag {
    fn column(self) -> &'static str {
        match self {
            Self::Seen => "seen",
            Self::Flagged => "flagged",
        }
    }
}

struct Place {
    account: i64,
    folder: i64,
    uid: Option<u32>,
}

fn place(conn: &Connection, id: i64) -> Result<Option<Place>> {
    Ok(conn
        .prepare_cached("SELECT account_id, folder_id, uid FROM messages WHERE id = ?1")?
        .query_row([id], |r| Ok(Place { account: r.get(0)?, folder: r.get(1)?, uid: r.get(2)? }))
        .optional()?)
}

/// Email yang sama bisa ada di beberapa folder, misalnya label Gmail.
fn with_copies(conn: &Connection, ids: &[i64]) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT ?1 UNION SELECT c.id FROM messages m JOIN messages c ON c.thread_id = m.thread_id
             AND c.message_id = m.message_id AND c.account_id = m.account_id WHERE m.id = ?1",
    )?;
    let mut all = Vec::new();
    for id in ids {
        for copy in stmt.query_map([id], |r| r.get(0))? {
            all.push(copy?);
        }
    }
    Ok(all)
}

/// Mengembalikan akun yang punya perubahan baru untuk dikirim.
pub(crate) fn set_flag(
    conn: &Connection,
    ids: &[i64],
    flag: Flag,
    value: bool,
) -> Result<HashSet<i64>> {
    let column = flag.column();
    let tx = conn.unchecked_transaction()?;
    let mut accounts = HashSet::new();
    for id in with_copies(&tx, ids)? {
        let Some(at) = place(&tx, id)? else { continue };
        let changed = tx.execute(
            &format!("UPDATE messages SET {column} = ?2 WHERE id = ?1 AND {column} <> ?2"),
            params![id, value],
        )?;
        if changed == 0 {
            continue;
        }
        tx.execute(
            "DELETE FROM pending_ops WHERE message_row = ?1 AND kind = ?2",
            params![id, column],
        )?;
        tx.execute(
            "INSERT INTO pending_ops (account_id, kind, message_row, folder_id, uid, value)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![at.account, column, id, at.folder, at.uid, value],
        )?;
        accounts.insert(at.account);
    }
    tx.commit()?;
    Ok(accounts)
}

/// Pemindahan yang belum dikirim untuk email ini, jika ada.
fn waiting_move(conn: &Connection, id: i64) -> Result<Option<(i64, i64, u32)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, folder_id, uid FROM pending_ops WHERE message_row = ?1 AND kind = 'move'",
        )?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?)
}

fn still_syncing() -> Error {
    Error::invalid(t!("Email ini masih disinkronkan. Coba lagi sebentar."))
}

/// Email yang baru dipindah, dan folder asalnya untuk mengurungkan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub id: i64,
    pub folder: i64,
}

/// Akun yang punya perubahan untuk dikirim, dan email yang bisa dikembalikan.
pub(crate) type Moves = (HashSet<i64>, Vec<Moved>);

/// `busy` adalah perubahan yang sedang dikirim ke server saat ini.
pub(crate) fn move_to(
    conn: &Connection,
    ids: &[i64],
    target: Target,
    busy: &HashSet<i64>,
) -> Result<Moves> {
    let tx = conn.unchecked_transaction()?;
    let (mut accounts, mut moved) = Moves::default();
    for &id in ids {
        let Some(at) = place(&tx, id)? else { continue };
        let target = target_folder(&tx, at.account, target)?;
        if target == at.folder {
            continue;
        }
        move_one(&tx, id, &at, target, busy)?;
        accounts.insert(at.account);
        moved.push(Moved { id, folder: at.folder });
    }
    tx.commit()?;
    Ok((accounts, moved))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Restored {
    /// Kembali ke folder asal. Isinya akun yang perlu mengirim perubahan ini.
    Done(i64),
    /// Pemindahannya sedang dikirim, atau letak barunya di server belum diketahui.
    Waiting,
    /// Emailnya sudah tidak ada di sini.
    Gone,
}

/// Mengembalikan satu email yang baru dipindah ke folder asalnya.
pub(crate) fn restore(conn: &Connection, item: Moved, busy: &HashSet<i64>) -> Result<Restored> {
    let tx = conn.unchecked_transaction()?;
    let Some(at) = place(&tx, item.id)? else { return Ok(Restored::Gone) };
    let known: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM folders WHERE id = ?1 AND account_id = ?2)",
        params![item.folder, at.account],
        |r| r.get(0),
    )?;
    if !known {
        return Ok(Restored::Gone);
    }
    if at.folder != item.folder {
        let sendable =
            at.uid.is_some() || waiting_move(&tx, item.id)?.is_some_and(|op| !busy.contains(&op.0));
        if !sendable {
            return Ok(Restored::Waiting);
        }
        move_one(&tx, item.id, &at, item.folder, busy)?;
        tx.commit()?;
    }
    Ok(Restored::Done(at.account))
}

fn move_one(
    conn: &Connection,
    id: i64,
    at: &Place,
    target: i64,
    busy: &HashSet<i64>,
) -> Result<()> {
    let mut uid = None;
    match (at.uid, waiting_move(conn, id)?) {
        (Some(source), _) => {
            conn.execute(
                "INSERT INTO pending_ops (account_id, kind, message_row, folder_id, uid, value)
                 VALUES (?1, 'move', ?2, ?3, ?4, ?5)",
                params![at.account, id, at.folder, source, target],
            )?;
        }
        (None, Some((op, _, _))) if busy.contains(&op) => return Err(still_syncing()),
        // Kembali ke tempat semula sebelum sempat dikirim: tidak ada yang perlu dipindah.
        (None, Some((op, origin, source))) if origin == target => {
            conn.execute("DELETE FROM pending_ops WHERE id = ?1", [op])?;
            uid = Some(source);
        }
        (None, Some((op, _, _))) => {
            conn.execute("UPDATE pending_ops SET value = ?2 WHERE id = ?1", [op, target])?;
        }
        (None, None) => return Err(still_syncing()),
    }
    conn.execute(
        "UPDATE messages SET folder_id = ?2, uid = ?3 WHERE id = ?1",
        params![id, target, uid],
    )?;
    Ok(())
}

/// Memindah ke Sampah. Email yang sudah di Sampah dihapus permanen.
pub(crate) fn delete(conn: &Connection, ids: &[i64], busy: &HashSet<i64>) -> Result<Moves> {
    let tx = conn.unchecked_transaction()?;
    let (mut accounts, mut moved) = Moves::default();
    for &id in ids {
        let Some(at) = place(&tx, id)? else { continue };
        accounts.insert(at.account);
        let trash = target_folder(&tx, at.account, Target::Role(Role::Trash))?;
        if trash == at.folder {
            delete_forever(&tx, id, &at, busy)?;
        } else {
            move_one(&tx, id, &at, trash, busy)?;
            moved.push(Moved { id, folder: at.folder });
        }
    }
    tx.commit()?;
    Ok((accounts, moved))
}

fn delete_forever(conn: &Connection, id: i64, at: &Place, busy: &HashSet<i64>) -> Result<()> {
    match (at.uid, waiting_move(conn, id)?) {
        (Some(uid), _) => {
            conn.execute(
                "INSERT INTO pending_ops (account_id, kind, message_row, folder_id, uid)
                 VALUES (?1, 'delete', ?2, ?3, ?4)",
                params![at.account, id, at.folder, uid],
            )?;
        }
        (None, Some((op, _, _))) if !busy.contains(&op) => {
            conn.execute("UPDATE pending_ops SET kind = 'delete' WHERE id = ?1", [op])?;
        }
        _ => return Err(still_syncing()),
    }
    conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- antrean ke server

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Flag(Flag, bool),
    Move { target: i64 },
    Delete,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Op {
    pub id: i64,
    pub folder: i64,
    pub uid: u32,
    pub change: Change,
}

/// Perubahan tertua yang sudah bisa dikirim.
pub(crate) fn next_op(conn: &Connection, account: i64) -> Result<Option<Op>> {
    // Bendera untuk email yang sudah tidak ada tidak berguna lagi.
    conn.prepare_cached(
        "DELETE FROM pending_ops WHERE account_id = ?1 AND uid IS NULL
             AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.id = message_row)",
    )?
    .execute([account])?;
    Ok(conn
        .prepare_cached(
            "SELECT o.id, o.kind, o.value, iif(o.uid IS NULL, m.folder_id, o.folder_id),
                 coalesce(o.uid, m.uid) AS place
             FROM pending_ops o LEFT JOIN messages m ON m.id = o.message_row
             WHERE o.account_id = ?1 AND place IS NOT NULL ORDER BY o.id LIMIT 1",
        )?
        .query_row([account], |r| {
            let value: i64 = r.get(2)?;
            let change = match r.get::<_, String>(1)?.as_str() {
                "seen" => Change::Flag(Flag::Seen, value != 0),
                "flagged" => Change::Flag(Flag::Flagged, value != 0),
                "move" => Change::Move { target: value },
                _ => Change::Delete,
            };
            Ok(Op { id: r.get(0)?, change, folder: r.get(3)?, uid: r.get(4)? })
        })
        .optional()?)
}

pub(crate) fn drop_op(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM pending_ops WHERE id = ?1", [id])?;
    Ok(())
}
