//! Kontak, daftar, tag, dan larangan kirim (KT-1 sampai KT-7).

use rusqlite::{Connection, OptionalExtension, Row, ToSql, named_params, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    parse::clean_line,
    segments::{self, Segment},
    store::now,
    t,
};

pub const PAGE_SIZE: u32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Active,
    Unsubscribed,
    Bounced,
}

impl Status {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Unsubscribed => "unsubscribed",
            Self::Bounced => "bounced",
        }
    }

    pub(crate) fn from_db(value: Option<&str>) -> Self {
        match value {
            Some("unsubscribed") => Self::Unsubscribed,
            Some("bounced") => Self::Bounced,
            _ => Self::Active,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Active => t!("Aktif"),
            Self::Unsubscribed => t!("Berhenti langganan"),
            Self::Bounced => "Bounce",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ContactInput {
    pub id: Option<i64>,
    pub name: String,
    pub email: String,
    pub company: String,
    pub title: String,
    pub phone: String,
    pub notes: String,
    pub consent: String,
    pub tags: Vec<String>,
    pub lists: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub company: String,
    pub title: String,
    pub phone: String,
    pub notes: String,
    pub consent: String,
    pub last_contacted: Option<i64>,
    pub status: Status,
    pub status_at: Option<i64>,
    pub tags: Vec<String>,
    pub lists: Vec<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ContactQuery {
    pub search: String,
    pub list: Option<i64>,
    pub tag: Option<String>,
    pub segment: Option<i64>,
    pub status: Option<Status>,
    /// Mulai dari 0.
    pub page: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPage {
    pub rows: Vec<Contact>,
    pub total: u32,
    pub page_size: u32,
}

#[derive(Debug, Serialize)]
pub struct ListRow {
    pub id: i64,
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Serialize)]
pub struct TagRow {
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Serialize)]
pub struct Groups {
    pub total: u32,
    pub lists: Vec<ListRow>,
    pub tags: Vec<TagRow>,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    /// `in`, `out`, atau `campaign`.
    pub kind: String,
    pub date: i64,
    pub title: String,
    /// Email atau kampanye yang bisa dibuka.
    pub id: i64,
}

/// Bentuk yang disimpan: huruf kecil, dan pasti bisa dipakai sebagai penerima.
pub(crate) fn valid_email(text: &str) -> Result<String> {
    let text = clean_line(text).to_lowercase();
    match text.parse::<lettre::Address>() {
        // Tanpa titik di domain hampir selalu salah ketik, bukan alamat sungguhan.
        Ok(a) if a.domain().contains('.') => Ok(text),
        _ if text.is_empty() => Err(Error::invalid(t!("Alamat email kosong."))),
        _ => Err(Error::invalid(t!("Alamat \"{text}\" tidak valid.", text))),
    }
}

pub(crate) fn clean_tag(text: &str) -> String {
    clean_line(text).chars().take(60).collect()
}

const COLUMNS: &str = "c.id, c.name, c.email, c.company, c.title, c.phone, c.notes, c.consent,
     c.last_contacted, s.reason, s.at,
     (SELECT json_group_array(tag) FROM contact_tags t WHERE t.contact_id = c.id),
     (SELECT json_group_array(list_id) FROM list_members l WHERE l.contact_id = c.id)";
const FROM: &str = "contacts c LEFT JOIN suppressions s ON s.email = c.email";

fn from_row(r: &Row) -> rusqlite::Result<Contact> {
    Ok(Contact {
        id: r.get(0)?,
        name: r.get(1)?,
        email: r.get(2)?,
        company: r.get(3)?,
        title: r.get(4)?,
        phone: r.get(5)?,
        notes: r.get(6)?,
        consent: r.get(7)?,
        last_contacted: r.get(8)?,
        status: Status::from_db(r.get::<_, Option<String>>(9)?.as_deref()),
        status_at: r.get(10)?,
        tags: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
        lists: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
    })
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Contact> {
    conn.prepare_cached(&format!("SELECT {COLUMNS} FROM {FROM} WHERE c.id = ?1"))?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound)
}

/// `{segment}` diisi oleh `select`.
const FILTER: &str = "(:segment IS NULL
         OR EXISTS (SELECT 1 FROM segments g WHERE g.id = :segment AND {segment}))
     AND (:search = '' OR c.name LIKE :search ESCAPE '\\'
         OR c.email LIKE :search ESCAPE '\\' OR c.company LIKE :search ESCAPE '\\')
     AND (:list IS NULL
         OR c.id IN (SELECT contact_id FROM list_members WHERE list_id = :list))
     AND (:tag IS NULL OR c.id IN (SELECT contact_id FROM contact_tags WHERE tag = :tag))
     AND (:status IS NULL OR coalesce(s.reason, 'active') = :status)";

pub(crate) fn like(search: &str) -> String {
    match search.trim() {
        "" => String::new(),
        s => format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")),
    }
}

fn select<T>(
    conn: &Connection,
    query: &ContactQuery,
    sql: &str,
    row: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let (search, status) = (like(&query.search), query.status.map(Status::as_str));
    let args: &[(&str, &dyn ToSql)] = named_params! {
        ":search": search, ":list": query.list, ":tag": query.tag, ":status": status,
        ":segment": query.segment,
    };
    let mut stmt = conn.prepare_cached(&sql.replace("{segment}", segments::MATCHES))?;
    Ok(stmt.query_map(args, row)?.collect::<rusqlite::Result<_>>()?)
}

const ORDER: &str = "ORDER BY iif(c.name = '', c.email, c.name) COLLATE NOCASE, c.id";

pub(crate) fn page(conn: &Connection, query: &ContactQuery) -> Result<ContactPage> {
    let total =
        select(conn, query, &format!("SELECT count(*) FROM {FROM} WHERE {FILTER}"), |r| r.get(0))?
            [0];
    let skip = u64::from(query.page) * u64::from(PAGE_SIZE);
    let sql = format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE {FILTER} {ORDER} LIMIT {PAGE_SIZE} OFFSET {skip}"
    );
    Ok(ContactPage { rows: select(conn, query, &sql, from_row)?, total, page_size: PAGE_SIZE })
}

