//! Kunci database 256-bit dan tempat menyimpannya.

use std::collections::HashMap;

use keyring_core::{Entry, api::CredentialStoreApi};
use zeroize::{Zeroize, Zeroizing};

use crate::{Error, Result};

const KEY_LEN: usize = 32;

/// Sengaja tanpa `Debug`, supaya kunci tidak bisa masuk log.
pub struct DbKey(Zeroizing<[u8; KEY_LEN]>);

impl DbKey {
    pub fn generate() -> Result<Self> {
        let mut bytes = Zeroizing::new([0; KEY_LEN]);
        getrandom::fill(bytes.as_mut()).map_err(|_| Error::Random)?;
        Ok(Self(bytes))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let bytes: [u8; KEY_LEN] = bytes.try_into().map_err(|_| Error::KeyInvalid)?;
        Ok(Self(Zeroizing::new(bytes)))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_ref()
    }

    /// Bentuk `x'…'`: SQLCipher memakai byte ini langsung sebagai kunci.
    pub(crate) fn to_sqlcipher(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("x'{}'", hex(self.as_bytes()).as_str()))
    }
}

pub(crate) fn hex(bytes: &[u8]) -> Zeroizing<String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    // Kapasitas penuh sejak awal, supaya tidak ada salinan yang tertinggal di memori.
    let mut out = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    for b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 15)] as char);
    }
    out
}

pub trait KeyStore {
    /// `None` hanya jika kunci benar-benar tidak ada. Gangguan lain adalah error.
    fn load(&self) -> Result<Option<DbKey>>;
    fn save(&self, key: &DbKey) -> Result<()>;
}

/// Menyimpan kunci di Windows Credential Manager milik pengguna saat ini.
pub struct WindowsKeyStore {
    entry: Entry,
}

impl WindowsKeyStore {
    pub fn new(service: &str) -> Result<Self> {
        // "Local": kunci tidak ikut berpindah ke komputer lain lewat roaming profile.
        let options = HashMap::from([("persistence", "Local")]);
        let entry = windows_native_keyring_store::Store::new()
            .and_then(|store| store.build(service, "database-key", Some(&options)))
            .map_err(Error::KeyStore)?;
        Ok(Self { entry })
    }

    pub fn delete(&self) -> Result<()> {
        self.entry.delete_credential().map_err(Error::KeyStore)
    }
}

impl KeyStore for WindowsKeyStore {
    fn load(&self) -> Result<Option<DbKey>> {
        match self.entry.get_secret() {
            Ok(mut bytes) => {
                let key = DbKey::from_bytes(&bytes);
                bytes.zeroize();
                key.map(Some)
            }
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(Error::KeyStore(e)),
        }
    }

    fn save(&self, key: &DbKey) -> Result<()> {
        self.entry.set_secret(key.as_bytes()).map_err(Error::KeyStore)
    }
}
