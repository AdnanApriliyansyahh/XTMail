// Tambah, ubah, dan hapus akun (AK-2 sampai AK-7).
import { $, attempt, button, confirm, dialog, h, iconButton, invoke, toast } from "./dom.js";
import { backupBanner } from "./backup.js";
import { flush } from "./compose.js";
import { LANGUAGES, language, tr } from "./i18n.js";
import { icon } from "./icons.js";
import { swap } from "./parts.js";
import { actions, labelOf, state } from "./state.js";

const SECURITY = [["tls", tr("TLS (disarankan)")], ["starttls", "STARTTLS"], ["none", tr("Tanpa enkripsi")]];
const PORTS = { imap: { tls: 993, starttls: 143, none: 143 }, smtp: { tls: 465, starttls: 587, none: 587 } };

function field(label, input, hint) {
  return h("label", { class: "field" }, h("span", {}, label), input, hint && h("small", {}, hint));
}

/** Kolom kata sandi dengan tombol untuk melihat isinya. */
function secretField(label, input, hint) {
  input.id = "account-secret";
  const eye = iconButton("eye", tr("Tampilkan kata sandi"), () => {
    const visible = input.type === "password";
    input.type = visible ? "text" : "password";
    eye.setAttribute("aria-pressed", String(visible));
  }, { class: "quiet", "aria-pressed": "false" });
  return h("div", { class: "field" }, h("label", { for: input.id }, label), h("div", { class: "secret" }, input, eye), hint && h("small", {}, hint));
}

function serverFields(kind, label, server, changed) {
  const host = h("input", { value: server?.host ?? "", spellcheck: "false", autocomplete: "off", required: true, class: "mono" });
  const security = h("select", {}, SECURITY.map(([value, text]) => h("option", { value }, text)));
  security.value = server?.security ?? "tls";
  const port = h("input", { type: "number", min: 1, max: 65535, required: true, value: server?.port ?? PORTS[kind].tls, class: "mono" });
  security.addEventListener("change", () => { port.value = PORTS[kind][security.value]; });
  for (const input of [host, port, security]) input.addEventListener("input", changed);
  return {
    read: () => ({ host: host.value, port: Number(port.value), security: security.value }),
    write: (s) => { host.value = s.host; port.value = s.port; security.value = s.security; },
    element: h("fieldset", {}, h("legend", {}, label),
      h("div", { class: "server" }, field("Server", host), field("Port", port), field(tr("Keamanan"), security))),
  };
}

const result = (label, check) => h("p", { class: `check ${check.ok ? "ok" : "bad"}` }, icon(check.ok ? "check" : "alert"),
  h("span", {}, h("strong", {}, check.ok ? tr`${label}: berhasil` : tr`${label}: gagal`), check.ok ? "" : ` — ${check.message}`));

const PROVIDER = { google: "Google", microsoft: "Outlook" };

/** Login lewat browser. Mengembalikan id akun, atau null jika tidak jadi. */
async function browserLogin(kind, id = null) {
  let finished = false;
  const saved = await dialog(tr`Masuk dengan ${PROVIDER[kind]}`, (close) => {
    const output = h("div", { role: "status" }, h("p", {}, tr("Selesaikan login di browser yang baru terbuka. Kata sandi Anda tidak pernah lewat aplikasi ini.")));
    const again = button(tr("Coba lagi"), () => run(), { class: "primary", hidden: true });
    const run = async () => {
      again.hidden = true;
      finished = false;
      output.replaceChildren(h("p", {}, tr("Selesaikan login di browser yang baru terbuka. Kata sandi Anda tidak pernah lewat aplikasi ini.")));
      try {
        const reply = await invoke("browser_login", { kind, id });
        if (reply.id !== null) { finished = true; return close(reply.id); }
        output.replaceChildren(result("IMAP", reply.report.imap), result("SMTP", reply.report.smtp), h("p", {}, tr("Akun belum disimpan.")));
      } catch (error) {
        output.replaceChildren(h("p", { class: "bad" }, String(error)));
      }
      finished = true;
      again.hidden = false;
    };
    run();
    return [output, h("div", { class: "actions" }, button(tr("Batal"), () => close(null), { autofocus: true }), again)];
  });
  if (!finished) await attempt(() => invoke("cancel_browser_login"));
  if (saved) toast(id ? tr("Login ulang berhasil.") : tr("Akun tersimpan. Email sedang diunduh."));
  return saved ?? null;
}

