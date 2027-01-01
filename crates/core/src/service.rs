//! Pintu masuk untuk tampilan: menggabungkan database, sinkronisasi, dan pengiriman.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use tokio::{sync::Notify, task::AbortHandle};

use crate::{
    Database, DomainCheck, Error, Language, Result,
    accounts::{self, Account, AccountInput, ConnectionReport, Login, Prepared, Secret},
    address::{self, AddressReport},
    attachments,
    backup::{self, BackupStatus},
    campaigns::{
        self, Audience, AudienceSize, Campaign, CampaignInput, RecipientPage, RecipientQuery,
        Report, Review, Sample, Template,
    },
    checks,
    contacts::{
        self, Bulk, Contact, ContactInput, ContactPage, ContactQuery, Groups, HistoryItem,
        Recipient, Status,
    },
    duplicates::{self, Duplicate},
    engine,
    html::Document,
    import::{self, ImportOptions, ImportPlan, Sheet, SheetInfo},
    incoming,
    oauth::{self, Kind, Provider},
    outbox::{self, Compose, Draft, DraftCheck, DraftImage, DraftInput},
    pin::{self, PinStatus, Unlocked},
    reminders,
    replies::{self, CannedReply},
    segments::{self, Segment},
    settings::{self, Settings},
    store::{self, Flag, Moved, Restored, Target},
    sync::{self, Control},
    t,
    view::{self, Counts, ListQuery, MessageDetail, MessageHead, ThreadRow},
};

/// Lama menunggu server saat mengurungkan pemindahan.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(20);

/// Backup otomatis tidak berebut dengan sinkronisasi pertama saat aplikasi dibuka.
const BACKUP_DELAY: Duration = Duration::from_secs(30);
const BACKUP_CHECK: Duration = Duration::from_secs(300);
const REMINDER_CHECK: Duration = Duration::from_secs(60);

/// Email yang baru masuk dan belum dibaca, untuk notifikasi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    pub id: i64,
    /// Alamat akun yang menerima.
    pub account: String,
    pub from: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Daftar atau status akun berubah.
    Accounts,
    /// Isi folder berubah.
    Mail,
    /// Email baru masuk ke inbox. Tidak dikirim untuk unduhan awal sebuah akun.
    Arrived(Vec<Arrival>),
    /// Email terkirim yang belum dibalas sampai waktu pengingatnya. `from` berisi penerima.
    Unanswered(Vec<Arrival>),
    /// Kampanye, atau status kontak yang ikut berubah karenanya.
    Campaigns,
    /// Kontak, daftar, atau tag berubah.
    Contacts,
    /// Backup selesai, gagal, atau pengaturannya berubah.
    Backup,
}

pub(crate) struct Inner {
    db: Mutex<Database>,
    notify: Box<dyn Fn(Event) + Send + Sync>,
    workers: Mutex<HashMap<i64, Worker>>,
    /// Perubahan yang sedang dikirim, per akun. Hanya diubah selagi `db` terkunci.
    busy: Mutex<HashMap<i64, i64>>,
    providers: Vec<Provider>,
    /// Dipegang selama token diperbarui.
    pub(crate) refreshing: tokio::sync::Mutex<()>,
    login_cancel: Notify,
    outbox_wake: Arc<Notify>,
    outbox_task: Mutex<Option<AbortHandle>>,
    campaign_wake: Arc<Notify>,
    campaign_task: Mutex<Option<AbortHandle>>,
    /// Dipegang selama backup dibuat.
    backing_up: Mutex<()>,
    backup_task: Mutex<Option<AbortHandle>>,
    reminder_task: Mutex<Option<AbortHandle>>,
    /// File yang sedang dipilih untuk diimpor.
    sheet: Mutex<Option<Arc<Sheet>>>,
}

struct Worker {
    control: Arc<Control>,
    task: AbortHandle,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    /// Jangan menahan kunci ini melewati `.await`.
    pub(crate) fn db(&self) -> MutexGuard<'_, Database> {
        lock(&self.db)
    }

    pub(crate) fn set_busy(&self, account: i64, op: Option<i64>) {
        match op {
            Some(op) => lock(&self.busy).insert(account, op),
            None => lock(&self.busy).remove(&account),
        };
    }

    pub(crate) fn wake_account(&self, account: i64) {
        if let Some(worker) = lock(&self.workers).get(&account) {
            worker.control.wake();
        }
    }

    pub(crate) fn provider(&self, kind: Kind) -> Result<&Provider> {
        self.providers.iter().find(|p| p.kind == kind).ok_or_else(|| {
            Error::invalid(t!("Login lewat browser belum disiapkan pada aplikasi ini."))
        })
    }

    fn busy(&self) -> HashSet<i64> {
        lock(&self.busy).values().copied().collect()
    }

    pub(crate) fn emit(&self, event: Event) {
        (self.notify)(event);
    }
}

