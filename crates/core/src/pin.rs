//! Kunci aplikasi dengan PIN (KM-11). Melindungi layar dari orang lain yang memakai
//! komputer ini, bukan lapisan enkripsi tambahan: kunci database tetap dipegang Windows.

use openssl::{hash::MessageDigest, memcmp, pkcs5::pbkdf2_hmac};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{Error, Result, settings, store::now, t};

/// Tidak ikut dicadangkan, supaya backup selalu bisa dipulihkan dengan passwordnya sendiri.
pub(crate) const KEY: &str = "pin";
const ITERATIONS: usize = 600_000;
/// Pilihan mengunci sendiri, dalam menit. 0 berarti hanya saat dibuka dan dikunci manual.
const MINUTES: [u32; 6] = [0, 1, 5, 15, 30, 60];
const FREE_TRIES: u32 = 5;
/// Tanpa huruf dan angka yang mirip.
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Serialize, Deserialize)]
struct Secret {
    salt: [u8; 16],
    hash: [u8; 32],
}

impl Secret {
    fn derive(text: &str, salt: &[u8; 16]) -> Result<[u8; 32]> {
        let mut hash = [0u8; 32];
        pbkdf2_hmac(text.as_bytes(), salt, ITERATIONS, MessageDigest::sha256(), &mut hash)
            .map_err(|_| Error::EncryptionUnavailable)?;
        Ok(hash)
    }

    fn new(text: &str) -> Result<Self> {
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|_| Error::Random)?;
        Ok(Self { hash: Self::derive(text, &salt)?, salt })
    }

    fn matches(&self, text: &str) -> Result<bool> {
        Ok(memcmp::eq(&Self::derive(text, &self.salt)?, &self.hash))
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    pin: Secret,
    recovery: Secret,
    minutes: u32,
    failed: u32,
    /// Percobaan berikutnya baru boleh setelah ini.
    until: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct PinStatus {
    pub enabled: bool,
    pub minutes: u32,
}

/// Cara sebuah kunci dibuka.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Unlocked {
    Pin,
    /// Dengan kode pemulihan. PIN-nya sudah dihapus.
    Recovery,
}

fn load(conn: &Connection) -> Result<Option<Saved>> {
    match settings::read(conn, KEY)? {
        None => Ok(None),
        // Data yang rusak tidak boleh diam-diam membuka kuncinya.
        Some(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|_| Error::invalid(t!("Pengaturan PIN rusak dan tidak bisa dibaca."))),
    }
}

fn store(conn: &Connection, saved: &Saved) -> Result<()> {
    settings::write(conn, KEY, &serde_json::to_string(saved).expect("selalu bisa ditulis"))
}

/// Terkunci juga jika datanya rusak.
pub(crate) fn enabled(conn: &Connection) -> Result<bool> {
    Ok(settings::read(conn, KEY)?.is_some())
}

pub(crate) fn status(conn: &Connection) -> Result<PinStatus> {
    let saved = load(conn)?;
    Ok(saved.map_or_else(PinStatus::default, |s| PinStatus { enabled: true, minutes: s.minutes }))
}

fn wait_after(failed: u32) -> i64 {
    match failed {
        0..FREE_TRIES => 0,
        FREE_TRIES => 30,
        6 => 60,
        7 => 5 * 60,
        _ => 15 * 60,
    }
}

fn code() -> Result<String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Random)?;
    let letters: Vec<char> = random.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect();
    Ok(letters.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-"))
}

fn plain(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase()
}

/// Memasang PIN dan mengembalikan kode pemulihan, yang hanya ditampilkan sekali.
pub(crate) fn set(conn: &Connection, current: Option<&str>, pin: &str) -> Result<String> {
    if !(4..=12).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::invalid(t!("PIN harus 4 sampai 12 angka.")));
    }
    let minutes = match load(conn)? {
        Some(saved) => {
            check_pin(conn, current)?;
            saved.minutes
        }
        None => 5,
    };
    let recovery = code()?;
    let saved = Saved {
        pin: Secret::new(pin)?,
        recovery: Secret::new(&plain(&recovery))?,
        minutes,
        failed: 0,
        until: 0,
    };
    store(conn, &saved)?;
    Ok(recovery)
}

fn check_pin(conn: &Connection, pin: Option<&str>) -> Result<()> {
    match unlock(conn, pin.unwrap_or_default())? {
        Unlocked::Pin | Unlocked::Recovery => Ok(()),
    }
}

pub(crate) fn set_minutes(conn: &Connection, minutes: u32) -> Result<()> {
    if !MINUTES.contains(&minutes) {
        return Err(Error::invalid(t!("Waktu kunci otomatis tidak sah.")));
    }
    let mut saved = load(conn)?.ok_or(Error::NotFound)?;
    saved.minutes = minutes;
    store(conn, &saved)
}

pub(crate) fn remove(conn: &Connection, pin: &str) -> Result<()> {
    check_pin(conn, Some(pin))?;
    clear(conn)
}

fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM settings WHERE key = ?1", [KEY])?;
    Ok(())
}

