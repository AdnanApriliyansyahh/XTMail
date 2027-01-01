//! Mesin pengirim kampanye. Aturannya ada di PRD bagian 5.

use std::{sync::Arc, time::Duration};

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::Notify;

use crate::{
    Error, Result, accounts,
    campaigns::{self, Campaign, FollowUpCheck},
    contacts::{self, Contact, Status},
    incoming::{Verdict, add_event, classify},
    oauth,
    service::{Event, Inner},
    smtp::{self, SendError},
    store::now,
    t,
};

/// Jeda sebelum mencoba lagi setelah penolakan sementara, paling banyak 3 kali (UB-4).
const RETRY: [i64; 3] = [5 * 60, 30 * 60, 2 * 3600];
const OFFLINE_WAIT: i64 = 60;
const PARENT_WAIT: i64 = 60;
/// Sebanyak ini penerima berturut-turut gagal berarti ada yang salah dengan pengirimannya.
const FAILED_IN_A_ROW: i64 = 5;

/// Email yang sedang dikirim saat aplikasi mati tidak pernah dikirim ulang otomatis.
pub(crate) fn recover(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE campaign_recipients SET status = 'uncertain', error = 'Aplikasi tertutup saat \
         email ini sedang dikirim. Periksa folder Terkirim sebelum mengirim ulang.'
         WHERE status = 'sending'",
        [],
    )?;
    Ok(())
}

pub(crate) async fn run(inner: Arc<Inner>, wake: Arc<Notify>) {
    loop {
        let wait = match step(&inner).await {
            Ok(None) => continue,
            Ok(Some(seconds)) => Duration::from_secs(seconds.clamp(1, 30) as u64),
            Err(_) => Duration::from_secs(30),
        };
        let _ = tokio::time::timeout(wait, wake.notified()).await;
    }
}

/// Satu langkah. `None` berarti ada kemajuan, jadi langsung lanjut. Selain itu detik
/// sampai ada yang perlu dikerjakan lagi.
async fn step(inner: &Inner) -> Result<Option<i64>> {
    let (campaign, account) = {
        let db = inner.db();
        let conn = db.conn();
        // Tidak ada yang sedang dikirim di awal langkah, jadi sisa `sending` berarti hasilnya
        // tidak sempat tercatat.
        recover(conn)?;
        start_scheduled(conn)?;
        let due: Option<(i64, i64)> = conn
            .query_row(
                "SELECT id, coalesce(next_at, 0) FROM campaigns WHERE status = 'running'
                 ORDER BY coalesce(next_at, 0), id LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let id = match due {
            None => {
                let start: Option<i64> = conn.query_row(
                    "SELECT min(scheduled_at) FROM campaigns WHERE status = 'scheduled'",
                    [],
                    |r| r.get(0),
                )?;
                return Ok(Some(start.map_or(30, |at| at - now())));
            }
            Some((_, at)) if at > now() => return Ok(Some(at - now())),
            Some((id, _)) => id,
        };
        let before = (campaigns::get(conn, id)?.tally, note(conn, id)?);
        match next(conn, id)? {
            Some(ready) => (id, ready.account),
            None => {
                let changed = before != (campaigns::get(conn, id)?.tally, note(conn, id)?);
                drop(db);
                if changed {
                    inner.emit(Event::Campaigns);
                }
                return Ok(None);
            }
        }
    };

    // Menyambung dulu, baru menandai penerima. Gagal di sini berarti pasti belum terkirim.
    let open = |login| async move { smtp::login(&login).await };
    let mut smtp = match oauth::connect(inner, account, open).await {
        Ok((_, smtp)) => smtp,
        Err(e) => {
            not_connected(inner, campaign, account, &e)?;
            return Ok(None);
        }
    };
    let claimed = claim(inner.db().conn(), campaign)?;
    let Some((recipient, envelope, raw)) = claimed else {
        smtp.quit().await;
        return Ok(None);
    };
    inner.emit(Event::Campaigns);
    let result = smtp.send(&envelope, &raw).await;
    finish(inner.db().conn(), campaign, account, recipient, result)?;
    inner.emit(Event::Campaigns);
    smtp.quit().await;
    Ok(None)
}

fn note(conn: &Connection, id: i64) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT note FROM campaigns WHERE id = ?1", [id], |r| r.get(0))?)
}

