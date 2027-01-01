//! Kampanye: isi, penerima, pemeriksaan, dan angka laporan (KP-1 sampai KP-11, OT-2).
//! Pengirimannya ada di `engine`.

use std::{collections::HashMap, path::Path};

use lettre::message::Mailbox;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    accounts::{self, Account},
    address, blocks,
    contacts::{self, Contact, PAGE_SIZE, Status},
    html,
    import::{self, Cell},
    lang,
    outbox::{self, Draft, Format, Unsubscribe},
    parse::clean_line,
    segments,
    spam::{self, Spam},
    store::now,
    t,
};

pub(crate) const DAY: i64 = 86_400;
const MAX_FOLLOW_DAYS: i64 = 30;
/// Lampiran di atas ini sering membuat email massal dianggap spam.
const LARGE_FILE: i64 = 2 * 1024 * 1024;
/// Panjang kode acak: "xt" dan 32 angka heksadesimal.
pub(crate) const CODE_LENGTH: usize = 34;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Audience {
    pub all: bool,
    pub lists: Vec<i64>,
    pub tags: Vec<String>,
    pub segments: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignInput {
    pub id: i64,
    pub name: String,
    pub account_id: i64,
    pub audience: Audience,
    pub daily_limit: i64,
    pub delay_seconds: i64,
    /// Kosong berarti langsung setelah disetujui.
    pub scheduled_at: Option<i64>,
    /// Subjek kedua untuk diuji. Kosong berarti semua menerima subjek yang sama.
    #[serde(default)]
    pub subject_b: String,
    /// Kirim follow-up ke yang belum membalas setelah sekian hari. 0 berarti tidak.
    #[serde(default)]
    pub follow_days: i64,
}

/// Jumlah penerima per keadaan. Keadaan pengiriman saling lepas dan jumlahnya `total`.
/// Bounce adalah bagian dari `failed`; balasan dan berhenti langganan bagian dari `sent`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub total: i64,
    pub pending: i64,
    pub sending: i64,
    pub sent: i64,
    pub failed: i64,
    pub skipped: i64,
    pub uncertain: i64,
    pub bounced: i64,
    pub replied: i64,
    pub unsubscribed: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    pub id: i64,
    pub name: String,
    pub account_id: Option<i64>,
    pub sender: String,
    pub content_id: Option<i64>,
    pub status: String,
    pub audience: Audience,
    pub daily_limit: i64,
    pub delay_seconds: i64,
    pub scheduled_at: Option<i64>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub next_at: Option<i64>,
    pub note: Option<String>,
    pub updated_at: i64,
    pub tally: Tally,
    /// Perkiraan selesai, selama masih ada yang menunggu.
    pub estimate: Option<i64>,
    pub subject_b: String,
    pub follow_days: i64,
    /// Diisi pada kampanye follow-up: kampanye pertamanya.
    pub parent_id: Option<i64>,
    pub follow_up: Option<FollowUp>,
    /// Hasil uji A/B, jika dipakai dan sudah mulai.
    pub test: Option<SubjectTest>,
    #[serde(skip)]
    pub(crate) accepted: i64,
}

/// Kampanye anak yang berisi email follow-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowUp {
    pub id: i64,
    pub content_id: Option<i64>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Variant {
    pub subject: String,
    pub tally: Tally,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubjectTest {
    pub a: Variant,
    pub b: Variant,
    /// `a` atau `b`, hanya jika perbedaan balasannya cukup jelas.
    pub better: Option<&'static str>,
}

/// Definisi tiap angka, dipakai bersama oleh ringkasan, laporan, dan saringan log
/// penerima, supaya ketiganya selalu sama.
const STATES: [(&str, &str); 9] = [
    ("pending", "r.status = 'pending'"),
    ("sending", "r.status = 'sending'"),
    ("sent", "r.status = 'sent'"),
    ("failed", "r.status = 'failed'"),
    ("skipped", "r.status = 'skipped'"),
    ("uncertain", "r.status = 'uncertain'"),
    (
        "bounced",
        "EXISTS (SELECT 1 FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind = 'bounce')",
    ),
    (
        "replied",
        "EXISTS (SELECT 1 FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind = 'reply')",
    ),
    (
        "unsubscribed",
        "EXISTS (SELECT 1 FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind = 'unsubscribe')",
    ),
];

pub(crate) fn tally(conn: &Connection, campaign: i64) -> Result<Tally> {
    tally_of(conn, campaign, None)
}

fn tally_of(conn: &Connection, campaign: i64, variant: Option<&str>) -> Result<Tally> {
    let columns: Vec<String> =
        STATES.iter().map(|(_, sql)| format!("count(*) FILTER (WHERE {sql})")).collect();
    let sql = format!(
        "SELECT count(*), {} FROM campaign_recipients r WHERE r.campaign_id = ?1
             AND (?2 IS NULL OR r.variant = ?2)",
        columns.join(", ")
    );
    Ok(conn.prepare_cached(&sql)?.query_row(params![campaign, variant], |r| {
        Ok(Tally {
            total: r.get(0)?,
            pending: r.get(1)?,
            sending: r.get(2)?,
            sent: r.get(3)?,
            failed: r.get(4)?,
            skipped: r.get(5)?,
            uncertain: r.get(6)?,
            bounced: r.get(7)?,
            replied: r.get(8)?,
            unsubscribed: r.get(9)?,
        })
    })?)
}

const COLUMNS: &str = "id, name, account_id, sender, content_id, status, audience, daily_limit, \
     delay_seconds, scheduled_at, started_at, finished_at, next_at, note, updated_at, accepted, \
     subject_b, follow_days, parent_id";

fn from_row(r: &Row) -> rusqlite::Result<Campaign> {
    Ok(Campaign {
        id: r.get(0)?,
        name: r.get(1)?,
        account_id: r.get(2)?,
        sender: r.get(3)?,
        content_id: r.get(4)?,
        status: r.get(5)?,
        audience: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
        daily_limit: r.get(7)?,
        delay_seconds: r.get(8)?,
        scheduled_at: r.get(9)?,
        started_at: r.get(10)?,
        finished_at: r.get(11)?,
        next_at: r.get(12)?,
        note: r.get(13)?,
        updated_at: r.get(14)?,
        accepted: r.get(15)?,
        tally: Tally::default(),
        estimate: None,
        subject_b: r.get(16)?,
        follow_days: r.get(17)?,
        parent_id: r.get(18)?,
        follow_up: None,
        test: None,
    })
}

fn complete(conn: &Connection, mut c: Campaign) -> Result<Campaign> {
    c.tally = tally(conn, c.id)?;
    let waiting = c.tally.pending + c.tally.sending;
    if waiting > 0
        && let Some(account) = c.account_id
        && ["scheduled", "running", "paused"].contains(&c.status.as_str())
    {
        let start = c.next_at.or(c.scheduled_at).unwrap_or(0).max(now());
        let log = recent_sends(conn, account)?;
        let mut end = estimate(waiting, c.daily_limit, c.delay_seconds, start, &log);
        if c.parent_id.is_some() {
            // Tiap follow-up menunggu harinya sendiri.
            let last: Option<i64> = conn.query_row(
                "SELECT max(next_at) FROM campaign_recipients
                 WHERE campaign_id = ?1 AND status = 'pending'",
                [c.id],
                |r| r.get(0),
            )?;
            end = end.max(last.unwrap_or(0));
        }
        c.estimate = Some(end);
    }
    c.follow_up = child(conn, c.id)?;
    if !c.subject_b.is_empty() && c.tally.total > 0 {
        let subject =
            |id| conn.query_row("SELECT subject FROM outbox WHERE id = ?1", [id], |r| r.get(0));
        let a = c.content_id.map(subject).and_then(|s| s.optional().transpose()).transpose()?;
        let a = Variant { subject: a.unwrap_or_default(), tally: tally_of(conn, c.id, Some("a"))? };
        let b = Variant { subject: c.subject_b.clone(), tally: tally_of(conn, c.id, Some("b"))? };
        let better = better(&a.tally, &b.tally);
        c.test = Some(SubjectTest { a, b, better });
    }
    Ok(c)
}

fn child(conn: &Connection, parent: i64) -> Result<Option<FollowUp>> {
    Ok(conn
        .prepare_cached("SELECT id, content_id, status FROM campaigns WHERE parent_id = ?1")?
        .query_row([parent], |r| {
            Ok(FollowUp { id: r.get(0)?, content_id: r.get(1)?, status: r.get(2)? })
        })
        .optional()?)
}

/// Uji dua proporsi atas balasan, dengan keyakinan 95%. Tanpa server, hanya balasan yang
/// bisa diukur. Data yang terlalu sedikit tidak pernah menghasilkan pemenang.
fn better(a: &Tally, b: &Tally) -> Option<&'static str> {
    let (sent_a, sent_b) = (a.sent as f64, b.sent as f64);
    let replies = (a.replied + b.replied) as f64;
    let rate = replies / (sent_a + sent_b);
    // Syarat umum uji ini: minimal lima balasan dan lima bukan balasan di tiap kelompok.
    let smallest = sent_a.min(sent_b);
    if replies == 0.0 || smallest * rate < 5.0 || smallest * (1.0 - rate) < 5.0 {
        return None;
    }
    let spread = (rate * (1.0 - rate) * (1.0 / sent_a + 1.0 / sent_b)).sqrt();
    let z = (a.replied as f64 / sent_a - b.replied as f64 / sent_b) / spread;
    (z.abs() >= 1.96).then_some(if z > 0.0 { "a" } else { "b" })
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Campaign> {
    let sql = format!("SELECT {COLUMNS} FROM campaigns WHERE id = ?1");
    let found = conn.prepare_cached(&sql)?.query_row([id], from_row).optional()?;
    complete(conn, found.ok_or(Error::NotFound)?)
}

pub(crate) fn list(conn: &Connection) -> Result<Vec<Campaign>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM campaigns
         WHERE parent_id IS NULL OR status <> 'draft' ORDER BY id DESC"
    );
    let found = conn
        .prepare_cached(&sql)?
        .query_map([], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    found.into_iter().map(|c| complete(conn, c)).collect()
}

