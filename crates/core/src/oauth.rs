//! Login Google dan Microsoft lewat browser: authorization code dengan PKCE dan alamat
//! balik di komputer sendiri (RFC 8252). Kata sandi tidak pernah lewat aplikasi ini.

use std::{error::Error as StdError, future::Future, time::Duration};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD as BASE64};
use reqwest::Url;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};
use zeroize::Zeroizing;

use crate::{
    Error, Result,
    accounts::{self, Login, Secret},
    lang,
    net::{self, NetError, NetErrorKind, NetResult, Security, Server},
    service::Inner,
    store::now,
    t,
};

/// Lama menunggu pengguna menyelesaikan login di browser.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(600);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// Token diperbarui sebelum benar-benar habis, supaya tidak kedaluwarsa di tengah jalan.
const MARGIN: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Google,
    Microsoft,
}

impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "google" => Some(Self::Google),
            "microsoft" => Some(Self::Microsoft),
            _ => None,
        }
    }

    fn scopes(self) -> &'static str {
        match self {
            // IMAP dan SMTP Gmail hanya menerima izin penuh ini.
            Self::Google => "openid email profile https://mail.google.com/",
            Self::Microsoft => {
                "openid email profile offline_access \
                 https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send"
            }
        }
    }

    /// Microsoft hanya mengabaikan nomor port untuk `localhost`, sedangkan Google
    /// menyarankan alamat IP.
    fn redirect_host(self) -> &'static str {
        match self {
            Self::Google => "127.0.0.1",
            Self::Microsoft => "localhost",
        }
    }
}

/// Pendaftaran aplikasi ini di satu penyedia.
#[derive(Clone)]
pub struct Provider {
    pub kind: Kind,
    pub client_id: String,
    /// Google meminta nilai ini walaupun untuk aplikasi desktop bukan rahasia.
    pub client_secret: Option<String>,
    pub authorize_url: String,
    pub token_url: String,
    pub imap: Server,
    pub smtp: Server,
}

impl Provider {
    pub fn new(kind: Kind, client_id: &str, client_secret: Option<&str>) -> Self {
        let server = |host: &str, port, security| Server { host: host.into(), port, security };
        let (authorize, token, imap, smtp) = match kind {
            Kind::Google => (
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://oauth2.googleapis.com/token",
                server("imap.gmail.com", 993, Security::Tls),
                server("smtp.gmail.com", 465, Security::Tls),
            ),
            Kind::Microsoft => (
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                server("outlook.office365.com", 993, Security::Tls),
                server("smtp.office365.com", 587, Security::StartTls),
            ),
        };
        Self {
            kind,
            client_id: client_id.into(),
            client_secret: client_secret.map(Into::into),
            authorize_url: authorize.into(),
            token_url: token.into(),
            imap,
            smtp,
        }
    }
}

// ---------------------------------------------------------------- token

/// Sengaja tanpa `Debug` karena memuat token.
#[derive(Deserialize)]
struct TokenReply {
    access_token: Zeroizing<String>,
    refresh_token: Option<Zeroizing<String>>,
    expires_in: Option<i64>,
    scope: Option<String>,
    id_token: Option<Zeroizing<String>>,
}

#[derive(Default, Deserialize)]
struct TokenError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

pub(crate) struct Tokens {
    pub access: Zeroizing<String>,
    pub refresh: Zeroizing<String>,
    pub expires: i64,
}

fn http_error(error: reqwest::Error) -> NetError {
    if error.is_timeout() {
        return NetError::timeout();
    }
    // Tanpa alamat, dan penyebab aslinya ada di lapisan terdalam.
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        text = inner.to_string();
        source = inner.source();
    }
    let kind = match net::is_certificate_error(&text) {
        true => NetErrorKind::Certificate,
        false => NetErrorKind::Lost,
    };
    NetError::new(kind, text)
}

