//! Mengunduh lampiran saat diminta (IN-8).

use std::{fs, io, path::Path};

use rusqlite::{OptionalExtension, params};

use crate::{
    Error, Result, html, imap,
    net::timed,
    oauth, parse,
    service::Inner,
    sync::{self, LARGE_TIMEOUT},
    t,
};

pub(crate) struct File {
    pub filename: String,
    pub mime: String,
    pub content: Vec<u8>,
}

struct Location {
    account: i64,
    path: String,
    uid_validity: Option<u32>,
    uid: Option<u32>,
    part: String,
}

pub(crate) async fn load(inner: &Inner, id: i64) -> Result<File> {
    let (filename, mime, content, at) = inner
        .db()
        .conn()
        .query_row(
            "SELECT a.filename, a.mime, a.content, m.account_id, f.path, f.uid_validity, m.uid, a.part
             FROM attachments a JOIN messages m ON m.id = a.message_id
             JOIN folders f ON f.id = m.folder_id WHERE a.id = ?1",
            [id],
            |r| {
                let at = Location {
                    account: r.get(3)?,
                    path: r.get(4)?,
                    uid_validity: r.get(5)?,
                    uid: r.get(6)?,
                    part: r.get(7)?,
                };
                Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<Vec<u8>>>(2)?, at))
            },
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    if let Some(content) = content {
        return Ok(File { filename, mime, content });
    }
    let content = download(inner, &at).await?;
    inner.db().conn().execute(
        "UPDATE attachments SET content = ?2, size = ?3 WHERE id = ?1",
        params![id, content, content.len() as i64],
    )?;
    Ok(File { filename, mime, content })
}

async fn download(inner: &Inner, at: &Location) -> Result<Vec<u8>> {
    let gone = || Error::invalid(t!("Lampiran sudah tidak ada di server."));
    let uid = at
        .uid
        .ok_or_else(|| Error::invalid(t!("Email ini masih disinkronkan. Coba lagi sebentar.")))?;
    // Sambungan sendiri, supaya sinkronisasi tidak menunggu lampiran besar.
    let (_, mut session) =
        oauth::connect(inner, at.account, |login| async move { imap::login(&login).await }).await?;
    let mailbox = timed(LARGE_TIMEOUT, session.examine(&at.path)).await?;
    if mailbox.uid_validity != at.uid_validity {
        return Err(gone());
    }
    let numbers: Vec<u32> = at.part.split('.').filter_map(|n| n.parse().ok()).collect();
    let whole = at.part == parse::WHOLE_BODY;
    let query = match whole {
        true => "(UID BODY.PEEK[HEADER] BODY.PEEK[TEXT])".to_owned(),
        false => format!("(UID BODY.PEEK[{0}.MIME] BODY.PEEK[{0}])", at.part),
    };
    let content = {
        let mut found =
            std::pin::pin!(timed(LARGE_TIMEOUT, session.uid_fetch(uid.to_string(), query)).await?);
        let mut content = None;
        while let Some(fetch) = sync::next(&mut found, LARGE_TIMEOUT).await? {
            let (mime, body) = match whole {
                true => (fetch.header().unwrap_or_default(), fetch.text()),
                false => (
                    sync::section(&fetch, &numbers, true).unwrap_or_default(),
                    sync::section(&fetch, &numbers, false),
                ),
            };
            if let Some(body) = body {
                content = Some(parse::decode(mime, body));
            }
        }
        content.ok_or_else(gone)?
    };
    let _ = timed(std::time::Duration::from_secs(5), session.logout()).await;
    Ok(content)
}

/// Gambar di dalam isi email. Jenis lain tidak dilayani walaupun mengaku gambar.
pub(crate) async fn inline_image(inner: &Inner, id: i64) -> Result<File> {
    let file = load(inner, id).await?;
    match html::is_safe_image(&file.mime) {
        true => Ok(file),
        false => Err(Error::NotFound),
    }
}

pub(crate) async fn save(inner: &Inner, id: i64, path: &Path) -> Result<()> {
    let file = load(inner, id).await?;
    fs::write(path, file.content)?;
    mark_from_internet(path)?;
    Ok(())
}

/// Linux tidak punya penanda ini, dan file yang disimpan di sana tidak bisa langsung dijalankan.
#[cfg(not(windows))]
fn mark_from_internet(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Membuat Windows dan Office memperlakukan file ini sebagai file dari internet.
#[cfg(windows)]
fn mark_from_internet(path: &Path) -> io::Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    match fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        // Media seperti FAT32 tidak mendukung penanda ini.
        Err(e)
            if matches!(e.kind(), io::ErrorKind::InvalidFilename | io::ErrorKind::Unsupported) =>
        {
            Ok(())
        }
        Err(e) if e.raw_os_error() == Some(123) || e.raw_os_error() == Some(1) => Ok(()),
        result => result,
    }
}
