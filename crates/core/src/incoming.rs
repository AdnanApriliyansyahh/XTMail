//! Mengenali balasan, bounce, dan permintaan berhenti langganan di email yang masuk.
//! Semuanya lewat kode acak di Message-ID atau subjek, jadi tidak perlu server sendiri.

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    Result,
    campaigns::{self, CODE_LENGTH},
    contacts::{self, Status},
    parse::Headers,
    store::now,
    t,
};

/// Arti penolakan server penerima atau penyedia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Alamatnya memang tidak ada.
    Address,
    /// Batas kirim akun pengirim.
    Limit,
    /// Ditolak karena isi, reputasi, atau kotak penuh. Alamatnya sendiri mungkin benar.
    Refused,
    Temporary,
}

/// Kode seperti `5.1.1`, jika ada.
fn enhanced(text: &str) -> Option<[u32; 3]> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|word| {
        let mut parts = word.trim_matches('.').split('.').map(str::parse);
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Ok(a @ (4 | 5))), Some(Ok(b @ 0..=7)), Some(Ok(c @ 0..=99)), None) => {
                Some([a, b, c])
            }
            _ => None,
        }
    })
}

/// `text` adalah jawaban server, misalnya `550 5.1.1 User unknown`.
pub(crate) fn classify(text: &str) -> Verdict {
    let lower = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    let code = enhanced(&lower);
    let basic: Option<u32> = lower
        .split(|c: char| !c.is_ascii_digit())
        .find(|w| w.len() == 3 && w.starts_with(['4', '5']))
        .and_then(|w| w.parse().ok());
    let full =
        matches!(code, Some([_, 2, 2])) || has(&["mailbox full", "over quota", "quota exceeded"]);
    let limit = code == Some([5, 4, 5])
        || !full
            && has(&[
                "sending limit",
                "sending quota",
                "daily limit",
                "daily user",
                "rate limit",
                "limit exceeded",
                "exceeded the maximum",
                "too many messages",
                "too many recipients",
                "message limit",
            ]);
    if limit {
        return Verdict::Limit;
    }
    match (code, basic) {
        (Some([4, ..]), _) => Verdict::Temporary,
        (Some([5, 1, detail]), _) if ![7, 8].contains(&detail) => Verdict::Address,
        (Some([5, 2, 1]), _) => Verdict::Address,
        (Some([5, ..]), _) => Verdict::Refused,
        (None, Some(400..=499)) => Verdict::Temporary,
        (None, Some(550 | 551 | 553))
            if has(&[
                "unknown",
                "no such",
                "not exist",
                "not found",
                "invalid recipient",
                "unavailable",
                "tidak ada",
                "tidak ditemukan",
            ]) =>
        {
            Verdict::Address
        }
        _ => Verdict::Refused,
    }
}

/// `true` jika kejadiannya baru. Email yang diunduh ulang tidak dihitung dua kali.
pub(crate) fn add_event(conn: &Connection, recipient: i64, kind: &str) -> Result<bool> {
    let added = conn.execute(
        "INSERT OR IGNORE INTO campaign_events (recipient_id, kind, at) VALUES (?1, ?2, ?3)",
        params![recipient, kind, now()],
    )?;
    Ok(added > 0)
}

fn find_code(text: &[u8]) -> impl Iterator<Item = &str> {
    text.windows(CODE_LENGTH).filter_map(|w| {
        let hex = |b: &u8| b.is_ascii_digit() || (b'a'..=b'f').contains(b);
        (w.starts_with(b"xt") && w[2..].iter().all(hex)).then(|| std::str::from_utf8(w).ok())?
    })
}

struct Recipient {
    id: i64,
    email: String,
    status: String,
    campaign: i64,
    campaign_status: String,
    attempts: i64,
    sent_at: i64,
}

fn recipient(conn: &Connection, condition: &str, value: &str) -> Result<Option<Recipient>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT r.id, r.email, r.status, r.campaign_id, k.status, r.attempts,
                 coalesce(r.sent_at, 0)
             FROM campaign_recipients r JOIN campaigns k ON k.id = r.campaign_id
             WHERE {condition} ORDER BY r.sent_at DESC LIMIT 1"
        ))?
        .query_row([value], |r| {
            Ok(Recipient {
                id: r.get(0)?,
                email: r.get(1)?,
                status: r.get(2)?,
                campaign: r.get(3)?,
                campaign_status: r.get(4)?,
                attempts: r.get(5)?,
                sent_at: r.get(6)?,
            })
        })
        .optional()?)
}

