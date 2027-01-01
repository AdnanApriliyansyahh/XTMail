//! Hal-hal khusus Windows di luar jendela: notifikasi, ikon tray, dan mulai otomatis.

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant, SystemTime},
};

use mail_core::{
    Arrival,
    settings::{Settings, Theme},
};
use tauri::{
    AppHandle, Emitter, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_winrt_notification::{Sound, Toast};
use windows_registry::{CURRENT_USER, Type};

use crate::{AppState, lock};

/// Argumen untuk mulai tanpa membuka jendela, dipakai saat komputer dinyalakan.
pub const HIDDEN: &str = "--tray";

fn name(app: &AppHandle) -> String {
    app.package_info().name.clone()
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Mengikuti tema pilihan pengguna, termasuk bingkai jendela dan isi email.
pub fn apply_theme(app: &AppHandle, theme: Theme) {
    let theme = match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    };
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(theme);
    }
}

/// Menyembunyikan jendela ke tray. `false` jika pengguna memilih menutup aplikasi.
pub fn hide(app: &AppHandle) -> bool {
    let Ok(mail) = app.state::<AppState>().behind_lock() else { return false };
    if !mail.settings().is_ok_and(|s| s.tray) {
        return false;
    }
    let Some(window) = app.get_webview_window("main") else { return false };
    if window.hide().is_err() {
        return false;
    }
    let _ = app.emit("hidden", ());
    if mail.first_time("tray").unwrap_or(false) {
        let _ = toast(
            app,
            "Aplikasi tetap berjalan",
            "Email tetap diterima dan dikirim. Buka lagi lewat ikon di dekat jam.",
            "Ini bisa diubah di Pengaturan.",
            None,
        );
    }
    true
}

/// Tampilan menyimpan ketikan terakhir lebih dulu, lalu memanggil `quit`. Jika tampilan
/// tidak menjawab, permintaan yang kedua langsung dituruti.
pub fn request_quit(app: &AppHandle) {
    let state = app.state::<AppState>();
    let again = lock(&state.closing)
        .replace(Instant::now())
        .is_some_and(|last| last.elapsed() < Duration::from_secs(5));
    if again || state.behind_lock().is_err() || app.emit("closing", ()).is_err() {
        app.exit(0);
    }
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Buka")?,
            &item("compose", "Tulis email")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Keluar")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::new()
        .tooltip(name(app))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "compose" => {
                show(app);
                let _ = app.emit("compose", ());
            }
            _ => request_quit(app),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Notifikasi Windows. Jika diklik, jendela dibuka, beserta email `message` jika ada.
pub fn toast(
    app: &AppHandle,
    title: &str,
    line1: &str,
    line2: &str,
    message: Option<i64>,
) -> Result<(), String> {
    // Windows mengenali aplikasi dari pintasan di menu Start yang dibuat installer. Saat
    // pengembangan pintasan itu tidak ada, jadi notifikasi dipinjamkan ke PowerShell.
    let id = match cfg!(debug_assertions) {
        true => Toast::POWERSHELL_APP_ID,
        false => &app.config().identifier,
    };
    let handle = app.clone();
    Toast::new(id)
        .title(title)
        .text1(line1)
        .text2(line2)
        .sound(Some(Sound::Mail))
        .on_activated(move |_| {
            show(&handle);
            if message.is_some() {
                let _ = handle.emit("open", message);
            }
            Ok(())
        })
        .show()
        .map_err(|_| "Windows tidak bisa menampilkan notifikasi.".into())
}

/// Lama keyboard dan mouse tidak disentuh, di seluruh Windows.
fn idle() -> Duration {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // Aman: `last` hidup selama panggilan dan ukurannya sudah diisi seperti yang diminta Windows.
    let millis = unsafe {
        match GetLastInputInfo(&mut last) {
            0 => 0,
            _ => GetTickCount().wrapping_sub(last.dwTime),
        }
    };
    Duration::from_millis(millis.into())
}

/// Mengunci sendiri setelah komputer ditinggal. Tampilan diberi waktu sebentar untuk
/// menyimpan ketikan, tetapi kuncinya tetap berlaku walau tampilan tidak menjawab.
pub fn watch_idle(app: AppHandle) {
    std::thread::spawn(move || {
        let mut before = SystemTime::now();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            // Sentuhan yang membangunkan laptop menghapus hitungan Windows, jadi lamanya
            // tertidur dilihat dari jam.
            let asleep = before.elapsed().unwrap_or_default();
            before = SystemTime::now();
            let state = app.state::<AppState>();
            if state.locked() {
                continue;
            }
            let Ok(pin) =
                state.behind_lock().and_then(|m| m.pin_status().map_err(|e| e.to_string()))
            else {
                continue;
            };
            let limit = Duration::from_secs(u64::from(pin.minutes) * 60);
            if !pin.enabled || limit.is_zero() || idle().max(asleep) < limit {
                continue;
            }
            let unlocks = state.unlocks.load(Ordering::SeqCst);
            let _ = app.emit("lock", ());
            std::thread::sleep(Duration::from_secs(3));
            // PIN bisa sudah diketik dalam tiga detik itu. Mengunci lagi akan menolak semua
            // perintah tanpa ada layar untuk memasukkan PIN.
            if state.unlocks.load(Ordering::SeqCst) == unlocks {
                state.locked.store(true, Ordering::SeqCst);
            }
        }
    });
}

