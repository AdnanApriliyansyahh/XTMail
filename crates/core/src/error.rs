use crate::{key::PLACE, t};

fn key_store(error: &keyring_core::Error) -> String {
    t!("{place} tidak bisa diakses: {error}", place = PLACE, error)
}

fn too_new(found: &usize, supported: &usize) -> String {
    t!(
        "Database dibuat oleh versi aplikasi yang lebih baru (skema {found}, \
         aplikasi ini mendukung sampai {supported}). Perbarui aplikasi.",
        found,
        supported
    )
}

fn io(error: &std::io::Error) -> String {
    t!("File database tidak bisa diakses: {error}", error)
}

fn sqlite(error: &rusqlite::Error) -> String {
    t!("Kesalahan database: {error}", error)
}

/// Pesan di sini tampil ke pengguna. Jangan pernah menyertakan kunci atau SQL.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", t!(
        "Kunci database tidak ditemukan di {place}. \
         Data yang ada tidak diubah, tetapi tidak bisa dibuka tanpa kunci tersebut.",
        place = PLACE
    ))]
    KeyMissing,
    #[error("{}", t!("Kunci database di {place} rusak.", place = PLACE))]
    KeyInvalid,
    #[error("{}", key_store(.0))]
    KeyStore(#[source] keyring_core::Error),
    #[error("{}", t!("Kunci acak tidak bisa dibuat oleh sistem."))]
    Random,
    #[error("{}", t!("Database tidak bisa dibuka. Kuncinya tidak cocok atau filenya rusak."))]
    WrongKeyOrCorrupt,
    #[error("{}", t!("Enkripsi database tidak tersedia pada aplikasi ini."))]
    EncryptionUnavailable,
    #[error("{}", too_new(.found, .supported))]
    SchemaTooNew { found: usize, supported: usize },
    #[error(transparent)]
    Net(#[from] crate::net::NetError),
    /// Masukan pengguna yang perlu diperbaiki. Isinya sudah berupa kalimat lengkap.
    #[error("{0}")]
    Invalid(String),
    #[error("{}", t!("Data yang diminta sudah tidak ada."))]
    NotFound,
    #[error("{}", io(.0))]
    Io(#[from] std::io::Error),
    #[error("{}", sqlite(.0))]
    Sqlite(#[from] rusqlite::Error),
}

impl Error {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