async fn request(provider: &Provider, form: &[(&str, &str)]) -> NetResult<TokenReply> {
    let mut form = form.to_vec();
    form.push(("client_id", &provider.client_id));
    if let Some(secret) = &provider.client_secret {
        form.push(("client_secret", secret));
    }
    let client = reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(http_error)?;
    let reply = client.post(&provider.token_url).form(&form).send().await.map_err(http_error)?;
    let status = reply.status();
    let body = Zeroizing::new(reply.bytes().await.map_err(http_error)?.to_vec());
    if status.is_success() {
        // Teks error serde bisa memuat potongan token.
        return serde_json::from_slice(&body)
            .map_err(|_| NetError::new(NetErrorKind::Protocol, "token"));
    }
    let TokenError { error, error_description } = serde_json::from_slice(&body).unwrap_or_default();
    let kind = match error.as_str() {
        "invalid_grant" | "interaction_required" | "login_required" | "consent_required" => {
            NetErrorKind::Consent
        }
        _ => NetErrorKind::Rejected,
    };
    let first_line = error_description.lines().next().unwrap_or_default();
    Err(NetError::new(kind, format!("{} {error} {first_line}", status.as_u16()).trim()))
}

/// Menyambung dengan data login akun ini. Token yang habis diperbarui dulu. Jika server
/// menolak token yang seharusnya masih berlaku, dicoba sekali lagi dengan token baru.
pub(crate) async fn connect<T, F>(
    inner: &Inner,
    account: i64,
    open: impl Fn(Login) -> F,
) -> Result<(Login, T)>
where
    F: Future<Output = NetResult<T>>,
{
    let login = current(inner, account, None).await?;
    if matches!(&login.secret, Secret::Password(p) if p.is_empty()) {
        return Err(NetError::new(NetErrorKind::NoPassword, "").into());
    }
    let error = match open(login.clone()).await {
        Ok(connection) => return Ok((login, connection)),
        Err(e) => e,
    };
    let (Secret::Token(rejected), NetErrorKind::Auth) = (&login.secret, error.kind) else {
        return Err(error.into());
    };
    let login = current(inner, account, Some(rejected)).await?;
    match open(login.clone()).await {
        Ok(connection) => Ok((login, connection)),
        Err(e) if e.kind == NetErrorKind::Auth => {
            Err(NetError::new(NetErrorKind::Consent, e.detail).into())
        }
        Err(e) => Err(e.into()),
    }
}

async fn current(inner: &Inner, account: i64, rejected: Option<&str>) -> Result<Login> {
    let usable = |login: &Login, expires: i64| match &login.secret {
        Secret::Password(_) => true,
        Secret::Token(t) => expires > now() + MARGIN && rejected != Some(t.as_str()),
    };
    let (login, expires) = accounts::login(inner.db().conn(), account)?;
    if usable(&login, expires) {
        return Ok(login);
    }
    // Sinkronisasi dan pengiriman bisa meminta bersamaan. Cukup satu yang memperbarui.
    let _guard = inner.refreshing.lock().await;
    let (mut login, expires) = accounts::login(inner.db().conn(), account)?;
    if usable(&login, expires) {
        return Ok(login);
    }
    let (kind, refresh) = stored_refresh(inner.db().conn(), account)?;
    let provider = inner.provider(kind)?;
    let form = [("grant_type", "refresh_token"), ("refresh_token", refresh.as_str())];
    let reply = request(provider, &form).await?;
    let tokens = Tokens {
        access: reply.access_token,
        // Microsoft mengganti refresh token tiap kali, Google biasanya tidak.
        refresh: reply.refresh_token.unwrap_or(refresh),
        expires: now() + reply.expires_in.unwrap_or(3600),
    };
    store_tokens(inner.db().conn(), account, kind, &tokens)?;
    login.secret = Secret::Token(tokens.access);
    Ok(login)
}