/// Mencoba membuka dengan PIN atau kode pemulihan. Jumlah kegagalan tersimpan, jadi menutup
/// aplikasi tidak mengulang hitungannya.
pub(crate) fn unlock(conn: &Connection, text: &str) -> Result<Unlocked> {
    let Some(mut saved) = load(conn)? else { return Ok(Unlocked::Pin) };
    let mut left = saved.until - now();
    let longest = wait_after(saved.failed);
    if left > longest {
        // Jam komputer mundur. Tanpa ini, menunggunya bisa berbulan-bulan.
        saved.until = now() + longest;
        store(conn, &saved)?;
        left = longest;
    }
    if left > 0 {
        let when = match left {
            0..=90 => t!("{left} detik", left),
            _ => t!("{minutes} menit", minutes = (left + 59) / 60),
        };
        return Err(Error::invalid(t!("Terlalu banyak percobaan. Coba lagi dalam {when}.", when)));
    }
    let text = text.trim();
    // Kode pemulihan selalu lebih panjang daripada PIN, jadi cukup satu yang dihitung.
    let recovery = plain(text);
    let found = if recovery.len() == 16 {
        saved.recovery.matches(&recovery)?.then_some(Unlocked::Recovery)
    } else {
        saved.pin.matches(text)?.then_some(Unlocked::Pin)
    };
    match found {
        Some(Unlocked::Recovery) => clear(conn)?,
        Some(Unlocked::Pin) => {
            if saved.failed > 0 {
                (saved.failed, saved.until) = (0, 0);
                store(conn, &saved)?;
            }
        }
        None => {
            saved.failed += 1;
            let wait = wait_after(saved.failed);
            saved.until = now() + wait;
            store(conn, &saved)?;
            return Err(Error::invalid(match FREE_TRIES.saturating_sub(saved.failed) {
                0 => t!("PIN salah. Tunggu sebentar sebelum mencoba lagi.").to_owned(),
                left => t!("PIN salah. Sisa {left} percobaan.", left),
            }));
        }
    }
    Ok(found.expect("sudah diperiksa"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("schema/001_settings.sql")).unwrap();
        conn
    }

    fn skip_wait(conn: &Connection) {
        conn.execute("UPDATE settings SET value = json_set(value, '$.until', 0)", []).unwrap();
    }

    #[test]
    fn a_pin_locks_and_wrong_tries_are_slowed_down() {
        let conn = database();
        assert!(!enabled(&conn).unwrap());
        for bad in ["", "123", "12a4", "1234567890123"] {
            assert!(set(&conn, None, bad).is_err(), "{bad}");
        }
        set(&conn, None, "2468").unwrap();
        assert_eq!(status(&conn).unwrap(), PinStatus { enabled: true, minutes: 5 });
        assert!(!settings::read(&conn, KEY).unwrap().unwrap().contains("2468"));
        for _ in 0..5 {
            assert!(unlock(&conn, "1111").is_err());
        }
        // PIN yang benar pun harus menunggu.
        assert!(unlock(&conn, "2468").unwrap_err().to_string().contains("Terlalu banyak"));
        skip_wait(&conn);
        assert_eq!(unlock(&conn, "2468").unwrap(), Unlocked::Pin);
        // Setelah berhasil, hitungannya mulai lagi.
        assert!(unlock(&conn, "1111").unwrap_err().to_string().contains("Sisa 4"));
    }

    #[test]
    fn changing_or_removing_needs_the_current_pin() {
        let conn = database();
        set(&conn, None, "2468").unwrap();
        assert!(set(&conn, None, "1357").is_err());
        assert!(remove(&conn, "9999").is_err());
        set(&conn, Some("2468"), "1357").unwrap();
        assert!(unlock(&conn, "2468").is_err());
        set_minutes(&conn, 15).unwrap();
        assert!(set_minutes(&conn, 7).is_err());
        assert_eq!(status(&conn).unwrap().minutes, 15);
        remove(&conn, "1357").unwrap();
        assert!(!enabled(&conn).unwrap());
    }

    #[test]
    fn the_recovery_code_opens_once_and_clears_the_pin() {
        let conn = database();
        let code = set(&conn, None, "2468").unwrap();
        assert_eq!(code.len(), 19);
        assert!(unlock(&conn, "AAAA-AAAA-AAAA-AAAA").is_err());
        let typed = code.to_lowercase().replace('-', " ");
        assert_eq!(unlock(&conn, &typed).unwrap(), Unlocked::Recovery);
        assert!(!enabled(&conn).unwrap());
    }

    #[test]
    fn a_clock_set_back_does_not_lock_for_months() {
        let conn = database();
        set(&conn, None, "2468").unwrap();
        (0..5).for_each(|_| assert!(unlock(&conn, "1111").is_err()));
        let far = now() + 90 * 86_400;
        conn.execute("UPDATE settings SET value = json_set(value, '$.until', ?1)", [far]).unwrap();
        assert!(unlock(&conn, "2468").unwrap_err().to_string().contains("30 detik"));
        assert!(load(&conn).unwrap().unwrap().until <= now() + 30);
    }

    #[test]
    fn a_damaged_setting_stays_locked() {
        let conn = database();
        settings::write(&conn, KEY, "rusak").unwrap();
        assert!(enabled(&conn).unwrap());
        assert!(unlock(&conn, "").is_err());
    }
}
