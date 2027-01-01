// Server IMAP dan SMTP lokal untuk tes. Dikendalikan lewat satu JSON per baris di stdin.
//   node mail-server.mjs                 port acak, dipakai tes Rust
//   node mail-server.mjs --manual        port tetap dan beberapa email contoh, untuk mencoba aplikasi
import { createRequire } from "node:module";
import crypto from "node:crypto";
import http from "node:http";
import readline from "node:readline";
import tls from "node:tls";
const require = createRequire(import.meta.url);
const hoodiecrow = require("hoodiecrow-imap");
const fetchHandlers = require("hoodiecrow-imap/lib/commands/handlers/fetch");
const getTlsOptions = require("smtp-server/lib/tls-options.js");
const { SMTPServer } = require("smtp-server");

const PASSWORD = process.env.UJI_SANDI ?? "sandi-uji"; // ganti untuk mencoba login ulang
const special = (use) => ({ "special-use": use });
// modern: mirip Gmail/Dovecot baru. sederhana: mirip cPanel lama tanpa ekstensi.
const KINDS = {
  modern: {
    plugins: ["SPECIAL-USE", "MOVE", "UIDPLUS", "IDLE", "CONDSTORE", "ENABLE"],
    storage: () => ({
      INBOX: {},
      "": {
        separator: "/",
        folders: {
          Terkirim: special("\\Sent"),
          Konsep: special("\\Drafts"),
          Spam: special("\\Junk"),
          Sampah: special("\\Trash"),
          Semua: special("\\All"),
        },
      },
    }),
  },
  // Gmail: label tampil sebagai folder, dan "Semua" berisi semua email sekaligus.
  gmail: {
    plugins: ["SPECIAL-USE", "MOVE", "UIDPLUS", "IDLE", "CONDSTORE", "ENABLE", "X-GM-EXT-1"],
    storage: () => ({
      INBOX: {},
      "": {
        separator: "/",
        folders: {
          Terkirim: special("\\Sent"), Draf: special("\\Drafts"), Spam: special("\\Junk"), Sampah: special("\\Trash"),
          Semua: special("\\All"), Penting: special("\\Important"), Berbintang: special("\\Flagged"), Arsip: {},
        },
      },
    }),
  },
  sederhana: {
    plugins: [],
    storage: () => ({ INBOX: {}, "INBOX.": { folders: { Sent: {}, Drafts: {}, Junk: {}, Trash: {} } } }),
  },
};

// ---- login lewat browser: meniru halaman izin dan pemberi token Google/Microsoft
const oauth = {
  email: "", deny: false, scope: null, expiresIn: 3600, rotate: false,
  codes: new Map(), access: new Map(), refresh: new Map(), refreshed: 0, authorize: null,
};
const random = () => crypto.randomBytes(12).toString("hex");
const jwt = (claims) => `x.${Buffer.from(JSON.stringify(claims)).toString("base64url")}.x`;

function issue(email, scope) {
  const [access, refresh] = [`akses-${random()}`, `segar-${random()}`];
  oauth.access.set(access, email);
  oauth.refresh.set(refresh, email);
  return { access_token: access, refresh_token: refresh, expires_in: oauth.expiresIn, scope: oauth.scope ?? scope,
    id_token: jwt({ email, preferred_username: email, name: "Nama Uji" }) };
}

function token(form) {
  const fail = (error) => [400, { error, error_description: "Ditolak server uji\nTrace: x" }];
  if (form.get("client_id") !== "klien-uji") return fail("invalid_client");
  if (form.get("grant_type") === "refresh_token") {
    const email = oauth.refresh.get(form.get("refresh_token"));
    if (!email) return fail("invalid_grant");
    oauth.refreshed++;
    const reply = issue(email);
    if (oauth.rotate) oauth.refresh.delete(form.get("refresh_token"));
    else { oauth.refresh.delete(reply.refresh_token); delete reply.refresh_token; }
    return [200, reply];
  }
  const code = oauth.codes.get(form.get("code"));
  oauth.codes.delete(form.get("code")); // hanya berlaku sekali
  const challenge = crypto.createHash("sha256").update(form.get("code_verifier") ?? "").digest("base64url");
  if (!code || code.challenge !== challenge || code.redirect !== form.get("redirect_uri")) return fail("invalid_grant");
  return [200, issue(code.email, code.scope)];
}