fn stored_refresh(conn: &Connection, account: i64) -> Result<(Kind, Zeroizing<String>)> {
    let (auth, refresh): (String, Option<String>) = conn
        .query_row("SELECT auth, refresh_token FROM accounts WHERE id = ?1", [account], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or(Error::NotFound)?;
    let kind = Kind::from_db(&auth).ok_or(Error::NotFound)?;
    let refresh = refresh.ok_or_else(|| NetError::new(NetErrorKind::Consent, ""))?;
    Ok((kind, Zeroizing::new(refresh)))
}

pub(crate) fn store_tokens(
    conn: &Connection,
    account: i64,
    kind: Kind,
    tokens: &Tokens,
) -> Result<()> {
    conn.execute(
        "UPDATE accounts SET auth = ?2, password = '', access_token = ?3, refresh_token = ?4,
             token_expires = ?5 WHERE id = ?1",
        params![
            account,
            kind.as_str(),
            tokens.access.as_str(),
            tokens.refresh.as_str(),
            tokens.expires
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- login di browser

pub(crate) struct Identity {
    pub email: String,
    pub name: String,
}

#[derive(Deserialize)]
struct Claims {
    email: Option<String>,
    preferred_username: Option<String>,
    name: Option<String>,
}

fn random() -> Result<String> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *bytes).map_err(|_| Error::Random)?;
    Ok(BASE64.encode(*bytes))
}

/// `open` membuka alamat di browser bawaan. `hint` adalah akun yang sedang login ulang.
pub(crate) async fn sign_in(
    provider: &Provider,
    hint: Option<&str>,
    open: impl FnOnce(&str) -> std::result::Result<(), String>,
) -> Result<(Identity, Tokens)> {
    let kind = provider.kind;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let redirect = format!("http://{}:{port}", kind.redirect_host());
    let state = random()?;
    let verifier = Zeroizing::new(random()?);
    let challenge = BASE64.encode(Sha256::digest(verifier.as_bytes()));

    let mut url = Url::parse(&provider.authorize_url)
        .map_err(|_| Error::invalid(t!("Alamat login penyedia tidak valid.")))?;
    url.query_pairs_mut()
        .append_pair("client_id", &provider.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", kind.scopes())
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(email) = hint {
        url.query_pairs_mut().append_pair("login_hint", email);
    }
    // Tanpa `consent`, Google bisa tidak memberi refresh token pada login kedua.
    let prompt = match (kind, hint) {
        (Kind::Google, Some(_)) => "consent",
        (Kind::Google, None) => "select_account consent",
        (Kind::Microsoft, _) => "select_account",
    };
    url.query_pairs_mut().append_pair("prompt", prompt);
    if kind == Kind::Google {
        url.query_pairs_mut().append_pair("access_type", "offline");
    }
    open(url.as_str()).map_err(Error::Invalid)?;

    let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(listener, state)).await.map_err(
        |_| Error::invalid(t!("Login di browser tidak selesai dalam 10 menit. Coba lagi.")),
    )??;
    let reply = request(
        provider,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ],
    )
    .await?;

    // Google membolehkan pengguna menghapus centang izin satu per satu.
    if kind == Kind::Google
        && !reply
            .scope
            .as_deref()
            .unwrap_or_default()
            .split(' ')
            .any(|s| s == "https://mail.google.com/")
    {
        return Err(Error::invalid(t!(
            "Izin membaca dan mengirim email belum diberikan. Login lagi dan centang izin Gmail."
        )));
    }
    let identity = identity(kind, reply.id_token.as_deref().map(String::as_str))
        .ok_or_else(|| Error::invalid(t!("Penyedia tidak memberi tahu alamat email akun ini.")))?;
    let tokens = Tokens {
        access: reply.access_token,
        refresh: reply.refresh_token.ok_or_else(|| {
            Error::invalid(t!("Penyedia tidak memberi izin login jangka panjang."))
        })?,
        expires: now() + reply.expires_in.unwrap_or(3600),
    };
    Ok((identity, tokens))
}

/// Tanda tangan token tidak diperiksa, karena token ini diterima langsung dari penyedia
/// lewat TLS (OpenID Connect Core 3.1.3.7).
fn identity(kind: Kind, id_token: Option<&str>) -> Option<Identity> {
    let payload = BASE64.decode(id_token?.split('.').nth(1)?).ok()?;
    let claims: Claims = serde_json::from_slice(&payload).ok()?;
    let email = match kind {
        Kind::Google => claims.email,
        // Nama login, yang bisa berbeda dari alamat kontak di `email`.
        Kind::Microsoft => claims.preferred_username.or(claims.email),
    };
    let email = email.filter(|e| e.contains('@'))?;
    Some(Identity { name: claims.name.unwrap_or_else(|| email.clone()), email })
}

/// Browser sering membuka sambungan kosong lebih dulu, jadi semuanya dilayani bersamaan.
async fn wait_for_code(listener: TcpListener, state: String) -> Result<Zeroizing<String>> {
    let (tx, mut rx) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(outcome) = rx.recv() => return outcome,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let (tx, state) = (tx.clone(), state.clone());
                tokio::spawn(async move {
                    let work = answer(stream, &state);
                    if let Ok(Some(outcome)) = tokio::time::timeout(Duration::from_secs(10), work).await {
                        let _ = tx.send(outcome).await;
                    }
                });
            }
        }
    }
}

