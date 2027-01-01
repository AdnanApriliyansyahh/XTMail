//! Akun email: penyimpanan, pengaturan bawaan penyedia, dan Tes Koneksi.

use lettre::Address;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    Error, Result, imap,
    net::{NetErrorKind, NetResult, Security, Server},
    oauth::Kind,
    smtp, t,
};

/// Banyaknya warna penanda di `ui/style.css`.
const COLORS: i64 = 8;

/// Data dari formulir akun. Sengaja tanpa `Debug` karena memuat kata sandi.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub name: String,
    pub email: String,
    pub username: String,
    /// `None` saat mengubah akun berarti memakai kata sandi yang tersimpan.
    pub password: Option<String>,
    pub imap: Server,
    pub smtp: Server,
    #[serde(default)]
    pub signature: String,
    /// Nama singkat untuk panel kiri. Tidak pernah ikut terkirim.
    #[serde(default)]
    pub label: String,
}

/// Data akun untuk tampilan. Kata sandi tidak pernah ikut.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub username: String,
    pub imap: Server,
    pub smtp: Server,
    pub signature: String,
    pub label: String,
    /// `password`, `google`, atau `microsoft`.
    pub auth: String,
    pub color: i64,
    pub state: String,
    pub last_error: Option<String>,
    pub last_sync: Option<i64>,
}

/// Yang dibutuhkan untuk menyambung ke server. Sengaja tanpa `Debug`.
#[derive(Clone)]
pub(crate) struct Login {
    pub username: String,
    pub secret: Secret,
    pub imap: Server,
    pub smtp: Server,
}

#[derive(Clone)]
pub(crate) enum Secret {
    Password(Zeroizing<String>),
    /// Access token OAuth.
    Token(Zeroizing<String>),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub ok: bool,
    pub kind: Option<NetErrorKind>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionReport {
    pub imap: Check,
    pub smtp: Check,
}

impl ConnectionReport {
    pub fn ok(&self) -> bool {
        self.imap.ok && self.smtp.ok
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub imap: Server,
    pub smtp: Server,
    pub note: Option<&'static str>,
    /// Penyedia ini punya login lewat browser, jika sudah didaftarkan.
    pub oauth: Option<Kind>,
}

/// Pengaturan awal dari alamat email. Penyedia yang tidak dikenal memakai pola cPanel.
pub fn suggest(email: &str) -> Option<Suggestion> {
    let domain = email.trim().rsplit_once('@')?.1.to_ascii_lowercase();
    if !domain.contains('.') {
        return None;
    }
    let server = |host: &str, port, security| Server { host: host.into(), port, security };
    let make = |imap: &str, smtp: Server, note| Suggestion {
        imap: server(imap, 993, Security::Tls),
        smtp,
        note,
        oauth: None,
    };
    let is = |names: &[&str]| names.contains(&domain.as_str());
    let mut found = if domain.starts_with("yahoo.") || is(&["ymail.com", "rocketmail.com"]) {
        make(
            "imap.mail.yahoo.com",
            server("smtp.mail.yahoo.com", 465, Security::Tls),
            Some(t!(
                "Yahoo memerlukan sandi aplikasi, bukan kata sandi biasa. Buat di Keamanan Akun Yahoo."
            )),
        )
    } else if is(&["gmail.com", "googlemail.com"]) {
        make(
            "imap.gmail.com",
            server("smtp.gmail.com", 465, Security::Tls),
            Some(t!(
                "Gmail memerlukan sandi aplikasi, bukan kata sandi biasa. Buat di Akun Google."
            )),
        )
    } else if is(&["outlook.com", "hotmail.com", "live.com", "msn.com"])
        || domain.starts_with("outlook.")
        || domain.starts_with("hotmail.")
    {
        make(
            "outlook.office365.com",
            server("smtp.office365.com", 587, Security::StartTls),
            Some(t!("Outlook tidak lagi menerima kata sandi. Tambahkan lewat pilihan Outlook.")),
        )
    } else {
        let mail = format!("mail.{domain}");
        make(&mail, server(&mail, 465, Security::Tls), None)
    };
    found.oauth = match found.imap.host.as_str() {
        "imap.gmail.com" => Some(Kind::Google),
        "outlook.office365.com" => Some(Kind::Microsoft),
        _ => None,
    };
    Some(found)
}

impl AccountInput {
    fn validated(mut self) -> Result<Self> {
        for field in [
            &mut self.name,
            &mut self.email,
            &mut self.username,
            &mut self.imap.host,
            &mut self.smtp.host,
        ] {
            *field = field.trim().to_owned();
        }
        self.signature = self.signature.trim().to_owned();
        self.email
            .parse::<Address>()
            .map_err(|_| Error::invalid(t!("Alamat email tidak valid.")))?;
        if self.name.is_empty() {
            self.name.clone_from(&self.email);
        }
        if self.username.is_empty() {
            self.username.clone_from(&self.email);
        }
        for (label, server) in [("IMAP", &self.imap), ("SMTP", &self.smtp)] {
            if server.host.is_empty() || server.host.contains(char::is_whitespace) {
                return Err(Error::invalid(t!("Nama server {label} tidak valid.", label)));
            }
            if server.port == 0 {
                return Err(Error::invalid(t!("Port {label} tidak valid.", label)));
            }
        }
        if self.password.as_deref() == Some("") {
            self.password = None;
        }
        Ok(self)
    }

