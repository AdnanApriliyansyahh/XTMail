//! Bagian khusus Windows: notifikasi, waktu diam, dan mulai otomatis. Fungsinya sama dengan
//! `system_linux.rs`.

use std::time::Duration;

use tauri::AppHandle;
use tauri_winrt_notification::{Sound, Toast};
use windows_registry::{CURRENT_USER, Type};

use crate::desktop::{HIDDEN, name};

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// Ikon tray selalu ada di Windows, jadi jendela yang disembunyikan bisa dibuka lagi.
pub fn has_tray() -> bool {
    true
}

pub fn notify(
    app: &AppHandle,
    title: &str,
    line1: &str,
    line2: &str,
    clicked: impl Fn() + Send + 'static,
) -> Outcome {
    // Windows mengenali aplikasi dari pintasan di menu Start yang dibuat installer. Saat
    // pengembangan pintasan itu tidak ada, jadi notifikasi dipinjamkan ke PowerShell.
    let id = match cfg!(debug_assertions) {
        true => Toast::POWERSHELL_APP_ID,
        false => &app.config().identifier,
    };
    Toast::new(id)
        .title(title)
        .text1(line1)
        .text2(line2)
        .sound(Some(Sound::Mail))
        .on_activated(move |_| {
            clicked();
            Ok(())
        })
        .show()?;
    Ok(())
}

/// Lama keyboard dan mouse tidak disentuh, di seluruh Windows.
pub fn idle() -> Option<Duration> {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // Aman: `last` hidup selama panggilan dan ukurannya sudah diisi seperti yang diminta Windows.
    let millis = unsafe {
        match GetLastInputInfo(&mut last) {
            0 => return None,
            _ => GetTickCount().wrapping_sub(last.dwTime),
        }
    };
    Some(Duration::from_millis(millis.into()))
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Tempat Windows mencatat program yang dimatikan pengguna lewat Task Manager.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub fn autostart(app: &AppHandle) -> bool {
    let name = name(app);
    let listed = CURRENT_USER.open(RUN).is_ok_and(|key| key.get_string(&name).is_ok());
    // Byte pertama ganjil berarti dimatikan.
    let disabled = CURRENT_USER
        .open(APPROVED)
        .and_then(|key| key.get_value(&name))
        .is_ok_and(|value| value.ty() == Type::Bytes && value.first().is_some_and(|b| b % 2 == 1));
    listed && !disabled
}

/// Nama nilainya sama dengan nama produk, karena uninstaller menghapusnya dengan nama itu.
pub fn set_autostart(app: &AppHandle, enabled: bool) -> Outcome {
    let name = name(app);
    let run = CURRENT_USER.create(RUN)?;
    if let Ok(key) = CURRENT_USER.options().read().write().open(APPROVED) {
        let _ = key.remove_value(&name);
    }
    if enabled {
        let exe = std::env::current_exe()?;
        run.set_string(&name, format!("\"{}\" {HIDDEN}", exe.display()))?;
    } else if run.get_string(&name).is_ok() {
        run.remove_value(&name)?;
    }
    Ok(())
}
