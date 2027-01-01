//! Sambungan jaringan dan penyebab gagal yang bisa dimengerti pengguna.

use std::{
    error::Error as StdError,
    fmt,
    future::Future,
    io,
    pin::Pin,
    task::{Context, Poll, ready},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};

use crate::t;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    Tls,
    StartTls,
    None,
}

impl Security {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::StartTls => "starttls",
            Self::None => "none",
        }
    }

    pub(crate) fn from_db(value: &str) -> Self {
        match value {
            "none" => Self::None,
            "starttls" => Self::StartTls,
            _ => Self::Tls,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NetErrorKind {
    Dns,
    Refused,
    Timeout,
    Certificate,
    Tls,
    /// Server tidak menawarkan STARTTLS.
    NoStartTls,
    Auth,
    /// Izin login lewat browser sudah tidak berlaku.
    Consent,
    /// Akun dari backup, yang tidak menyimpan kata sandi.
    NoPassword,
    /// Server menjawab dengan penolakan.
    Rejected,
    /// Sambungan putus di tengah jalan.
    Lost,
    Protocol,
}

/// `detail` hanya berisi jawaban server atau pesan sistem, bukan kata sandi atau isi email.
#[derive(Debug, Clone)]
pub struct NetError {
    pub kind: NetErrorKind,
    pub detail: String,
}

impl NetError {
    pub(crate) fn new(kind: NetErrorKind, detail: impl fmt::Display) -> Self {
        let detail: String = detail.to_string().chars().take(300).collect();
        Self { kind, detail }
    }

    pub(crate) fn timeout() -> Self {
        Self::new(NetErrorKind::Timeout, "")
    }

    /// Hanya pengguna yang bisa memperbaikinya, dengan login ulang.
    pub(crate) fn needs_login(&self) -> bool {
        matches!(self.kind, NetErrorKind::Auth | NetErrorKind::Consent | NetErrorKind::NoPassword)
    }

    /// Jawaban server yang tegas. Mengulang perintah yang sama tidak akan membantu.
    pub(crate) fn is_answer(&self) -> bool {
        matches!(self.kind, NetErrorKind::Rejected)
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            NetErrorKind::Dns => {
                t!("Alamat server tidak ditemukan. Periksa nama server dan koneksi internet.")
            }
            NetErrorKind::Refused => t!("Server menolak sambungan. Periksa nomor port."),
            NetErrorKind::Timeout => {
                t!("Server tidak menjawab. Periksa nama server, port, jenis keamanan, dan koneksi internet.")
            }
            NetErrorKind::Certificate => {
                t!("Sertifikat keamanan server tidak valid, jadi sambungan dihentikan.")
            }
            NetErrorKind::Tls => {
                t!("Sambungan aman gagal. Jenis keamanan mungkin tidak cocok dengan port.")
            }
            NetErrorKind::NoStartTls => {
                t!("Server tidak mendukung STARTTLS di port ini. Coba jenis keamanan SSL/TLS.")
            }
            NetErrorKind::Auth => t!("Login ditolak. Periksa nama pengguna dan kata sandi."),
            NetErrorKind::Consent => t!("Izin login tidak berlaku lagi. Login ulang lewat browser."),
            NetErrorKind::NoPassword => {
                t!("Akun dipulihkan dari backup, yang tidak menyimpan kata sandi. Masukkan lagi.")
            }
            NetErrorKind::Rejected => t!("Server menolak permintaan."),
            NetErrorKind::Lost => t!("Sambungan ke server terputus."),
            NetErrorKind::Protocol => t!("Jawaban server tidak bisa dimengerti."),
        })?;
        if !self.detail.is_empty() {
            write!(f, " ({})", self.detail)?;
        }
        Ok(())
    }
}

impl StdError for NetError {}

pub(crate) type NetResult<T> = std::result::Result<T, NetError>;

pub(crate) trait NetStream: AsyncRead + AsyncWrite + Unpin + Send + fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + fmt::Debug> NetStream for T {}
pub(crate) type BoxStream = Box<dyn NetStream>;

