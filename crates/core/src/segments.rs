//! Segmen: saringan kontak yang disimpan dengan nama (KT-8).

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    contacts::{self, Status},
    t,
};

/// Kontak `c` dengan larangan kirim `s` cocok dengan segmen `g`.
pub(crate) const MATCHES: &str = "(g.list_id IS NULL
         OR c.id IN (SELECT contact_id FROM list_members WHERE list_id = g.list_id))
     AND (g.tag IS NULL OR c.id IN (SELECT contact_id FROM contact_tags WHERE tag = g.tag))
     AND (g.status IS NULL OR coalesce(s.reason, 'active') = g.status)
     AND (g.contacted IS NULL OR (g.contacted = 'within')
         = (coalesce(c.last_contacted, 0) >= unixepoch() - g.days * 86400))";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Contacted {
    Within,
    /// Termasuk yang belum pernah dihubungi.
    Quiet,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Segment {
    /// 0 untuk segmen baru.
    pub id: i64,
    pub name: String,
    pub list: Option<i64>,
    pub tag: Option<String>,
    pub status: Option<Status>,
    pub contacted: Option<Contacted>,
    pub days: i64,
    /// Jumlah kontak yang cocok sekarang.
    #[serde(skip_deserializing)]
    pub count: u32,
}

pub(crate) fn all(conn: &Connection) -> Result<Vec<Segment>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT g.id, g.name, g.list_id, g.tag, g.status, g.contacted, g.days,
             (SELECT count(*) FROM contacts c LEFT JOIN suppressions s ON s.email = c.email
                  WHERE {MATCHES})
         FROM segments g ORDER BY g.name"
    ))?;
    let rows = stmt.query_map([], |r| {
        let status: Option<String> = r.get(4)?;
        let contacted: Option<String> = r.get(5)?;
        Ok(Segment {
            id: r.get(0)?,
            name: r.get(1)?,
            list: r.get(2)?,
            tag: r.get(3)?,
            status: status.map(|s| Status::from_db(Some(&s))),
            contacted: contacted.map(|c| match c.as_str() {
                "within" => Contacted::Within,
                _ => Contacted::Quiet,
            }),
            days: r.get(6)?,
            count: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn save(conn: &Connection, s: &Segment) -> Result<i64> {
    let name = contacts::clean_tag(&s.name);
    if name.is_empty() {
        return Err(Error::invalid(t!("Isi nama segmen.")));
    }
    let tag = s.tag.as_deref().map(contacts::clean_tag).filter(|t| !t.is_empty());
    if s.list.is_none() && tag.is_none() && s.status.is_none() && s.contacted.is_none() {
        return Err(Error::invalid(t!("Pilih minimal satu syarat untuk segmen ini.")));
    }
    if s.contacted.is_some() && !(1..=3650).contains(&s.days) {
        return Err(Error::invalid(t!("Jumlah hari harus antara 1 dan 3.650.")));
    }
    let other: Option<i64> = conn
        .query_row("SELECT id FROM segments WHERE name = ?1", [&name], |r| r.get(0))
        .optional()?;
    if other.is_some_and(|id| id != s.id) {
        return Err(Error::invalid(t!("Segmen \"{name}\" sudah ada.", name)));
    }
    let contacted = s.contacted.map(|c| match c {
        Contacted::Within => "within",
        Contacted::Quiet => "quiet",
    });
    let days = if contacted.is_some() { s.days } else { 0 };
    let status = s.status.map(Status::as_str);
    if s.id == 0 {
        conn.execute(
            "INSERT INTO segments (name, list_id, tag, status, contacted, days)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, s.list, tag, status, contacted, days],
        )?;
        return Ok(conn.last_insert_rowid());
    }
    let changed = conn.execute(
        "UPDATE segments SET name = ?2, list_id = ?3, tag = ?4, status = ?5, contacted = ?6,
             days = ?7 WHERE id = ?1",
        params![s.id, name, s.list, tag, status, contacted, days],
    )?;
    if changed == 0 { Err(Error::NotFound) } else { Ok(s.id) }
}

pub(crate) fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM segments WHERE id = ?1", [id])?;
    Ok(())
}