// ---------------------------------------------------------------- perkiraan waktu

/// Waktu tiap email dari akun ini dalam 24 jam terakhir, dari yang paling lama.
pub(crate) fn recent_sends(conn: &Connection, account: i64) -> Result<Vec<i64>> {
    let mut stmt = conn
        .prepare_cached("SELECT at FROM send_log WHERE account_id = ?1 AND at > ?2 ORDER BY at")?;
    let rows = stmt.query_map([account, now() - DAY], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn log_sends(conn: &Connection, account: i64, count: usize) -> Result<()> {
    conn.execute("DELETE FROM send_log WHERE at < ?1", [now() - 7 * DAY])?;
    for _ in 0..count {
        conn.prepare_cached("INSERT INTO send_log (account_id, at) VALUES (?1, ?2)")?
            .execute([account, now()])?;
    }
    Ok(())
}

/// Kapan batas harian membolehkan satu email lagi. `None` jika sekarang sudah boleh.
/// Yang dihitung adalah 24 jam terakhir, jadi sehari penuh setelah email pertama kemarin
/// pengiriman lanjut pada jam yang sama (PRD bagian 5 nomor 7).
pub(crate) fn limited_until(log: &[i64], limit: i64) -> Option<i64> {
    let limit = limit.max(1) as usize;
    log.len().checked_sub(limit).map(|oldest| log[oldest] + DAY)
}

/// (hari penuh sebelum hari terakhir) + (sisa email hari terakhir x jeda), PRD bagian 5.
/// `log` adalah email yang sudah terkirim dan ikut memakai batas harian.
fn estimate(count: i64, limit: i64, delay: i64, start: i64, log: &[i64]) -> i64 {
    let limit = limit.max(1);
    // Jeda panjang bisa membuat batas harian tidak pernah tercapai.
    let pace = start + count * delay;
    let used: Vec<i64> = log.iter().copied().filter(|at| *at > start - DAY).collect();
    let left = (limit - used.len() as i64).max(0);
    let (mut count, mut from) = (count, start);
    if count > left {
        count -= left;
        // Yang terpakai baru longgar sehari setelah email tertuanya.
        from = used.first().copied().unwrap_or(start) + DAY;
    }
    let days = (count - 1).max(0) / limit;
    (from + days * DAY + (count - days * limit) * delay).max(pace)
}

// ---------------------------------------------------------------- menyusun

pub(crate) fn create(conn: &Connection) -> Result<i64> {
    let account = accounts::list(conn)?
        .into_iter()
        .next()
        .ok_or_else(|| Error::invalid(t!("Tambahkan akun email lebih dulu.")))?;
    let tx = conn.unchecked_transaction()?;
    let content = new_content(&tx, account.id)?;
    tx.execute(
        "INSERT INTO campaigns (name, account_id, sender, content_id, audience, daily_limit,
             delay_seconds, created_at, updated_at) VALUES ('', ?1, ?2, ?3, '{}', 300, 45, ?4, ?4)",
        params![account.id, account.email, content, now()],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

fn new_content(conn: &Connection, account: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO outbox (account_id, kind, format, updated_at) VALUES (?1, 'campaign', 'rich', ?2)",
        [account, now()],
    )?;
    Ok(conn.last_insert_rowid())
}

fn draft_only(conn: &Connection, id: i64) -> Result<Campaign> {
    let campaign = get(conn, id)?;
    match campaign.status.as_str() {
        "draft" => Ok(campaign),
        _ => Err(Error::invalid(t!(
            "Kampanye ini sudah dijadwalkan atau dikirim, jadi tidak bisa diubah."
        ))),
    }
}

pub(crate) fn save(conn: &Connection, c: &CampaignInput) -> Result<()> {
    let before = draft_only(conn, c.id)?;
    if before.parent_id.is_some() {
        return Err(Error::invalid(t!("Atur follow-up lewat kampanye pertamanya.")));
    }
    if !(0..=MAX_FOLLOW_DAYS).contains(&c.follow_days) {
        return Err(Error::invalid(t!("Follow-up harus antara 1 dan 30 hari.")));
    }
    let account = accounts::get(conn, c.account_id)?;
    if !(1..=10_000).contains(&c.daily_limit) {
        return Err(Error::invalid(t!("Batas harian harus antara 1 dan 10.000 email.")));
    }
    if !(5..=3600).contains(&c.delay_seconds) {
        return Err(Error::invalid(t!("Jeda antar email harus antara 5 dan 3.600 detik.")));
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE campaigns SET name = ?2, account_id = ?3, sender = ?4, audience = ?5,
             daily_limit = ?6, delay_seconds = ?7, scheduled_at = ?8, updated_at = ?9,
             subject_b = ?10, follow_days = ?11 WHERE id = ?1",
        params![
            c.id,
            clean_line(&c.name),
            account.id,
            account.email,
            serde_json::to_string(&c.audience).expect("pilihan penerima selalu bisa ditulis"),
            c.daily_limit,
            c.delay_seconds,
            c.scheduled_at,
            now(),
            clean_line(&c.subject_b),
            c.follow_days
        ],
    )?;
    if c.follow_days > 0 && before.follow_up.is_none() {
        let content = new_content(&tx, account.id)?;
        tx.execute(
            "INSERT INTO campaigns (parent_id, name, account_id, sender, content_id, audience,
                 daily_limit, delay_seconds, created_at, updated_at)
             VALUES (?1, '', ?2, ?3, ?4, '{}', 1, 5, ?5, ?5)",
            params![c.id, account.id, account.email, content, now()],
        )?;
    }
    // Follow-up selalu memakai pengirim, batas, dan jeda kampanye pertamanya.
    tx.execute(
        "UPDATE campaigns SET name = p.name || ' (follow-up)', account_id = p.account_id,
             sender = p.sender, daily_limit = p.daily_limit, delay_seconds = p.delay_seconds
         FROM campaigns p WHERE campaigns.parent_id = p.id AND p.id = ?1",
        [c.id],
    )?;
    tx.execute(
        "UPDATE outbox SET account_id = ?2 WHERE id IN
             (SELECT content_id FROM campaigns WHERE id = ?1 OR parent_id = ?1)",
        params![c.id, account.id],
    )?;
    tx.commit()?;
    Ok(())
}

/// Hanya kampanye yang belum pernah berjalan. Yang sudah terkirim harus tetap ada, karena
/// kodenya dibutuhkan untuk mengenali permintaan berhenti langganan yang datang belakangan.
pub(crate) fn delete(conn: &Connection, id: i64) -> Result<()> {
    let campaign = draft_only(conn, id)?;
    if campaign.parent_id.is_some() {
        return Err(Error::invalid(t!("Atur follow-up lewat kampanye pertamanya.")));
    }
    let follow_up = campaign.follow_up.and_then(|f| f.content_id);
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM campaigns WHERE id = ?1", [id])?;
    tx.execute("DELETE FROM outbox WHERE id IN (?1, ?2)", [campaign.content_id, follow_up])?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- penerima

const AUDIENCE: &str = "(:all OR c.id IN (SELECT contact_id FROM list_members
             WHERE list_id IN (SELECT value FROM json_each(:lists)))
         OR c.id IN (SELECT contact_id FROM contact_tags
             WHERE tag IN (SELECT value FROM json_each(:tags)))
         OR EXISTS (SELECT 1 FROM segments g
             WHERE g.id IN (SELECT value FROM json_each(:segments)) AND {segment}))";