const APP_PASSWORD = {
  google: {
    name: "Gmail", example: tr("nama@gmail.com"), url: "https://myaccount.google.com/apppasswords", open: tr("Buka halaman Sandi Aplikasi Google"),
    steps: [tr("Aktifkan Verifikasi 2 Langkah di Akun Google Anda."), tr("Buka halaman Sandi Aplikasi, buat satu untuk aplikasi ini, lalu salin."), tr("Tempel di kolom Sandi aplikasi di bawah.")],
  },
  yahoo: {
    name: "Yahoo", example: tr("nama@yahoo.com"), url: "https://login.yahoo.com/account/security", open: tr("Buka Keamanan Akun Yahoo"),
    steps: [tr("Buka Keamanan Akun Yahoo dan masuk."), tr("Pilih buat sandi aplikasi, beri nama, lalu salin."), tr("Tempel di kolom Sandi aplikasi di bawah.")],
  },
};

/** Gmail dan Yahoo dengan sandi aplikasi. Servernya sudah terisi. */
async function addWithAppPassword(kind) {
  const guide = APP_PASSWORD[kind];
  const servers = await attempt(() => invoke("suggest_account", { email: guide.example }));
  return servers ? editAccount(null, null, { ...guide, ...servers }) : null;
}

function outlookNotReady() {
  return dialog(tr("Outlook belum bisa dipakai"), (close) => [
    h("p", {}, tr("Microsoft mewajibkan login lewat browser untuk Outlook, Hotmail, dan Microsoft 365. Kata sandi biasa maupun sandi aplikasi ditolak servernya.")),
    h("p", {}, tr("Login itu sudah tersedia di aplikasi ini, tetapi aplikasinya belum didaftarkan ke Microsoft. Pembuat aplikasi perlu mengisi Client ID Microsoft lebih dulu.")),
    h("div", { class: "actions" }, button(tr("Tutup"), () => close(), { class: "primary", autofocus: true })),
  ]);
}

/** Memilih penyedia, lalu menambah akunnya. Mengembalikan id akun, atau null. */
export function addAccount() {
  return dialog(tr("Hubungkan Akun Email"), (close) => {
    const finish = (id) => { if (id) close(id); };
    const ready = (kind) => state.providers.includes(kind);
    const choice = (name, hint, run, mark = name[0]) => h("button", { type: "button", class: "choice", onclick: async () => finish(await run()) },
      h("span", { class: "choice-mark", "aria-hidden": "true" }, mark), h("strong", {}, name), h("small", {}, hint));
    return [
      h("p", {}, tr("Pilih penyedia email Anda.")),
      h("div", { class: "choices" },
        choice("Gmail", ready("google") ? tr("Masuk lewat browser") : tr("Dengan sandi aplikasi Google"), () => (ready("google") ? browserLogin("google") : addWithAppPassword("google"))),
        choice("Outlook", ready("microsoft") ? tr("Masuk lewat browser") : tr("Belum tersedia"), () => (ready("microsoft") ? browserLogin("microsoft") : outlookNotReady())),
        choice("Yahoo", tr("Dengan sandi aplikasi Yahoo"), () => addWithAppPassword("yahoo")),
        choice(tr("Email lain"), tr("Domain sendiri atau server IMAP/SMTP"), () => editAccount(), icon("mail"))),
      h("div", { class: "actions" },
        ready("google") && button(tr("Gmail dengan sandi aplikasi"), async () => finish(await addWithAppPassword("google")), { class: "quiet" }),
        state.accounts.length === 0 && LANGUAGES.filter(([code]) => code !== language).map(([code, name]) => button(name, () => attempt(() => actions.switchLanguage(code)), { class: "quiet", lang: code })),
        state.accounts.length === 0 && button(tr("Pulihkan dari backup…"), actions.restoreBackup, { class: "quiet" }),
        h("span", { class: "grow" }), button(tr("Batal"), () => close(null))),
    ];
  }, { class: "wide providers" });
}

