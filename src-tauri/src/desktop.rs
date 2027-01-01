//! Hal-hal di luar jendela: notifikasi, ikon tray, kunci otomatis, dan mulai otomatis. Yang
//! berbeda di tiap sistem ada di `system_windows.rs` dan `system_linux.rs`.

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant, SystemTime},
};

use mail_core::{
    Arrival,
    settings::{Settings, Theme},
    t,
};
use tauri::{
    AppHandle, Emitter, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{AppState, lock, system};

/// Argumen untuk mulai tanpa membuka jendela, dipakai saat komputer dinyalakan.
pub const HIDDEN: &str = "--tray";
const TRAY: &str = "main";

pub fn name(app: &AppHandle) -> String {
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

/// Menyembunyikan jendela ke tray, atau mengecilkannya jika tray tidak ada. `false` jika pengguna memilih menutup aplikasi.
pub fn hide(app: &AppHandle) -> bool {
    let Ok(mail) = app.state::<AppState>().behind_lock() else { return false };
    if !mail.settings().is_ok_and(|s| s.tray) {
        return false;
    }
    let Some(window) = app.get_webview_window("main") else { return false };
    if !system::has_tray() {
        return window.minimize().is_ok();
    }
    if window.hide().is_err() {
        return false;
    }
    let _ = app.emit("hidden", ());
    if mail.first_time("tray").unwrap_or(false) {
        let _ = toast(
            app,
            t!("Aplikasi tetap berjalan"),
            t!("Email tetap diterima dan dikirim. Buka lagi lewat ikon di dekat jam."),
            t!("Ini bisa diubah di Pengaturan."),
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

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    Menu::with_items(
        app,
        &[
            &item("open", t!("Buka"))?,
            &item("compose", t!("Tulis email"))?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", t!("Keluar"))?,
        ],
    )
}

/// Menu tray dibuat sebelum database terbuka, jadi bahasanya disusulkan.
pub fn name_tray(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app)?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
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

/// Notifikasi sistem. Jika diklik, jendela dibuka, beserta email `message` jika ada.
pub fn toast(
    app: &AppHandle,
    title: &str,
    line1: &str,
    line2: &str,
    message: Option<i64>,
) -> Result<(), String> {
    let handle = app.clone();
    system::notify(app, title, line1, line2, move || {
        show(&handle);
        if message.is_some() {
            let _ = handle.emit("open", message);
        }
    })
    .map_err(|_| t!("Notifikasi tidak bisa ditampilkan.").into())
}

/// Lama komputer ditinggal. Jika sistem tidak memberitahukannya, dihitung sejak aplikasi ini
/// terakhir disentuh.
fn idle(state: &AppState) -> Duration {
    system::idle().unwrap_or_else(|| lock(&state.touched).elapsed())
}

/// Mengunci sendiri setelah komputer ditinggal. Tampilan diberi waktu sebentar untuk
/// menyimpan ketikan, tetapi kuncinya tetap berlaku walau tampilan tidak menjawab.
pub fn watch_idle(app: AppHandle) {
    std::thread::spawn(move || {
        let mut before = SystemTime::now();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            // Sentuhan yang membangunkan laptop menghapus hitungan sistem, jadi lamanya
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
            if !pin.enabled || limit.is_zero() || idle(&state).max(asleep) < limit {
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

/// Isi email tidak pernah dicatat, hanya diteruskan ke sistem jika pengguna mengizinkan.
pub fn announce(app: &AppHandle, arrived: &[Arrival]) {
    let (Some(settings), Some(first)) = (notify_settings(app), arrived.first()) else { return };
    if !settings.notify {
        return;
    }
    let account = &first.account;
    let _ = match arrived {
        [one] if settings.notify_content => {
            let subject = if one.subject.is_empty() { t!("(tanpa subjek)") } else { &one.subject };
            let from = if one.from.is_empty() { t!("(tanpa pengirim)") } else { &one.from };
            toast(app, from, subject, account, Some(one.id))
        }
        [one] => toast(app, t!("Email baru"), account, "", Some(one.id)),
        many => {
            let mut names: Vec<&str> = Vec::new();
            for a in many.iter().filter(|a| settings.notify_content && !a.from.is_empty()) {
                if !names.contains(&&*a.from) {
                    names.push(&a.from);
                }
            }
            let more = if names.len() > 3 { t!(", dan lainnya") } else { "" };
            let names = names.iter().take(3).copied().collect::<Vec<_>>().join(", ") + more;
            toast(app, &t!("{count} email baru", count = many.len()), account, &names, None)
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
            let title = t!("Belum dibalas: {from}", from = one.from);
            toast(app, &title, &one.subject, &one.account, Some(one.id))
        }
        [one] => toast(app, t!("Email Anda belum dibalas"), &one.account, "", Some(one.id)),
        many => {
            let title = t!("{count} email belum dibalas", count = many.len());
            toast(app, &title, t!("Buka Belum dibalas untuk melihatnya."), "", Some(first.id))
        }
    };
}

pub fn autostart(app: &AppHandle) -> bool {
    system::autostart(app)
}

pub fn set_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    system::set_autostart(app, enabled)
        .map_err(|_| t!("Pengaturan mulai otomatis tidak bisa disimpan.").into())
}