/// Kontak yang cocok beserta statusnya. Tiap kontak hanya muncul sekali.
fn matching(conn: &Connection, audience: &Audience) -> Result<Vec<(i64, String, Status)>> {
    let written = "daftar selalu bisa ditulis";
    let lists = serde_json::to_string(&audience.lists).expect(written);
    let tags = serde_json::to_string(&audience.tags).expect(written);
    let chosen = serde_json::to_string(&audience.segments).expect(written);
    let wanted = AUDIENCE.replace("{segment}", segments::MATCHES);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT c.id, c.email, s.reason FROM contacts c
         LEFT JOIN suppressions s ON s.email = c.email WHERE {wanted} ORDER BY c.id"
    ))?;
    let rows = stmt.query_map(
        named_params! { ":all": audience.all, ":lists": lists, ":tags": tags,
        ":segments": chosen },
        |r| {
            let reason: Option<String> = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, Status::from_db(reason.as_deref())))
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct AudienceSize {
    pub active: i64,
    pub unsubscribed: i64,
    pub bounced: i64,
}

pub(crate) fn audience_size(conn: &Connection, audience: &Audience) -> Result<AudienceSize> {
    let mut size = AudienceSize::default();
    for (_, _, status) in matching(conn, audience)? {
        match status {
            Status::Active => size.active += 1,
            Status::Unsubscribed => size.unsubscribed += 1,
            Status::Bounced => size.bounced += 1,
        }
    }
    Ok(size)
}

// ---------------------------------------------------------------- variabel

pub(crate) const VARIABLES: [&str; 5] = ["nama", "email", "perusahaan", "jabatan", "telepon"];

fn value<'a>(contact: &'a Contact, name: &str) -> Option<&'a str> {
    Some(match name {
        "nama" => &contact.name,
        "email" => &contact.email,
        "perusahaan" => &contact.company,
        "jabatan" => &contact.title,
        "telepon" => &contact.phone,
        _ => return None,
    })
}

/// Memotong teks menjadi potongan biasa dan variabel `{{nama|pengganti}}`.
fn pieces(text: &str) -> Vec<std::result::Result<&str, (String, Option<&str>)>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((inside, tail)) = after.split_once("}}") else { break };
        out.push(Ok(before));
        let (name, fallback) = match inside.split_once('|') {
            Some((name, fallback)) => (name, Some(fallback.trim())),
            None => (inside, None),
        };
        // Editor bisa menyimpan spasi sebagai &nbsp;.
        let name = name.replace("&nbsp;", " ").replace('\u{a0}', " ").trim().to_lowercase();
        // Nama Inggris berlaku di kedua bahasa, supaya kampanye tidak rusak saat bahasa diganti.
        let name = match name.as_str() {
            "name" => "nama".to_owned(),
            "company" => "perusahaan".to_owned(),
            "title" => "jabatan".to_owned(),
            "phone" => "telepon".to_owned(),
            _ => name,
        };
        out.push(Err((name, fallback)));
        rest = tail;
    }
    out.push(Ok(rest));
    out
}

/// `is_html`: teksnya HTML, jadi data kontak harus diamankan. Nilai pengganti ditulis
/// pengguna di HTML yang sama, jadi sudah dalam bentuk HTML.
fn fill(text: &str, contact: &Contact, is_html: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in pieces(text) {
        match piece {
            Ok(plain) => out.push_str(plain),
            Err((name, fallback)) => match value(contact, &name).map(clean_line) {
                Some(v) if !v.is_empty() && is_html => out.push_str(&html::escape(&v)),
                Some(v) if !v.is_empty() => out.push_str(&v),
                _ => out.push_str(fallback.unwrap_or_default()),
            },
        }
    }
    out
}

fn personalise(draft: &mut Draft, contact: &Contact) {
    draft.subject = fill(&draft.subject, contact, false);
    draft.body = match draft.format {
        Format::Text => fill(&draft.body, contact, false),
        _ => {
            draft.html = fill(&draft.html, contact, true);
            html::to_text(&draft.html)
        }
    };
}

// ---------------------------------------------------------------- pemeriksaan