const web = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  if (url.pathname === "/authorize") {
    const q = Object.fromEntries(url.searchParams);
    oauth.authorize = q;
    const back = new URL(q.redirect_uri);
    back.searchParams.set("state", q.state);
    if (oauth.deny) back.searchParams.set("error", "access_denied");
    else {
      const code = random();
      oauth.codes.set(code, { challenge: q.code_challenge, redirect: q.redirect_uri, scope: q.scope, email: oauth.email });
      back.searchParams.set("code", code);
    }
    return res.writeHead(302, { Location: back.href }).end();
  }
  let body = "";
  for await (const chunk of req) body += chunk;
  const [status, reply] = token(new URLSearchParams(body));
  res.writeHead(status, { "Content-Type": "application/json" }).end(JSON.stringify(reply));
});

// Seperti Gmail dan Outlook: token dikirim setelah tanda "+", bukan di baris perintah.
function tokenLogin(connection, parsed, _data, callback) {
  const write = (line) => connection.socket.write(`${line}\r\n`);
  let first = true;
  connection.inputHandler = (line) => {
    if (first) {
      first = false;
      const [user, auth] = Buffer.from(String(line).trim(), "base64").toString().split("\x01");
      const email = oauth.access.get(auth?.replace("auth=Bearer ", ""));
      if (email && `user=${email}` === user && accounts.has(email)) {
        connection.inputHandler = false;
        connection.state = "Authenticated";
        connection.username = email;
        return write(`${parsed.tag} OK Selamat datang`);
      }
      return write(`+ ${Buffer.from('{"status":"400","schemes":"Bearer"}').toString("base64")}`);
    }
    connection.inputHandler = false;
    write(`${parsed.tag} NO [AUTHENTICATIONFAILED] Token ditolak`);
  };
  write("+ ");
  callback();
}

const accounts = new Map(); // email -> { server, port, kind }
const smtpLog = [];
const manual = process.argv.includes("--manual");
let nextPort = 14301;

function startImap(email, kind, port, extra = {}) {
  const server = hoodiecrow({
    plugins: KINDS[kind].plugins,
    users: { [email]: { password: PASSWORD } },
    storage: KINDS[kind].storage(),
    ...extra,
  });
  // Meniru server yang menjawab BODYSTRUCTURE dengan susunan yang tidak sah.
  server.fetchHandlers.BODYSTRUCTURE = (connection, message) =>
    message.raw.includes("X-Rusak:")
      ? { type: "ATOM", value: "RUSAK" }
      : fetchHandlers.BODYSTRUCTURE(connection, message);
  // Folder yang terlihat tetapi tidak boleh dibuka.
  const select = server.getCommandHandler("SELECT");
  server.setCommandHandler("SELECT", (connection, parsed, data, callback) => {
    if (server.trouble === "putus") return connection.socket.end();
    if (!parsed.attributes?.[0]?.value?.startsWith("Terlarang")) return select(connection, parsed, data, callback);
    connection.sendStatus(parsed, data, "NO", "Tidak diizinkan", "NOPERM", "SELECT FAILED");
    callback();
  });
  const fetch = server.getCommandHandler("UID FETCH");
  server.setCommandHandler("UID FETCH", (connection, parsed, data, callback) => {
    if (server.trouble !== "tolak") return fetch(connection, parsed, data, callback);
    connection.sendStatus(parsed, data, "NO", "Coba lagi nanti", "UNAVAILABLE", "UID FETCH FAILED");
    callback();
  });
  // Jawabannya dikirim sepotong-sepotong. Tanpa ini Linux menunda tiap perintah 40 md.
  server.server.on("connection", (socket) => socket.setNoDelay(true));
  server.registerCapability("AUTH=XOAUTH2", (c) => c.state === "Not Authenticated");
  server.setCommandHandler("AUTHENTICATE XOAUTH2", tokenLogin);
  return new Promise((resolve, reject) => {
    server.on?.("error", () => {});
    server.server.on("error", reject);
    server.listen(port, "127.0.0.1", () => resolve(server));
  });
}