/// Selama terkunci, notifikasi tidak menyebut pengirim dan subjek.
fn notify_settings(app: &AppHandle) -> Option<Settings> {
    let state = app.state::<AppState>();
    let mut settings = state.behind_lock().ok()?.settings().ok()?;
    settings.notify_content &= !state.locked();
    Some(settings)
}

/// Isi email tidak pernah dicatat, hanya diteruskan ke Windows jika pengguna mengizinkan.
pub fn announce(app: &AppHandle, arrived: &[Arrival]) {
    let (Some(settings), Some(first)) = (notify_settings(app), arrived.first()) else { return };
    if !settings.notify {
        return;
    }
    let account = &first.account;
    let _ = match arrived {
        [one] if settings.notify_content => {
            let subject = if one.subject.is_empty() { "(tanpa subjek)" } else { &one.subject };
            let from = if one.from.is_empty() { "(tanpa pengirim)" } else { &one.from };
            toast(app, from, subject, account, Some(one.id))
        }
        [one] => toast(app, "Email baru", account, "", Some(one.id)),
        many => {
            let mut names: Vec<&str> = Vec::new();
            for a in many.iter().filter(|a| settings.notify_content && !a.from.is_empty()) {
                if !names.contains(&&*a.from) {
                    names.push(&a.from);
                }
            }
            let more = if names.len() > 3 { ", dan lainnya" } else { "" };
            let names = names.iter().take(3).copied().collect::<Vec<_>>().join(", ") + more;
            toast(app, &format!("{} email baru", many.len()), account, &names, None)
        }
    };
}

/// Email terkirim yang belum dibalas sampai waktu pengingatnya.
pub fn remind(app: &AppHandle, due: &[Arrival]) {
    let (Some(settings), Some(first)) = (notify_settings(app), due.first()) else { return };
    if !settings.notify {
        return;
    }
    let _ = match due {
        [one] if settings.notify_content => {
            let title = format!("Belum dibalas: {}", one.from);
            toast(app, &title, &one.subject, &one.account, Some(one.id))
        }
        [one] => toast(app, "Email Anda belum dibalas", &one.account, "", Some(one.id)),
        many => {
            let title = format!("{} email belum dibalas", many.len());
            toast(app, &title, "Buka Belum dibalas untuk melihatnya.", "", Some(first.id))
        }
    };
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
pub fn set_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let name = name(app);
    let write = || -> std::result::Result<(), Box<dyn std::error::Error>> {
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
    };
    write().map_err(|_| "Pengaturan mulai otomatis tidak bisa disimpan di Windows.".into())
}
