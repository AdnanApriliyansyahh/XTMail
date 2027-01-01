//! Perintah untuk tampilan. Tidak ada logika di sini, semuanya ada di `mail-core`.

use std::{path::PathBuf, sync::atomic::Ordering};

use mail_core::{
    AddressReport, CannedReply, DomainCheck, Duplicate, Language, Moved, PinStatus, SaveOutcome,
    Segment, Target, Unlocked,
    accounts::{self, Account, AccountInput, ConnectionReport, Suggestion},
    backup::{self, BackupInfo, BackupStatus},
    campaigns::{
        Audience, AudienceSize, Campaign, CampaignInput, RecipientPage, RecipientQuery, Report,
        Review, Sample, Template,
    },
    contacts::{
        Bulk, Contact, ContactInput, ContactPage, ContactQuery, Groups, HistoryItem, Recipient,
        Status,
    },
    import::{ImportOptions, ImportPlan, SheetInfo},
    lang,
    oauth::Kind,
    outbox::{self, Compose, Converted, Draft, DraftCheck, DraftImage, DraftInput, Format},
    settings::Settings,
    t,
    view::{Counts, ListQuery, MessageDetail, MessageHead, ThreadRow},
};
use tauri::{AppHandle, Manager, State, Url, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::{AppState, desktop, lock};

type Reply<T> = Result<T, String>;
type App<'a> = State<'a, AppState>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command(async)]
pub fn open_database(app: AppHandle, state: App, language: Language) -> Reply<Language> {
    // Bahasa di database belum bisa dibaca, jadi pesan kesalahannya mengikuti tampilan.
    if state.behind_lock().is_err() {
        lang::set(language);
    }
    // Saat mulai tersembunyi, masalah tetap harus terlihat.
    let opened = state.open(&app).map(drop).inspect_err(|_| desktop::show(&app));
    desktop::name_tray(&app);
    opened.map(|()| lang::current())
}

#[tauri::command(async)]
pub fn accounts(state: App) -> Reply<Vec<Account>> {
    state.mail()?.accounts().map_err(text)
}

#[tauri::command]
pub fn suggest_account(email: &str) -> Option<Suggestion> {
    accounts::suggest(email)
}

#[tauri::command]
pub async fn test_account(
    state: App<'_>,
    id: Option<i64>,
    input: AccountInput,
) -> Reply<ConnectionReport> {
    state.mail()?.test_account(id, input).await.map_err(text)
}

#[tauri::command]
pub async fn save_account(
    state: App<'_>,
    id: Option<i64>,
    input: AccountInput,
) -> Reply<SaveOutcome> {
    state.mail()?.save_account(id, input).await.map_err(text)
}

/// Penyedia yang sudah didaftarkan pada build ini.
#[tauri::command(async)]
pub fn login_providers(state: App) -> Reply<Vec<Kind>> {
    Ok(state.mail()?.login_providers())
}

#[tauri::command]
pub async fn browser_login(
    window: WebviewWindow,
    state: App<'_>,
    kind: Kind,
    id: Option<i64>,
) -> Reply<SaveOutcome> {
    let open =
        |url: &str| opener::open(url).map_err(|_| t!("Browser tidak bisa dibuka.").to_owned());
    let outcome = state.mail()?.browser_login(kind, id, open).await.map_err(text);
    // Pengguna sedang berada di browser saat login selesai.
    let _ = window.set_focus();
    outcome
}

#[tauri::command(async)]
pub fn cancel_browser_login(state: App) -> Reply<()> {
    state.mail()?.cancel_browser_login();
    Ok(())
}

#[tauri::command(async)]
pub fn rename_account(state: App, id: i64, name: &str, signature: &str, label: &str) -> Reply<()> {
    state.mail()?.rename_account(id, name, signature, label).map_err(text)
}

#[tauri::command(async)]
pub fn delete_account(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_account(id).map_err(text)
}

#[tauri::command(async)]
pub fn sync_now(state: App) -> Reply<()> {
    state.mail()?.sync_now();
    Ok(())
}

