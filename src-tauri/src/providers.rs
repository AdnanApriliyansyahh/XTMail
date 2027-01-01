//! Penyedia yang punya login lewat browser, dari Client ID yang diisi saat build.

use mail_core::oauth::{Kind, Provider};

pub fn all() -> Vec<Provider> {
    #[cfg(debug_assertions)]
    if std::env::var_os("OAUTH_UJI").is_some() {
        return test_server();
    }
    let google = option_env!("GOOGLE_CLIENT_ID")
        .map(|id| Provider::new(Kind::Google, id, option_env!("GOOGLE_CLIENT_SECRET")));
    let microsoft =
        option_env!("MICROSOFT_CLIENT_ID").map(|id| Provider::new(Kind::Microsoft, id, None));
    google.into_iter().chain(microsoft).collect()
}

/// Penyedia tiruan dari `mail-server.mjs --manual`. Tidak ada di build rilis.
#[cfg(debug_assertions)]
fn test_server() -> Vec<Provider> {
    use mail_core::net::{Security, Server};
    let local = |port| Server { host: "127.0.0.1".into(), port, security: Security::None };
    [(Kind::Google, 14301), (Kind::Microsoft, 14302)]
        .map(|(kind, imap)| Provider {
            authorize_url: "http://127.0.0.1:14080/authorize".into(),
            token_url: "http://127.0.0.1:14080/token".into(),
            imap: local(imap),
            smtp: local(14250),
            ..Provider::new(kind, "klien-uji", None)
        })
        .into()
}
