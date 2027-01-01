// Layar Pengaturan. Setiap perubahan langsung disimpan.
import { editAccount, removeAccount } from "./accounts.js";
import { backupSection } from "./backup.js";
import { attempt, avatar, button, h, invoke, toast } from "./dom.js";
import { LANGUAGES, language, tr } from "./i18n.js";
import { icon } from "./icons.js";
import { lockSection } from "./lock.js";
import { swap } from "./parts.js";
import { actions, state } from "./state.js";

const THEMES = [["system", tr("Ikuti sistem")], ["light", tr("Terang")], ["dark", tr("Gelap")]];
const UNDO = [5, 10, 20, 30];
const DONATE = "https://saweria.co/XTrovert";
const CONNECTION = { new: tr("Belum tersinkron"), offline: tr("Tidak tersambung"), auth: tr("Perlu login ulang") };

let ui = null; // { root, settings, theme, accounts, backup }
const shown = () => ui?.root.contains(ui.accounts) && state.view === "settings";

export async function open(root) {
  root.className = "view settings-page";
  const all = await attempt(() => invoke("settings"));
  if (!all || state.view !== "settings") return;
  const { autostart, version, ...settings } = all;
  const tell = (text, bad = false) => text && toast(text, null, bad ? 8 : 5);
  const run = async (command, args) => {
    try { await invoke(command, args); return true; } catch (error) { tell(String(error), true); return false; }
  };

  /** Jika gagal disimpan, pilihan di layar dikembalikan ke nilai yang masih berlaku. */
  const save = async (name, value, restore) => {
    const next = { ...settings, [name]: value };
    if (await run("save_settings", { settings: next })) settings[name] = value;
    else restore();
  };
  const text = (label, hint) => h("span", { class: "who" }, h("strong", {}, label), hint && h("small", {}, hint));
  const choice = (label, name, options, hint) => {
    const input = h("select", { onchange: () => {
      const value = typeof settings[name] === "number" ? Number(input.value) : input.value;
      save(name, value, () => { input.value = settings[name]; });
    } }, options.map(([value, label]) => h("option", { value }, label)));
    input.value = settings[name];
    return { input, element: h("label", { class: "glass setting" }, text(label, hint), input) };
  };
  const languages = () => {
    const input = h("select", { onchange: () => actions.switchLanguage(input.value).catch((error) => { input.value = language; tell(String(error), true); }) },
      LANGUAGES.map(([code, name]) => h("option", { value: code, lang: code }, name)));
    input.value = language;
    return h("label", { class: "glass setting" }, text(tr("Bahasa (Language)"), tr("Catatan kaki kampanye dan kutipan balasan juga memakai bahasa ini.")), input);
  };
  const toggle = (label, hint, checked, change) => {
    const input = h("input", { type: "checkbox", class: "box", onchange: () => change(input) });
    input.checked = checked;
    return { input, element: h("label", { class: "glass setting" }, text(label, hint), input) };
  };
  const option = (label, name, hint, after) => toggle(label, hint, settings[name], async (input) => {
    await save(name, input.checked, () => { input.checked = settings[name]; });
    after?.();
  });

  const content = option(tr("Tampilkan pengirim dan subjek"), "notifyContent", tr("Matikan jika layar Anda sering dilihat orang lain."));
  const test = button(tr("Coba notifikasi"), async () => {
    if (await run("test_notification")) toast(tr("Notifikasi dikirim. Jika tidak muncul, periksa pengaturan notifikasi di komputer Anda dan mode Jangan Ganggu."), null, 10);
  }, { class: "soft" });
  const follow = () => { content.input.disabled = !settings.notify; };
  const notify = option(tr("Beri tahu saat ada email baru"), "notify", null, follow);
  follow();
  const startup = toggle(tr("Buka otomatis saat komputer dinyalakan"), tr("Aplikasi mulai di system tray tanpa membuka jendela."), autostart, async (input) => {
    const enabled = input.checked;
    if (!(await run("set_autostart", { enabled }))) input.checked = !enabled;
  });
  const theme = choice(tr("Tema"), "theme", THEMES);
  const section = (title, ...rows) => h("section", { class: "setting-group", "aria-label": title }, h("h2", { class: "group-name" }, title), rows);

  ui = { root, settings, theme, accounts: h("section", { class: "glass identity", "aria-label": tr("Akun email") }), backup: backupSection(tell) };
  root.replaceChildren(h("div", { class: "column" },
    ui.accounts,
    ui.backup,
    section(tr("Keamanan"), h("div", { class: "glass" }, lockSection(tell, actions.pinChanged, actions.lock))),
    section(tr("Tampilan"), theme.element, languages()),
    section(tr("Notifikasi"), notify.element, content.element, h("div", { class: "glass setting" }, text(tr("Coba notifikasi"), tr("Mengirim satu contoh untuk memastikan notifikasinya tampil.")), test)),
    section(tr("Mengirim"), choice(tr("Waktu untuk mengurungkan kirim"), "undoSeconds", UNDO.map((n) => [n, tr`${n} detik`])).element),
    section(tr("Saat aplikasi ditutup"),
      option(tr("Tetap berjalan di system tray"), "tray", tr("Email tetap diterima dan dikirim. Untuk benar-benar menutup, klik kanan ikon di dekat jam lalu pilih Keluar.")).element,
      startup.element),
    h("section", { class: "glass donate", "aria-label": tr("Dukung pengembang") }, h("span", { class: "donate-mark" }, icon("heart")),
      h("span", { class: "who" }, h("h2", {}, tr("Dukung pengembang")), h("p", {}, tr("XTMail gratis. Jika aplikasi ini membantu Anda, donasi membuatnya terus dikembangkan.")), h("small", { class: "mono" }, DONATE.replace("https://", ""))),
      button([icon("heart"), tr("Donasi lewat Saweria")], () => run("open_link", { url: DONATE }), { class: "primary", title: tr("Membuka Saweria di browser") })),
    h("p", { class: "version" }, `XTMail ${version} · XTrovert Dev`)));
  accountsChanged();
}