#[tauri::command(async)]
pub fn threads(state: App, query: ListQuery) -> Reply<Vec<ThreadRow>> {
    state.mail()?.threads(&query).map_err(text)
}

#[tauri::command(async)]
pub fn counts(state: App, account: Option<i64>) -> Reply<Counts> {
    state.mail()?.counts(account).map_err(text)
}

#[tauri::command(async)]
pub fn conversation(state: App, id: i64) -> Reply<Vec<MessageHead>> {
    state.mail()?.conversation(id).map_err(text)
}

#[tauri::command(async)]
pub fn message(state: App, id: i64) -> Reply<MessageDetail> {
    state.mail()?.message(id).map_err(text)
}

#[tauri::command(async)]
pub fn allow_images(state: App, id: i64) -> Reply<()> {
    state.mail()?.allow_images(id).map_err(text)
}

/// Lokasi dipilih lewat dialog Windows, tidak pernah dikirim oleh tampilan.
#[tauri::command]
pub async fn save_attachment(window: WebviewWindow, state: App<'_>, id: i64) -> Reply<bool> {
    let mail = state.mail()?;
    let name = mail.attachment_name(id).map_err(text)?;
    let path = pick(move || {
        let dialog = window.dialog().file().set_parent(&window).set_file_name(name);
        dialog.blocking_save_file().into_iter().collect()
    });
    let Some(path) = path.await?.pop() else { return Ok(false) };
    mail.save_attachment(id, &path).await.map_err(text)?;
    Ok(true)
}

async fn pick(
    dialog: impl FnOnce() -> Vec<tauri_plugin_dialog::FilePath> + Send + 'static,
) -> Reply<Vec<PathBuf>> {
    let files = tauri::async_runtime::spawn_blocking(dialog).await.map_err(text)?;
    files.into_iter().map(|f| f.into_path().map_err(text)).collect()
}

#[tauri::command(async)]
pub fn set_seen(state: App, ids: Vec<i64>, seen: bool) -> Reply<()> {
    state.mail()?.set_seen(&ids, seen).map_err(text)
}

#[tauri::command(async)]
pub fn set_flagged(state: App, ids: Vec<i64>, flagged: bool) -> Reply<()> {
    state.mail()?.set_flagged(&ids, flagged).map_err(text)
}

#[tauri::command(async)]
pub fn move_messages(state: App, ids: Vec<i64>, target: Target) -> Reply<Vec<Moved>> {
    state.mail()?.move_to(&ids, target).map_err(text)
}

#[tauri::command(async)]
pub fn delete_messages(state: App, ids: Vec<i64>) -> Reply<Vec<Moved>> {
    state.mail()?.delete(&ids).map_err(text)
}

#[tauri::command]
pub async fn restore_messages(state: App<'_>, items: Vec<Moved>) -> Reply<()> {
    state.mail()?.restore(&items).await.map_err(text)
}

#[tauri::command(async)]
pub fn suggest_recipients(state: App, search: &str) -> Reply<Vec<Recipient>> {
    state.mail()?.suggest_recipients(search).map_err(text)
}

#[tauri::command]
pub async fn compose(
    state: App<'_>,
    kind: Compose,
    message: Option<i64>,
    account: Option<i64>,
) -> Reply<Draft> {
    state.mail()?.compose(kind, message, account).await.map_err(text)
}

#[tauri::command(async)]
pub fn draft(state: App, id: i64) -> Reply<Draft> {
    state.mail()?.draft(id).map_err(text)
}

#[tauri::command(async)]
pub fn drafts(state: App, account: Option<i64>) -> Reply<Vec<Draft>> {
    state.mail()?.drafts(account).map_err(text)
}

#[tauri::command(async)]
pub fn outbox(state: App, account: Option<i64>) -> Reply<Vec<Draft>> {
    state.mail()?.outbox(account).map_err(text)
}