#[derive(Clone)]
pub struct Mail(Arc<Inner>);

/// Hasil menyimpan akun: tersimpan, atau tes koneksinya gagal.
#[derive(Debug, serde::Serialize)]
pub struct SaveOutcome {
    pub id: Option<i64>,
    pub report: ConnectionReport,
}

impl Mail {
    /// `providers` berisi penyedia yang punya login lewat browser pada aplikasi ini.
    pub fn new(
        db: Database,
        providers: Vec<Provider>,
        notify: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            db: Mutex::new(db),
            notify: Box::new(notify),
            workers: Mutex::default(),
            busy: Mutex::default(),
            providers,
            refreshing: Default::default(),
            login_cancel: Notify::new(),
            outbox_wake: Arc::default(),
            outbox_task: Mutex::default(),
            campaign_wake: Arc::default(),
            campaign_task: Mutex::default(),
            backing_up: Mutex::default(),
            backup_task: Mutex::default(),
            reminder_task: Mutex::default(),
            sheet: Mutex::default(),
        }))
    }

    /// Memulai sinkronisasi dan pengiriman. Harus dipanggil di dalam runtime Tokio.
    pub fn start(&self) -> Result<()> {
        outbox::recover(self.0.db().conn())?;
        let task = tokio::spawn(outbox::run(self.0.clone(), self.0.outbox_wake.clone()));
        *lock(&self.0.outbox_task) = Some(task.abort_handle());
        engine::recover(self.0.db().conn())?;
        let task = tokio::spawn(engine::run(self.0.clone(), self.0.campaign_wake.clone()));
        *lock(&self.0.campaign_task) = Some(task.abort_handle());
        let mail = self.clone();
        let task = tokio::spawn(async move {
            tokio::time::sleep(BACKUP_DELAY).await;
            loop {
                if backup::due(mail.0.db().conn()).unwrap_or(false) {
                    let mail = mail.clone();
                    // Kegagalannya sudah dicatat dan ditampilkan.
                    let _ = tokio::task::spawn_blocking(move || mail.back_up()).await;
                }
                tokio::time::sleep(BACKUP_CHECK).await;
            }
        });
        *lock(&self.0.backup_task) = Some(task.abort_handle());
        let mail = self.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(REMINDER_CHECK).await;
                // Yang gagal diperiksa sekarang dicoba lagi pada putaran berikutnya.
                let _ = mail.check_reminders();
            }
        });
        *lock(&self.0.reminder_task) = Some(task.abort_handle());
        for account in self.accounts()? {
            self.start_worker(account.id);
        }
        Ok(())
    }

    /// Menghentikan semua pekerjaan latar belakang saat itu juga.
    pub fn stop(&self) {
        for (_, worker) in lock(&self.0.workers).drain() {
            worker.task.abort();
        }
        let own = &self.0;
        for task in [&own.outbox_task, &own.campaign_task, &own.backup_task, &own.reminder_task] {
            if let Some(task) = lock(task).take() {
                task.abort();
            }
        }
    }

    /// Menghentikan semuanya dan melepas file database, supaya bisa diganti.
    pub fn close(&self) {
        self.stop();
        let _backup = lock(&self.0.backing_up);
        *self.0.db() = Database::closed();
    }

    pub fn backup_status(&self) -> Result<BackupStatus> {
        backup::status(self.0.db().conn())
    }

    /// Bagian yang `None` tidak berubah.
    pub fn set_backup(&self, folder: Option<&Path>, password: Option<&str>) -> Result<()> {
        let _backup = lock(&self.0.backing_up);
        backup::configure(self.0.db().conn(), folder, password)?;
        self.0.emit(Event::Backup);
        Ok(())
    }

    pub fn turn_off_backup(&self) -> Result<()> {
        let _backup = lock(&self.0.backing_up);
        backup::turn_off(self.0.db().conn())?;
        self.0.emit(Event::Backup);
        Ok(())
    }

    /// Membuat backup sekarang. Bisa lama, jadi jangan dipanggil dari tugas async.
    pub fn back_up(&self) -> Result<()> {
        let _backup = lock(&self.0.backing_up);
        let job = backup::Job::new(&self.0.db())?;
        let result = job.run();
        backup::record(self.0.db().conn(), &result)?;
        self.0.emit(Event::Backup);
        result.map(drop)
    }

    fn start_worker(&self, account: i64) {
        self.stop_worker(account);
        let control = Arc::new(Control::default());
        let task = tokio::spawn(sync::run(self.0.clone(), account, control.clone()));
        lock(&self.0.workers).insert(account, Worker { control, task: task.abort_handle() });
    }

    fn stop_worker(&self, account: i64) {
        if let Some(worker) = lock(&self.0.workers).remove(&account) {
            worker.task.abort();
            self.0.set_busy(account, None);
        }
    }

    fn wake(&self, accounts: &HashSet<i64>) {
        for account in accounts {
            self.0.wake_account(*account);
        }
    }

    /// Memeriksa semua folder sekarang juga, termasuk mencoba lagi akun yang terputus.
    pub fn sync_now(&self) {
        for worker in lock(&self.0.workers).values() {
            worker.control.sync_all();
        }
    }

    pub fn database_info(&self) -> Result<(usize, String)> {
        let db = self.0.db();
        Ok((db.schema_version()?, db.cipher_version()?))
    }

    pub fn settings(&self) -> Result<Settings> {
        settings::get(self.0.db().conn())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        settings::set(self.0.db().conn(), settings)
    }

    /// Bahasa aplikasi. `windows` hanya dipakai untuk data yang masih baru.
    pub fn settle_language(&self, windows: Language) -> Result<Language> {
        settings::settle_language(self.0.db().conn(), windows)
    }

    /// `true` hanya sekali seumur data ini, untuk petunjuk yang tidak perlu diulang.
    pub fn first_time(&self, name: &str) -> Result<bool> {
        settings::first_time(self.0.db().conn(), name)
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        accounts::list(self.0.db().conn())
    }

    fn prepare(&self, id: Option<i64>, input: AccountInput) -> Result<Prepared> {
        accounts::prepare(self.0.db().conn(), id, input)
    }

    pub async fn test_account(
        &self,
        id: Option<i64>,
        input: AccountInput,
    ) -> Result<ConnectionReport> {
        let prepared = self.prepare(id, input)?;
        Ok(accounts::test(&prepared.login).await)
    }

    /// Akun hanya disimpan jika login IMAP dan SMTP berhasil.
    pub async fn save_account(&self, id: Option<i64>, input: AccountInput) -> Result<SaveOutcome> {
        let prepared = self.prepare(id, input)?;
        let report = accounts::test(&prepared.login).await;
        if !report.ok() {
            return Ok(SaveOutcome { id: None, report });
        }
        if let Some(id) = id {
            self.stop_worker(id);
        }
        let id = accounts::save(self.0.db().conn(), id, &prepared)?;
        self.start_worker(id);
        self.0.emit(Event::Accounts);
        Ok(SaveOutcome { id: Some(id), report })
    }

    pub fn login_providers(&self) -> Vec<Kind> {
        self.0.providers.iter().map(|p| p.kind).collect()
    }

    /// Menambah akun, atau login ulang jika `id` diisi, lewat browser yang dibuka `open`.
    /// Akun lama dengan alamat yang sama beralih dari kata sandi ke login ini.
    pub async fn browser_login(
        &self,
        kind: Kind,
        id: Option<i64>,
        open: impl FnOnce(&str) -> std::result::Result<(), String>,
    ) -> Result<SaveOutcome> {
        let provider = self.0.provider(kind)?;
        let expected = match id {
            Some(id) => Some(accounts::get(self.0.db().conn(), id)?.email),
            None => None,
        };
        // Percobaan sebelumnya yang masih menunggu browser dihentikan.
        self.cancel_browser_login();
        let (identity, tokens) = tokio::select! {
            result = oauth::sign_in(provider, expected.as_deref(), open) => result?,
            () = self.0.login_cancel.notified() => {
                return Err(Error::invalid(t!("Login dibatalkan.")));
            }
        };
        if let Some(expected) = expected.filter(|e| !e.eq_ignore_ascii_case(&identity.email)) {
            return Err(Error::invalid(t!(
                "Anda login sebagai {email}, padahal akun ini {expected}. Login lagi dengan akun yang sama.",
                expected,
                email = identity.email
            )));
        }
        let saved = accounts::find(self.0.db().conn(), &identity.email)?;
        let login = Login {
            username: identity.email.clone(),
            secret: Secret::Token(tokens.access.clone()),
            imap: provider.imap.clone(),
            smtp: provider.smtp.clone(),
        };
        let report = accounts::test(&login).await;
        if !report.ok() {
            return Ok(SaveOutcome { id: None, report });
        }
        let id = saved.as_ref().map(|a| a.id);
        let (name, signature, label) = saved
            .map_or((identity.name, String::new(), String::new()), |a| {
                (a.name, a.signature, a.label)
            });
        let input = AccountInput {
            name,
            email: identity.email.clone(),
            username: identity.email,
            password: None,
            imap: login.imap.clone(),
            smtp: login.smtp.clone(),
            signature,
            label,
        };
        if let Some(id) = id {
            self.stop_worker(id);
        }
        let id = {
            let db = self.0.db();
            let tx = db.conn().unchecked_transaction()?;
            let id = accounts::save(&tx, id, &Prepared { input, login })?;
            oauth::store_tokens(&tx, id, kind, &tokens)?;
            tx.commit()?;
            id
        };
        self.start_worker(id);
        self.0.emit(Event::Accounts);
        Ok(SaveOutcome { id: Some(id), report })
    }

    pub fn cancel_browser_login(&self) {
        self.0.login_cancel.notify_waiters();
    }

    pub fn rename_account(&self, id: i64, name: &str, signature: &str, label: &str) -> Result<()> {
        accounts::rename(self.0.db().conn(), id, name, signature, label)?;
        self.0.emit(Event::Accounts);
        Ok(())
    }

    pub fn delete_account(&self, id: i64) -> Result<()> {
        campaigns::check_account_free(self.0.db().conn(), id)?;
        self.stop_worker(id);
        {
            let db = self.0.db();
            let tx = db.conn().unchecked_transaction()?;
            campaigns::release_drafts(&tx, id)?;
            accounts::delete(&tx, id)?;
            tx.commit()?;
        }
        self.0.emit(Event::Accounts);
        self.0.emit(Event::Mail);
        Ok(())
    }

    pub fn set_seen(&self, ids: &[i64], seen: bool) -> Result<()> {
        let changed = store::set_flag(self.0.db().conn(), ids, Flag::Seen, seen)?;
        self.changed(&changed)
    }

    pub fn set_flagged(&self, ids: &[i64], flagged: bool) -> Result<()> {
        let changed = store::set_flag(self.0.db().conn(), ids, Flag::Flagged, flagged)?;
        self.changed(&changed)
    }

    /// Mengembalikan folder asal tiap email, untuk `restore`.
    pub fn move_to(&self, ids: &[i64], target: impl Into<Target>) -> Result<Vec<Moved>> {
        let db = self.0.db();
        let (changed, moved) = store::move_to(db.conn(), ids, target.into(), &self.0.busy())?;
        drop(db);
        self.changed(&changed)?;
        Ok(moved)
    }

    /// Mengurungkan `move_to` atau `delete`. Pemindahan yang sudah sampai ke server baru bisa
    /// dibalik setelah email itu ditemukan di folder barunya, jadi ini bisa menunggu sebentar.
    pub async fn restore(&self, items: &[Moved]) -> Result<()> {
        let start = Instant::now();
        let mut left = items.to_vec();
        let mut gone = false;
        loop {
            let mut accounts = HashSet::new();
            {
                let db = self.0.db();
                let mut waiting = Vec::new();
                for item in left {
                    match store::restore(db.conn(), item, &self.0.busy())? {
                        Restored::Done(account) => _ = accounts.insert(account),
                        Restored::Waiting => waiting.push(item),
                        Restored::Gone => gone = true,
                    }
                }
                left = waiting;
            }
            self.changed(&accounts)?;
            if left.is_empty() && !gone {
                return Ok(());
            }
            if left.is_empty() || start.elapsed() > RESTORE_TIMEOUT {
                return Err(Error::invalid(t!(
                    "Sebagian email belum bisa dikembalikan. Buka folder tujuannya, lalu \
                     pulihkan dari sana."
                )));
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    /// Ke Sampah, atau hapus permanen jika sudah di Sampah.
    /// Yang dipindah ke Sampah dikembalikan bersama folder asalnya, untuk `restore`.
    pub fn delete(&self, ids: &[i64]) -> Result<Vec<Moved>> {
        let db = self.0.db();
        let (changed, moved) = store::delete(db.conn(), ids, &self.0.busy())?;
        drop(db);
        self.changed(&changed)?;
        Ok(moved)
    }

    pub fn threads(&self, query: &ListQuery) -> Result<Vec<ThreadRow>> {
        view::threads(self.0.db().conn(), query)
    }

    pub fn counts(&self, account: Option<i64>) -> Result<Counts> {
        view::counts(self.0.db().conn(), account)
    }

    pub fn conversation(&self, id: i64) -> Result<Vec<MessageHead>> {
        view::conversation(self.0.db().conn(), id)
    }

    pub fn message(&self, id: i64) -> Result<MessageDetail> {
        view::detail(self.0.db().conn(), id)
    }

    /// Halaman isi email yang sudah dibersihkan, untuk iframe `sandbox`.
    pub fn document(&self, id: i64) -> Result<Document> {
        view::document(self.0.db().conn(), id)
    }

    pub fn allow_images(&self, id: i64) -> Result<()> {
        view::allow_images(self.0.db().conn(), id)
    }

    /// Jenis dan isi gambar yang dirujuk isi email lewat `cid:`.
    pub async fn inline_image(&self, id: i64) -> Result<(String, Vec<u8>)> {
        let file = attachments::inline_image(&self.0, id).await?;
        Ok((file.mime, file.content))
    }

    /// Nama file yang aman, untuk dialog simpan.
    pub fn attachment_name(&self, id: i64) -> Result<String> {
        view::attachment_name(self.0.db().conn(), id)
    }

    pub async fn save_attachment(&self, id: i64, path: &Path) -> Result<()> {
        attachments::save(&self.0, id, path).await
    }

    /// Membuat draf baru, balasan, atau terusan. Langsung tersimpan.
    pub async fn compose(
        &self,
        kind: Compose,
        message: Option<i64>,
        account: Option<i64>,
    ) -> Result<Draft> {
        outbox::compose(&self.0, kind, message, account).await
    }

    pub fn draft(&self, id: i64) -> Result<Draft> {
        outbox::get(self.0.db().conn(), id)
    }

    pub fn drafts(&self, account: Option<i64>) -> Result<Vec<Draft>> {
        outbox::list(self.0.db().conn(), true, account)
    }

    pub fn outbox(&self, account: Option<i64>) -> Result<Vec<Draft>> {
        outbox::list(self.0.db().conn(), false, account)
    }

    pub fn save_draft(&self, draft: &DraftInput) -> Result<()> {
        outbox::save(self.0.db().conn(), draft)
    }

    pub fn delete_draft(&self, id: i64) -> Result<()> {
        outbox::delete(self.0.db().conn(), id)?;
        self.0.emit(Event::Mail);
        Ok(())
    }

    pub fn attach_file(&self, draft: i64, path: &Path) -> Result<()> {
        outbox::attach_file(self.0.db().conn(), draft, path)
    }

    /// Gambar di dalam isi email, dari file yang dipilih pengguna.
    pub fn attach_image_file(&self, draft: i64, path: &Path) -> Result<DraftImage> {
        outbox::attach_image_file(self.0.db().conn(), draft, path)
    }

    /// Gambar yang ditempel, tanpa nama file.
    pub fn attach_image(&self, draft: i64, content: &[u8]) -> Result<DraftImage> {
        outbox::attach_image(self.0.db().conn(), draft, "", content)
    }

    pub fn draft_image(&self, id: i64) -> Result<(String, Vec<u8>)> {
        outbox::image(self.0.db().conn(), id)
    }

    pub fn check_draft(&self, id: i64) -> Result<DraftCheck> {
        outbox::check(self.0.db().conn(), id)
    }

    /// Halaman yang akan diterima penerima, untuk iframe `sandbox`.
    pub fn draft_preview(&self, id: i64, allow_remote: bool) -> Result<Document> {
        outbox::preview(self.0.db().conn(), id, allow_remote)
    }

    pub fn detach_file(&self, draft: i64, file: i64) -> Result<()> {
        outbox::detach(self.0.db().conn(), draft, file)
    }

    /// Mengantre untuk dikirim, juga untuk mencoba lagi. Mengembalikan waktu kirimnya.
    pub fn send(&self, draft: i64) -> Result<i64> {
        self.send_at(draft, None)
    }

    /// Mengirim pada waktu `at`, atau secepatnya jika kosong. Aplikasi harus terbuka saat itu;
    /// jika tidak, emailnya dikirim begitu aplikasi dibuka.
    pub fn send_at(&self, draft: i64, at: Option<i64>) -> Result<i64> {
        let at = outbox::queue(self.0.db().conn(), draft, at)?;
        self.0.outbox_wake.notify_one();
        self.0.emit(Event::Mail);
        Ok(at)
    }

    pub fn undo_send(&self, draft: i64) -> Result<()> {
        outbox::undo(self.0.db().conn(), draft)?;
        self.0.emit(Event::Mail);
        Ok(())
    }

    /// Mengabarkan email yang belum dibalas. Dipanggil berkala.
    pub fn check_reminders(&self) -> Result<()> {
        let due = reminders::take_due(self.0.db().conn())?;
        if !due.is_empty() {
            self.0.emit(Event::Mail);
            self.0.emit(Event::Unanswered(due));
        }
        Ok(())
    }

    pub fn dismiss_reminder(&self, message: i64) -> Result<()> {
        reminders::dismiss(self.0.db().conn(), message)?;
        self.0.emit(Event::Mail);
        Ok(())
    }

    /// Membuat folder di server. 0 jika namanya dikenali sebagai folder khusus.
    pub async fn create_folder(&self, account: i64, name: &str) -> Result<i64> {
        let id = sync::create_folder(self.0.clone(), account, name).await?;
        self.0.emit(Event::Mail);
        Ok(id)
    }

    // ------------------------------------------------------------ kontak

    fn contacts_changed(&self) {
        self.0.emit(Event::Contacts);
    }

    pub fn contact_groups(&self) -> Result<Groups> {
        contacts::groups(self.0.db().conn())
    }

    pub fn contacts(&self, query: &ContactQuery) -> Result<ContactPage> {
        contacts::page(self.0.db().conn(), query)
    }

    /// Saran penerima dari Kontak dan dari orang yang pernah berkirim email.
    pub fn suggest_recipients(&self, search: &str) -> Result<Vec<Recipient>> {
        contacts::suggest(self.0.db().conn(), search)
    }

    pub fn contact(&self, id: i64) -> Result<Contact> {
        contacts::get(self.0.db().conn(), id)
    }

    pub fn contact_history(&self, id: i64) -> Result<Vec<HistoryItem>> {
        contacts::history(self.0.db().conn(), id)
    }

    pub fn contact_by_email(&self, email: &str) -> Result<Option<i64>> {
        contacts::find(self.0.db().conn(), email)
    }

    pub fn save_segment(&self, segment: &Segment) -> Result<i64> {
        let id = segments::save(self.0.db().conn(), segment)?;
        self.contacts_changed();
        Ok(id)
    }

    pub fn delete_segment(&self, id: i64) -> Result<()> {
        segments::delete(self.0.db().conn(), id)?;
        self.contacts_changed();
        Ok(())
    }

    pub fn save_contact(&self, input: &ContactInput) -> Result<i64> {
        let id = contacts::save(self.0.db().conn(), input)?;
        self.contacts_changed();
        Ok(id)
    }

    /// Tidak mengirim kabar, karena dipanggil berkali-kali selama mengetik.
    pub fn save_contact_notes(&self, id: i64, notes: &str) -> Result<()> {
        contacts::save_notes(self.0.db().conn(), id, notes)
    }

    pub fn change_contacts(&self, ids: &[i64], change: &Bulk) -> Result<()> {
        contacts::bulk(self.0.db().conn(), ids, change)?;
        self.contacts_changed();
        Ok(())
    }

    /// Domain salah ketik atau tidak menerima email, untuk semua kontak aktif.
    pub async fn check_addresses(&self) -> Result<AddressReport> {
        let entries = address::entries(self.0.db().conn())?;
        Ok(address::check(entries).await)
    }

    pub fn duplicates(&self) -> Result<Vec<Duplicate>> {
        duplicates::find(self.0.db().conn())
    }

    pub fn merge_contacts(&self, main: i64, others: &[i64]) -> Result<()> {
        duplicates::merge(self.0.db().conn(), main, others)?;
        self.contacts_changed();
        Ok(())
    }

    // ------------------------------------------------------------ kunci PIN

    pub fn pin_enabled(&self) -> Result<bool> {
        pin::enabled(self.0.db().conn())
    }

    pub fn pin_status(&self) -> Result<PinStatus> {
        pin::status(self.0.db().conn())
    }

    pub fn set_pin(&self, current: Option<&str>, pin: &str) -> Result<String> {
        pin::set(self.0.db().conn(), current, pin)
    }

    pub fn set_pin_minutes(&self, minutes: u32) -> Result<()> {
        pin::set_minutes(self.0.db().conn(), minutes)
    }

    pub fn remove_pin(&self, pin: &str) -> Result<()> {
        pin::remove(self.0.db().conn(), pin)
    }

    pub fn unlock(&self, pin: &str) -> Result<Unlocked> {
        pin::unlock(self.0.db().conn(), pin)
    }

    pub fn save_list(&self, id: Option<i64>, name: &str) -> Result<i64> {
        let id = contacts::save_list(self.0.db().conn(), id, name)?;
        self.contacts_changed();
        Ok(id)
    }

    pub fn delete_list(&self, id: i64) -> Result<()> {
        contacts::delete_list(self.0.db().conn(), id)?;
        self.contacts_changed();
        Ok(())
    }

    /// Pengirim email ini jika pernah menerima kampanye, supaya permintaan berhenti di
    /// balasannya bisa dicatat dengan satu klik (UB-5).
    pub fn campaign_sender(&self, message: i64) -> Result<Option<(String, Status)>> {
        let db = self.0.db();
        let email: String = db.conn().query_row(
            "SELECT from_addr FROM messages WHERE id = ?1",
            [message],
            |r| r.get(0),
        )?;
        Ok(match incoming::received_campaign(db.conn(), &email)? {
            true => Some((email.clone(), contacts::status_of(db.conn(), &email)?)),
            false => None,
        })
    }

    pub fn unsubscribe(&self, email: &str) -> Result<()> {
        incoming::unsubscribe_by_hand(self.0.db().conn(), email)?;
        self.0.emit(Event::Campaigns);
        Ok(())
    }

    pub fn reactivate(&self, email: &str) -> Result<()> {
        contacts::reactivate(self.0.db().conn(), email)?;
        self.contacts_changed();
        Ok(())
    }

    /// Membaca file kontak. Isinya disimpan di memori sampai diimpor atau diganti.
    pub fn open_import(&self, path: &Path) -> Result<SheetInfo> {
        let sheet = import::read(path)?;
        let info = sheet.info();
        *lock(&self.0.sheet) = Some(Arc::new(sheet));
        Ok(info)
    }

    pub fn close_import(&self) {
        *lock(&self.0.sheet) = None;
    }

    fn sheet(&self) -> Result<Arc<Sheet>> {
        lock(&self.0.sheet).clone().ok_or(Error::NotFound)
    }

    pub fn plan_import(&self, options: &ImportOptions) -> Result<ImportPlan> {
        self.sheet()?.plan(self.0.db().conn(), options)
    }

    pub fn run_import(&self, options: &ImportOptions) -> Result<ImportPlan> {
        let sheet = self.sheet()?;
        let result = import::run(&sheet, options, |work| {
            // Memberi giliran kepada tampilan dan sinkronisasi di antara kelompok baris.
            std::thread::sleep(std::time::Duration::from_millis(2));
            work(self.0.db().conn())
        });
        self.contacts_changed();
        let plan = result?;
        self.close_import();
        Ok(plan)
    }

    pub fn export_contacts(&self, query: &ContactQuery, path: &Path) -> Result<usize> {
        let found = contacts::all(self.0.db().conn(), query)?;
        import::export(path, &found)?;
        Ok(found.len())
    }

    // ------------------------------------------------------------ kampanye

    fn campaigns_changed(&self) {
        self.0.campaign_wake.notify_one();
        self.0.emit(Event::Campaigns);
    }

    pub fn campaigns(&self) -> Result<Vec<Campaign>> {
        campaigns::list(self.0.db().conn())
    }

    pub fn campaign(&self, id: i64) -> Result<Campaign> {
        campaigns::get(self.0.db().conn(), id)
    }

    pub fn create_campaign(&self) -> Result<Campaign> {
        let db = self.0.db();
        let id = campaigns::create(db.conn())?;
        campaigns::get(db.conn(), id)
    }

    pub fn save_campaign(&self, input: &CampaignInput) -> Result<()> {
        campaigns::save(self.0.db().conn(), input)
    }

    pub fn delete_campaign(&self, id: i64) -> Result<()> {
        campaigns::delete(self.0.db().conn(), id)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn audience_size(&self, audience: &Audience) -> Result<AudienceSize> {
        campaigns::audience_size(self.0.db().conn(), audience)
    }

    pub fn review_campaign(&self, id: i64) -> Result<Review> {
        campaigns::review(self.0.db().conn(), id)
    }

    pub async fn check_domain(&self, account: i64) -> Result<Vec<DomainCheck>> {
        let account = accounts::get(self.0.db().conn(), account)?;
        Ok(checks::domain(&account.email, &account.smtp.host).await)
    }

    pub fn start_campaign(&self, id: i64) -> Result<()> {
        campaigns::start(self.0.db().conn(), id)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn pause_campaign(&self, id: i64) -> Result<()> {
        campaigns::pause(self.0.db().conn(), id, None)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn resume_campaign(&self, id: i64) -> Result<()> {
        campaigns::resume(self.0.db().conn(), id)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn cancel_campaign(&self, id: i64) -> Result<()> {
        campaigns::cancel(self.0.db().conn(), id)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn resolve_recipient(&self, id: i64, resend: bool) -> Result<()> {
        campaigns::resolve(self.0.db().conn(), id, resend)?;
        self.campaigns_changed();
        Ok(())
    }

    pub fn campaign_recipients(&self, query: &RecipientQuery) -> Result<RecipientPage> {
        campaigns::recipients(self.0.db().conn(), query)
    }

    pub fn export_recipients(&self, campaign: i64, path: &Path) -> Result<()> {
        campaigns::export_recipients(self.0.db().conn(), campaign, path)
    }

    pub async fn send_test(&self, campaign: i64, to_account: i64) -> Result<()> {
        engine::send_test(&self.0, campaign, to_account).await
    }

    pub fn campaign_sample(&self, id: i64) -> Result<Sample> {
        campaigns::preview_head(self.0.db().conn(), id)
    }

    /// Email seperti yang diterima penerima pertama, untuk iframe `sandbox`.
    pub fn campaign_preview(&self, id: i64, allow_remote: bool) -> Result<Document> {
        campaigns::preview(self.0.db().conn(), id, allow_remote)
    }

    // ------------------------------------------------- balasan siap pakai

    pub fn replies(&self) -> Result<Vec<CannedReply>> {
        replies::list(self.0.db().conn())
    }

    pub fn save_reply(&self, id: Option<i64>, name: &str, html: &str) -> Result<i64> {
        replies::save(self.0.db().conn(), id, name, html)
    }

    pub fn delete_reply(&self, id: i64) -> Result<()> {
        replies::delete(self.0.db().conn(), id)
    }

    pub fn templates(&self) -> Result<Vec<Template>> {
        campaigns::templates(self.0.db().conn())
    }

    pub fn save_template(&self, campaign: i64, name: &str) -> Result<()> {
        campaigns::save_template(self.0.db().conn(), campaign, name)
    }

    pub fn use_template(&self, campaign: i64, template: i64) -> Result<()> {
        campaigns::use_template(self.0.db().conn(), campaign, template)
    }

    pub fn delete_template(&self, id: i64) -> Result<()> {
        campaigns::delete_template(self.0.db().conn(), id)
    }

    // ------------------------------------------------------------ laporan

    pub fn report(&self, since: Option<i64>) -> Result<Report> {
        campaigns::report(self.0.db().conn(), since)
    }

    pub fn export_report(&self, since: Option<i64>, path: &Path) -> Result<()> {
        campaigns::export_report(self.0.db().conn(), since, path)
    }

    fn changed(&self, accounts: &HashSet<i64>) -> Result<()> {
        if !accounts.is_empty() {
            self.wake(accounts);
            self.0.emit(Event::Mail);
        }
        Ok(())
    }
}
