//! Pengaturan umum. Disimpan sebagai satu nilai JSON supaya pengaturan baru cukup
//! punya nilai bawaan, tanpa migrasi.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Pilihan waktu untuk mengurungkan kirim, dalam detik (TL-6).
pub const UNDO_CHOICES: [u8; 4] = [5, 10, 20, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: Theme,
    pub notify: bool,
    /// Pengirim dan subjek ikut tampil di notifikasi, yang bisa terlihat orang lain.
    pub notify_content: bool,
    pub undo_seconds: u8,
    /// Menutup jendela hanya menyembunyikannya ke system tray.
    pub tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            notify: true,
            notify_content: true,
            undo_seconds: 10,
            tray: true,
        }
    }
}

const KEY: &str = "umum";

pub(crate) fn read(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

pub(crate) fn write(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

/// Nilai yang tidak dikenali tidak boleh membuat aplikasi gagal dibuka atau email gagal
/// dikirim, jadi dipakai nilai bawaan.
pub(crate) fn get(conn: &Connection) -> Result<Settings> {
    let saved = read(conn, KEY)?;
    Ok(saved.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
}

pub(crate) fn set(conn: &Connection, settings: &Settings) -> Result<()> {
    if !UNDO_CHOICES.contains(&settings.undo_seconds) {
        return Err(Error::invalid("Waktu urungkan kirim tidak sah."));
    }
    write(conn, KEY, &serde_json::to_string(settings).expect("pengaturan selalu bisa ditulis"))
}

/// `true` hanya pada panggilan pertama untuk nama ini, untuk petunjuk yang cukup sekali.
pub(crate) fn first_time(conn: &Connection, name: &str) -> Result<bool> {
    let key = format!("sudah:{name}");
    let first = read(conn, &key)?.is_none();
    if first {
        write(conn, &key, "1")?;
    }
    Ok(first)
}