#[tauri::command(async)]
pub fn save_draft(state: App, draft: DraftInput) -> Reply<()> {
    state.mail()?.save_draft(&draft).map_err(text)
}

#[tauri::command(async)]
pub fn delete_draft(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_draft(id).map_err(text)
}

#[tauri::command]
pub async fn attach_files(window: WebviewWindow, state: App<'_>, draft: i64) -> Reply<()> {
    let mail = state.mail()?;
    let files = pick(move || {
        window.dialog().file().set_parent(&window).blocking_pick_files().unwrap_or_default()
    });
    for path in files.await? {
        mail.attach_file(draft, &path).map_err(text)?;
    }
    Ok(())
}

/// Mengubah isi antarformat, dan membersihkan HTML yang ditempel.
#[tauri::command(async)]
pub fn convert_body(content: &str, from: Format, to: Format) -> Converted {
    outbox::convert(content, from, to)
}

#[tauri::command(async)]
pub fn check_draft(state: App, id: i64) -> Reply<DraftCheck> {
    state.mail()?.check_draft(id).map_err(text)
}

#[tauri::command]
pub async fn insert_images(
    window: WebviewWindow,
    state: App<'_>,
    draft: i64,
) -> Reply<Vec<DraftImage>> {
    let mail = state.mail()?;
    let files = pick(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let dialog = dialog.add_filter(t!("Gambar"), &["png", "jpg", "jpeg", "gif", "webp"]);
        dialog.blocking_pick_files().unwrap_or_default()
    });
    files.await?.iter().map(|path| mail.attach_image_file(draft, path).map_err(text)).collect()
}

/// Isi gambar dikirim mentah, karena sebagai JSON ukurannya berlipat.
#[tauri::command(async)]
pub fn paste_image(state: App, request: tauri::ipc::Request) -> Reply<DraftImage> {
    let invalid = || t!("Gambar yang ditempel tidak bisa dibaca.").to_owned();
    let tauri::ipc::InvokeBody::Raw(content) = request.body() else { return Err(invalid()) };
    let draft = request.headers().get("draft").and_then(|v| v.to_str().ok()?.parse().ok());
    state.mail()?.attach_image(draft.ok_or_else(invalid)?, content).map_err(text)
}

#[tauri::command(async)]
pub fn detach_file(state: App, draft: i64, file: i64) -> Reply<()> {
    state.mail()?.detach_file(draft, file).map_err(text)
}

#[tauri::command(async)]
pub fn send_draft(state: App, id: i64, at: Option<i64>) -> Reply<i64> {
    state.mail()?.send_at(id, at).map_err(text)
}

#[tauri::command(async)]
pub fn undo_send(state: App, id: i64) -> Reply<()> {
    state.mail()?.undo_send(id).map_err(text)
}

/// Dipanggil setelah pengguna melihat alamat lengkapnya dan setuju.
#[tauri::command(async)]
pub fn open_link(url: Url) -> Reply<()> {
    if !matches!(url.scheme(), "http" | "https" | "tel") {
        return Err(t!("Jenis link ini tidak bisa dibuka.").into());
    }
    opener::open(url.as_str())
        .map_err(|_| t!("Aplikasi untuk membuka link ini tidak ditemukan.").into())
}

async fn save_table(window: WebviewWindow, name: &'static str) -> Reply<Option<PathBuf>> {
    let files = pick(move || {
        let dialog = window.dialog().file().set_parent(&window).set_file_name(name);
        let dialog = dialog.add_filter("Excel", &["xlsx"]).add_filter("CSV", &["csv"]);
        dialog.blocking_save_file().into_iter().collect()
    });
    Ok(files.await?.pop())
}

#[tauri::command(async)]
pub fn dismiss_reminder(state: App, message: i64) -> Reply<()> {
    state.mail()?.dismiss_reminder(message).map_err(text)
}

#[tauri::command]
pub async fn create_folder(state: App<'_>, account: i64, name: &str) -> Reply<i64> {
    state.mail()?.create_folder(account, name).await.map_err(text)
}