/** Kartu akun paling atas: semua akun dengan keadaan sambungannya. */
export function accountsChanged() {
  if (!shown()) return;
  const row = (a) => h("div", { class: "identity-row" }, avatar(a.name || a.email, { class: "square" }),
    h("span", { class: "who" }, h("strong", {}, a.label || a.name || a.email),
      h("small", { class: "mono" }, `${a.email} · ${CONNECTION[a.state] ?? tr("IMAP/SMTP tersambung")}`)),
    h("span", { class: "setting-actions" },
      button(tr("Ubah"), () => editAccount(a), { class: "soft", "data-key": `e${a.id}`, "aria-label": tr`Ubah akun ${a.email}` }),
      button(tr("Hapus"), async () => {
        if (!(await removeAccount(a))) return;
        toast(tr`Akun ${a.email} sudah dihapus dari komputer ini.`);
        ui.accounts.querySelector("button")?.focus();
      }, { class: "danger-quiet", "data-key": `d${a.id}`, "aria-label": tr`Hapus akun ${a.email}` })));
  swap(ui.accounts, state.accounts.map(row),
    h("div", { class: "identity-row" }, h("span", { class: "who" }, !state.accounts.length && tr("Belum ada akun")), button([icon("plus"), tr("Tambah akun")], actions.addAccount, { class: state.accounts.length ? "soft" : "primary", "data-key": "add" })));
}

/** Tema diganti dari bilah atas. */
export function themeChanged(theme) {
  if (!shown()) return;
  ui.settings.theme = ui.theme.input.value = theme;
}

export function backupChanged() {
  if (shown()) ui.backup.redraw();
}

/** Menggulir ke satu bagian dan memfokuskan tombolnya. */
export function reveal(part) {
  const at = document.getElementById(part);
  at?.scrollIntoView({ block: "center" });
  (at?.querySelector(".primary") ?? at?.querySelector("button"))?.focus({ preventScroll: true });
}

export const refresh = () => {};