fn start_scheduled(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE campaigns SET status = 'running', started_at = ?1, next_at = NULL
         WHERE status = 'scheduled' AND scheduled_at <= ?1",
        [now()],
    )?;
    Ok(())
}

/// Menunda kampanye dan mencatat alasannya untuk ditampilkan.
fn wait(conn: &Connection, id: i64, until: i64, note: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE campaigns SET next_at = ?2, note = ?3 WHERE id = ?1 AND status = 'running'",
        params![id, until, note],
    )?;
    Ok(())
}

struct Ready {
    account: i64,
    campaign: Campaign,
    recipient: i64,
    code: String,
    contact: Contact,
}

/// Penerima berikutnya yang boleh dikirimi sekarang. `None` jika kampanyenya baru saja
/// ditunda, dijeda, atau selesai.
fn next(conn: &Connection, id: i64) -> Result<Option<Ready>> {
    let campaign = campaigns::get(conn, id)?;
    if campaign.status != "running" || campaign.next_at.is_some_and(|at| at > now()) {
        return Ok(None);
    }
    let t = campaign.tally;
    // Follow-up baru selesai setelah kampanye pertamanya tidak bisa menambah penerima lagi.
    let parent = campaign.parent_id.map(|p| campaigns::get(conn, p)).transpose()?;
    if parent.as_ref().is_some_and(|p| p.status == "paused") {
        wait(
            conn,
            id,
            now() + PARENT_WAIT,
            Some(t!("Menunggu. Kampanye pertamanya sedang dijeda.")),
        )?;
        return Ok(None);
    }
    if t.pending + t.sending == 0 {
        if parent.is_some_and(|p| p.status == "running") {
            wait(conn, id, now() + PARENT_WAIT, Some(t!("Menunggu kampanye pertamanya selesai.")))?;
        } else {
            complete(conn, id)?;
        }
        return Ok(None);
    }
    let Some(account) = campaign.account_id else {
        campaigns::pause(conn, id, Some(t!("Akun pengirimnya sudah dihapus.")))?;
        return Ok(None);
    };
    if let Some(reason) = should_stop(conn, &campaign)? {
        campaigns::pause(conn, id, Some(&reason))?;
        return Ok(None);
    }
    if let Some(reason) = campaigns::inbox_not_ready(conn, Some(account))? {
        wait(conn, id, now() + 15, Some(&t!("Menunggu. {reason}", reason)))?;
        return Ok(None);
    }
    let log = campaigns::recent_sends(conn, account)?;
    if let Some(until) = campaigns::limited_until(&log, campaign.daily_limit)
        && until > now()
    {
        // Jeda pendek antar email di hari berikutnya tidak perlu diumumkan.
        let note = t!("Batas harian tercapai. Pengiriman lanjut otomatis.");
        wait(conn, id, until, (until > now() + 600).then_some(note))?;
        return Ok(None);
    }
    loop {
        type Row = (i64, Option<i64>, String, String, i64);
        let found: Option<Row> = conn
            .prepare_cached(
                "SELECT id, contact_id, email, code, next_at FROM campaign_recipients
                 WHERE campaign_id = ?1 AND status = 'pending' ORDER BY next_at, id LIMIT 1",
            )?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .optional()?;
        let Some((recipient, contact, email, code, at)) = found else {
            // Semua yang tersisa baru saja dilewati.
            wait(conn, id, 0, None)?;
            return Ok(None);
        };
        if at > now() {
            let note = match campaign.parent_id {
                Some(_) => campaigns::follow_up_waits(),
                None => t!("Menunggu sebelum mencoba lagi alamat yang ditolak sementara."),
            };
            wait(conn, id, at, Some(note))?;
            return Ok(None);
        }
        // Status diperiksa lagi tepat sebelum tiap pengiriman (PRD bagian 5 nomor 5).
        let contact = match contact.map(|c| contacts::get(conn, c)) {
            Some(Ok(contact)) => Some(contact),
            None | Some(Err(Error::NotFound)) => None,
            Some(Err(e)) => return Err(e),
        };
        let follow_up = match campaign.parent_id {
            Some(parent) => campaigns::check_follow_up(conn, parent, &email)?,
            None => FollowUpCheck::Send,
        };
        if matches!(follow_up, FollowUpCheck::Later) {
            conn.execute(
                "UPDATE campaign_recipients SET next_at = ?2 WHERE id = ?1",
                [recipient, now() + campaigns::DAY],
            )?;
            continue;
        }
        let skip = match (contacts::status_of(conn, &email)?, &contact) {
            (Status::Unsubscribed, _) => t!("Sudah berhenti langganan."),
            (Status::Bounced, _) => t!("Alamat ini sudah bounce."),
            (_, None) => t!("Kontaknya sudah dihapus."),
            (_, Some(c)) if !c.email.eq_ignore_ascii_case(&email) => {
                t!("Alamat kontak diubah setelah kampanye dibuat.")
            }
            _ if let FollowUpCheck::Skip(reason) = follow_up => reason,
            (Status::Active, Some(_)) => {
                let contact = contact.expect("baru saja diperiksa");
                return Ok(Some(Ready { account, campaign, recipient, code, contact }));
            }
        };
        conn.execute(
            "UPDATE campaign_recipients SET status = 'skipped', error = ?2 WHERE id = ?1",
            params![recipient, skip],
        )?;
    }
}

