#![allow(dead_code)]

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use mail_core::{
    Database, Event, Mail,
    accounts::AccountInput,
    key::DbKey,
    net::{Security, Server},
    oauth::{Kind, Provider},
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// Server email lokal. Satu proses per tes supaya tes bisa berjalan bersamaan.
pub struct MailServer {
    child: Child,
    io: Mutex<(ChildStdin, BufReader<ChildStdout>)>,
    pub info: Value,
}

impl MailServer {
    pub fn start() -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/common/mail-server.mjs");
        let mut child = Command::new("node")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Node.js diperlukan untuk tes ini");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let info = serde_json::from_str(&line).expect("jalankan `npm install` lebih dulu");
        Self { child, io: Mutex::new((stdin, stdout)), info }
    }

    pub fn call(&self, command: &str, mut args: Value) -> Value {
        args["command"] = command.into();
        let mut io = self.io.lock().unwrap();
        writeln!(io.0, "{args}").unwrap();
        let mut line = String::new();
        io.1.read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).unwrap();
        assert!(reply["error"].is_null(), "{command}: {}", reply["error"]);
        reply["ok"].take()
    }

    pub fn port(&self, name: &str) -> u16 {
        self.info[name].as_u64().unwrap() as u16
    }

    /// `kind` adalah "modern" atau "sederhana".
    pub fn account(&self, email: &str, kind: &str) -> AccountInput {
        let port = self.call("account", json!({ "email": email, "kind": kind }))["port"]
            .as_u64()
            .unwrap() as u16;
        input(email, port, self.port("smtp"))
    }

    /// Penyedia tiruan. Akun email-nya harus sudah dibuat dengan `account`.
    pub fn provider(&self, kind: Kind, imap: u16) -> Provider {
        let web = self.port("web");
        Provider {
            authorize_url: format!("http://127.0.0.1:{web}/authorize"),
            token_url: format!("http://127.0.0.1:{web}/token"),
            imap: local(imap, Security::None),
            smtp: local(self.port("smtp"), Security::None),
            ..Provider::new(kind, "klien-uji", Some("rahasia-uji"))
        }
    }

    pub fn append(&self, email: &str, raw: &str) {
        self.call("append", json!({ "email": email, "raw": crlf(raw) }));
    }

    pub fn list(&self, email: &str, path: &str) -> Vec<Value> {
        self.call("list", json!({ "email": email, "path": path })).as_array().unwrap().clone()
    }
}

impl Drop for MailServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn email(from: &str, subject: &str, id: &str, extra: &str, body: &str) -> String {
    format!(
        "From: {from}\nTo: budi@contoh.id\nSubject: {subject}\nMessage-ID: <{id}>\n\
         Date: Sat, 26 Dec 2026 08:30:00 +0700\n{extra}\n{body}\n"
    )
}

pub fn has_flag(message: &Value, flag: &str) -> bool {
    message["flags"].as_array().unwrap().iter().any(|f| f == flag)
}

pub fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn local(port: u16, security: Security) -> Server {
    Server { host: "127.0.0.1".into(), port, security }
}

pub fn input(email: &str, imap: u16, smtp: u16) -> AccountInput {
    AccountInput {
        name: "Staf Uji".into(),
        email: email.into(),
        username: email.into(),
        password: Some("sandi-uji".into()),
        imap: local(imap, Security::None),
        smtp: local(smtp, Security::None),
        signature: String::new(),
        label: String::new(),
    }
}

/// Aplikasi tanpa tampilan. `restart` meniru aplikasi yang ditutup paksa lalu dibuka lagi.
pub struct App {
    pub mail: Mail,
    pub events: Mutex<mpsc::Receiver<Event>>,
    dir: TempDir,
    key: Vec<u8>,
    providers: Vec<Provider>,
}

impl App {
    pub fn start() -> Self {
        let key = DbKey::generate().unwrap().as_bytes().to_vec();
        Self::open(tempfile::tempdir().unwrap(), key, Vec::new())
    }

    /// Dengan login lewat browser ke server tiruan.
    pub fn with_browser_login(providers: Vec<Provider>) -> Self {
        let key = DbKey::generate().unwrap().as_bytes().to_vec();
        Self::open(tempfile::tempdir().unwrap(), key, providers)
    }

    fn open(dir: TempDir, key: Vec<u8>, providers: Vec<Provider>) -> Self {
        let db =
            Database::open(&dir.path().join("mail.db"), &DbKey::from_bytes(&key).unwrap()).unwrap();
        let (tx, rx) = mpsc::channel();
        let mail = Mail::new(db, providers.clone(), move |event| {
            let _ = tx.send(event);
        });
        Self { mail, events: Mutex::new(rx), dir, key, providers }
    }

    /// Database kedua ke berkas yang sama, untuk memeriksa isi tabel.
    pub fn peek(&self) -> Database {
        Database::open(&self.dir.path().join("mail.db"), &DbKey::from_bytes(&self.key).unwrap())
            .unwrap()
    }

    pub fn db_path(&self) -> std::path::PathBuf {
        self.dir.path().join("mail.db")
    }

    pub fn key(&self) -> &[u8] {
        &self.key
    }

    /// Aplikasi yang database dan kuncinya sudah ada, misalnya hasil pemulihan.
    pub fn existing(dir: TempDir, key: Vec<u8>) -> Self {
        Self::open(dir, key, Vec::new())
    }

    /// Menutup paksa lalu membuka lagi dengan data yang sama.
    pub fn restart(self) -> Self {
        self.mail.stop();
        let Self { mail, dir, key, providers, .. } = self;
        drop(mail);
        let app = Self::open(dir, key, providers);
        app.mail.start().unwrap();
        app
    }

    /// Membuka lagi tanpa memulai sinkronisasi.
    pub fn restart_only(self) -> Self {
        let Self { mail, dir, key, providers, .. } = self;
        drop(mail);
        Self::open(dir, key, providers)
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.peek().conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub fn ids(&self, condition: &str) -> Vec<i64> {
        let db = self.peek();
        let sql = format!(
            "SELECT m.id FROM messages m JOIN folders f ON f.id = m.folder_id
             WHERE {condition} ORDER BY m.id"
        );
        let mut stmt = db.conn().prepare(&sql).unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    pub async fn until_count(&self, sql: &str, expected: i64) {
        until(&format!("{sql} = {expected}"), || (self.count(sql) == expected).then_some(())).await;
    }

    pub async fn add(&self, input: AccountInput) -> i64 {
        let outcome = self.mail.save_account(None, input).await.unwrap();
        outcome.id.unwrap_or_else(|| panic!("{:?}", outcome.report))
    }
}

/// Menunggu keadaan tercapai, dengan batas waktu yang membuat tes gagal jelas.
pub async fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(12), "tidak tercapai: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