/// Sambungan yang ditutup server menjadi error. async-imap menganggapnya akhir jawaban yang
/// wajar, sehingga folder terlihat kosong dan salinan lokalnya ikut terhapus.
#[derive(Debug)]
pub(crate) struct Unended(pub BoxStream);

impl AsyncRead for Unended {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.0).poll_read(cx, buf))?;
        let ended = buf.filled().len() == before && buf.remaining() > 0;
        Poll::Ready(if ended { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(()) })
    }
}

impl AsyncWrite for Unended {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

/// Membatasi waktu supaya server yang diam tidak menggantung aplikasi.
pub(crate) async fn timed<T, E: Into<NetError>>(
    limit: Duration,
    work: impl Future<Output = std::result::Result<T, E>>,
) -> NetResult<T> {
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result.map_err(Into::into),
        Err(_) => Err(NetError::timeout()),
    }
}

/// DNS dan TCP. Dipakai juga sebelum SMTP supaya penyebab gagalnya bisa dibedakan.
pub(crate) async fn connect_tcp(server: &Server) -> NetResult<TcpStream> {
    timed(CONNECT_TIMEOUT, async {
        let addrs: Vec<_> = tokio::net::lookup_host((server.host.as_str(), server.port))
            .await
            .map_err(|e| NetError::new(NetErrorKind::Dns, e))?
            .collect();
        let stream = TcpStream::connect(&addrs[..]).await.map_err(|e| match e.kind() {
            io::ErrorKind::ConnectionRefused => NetError::new(NetErrorKind::Refused, ""),
            io::ErrorKind::TimedOut => NetError::timeout(),
            _ => NetError::new(NetErrorKind::Lost, e),
        })?;
        // Perintahnya pendek-pendek. Tanpa ini tiap perintah bisa tertunda 40 md.
        let _ = stream.set_nodelay(true);
        Ok::<_, NetError>(stream)
    })
    .await
}

pub(crate) async fn start_tls(host: &str, stream: BoxStream) -> NetResult<BoxStream> {
    let connector = native_tls::TlsConnector::new().map_err(|e| tls_error(&e))?;
    let stream = tokio_native_tls::TlsConnector::from(connector)
        .connect(host, stream)
        .await
        .map_err(|e| tls_error(&e))?;
    Ok(Box::new(stream))
}

/// Membedakan sertifikat yang ditolak dari kegagalan TLS lain lewat isi pesannya.
pub(crate) fn tls_error(error: &dyn StdError) -> NetError {
    let text = error.to_string();
    let kind =
        if is_certificate_error(&text) { NetErrorKind::Certificate } else { NetErrorKind::Tls };
    NetError::new(kind, text)
}

/// native-tls tidak membuka kode error aslinya. Di Windows kodenya selalu tertulis sebagai
/// `(os error N)`, di Linux pesannya berasal dari OpenSSL.
pub(crate) fn is_certificate_error(text: &str) -> bool {
    const CODES: [u32; 9] = [
        0x8009_0322, // SEC_E_WRONG_PRINCIPAL
        0x8009_0325, // SEC_E_UNTRUSTED_ROOT
        0x8009_0327, // SEC_E_CERT_UNKNOWN
        0x8009_0328, // SEC_E_CERT_EXPIRED
        0x800B_0101, // CERT_E_EXPIRED
        0x800B_0109, // CERT_E_UNTRUSTEDROOT
        0x800B_010A, // CERT_E_CHAINING
        0x800B_010C, // CERT_E_REVOKED
        0x800B_010F, // CERT_E_CN_NO_MATCH
    ];
    text.contains("certificate verify failed")
        || text
            .rsplit_once("(os error ")
            .and_then(|(_, rest)| rest.split(')').next())
            .and_then(|code| code.parse::<i32>().ok())
            .is_some_and(|code| CODES.contains(&(code as u32)))
}