#[derive(Debug, Clone, Serialize)]
pub struct MissingValue {
    pub name: String,
    /// Penerima yang datanya kosong, padahal tidak ada nilai pengganti.
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub audience: AudienceSize,
    /// Harus diperbaiki sebelum bisa dikirim.
    pub problems: Vec<String>,
    pub missing: Vec<MissingValue>,
    /// Nama dan ukuran lampiran yang disarankan diperkecil.
    pub large_files: Vec<(String, i64)>,
    pub estimate: Option<i64>,
    /// Perkiraan risiko spam. `None` selama isinya masih kosong.
    pub spam: Option<Spam>,
    /// Penerima yang domain emailnya tampak salah ketik.
    pub mistyped: i64,
}

/// Variabel yang dipakai, dan apakah ada yang tanpa nilai pengganti.
fn note_variables(used: &mut HashMap<String, bool>, text: &str) {
    for piece in pieces(text) {
        if let Err((name, fallback)) = piece {
            *used.entry(name).or_default() |= fallback.is_none_or(str::is_empty);
        }
    }
}

fn source(draft: &Draft) -> &str {
    if draft.format == Format::Text { &draft.body } else { &draft.html }
}

fn is_blank(draft: &Draft) -> bool {
    draft.body.trim().is_empty()
        && (draft.images.is_empty() || !draft.html.to_lowercase().contains("<img"))
}

fn unfinished(draft: &Draft) -> Vec<String> {
    match draft.blocks.is_empty() {
        true => Vec::new(),
        false => blocks::parse(&draft.blocks).map(|d| blocks::unfinished(&d)).unwrap_or_default(),
    }
}

pub(crate) fn review(conn: &Connection, id: i64) -> Result<Review> {
    let c = get(conn, id)?;
    let mut problems = Vec::new();
    let recipients = matching(conn, &c.audience)?;
    let audience = audience_size(conn, &c.audience)?;
    if c.name.is_empty() {
        problems.push(t!("Isi nama kampanye.").to_owned());
    }
    if audience.active == 0 {
        problems.push(t!("Belum ada kontak aktif yang dipilih sebagai penerima.").to_owned());
    }
    if c.scheduled_at.is_some_and(|at| at <= now()) {
        problems.push(t!("Waktu yang dijadwalkan sudah lewat.").to_owned());
    }
    let (mut missing, mut large_files, mut spam) = (Vec::new(), Vec::new(), None);
    let is_active = |r: &&(i64, String, Status)| r.2 == Status::Active;
    let mistyped =
        recipients.iter().filter(is_active).filter(|r| address::looks_mistyped(&r.1)).count()
            as i64;
    match c.content_id.map(|id| outbox::get(conn, id)).transpose()? {
        None => problems.push(t!("Isi email kampanye ini sudah tidak ada.").to_owned()),
        Some(draft) => {
            if draft.subject.trim().is_empty() {
                problems.push(t!("Isi subjek email.").to_owned());
            }
            if is_blank(&draft) {
                problems.push(t!("Isi email masih kosong.").to_owned());
            }
            problems.extend(unfinished(&draft));
            let mut subjects = vec![draft.subject.as_str()];
            if !c.subject_b.is_empty() {
                if clean_line(&draft.subject).eq_ignore_ascii_case(&c.subject_b) {
                    problems
                        .push(t!("Subjek A dan B sama. Bedakan, atau matikan uji A/B.").to_owned());
                }
                subjects.push(&c.subject_b);
            }
            if !(is_blank(&draft) && draft.subject.trim().is_empty()) {
                let html = if draft.format == Format::Text { "" } else { &draft.html };
                spam = Some(spam::check(&subjects, html, &draft.body));
            }
            // Variabel yang sama bisa muncul dengan dan tanpa nilai pengganti.
            let mut used: HashMap<String, bool> = HashMap::new();
            for text in subjects.into_iter().chain([source(&draft)]) {
                note_variables(&mut used, text);
            }
            if c.follow_days > 0 {
                let content = c.follow_up.as_ref().and_then(|f| f.content_id);
                match content.map(|id| outbox::get(conn, id)).transpose()? {
                    Some(follow) if !is_blank(&follow) => {
                        note_variables(&mut used, source(&follow));
                        let found = unfinished(&follow).into_iter();
                        problems.extend(found.map(|p| format!("Follow-up: {p}")));
                    }
                    _ => problems.push(t!("Isi email follow-up masih kosong.").to_owned()),
                }
            }
            for name in used.keys().filter(|n| !VARIABLES.contains(&n.as_str())) {
                let name = html::to_text(name);
                problems
                    .push(t!("Variabel {name} tidak dikenal.", name = format!("{{{{{name}}}}}")));
            }
            let mut needed: Vec<&str> =
                VARIABLES.into_iter().filter(|n| used.get(*n) == Some(&true)).collect();
            needed.retain(|n| *n != "email");
            let mut empty: HashMap<&str, i64> = HashMap::new();
            if !needed.is_empty() {
                for (contact, _, status) in &recipients {
                    if *status == Status::Active {
                        let contact = contacts::get(conn, *contact)?;
                        for name in &needed {
                            let blank = value(&contact, name).is_none_or(|v| v.trim().is_empty());
                            *empty.entry(name).or_default() += i64::from(blank);
                        }
                    }
                }
            }
            missing = needed
                .into_iter()
                .filter_map(|n| Some((n, *empty.get(n)?)).filter(|(_, count)| *count > 0))
                .map(|(name, count)| MissingValue { name: lang::text(name).to_owned(), count })
                .collect();
            large_files = draft
                .attachments
                .into_iter()
                .filter(|f| f.size > LARGE_FILE)
                .map(|f| (f.filename, f.size))
                .collect();
        }
    }
    let estimate = match c.account_id {
        Some(account) if audience.active > 0 => {
            let start = c.scheduled_at.unwrap_or(0).max(now());
            let log = recent_sends(conn, account)?;
            Some(estimate(audience.active, c.daily_limit, c.delay_seconds, start, &log))
        }
        _ => None,
    };
    Ok(Review { audience, problems, missing, large_files, estimate, spam, mistyped })
}

// ---------------------------------------------------------------- memulai dan menghentikan

fn random_code() -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Random)?;
    Ok(random.iter().fold("xt".to_owned(), |code, b| code + &format!("{b:02x}")))
}

/// Versi subjek untuk tiap penerima: acak di dalam tiap pasangan, jadi jumlahnya selalu
/// berimbang dan urutan kontak tidak memengaruhi hasilnya.
fn random_variants(count: usize) -> Result<Vec<&'static str>> {
    let mut random = vec![0u8; count.div_ceil(2)];
    getrandom::fill(&mut random).map_err(|_| Error::Random)?;
    Ok((0..count)
        .map(|i| if (random[i / 2] & 1 == 1) == (i % 2 == 0) { "a" } else { "b" })
        .collect())
}

