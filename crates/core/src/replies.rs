//! Balasan siap pakai (TL-7): potongan tulisan yang bisa disisipkan saat menulis email.

use rusqlite::{Connection, ErrorCode, params};
use serde::Serialize;

use crate::{Error, Result, contacts, html, store::now, t};

const MAX_SIZE: usize = 200_000;
const PREVIEW: usize = 140;

#[derive(Debug, Clone, Serialize)]
pub struct CannedReply {
    pub id: i64,
    pub name: String,
    pub html: String,
    /// Awal isinya sebagai teks, untuk daftar.
    pub preview: String,
}

pub(crate) fn list(conn: &Connection) -> Result<Vec<CannedReply>> {
    let mut stmt = conn.prepare_cached("SELECT id, name, html FROM replies ORDER BY name")?;
    let rows = stmt.query_map([], |r| {
        let html: String = r.get(2)?;
        let text = html::to_text(&html);
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview = words.chars().take(PREVIEW).collect();
        Ok(CannedReply { id: r.get(0)?, name: r.get(1)?, html, preview })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `id` kosong berarti balasan baru. Isinya selalu dibersihkan sebelum disimpan.
pub(crate) fn save(conn: &Connection, id: Option<i64>, name: &str, source: &str) -> Result<i64> {
    let name = contacts::clean_tag(name);
    if name.is_empty() {
        return Err(Error::invalid(t!("Isi nama balasan.")));
    }
    // Gambar sisipan milik draf tempatnya ditulis, jadi tidak bisa ikut disimpan.
    let html = html::outgoing(source, false, |_| None).trim().to_owned();
    if html::to_text(&html).trim().is_empty() {
        return Err(Error::invalid(t!("Isi balasan masih kosong.")));
    }
    if html.len() > MAX_SIZE {
        return Err(Error::invalid(t!("Isi balasan terlalu panjang.")));
    }
    let saved = match id {
        Some(id) => conn.execute(
            "UPDATE replies SET name = ?2, html = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, name, html, now()],
        ),
        None => conn.execute(
            "INSERT INTO replies (name, html, updated_at) VALUES (?1, ?2, ?3)",
            params![name, html, now()],
        ),
    };
    match saved {
        Ok(0) => Err(Error::NotFound),
        Ok(_) => Ok(id.unwrap_or_else(|| conn.last_insert_rowid())),
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            Err(Error::invalid(t!("Sudah ada balasan dengan nama itu.")))
        }
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM replies WHERE id = ?1", [id])?;
    Ok(())
}
