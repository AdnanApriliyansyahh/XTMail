//! Pengingat untuk email terkirim yang belum dibalas (TL-11).

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, Result, parse::Address, service::Arrival, store::now, view};

pub(crate) const MAX_DAYS: i64 = 90;

/// Belum ada email dari orang lain di percakapan itu sejak dikirim. Laporan gagal kirim
/// bukan balasan. `r` adalah reminders dan `a` akunnya.
const UNANSWERED: &str = "NOT EXISTS (SELECT 1 FROM thread_refs t
    JOIN messages x ON x.thread_id = t.thread_id AND x.account_id = r.account_id
    JOIN folders xf ON xf.id = x.folder_id
    WHERE t.account_id = r.account_id AND t.ref = r.message_id
        AND xf.role NOT IN ('sent', 'drafts', 'junk')
        AND x.from_addr <> a.email COLLATE NOCASE
        AND x.from_addr NOT LIKE 'mailer-daemon@%' AND x.from_addr NOT LIKE 'postmaster@%'
        AND (x.date >= r.sent_at
            OR instr(' ' || x.refs || ' ', ' ' || r.message_id || ' ') > 0))";

/// Sudah waktunya. Akunnya harus tersinkron setelah itu, karena balasannya bisa saja sudah
/// ada di server.
const DUE: &str = "r.due_at <= unixepoch() AND coalesce(a.last_sync, 0) >= r.due_at";

const FROM: &str = "reminders r JOIN accounts a ON a.id = r.account_id";

/// Syarat untuk email `m` yang perlu ditindaklanjuti.
pub(crate) fn condition() -> String {
    format!(
        "EXISTS (SELECT 1 FROM {FROM} WHERE r.account_id = m.account_id
             AND r.message_id = m.message_id AND {DUE} AND {UNANSWERED})"
    )
}

pub(crate) fn add(conn: &Connection, account: i64, message_id: &str, days: i64) -> Result<()> {
    let now = now();
    conn.execute(
        "INSERT OR REPLACE INTO reminders (account_id, message_id, sent_at, due_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![account, message_id, now, now + days * 86_400],
    )?;
    Ok(())
}

pub(crate) fn count(conn: &Connection, account: Option<i64>) -> Result<i64> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT count(DISTINCT m.thread_id) FROM messages m
             WHERE m.message_id IN (SELECT message_id FROM reminders)
                 AND m.folder_id IN (SELECT id FROM folders WHERE role = 'sent')
                 AND (?1 IS NULL OR m.account_id = ?1) AND {}",
            condition()
        ))?
        .query_row([account], |r| r.get(0))?)
}

/// Waktu pengingat email ini, selama belum dibalas.
pub(crate) fn of(conn: &Connection, message: i64) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT r.due_at FROM {FROM} JOIN messages m
                 ON m.account_id = r.account_id AND m.message_id = r.message_id
             WHERE m.id = ?1 AND {UNANSWERED}"
        ))?
        .query_row([message], |r| r.get(0))
        .optional()?)
}

pub(crate) fn dismiss(conn: &Connection, message: i64) -> Result<()> {
    let gone = conn.execute(
        "DELETE FROM reminders WHERE EXISTS (SELECT 1 FROM messages m WHERE m.id = ?1
             AND m.account_id = reminders.account_id AND m.message_id = reminders.message_id)",
        [message],
    )?;
    if gone == 0 { Err(Error::NotFound) } else { Ok(()) }
}

/// Membuang pengingat yang sudah dibalas, dan mengambil yang baru saja jatuh tempo.
/// Tiap pengingat hanya diberitahukan sekali. `from` berisi penerimanya.
pub(crate) fn take_due(conn: &Connection) -> Result<Vec<Arrival>> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        &format!(
            "DELETE FROM reminders WHERE id IN (SELECT r.id FROM {FROM} WHERE NOT ({UNANSWERED}))"
        ),
        [],
    )?;
    let due = {
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT r.id, m.id, a.email, m.subject, m.to_list FROM {FROM} JOIN messages m
                 ON m.account_id = r.account_id AND m.message_id = r.message_id
             WHERE r.notified = 0 AND {DUE} GROUP BY r.id ORDER BY r.due_at"
        ))?;
        let rows = stmt.query_map([], |r| {
            let to: Vec<Address> = view::addresses(&r.get::<_, String>(4)?);
            let name = |a: &Address| if a.name.is_empty() { &a.addr } else { &a.name }.clone();
            Ok((
                r.get::<_, i64>(0)?,
                Arrival {
                    id: r.get(1)?,
                    account: r.get(2)?,
                    from: to.first().map(name).unwrap_or_default(),
                    subject: r.get(3)?,
                },
            ))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, _) in &due {
        tx.execute("UPDATE reminders SET notified = 1 WHERE id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(due.into_iter().map(|(_, arrival)| arrival).collect())
}