/// Saran untuk kolom penerima.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recipient {
    pub name: String,
    pub email: String,
    pub company: String,
    pub status: Status,
}

const SUGGESTIONS: usize = 8;

/// Kontak lebih dulu, lalu orang yang pernah berkirim email, dari yang terbaru.
pub(crate) fn suggest(conn: &Connection, search: &str) -> Result<Vec<Recipient>> {
    let any = like(search);
    if any.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT c.name, c.email, c.company, s.reason FROM {FROM}
         WHERE c.name LIKE ?1 ESCAPE '\\' OR c.email LIKE ?1 ESCAPE '\\'
             OR c.company LIKE ?1 ESCAPE '\\'
         ORDER BY c.name LIKE ?2 ESCAPE '\\' OR c.email LIKE ?2 ESCAPE '\\' DESC,
             c.last_contacted DESC, c.id LIMIT {SUGGESTIONS}"
    ))?;
    let mut found: Vec<Recipient> = stmt
        .query_map([&any, &any[1..]], |r| {
            Ok(Recipient {
                name: r.get(0)?,
                email: r.get(1)?,
                company: r.get(2)?,
                status: Status::from_db(r.get::<_, Option<String>>(3)?.as_deref()),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    if found.len() == SUGGESTIONS {
        return Ok(found);
    }
    // Dengan satu-satunya max(), nama diambil dari email yang paling baru.
    let mut stmt = conn.prepare_cached(
        "SELECT name, addr, max(date) FROM (
             SELECT from_name AS name, from_addr AS addr, date FROM messages
                 WHERE folder_id IN (SELECT id FROM folders WHERE role IN ('inbox', 'archive', 'other'))
             UNION ALL
             SELECT value ->> 'name', value ->> 'addr', date FROM messages, json_each(to_list)
                 WHERE folder_id IN (SELECT id FROM folders WHERE role = 'sent'))
         WHERE (name LIKE ?1 ESCAPE '\\' OR addr LIKE ?1 ESCAPE '\\') AND addr LIKE '%_@_%'
             AND replace(replace(addr, '-', ''), '_', '') NOT LIKE 'noreply%'
             AND replace(replace(addr, '-', ''), '_', '') NOT LIKE 'donotreply%'
             AND addr NOT LIKE 'mailer-daemon@%'
         GROUP BY lower(addr) ORDER BY 3 DESC LIMIT ?2",
    )?;
    let people = stmt.query_map(params![any, 2 * SUGGESTIONS as i64], |r| {
        Ok(Recipient {
            name: r.get(0)?,
            email: r.get(1)?,
            company: String::new(),
            status: Status::Active,
        })
    })?;
    for person in people {
        let person = person?;
        if found.len() < SUGGESTIONS
            && !found.iter().any(|f| f.email.eq_ignore_ascii_case(&person.email))
        {
            found.push(person);
        }
    }
    Ok(found)
}

/// Semua hasil saringan, untuk ekspor.
pub(crate) fn all(conn: &Connection, query: &ContactQuery) -> Result<Vec<Contact>> {
    let sql = format!("SELECT {COLUMNS} FROM {FROM} WHERE {FILTER} {ORDER}");
    select(conn, query, &sql, from_row)
}

pub(crate) fn groups(conn: &Connection) -> Result<Groups> {
    let mut lists = conn.prepare_cached(
        "SELECT id, name, (SELECT count(*) FROM list_members WHERE list_id = lists.id)
         FROM lists ORDER BY name",
    )?;
    let lists = lists
        .query_map([], |r| Ok(ListRow { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?;
    let mut tags =
        conn.prepare_cached("SELECT tag, count(*) FROM contact_tags GROUP BY tag ORDER BY tag")?;
    let tags = tags
        .query_map([], |r| Ok(TagRow { name: r.get(0)?, count: r.get(1)? }))?
        .collect::<rusqlite::Result<_>>()?;
    let total = conn.query_row("SELECT count(*) FROM contacts", [], |r| r.get(0))?;
    Ok(Groups { total, lists, tags, segments: segments::all(conn)? })
}

pub(crate) fn find(conn: &Connection, email: &str) -> Result<Option<i64>> {
    let mut stmt = conn.prepare_cached("SELECT id FROM contacts WHERE email = ?1")?;
    Ok(stmt.query_row([email.trim()], |r| r.get(0)).optional()?)
}

pub(crate) fn save(conn: &Connection, input: &ContactInput) -> Result<i64> {
    let email = valid_email(&input.email)?;
    let other: Option<i64> = conn
        .query_row("SELECT id FROM contacts WHERE email = ?1", [&email], |r| r.get(0))
        .optional()?;
    if other.is_some() && other != input.id {
        return Err(Error::invalid(t!("{email} sudah ada di kontak.", email)));
    }
    let tx = conn.unchecked_transaction()?;
    let id = match input.id {
        Some(id) => {
            let before = get(&tx, id)?;
            // Mengganti alamat tidak boleh membatalkan permintaan berhenti langganan.
            if before.status == Status::Unsubscribed && before.email != email {
                suppress(&tx, &email, Status::Unsubscribed)?;
            }
            id
        }
        None => {
            tx.execute(
                "INSERT INTO contacts (email, created_at, updated_at) VALUES (?1, ?2, ?2)",
                params![email, now()],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "UPDATE contacts SET email = ?2, name = ?3, company = ?4, title = ?5, phone = ?6,
             notes = ?7, consent = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            id,
            email,
            clean_line(&input.name),
            clean_line(&input.company),
            clean_line(&input.title),
            clean_line(&input.phone),
            input.notes.trim(),
            clean_line(&input.consent),
            now()
        ],
    )?;
    tx.execute("DELETE FROM contact_tags WHERE contact_id = ?1", [id])?;
    tx.execute("DELETE FROM list_members WHERE contact_id = ?1", [id])?;
    for tag in &input.tags {
        add_tag(&tx, id, tag)?;
    }
    for list in &input.lists {
        add_to_list(&tx, id, *list)?;
    }
    if input.id.is_none() {
        find_last_contacted(&tx, Some(id))?;
    }
    tx.commit()?;
    Ok(id)
}

pub(crate) fn save_notes(conn: &Connection, id: i64, notes: &str) -> Result<()> {
    conn.execute(
        "UPDATE contacts SET notes = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, notes.trim(), now()],
    )?;
    Ok(())
}

pub(crate) fn add_tag(conn: &Connection, contact: i64, tag: &str) -> Result<()> {
    let tag = clean_tag(tag);
    if !tag.is_empty() {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO contact_tags (contact_id, tag) VALUES (?1, ?2)",
        )?
        .execute(params![contact, tag])?;
    }
    Ok(())
}

pub(crate) fn add_to_list(conn: &Connection, contact: i64, list: i64) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO list_members (list_id, contact_id) VALUES (?1, ?2)",
    )?
    .execute([list, contact])?;
    Ok(())
}

/// Perubahan untuk beberapa kontak sekaligus.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Bulk {
    AddTag { tag: String },
    RemoveTag { tag: String },
    AddToList { list: i64 },
    RemoveFromList { list: i64 },
    Delete,
}

pub(crate) fn bulk(conn: &Connection, ids: &[i64], change: &Bulk) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for &id in ids {
        match change {
            Bulk::AddTag { tag } => add_tag(&tx, id, tag)?,
            Bulk::AddToList { list } => add_to_list(&tx, id, *list)?,
            Bulk::RemoveTag { tag } => {
                tx.execute(
                    "DELETE FROM contact_tags WHERE contact_id = ?1 AND tag = ?2",
                    params![id, tag],
                )?;
            }
            Bulk::RemoveFromList { list } => {
                tx.execute(
                    "DELETE FROM list_members WHERE contact_id = ?1 AND list_id = ?2",
                    [id, *list],
                )?;
            }
            Bulk::Delete => {
                tx.execute("DELETE FROM contacts WHERE id = ?1", [id])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// Membuat daftar baru, atau mengganti nama jika `id` diisi.
pub(crate) fn save_list(conn: &Connection, id: Option<i64>, name: &str) -> Result<i64> {
    let name = clean_tag(name);
    if name.is_empty() {
        return Err(Error::invalid(t!("Isi nama daftar.")));
    }
    let other: Option<i64> =
        conn.query_row("SELECT id FROM lists WHERE name = ?1", [&name], |r| r.get(0)).optional()?;
    if other.is_some() && other != id {
        return Err(Error::invalid(t!("Daftar \"{name}\" sudah ada.", name)));
    }
    match id {
        Some(id) => {
            conn.execute("UPDATE lists SET name = ?2 WHERE id = ?1", params![id, name])?;
            Ok(id)
        }
        None => {
            conn.execute("INSERT INTO lists (name) VALUES (?1)", [name])?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// Hanya daftarnya yang dihapus, bukan kontaknya.
pub(crate) fn delete_list(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM lists WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- larangan kirim

pub(crate) fn status_of(conn: &Connection, email: &str) -> Result<Status> {
    let reason: Option<String> = conn
        .prepare_cached("SELECT reason FROM suppressions WHERE email = ?1")?
        .query_row([email], |r| r.get(0))
        .optional()?;
    Ok(Status::from_db(reason.as_deref()))
}

/// Permintaan berhenti langganan menggantikan bounce, tetapi tidak sebaliknya.
pub(crate) fn suppress(conn: &Connection, email: &str, reason: Status) -> Result<()> {
    conn.execute(
        "INSERT INTO suppressions (email, reason, at) VALUES (?1, ?2, ?3)
         ON CONFLICT (email) DO UPDATE SET reason = excluded.reason, at = excluded.at
             WHERE suppressions.reason = 'bounced' AND excluded.reason = 'unsubscribed'",
        params![email, reason.as_str(), now()],
    )?;
    Ok(())
}

/// Hanya atas keputusan pengguna, tidak pernah lewat impor (KT-4).
pub(crate) fn reactivate(conn: &Connection, email: &str) -> Result<()> {
    conn.execute("DELETE FROM suppressions WHERE email = ?1", [email])?;
    Ok(())
}

// ---------------------------------------------------------------- riwayat

/// Mengisi waktu terakhir dihubungi dari email yang sudah ada di folder Terkirim.
pub(crate) fn find_last_contacted(conn: &Connection, only: Option<i64>) -> Result<()> {
    conn.execute(
        "UPDATE contacts SET last_contacted = found.date FROM (
             SELECT c.id AS id, max(m.date) AS date
             FROM folders f JOIN messages m ON m.folder_id = f.id,
                  json_each(m.to_list) t
             JOIN contacts c ON c.email = json_extract(t.value, '$.addr')
             WHERE f.role = 'sent' AND (?1 IS NULL OR c.id = ?1) GROUP BY c.id
         ) AS found
         WHERE contacts.id = found.id AND coalesce(contacts.last_contacted, 0) < found.date",
        [only],
    )?;
    Ok(())
}

pub(crate) fn contacted(conn: &Connection, email: &str, at: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE contacts SET last_contacted = ?2
         WHERE email = ?1 AND coalesce(last_contacted, 0) < ?2",
    )?
    .execute(params![email, at])?;
    Ok(())
}

pub(crate) fn history(conn: &Connection, id: i64) -> Result<Vec<HistoryItem>> {
    let email = get(conn, id)?.email;
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM (
             SELECT 'in' AS kind, m.date AS date, m.subject, m.id FROM messages m
             JOIN folders f ON f.id = m.folder_id
             WHERE m.from_addr = ?1 COLLATE NOCASE AND f.role NOT IN ('sent', 'drafts', 'trash')
             GROUP BY coalesce(m.message_id, m.id)
             UNION ALL
             SELECT 'out', m.date, m.subject, m.id FROM messages m
             JOIN folders f ON f.id = m.folder_id
             WHERE f.role = 'sent'
                 AND substr(coalesce(m.message_id, ''), 1, 34) NOT IN (SELECT code FROM campaign_recipients)
                 AND EXISTS (SELECT 1 FROM json_each(m.to_list) t
                 WHERE json_extract(t.value, '$.addr') = ?1 COLLATE NOCASE)
             UNION ALL
             SELECT 'campaign', r.sent_at, k.name, k.id FROM campaign_recipients r
             JOIN campaigns k ON k.id = r.campaign_id
             WHERE r.email = ?1 AND r.sent_at IS NOT NULL
         ) ORDER BY date DESC LIMIT 30",
    )?;
    let rows = stmt.query_map([email], |r| {
        Ok(HistoryItem { kind: r.get(0)?, date: r.get(1)?, title: r.get(2)?, id: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_normalised_or_refused() {
        assert_eq!(valid_email("  Budi@Contoh.ID ").unwrap(), "budi@contoh.id");
        for bad in ["", "budi", "budi@contoh", "a b@x.id", "a@x.id, b@x.id", "<a@x.id>"] {
            assert!(valid_email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn search_text_is_literal() {
        assert_eq!(like(" 50%_ "), "%50\\%\\_%");
        assert_eq!(like("  "), "");
    }
}
