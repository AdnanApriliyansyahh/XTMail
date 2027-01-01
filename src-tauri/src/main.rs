#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod desktop;
mod mailview;
mod providers;
#[cfg_attr(windows, path = "system_windows.rs")]
#[cfg_attr(not(windows), path = "system_linux.rs")]
mod system;

use std::{
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Instant,
};

use mail_core::{Database, Event, Mail, backup, html::ORIGIN, key::SystemKeyStore, lang, t};
use tauri::{
    AppHandle, Emitter, Manager, Url, WebviewWindowBuilder, WindowEvent, http::HeaderValue,
    webview::NewWindowResponse,
};

/// Kertas editor butuh style di dalam HTML, karena dari situlah format email berasal.
/// Izin itu hanya untuk dokumen ini. Script tetap dilarang, juga oleh `sandbox` iframe-nya.
fn editor_csp() -> HeaderValue {
    HeaderValue::from_str(&format!(
        "default-src 'none'; style-src 'self' 'unsafe-inline'; img-src {ORIGIN}; \
         base-uri 'none'; form-action 'none'"
    ))
    .expect("CSP selalu valid")
}

pub struct AppState {
    mail: Mutex<Option<Mail>>,
    /// Terkunci dengan PIN. Selama itu tidak ada data yang diberikan ke tampilan.
    locked: AtomicBool,
    /// Bertambah tiap kali PIN diterima. Lihat `desktop::watch_idle`.
    unlocks: AtomicU32,
    closing: Mutex<Option<Instant>>,
    /// Kapan aplikasi ini terakhir disentuh. Lihat `desktop::watch_idle`.
    touched: Mutex<Instant>,
    /// Lokasi yang dipilih lewat dialog. Tampilan tidak pernah mengirim lokasi file.
    backup_folder: Mutex<Option<PathBuf>>,
    backup_file: Mutex<Option<PathBuf>>,
    backup: Mutex<Option<backup::Opened>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            mail: Mutex::default(),
            locked: AtomicBool::default(),
            unlocks: AtomicU32::default(),
            closing: Mutex::default(),
            touched: Mutex::new(Instant::now()),
            backup_folder: Mutex::default(),
            backup_file: Mutex::default(),
            backup: Mutex::default(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    fn locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }

    /// Jalan masuk semua perintah tampilan.
    fn mail(&self) -> Result<Mail, String> {
        self.check_unlocked()?;
        self.behind_lock()
    }

    fn check_unlocked(&self) -> Result<(), String> {
        if self.locked() { Err(t!("Aplikasi terkunci. Masukkan PIN.").into()) } else { Ok(()) }
    }

    /// Untuk hal yang tetap berjalan saat terkunci, misalnya notifikasi dan menutup jendela.
    fn behind_lock(&self) -> Result<Mail, String> {
        lock(&self.mail).clone().ok_or_else(|| t!("Database belum terbuka.").into())
    }

    /// Membuka database dan memulai sinkronisasi. Aman dipanggil lagi untuk mencoba ulang.
    fn open(&self, app: &AppHandle) -> Result<Mail, String> {
        let mut slot = lock(&self.mail);
        if let Some(mail) = &*slot {
            return Ok(mail.clone());
        }
        let path = database_path(app)?;
        // Folder data dan nama kunci sama-sama mengikuti identifier aplikasi.
        let db = SystemKeyStore::new(&app.config().identifier)
            .and_then(|keys| {
                backup::finish(&path)?;
                Database::open_or_create(&path, &keys)
            })
            .map_err(|e| e.to_string())?;
        let handle = app.clone();
        let mail = Mail::new(db, providers::all(), move |event| {
            let _ = match event {
                Event::Accounts => handle.emit("accounts", ()),
                Event::Mail => handle.emit("mail", ()),
                Event::Campaigns => handle.emit("campaigns", ()),
                Event::Contacts => handle.emit("contacts", ()),
                Event::Backup => handle.emit("backup", ()),
                Event::Unanswered(list) => {
                    desktop::remind(&handle, &list);
                    Ok(())
                }
                Event::Arrived(list) => {
                    desktop::announce(&handle, &list);
                    Ok(())
                }
            };
        });
        mail.settle_language(lang::current()).map_err(|e| e.to_string())?;
        if let Ok(settings) = mail.settings() {
            desktop::apply_theme(app, settings.theme);
        }
        self.locked.store(mail.pin_enabled().map_err(|e| e.to_string())?, Ordering::SeqCst);
        mail.start().map_err(|e| e.to_string())?;
        Ok(slot.insert(mail).clone())
    }

    /// Mengganti isi aplikasi dengan backup yang sudah diperiksa, lalu membukanya lagi. Tetap
    /// bisa dipakai saat database yang sekarang tidak bisa dibuka.
    fn restore(&self, app: &AppHandle, opened: &backup::Opened) -> Result<(), String> {
        self.check_unlocked()?;
        let path = database_path(app)?;
        let result = SystemKeyStore::new(&app.config().identifier).and_then(|keys| {
            backup::restore(opened, &path, &keys, || {
                let mut slot = lock(&self.mail);
                if let Some(mail) = slot.take() {
                    mail.close();
                }
                slot
            })
        });
        // Jika gagal, data yang lama dibuka lagi.
        let reopened = self.open(app).map(drop);
        result.map_err(|e| e.to_string()).and(reopened)
    }
}