#[tauri::command(async)]
pub fn contact_by_email(state: App, email: &str) -> Reply<Option<i64>> {
    state.mail()?.contact_by_email(email).map_err(text)
}

/// HTML dari rancangan editor blok, untuk dipindahkan ke format lain.
#[tauri::command]
pub fn render_blocks(blocks: &str) -> Reply<String> {
    outbox::render_blocks(blocks).map_err(text)
}

#[tauri::command]
pub async fn check_addresses(state: App<'_>) -> Reply<AddressReport> {
    state.mail()?.check_addresses().await.map_err(text)
}

#[tauri::command(async)]
pub fn duplicates(state: App) -> Reply<Vec<Duplicate>> {
    state.mail()?.duplicates().map_err(text)
}

#[tauri::command(async)]
pub fn merge_contacts(state: App, main: i64, others: Vec<i64>) -> Reply<()> {
    state.mail()?.merge_contacts(main, &others).map_err(text)
}

#[derive(serde::Serialize)]
pub struct LockState {
    #[serde(flatten)]
    pin: PinStatus,
    locked: bool,
}

#[tauri::command(async)]
pub fn lock_state(state: App) -> Reply<LockState> {
    let locked = state.locked();
    // Pengaturan yang rusak tetap terkunci, dan pesannya muncul saat PIN dimasukkan.
    let pin = match state.behind_lock()?.pin_status() {
        Ok(pin) => pin,
        Err(_) if locked => PinStatus { enabled: true, minutes: 0 },
        Err(e) => return Err(text(e)),
    };
    Ok(LockState { pin, locked })
}

/// `false` jika PIN tidak dipasang.
#[tauri::command(async)]
pub fn lock_app(state: App) -> Reply<bool> {
    let enabled = state.behind_lock()?.pin_enabled().map_err(text)?;
    if enabled {
        state.locked.store(true, Ordering::SeqCst);
    }
    Ok(enabled)
}

#[tauri::command(async)]
pub fn unlock(state: App, pin: &str) -> Reply<Unlocked> {
    let how = state.behind_lock()?.unlock(pin).map_err(text)?;
    state.unlocks.fetch_add(1, Ordering::SeqCst);
    state.locked.store(false, Ordering::SeqCst);
    Ok(how)
}

/// Mengembalikan kode pemulihan, yang hanya ditampilkan sekali.
/// Dipanggil tampilan selagi dipakai, untuk kunci otomatis di sistem yang tidak memberi tahu
/// kapan komputer terakhir disentuh.
#[tauri::command]
pub fn touched(state: App) {
    *lock(&state.touched) = std::time::Instant::now();
}

#[tauri::command(async)]
pub fn set_pin(state: App, current: Option<&str>, pin: &str) -> Reply<String> {
    state.mail()?.set_pin(current, pin).map_err(text)
}

#[tauri::command(async)]
pub fn set_pin_minutes(state: App, minutes: u32) -> Reply<()> {
    state.mail()?.set_pin_minutes(minutes).map_err(text)
}

#[tauri::command(async)]
pub fn remove_pin(state: App, pin: &str) -> Reply<()> {
    state.mail()?.remove_pin(pin).map_err(text)
}

#[tauri::command(async)]
pub fn save_segment(state: App, segment: Segment) -> Reply<i64> {
    state.mail()?.save_segment(&segment).map_err(text)
}

#[tauri::command(async)]
pub fn delete_segment(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_segment(id).map_err(text)
}

#[tauri::command(async)]
pub fn contact_groups(state: App) -> Reply<Groups> {
    state.mail()?.contact_groups().map_err(text)
}

#[tauri::command(async)]
pub fn contacts(state: App, query: ContactQuery) -> Reply<ContactPage> {
    state.mail()?.contacts(&query).map_err(text)
}

#[tauri::command(async)]
pub fn contact(state: App, id: i64) -> Reply<Contact> {
    state.mail()?.contact(id).map_err(text)
}

