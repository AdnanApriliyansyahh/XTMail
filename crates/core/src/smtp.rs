//! Sambungan, login, dan pengiriman SMTP.

use std::{error::Error as StdError, time::Duration};

use lettre::{
    address::Envelope,
    transport::smtp::{
        Error as SmtpError,
        authentication::{Credentials, Mechanism},
        client::{AsyncSmtpConnection, TlsParameters},
        extension::ClientId,
    },
};

use crate::{
    accounts::{Login, Secret},
    net::{self, NetError, NetErrorKind, NetResult, Security, timed},
};

const SEND_TIMEOUT: Duration = Duration::from_secs(300);

impl From<SmtpError> for NetError {
    fn from(error: SmtpError) -> Self {
        let detail = error.source().map(ToString::to_string).unwrap_or_default();
        if error.is_permanent() || error.is_transient() {
            let code = error.status().map(|c| c.to_string()).unwrap_or_default();
            Self::new(NetErrorKind::Rejected, format!("{code} {detail}").trim())
        } else if error.is_tls() || net::is_certificate_error(&error.to_string()) {
            net::tls_error(&error)
        } else if error.is_timeout() {
            Self::timeout()
        } else if error.is_response() || error.is_client() {
            Self::new(NetErrorKind::Protocol, detail)
        } else {
            Self::new(NetErrorKind::Lost, detail)
        }
    }
}

pub(crate) struct Connection(AsyncSmtpConnection);

pub(crate) enum SendError {
    /// Server menolak, jadi email pasti tidak terkirim.
    Refused(NetError),
    /// Sambungan putus saat mengirim. Email mungkin sudah diterima server.
    Unknown(NetError),
}

pub(crate) async fn login(login: &Login) -> NetResult<Connection> {
    let server = &login.smtp;
    // lettre tidak membedakan DNS dari port tertutup, jadi periksa dulu sendiri.
    drop(net::connect_tcp(server).await?);

    timed(net::CONNECT_TIMEOUT * 2, async {
        // "localhost" supaya nama komputer pengguna tidak ikut terkirim.
        let hello = ClientId::Domain("localhost".into());
        let tls = || TlsParameters::new(server.host.clone()).map_err(NetError::from);
        let wrapper = match server.security {
            Security::Tls => Some(tls()?),
            _ => None,
        };
        let mut conn = AsyncSmtpConnection::connect_tokio1(
            (server.host.as_str(), server.port),
            Some(net::CONNECT_TIMEOUT),
            &hello,
            wrapper,
            None,
        )
        .await
        .map_err(|e| match server.security {
            // TCP sudah terbukti tersambung, jadi yang gagal di sini adalah TLS-nya.
            Security::Tls if e.status().is_none() && !e.is_timeout() => net::tls_error(&e),
            _ => e.into(),
        })?;
        if server.security == Security::StartTls {
            if !conn.can_starttls() {
                return Err(NetError::new(NetErrorKind::NoStartTls, ""));
            }
            conn.starttls(tls()?, &hello).await?;
        }
        let (secret, mechanisms): (_, &[Mechanism]) = match &login.secret {
            Secret::Password(p) => (p, &[Mechanism::Plain, Mechanism::Login]),
            Secret::Token(t) => (t, &[Mechanism::Xoauth2]),
        };
        let credentials = Credentials::new(login.username.clone(), secret.as_str().to_owned());
        conn.auth(mechanisms, &credentials).await.map_err(|e| {
            // lettre berhenti dengan error client saat server menjelaskan penolakan token.
            let token = matches!(login.secret, Secret::Token(_));
            let refused = e.is_permanent() || (token && e.is_client());
            let mut error = NetError::from(e);
            if refused {
                error.kind = NetErrorKind::Auth;
            }
            error
        })?;
        Ok(Connection(conn))
    })
    .await
}

impl Connection {
    pub(crate) async fn quit(mut self) {
        let _ = timed(Duration::from_secs(5), self.0.quit()).await;
    }

    pub(crate) async fn send(&mut self, to: &Envelope, raw: &[u8]) -> Result<(), SendError> {
        match timed(SEND_TIMEOUT, self.0.send(to, raw)).await {
            Ok(_) => Ok(()),
            Err(e) if e.is_answer() => Err(SendError::Refused(e)),
            Err(e) => Err(SendError::Unknown(e)),
        }
    }
}