/// Balasan untuk follow-up menyebut kode email pertamanya juga, jadi dipakai yang terakhir
/// dikirim.
fn by_code<'a>(
    conn: &Connection,
    codes: impl Iterator<Item = &'a str>,
) -> Result<Option<Recipient>> {
    let mut latest: Option<Recipient> = None;
    for code in codes {
        if let Some(found) = recipient(conn, "r.code = ?1", code)?
            && latest.as_ref().is_none_or(|l| found.sent_at > l.sent_at)
        {
            latest = Some(found);
        }
    }
    Ok(latest)
}

/// Laporan gagal kirim perlu diunduh utuh, karena alasannya ada di bagian khusus.
pub(crate) fn is_report(headers: &Headers) -> bool {
    let sender = headers.from.as_ref().map(|f| f.addr.to_lowercase()).unwrap_or_default();
    headers.report || sender.starts_with("mailer-daemon@") || sender.starts_with("postmaster@")
}

pub(crate) fn any_campaign(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM campaign_recipients)", [], |r| r.get(0))?)
}

/// Memeriksa satu email di inbox atau spam. `true` jika ada status yang berubah.
pub(crate) fn process(
    conn: &Connection,
    headers: &Headers,
    report: Option<&[u8]>,
    received: Option<i64>,
) -> Result<bool> {
    if let Some(raw) = report {
        return bounce(conn, raw, received.or(headers.date).unwrap_or(0));
    }
    if let Some(found) = by_code(conn, find_code(headers.subject.as_bytes()))? {
        return unsubscribe(conn, &found);
    }
    if headers.automatic {
        return Ok(false);
    }
    let refs = headers.refs.join(" ");
    match by_code(conn, find_code(refs.as_bytes()))? {
        Some(found) => add_event(conn, found.id, "reply"),
        None => Ok(false),
    }
}

fn unsubscribe(conn: &Connection, found: &Recipient) -> Result<bool> {
    let new = add_event(conn, found.id, "unsubscribe")?;
    // Kontak yang sengaja diaktifkan lagi tidak berubah karena email lama diunduh ulang.
    if new {
        contacts::suppress(conn, &found.email, Status::Unsubscribed)?;
    }
    Ok(new)
}

/// Permintaan lewat cara lain, misalnya balasan biasa (UB-5). Dicatat juga pada kampanye
/// terakhir yang diterimanya, supaya laporannya benar.
pub(crate) fn unsubscribe_by_hand(conn: &Connection, email: &str) -> Result<()> {
    contacts::suppress(conn, email, Status::Unsubscribed)?;
    if let Some(found) = recipient(conn, "r.email = ?1 AND r.status = 'sent'", email)? {
        add_event(conn, found.id, "unsubscribe")?;
    }
    Ok(())
}

pub(crate) fn received_campaign(conn: &Connection, email: &str) -> Result<bool> {
    Ok(recipient(conn, "r.email = ?1 AND r.sent_at IS NOT NULL", email)?.is_some())
}

/// Isi sebuah baris `Nama: nilai` di laporan, termasuk sambungannya.
fn field(text: &str, name: &str) -> Option<String> {
    let mut lines = text
        .lines()
        .skip_while(|l| !l.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)));
    let mut value = lines.next()?[name.len()..].trim().to_owned();
    for more in lines.take_while(|l| l.starts_with([' ', '\t'])) {
        value.push(' ');
        value.push_str(more.trim());
    }
    Some(value)
}