const listen = (server, port) =>
  new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve(server.server.address().port)));

const smtpOptions = {
  authOptional: false,
  allowInsecureAuth: true,
  size: 60e6,
  logger: false,
  authMethods: ["PLAIN", "LOGIN", "XOAUTH2"],
  onAuth(auth, _session, done) {
    if (auth.method === "XOAUTH2") {
      const valid = oauth.access.get(auth.accessToken) === auth.username;
      return done(null, valid ? { user: auth.username } : { data: { status: "401", schemes: "bearer" } });
    }
    const ok = accounts.has(auth.username) && auth.password === PASSWORD;
    done(ok ? null : new Error("Kredensial salah"), ok ? { user: auth.username } : undefined);
  },
  onRcptTo(address, _session, done) {
    done(address.address.startsWith("tolak@") ? Object.assign(new Error("Penerima tidak ada"), { responseCode: 550 }) : null);
  },
  onData(stream, session, done) {
    const chunks = [];
    stream.on("data", (c) => chunks.push(c));
    stream.on("end", () => {
      const raw = Buffer.concat(chunks).toString("binary");
      const to = session.envelope.rcptTo.map((r) => r.address);
      smtpLog.push({ from: session.envelope.mailFrom.address, to, raw });
      for (const email of to) {
        accounts.get(email)?.server.appendMessage("INBOX", [], new Date(), raw);
      }
      // Meniru sambungan yang putus setelah server menerima email.
      if (to.some((a) => a.startsWith("putus@"))) return session.socketForTest.destroy();
      done();
    });
  },
};
const smtp = new SMTPServer({ ...smtpOptions, disabledCommands: ["STARTTLS"] });
// smtp-server tidak memberi akses socket di onData, jadi simpan saat tersambung.
smtp.server.on("connection", (socket) => (smtp.lastSocket = socket));
smtpOptions.onConnect = undefined;
smtp.onConnect = (session, done) => {
  session.socketForTest = smtp.lastSocket;
  done();
};
// Hanya untuk menguji sertifikat yang ditolak. Tidak memakai SMTPServer karena mode TLS-nya
// membuat Node crash jika klien memutus sambungan sebelum TLS dimulai.
const smtpTls = tls.createServer(getTlsOptions(), (socket) => socket.on("error", () => {}));
smtpTls.on("tlsClientError", () => {});
const smtpStartTls = new SMTPServer({ ...smtpOptions });
for (const s of [smtp, smtpStartTls]) s.on("error", () => {});