/// Selesai jika tidak ada lagi yang menunggu.
fn complete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE campaigns SET status = 'done', finished_at = ?2, note = NULL, next_at = NULL
         WHERE id = ?1 AND status = 'running' AND NOT EXISTS (SELECT 1 FROM campaign_recipients
             WHERE campaign_id = ?1 AND status IN ('pending', 'sending'))
             AND NOT EXISTS (SELECT 1 FROM campaigns p WHERE p.id = campaigns.parent_id
                 AND p.status IN ('running', 'paused'))",
        [id, now()],
    )?;
    Ok(())
}

type Claimed = (i64, lettre::address::Envelope, Vec<u8>);

/// Menyimpan status `sending` sebelum SMTP dipanggil (PRD bagian 5 nomor 3).
fn claim(conn: &Connection, id: i64) -> Result<Option<Claimed>> {
    let Some(ready) = next(conn, id)? else { return Ok(None) };
    let message =
        match campaigns::message(conn, &ready.campaign, &ready.contact, &ready.code, false) {
            Ok(message) => message,
            // Isinya sama untuk semua penerima, jadi yang lain juga akan gagal.
            Err(e) => {
                campaigns::pause(conn, id, Some(&e.to_string()))?;
                return Ok(None);
            }
        };
    let raw = message.formatted();
    conn.execute(
        "UPDATE campaign_recipients SET status = 'sending', attempts = attempts + 1, error = NULL
         WHERE id = ?1 AND status = 'pending'",
        [ready.recipient],
    )?;
    conn.execute("UPDATE campaigns SET note = NULL WHERE id = ?1", [id])?;
    Ok(Some((ready.recipient, message.envelope().clone(), raw)))
}

