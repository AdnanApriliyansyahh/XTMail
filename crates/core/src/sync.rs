//! Sinkronisasi satu akun: satu sambungan IMAP yang bergantian mengirim perubahan
//! lokal, memeriksa folder, mengunduh email, lalu menunggu kabar lewat IDLE.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_imap::{
    extensions::idle::IdleResponse,
    imap_proto::{MessageSection, SectionPath},
    types::{Fetch, Flag as ImapFlag, Mailbox, NameAttribute},
};
use base64::{
    Engine,
    alphabet::STANDARD,
    engine::{GeneralPurpose, general_purpose::NO_PAD},
};
use futures::{Stream, StreamExt};
use tokio::sync::Notify;

use crate::{
    Error, Result, accounts,
    imap::{self, Session},
    incoming,
    net::{NetError, NetErrorKind, NetResult, timed},
    oauth, outbox,
    parse::{self, Fetched, Layout, part_name},
    service::{Arrival, Event, Inner},
    store::{self, Change, Flag, Flags, Folder, Found, NewMessage, Role},
    t,
};

const UTF7: GeneralPurpose =
    GeneralPurpose::new(&STANDARD, NO_PAD.with_decode_allow_trailing_bits(true));

const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// Untuk satu lampiran atau email berukuran besar.
pub(crate) const LARGE_TIMEOUT: Duration = Duration::from_secs(600);
const BATCH: usize = 50;
/// Semua folder diperiksa paling lambat tiap 5 menit, inbox tanpa IDLE tiap menit.
const FULL_INTERVAL: Duration = Duration::from_secs(300);
const POLL_INTERVAL: Duration = Duration::from_secs(60);
/// Arsip dan folder lain bisa banyak dan besar, jadi diperiksa lebih jarang.
const OTHERS_INTERVAL: Duration = Duration::from_secs(900);
/// Di Gmail, arsip adalah email di "Semua Email" yang tidak ada di folder harian.
const GMAIL_ARCHIVED: &str = "X-GM-RAW \"-in:inbox -in:sent -in:drafts\"";
/// Jumlah UID dalam satu perintah, supaya barisnya tidak ditolak server.
const UIDS_PER_COMMAND: usize = 1000;
const MAX_BACKOFF: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(crate) struct Control {
    wake: Notify,
    full: AtomicBool,
}

impl Control {
    /// Ada perubahan lokal yang perlu dikirim.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Periksa semua folder sekarang, atau coba sambung lagi jika sedang terputus.
    pub fn sync_all(&self) {
        self.full.store(true, Ordering::Relaxed);
        self.wake.notify_one();
    }
}