fn bounce(conn: &Connection, raw: &[u8], received: i64) -> Result<bool> {
    let text = String::from_utf8_lossy(raw);
    let mut found = by_code(conn, find_code(raw))?;
    if found.is_none() {
        let address = field(&text, "Final-Recipient:")
            .and_then(|v| v.split_once(';').map(|(_, a)| a.trim().to_owned()))
            .or_else(|| field(&text, "X-Failed-Recipients:"));
        if let Some(address) = address {
            let address = address.trim_matches(['<', '>']).to_lowercase();
            // Tanpa kode, laporan ini bisa saja tentang email biasa ke alamat yang sama.
            let condition =
                "r.email = ?1 AND r.status = 'sent' AND r.sent_at > unixepoch() - 604800
                 AND NOT EXISTS (SELECT 1 FROM messages m JOIN folders f ON f.id = m.folder_id
                     JOIN json_each(m.to_list) t WHERE f.role = 'sent' AND m.date > r.sent_at
                         AND json_extract(t.value, '$.addr') = r.email)";
            found = recipient(conn, condition, &address)?;
        }
    }
    let Some(found) = found else { return Ok(false) };
    let action = field(&text, "Action:").unwrap_or_default().to_lowercase();
    if ["delayed", "delivered", "relayed", "expanded"].iter().any(|a| action.starts_with(a)) {
        return Ok(false);
    }
    let status = field(&text, "Status:").unwrap_or_default();
    let reason = field(&text, "Diagnostic-Code:").unwrap_or_default();
    let reason = reason.split_once(';').map_or(reason.as_str(), |(_, r)| r.trim()).to_owned();
    let known = !status.is_empty() || !reason.is_empty();
    // Alasan dari server penerima lebih rinci daripada ringkasannya.
    let verdict = match (classify(&reason), classify(&status)) {
        (Verdict::Limit, _) => Verdict::Limit,
        _ if !known => Verdict::Refused,
        (from_reason, _) if enhanced(&reason).is_some() => from_reason,
        (_, from_status) if !status.is_empty() => from_status,
        (from_reason, _) => from_reason,
    };
    let error: String = match (reason.is_empty(), status.is_empty()) {
        (false, _) => t!("Dikembalikan server penerima: {reason}", reason),
        (_, false) => t!("Dikembalikan server penerima ({status}).", status),
        _ => t!("Dikembalikan server penerima.").to_owned(),
    }
    .chars()
    .take(400)
    .collect();
    let waiting = ["sent", "uncertain"].contains(&found.status.as_str());
    let active = ["running", "paused"].contains(&found.campaign_status.as_str());
    // Laporan lama yang diunduh ulang tidak boleh memicu pengiriman lagi.
    let recent = received >= found.sent_at - 120;
    let again = waiting && active && recent;
    match verdict {
        Verdict::Limit if again => {
            retry(conn, found.id, &error, 0)?;
            let note = t!("Penyedia menolak karena batas kirim. {error}", error);
            campaigns::pause(conn, found.campaign, Some(&note))?;
            Ok(true)
        }
        Verdict::Temporary if again && found.attempts <= 3 => {
            retry(conn, found.id, &error, 2 * 3600)?;
            Ok(true)
        }
        _ if !waiting => Ok(false),
        _ => {
            if !add_event(conn, found.id, "bounce")? {
                return Ok(false);
            }
            conn.execute(
                "UPDATE campaign_recipients SET status = 'failed', error = ?2 WHERE id = ?1",
                params![found.id, error],
            )?;
            if verdict == Verdict::Address {
                contacts::suppress(conn, &found.email, Status::Bounced)?;
            }
            Ok(true)
        }
    }
}

fn retry(conn: &Connection, recipient: i64, error: &str, wait: i64) -> Result<()> {
    conn.execute(
        "UPDATE campaign_recipients SET status = 'pending', error = ?2, next_at = ?3 WHERE id = ?1",
        params![recipient, error, now() + wait],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_told_apart() {
        for (text, verdict) in [
            (
                "550 5.1.1 The email account that you tried to reach does not exist",
                Verdict::Address,
            ),
            ("550 Penerima tidak ada", Verdict::Address),
            ("550 No such user here", Verdict::Address),
            ("550 5.4.5 Daily user sending limit exceeded", Verdict::Limit),
            ("421 4.7.28 Our system has detected an unusual rate limit", Verdict::Limit),
            ("552 5.2.2 The email account is over quota", Verdict::Refused),
            ("452 4.2.2 Mailbox full", Verdict::Temporary),
            ("450 4.7.1 Greylisted, try again later", Verdict::Temporary),
            ("451 Coba lagi nanti", Verdict::Temporary),
            ("550 5.7.1 Message rejected as spam", Verdict::Refused),
            ("554 Ditolak", Verdict::Refused),
        ] {
            assert_eq!(classify(text), verdict, "{text}");
        }
    }

    #[test]
    fn codes_are_found_anywhere() {
        let code = "xt0123456789abcdef0123456789abcdef";
        let text = format!("Message-ID: <{code}@hotel.id>");
        assert_eq!(find_code(text.as_bytes()).collect::<Vec<_>>(), [code]);
        assert_eq!(find_code(b"xt0123").count(), 0);
        assert_eq!(find_code("é".repeat(40).as_bytes()).count(), 0);
    }

    #[test]
    fn folded_report_fields_are_joined() {
        let text =
            "Action: failed\r\nDiagnostic-Code: smtp; 550-5.1.1 Tidak\r\n ada\r\nStatus: 5.1.1\r\n";
        assert_eq!(field(text, "diagnostic-code:").unwrap(), "smtp; 550-5.1.1 Tidak ada");
        assert_eq!(field(text, "Status:").unwrap(), "5.1.1");
    }
}