/** Login ulang dengan cara yang sesuai jenis akunnya. */
const loginAgain = (account) => (account.auth === "password"
  ? editAccount(account, account.lastError?.includes("backup") ? account.lastError : tr("Server menolak login akun ini. Masukkan kata sandi yang baru."))
  : browserLogin(account.auth, account.id));

/** Menghapus akun setelah konfirmasi (AK-5). Mengembalikan true jika terhapus. */
export async function removeAccount(account) {
  // Draf kampanye berpindah ke akun lain, atau ikut terhapus jika ini akun terakhir.
  const campaigns = await attempt(() => invoke("campaigns"));
  if (!campaigns) return false;
  const drafts = campaigns.filter((c) => c.accountId === account.id && c.status === "draft").length;
  const other = state.accounts.filter((a) => a.id !== account.id).sort((a, b) => a.id - b.id)[0];
  const sure = await confirm(tr("Hapus akun ini?"), [
    h("p", {}, h("strong", { class: "mono" }, account.email), tr(" akan dikeluarkan dari aplikasi ini.")),
    tr("Email, draf, email yang belum terkirim, dan data loginnya dihapus dari komputer ini dan tidak bisa dikembalikan."),
    drafts > 0 && (other ? tr`${drafts} draf kampanye dipindah ke ${other.email}.` : tr`${drafts} draf kampanye ikut dihapus, karena tidak ada akun lain.`),
    tr("Email di server, kontak, dan laporan kampanye tetap ada."),
  ].filter(Boolean), tr("Hapus akun"), { danger: true });
  if (!sure) return false;
  try {
    await flush(); // draf yang baru dipindah ke akun lain tidak boleh ikut terhapus
    await invoke("delete_account", { id: account.id });
  } catch (error) {
    // Toast tertutup oleh dialog yang masih terbuka, jadi alasannya ditulis di dialog sendiri.
    await dialog(tr("Akun belum dihapus"), (close) => [h("p", {}, String(error)),
      h("div", { class: "actions" }, button(tr("Tutup"), () => close(), { class: "primary", autofocus: true }))]);
    return false;
  }
  await actions.accountDeleted(account.id);
  return true;
}

const LABEL_HINT = tr("Tampil di menu akun sebagai pengganti alamat, misalnya \"Sales\". Penerima tidak melihatnya.");
const labelInput = (account) => h("input", { value: account?.label ?? "", maxlength: 40, autocomplete: "off", placeholder: tr("Boleh kosong") });

/** Akun yang login lewat browser: servernya sudah pasti, jadi hanya nama dan tanda tangan. */
function editBrowserAccount(account) {
  return dialog(tr("Ubah akun"), (close) => {
    const name = h("input", { value: account.name, autocomplete: "off", autofocus: true });
    const label = labelInput(account);
    const signature = h("textarea", { rows: 3 });
    signature.value = account.signature;
    const save = () => attempt(async () => {
      await invoke("rename_account", { id: account.id, name: name.value, signature: signature.value, label: label.value });
      toast(tr("Perubahan tersimpan."));
      close(account.id);
    });
    return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); save(); } },
      h("p", {}, h("span", { class: "mono" }, account.email), tr` masuk lewat ${PROVIDER[account.auth]}.`),
      h("div", { class: "pair" }, field(tr("Nama pengirim"), name), field(tr("Nama singkat"), label, LABEL_HINT)), field(tr("Tanda tangan"), signature),
      h("div", { class: "actions" },
        button(tr("Hapus akun"), async () => { if (await removeAccount(account)) close(null); }, { class: "danger-quiet" }),
        h("span", { class: "grow" }), button(tr("Batal"), () => close(null)),
        button(tr("Login ulang"), async () => { if (await browserLogin(account.auth, account.id)) close(account.id); }),
        h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
  }, { class: "wide" });
}

