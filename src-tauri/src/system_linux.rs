//! Bagian khusus Linux: notifikasi, waktu diam, dan mulai otomatis. Fungsinya sama dengan
//! `system_windows.rs`.

use std::{env, fs, path::PathBuf, sync::mpsc, thread, time::Duration};

use notify_rust::Notification;
use tauri::{AppHandle, Manager};
use zbus::blocking::{Connection, fdo::DBusProxy};

use crate::desktop::{HIDDEN, name};

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// D-Bus dipanggil dari thread sendiri, karena panggilan yang menunggu tidak boleh berjalan
/// di dalam runtime async milik Tauri.
fn on_bus<T: Send + 'static>(
    call: impl FnOnce(&Connection) -> zbus::Result<T> + Send + 'static,
) -> Option<T> {
    thread::spawn(move || call(&Connection::session()?)).join().ok()?.ok()
}

/// GNOME tanpa ekstensi AppIndicator tidak menampilkan ikon tray. Jendela yang disembunyikan
/// di sana tidak punya jalan untuk dibuka lagi.
pub fn has_tray() -> bool {
    on_bus(|bus| {
        let host = "org.kde.StatusNotifierWatcher".try_into()?;
        Ok(DBusProxy::new(bus)?.name_has_owner(host)?)
    })
    .unwrap_or(false)
}

pub fn notify(
    app: &AppHandle,
    title: &str,
    line1: &str,
    line2: &str,
    clicked: impl Fn() + Send + 'static,
) -> Outcome {
    let body: Vec<String> =
        [line1, line2].into_iter().filter(|l| !l.is_empty()).map(plain).collect();
    let mut notification = Notification::new();
    notification
        .appname(&name(app))
        .summary(title)
        .body(&body.join("\n"))
        .icon("xtmail")
        .action("default", "");
    let (shown, result) = mpsc::channel();
    // Menunggu klik sampai notifikasinya ditutup.
    thread::spawn(move || match notification.show() {
        Ok(handle) => {
            let _ = shown.send(Ok(()));
            let _ = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
                if matches!(response, notify_rust::NotificationResponse::Default) {
                    clicked();
                }
            });
        }
        Err(e) => {
            let _ = shown.send(Err(e));
        }
    });
    result.recv_timeout(Duration::from_secs(5))??;
    Ok(())
}

/// Isi notifikasi di Linux dibaca sebagai markup, padahal subjek ditentukan pengirim.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Lama keyboard dan mouse tidak disentuh. Hanya GNOME yang memberitahukannya dengan cara
/// yang bisa dipercaya; `None` berarti dihitung dari pemakaian aplikasi ini saja.
pub fn idle() -> Option<Duration> {
    on_bus(|bus| {
        let reply = bus.call_method(
            Some("org.gnome.Mutter.IdleMonitor"),
            "/org/gnome/Mutter/IdleMonitor/Core",
            Some("org.gnome.Mutter.IdleMonitor"),
            "GetIdletime",
            &(),
        )?;
        reply.body().deserialize::<u64>()
    })
    .map(Duration::from_millis)
}

fn autostart_file(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().config_dir()?.join("autostart").join(format!("{}.desktop", name(app))))
}

pub fn autostart(app: &AppHandle) -> bool {
    let Ok(text) = autostart_file(app).map(|file| fs::read_to_string(file).unwrap_or_default())
    else {
        return false;
    };
    // Pengaturan desktop mematikan program dengan baris ini, tanpa menghapus filenya.
    let off = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];
    !text.is_empty() && !text.lines().any(|line| off.contains(&line.trim()))
}

pub fn set_autostart(app: &AppHandle, enabled: bool) -> Outcome {
    let file = autostart_file(app)?;
    if enabled {
        // AppImage berjalan dari folder sementara. Lokasi file aslinya ada di variabel ini.
        let exe = match env::var_os("APPIMAGE") {
            Some(path) => PathBuf::from(path),
            None => env::current_exe()?,
        };
        let exe = exe.to_str().ok_or("lokasi aplikasi bukan UTF-8")?;
        fs::create_dir_all(file.parent().ok_or("folder autostart tidak ada")?)?;
        fs::write(
            file,
            format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={} {HIDDEN}\nIcon=xtmail\n\
                 Terminal=false\nX-GNOME-Autostart-enabled=true\n",
                name(app),
                quoted(exe)
            ),
        )?;
    } else if file.exists() {
        fs::remove_file(file)?;
    }
    Ok(())
}

/// Aturan kutip untuk `Exec` di file `.desktop`. Garis miring terbalik dibaca dua kali.
fn quoted(path: &str) -> String {
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_quoted_for_desktop_files() {
        assert_eq!(quoted("/opt/My Apps/x"), "\"/opt/My Apps/x\"");
        assert_eq!(quoted("/a$b%c"), "\"/a\\\\$b%%c\"");
    }

    #[test]
    fn senders_cannot_style_a_notification() {
        assert_eq!(plain("<b>A & B</b>"), "&lt;b&gt;A &amp; B&lt;/b&gt;");
    }
}