fn database_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| t!("Folder data aplikasi tidak ditemukan: {e}", e))?;
    Ok(dir.join("mail.db"))
}

/// Halaman aplikasi tidak pernah berpindah ke alamat lain. Di Linux, iframe isi email dan
/// editor ikut ditanyakan di sini, dan alamatnya memakai skema sendiri.
fn stays_inside(url: &Url) -> bool {
    if cfg!(windows) {
        return url.host_str() == Some("tauri.localhost");
    }
    matches!(url.scheme(), "tauri" | "mailview") && url.host_str() == Some("localhost")
        || url.scheme() == "about"
}

fn create_window(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let handle = app.clone();
    WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
        .visible(visible)
        .on_navigation(stays_inside)
        .on_web_resource_request(|request, response| {
            if request.uri().path() == "/editor.html" {
                response.headers_mut().insert("Content-Security-Policy", editor_csp());
            }
        })
        // Link di email tidak dibuka di sini. Tampilan menunjukkan alamat lengkapnya dulu.
        .on_new_window(move |url, _| {
            let _ = handle.emit("link", url.as_str());
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        // Harus plugin pertama. Dua proses sekaligus bisa membuat dua kunci berbeda.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == desktop::HIDDEN) {
                desktop::show(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .register_asynchronous_uri_scheme_protocol("mailview", mailview::handle)
        .setup(|app| {
            desktop::create_tray(app.handle())?;
            create_window(app.handle(), !std::env::args().any(|a| a == desktop::HIDDEN))?;
            desktop::watch_idle(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if !desktop::hide(window.app_handle()) {
                    desktop::request_quit(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_database,
            commands::accounts,
            commands::suggest_account,
            commands::test_account,
            commands::save_account,
            commands::login_providers,
            commands::browser_login,
            commands::cancel_browser_login,
            commands::rename_account,
            commands::delete_account,
            commands::sync_now,
            commands::threads,
            commands::counts,
            commands::conversation,
            commands::message,
            commands::allow_images,
            commands::save_attachment,
            commands::set_seen,
            commands::set_flagged,
            commands::move_messages,
            commands::delete_messages,
            commands::restore_messages,
            commands::suggest_recipients,
            commands::compose,
            commands::draft,
            commands::drafts,
            commands::outbox,
            commands::save_draft,
            commands::delete_draft,
            commands::attach_files,
            commands::detach_file,
            commands::convert_body,
            commands::check_draft,
            commands::insert_images,
            commands::paste_image,
            commands::send_draft,
            commands::undo_send,
            commands::open_link,
            commands::settings,
            commands::save_settings,
            commands::set_autostart,
            commands::test_notification,
            commands::show_window,
            commands::quit,
            commands::contact_groups,
            commands::contacts,
            commands::contact,
            commands::contact_history,
            commands::save_contact,
            commands::save_contact_notes,
            commands::change_contacts,
            commands::save_list,
            commands::delete_list,
            commands::campaign_sender,
            commands::unsubscribe_contact,
            commands::reactivate_contact,
            commands::open_import,
            commands::plan_import,
            commands::run_import,
            commands::close_import,
            commands::export_contacts,
            commands::campaigns,
            commands::campaign,
            commands::create_campaign,
            commands::save_campaign,
            commands::delete_campaign,
            commands::audience_size,
            commands::review_campaign,
            commands::check_domain,
            commands::start_campaign,
            commands::pause_campaign,
            commands::resume_campaign,
            commands::cancel_campaign,
            commands::resolve_recipient,
            commands::campaign_recipients,
            commands::export_recipients,
            commands::send_test,
            commands::campaign_sample,
            commands::dismiss_reminder,
            commands::create_folder,
            commands::contact_by_email,
            commands::check_addresses,
            commands::render_blocks,
            commands::duplicates,
            commands::merge_contacts,
            commands::lock_state,
            commands::lock_app,
            commands::unlock,
            commands::touched,
            commands::set_pin,
            commands::set_pin_minutes,
            commands::remove_pin,
            commands::save_segment,
            commands::delete_segment,
            commands::replies,
            commands::save_reply,
            commands::delete_reply,
            commands::templates,
            commands::save_template,
            commands::use_template,
            commands::delete_template,
            commands::report,
            commands::export_report,
            commands::backup_status,
            commands::pick_backup_folder,
            commands::save_backup,
            commands::backup_now,
            commands::turn_off_backup,
            commands::pick_backup_file,
            commands::check_backup,
            commands::restore_backup,
        ])
        .run(tauri::generate_context!())
        .expect("aplikasi gagal dijalankan");
}