/** Formulir akun. `account` kosong berarti akun baru. `preset` berisi penyedia yang servernya sudah pasti. */
export function editAccount(account, reason, preset) {
  if (account && account.auth !== "password") return editBrowserAccount(account);
  return dialog(account ? tr("Ubah akun") : preset ? tr`Tambah akun ${preset.name}` : tr("Tambah akun email lain"), (close) => {
    let touched = Boolean(account || preset); // pengaturan server yang sudah diubah pengguna tidak ditimpa
    const name = h("input", { value: account?.name ?? "", autocomplete: "off" });
    const email = h("input", { type: "email", value: account?.email ?? "", required: true, spellcheck: "false", autocomplete: "off", class: "mono", autofocus: !account, placeholder: preset?.example });
    const password = h("input", { type: "password", autocomplete: "off", required: !account, autofocus: Boolean(account) });
    const username = h("input", { value: account && account.username !== account.email ? account.username : "", spellcheck: "false", autocomplete: "off", class: "mono", placeholder: tr("Sama dengan alamat email") });
    const label = labelInput(account);
    const signature = h("textarea", { rows: 3 });
    signature.value = account?.signature ?? "";
    const note = h("p", { class: "note", hidden: true });
    const warning = h("p", { class: "warning", role: "alert", hidden: true },
      tr("Tanpa enkripsi, kata sandi dan isi email bisa dibaca orang lain di jaringan. Pakai hanya jika server Anda memang tidak mendukung TLS."));
    const output = h("div", { class: "results", role: "status" });
    const changed = () => { touched = true; check(); };
    const imap = serverFields("imap", tr("Server masuk (IMAP)"), account?.imap ?? preset?.imap, changed);
    const smtp = serverFields("smtp", tr("Server keluar (SMTP)"), account?.smtp ?? preset?.smtp, changed);
    const check = () => { warning.hidden = ![imap, smtp].some((s) => s.read().security === "none"); };
    check();

    const suggest = async () => {
      if (preset) return;
      const found = await invoke("suggest_account", { email: email.value });
      const text = state.providers.includes(found?.oauth) ? tr`Untuk alamat ini, kembali dan pilih "${found.oauth === "google" ? "Gmail" : "Outlook"}" supaya bisa masuk lewat browser.` : found?.note;
      note.hidden = !text;
      note.textContent = text ?? "";
      if (found && !touched) { imap.write(found.imap); smtp.write(found.smtp); }
    };
    email.addEventListener("input", () => attempt(suggest));

    const input = () => ({
      name: name.value, email: email.value, username: username.value, password: password.value || null,
      imap: imap.read(), smtp: smtp.read(), signature: signature.value, label: label.value,
    });
    const test = button(tr("Tes Koneksi"), () => run(false));
    const save = h("button", { type: "submit", class: "primary" }, tr("Simpan Akun"));
    const run = async (saving) => {
      if (!form.reportValidity()) return;
      if (saving && !warning.hidden && !(await confirm(tr("Simpan tanpa enkripsi?"), warning.textContent, tr("Tetap simpan"), { danger: true }))) return;
      test.disabled = save.disabled = true;
      output.replaceChildren(h("p", {}, tr("Mencoba login ke kedua server…")));
      try {
        const args = { id: account?.id ?? null, input: input() };
        const reply = await invoke(saving ? "save_account" : "test_account", args);
        const report = saving ? reply.report : reply;
        output.replaceChildren(result("IMAP", report.imap), result("SMTP", report.smtp));
        if (saving && reply.id !== null) { toast(tr("Akun tersimpan. Email sedang diunduh.")); close(reply.id); }
        else if (saving) output.append(h("p", {}, tr("Akun belum disimpan.")));
      } catch (error) {
        output.replaceChildren(h("p", { class: "bad" }, String(error)));
      } finally {
        test.disabled = save.disabled = false;
      }
    };
    const remove = async () => { if (await removeAccount(account)) close(null); };
    const servers = h("div", { class: "servers" }, imap.element, smtp.element);
    const form = h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); run(true); } },
      reason && h("p", { class: "warning" }, reason),
      preset && h("div", { class: "guide" },
        h("p", {}, tr`${preset.name} tidak menerima kata sandi biasa dari aplikasi email. Buat sandi aplikasi dulu:`),
        h("ol", {}, preset.steps.map((step) => h("li", {}, step))),
        button(preset.open, () => attempt(() => invoke("open_link", { url: preset.url })))),
      h("div", { class: "pair" }, field(tr("Alamat email"), email),
        secretField(preset ? tr("Sandi aplikasi") : tr("Kata sandi"), password, account && !reason ? tr("Kosongkan jika tidak berubah.") : null)),
      note,
      h("div", { class: "pair" }, field(tr("Nama pengirim"), name), field(tr("Nama pengguna"), username)),
      preset ? h("details", {}, h("summary", {}, tr("Pengaturan server")), servers) : servers,
      warning,
      h("div", { class: "pair" }, field(tr("Tanda tangan"), signature), field(tr("Nama singkat"), label, LABEL_HINT)),
      output,
      h("div", { class: "actions" },
        account && button(tr("Hapus akun"), remove, { class: "danger-quiet" }),
        h("span", { class: "grow" }), button(tr("Batal"), () => close(null)), test, save));
    return form;
  }, { class: "wide" });
}

