/// Pesan di sini tampil ke pengguna. Jangan pernah menyertakan kunci atau SQL.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "Kunci database tidak ditemukan di Windows Credential Manager. \
         Data yang ada tidak diubah, tetapi tidak bisa dibuka tanpa kunci tersebut."
    )]
    KeyMissing,
    #[error("Kunci database di Windows Credential Manager rusak.")]
    KeyInvalid,
    #[error("Windows Credential Manager tidak bisa diakses: {0}")]
    KeyStore(#[source] keyring_core::Error),
    #[error("Kunci acak tidak bisa dibuat oleh Windows.")]
    Random,
    #[error("Database tidak bisa dibuka. Kuncinya tidak cocok atau filenya rusak.")]
    WrongKeyOrCorrupt,
    #[error("Enkripsi database tidak tersedia pada aplikasi ini.")]
    EncryptionUnavailable,
    #[error(
        "Database dibuat oleh versi aplikasi yang lebih baru (skema {found}, \
         aplikasi ini mendukung sampai {supported}). Perbarui aplikasi."
    )]
    SchemaTooNew { found: usize, supported: usize },
    #[error(transparent)]
    Net(#[from] crate::net::NetError),
    /// Masukan pengguna yang perlu diperbaiki. Isinya sudah berupa kalimat lengkap.
    #[error("{0}")]
    Invalid(String),
    #[error("Data yang diminta sudah tidak ada.")]
    NotFound,
    #[error("File database tidak bisa diakses: {0}")]
    Io(#[from] std::io::Error),
    #[error("Kesalahan database: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

impl Error {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