const box = (email, path) => accounts.get(email).server.getMailbox(path);
const commands = {
  async account({ email, kind }) {
    const server = await startImap(email, kind, manual ? nextPort++ : 0);
    const port = server.address().port;
    accounts.set(email, { server, port, kind });
    return { port };
  },
  append: ({ email, path = "INBOX", raw, flags = [], date, labels }) => {
    const { server } = accounts.get(email);
    server.appendMessage(path, flags, date ? new Date(date) : new Date(), raw, undefined, labels && { "X-GM-LABELS": labels });
  },
  createFolder: ({ email, path }) => { accounts.get(email).server.createMailbox(path); },
  deleteFolder: ({ email, path }) => { accounts.get(email).server.deleteMailbox(path); },
  bulk: ({ email, count }) => {
    const { server } = accounts.get(email);
    const mailbox = server.getMailbox("INBOX");
    for (let i = 1; i <= count; i++) {
      const raw = `From: Klien ${i} <k${i}@contoh.id>\r\nTo: ${email}\r\nSubject: Massal ${i}\r\nMessage-ID: <massal-${i}@contoh.id>\r\nDate: ${new Date(1.7e12 + i * 6e4).toUTCString()}\r\n\r\nIsi nomor ${i}\r\n`;
      const message = { flags: [], internaldate: new Date(1.7e12 + i * 6e4), raw };
      mailbox.messages.push(message);
      server.processMessage(message, mailbox);
    }
  },
  list: ({ email, path = "INBOX" }) =>
    box(email, path).messages.map((m) => ({ uid: m.uid, flags: m.flags, raw: m.raw })),
  flags: ({ email, path = "INBOX", index, flags }) => {
    const message = box(email, path).messages[index];
    message.flags = flags;
    if ("MODSEQ" in message) message.MODSEQ = ++box(email, path).HIGHESTMODSEQ;
  },
  remove: ({ email, path = "INBOX", index }) => {
    const mailbox = box(email, path);
    mailbox.messages.splice(index, 1);
    if ("HIGHESTMODSEQ" in mailbox) mailbox.HIGHESTMODSEQ++;
  },
  uidvalidity: ({ email, path = "INBOX" }) => {
    box(email, path).uidvalidity += 1000;
  },
  // "putus": sambungan ditutup dengan rapi saat folder dibuka. "tolak": FETCH dijawab NO.
  trouble: ({ email, kind }) => { accounts.get(email).server.trouble = kind; },
  // Memutus semua sambungan dan menolak yang baru, lalu bisa dihidupkan lagi di port yang sama.
  stop: ({ email }) =>
    new Promise((resolve) => {
      const { server } = accounts.get(email);
      server.server.close(() => resolve());
      for (const c of server.connections) c.socket.destroy();
    }),
  start: ({ email }) =>
    new Promise((resolve) => {
      const { server, port } = accounts.get(email);
      server.server.listen(port, "127.0.0.1", () => resolve());
    }),
  smtp: () => smtpLog,
  oauth: ({ command: _, ...settings }) => {
    Object.assign(oauth, settings);
    return { refreshed: oauth.refreshed, authorize: oauth.authorize };
  },
  // Token akses mati sebelum waktunya, dan `all` juga mencabut izinnya.
  revoke: ({ all }) => {
    oauth.access.clear();
    if (all) oauth.refresh.clear();
  },
};

const ready = {
  password: PASSWORD,
  smtp: await listen(smtp, manual ? 14250 : 0),
  smtpTls: await new Promise((r) => smtpTls.listen(manual ? 14650 : 0, "127.0.0.1", () => r(smtpTls.address().port))),
  web: await new Promise((r) => web.listen(manual ? 14080 : 0, "127.0.0.1", () => r(web.address().port))),
  smtpStartTls: await listen(smtpStartTls, manual ? 14870 : 0),
};
// Sertifikat bawaan hoodiecrow dibuat sendiri, jadi harus ditolak aplikasi.
const imapTls = await startImap("tls@contoh.id", "modern", 0, { secureConnection: true });
const imapStartTls = await startImap("tls@contoh.id", "modern", 0, { plugins: ["STARTTLS"] });
ready.imapTls = imapTls.address().port;
ready.imapStartTls = imapStartTls.address().port;

if (manual) {
  const { default: seed } = await import("./seed.mjs");
  await seed(commands);
}
console.log(JSON.stringify(ready));

readline.createInterface({ input: process.stdin }).on("line", async (line) => {
  const { command, ...args } = JSON.parse(line);
  try {
    console.log(JSON.stringify({ ok: (await commands[command](args)) ?? null }));
  } catch (error) {
    console.log(JSON.stringify({ error: String(error?.stack ?? error) }));
  }
}).on("close", () => { if (!manual) process.exit(0); });