const STATE = { new: tr("Belum tersinkron"), offline: tr("Tidak tersambung"), auth: tr("Perlu login ulang") };

export function renderAccounts() {
  const total = Object.values(state.counts.inbox).reduce((a, b) => a + b, 0);
  const item = (id, label, unread, dot, account) => {
    const status = account && STATE[account.state];
    return h("li", { class: "account-item" },
      h("button", { type: "button", "aria-current": state.account === id ? "true" : null, title: [label, account?.label && account.email, status].filter(Boolean).join(" · "), "data-key": `a${id}`, onclick: () => { $("account-menu").hidePopover(); actions.selectAccount(id); } },
        dot, h("span", { class: "label" }, label),
        status && h("span", { class: `mark ${account.state}` }, account.state === "auth" ? tr("Login ulang") : account.state === "offline" ? "Offline" : tr("Baru")),
        unread > 0 && h("span", { class: "count" }, unread)),
      account && iconButton("more", tr`Ubah atau hapus akun ${account.email}`, () => editAccount(account), { class: "quiet manage", "data-key": `m${id}` }));
  };
  const chosen = state.accounts.find((a) => a.id === state.account) ?? (state.accounts.length === 1 ? state.accounts[0] : null);
  $("account-button").querySelector(".label").textContent = chosen ? chosen.email : state.accounts.length ? tr("Semua akun") : tr("Belum ada akun");
  $("account-button").classList.toggle("trouble", state.accounts.some((a) => a.state === "auth"));
  swap($("accounts"),
    state.accounts.length > 1 && item(null, tr("Semua akun"), total, h("span", { class: "dot all" })),
    state.accounts.map((a) => item(a.id, labelOf(a), state.counts.inbox[a.id] ?? 0, h("span", { class: `dot c${a.color}` }), a)));
}

export function renderBanners() {
  const shown = state.accounts.filter((a) => state.account === null || a.id === state.account);
  $("banners").replaceChildren(...shown.filter((a) => a.state === "auth" || a.state === "offline").map((a) =>
    h("div", { class: `banner ${a.state}`, role: "status" },
      h("p", {}, h("strong", {}, a.email), ` — ${a.lastError ?? STATE[a.state]}`),
      a.state === "auth"
        ? button(tr("Login ulang"), () => loginAgain(a))
        : button(tr("Coba lagi"), () => attempt(() => invoke("sync_now"))))),
    backupBanner(actions.openBackup));
}