    fn login(&self, saved: Option<Zeroizing<String>>) -> Result<Login> {
        let password = match &self.password {
            Some(password) => Zeroizing::new(password.clone()),
            None => saved.ok_or_else(|| Error::invalid(t!("Kata sandi belum diisi.")))?,
        };
        Ok(Login {
            username: self.username.clone(),
            secret: Secret::Password(password),
            imap: self.imap.clone(),
            smtp: self.smtp.clone(),
        })
    }
}

/// Masukan yang sudah diperiksa, lengkap dengan kata sandi yang akan dipakai.
pub(crate) struct Prepared {
    pub input: AccountInput,
    pub login: Login,
}

/// `id` diisi saat mengubah akun yang sudah ada.
pub(crate) fn prepare(conn: &Connection, id: Option<i64>, input: AccountInput) -> Result<Prepared> {
    let input = input.validated()?;
    let used: Option<i64> = conn
        .query_row("SELECT id FROM accounts WHERE email = ?1", [&input.email], |r| r.get(0))
        .optional()?;
    if used.is_some() && used != id {
        return Err(Error::invalid(t!("Akun dengan alamat email ini sudah ada.")));
    }
    let saved = match id {
        Some(id) => match self::login(conn, id)?.0.secret {
            Secret::Password(password) => Some(password).filter(|p| !p.is_empty()),
            Secret::Token(_) => {
                return Err(Error::invalid(t!(
                    "Akun ini login lewat browser, bukan dengan kata sandi."
                )));
            }
        },
        None => None,
    };
    let login = input.login(saved)?;
    Ok(Prepared { input, login })
}

/// Login sungguhan ke IMAP dan SMTP secara bersamaan.
pub(crate) async fn test(login: &Login) -> ConnectionReport {
    let (imap, smtp) = tokio::join!(
        async {
            let mut session = imap::login(login).await?;
            let _ = crate::net::timed(std::time::Duration::from_secs(5), session.logout()).await;
            Ok(())
        },
        async {
            smtp::login(login).await?.quit().await;
            Ok(())
        },
    );
    ConnectionReport { imap: check(imap), smtp: check(smtp) }
}

fn check(result: NetResult<()>) -> Check {
    match result {
        Ok(()) => Check { ok: true, kind: None, message: t!("Berhasil login.").into() },
        Err(e) => Check { ok: false, kind: Some(e.kind), message: e.to_string() },
    }
}

const COLUMNS: &str = "id, name, email, username, imap_host, imap_port, imap_security, \
     smtp_host, smtp_port, smtp_security, signature, color, state, last_error, last_sync, auth, label";

fn server_at(row: &Row, first: usize) -> rusqlite::Result<Server> {
    Ok(Server {
        host: row.get(first)?,
        port: row.get(first + 1)?,
        security: Security::from_db(&row.get::<_, String>(first + 2)?),
    })
}

fn from_row(row: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        name: row.get(1)?,
        email: row.get(2)?,
        username: row.get(3)?,
        imap: server_at(row, 4)?,
        smtp: server_at(row, 7)?,
        signature: row.get(10)?,
        color: row.get(11)?,
        state: row.get(12)?,
        last_error: row.get(13)?,
        last_sync: row.get(14)?,
        auth: row.get(15)?,
        label: row.get(16)?,
    })
}

pub(crate) fn list(conn: &Connection) -> Result<Vec<Account>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM accounts ORDER BY id"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Account> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM accounts WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or(Error::NotFound)
}

/// Data login dan waktu habisnya token. Untuk menyambung, pakai `oauth::connect`.
pub(crate) fn login(conn: &Connection, id: i64) -> Result<(Login, i64)> {
    conn.query_row(
        "SELECT username, iif(auth = 'password', password, coalesce(access_token, '')), imap_host, imap_port, imap_security,
                smtp_host, smtp_port, smtp_security, auth, coalesce(token_expires, 0)
         FROM accounts WHERE id = ?1",
        [id],
        |r| {
            let secret = Zeroizing::new(r.get(1)?);
            let login = Login {
                username: r.get(0)?,
                secret: match r.get::<_, String>(8)?.as_str() {
                    "password" => Secret::Password(secret),
                    _ => Secret::Token(secret),
                },
                imap: server_at(r, 2)?,
                smtp: server_at(r, 5)?,
            };
            Ok((login, r.get(9)?))
        },
    )
    .optional()?
    .ok_or(Error::NotFound)
}