#[tauri::command(async)]
pub fn contact_history(state: App, id: i64) -> Reply<Vec<HistoryItem>> {
    state.mail()?.contact_history(id).map_err(text)
}

#[tauri::command(async)]
pub fn save_contact(state: App, contact: ContactInput) -> Reply<i64> {
    state.mail()?.save_contact(&contact).map_err(text)
}

#[tauri::command(async)]
pub fn save_contact_notes(state: App, id: i64, notes: &str) -> Reply<()> {
    state.mail()?.save_contact_notes(id, notes).map_err(text)
}

#[tauri::command(async)]
pub fn change_contacts(state: App, ids: Vec<i64>, change: Bulk) -> Reply<()> {
    state.mail()?.change_contacts(&ids, &change).map_err(text)
}

#[tauri::command(async)]
pub fn save_list(state: App, id: Option<i64>, name: &str) -> Reply<i64> {
    state.mail()?.save_list(id, name).map_err(text)
}

#[tauri::command(async)]
pub fn delete_list(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_list(id).map_err(text)
}

#[tauri::command(async)]
pub fn campaign_sender(state: App, message: i64) -> Reply<Option<(String, Status)>> {
    state.mail()?.campaign_sender(message).map_err(text)
}

#[tauri::command(async)]
pub fn unsubscribe_contact(state: App, email: &str) -> Reply<()> {
    state.mail()?.unsubscribe(email).map_err(text)
}

#[tauri::command(async)]
pub fn reactivate_contact(state: App, email: &str) -> Reply<()> {
    state.mail()?.reactivate(email).map_err(text)
}

/// `None` jika pengguna menutup dialognya.
#[tauri::command]
pub async fn open_import(window: WebviewWindow, state: App<'_>) -> Reply<Option<SheetInfo>> {
    let mail = state.mail()?;
    let files = pick(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let dialog = dialog.add_filter(t!("Excel atau CSV"), &["xlsx", "xls", "csv"]);
        dialog.blocking_pick_file().into_iter().collect()
    });
    let Some(path) = files.await?.pop() else { return Ok(None) };
    let read = tauri::async_runtime::spawn_blocking(move || mail.open_import(&path));
    read.await.map_err(text)?.map(Some).map_err(text)
}

#[tauri::command(async)]
pub fn plan_import(state: App, options: ImportOptions) -> Reply<ImportPlan> {
    state.mail()?.plan_import(&options).map_err(text)
}

#[tauri::command(async)]
pub fn run_import(state: App, options: ImportOptions) -> Reply<ImportPlan> {
    state.mail()?.run_import(&options).map_err(text)
}

#[tauri::command(async)]
pub fn close_import(state: App) -> Reply<()> {
    state.mail()?.close_import();
    Ok(())
}

#[tauri::command]
pub async fn export_contacts(
    window: WebviewWindow,
    state: App<'_>,
    query: ContactQuery,
) -> Reply<bool> {
    let mail = state.mail()?;
    let Some(path) = save_table(window, t!("Kontak.xlsx")).await? else { return Ok(false) };
    mail.export_contacts(&query, &path).map_err(text)?;
    Ok(true)
}

#[tauri::command(async)]
pub fn campaigns(state: App) -> Reply<Vec<Campaign>> {
    state.mail()?.campaigns().map_err(text)
}

