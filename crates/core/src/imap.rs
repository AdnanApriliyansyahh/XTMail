//! Sambungan dan login IMAP.

use async_imap::{Authenticator, error::Error as ImapError};
use zeroize::Zeroizing;

use crate::{
    accounts::{Login, Secret},
    net::{self, BoxStream, NetError, NetErrorKind, NetResult, Security, timed},
};

pub(crate) type Session = async_imap::Session<BoxStream>;

impl From<ImapError> for NetError {
    fn from(error: ImapError) -> Self {
        match error {
            ImapError::No(text) | ImapError::Bad(text) => {
                Self::new(NetErrorKind::Rejected, server_text(&text))
            }
            ImapError::ConnectionLost => Self::new(NetErrorKind::Lost, ""),
            ImapError::Io(e) => Self::new(NetErrorKind::Lost, e),
            // Teks asli error parse bisa memuat potongan isi email.
            _ => Self::new(NetErrorKind::Protocol, ""),
        }
    }
}

/// async-imap membungkus jawaban server sebagai `code: …, info: Some("…")`.
fn server_text(text: &str) -> &str {
    text.split_once("info: Some(\"").and_then(|(_, rest)| rest.strip_suffix("\")")).unwrap_or(text)
}

async fn greeting(client: &mut async_imap::Client<BoxStream>) -> NetResult<()> {
    match client.read_response().await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(NetError::new(NetErrorKind::Lost, "")),
        Err(_) => Err(NetError::new(NetErrorKind::Protocol, "")),
    }
}

pub(crate) async fn login(login: &Login) -> NetResult<Session> {
    let server = &login.imap;
    let tcp = net::connect_tcp(server).await?;
    timed(net::CONNECT_TIMEOUT, async {
        let mut stream: BoxStream = Box::new(tcp);
        if server.security == Security::Tls {
            stream = net::start_tls(&server.host, stream).await?;
        }
        let mut client = async_imap::Client::new(stream);
        greeting(&mut client).await?;
        if server.security == Security::StartTls {
            client.run_command_and_check_ok("STARTTLS", None).await.map_err(|e| match e {
                ImapError::No(_) | ImapError::Bad(_) => NetError::new(NetErrorKind::NoStartTls, ""),
                e => e.into(),
            })?;
            client =
                async_imap::Client::new(net::start_tls(&server.host, client.into_inner()).await?);
        }
        let session = match &login.secret {
            Secret::Password(password) => client.login(&login.username, password.as_str()).await,
            Secret::Token(token) => {
                let reply = format!("user={}\x01auth=Bearer {}\x01\x01", login.username, **token);
                client.authenticate("XOAUTH2", Bearer(Some(Zeroizing::new(reply)))).await
            }
        };
        session.map_err(|(e, _)| login_error(e))
    })
    .await
}

/// Jawaban pertama berisi token. Permintaan berikutnya berarti token ditolak, dan harus
/// dijawab kosong supaya server mengirim alasan penolakannya.
struct Bearer(Option<Zeroizing<String>>);

impl Authenticator for Bearer {
    type Response = Zeroizing<String>;

    fn process(&mut self, _: &[u8]) -> Self::Response {
        self.0.take().unwrap_or_default()
    }
}

fn login_error(error: ImapError) -> NetError {
    // Kode RFC 5530 untuk gangguan sementara, bukan kata sandi yang salah.
    const TEMPORARY: [&str; 4] = ["Unavailable", "UNAVAILABLE", "INUSE", "LIMIT"];
    let temporary = |text: &str| TEMPORARY.iter().any(|code| text.contains(code));
    match &error {
        ImapError::No(text) if !temporary(text) => {
            NetError::new(NetErrorKind::Auth, server_text(text))
        }
        ImapError::Validate(_) => {
            NetError::new(NetErrorKind::Auth, "karakter tidak didukung server")
        }
        _ => error.into(),
    }
}