async fn answer(mut stream: TcpStream, state: &str) -> Option<Result<Zeroizing<String>>> {
    let mut request = Vec::new();
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        if request.len() > 32 * 1024 || stream.read_buf(&mut request).await.ok()? == 0 {
            return None;
        }
    }
    let outcome = read_code(&String::from_utf8_lossy(&request), state);
    let (status, text) = match &outcome {
        None => ("404 Not Found", t!("Halaman ini tidak ada.")),
        Some(Ok(_)) => ("200 OK", t!("Login diterima. Tutup halaman ini dan kembali ke aplikasi.")),
        Some(Err(_)) => {
            ("200 OK", t!("Login dibatalkan. Tutup halaman ini dan kembali ke aplikasi."))
        }
    };
    let (lang, title) = (lang::current().code(), t!("Login email"));
    let page = format!(
        "<!doctype html><html lang=\"{lang}\"><meta charset=\"utf-8\"><title>{title}</title><p>{text}</p></html>"
    );
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Content-Security-Policy: default-src 'none'\r\nReferrer-Policy: no-referrer\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
    let _ = stream.shutdown().await;
    outcome
}

/// `None` untuk permintaan lain, termasuk yang `state`-nya bukan dari login ini.
fn read_code(request: &str, state: &str) -> Option<Result<Zeroizing<String>>> {
    let path = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://localhost").ok()?.join(path).ok()?;
    let get = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    if get("state")? != state {
        return None;
    }
    if let Some(error) = get("error") {
        return Some(Err(Error::invalid(match error.as_str() {
            "access_denied" => t!("Login dibatalkan di browser.").to_owned(),
            _ => {
                let detail = get("error_description").unwrap_or_default();
                let detail: String =
                    detail.lines().next().unwrap_or_default().chars().take(200).collect();
                t!("Penyedia menolak login. ({error} {detail})", error, detail)
            }
        })));
    }
    get("code").map(|code| Ok(Zeroizing::new(code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_matching_reply_is_accepted() {
        let read = |line: &str| read_code(&format!("{line} HTTP/1.1\r\n\r\n"), "abc");
        assert!(read("GET /favicon.ico").is_none());
        assert!(read("GET /?code=x&state=lain").is_none(), "state dari situs lain");
        assert!(read("GET /?code=x").is_none());
        assert!(read("POST /?code=x&state=abc").is_none());
        assert_eq!(read("GET /?state=abc&code=4%2Fxyz").unwrap().unwrap().as_str(), "4/xyz");
        let denied = read("GET /?state=abc&error=access_denied").unwrap().unwrap_err();
        assert_eq!(denied.to_string(), "Login dibatalkan di browser.");
    }

    #[test]
    fn identity_uses_the_login_name() {
        let token = |json: &str| format!("a.{}.c", BASE64.encode(json));
        let both =
            token(r#"{"email":"kontak@x.id","preferred_username":"login@x.id","name":"Budi"}"#);
        assert_eq!(identity(Kind::Google, Some(&both)).unwrap().email, "kontak@x.id");
        assert_eq!(identity(Kind::Microsoft, Some(&both)).unwrap().email, "login@x.id");
        assert!(identity(Kind::Google, Some(&token("{}"))).is_none());
        assert!(identity(Kind::Google, None).is_none());
    }
}