fn finish(
    conn: &Connection,
    id: i64,
    account: i64,
    recipient: i64,
    result: std::result::Result<(), SendError>,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let (email, attempts): (String, i64) = tx.query_row(
        "SELECT email, attempts FROM campaign_recipients WHERE id = ?1",
        [recipient],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let set = |status: &str, error: Option<&str>| {
        tx.execute(
            "UPDATE campaign_recipients SET status = ?2, error = ?3,
                 sent_at = iif(?2 IN ('sent', 'uncertain'), ?4, sent_at) WHERE id = ?1",
            params![recipient, status, error, now()],
        )
    };
    match result {
        Ok(()) => {
            set("sent", None)?;
            campaigns::plan_follow_up(&tx, recipient)?;
            contacts::contacted(&tx, &email, now())?;
            campaigns::log_sends(&tx, account, 1)?;
        }
        Err(SendError::Unknown(e)) => {
            let text = t!("{e} Email mungkin sudah terkirim. Periksa folder Terkirim.", e);
            set("uncertain", Some(&text))?;
            campaigns::log_sends(&tx, account, 1)?;
        }
        Err(SendError::Refused(e)) => {
            let text = e.to_string();
            match classify(&e.detail) {
                Verdict::Limit => {
                    set("pending", None)?;
                    let note = t!("Penyedia menolak karena batas kirim. {text}", text);
                    campaigns::pause(&tx, id, Some(&note))?;
                }
                Verdict::Temporary if attempts <= RETRY.len() as i64 => {
                    set("pending", Some(&text))?;
                    tx.execute(
                        "UPDATE campaign_recipients SET next_at = ?2 WHERE id = ?1",
                        [recipient, now() + RETRY[(attempts - 1).max(0) as usize]],
                    )?;
                }
                Verdict::Address => {
                    set("failed", Some(&text))?;
                    add_event(&tx, recipient, "bounce")?;
                    contacts::suppress(&tx, &email, Status::Bounced)?;
                }
                Verdict::Temporary | Verdict::Refused => {
                    set("failed", Some(&text))?;
                }
            }
        }
    }
    // Jedanya berlaku untuk semua kampanye dari akun yang sama.
    let delay: i64 =
        tx.query_row("SELECT delay_seconds FROM campaigns WHERE id = ?1", [id], |r| r.get(0))?;
    tx.execute(
        "UPDATE campaigns SET next_at = max(coalesce(next_at, 0), ?2)
         WHERE account_id = ?1 AND status = 'running'",
        [account, now() + jitter(delay)],
    )?;
    complete(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Jeda acak sampai 20% lebih cepat atau lebih lambat, dengan rata-rata tetap.
fn jitter(delay: i64) -> i64 {
    let mut random = [0u8; 2];
    let _ = getrandom::fill(&mut random);
    let spread = delay / 5;
    delay - spread + i64::from(u16::from_le_bytes(random)) % (2 * spread + 1)
}

/// Berhenti otomatis jika terlalu banyak yang gagal (KP-10).
fn should_stop(conn: &Connection, c: &Campaign) -> Result<Option<String>> {
    let t = c.tally;
    let problems = t.failed + t.uncertain;
    let tried = t.sent + problems;
    if tried >= 50 && t.bounced * 20 > tried && problems > c.accepted {
        return Ok(Some(t!(
            "Dihentikan otomatis karena {bounced} dari {tried} email bounce, lebih dari 5%. Periksa \
             sumber daftar kontaknya sebelum melanjutkan.",
            tried,
            bounced = t.bounced
        )));
    }
    if problems < c.accepted + FAILED_IN_A_ROW {
        return Ok(None);
    }
    let recent: i64 = conn.query_row(
        "SELECT count(*) FROM (SELECT status FROM campaign_recipients
             WHERE campaign_id = ?1 AND attempts > 0 AND status IN ('sent', 'failed', 'uncertain')
             ORDER BY id DESC LIMIT ?2) WHERE status <> 'sent'",
        [c.id, FAILED_IN_A_ROW],
        |r| r.get(0),
    )?;
    Ok((recent >= FAILED_IN_A_ROW).then(|| {
        t!(
            "Dihentikan otomatis karena {FAILED_IN_A_ROW} email terakhir gagal. Lihat \
             keterangan pada penerima yang gagal sebelum melanjutkan.",
            FAILED_IN_A_ROW
        )
    }))
}

fn not_connected(inner: &Inner, id: i64, account: i64, error: &Error) -> Result<()> {
    let needs_login = matches!(error, Error::Net(e) if e.needs_login());
    {
        let db = inner.db();
        if needs_login {
            accounts::set_state(db.conn(), account, "auth", Some(&error.to_string()))?;
            let note = t!("Login akun pengirim ditolak. Login ulang, lalu lanjutkan kampanye ini.");
            campaigns::pause(db.conn(), id, Some(note))?;
        } else {
            let answer = matches!(error, Error::Net(e) if e.is_answer());
            let pause = if answer { 10 * OFFLINE_WAIT } else { OFFLINE_WAIT };
            let note = t!(
                "Belum bisa tersambung ke server pengirim. Dicoba lagi otomatis. {error}",
                error
            );
            wait(db.conn(), id, now() + pause, Some(&note))?;
        }
    }
    if needs_login {
        inner.emit(Event::Accounts);
    }
    inner.emit(Event::Campaigns);
    Ok(())
}

/// Email tes ke akun sendiri. Tidak masuk antrean, jadi hasilnya langsung diketahui.
pub(crate) async fn send_test(inner: &Inner, campaign: i64, to: i64) -> Result<()> {
    let (account, message) = campaigns::test_message(inner.db().conn(), campaign, to)?;
    let open = |login| async move { smtp::login(&login).await };
    let (_, mut smtp) = oauth::connect(inner, account, open).await?;
    let result = smtp.send(message.envelope(), &message.formatted()).await;
    smtp.quit().await;
    match result {
        Ok(()) => campaigns::log_sends(inner.db().conn(), account, 1),
        Err(SendError::Refused(e) | SendError::Unknown(e)) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_stays_close_to_the_chosen_delay() {
        for _ in 0..500 {
            assert!((36..=54).contains(&jitter(45)));
        }
        assert_eq!(jitter(0), 0);
    }
}