#[tauri::command(async)]
pub fn campaign(state: App, id: i64) -> Reply<Campaign> {
    state.mail()?.campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn create_campaign(state: App) -> Reply<Campaign> {
    state.mail()?.create_campaign().map_err(text)
}

#[tauri::command(async)]
pub fn save_campaign(state: App, campaign: CampaignInput) -> Reply<()> {
    state.mail()?.save_campaign(&campaign).map_err(text)
}

#[tauri::command(async)]
pub fn delete_campaign(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn audience_size(state: App, audience: Audience) -> Reply<AudienceSize> {
    state.mail()?.audience_size(&audience).map_err(text)
}

#[tauri::command(async)]
pub fn review_campaign(state: App, id: i64) -> Reply<Review> {
    state.mail()?.review_campaign(id).map_err(text)
}

#[tauri::command]
pub async fn check_domain(state: App<'_>, account: i64) -> Reply<Vec<DomainCheck>> {
    state.mail()?.check_domain(account).await.map_err(text)
}

#[tauri::command(async)]
pub fn start_campaign(state: App, id: i64) -> Reply<()> {
    state.mail()?.start_campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn pause_campaign(state: App, id: i64) -> Reply<()> {
    state.mail()?.pause_campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn resume_campaign(state: App, id: i64) -> Reply<()> {
    state.mail()?.resume_campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn cancel_campaign(state: App, id: i64) -> Reply<()> {
    state.mail()?.cancel_campaign(id).map_err(text)
}

#[tauri::command(async)]
pub fn resolve_recipient(state: App, id: i64, resend: bool) -> Reply<()> {
    state.mail()?.resolve_recipient(id, resend).map_err(text)
}

#[tauri::command(async)]
pub fn campaign_recipients(state: App, query: RecipientQuery) -> Reply<RecipientPage> {
    state.mail()?.campaign_recipients(&query).map_err(text)
}

#[tauri::command]
pub async fn export_recipients(
    window: WebviewWindow,
    state: App<'_>,
    campaign: i64,
) -> Reply<bool> {
    let mail = state.mail()?;
    let Some(path) = save_table(window, t!("Penerima kampanye.xlsx")).await? else {
        return Ok(false);
    };
    mail.export_recipients(campaign, &path).map_err(text)?;
    Ok(true)
}

#[tauri::command]
pub async fn send_test(state: App<'_>, campaign: i64, account: i64) -> Reply<()> {
    state.mail()?.send_test(campaign, account).await.map_err(text)
}

#[tauri::command(async)]
pub fn campaign_sample(state: App, id: i64) -> Reply<Sample> {
    state.mail()?.campaign_sample(id).map_err(text)
}

#[tauri::command(async)]
pub fn replies(state: App) -> Reply<Vec<CannedReply>> {
    state.mail()?.replies().map_err(text)
}

#[tauri::command(async)]
pub fn save_reply(state: App, id: Option<i64>, name: &str, html: &str) -> Reply<i64> {
    state.mail()?.save_reply(id, name, html).map_err(text)
}

#[tauri::command(async)]
pub fn delete_reply(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_reply(id).map_err(text)
}

#[tauri::command(async)]
pub fn templates(state: App) -> Reply<Vec<Template>> {
    state.mail()?.templates().map_err(text)
}

#[tauri::command(async)]
pub fn save_template(state: App, campaign: i64, name: &str) -> Reply<()> {
    state.mail()?.save_template(campaign, name).map_err(text)
}

#[tauri::command(async)]
pub fn use_template(state: App, campaign: i64, template: i64) -> Reply<()> {
    state.mail()?.use_template(campaign, template).map_err(text)
}

#[tauri::command(async)]
pub fn delete_template(state: App, id: i64) -> Reply<()> {
    state.mail()?.delete_template(id).map_err(text)
}

#[tauri::command(async)]
pub fn report(state: App, since: Option<i64>) -> Reply<Report> {
    state.mail()?.report(since).map_err(text)
}

#[tauri::command]
pub async fn export_report(
    window: WebviewWindow,
    state: App<'_>,
    since: Option<i64>,
) -> Reply<bool> {
    let mail = state.mail()?;
    let Some(path) = save_table(window, t!("Laporan kampanye.xlsx")).await? else {
        return Ok(false);
    };
    mail.export_report(since, &path).map_err(text)?;
    Ok(true)
}

#[tauri::command(async)]
pub fn backup_status(state: App) -> Reply<BackupStatus> {
    state.mail()?.backup_status().map_err(text)
}

/// Folder yang dipilih baru dipakai setelah `save_backup`.
#[tauri::command]
pub async fn pick_backup_folder(window: WebviewWindow, state: App<'_>) -> Reply<Option<String>> {
    let files = pick(move || {
        let dialog = window.dialog().file().set_parent(&window);
        dialog.blocking_pick_folder().into_iter().collect()
    });
    let Some(path) = files.await?.pop() else { return Ok(None) };
    let shown = path.display().to_string();
    *lock(&state.backup_folder) = Some(path);
    Ok(Some(shown))
}

/// `password` kosong berarti password pemulihannya tidak berubah.
#[tauri::command]
pub async fn save_backup(state: App<'_>, password: Option<String>) -> Reply<()> {
    let mail = state.mail()?;
    let folder = lock(&state.backup_folder).clone();
    let task = move || mail.set_backup(folder.as_deref(), password.as_deref());
    tauri::async_runtime::spawn_blocking(task).await.map_err(text)?.map_err(text)?;
    *lock(&state.backup_folder) = None;
    Ok(())
}

#[tauri::command]
pub async fn backup_now(state: App<'_>) -> Reply<()> {
    let mail = state.mail()?;
    tauri::async_runtime::spawn_blocking(move || mail.back_up()).await.map_err(text)?.map_err(text)
}

#[tauri::command]
pub async fn turn_off_backup(state: App<'_>) -> Reply<()> {
    let mail = state.mail()?;
    let task = move || mail.turn_off_backup();
    tauri::async_runtime::spawn_blocking(task).await.map_err(text)?.map_err(text)
}

#[tauri::command]
pub async fn pick_backup_file(window: WebviewWindow, state: App<'_>) -> Reply<Option<String>> {
    let files = pick(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let dialog = dialog.add_filter(t!("Backup XTMail"), &[backup::EXTENSION]);
        dialog.blocking_pick_file().into_iter().collect()
    });
    let Some(path) = files.await?.pop() else { return Ok(None) };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    *lock(&state.backup_file) = Some(path);
    *lock(&state.backup) = None;
    Ok(name)
}

/// Memeriksa password dan isi file yang dipilih. Belum mengubah apa pun.
#[tauri::command]
pub async fn check_backup(state: App<'_>, password: String) -> Reply<BackupInfo> {
    state.check_unlocked()?;
    let path = lock(&state.backup_file).clone().ok_or(t!("Pilih file backup dulu."))?;
    let task = move || backup::open(&path, &password);
    let opened = tauri::async_runtime::spawn_blocking(task).await.map_err(text)?.map_err(text)?;
    let info = opened.info().clone();
    *lock(&state.backup) = Some(opened);
    Ok(info)
}

#[tauri::command]
pub async fn restore_backup(app: AppHandle, state: App<'_>) -> Reply<()> {
    let opened = lock(&state.backup).take().ok_or(t!("Periksa file backup dulu."))?;
    let task = move || app.state::<AppState>().restore(&app, &opened);
    tauri::async_runtime::spawn_blocking(task).await.map_err(text)?
}

#[derive(serde::Serialize)]
pub struct AllSettings {
    #[serde(flatten)]
    settings: Settings,
    autostart: bool,
    version: String,
}

#[tauri::command(async)]
pub fn settings(app: AppHandle, state: App) -> Reply<AllSettings> {
    Ok(AllSettings {
        settings: state.mail()?.settings().map_err(text)?,
        autostart: desktop::autostart(&app),
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, state: App, settings: Settings) -> Reply<()> {
    state.mail()?.save_settings(&settings).map_err(text)?;
    desktop::apply_theme(&app, settings.theme);
    desktop::name_tray(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Reply<()> {
    desktop::set_autostart(&app, enabled)
}

#[tauri::command(async)]
pub fn test_notification(app: AppHandle) -> Reply<()> {
    desktop::toast(
        &app,
        t!("Contoh notifikasi"),
        t!("Email baru akan muncul seperti ini."),
        "",
        None,
    )
}

/// Untuk pertanyaan yang muncul selagi jendela tersembunyi di tray.
#[tauri::command]
pub fn show_window(app: AppHandle) {
    desktop::show(&app);
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}