/// Seluruh antrean tersimpan di sini, sebelum email pertama dikirim (PRD bagian 5 nomor 1).
pub(crate) fn start(conn: &Connection, id: i64) -> Result<()> {
    let campaign = draft_only(conn, id)?;
    if campaign.parent_id.is_some() {
        return Err(Error::invalid(t!("Atur follow-up lewat kampanye pertamanya.")));
    }
    if let Some(problem) = review(conn, id)?.problems.into_iter().next() {
        return Err(Error::Invalid(problem));
    }
    let scheduled = campaign.scheduled_at.is_some();
    if !scheduled && let Some(reason) = inbox_not_ready(conn, campaign.account_id)? {
        return Err(Error::invalid(t!("Kampanye belum bisa dimulai. {reason}", reason)));
    }
    let tx = conn.unchecked_transaction()?;
    let mut recipients = matching(&tx, &campaign.audience)?;
    recipients.retain(|(_, _, status)| *status == Status::Active);
    let variants = match campaign.subject_b.is_empty() {
        true => vec!["a"; recipients.len()],
        false => random_variants(recipients.len())?,
    };
    for ((contact, email, _), variant) in recipients.into_iter().zip(variants) {
        tx.prepare_cached(
            "INSERT INTO campaign_recipients (campaign_id, contact_id, email, code, variant)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![id, contact, email, random_code()?, variant])?;
    }
    tx.execute(
        "UPDATE campaigns SET status = ?2, started_at = iif(?2 = 'running', ?3, NULL),
             note = NULL, next_at = NULL, updated_at = ?3 WHERE id = ?1",
        params![id, if scheduled { "scheduled" } else { "running" }, now()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Menjadwalkan follow-up setelah email pertama terkirim. Dipanggil dalam transaksi yang
/// sama dengan pencatatan hasil kirimnya, supaya tidak ada yang terlewat.
pub(crate) fn plan_follow_up(conn: &Connection, recipient: i64) -> Result<()> {
    let found: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT f.id, f.status, k.follow_days FROM campaign_recipients r
             JOIN campaigns k ON k.id = r.campaign_id JOIN campaigns f ON f.parent_id = k.id
             WHERE r.id = ?1 AND k.follow_days > 0 AND f.status <> 'cancelled'",
            [recipient],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((follow_up, status, days)) = found else { return Ok(()) };
    let at = now() + days * DAY;
    conn.execute(
        "INSERT INTO campaign_recipients (campaign_id, contact_id, email, variant, code, next_at)
         SELECT ?2, contact_id, email, variant, ?3, ?4 FROM campaign_recipients WHERE id = ?1
         ON CONFLICT (campaign_id, email) DO UPDATE SET next_at = excluded.next_at
             WHERE status = 'pending'",
        params![recipient, follow_up, random_code()?, at],
    )?;
    if ["draft", "done"].contains(&status.as_str()) {
        conn.execute(
            "UPDATE campaigns SET status = 'running', started_at = coalesce(started_at, ?2),
                 finished_at = NULL, next_at = ?3, note = ?4, updated_at = ?2 WHERE id = ?1",
            params![follow_up, now(), at, follow_up_waits()],
        )?;
    }
    Ok(())
}

pub(crate) fn follow_up_waits() -> &'static str {
    t!("Menunggu waktu follow-up. Yang membalas lebih dulu tidak dikirimi.")
}

/// Alasan seorang penerima tidak perlu follow-up lagi.
pub(crate) enum FollowUpCheck {
    Send,
    Later,
    Skip(&'static str),
}

/// Diperiksa tepat sebelum follow-up dikirim.
pub(crate) fn check_follow_up(
    conn: &Connection,
    parent: i64,
    email: &str,
) -> Result<FollowUpCheck> {
    let found: Option<(String, i64, bool, bool, bool)> = conn
        .prepare_cached(
            "SELECT r.status, coalesce(r.sent_at, 0),
                 EXISTS (SELECT 1 FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind = 'reply'),
                 EXISTS (SELECT 1 FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind <> 'reply'),
                 EXISTS (SELECT 1 FROM messages m JOIN folders f ON f.id = m.folder_id
                     WHERE m.from_addr = r.email COLLATE NOCASE AND m.date >= r.sent_at
                         AND f.role NOT IN ('sent', 'drafts', 'junk'))
             FROM campaign_recipients r WHERE r.campaign_id = ?1 AND r.email = ?2",
        )?
        .query_row(params![parent, email], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?;
    Ok(match found {
        Some((status, ..)) if ["pending", "sending"].contains(&status.as_str()) => {
            FollowUpCheck::Later
        }
        Some((_, _, true, _, _)) => FollowUpCheck::Skip(t!("Sudah membalas.")),
        Some((_, _, _, true, _)) => {
            FollowUpCheck::Skip(t!("Email pertamanya bounce atau orangnya berhenti langganan."))
        }
        Some((status, ..)) if status != "sent" => {
            FollowUpCheck::Skip(t!("Email pertamanya tidak terkirim."))
        }
        Some((.., true)) => FollowUpCheck::Skip(t!("Sudah mengirim email baru setelah kampanye.")),
        Some(_) => FollowUpCheck::Send,
        None => FollowUpCheck::Skip(t!("Tidak ada di kampanye pertamanya.")),
    })
}

/// Permintaan berhenti langganan datang lewat email. Selama inbox yang menerimanya belum
/// tersinkron, permintaan terbaru belum diketahui, jadi tidak boleh ada yang dikirim (UB-3).
pub(crate) fn inbox_not_ready(conn: &Connection, sender: Option<i64>) -> Result<Option<String>> {
    let waiting: Option<String> = conn
        .query_row(
            "SELECT email FROM accounts WHERE (id = ?1 OR id IN (SELECT account_id FROM campaigns
                 WHERE account_id IS NOT NULL AND started_at IS NOT NULL))
                 AND (state <> 'ok' OR coalesce(last_sync, 0) < ?2)
             ORDER BY id <> ?1 LIMIT 1",
            params![sender, now() - 15 * 60],
            |r| r.get(0),
        )
        .optional()?;
    Ok(waiting.map(|email| {
        t!(
            "Inbox {email} belum tersinkron, jadi permintaan berhenti langganan terbaru \
             belum bisa dibaca.",
            email
        )
    }))
}

pub(crate) fn pause(conn: &Connection, id: i64, note: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE campaigns SET status = 'paused', note = ?2, updated_at = ?3
         WHERE id = ?1 AND status = 'running'",
        params![id, note, now()],
    )?;
    Ok(())
}

pub(crate) fn resume(conn: &Connection, id: i64) -> Result<()> {
    let tally = tally(conn, id)?;
    let changed = conn.execute(
        "UPDATE campaigns SET status = 'running', note = NULL, next_at = NULL, accepted = ?2,
             updated_at = ?3 WHERE id = ?1 AND status = 'paused'",
        params![id, tally.failed + tally.uncertain, now()],
    )?;
    match changed {
        0 => Err(Error::invalid(t!("Kampanye ini tidak sedang dijeda."))),
        _ => Ok(()),
    }
}

/// Membatalkan jadwal mengembalikannya menjadi draf, karena belum ada yang terkirim.
pub(crate) fn cancel(conn: &Connection, id: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let campaign = get(&tx, id)?;
    match campaign.status.as_str() {
        "scheduled" => {
            tx.execute("DELETE FROM campaign_recipients WHERE campaign_id = ?1", [id])?;
            tx.execute(
                "UPDATE campaigns SET status = 'draft', note = NULL, updated_at = ?2 WHERE id = ?1",
                [id, now()],
            )?;
        }
        "running" | "paused" => {
            tx.execute(
                "UPDATE campaign_recipients SET status = 'skipped', error = 'Kampanye dibatalkan.'
                 WHERE status = 'pending' AND campaign_id IN
                     (SELECT id FROM campaigns WHERE id = ?1 OR parent_id = ?1)",
                [id],
            )?;
            // Follow-up yang belum pernah berjalan tetap draf, jadi tetap tersembunyi.
            tx.execute(
                "UPDATE campaigns SET status = 'cancelled', note = NULL, finished_at = ?2,
                     updated_at = ?2
                 WHERE id = ?1 OR (parent_id = ?1 AND status IN ('running', 'paused'))",
                [id, now()],
            )?;
            tx.execute("UPDATE campaigns SET follow_days = 0 WHERE id = ?1", [id])?;
        }
        _ => return Err(Error::invalid(t!("Kampanye ini tidak sedang berjalan."))),
    }
    tx.commit()?;
    Ok(())
}

/// Keputusan pengguna untuk penerima yang tidak pasti atau gagal (PRD bagian 5 nomor 4).
pub(crate) fn resolve(conn: &Connection, recipient: i64, resend: bool) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let (campaign, status): (i64, String) = tx
        .query_row(
            "SELECT campaign_id, status FROM campaign_recipients WHERE id = ?1",
            [recipient],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    if status != "uncertain" {
        return Err(Error::invalid(t!("Status penerima ini sudah berubah.")));
    }
    if resend {
        if get(&tx, campaign)?.status == "cancelled" {
            return Err(Error::invalid(t!("Kampanye ini sudah dibatalkan.")));
        }
        tx.execute(
            "UPDATE campaign_recipients SET status = 'pending', error = NULL, next_at = 0 WHERE id = ?1",
            [recipient],
        )?;
        tx.execute(
            "UPDATE campaigns SET status = 'running', finished_at = NULL, next_at = NULL
             WHERE id = ?1 AND status = 'done'",
            [campaign],
        )?;
    } else {
        tx.execute(
            "UPDATE campaign_recipients SET status = 'sent', error = NULL,
                 sent_at = coalesce(sent_at, ?2) WHERE id = ?1",
            [recipient, now()],
        )?;
        plan_follow_up(&tx, recipient)?;
    }
    tx.commit()?;
    Ok(())
}

/// Akun yang masih dipakai kampanye terjadwal, berjalan, atau dijeda tidak boleh dihapus, karena
/// isi dan antreannya ikut hilang. Draf tidak menahan, lihat `release_drafts`.
pub(crate) fn check_account_free(conn: &Connection, account: i64) -> Result<()> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM campaigns WHERE account_id = ?1
                 AND status NOT IN ('draft', 'done', 'cancelled') ORDER BY id DESC LIMIT 1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    match name {
        None => Ok(()),
        Some(name) => Err(Error::invalid(t!(
            "Akun ini dipakai kampanye \"{name}\" yang belum selesai. Batalkan, hapus, atau \
             ganti pengirim kampanye itu dulu.",
            name
        ))),
    }
}

/// Draf kampanye milik akun yang akan dihapus berpindah ke akun lain. Jika tidak ada akun lain,
/// draf itu dihapus, dan isinya ikut terhapus bersama akunnya.
pub(crate) fn release_drafts(conn: &Connection, account: i64) -> Result<()> {
    const DRAFTS: &str = "SELECT id FROM campaigns
        WHERE account_id = ?1 AND status = 'draft' AND parent_id IS NULL";
    let other: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, email FROM accounts WHERE id <> ?1 ORDER BY id LIMIT 1",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((other, email)) = other else {
        conn.execute(&format!("DELETE FROM campaigns WHERE id IN ({DRAFTS})"), [account])?;
        return Ok(());
    };
    // Isi dulu, karena setelah pengirimnya berganti draf itu tidak lagi ditemukan lewat akunnya.
    conn.execute(
        &format!(
            "UPDATE outbox SET account_id = ?2 WHERE id IN (SELECT content_id FROM campaigns
                 WHERE id IN ({DRAFTS}) OR parent_id IN ({DRAFTS}))"
        ),
        params![account, other],
    )?;
    conn.execute(
        &format!(
            "UPDATE campaigns SET account_id = ?2, sender = ?3
                 WHERE id IN ({DRAFTS}) OR parent_id IN ({DRAFTS})"
        ),
        params![account, other, email],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- email untuk satu penerima

/// Isi kampanye dengan subjek untuk versi `a` atau `b`. Follow-up memakai subjek email
/// pertamanya, karena dikirim sebagai balasan di percakapan yang sama.
fn content(conn: &Connection, campaign: &Campaign, variant: &str) -> Result<Draft> {
    let gone = || Error::invalid(t!("Isi email kampanye ini sudah tidak ada."));
    let mut draft = outbox::get(conn, campaign.content_id.ok_or_else(gone)?)?;
    if let Some(parent) = campaign.parent_id {
        let first = content(conn, &get(conn, parent)?, variant)?.subject;
        let again = first.trim_start().to_lowercase().starts_with("re:");
        draft.subject = if again { first } else { format!("Re: {first}") };
    } else if variant == "b" && !campaign.subject_b.is_empty() {
        draft.subject.clone_from(&campaign.subject_b);
    }
    Ok(draft)
}

/// Email siap kirim untuk satu penerima, dengan cara berhenti langganan yang selalu ikut (UB-1).
pub(crate) fn message(
    conn: &Connection,
    campaign: &Campaign,
    contact: &Contact,
    code: &str,
    test: bool,
) -> Result<lettre::Message> {
    type First = (String, Option<String>);
    let first: Option<First> = conn
        .query_row(
            "SELECT r.variant, p.code FROM campaign_recipients r
             LEFT JOIN campaign_recipients p ON p.campaign_id = ?2 AND p.email = r.email
             WHERE r.code = ?1",
            params![code, campaign.parent_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (variant, first) = first.unwrap_or_else(|| ("a".into(), None));
    let mut draft = content(conn, campaign, &variant)?;
    let account = accounts::get(conn, draft.account_id)?;
    personalise(&mut draft, contact);
    if test {
        draft.subject = t!("[Tes] {subject}", subject = draft.subject);
    }
    let address = contact.email.parse().map_err(|_| Error::invalid(t!("Alamat tidak valid.")))?;
    let name = clean_line(&contact.name);
    draft.to = Mailbox::new((!name.is_empty()).then_some(name), address).to_string();
    let domain = account.email.rsplit_once('@').map_or("localhost", |(_, d)| d);
    let id = format!("{code}@{domain}");
    let refs = first.map(|code| format!("{code}@{domain}")).unwrap_or_default();
    let unsubscribe = unsubscribe(&account, code);
    outbox::assemble(conn, &draft, &account, &id, &refs, Some(&unsubscribe))
}

fn unsubscribe(account: &Account, code: &str) -> Unsubscribe {
    Unsubscribe {
        sender: account.name.clone(),
        email: account.email.clone(),
        subject: t!("Berhenti berlangganan {code}", code),
    }
}

/// Kontak contoh untuk pratinjau dan email tes: penerima pertama, atau data karangan.
fn sample(conn: &Connection, campaign: &Campaign) -> Result<Contact> {
    let audience = match campaign.parent_id {
        Some(parent) => get(conn, parent)?.audience,
        None => campaign.audience.clone(),
    };
    let first = matching(conn, &audience)?.into_iter().find(|m| m.2 == Status::Active);
    if let Some((id, _, _)) = first {
        return contacts::get(conn, id);
    }
    Ok(Contact {
        id: 0,
        name: "Budi Santoso".into(),
        email: "budi@contoh.id".into(),
        company: t!("PT Contoh").into(),
        title: t!("Manajer Umum").into(),
        phone: "0812 0000 0000".into(),
        notes: String::new(),
        consent: String::new(),
        last_contacted: None,
        status: Status::Active,
        status_at: None,
        tags: Vec::new(),
        lists: Vec::new(),
    })
}

/// Kode yang tidak pernah dimiliki penerima mana pun.
fn sample_code() -> String {
    format!("xt{}", "0".repeat(CODE_LENGTH - 2))
}

pub(crate) fn preview(conn: &Connection, id: i64, allow_remote: bool) -> Result<html::Document> {
    let campaign = get(conn, id)?;
    let mut draft = content(conn, &campaign, "a")?;
    let account = accounts::get(conn, draft.account_id)?;
    personalise(&mut draft, &sample(conn, &campaign)?);
    Ok(outbox::preview_of(&draft, &unsubscribe(&account, &sample_code()), allow_remote))
}

#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub name: String,
    pub email: String,
    pub subject: String,
}

pub(crate) fn preview_head(conn: &Connection, id: i64) -> Result<Sample> {
    let campaign = get(conn, id)?;
    let contact = sample(conn, &campaign)?;
    let draft = content(conn, &campaign, "a")?;
    let subject = fill(&draft.subject, &contact, false);
    Ok(Sample { name: contact.name, email: contact.email, subject })
}

/// Email tes ke salah satu akun sendiri, berisi data penerima pertama (KP-6).
pub(crate) fn test_message(conn: &Connection, id: i64, to: i64) -> Result<(i64, lettre::Message)> {
    let campaign = get(conn, id)?;
    let account = campaign.account_id.ok_or(Error::NotFound)?;
    let mut contact = sample(conn, &campaign)?;
    contact.email = accounts::get(conn, to)?.email;
    Ok((account, message(conn, &campaign, &contact, &sample_code(), true)?))
}

// ---------------------------------------------------------------- log penerima dan laporan

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecipientQuery {
    pub campaign: i64,
    pub search: String,
    /// Salah satu nama angka di `Tally`, atau kosong untuk semua.
    pub state: String,
    pub page: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub id: i64,
    pub contact_id: Option<i64>,
    pub name: String,
    pub email: String,
    pub company: String,
    pub status: String,
    pub error: Option<String>,
    pub sent_at: Option<i64>,
    pub bounced_at: Option<i64>,
    pub replied_at: Option<i64>,
    pub unsubscribed_at: Option<i64>,
    /// Versi subjek pada uji A/B.
    pub variant: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipientPage {
    pub rows: Vec<Recipient>,
    pub total: u32,
    pub page_size: u32,
}

fn recipient_rows(
    conn: &Connection,
    q: &RecipientQuery,
    limit: &str,
) -> Result<(Vec<Recipient>, u32)> {
    let state = match STATES.iter().find(|(name, _)| *name == q.state) {
        Some((_, sql)) => *sql,
        None if q.state.is_empty() => "1",
        None => return Err(Error::NotFound),
    };
    let from = format!(
        "FROM campaign_recipients r LEFT JOIN contacts c ON c.id = r.contact_id
         WHERE r.campaign_id = ?1 AND {state} AND (?2 = '' OR r.email LIKE ?2 ESCAPE '\\'
             OR c.name LIKE ?2 ESCAPE '\\' OR c.company LIKE ?2 ESCAPE '\\')"
    );
    let args = params![q.campaign, contacts::like(&q.search)];
    let total =
        conn.prepare_cached(&format!("SELECT count(*) {from}"))?.query_row(args, |r| r.get(0))?;
    let event = |kind: &str| {
        format!(
            "(SELECT at FROM campaign_events e WHERE e.recipient_id = r.id AND e.kind = '{kind}')"
        )
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT r.id, r.contact_id, coalesce(c.name, ''), r.email, coalesce(c.company, ''),
             r.status, r.error, r.sent_at, {}, {}, {}, r.variant {from}
         ORDER BY r.sent_at IS NULL, r.sent_at DESC, r.id {limit}",
        event("bounce"),
        event("reply"),
        event("unsubscribe"),
    ))?;
    let rows = stmt.query_map(args, |r| {
        Ok(Recipient {
            id: r.get(0)?,
            contact_id: r.get(1)?,
            name: r.get(2)?,
            email: r.get(3)?,
            company: r.get(4)?,
            status: r.get(5)?,
            error: r.get(6)?,
            sent_at: r.get(7)?,
            bounced_at: r.get(8)?,
            replied_at: r.get(9)?,
            unsubscribed_at: r.get(10)?,
            variant: r.get(11)?,
        })
    })?;
    Ok((rows.collect::<rusqlite::Result<_>>()?, total))
}

pub(crate) fn recipients(conn: &Connection, q: &RecipientQuery) -> Result<RecipientPage> {
    let skip = u64::from(q.page) * u64::from(PAGE_SIZE);
    let (rows, total) = recipient_rows(conn, q, &format!("LIMIT {PAGE_SIZE} OFFSET {skip}"))?;
    Ok(RecipientPage { rows, total, page_size: PAGE_SIZE })
}

pub(crate) fn status_label(r: &Recipient) -> &'static str {
    match r.status.as_str() {
        "failed" if r.bounced_at.is_some() => "Bounce",
        "failed" => t!("Gagal"),
        "sent" => t!("Terkirim"),
        "skipped" => t!("Dilewati"),
        "uncertain" => t!("Tidak pasti"),
        "sending" => t!("Sedang dikirim"),
        _ => t!("Dalam antrean"),
    }
}

pub(crate) fn export_recipients(conn: &Connection, campaign: i64, path: &Path) -> Result<()> {
    let query = RecipientQuery { campaign, ..Default::default() };
    let tested = get(conn, campaign)?.test.is_some();
    let rows: Vec<Vec<Cell>> = recipient_rows(conn, &query, "")?
        .0
        .iter()
        .map(|r| {
            [
                r.name.clone(),
                r.email.clone(),
                r.company.clone(),
                status_label(r).to_owned(),
                import::date(r.sent_at),
                import::date(r.replied_at),
                import::date(r.unsubscribed_at),
                r.error.clone().unwrap_or_default(),
                if tested { r.variant.to_uppercase() } else { String::new() },
            ]
            .map(Cell::Text)
            .into()
        })
        .collect();
    let headers = [
        t!("Nama"),
        "Email",
        t!("Perusahaan"),
        "Status",
        t!("Waktu kirim"),
        t!("Dibalas"),
        t!("Berhenti langganan"),
        t!("Keterangan"),
        t!("Versi subjek"),
    ];
    import::write(path, &headers, &rows)
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub total: Tally,
    pub campaigns: Vec<Campaign>,
}

/// Kampanye yang mulai dikirim sejak `since`, dengan angka yang sama seperti log penerimanya.
pub(crate) fn report(conn: &Connection, since: Option<i64>) -> Result<Report> {
    let mut campaigns = list(conn)?;
    campaigns.retain(|c| c.started_at.is_some_and(|at| since.is_none_or(|since| at >= since)));
    campaigns.sort_by_key(|c| std::cmp::Reverse(c.started_at));
    let mut total = Tally::default();
    for Campaign { tally: t, .. } in &campaigns {
        total.total += t.total;
        total.pending += t.pending;
        total.sending += t.sending;
        total.sent += t.sent;
        total.failed += t.failed;
        total.skipped += t.skipped;
        total.uncertain += t.uncertain;
        total.bounced += t.bounced;
        total.replied += t.replied;
        total.unsubscribed += t.unsubscribed;
    }
    Ok(Report { total, campaigns })
}

pub(crate) fn export_report(conn: &Connection, since: Option<i64>, path: &Path) -> Result<()> {
    let headers = [
        t!("Kampanye"),
        t!("Pengirim"),
        t!("Mulai"),
        t!("Penerima"),
        t!("Terkirim"),
        "Bounce",
        t!("Gagal lainnya"),
        t!("Dilewati"),
        t!("Tidak pasti"),
        t!("Menunggu"),
        t!("Balasan"),
        t!("Berhenti langganan"),
    ];
    let rows: Vec<Vec<Cell>> = report(conn, since)?
        .campaigns
        .into_iter()
        .map(|c| {
            let t = c.tally;
            let numbers = [
                t.total,
                t.sent,
                t.bounced,
                t.failed - t.bounced,
                t.skipped,
                t.uncertain,
                t.pending + t.sending,
                t.replied,
                t.unsubscribed,
            ];
            [c.name, c.sender, import::date(c.started_at)]
                .map(Cell::Text)
                .into_iter()
                .chain(numbers.map(|n| Cell::Number(n as f64)))
                .collect()
        })
        .collect();
    import::write(path, &headers, &rows)
}

// ---------------------------------------------------------------- template

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub updated_at: i64,
}