pub(crate) async fn run(inner: Arc<Inner>, account: i64, control: Arc<Control>) {
    let mut backoff = Duration::from_secs(5);
    loop {
        let started = Instant::now();
        let error = match connected(&inner, account, &control).await {
            Ok(never) => match never {},
            // Akun sudah dihapus.
            Err(Error::NotFound) => return,
            Err(e) => e,
        };
        if started.elapsed() > MAX_BACKOFF {
            backoff = Duration::from_secs(5);
        }
        let auth = matches!(&error, Error::Net(e) if e.needs_login());
        if !auth && started.elapsed() > POLL_INTERVAL {
            // Penyedia memutus sambungan lama secara berkala, misalnya saat token habis.
            // Baru disebut offline jika sambungan berikutnya juga gagal.
            continue;
        }
        let state = if auth { "auth" } else { "offline" };
        let _ = accounts::set_state(inner.db().conn(), account, state, Some(&error.to_string()));
        inner.emit(Event::Accounts);
        if auth {
            // Mengulang kata sandi yang salah bisa membuat akun dikunci penyedia.
            control.wake.notified().await;
        } else {
            let _ = tokio::time::timeout(backoff, control.wake.notified()).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    }
}

enum Job {
    Check(i64),
    /// `fresh` adalah UID terkecil yang dianggap email baru masuk.
    Download {
        folder: i64,
        missing: Vec<u32>,
        end: Position,
        fresh: Option<u32>,
    },
}

impl Job {
    fn folder(&self) -> i64 {
        match self {
            Self::Check(folder) | Self::Download { folder, .. } => *folder,
        }
    }
}

#[derive(Clone, Copy)]
struct Position {
    uid_next: Option<u32>,
    modseq: Option<i64>,
}

fn schedule(jobs: &mut VecDeque<Job>, folder: i64) {
    jobs.retain(|job| job.folder() != folder);
    jobs.push_front(Job::Check(folder));
}

async fn connected(
    inner: &Arc<Inner>,
    account: i64,
    control: &Control,
) -> Result<std::convert::Infallible> {
    let mut conn = Conn::open(inner.clone(), account).await?;
    conn.find_folders().await?;
    let schedule_all = |jobs: &mut VecDeque<Job>, others: bool| -> Result<()> {
        for folder in store::folders(inner.db().conn(), account)?.iter().rev() {
            if others || folder.role.is_daily() {
                schedule(jobs, folder.id);
            }
        }
        Ok(())
    };
    let mut jobs = VecDeque::new();
    schedule_all(&mut jobs, true)?;
    let mut last_full = Instant::now();
    let mut last_others = Instant::now();
    let mut last_inbox = Instant::now();
    // Folder harian sudah lengkap sejak inbox terakhir diperiksa.
    let mut ready = false;
    loop {
        for folder in conn.push_changes().await? {
            schedule(&mut jobs, folder);
        }
        if let Some(folder) = conn.copy_sent().await? {
            schedule(&mut jobs, folder);
        }
        // Folder yang baru saja hilang dari server tidak perlu dikerjakan lagi.
        let folders = store::folders(inner.db().conn(), account)?;
        jobs.retain(|job| folders.iter().any(|f| f.id == job.folder()));
        let daily = |job: &Job| folders.iter().any(|f| f.id == job.folder() && f.role.is_daily());
        let urgent = jobs.iter().position(daily);
        if urgent.is_none() && !ready {
            // Arsip yang masih diunduh tidak membuat akun ini dianggap belum siap.
            accounts::set_state(inner.db().conn(), account, "ok", None)?;
            inner.emit(Event::Accounts);
            ready = true;
        }
        if urgent.is_none() {
            let asked = control.full.swap(false, Ordering::Relaxed);
            let others = asked || last_others.elapsed() >= OTHERS_INTERVAL && jobs.is_empty();
            if others {
                last_others = Instant::now();
            }
            if others || last_full.elapsed() >= FULL_INTERVAL {
                conn.find_folders().await?;
                schedule_all(&mut jobs, others)?;
                last_full = Instant::now();
                last_inbox = Instant::now();
                ready = false;
                continue;
            }
        }
        if let Some(job) = jobs.remove(urgent.unwrap_or(0)) {
            let folder = job.folder();
            match conn.step(job).await {
                Ok(rest) => jobs.extend(rest),
                // Folder yang tidak boleh dibuka, misalnya milik bersama, dilewati saja.
                Err(Error::Net(e)) if e.is_answer() && urgent.is_none() => {
                    conn.selected = None;
                    jobs.retain(|job| job.folder() != folder);
                }
                Err(e) => return Err(e),
            }
            // Unduhan awal bisa lama. Email baru tidak perlu menunggu sampai selesai.
            if last_inbox.elapsed() > 2 * POLL_INTERVAL && !jobs.is_empty() {
                last_inbox = Instant::now();
                ready = false;
                if let Some(id) = store::folder_id(inner.db().conn(), account, Role::Inbox)? {
                    schedule(&mut jobs, id);
                }
            }
            continue;
        }

        let woken;
        (conn, woken) = conn.wait(control).await?;
        if let Some(inbox) = woken {
            schedule(&mut jobs, inbox);
        }
        last_inbox = Instant::now();
        ready = false;
    }
}

struct Conn {
    inner: Arc<Inner>,
    account: i64,
    session: Session,
    can_move: bool,
    uidplus: bool,
    idle: bool,
    condstore: bool,
    gmail: bool,
    /// Folder "Semua Email" milik Gmail, yang juga memuat isi folder lain.
    all_mail: Option<String>,
    /// Pemisah tingkat folder di server ini.
    delimiter: Option<String>,
    /// Outlook menampilkan kalender dan kontak sebagai folder.
    outlook: bool,
    /// Gmail dan Microsoft 365 selalu menyimpan sendiri email yang dikirim lewat SMTP-nya.
    saved_by_provider: bool,
    may_save_late: bool,
    /// Folder yang sedang terpilih di server.
    selected: Option<i64>,
}

impl Conn {
    async fn open(inner: Arc<Inner>, account: i64) -> Result<Self> {
        let (login, mut session) =
            oauth::connect(&inner, account, |login| async move { imap::login(&login).await })
                .await?;
        let caps = timed(COMMAND_TIMEOUT, session.capabilities()).await?;
        let smtp = login.smtp.host.to_ascii_lowercase();
        let is = |domain: &str| smtp == domain || smtp.ends_with(&format!(".{domain}"));
        Ok(Self {
            saved_by_provider: is("gmail.com") || is("office365.com") || is("outlook.com"),
            may_save_late: is("yahoo.com"),
            outlook: is("office365.com") || is("outlook.com"),
            gmail: caps.has_str("X-GM-EXT-1"),
            all_mail: None,
            delimiter: None,
            can_move: caps.has_str("MOVE"),
            uidplus: caps.has_str("UIDPLUS"),
            idle: caps.has_str("IDLE"),
            condstore: caps.has_str("CONDSTORE"),
            inner,
            account,
            session,
            selected: None,
        })
    }

    async fn reopen(&mut self) -> Result<()> {
        *self = Self::open(self.inner.clone(), self.account).await?;
        Ok(())
    }

    async fn list_folders(&mut self) -> Result<Vec<Listed>> {
        let mut found = Vec::new();
        let mut names = pin!(timed(COMMAND_TIMEOUT, self.session.list(Some(""), Some("*"))).await?);
        while let Some(name) = next(&mut names, 2 * COMMAND_TIMEOUT).await? {
            let attributes = name.attributes();
            if attributes.contains(&NameAttribute::NoSelect) {
                continue;
            }
            let path = name.name().to_owned();
            self.delimiter = name.delimiter().map(str::to_owned);
            found.push(Listed {
                marked: attributes.iter().find_map(special_role),
                guess: role_from_name(&path, name.delimiter()),
                all: attributes.contains(&NameAttribute::All),
                gathered: attributes.iter().any(is_gathered),
                name: readable_name(&path, name.delimiter()),
                path,
            });
        }
        Ok(found)
    }

    async fn find_folders(&mut self) -> Result<()> {
        let mut folders = self.choose_folders().await?;
        let mut tried = Vec::new();
        loop {
            let role = {
                // Diperiksa dan disimpan sekaligus: email bisa saja baru diarsipkan atau
                // dihapus selama daftar folder diambil.
                let db = self.inner.db();
                let missing = store::awaited(db.conn(), self.account)?
                    .into_iter()
                    .find(|role| !tried.contains(role) && !folders.iter().any(|f| f.role == *role));
                match missing {
                    Some(role) => role,
                    None => return store::set_folders(db.conn(), self.account, &folders),
                }
            };
            tried.push(role);
            // Jika server menolak, emailnya kembali ke folder asalnya.
            if let Some(path) = store::path_to_create(role)
                && self.create(path).await?
            {
                folders = self.choose_folders().await?;
            }
        }
    }

    async fn choose_folders(&mut self) -> Result<Vec<Found>> {
        let mut listed = self.list_folders().await?;
        listed.retain(|f| !f.path.eq_ignore_ascii_case("INBOX"));
        self.all_mail = listed.iter().find(|f| f.all && self.gmail).map(|f| f.path.clone());
        let found = |role, path: &str| Found { role, path: path.to_owned(), name: String::new() };
        let mut folders = vec![found(Role::Inbox, "INBOX")];
        for role in Role::SPECIAL.into_iter().skip(1) {
            // Penanda dari server lebih bisa dipercaya daripada nama folder.
            let marked = || listed.iter().find(|f| f.marked == Some(role)).map(|f| &f.path);
            let named = || {
                let same = listed.iter().filter(|f| f.guess == Some(role) && !f.gathered);
                same.map(|f| &f.path).min_by_key(|path| (path.len(), *path))
            };
            let all = self.all_mail.as_ref().filter(|_| role == Role::Archive);
            if let Some(path) = all.or_else(marked).or_else(named) {
                folders.push(found(role, path));
            }
        }
        for Listed { path, name, gathered, .. } in listed {
            let hidden = gathered || self.outlook && is_outlook_data(&name);
            if !hidden && !folders.iter().any(|f| f.path == path) {
                folders.push(Found { role: Role::Other, path, name });
            }
        }
        Ok(folders)
    }

    /// `false` jika server tidak mengizinkan.
    async fn create(&mut self, name: &str) -> Result<bool> {
        // Sebagian server cPanel hanya mengizinkan folder di bawah INBOX.
        for path in [name.to_owned(), format!("INBOX.{name}")] {
            match timed(COMMAND_TIMEOUT, self.session.create(&path)).await {
                Ok(()) => {
                    // Banyak webmail hanya menampilkan folder yang dilanggani.
                    match timed(COMMAND_TIMEOUT, self.session.subscribe(&path)).await {
                        Err(e) if !e.is_answer() => return Err(e.into()),
                        _ => return Ok(true),
                    }
                }
                Err(e) if e.is_answer() => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(false)
    }

    fn folder(&self, id: i64) -> Result<Folder> {
        store::folders(self.inner.db().conn(), self.account)?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(Error::NotFound)
    }

    /// Memilih folder. `None` jika UID lokal sudah tidak berlaku dan folder dikosongkan.
    async fn select(&mut self, folder: &Folder) -> Result<(Mailbox, bool)> {
        self.selected = None;
        let mailbox = if self.condstore {
            timed(COMMAND_TIMEOUT, self.session.select_condstore(&folder.path)).await?
        } else {
            timed(COMMAND_TIMEOUT, self.session.select(&folder.path)).await?
        };
        let same = folder.uid_validity.is_some() && folder.uid_validity == mailbox.uid_validity;
        if !same {
            store::reset_folder(self.inner.db().conn(), folder.id, mailbox.uid_validity)?;
        }
        self.selected = Some(folder.id);
        Ok((mailbox, same))
    }

    async fn step(&mut self, job: Job) -> Result<Option<Job>> {
        match job {
            Job::Check(id) => self.check(id).await,
            Job::Download { folder, mut missing, end, fresh } => {
                if self.selected != Some(folder) {
                    let target = self.folder(folder)?;
                    if !self.select(&target).await?.1 {
                        return Ok(Some(Job::Check(folder)));
                    }
                }
                let rest = missing.split_off(missing.len().min(BATCH));
                self.download(folder, &missing, fresh).await?;
                self.inner.emit(Event::Mail);
                if rest.is_empty() {
                    self.finish(folder, end)?;
                    return Ok(None);
                }
                Ok(Some(Job::Download { folder, missing: rest, end, fresh }))
            }
        }
    }

    fn finish(&self, folder: i64, end: Position) -> Result<()> {
        store::finish_folder(self.inner.db().conn(), folder, end.uid_next, end.modseq)
    }

    async fn check(&mut self, id: i64) -> Result<Option<Job>> {
        let folder = self.folder(id)?;
        let (mailbox, same) = self.select(&folder).await?;
        let end = Position {
            uid_next: mailbox.uid_next,
            modseq: mailbox.highest_modseq.map(|m| m as i64),
        };
        // Folder "Semua Email" memuat semuanya, jadi hanya yang diarsipkan yang diambil.
        let archived = folder.role == Role::Archive && self.all_mail.as_ref() == Some(&folder.path);
        let unchanged = same
            && end.modseq.is_some()
            && end.uid_next.is_some()
            && (end.uid_next, end.modseq) == (folder.uid_next, folder.highest_modseq)
            && (archived || store::count_placed(self.inner.db().conn(), id)? == mailbox.exists);
        if unchanged {
            return Ok(None);
        }
        let mut server = HashMap::new();
        let wanted = match (mailbox.exists, archived) {
            (0, _) => Vec::new(),
            (_, false) => vec!["1:*".to_owned()],
            (_, true) => {
                let uids = timed(LARGE_TIMEOUT, self.session.uid_search(GMAIL_ARCHIVED)).await?;
                let uids: Vec<u32> = uids.into_iter().collect();
                uids.chunks(UIDS_PER_COMMAND).map(uid_set).collect()
            }
        };
        let mut answered = mailbox.exists == 0 || archived;
        for uids in wanted {
            let stream = timed(COMMAND_TIMEOUT, self.session.uid_fetch(uids, "(UID FLAGS)"));
            let mut stream = pin!(stream.await?);
            while let Some(fetch) = next(&mut stream, 2 * COMMAND_TIMEOUT).await? {
                answered = true;
                if let Some(uid) = fetch.uid
                    && !fetch.flags().any(|f| f == ImapFlag::Deleted)
                {
                    server.insert(uid, flags(&fetch));
                }
            }
        }
        // async-imap tidak melaporkan FETCH yang ditolak. Folder itu tidak kosong.
        if !answered {
            return Err(NetError::new(NetErrorKind::Rejected, "FETCH").into());
        }
        let missing = store::reconcile(self.inner.db().conn(), id, &server)?;
        self.inner.emit(Event::Mail);
        if missing.is_empty() {
            self.finish(id, end)?;
            return Ok(None);
        }
        // Hanya inbox yang sudah pernah selesai diunduh yang bisa punya email baru masuk.
        let inbox = store::folder_id(self.inner.db().conn(), self.account, Role::Inbox)?;
        let fresh = folder.uid_next.filter(|_| same && inbox == Some(id));
        Ok(Some(Job::Download { folder: id, missing, end, fresh }))
    }

    /// Mengunduh isi teks. Lampiran hanya dicatat, isinya diunduh saat diminta.
    async fn download(&mut self, folder: i64, uids: &[u32], fresh: Option<u32>) -> Result<()> {
        match self.fetch_messages(folder, uids).await {
            Ok(mut messages) => {
                self.add_reports(folder, &mut messages).await?;
                return self.save(folder, &messages, fresh);
            }
            Err(Error::Net(e)) if e.kind != NetErrorKind::Timeout => {}
            Err(e) => return Err(e),
        }
        // Ada jawaban yang tidak terbaca. Ulangi satu per satu supaya satu email
        // bermasalah tidak menghalangi yang lain.
        for uid in uids {
            self.reopen().await?;
            let target = self.folder(folder)?;
            self.select(&target).await?;
            let messages = match self.fetch_messages(folder, &[*uid]).await {
                Ok(messages) => messages,
                Err(Error::Net(_)) => {
                    self.reopen().await?;
                    self.select(&target).await?;
                    self.fetch_whole(*uid).await?
                }
                Err(e) => return Err(e),
            };
            self.save(folder, &messages, fresh)?;
        }
        Ok(())
    }

    /// Aturan di server bisa langsung menaruh email masuk di arsip atau folder lain.
    fn receives_mail(&self, folder: i64) -> Result<bool> {
        let role = self.folder(folder)?.role;
        Ok(!matches!(role, Role::Sent | Role::Drafts | Role::Trash))
    }

    /// Mengunduh laporan gagal kirim secara utuh, supaya bounce kampanye bisa dikenali.
    async fn add_reports(&mut self, folder: i64, messages: &mut [NewMessage]) -> Result<()> {
        if !self.receives_mail(folder)? || !incoming::any_campaign(self.inner.db().conn())? {
            return Ok(());
        }
        for message in messages.iter_mut().filter(|m| incoming::is_report(&m.headers)) {
            let Some(uid) = message.uid else { continue };
            match self.fetch(&uid.to_string(), "(UID BODY.PEEK[])").await {
                Ok(found) => {
                    message.report = found.iter().find_map(|f| f.body()).map(<[u8]>::to_vec);
                }
                Err(e) if e.is_answer() => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn save(&self, folder: i64, messages: &[NewMessage], fresh: Option<u32>) -> Result<()> {
        let mut arrived = Vec::new();
        let mut campaigns = false;
        let receives = self.receives_mail(folder)?;
        {
            let db = self.inner.db();
            let account = accounts::get(db.conn(), self.account)?.email;
            let tx = db.conn().unchecked_transaction()?;
            for message in messages {
                let id = store::insert(&tx, self.account, folder, message)?;
                // Label Gmail juga memuat email yang dikirim sendiri. Itu bukan balasan penerima.
                let own = |from: &parse::Address| from.addr.eq_ignore_ascii_case(&account);
                if receives && !message.headers.from.as_ref().is_some_and(own) {
                    let NewMessage { headers, report, received, .. } = message;
                    campaigns |= incoming::process(&tx, headers, report.as_deref(), *received)?;
                }
                let new = fresh.is_some_and(|first| message.uid.is_some_and(|uid| uid >= first));
                if new && !message.flags.seen {
                    let from = message.headers.from.as_ref().map_or("", |f| match &*f.name {
                        "" => &f.addr,
                        name => name,
                    });
                    arrived.push(Arrival {
                        id,
                        account: account.clone(),
                        from: from.to_owned(),
                        subject: message.headers.subject.clone(),
                    });
                }
            }
            tx.commit()?;
        }
        if campaigns {
            self.inner.emit(Event::Campaigns);
        }
        if !arrived.is_empty() {
            self.inner.emit(Event::Arrived(arrived));
        }
        Ok(())
    }

    async fn fetch(&mut self, uids: &str, query: &str) -> NetResult<Vec<Fetch>> {
        let mut out = Vec::new();
        let mut stream = pin!(timed(COMMAND_TIMEOUT, self.session.uid_fetch(uids, query)).await?);
        while let Some(fetch) = next(&mut stream, 2 * COMMAND_TIMEOUT).await? {
            out.push(fetch);
        }
        Ok(out)
    }

    async fn fetch_messages(&mut self, folder: i64, uids: &[u32]) -> Result<Vec<NewMessage>> {
        let found = self
            .fetch(&uid_set(uids), "(UID FLAGS INTERNALDATE BODYSTRUCTURE BODY.PEEK[HEADER])")
            .await?;
        // Email dengan susunan bagian yang sama diminta sekaligus.
        let mut groups: HashMap<Layout, Vec<(u32, NewMessage, Vec<u8>)>> = HashMap::new();
        for fetch in &found {
            let (Some(uid), Some(raw)) = (fetch.uid, fetch.header()) else { continue };
            let headers = parse::headers(raw);
            let flags = flags(fetch);
            if let Some(id) = &headers.message_id
                && store::adopt(self.inner.db().conn(), folder, uid, id, flags)?
            {
                continue;
            }
            let layout = fetch
                .bodystructure()
                .map(Layout::new)
                .ok_or_else(|| NetError::new(NetErrorKind::Protocol, "BODYSTRUCTURE"))?;
            let message = NewMessage {
                uid: Some(uid),
                flags,
                received: fetch.internal_date().map(|d| d.timestamp()),
                headers,
                body: parse::Body::default(),
                report: None,
            };
            groups.entry(layout).or_default().push((uid, message, raw.to_vec()));
        }
        let mut out = Vec::new();
        for (layout, messages) in groups {
            let uids: Vec<u32> = messages.iter().map(|m| m.0).collect();
            let parts = self.fetch(&uid_set(&uids), &layout_query(&layout)).await?;
            let by_uid: HashMap<u32, &Fetch> = parts
                .iter()
                .filter(|f| has_parts(f, &layout))
                .filter_map(|f| Some((f.uid?, f)))
                .collect();
            for (uid, mut message, header) in messages {
                // Tidak ada di jawaban: baru saja dihapus dari server.
                let Some(fetch) = by_uid.get(&uid) else { continue };
                let mime = |part: &[u32]| match layout.single {
                    true => &header[..],
                    false => section(fetch, part, true).unwrap_or_default(),
                };
                let texts: Vec<Fetched> = layout
                    .texts
                    .iter()
                    .map(|t| (mime(&t.part), section(fetch, &t.part, false).unwrap_or_default()))
                    .collect();
                let files: Vec<&[u8]> = layout.files.iter().map(|f| mime(&f.part)).collect();
                message.body = parse::body(&layout, &texts, &files);
                out.push(message);
            }
        }
        Ok(out)
    }

    async fn fetch_whole(&mut self, uid: u32) -> Result<Vec<NewMessage>> {
        let found = self.fetch(&uid.to_string(), "(UID FLAGS INTERNALDATE BODY.PEEK[])").await?;
        Ok(found
            .iter()
            .filter_map(|fetch| {
                let raw = fetch.body()?;
                let headers = parse::headers(raw);
                Some(NewMessage {
                    uid: fetch.uid,
                    flags: flags(fetch),
                    received: fetch.internal_date().map(|d| d.timestamp()),
                    report: incoming::is_report(&headers).then(|| raw.to_vec()),
                    headers,
                    body: parse::whole(raw),
                })
            })
            .collect())
    }

    /// Mengirim antrean perubahan. Mengembalikan folder yang isinya perlu diperiksa lagi.
    async fn push_changes(&mut self) -> Result<HashSet<i64>> {
        let mut dirty = HashSet::new();
        loop {
            let op = {
                let db = self.inner.db();
                let op = store::next_op(db.conn(), self.account)?;
                // Ditandai selagi database terkunci, supaya tidak diubah saat dikirim.
                self.inner.set_busy(self.account, op.map(|op| op.id));
                op
            };
            let Some(op) = op else { return Ok(dirty) };
            let result = self.push(&op).await;
            let db = self.inner.db();
            self.inner.set_busy(self.account, None);
            match result {
                Ok(()) => {}
                // Server menolak: keadaan di server yang berlaku.
                Err(Error::Net(e)) if e.is_answer() => {
                    store::forget_position(db.conn(), op.folder)?;
                    dirty.insert(op.folder);
                }
                Err(e) => return Err(e),
            }
            store::drop_op(db.conn(), op.id)?;
            if let Change::Move { target } = op.change {
                store::forget_position(db.conn(), target)?;
                dirty.insert(target);
            }
        }
    }

    async fn push(&mut self, op: &store::Op) -> Result<()> {
        if self.selected != Some(op.folder) {
            let folder = self.folder(op.folder)?;
            if !self.select(&folder).await?.1 {
                return Ok(());
            }
        }
        let uid = op.uid.to_string();
        match op.change {
            Change::Flag(flag, value) => {
                let name = match flag {
                    Flag::Seen => "\\Seen",
                    Flag::Flagged => "\\Flagged",
                };
                let sign = if value { '+' } else { '-' };
                self.store_flags(&uid, &format!("{sign}FLAGS.SILENT ({name})")).await?;
            }
            Change::Move { target } => {
                let mut found = self.folder(target);
                if found.as_ref().is_ok_and(|f| {
                    store::path_to_create(f.role).is_some() && f.uid_validity.is_none()
                }) {
                    // Bisa jadi folder ini baru ada di sini, belum di server.
                    self.find_folders().await?;
                    found = self.folder(target);
                }
                let target = match found {
                    Ok(folder) => folder.path,
                    // Folder tujuannya sudah tidak ada, dan emailnya sudah dikembalikan.
                    Err(Error::NotFound) => {
                        store::forget_position(self.inner.db().conn(), op.folder)?;
                        return Ok(());
                    }
                    Err(e) => return Err(e),
                };
                if self.can_move {
                    timed(COMMAND_TIMEOUT, self.session.uid_mv(&uid, &target)).await?;
                } else {
                    timed(COMMAND_TIMEOUT, self.session.uid_copy(&uid, &target)).await?;
                    self.expunge(&uid).await?;
                }
            }
            Change::Delete => self.expunge(&uid).await?,
        }
        Ok(())
    }

    /// Menyimpan email terkirim ke folder Terkirim, kecuali server sudah melakukannya (TL-5).
    async fn copy_sent(&mut self) -> Result<Option<i64>> {
        let mut changed = None;
        loop {
            let copy = outbox::next_copy(self.inner.db().conn(), self.account)?;
            let Some(copy) = copy else { return Ok(changed) };
            let sent = store::folder_id(self.inner.db().conn(), self.account, Role::Sent)?;
            let folder = match sent {
                Some(id) => self.folder(id)?,
                None => self.create_sent().await?,
            };
            if !self.saved_by_provider && !self.has_copy(&folder, &copy.message_id).await? {
                let append = self.session.append(&folder.path, Some("(\\Seen)"), None, &copy.raw);
                timed(LARGE_TIMEOUT, append).await?;
            }
            let db = self.inner.db();
            outbox::copied(db.conn(), copy.id)?;
            store::forget_position(db.conn(), folder.id)?;
            changed = Some(folder.id);
        }
    }

    async fn has_copy(&mut self, folder: &Folder, message_id: &str) -> Result<bool> {
        // Sebagian penyedia menyimpan salinan sendiri, sedikit terlambat.
        for wait in [0, 3] {
            if wait > 0 && !self.may_save_late {
                break;
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
            self.select(folder).await?;
            let query = format!("HEADER Message-ID \"<{message_id}>\"");
            if !timed(COMMAND_TIMEOUT, self.session.uid_search(query)).await?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn create_sent(&mut self) -> Result<Folder> {
        if !self.create("Sent").await? {
            return Err(NetError::new(NetErrorKind::Rejected, "CREATE Sent").into());
        }
        self.find_folders().await?;
        let sent = store::folder_id(self.inner.db().conn(), self.account, Role::Sent)?;
        self.folder(sent.ok_or(Error::NotFound)?)
    }

    async fn store_flags(&mut self, uid: &str, query: &str) -> NetResult<()> {
        let mut replies = pin!(timed(COMMAND_TIMEOUT, self.session.uid_store(uid, query)).await?);
        while next(&mut replies, 2 * COMMAND_TIMEOUT).await?.is_some() {}
        Ok(())
    }

    /// Tanpa UIDPLUS, EXPUNGE akan ikut menghapus email lain yang ditandai program lain.
    /// Email cukup ditandai \Deleted, dan yang bertanda itu tidak ditampilkan.
    async fn expunge(&mut self, uid: &str) -> NetResult<()> {
        self.store_flags(uid, "+FLAGS.SILENT (\\Deleted)").await?;
        if self.uidplus {
            let mut gone = pin!(timed(COMMAND_TIMEOUT, self.session.uid_expunge(uid)).await?);
            while next(&mut gone, 2 * COMMAND_TIMEOUT).await?.is_some() {}
        }
        Ok(())
    }

    /// Menunggu kabar dari server atau dari aplikasi. Mengembalikan inbox jika perlu diperiksa.
    async fn wait(mut self, control: &Control) -> Result<(Self, Option<i64>)> {
        let inbox = store::folders(self.inner.db().conn(), self.account)?
            .into_iter()
            .next()
            .ok_or(Error::NotFound)?;
        if !self.idle {
            let woken = tokio::time::timeout(POLL_INTERVAL, control.wake.notified()).await.is_ok();
            return Ok((self, (!woken).then_some(inbox.id)));
        }
        // Email yang masuk sebelum IDLE dimulai tidak akan dikabarkan lagi.
        let (mailbox, same) = self.select(&inbox).await?;
        if !same || mailbox.uid_next != inbox.uid_next {
            return Ok((self, Some(inbox.id)));
        }
        let mut idle = self.session.idle();
        timed(COMMAND_TIMEOUT, idle.init()).await?;
        let news = {
            let (reply, _stop) = idle.wait_with_timeout(FULL_INTERVAL);
            tokio::select! {
                reply = reply => match reply {
                    Ok(IdleResponse::NewData(_)) => true,
                    Ok(_) => false,
                    Err(e) => return Err(NetError::from(e).into()),
                },
                () = control.wake.notified() => false,
            }
        };
        self.session = timed(COMMAND_TIMEOUT, idle.done()).await?;
        Ok((self, news.then_some(inbox.id)))
    }
}

pub(crate) async fn next<T>(
    stream: &mut (impl Stream<Item = async_imap::error::Result<T>> + Unpin),
    limit: Duration,
) -> NetResult<Option<T>> {
    timed(limit, async { stream.next().await.transpose() }).await
}

fn flags(fetch: &Fetch) -> Flags {
    let mut flags = Flags { seen: false, flagged: false };
    for flag in fetch.flags() {
        flags.seen |= flag == ImapFlag::Seen;
        flags.flagged |= flag == ImapFlag::Flagged;
    }
    flags
}

/// Menulis UID berurutan sebagai rentang supaya perintahnya tetap pendek.
fn uid_set(uids: &[u32]) -> String {
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    uids.chunk_by(|a, b| a + 1 == *b)
        .map(|run| match run {
            [one] => one.to_string(),
            _ => format!("{}:{}", run[0], run[run.len() - 1]),
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn layout_query(layout: &Layout) -> String {
    let mut items = vec!["UID".to_owned()];
    let parts = layout.texts.iter().map(|t| &t.part).chain(layout.files.iter().map(|f| &f.part));
    if !layout.single {
        items.extend(parts.map(|p| format!("BODY.PEEK[{}.MIME]", part_name(p))));
    }
    items.extend(layout.texts.iter().map(|t| format!("BODY.PEEK[{}]", part_name(&t.part))));
    format!("({})", items.join(" "))
}

/// Server boleh menyisipkan FETCH berisi bendera saja di tengah jawaban.
fn has_parts(fetch: &Fetch, layout: &Layout) -> bool {
    layout.texts.first().is_none_or(|t| section(fetch, &t.part, false).is_some())
}

pub(crate) fn section<'a>(fetch: &'a Fetch, part: &[u32], mime: bool) -> Option<&'a [u8]> {
    fetch.section(&SectionPath::Part(part.to_vec(), mime.then_some(MessageSection::Mime)))
}

/// Satu folder dari jawaban LIST.
struct Listed {
    marked: Option<Role>,
    guess: Option<Role>,
    all: bool,
    gathered: bool,
    path: String,
    name: String,
}

/// Folder yang isinya kumpulan dari folder lain, jadi semuanya akan tampil dua kali.
fn is_gathered(attribute: &NameAttribute) -> bool {
    match attribute {
        NameAttribute::All | NameAttribute::Flagged => true,
        NameAttribute::Extension(name) => name.eq_ignore_ascii_case("\\Important"),
        _ => false,
    }
}

fn is_outlook_data(name: &str) -> bool {
    let root = name.split('/').next().unwrap_or(name).to_lowercase();
    [
        "calendar",
        "contacts",
        "journal",
        "notes",
        "outbox",
        "sync issues",
        "tasks",
        "kalender",
        "kontak",
        "jurnal",
        "catatan",
        "kotak keluar",
        "tugas",
    ]
    .contains(&root.as_str())
}

/// Nama folder untuk dibaca pengguna: tanpa awalan INBOX, dipisah garis miring.
fn readable_name(path: &str, delimiter: Option<&str>) -> String {
    let mut parts: Vec<&str> = match delimiter {
        Some(d) if !d.is_empty() => path.split(d).collect(),
        _ => vec![path],
    };
    if parts.len() > 1 && parts[0].eq_ignore_ascii_case("INBOX") {
        parts.remove(0);
    }
    parts.into_iter().map(decode_utf7).collect::<Vec<_>>().join("/")
}

/// Nama folder IMAP memakai UTF-7 yang diubah (RFC 3501 5.1.3): `&` membuka UTF-16 dalam
/// base64, dan `-` menutupnya. Nama yang tidak sah ditampilkan apa adanya.
fn decode_utf7(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some((plain, coded)) = rest.split_once('&') {
        out.push_str(plain);
        let Some((code, after)) = coded.split_once('-') else { return name.to_owned() };
        if code.is_empty() {
            out.push('&');
        } else {
            let Ok(bytes) = UTF7.decode(code.replace(',', "/")) else { return name.to_owned() };
            let units: Vec<u16> =
                bytes.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = after;
    }
    out + rest
}

/// Kebalikan `decode_utf7`.
fn encode_utf7(name: &str) -> String {
    let mut out = String::new();
    let mut other = Vec::new();
    let flush = |out: &mut String, other: &mut Vec<u8>| {
        if !other.is_empty() {
            *out += &format!("&{}-", UTF7.encode(&other).replace('/', ","));
            other.clear();
        }
    };
    for c in name.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut out, &mut other);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            other.extend(c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_be_bytes()));
        }
    }
    flush(&mut out, &mut other);
    out
}

/// Membuat folder di server lewat sambungan tersendiri (IN-16). Mengembalikan foldernya.
pub(crate) async fn create_folder(inner: Arc<Inner>, account: i64, name: &str) -> Result<i64> {
    let name = crate::parse::clean_line(name);
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Error::invalid(t!("Nama folder harus 1 sampai 60 huruf.")));
    }
    let mut conn = Conn::open(inner.clone(), account).await?;
    let folders = conn.list_folders().await?;
    let separator = conn.delimiter.clone().unwrap_or_default();
    let forbidden = |c: char| "/\\*%\"".contains(c) || separator.contains(c);
    if let Some(bad) = name.chars().find(|c| forbidden(*c)) {
        return Err(Error::invalid(t!("Nama folder tidak boleh berisi \"{bad}\".", bad)));
    }
    let same = |other: &str| other.to_lowercase() == name.to_lowercase();
    if same("inbox") || folders.iter().any(|f| same(&f.name)) {
        return Err(Error::invalid(t!("Folder \"{name}\" sudah ada di akun ini.", name)));
    }
    if !conn.create(&encode_utf7(&name)).await? {
        return Err(Error::invalid(t!("Server email menolak membuat folder ini.")));
    }
    conn.find_folders().await?;
    let id = {
        let db = inner.db();
        let mut stmt = db
            .conn()
            .prepare_cached("SELECT id FROM folders WHERE account_id = ?1 AND name = ?2")?;
        let row = stmt.query_row(rusqlite::params![account, name], |r| r.get(0));
        rusqlite::OptionalExtension::optional(row)?
    };
    let _ = timed(COMMAND_TIMEOUT, conn.session.logout()).await;
    // Nama seperti "Arsip" dikenali sebagai folder khusus, bukan folder biasa.
    Ok(id.unwrap_or(0))
}

fn special_role(attribute: &NameAttribute) -> Option<Role> {
    match attribute {
        NameAttribute::Sent => Some(Role::Sent),
        NameAttribute::Drafts => Some(Role::Drafts),
        NameAttribute::Junk => Some(Role::Junk),
        NameAttribute::Trash => Some(Role::Trash),
        NameAttribute::Archive => Some(Role::Archive),
        _ => None,
    }
}

fn role_from_name(path: &str, delimiter: Option<&str>) -> Option<Role> {
    let name = match delimiter {
        Some(d) if !d.is_empty() => path.rsplit(d).next().unwrap_or(path),
        _ => path,
    };
    Some(match name.to_ascii_lowercase().as_str() {
        "sent" | "sent items" | "sent messages" | "sent mail" | "terkirim" | "item terkirim" => {
            Role::Sent
        }
        "drafts" | "draft" | "draf" | "konsep" => Role::Drafts,
        "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" | "bulk" => Role::Junk,
        "trash" | "deleted items" | "deleted messages" | "deleted" | "sampah" | "bin" => {
            Role::Trash
        }
        "archive" | "archives" | "archived" | "arsip" => Role::Archive,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_survive_the_encoding() {
        assert_eq!(encode_utf7("Tamu & Rapat"), "Tamu &- Rapat");
        for name in ["Tamu & Rapat", "Café", "客户", "Promo 🎉 é&", "a"] {
            assert_eq!(decode_utf7(&encode_utf7(name)), name);
        }
    }

    #[test]
    fn uid_sets_use_ranges() {
        assert_eq!(uid_set(&[9, 3, 1, 2, 7]), "1:3,7,9");
        assert_eq!(uid_set(&[5]), "5");
    }

    #[test]
    fn folder_names_are_recognised() {
        assert_eq!(role_from_name("INBOX.Sent", Some(".")), Some(Role::Sent));
        assert_eq!(role_from_name("Deleted Items", Some("/")), Some(Role::Trash));
        assert_eq!(role_from_name("Klien/Bandung", Some("/")), None);
        assert_eq!(role_from_name("INBOX.Arsip", Some(".")), Some(Role::Archive));
        assert_eq!(readable_name("INBOX.Klien.Bandung", Some(".")), "Klien/Bandung");
        assert_eq!(readable_name("Tamu &- Rapat", Some("/")), "Tamu & Rapat");
        assert_eq!(readable_name("Caf&AOk-", Some("/")), "Café");
        assert_eq!(readable_name("&ZeVnLIqe-/x", Some("/")), "日本語/x");
        assert_eq!(readable_name("R&D", Some("/")), "R&D");
    }
}
