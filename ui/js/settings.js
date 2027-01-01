// Pengaturan umum. Setiap perubahan langsung disimpan.
import { editAccount, removeAccount } from "./accounts.js";
import { backupSection } from "./backup.js";
import { attempt, button, dialog, h, invoke } from "./dom.js";
import { lockSection } from "./lock.js";
import { actions, state } from "./state.js";

const THEMES = [["system", "Ikuti Windows"], ["light", "Terang"], ["dark", "Gelap"]];
const UNDO = [5, 10, 20, 30];

/** `part` adalah id bagian yang langsung ditampilkan. */
export async function openSettings(part) {
  if (document.querySelector("dialog[open]")) return;
  const all = await attempt(() => invoke("settings"));
  if (!all) return;
  const { autostart, version, ...settings } = all;

  // Toast tertutup oleh dialog, jadi hasilnya ditulis di dalam dialog.
  const status = h("p", { role: "status" });
  const tell = (text, bad = false) => { status.textContent = text; status.className = bad ? "bad" : "note"; status.hidden = !text; };
  tell("");
  const run = async (command, args) => {
    try { await invoke(command, args); tell(""); return true; } catch (error) { tell(String(error), true); return false; }
  };

  /** Jika gagal disimpan, pilihan di layar dikembalikan ke nilai yang masih berlaku. */
  const save = async (name, value, restore) => {
    const next = { ...settings, [name]: value };
    if (await run("save_settings", { settings: next })) settings[name] = value;
    else restore();
  };
  const choice = (label, name, options, hint) => {
    const input = h("select", { onchange: () => {
      const value = typeof settings[name] === "number" ? Number(input.value) : input.value;
      save(name, value, () => { input.value = settings[name]; });
    } }, options.map(([value, text]) => h("option", { value }, text)));
    input.value = settings[name];
    return h("label", { class: "setting" }, h("span", {}, label, hint && h("small", {}, hint)), input);
  };
  const toggle = (label, hint, checked, change) => {
    const input = h("input", { type: "checkbox", onchange: () => change(input) });
    input.checked = checked;
    return { input, element: h("label", { class: "setting" }, h("span", {}, label, hint && h("small", {}, hint)), input) };
  };
  const option = (label, name, hint, after) => toggle(label, hint, settings[name], async (input) => {
    await save(name, input.checked, () => { input.checked = settings[name]; });
    after?.();
  });

  const content = option("Tampilkan pengirim dan subjek", "notifyContent", "Matikan jika layar Anda sering dilihat orang lain.");
  const test = button("Coba notifikasi", async () => {
    if (await run("test_notification")) tell("Notifikasi dikirim. Jika tidak muncul, periksa Pengaturan Windows > Sistem > Notifikasi, dan mode Jangan Ganggu.");
  });
  const follow = () => { content.input.disabled = !settings.notify; };
  const notify = option("Beri tahu saat ada email baru", "notify", null, follow);
  follow();
  const startup = toggle("Buka otomatis saat komputer dinyalakan", "Aplikasi mulai di system tray tanpa membuka jendela.", autostart, async (input) => {
    const enabled = input.checked;
    if (!(await run("set_autostart", { enabled }))) input.checked = !enabled;
  });
  const section = (title, ...rows) => h("fieldset", { class: "settings" }, h("legend", {}, title), rows);

  const accounts = h("div", { class: "setting-list" });
  const drawAccounts = (close) => accounts.replaceChildren(
    ...state.accounts.map((a) => h("div", { class: "setting" },
      h("span", { class: "who" }, h("span", { class: "mono" }, a.email), a.label && h("small", {}, a.label)),
      h("span", { class: "setting-actions" },
        button("Ubah", () => { close(); editAccount(a); }, { "aria-label": `Ubah akun ${a.email}` }),
        button("Hapus", async () => {
          if (!(await removeAccount(a))) return;
          drawAccounts(close);
          tell(`Akun ${a.email} sudah dihapus dari komputer ini.`);
          accounts.querySelector("button").focus();
        }, { class: "danger-quiet", "aria-label": `Hapus akun ${a.email}` })))),
    h("div", { class: "actions" }, button("Tambah akun", () => { close(); actions.addAccount(); })));

  const backup = backupSection(tell);
  if (part) requestAnimationFrame(() => { const at = document.getElementById(part); at?.closest("fieldset").scrollIntoView({ block: "center" }); (at?.querySelector(".primary") ?? at?.querySelector("button"))?.focus({ preventScroll: true }); });

  await dialog("Pengaturan", (close) => (drawAccounts(close), [
    section("Akun email", accounts),
    section("Keamanan", lockSection(tell, actions.pinChanged, () => { close(); actions.lock(); })),
    section("Backup", backup),
    section("Tampilan", choice("Tema", "theme", THEMES)),
    section("Notifikasi", notify.element, content.element, h("div", { class: "actions" }, test)),
    section("Mengirim", choice("Waktu untuk mengurungkan kirim", "undoSeconds", UNDO.map((n) => [n, `${n} detik`]))),
    section("Saat aplikasi ditutup",
      option("Tetap berjalan di system tray", "tray", "Email tetap diterima dan dikirim. Untuk benar-benar menutup, klik kanan ikon di dekat jam lalu pilih Keluar.").element,
      startup.element),
    status,
    h("div", { class: "actions" }, h("span", { class: "grow version" }, `XTMail ${version} · XTrovert Dev`), button("Tutup", () => close(), { class: "primary" })),
  ]), { class: "wide" });
}