pub(crate) fn save(conn: &Connection, id: Option<i64>, account: &Prepared) -> Result<i64> {
    let Prepared { input, login } = account;
    let id = match id {
        Some(id) => {
            // Kotak surat lain: UID lama bisa kebetulan sama tetapi isinya berbeda.
            conn.execute(
                "DELETE FROM folders WHERE account_id = ?1 AND EXISTS (SELECT 1 FROM accounts
                     WHERE id = ?1 AND (imap_host <> ?2 OR username <> ?3))",
                params![id, login.imap.host, login.username],
            )?;
            id
        }
        None => {
            // Warna yang paling sedikit dipakai, supaya akun mudah dibedakan.
            let color: i64 = conn.query_row(
                "WITH RECURSIVE c(n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM c WHERE n + 1 < ?1)
                 SELECT n FROM c ORDER BY (SELECT count(*) FROM accounts WHERE color = n), n LIMIT 1",
                [COLORS],
                |r| r.get(0),
            )?;
            conn.execute(
                "INSERT INTO accounts (email, name, username, password, imap_host, imap_port,
                     imap_security, smtp_host, smtp_port, smtp_security, color)
                 VALUES (?1, '', '', '', '', 0, 'tls', '', 0, 'tls', ?2)",
                params![input.email, color],
            )?;
            conn.last_insert_rowid()
        }
    };
    let password = match &login.secret {
        Secret::Password(password) => password.as_str(),
        // Disimpan terpisah oleh `oauth::store_tokens`.
        Secret::Token(_) => "",
    };
    conn.execute(
        "UPDATE accounts SET email = ?2, name = ?3, username = ?4, password = ?5,
             imap_host = ?6, imap_port = ?7, imap_security = ?8,
             smtp_host = ?9, smtp_port = ?10, smtp_security = ?11,
             signature = ?12, label = ?13, state = 'new', last_error = NULL
         WHERE id = ?1",
        params![
            id,
            input.email,
            input.name,
            login.username,
            password,
            login.imap.host,
            login.imap.port,
            login.imap.security.as_str(),
            login.smtp.host,
            login.smtp.port,
            login.smtp.security.as_str(),
            input.signature,
            input.label.trim(),
        ],
    )?;
    Ok(id)
}

/// Untuk akun yang login lewat browser, hanya ini yang bisa diubah pengguna.
pub(crate) fn rename(
    conn: &Connection,
    id: i64,
    name: &str,
    signature: &str,
    label: &str,
) -> Result<()> {
    let changed = conn.execute(
        "UPDATE accounts SET name = iif(?2 = '', email, ?2), signature = ?3, label = ?4
         WHERE id = ?1",
        params![id, name.trim(), signature.trim(), label.trim()],
    )?;
    if changed == 0 { Err(Error::NotFound) } else { Ok(()) }
}

pub(crate) fn find(conn: &Connection, email: &str) -> Result<Option<Account>> {
    Ok(conn
        .query_row(&format!("SELECT {COLUMNS} FROM accounts WHERE email = ?1"), [email], from_row)
        .optional()?)
}

pub(crate) fn delete(conn: &Connection, id: i64) -> Result<()> {
    match conn.execute("DELETE FROM accounts WHERE id = ?1", [id])? {
        0 => Err(Error::NotFound),
        _ => Ok(()),
    }
}

pub(crate) fn set_state(
    conn: &Connection,
    id: i64,
    state: &str,
    error: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE accounts SET state = ?2, last_error = ?3,
             last_sync = CASE WHEN ?2 = 'ok' THEN unixepoch() ELSE last_sync END
         WHERE id = ?1",
        params![id, state, error],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_follow_the_provider() {
        let yahoo = suggest("Budi@Yahoo.co.id").unwrap();
        assert_eq!(yahoo.imap.host, "imap.mail.yahoo.com");
        assert_eq!((yahoo.smtp.port, yahoo.smtp.security), (465, Security::Tls));
        assert!(yahoo.note.unwrap().contains("sandi aplikasi"));
        assert_eq!(suggest("a@hotel.co.id").unwrap().imap.host, "mail.hotel.co.id");
        assert_eq!(suggest("a@hotmail.com").unwrap().smtp.security, Security::StartTls);
        assert!(suggest("belum-lengkap@").is_none());
    }
}