pub(crate) fn templates(conn: &Connection) -> Result<Vec<Template>> {
    let mut stmt =
        conn.prepare_cached("SELECT id, name, subject, updated_at FROM templates ORDER BY name")?;
    let rows = stmt.query_map([], |r| {
        Ok(Template { id: r.get(0)?, name: r.get(1)?, subject: r.get(2)?, updated_at: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Menyimpan isi kampanye sebagai template. Nama yang sama menggantikan yang lama.
pub(crate) fn save_template(conn: &Connection, campaign: i64, name: &str) -> Result<()> {
    let name = contacts::clean_tag(name);
    if name.is_empty() {
        return Err(Error::invalid(t!("Isi nama template.")));
    }
    let content = get(conn, campaign)?.content_id.ok_or(Error::NotFound)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM templates WHERE name = ?1", [&name])?;
    tx.execute(
        "INSERT INTO templates (name, subject, body, format, html, blocks, updated_at)
         SELECT ?2, subject, body, format, html, blocks, ?3 FROM outbox WHERE id = ?1",
        params![content, name, now()],
    )?;
    tx.execute(
        "INSERT INTO template_files (template_id, filename, mime, content, content_id)
         SELECT ?2, filename, mime, content, content_id FROM outbox_attachments
         WHERE outbox_id = ?1 ORDER BY id",
        [content, tx.last_insert_rowid()],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn use_template(conn: &Connection, campaign: i64, template: i64) -> Result<()> {
    let content = draft_only(conn, campaign)?.content_id.ok_or(Error::NotFound)?;
    let tx = conn.unchecked_transaction()?;
    let changed = tx.execute(
        "UPDATE outbox SET subject = t.subject, body = t.body, format = t.format, html = t.html,
             blocks = t.blocks, updated_at = ?3 FROM templates t WHERE outbox.id = ?1 AND t.id = ?2",
        [content, template, now()],
    )?;
    if changed == 0 {
        return Err(Error::NotFound);
    }
    tx.execute("DELETE FROM outbox_attachments WHERE outbox_id = ?1", [content])?;
    tx.execute(
        "INSERT INTO outbox_attachments (outbox_id, filename, mime, content, content_id)
         SELECT ?1, filename, mime, content, content_id FROM template_files
         WHERE template_id = ?2 ORDER BY id",
        [content, template],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn delete_template(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM templates WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};

    use super::*;

    fn contact(name: &str, company: &str) -> Contact {
        Contact { name: name.into(), company: company.into(), ..sample_contact() }
    }

    fn sample_contact() -> Contact {
        Contact {
            id: 1,
            name: String::new(),
            email: "budi@contoh.id".into(),
            company: String::new(),
            title: String::new(),
            phone: String::new(),
            notes: String::new(),
            consent: String::new(),
            last_contacted: None,
            status: Status::Active,
            status_at: None,
            tags: Vec::new(),
            lists: Vec::new(),
        }
    }

    #[test]
    fn variables_are_filled_with_fallbacks_and_escaped() {
        let c = contact("<b>Budi</b> & Co", "");
        assert_eq!(fill("Halo {{ Nama }}!", &c, false), "Halo <b>Budi</b> & Co!");
        assert_eq!(fill("{{nama}}", &c, true), "&lt;b&gt;Budi&lt;/b&gt; &amp; Co");
        assert_eq!(fill("{{perusahaan|Bapak &amp; Ibu}}", &c, true), "Bapak &amp; Ibu");
        assert_eq!(fill("{{perusahaan}}.", &c, false), ".");
        assert_eq!(fill("{{&nbsp;email&nbsp;}} {{", &c, true), "budi@contoh.id {{");
        // Data kontak yang berisi variabel tidak diproses lagi.
        assert_eq!(fill("{{nama}}", &contact("{{email}}", ""), false), "{{email}}");
    }

    #[test]
    fn estimate_matches_the_example_in_the_prd() {
        let at = |d, h, m, s| Local.with_ymd_and_hms(2026, 12, d, h, m, s).unwrap().timestamp();
        assert_eq!(estimate(850, 500, 45, at(28, 8, 30, 0), &[]), at(29, 12, 52, 30));
        // Tepat sebanyak batasnya: selesai di hari yang sama.
        assert_eq!(estimate(100, 100, 10, at(28, 8, 0, 0), &[]), at(28, 8, 16, 40));
        // Email biasa yang sudah terkirim ikut memakai batas.
        let used = vec![at(28, 8, 0, 0); 90];
        assert_eq!(estimate(20, 100, 60, at(28, 9, 0, 0), &used), at(29, 8, 10, 0));
        // Jeda panjang membuat batas harian tidak pernah tercapai.
        assert_eq!(estimate(48, 1000, 3600, at(28, 0, 0, 0), &[]), at(30, 0, 0, 0));
    }

    #[test]
    fn versions_are_split_evenly_and_a_winner_needs_enough_replies() {
        for count in [0, 1, 2, 101] {
            let variants = random_variants(count).unwrap();
            let a = variants.iter().filter(|v| **v == "a").count();
            assert_eq!(variants.len(), count);
            assert!(a.abs_diff(count - a) <= 1);
        }
        let sent = |sent, replied| Tally { sent, replied, ..Tally::default() };
        assert_eq!(better(&sent(0, 0), &sent(0, 0)), None);
        assert_eq!(better(&sent(5, 4), &sent(5, 0)), None);
        assert_eq!(better(&sent(200, 20), &sent(200, 16)), None);
        assert_eq!(better(&sent(200, 40), &sent(200, 10)), Some("a"));
        assert_eq!(better(&sent(200, 10), &sent(200, 40)), Some("b"));
    }

    #[test]
    fn daily_limit_counts_the_last_24_hours() {
        assert_eq!(limited_until(&[10, 20, 30], 4), None);
        assert_eq!(limited_until(&[10, 20, 30], 3), Some(10 + DAY));
        assert_eq!(limited_until(&[10, 20, 30], 2), Some(20 + DAY));
    }
}
