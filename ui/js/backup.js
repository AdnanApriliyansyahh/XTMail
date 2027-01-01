// Backup terenkripsi dan pemulihannya (BK-1 sampai BK-4).
import { attempt, button, confirm, dialog, h, invoke, shortDate, size, toast } from "./dom.js";
import { flush } from "./compose.js";
import { icon } from "./icons.js";
import { dateTime, field, num } from "./parts.js";
import { state } from "./state.js";

const MIN = 10;

export async function loadBackup() {
  state.backup = await invoke("backup_status");
}

const isToday = (seconds) => new Date(seconds * 1000).toDateString() === new Date().toDateString();
const when = (seconds) => (isToday(seconds) ? `hari ini ${shortDate(seconds)}` : dateTime(seconds));

/** Kalimat untuk baris status dan peringatan. */
export function backupText() {
  const b = state.backup;
  if (!b?.folder) return "Backup belum diatur";
  return b.lastAt ? `Backup terakhir ${when(b.lastAt)}` : "Belum pernah backup";
}

/** Peringatan di atas daftar email (BK-3). Kosong jika tidak ada masalah. */
export function backupBanner(open) {
  const b = state.backup;
  if (!b?.overdue) return "";
  return h("div", { class: "banner backup", role: "status" },
    h("p", {}, h("strong", {}, "Backup sudah lebih dari 7 hari"), ` — ${b.error ?? `${backupText()}.`}`), button("Periksa", open));
}

/** Kolom password dengan pilihan untuk melihat isinya. */
function passwords(...labels) {
  const inputs = labels.map(([, hint, props]) => h("input", { type: "password", autocomplete: "off", spellcheck: "false", required: true, ...props }));
  const show = h("input", { type: "checkbox", onchange: () => inputs.forEach((i) => { i.type = show.checked ? "text" : "password"; }) });
  return { inputs, element: [labels.map(([label, hint], i) => field(label, inputs[i], hint)), h("label", { class: "tick" }, show, "Tampilkan password")] };
}

/** Mengatur backup pertama kali, atau mengganti password pemulihannya. */
function askPassword(folder) {
  return dialog(folder ? "Atur backup otomatis" : "Ganti password pemulihan", (close) => {
    const { inputs: [first, second], element } = passwords(
      ["Password pemulihan", `Minimal ${MIN} karakter. Beberapa kata acak lebih mudah diingat dan lebih aman.`, { minlength: MIN, autofocus: true }],
      ["Ulangi password"]);
    const kept = h("input", { type: "checkbox", required: true });
    const output = h("p", { class: "bad", role: "alert", hidden: true });
    const submit = h("button", { type: "submit", class: "primary" }, folder ? "Aktifkan backup" : "Ganti password");
    const matches = () => second.setCustomValidity(first.value === second.value ? "" : "Kedua password belum sama.");
    first.addEventListener("input", matches);
    second.addEventListener("input", matches);
    const save = async () => {
      submit.disabled = true;
      try { await invoke("save_backup", { password: first.value }); close(true); }
      catch (error) { output.textContent = String(error); output.hidden = false; submit.disabled = false; }
    };
    return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); save(); } },
      folder && h("p", {}, "Backup dibuat sekali sehari ke ", h("strong", { class: "path" }, folder), " selama aplikasi terbuka."),
      !folder && h("p", {}, "Backup yang sudah ada tetap memakai password lama."),
      element,
      h("p", { class: "warning" }, "Jika password ini lupa, backup tidak bisa dibuka oleh siapa pun, termasuk pembuat aplikasi. Tidak ada cara mengatur ulang."),
      h("label", { class: "tick" }, kept, "Saya sudah mencatat password ini di tempat yang aman, bukan hanya di komputer ini."),
      output,
      h("div", { class: "actions" }, button("Batal", () => close(false)), submit));
  });
}

/** Bagian "Backup" di Pengaturan. `tell` menulis hasil di dalam dialog itu. */
export function backupSection(tell) {
  const box = h("div", { class: "setting-list", id: "backup-settings" });
  const update = async () => { await loadBackup(); draw(); };
  const run = async (task) => {
    try { await task(); } catch (error) { tell(String(error), true); }
    await update().catch(() => {});
  };
  const backUp = () => run(async () => {
    draw("Membuat backup…");
    tell("");
    await invoke("backup_now");
    tell("Backup selesai dan sudah diperiksa.");
  });
  const start = () => run(async () => {
    const folder = await invoke("pick_backup_folder");
    if (folder && (await askPassword(folder))) await backUp();
  });
  const move = () => run(async () => {
    if (!(await invoke("pick_backup_folder"))) return;
    await invoke("save_backup", { password: null });
    await backUp();
  });
  const password = () => run(async () => { if (await askPassword()) await backUp(); });
  const off = () => run(async () => {
    if (!(await confirm("Matikan backup otomatis?", "File backup yang sudah ada tidak dihapus. Jika laptop rusak atau hilang, data setelah backup terakhir tidak bisa dikembalikan.", "Matikan", { danger: true }))) return;
    await invoke("turn_off_backup");
    tell("Backup otomatis dimatikan.");
  });
  const restore = button("Pulihkan dari backup…", restoreBackup);

  const draw = (busy) => {
    const b = state.backup;
    const row = (label, hint, ...buttons) => h("div", { class: "setting" }, h("span", { class: "who" }, label, hint && h("small", {}, hint)), h("span", { class: "setting-actions" }, buttons));
    box.replaceChildren(...(b.folder ? [
      row([icon(b.error || b.overdue ? "alert" : "check"), ` ${busy ?? backupText()}`], b.error ?? (b.lastAt ? `${size(b.lastSize)} · ${b.keep} backup terakhir disimpan` : null),
        button("Backup sekarang", backUp, { disabled: Boolean(busy) })),
      row("Folder", h("span", { class: "path" }, b.folder), button("Ganti folder", move, { disabled: Boolean(busy) })),
      row("Password pemulihan", "Jika lupa, backup tidak bisa dibuka.", button("Ganti password", password, { disabled: Boolean(busy) })),
      h("div", { class: "actions" }, button("Matikan backup", off, { class: "danger-quiet", disabled: Boolean(busy) }), h("span", { class: "grow" }), restore),
    ] : [
      h("p", { class: "hint" }, "Kontak, kampanye, template, draf, dan email disalin sekali sehari ke folder pilihan Anda, terkunci dengan password. Pilih flashdisk, drive lain, atau folder yang tersinkron seperti OneDrive, supaya selamat jika laptop rusak atau hilang."),
      h("div", { class: "actions" }, restore, h("span", { class: "grow" }), button("Atur backup", start, { class: "primary" })),
    ]));
    box.classList.toggle("problem", Boolean(b.folder && (b.error || b.overdue)));
  };
  draw();
  return box;
}

/** Memilih file, mencocokkan password, menunjukkan isinya, lalu mengganti data aplikasi. */
export async function restoreBackup() {
  const file = await attempt(() => invoke("pick_backup_file"));
  if (!file) return;
  const done = await dialog("Pulihkan dari backup", (close) => {
    const { inputs: [password], element } = passwords(["Password pemulihan", null, { autofocus: true }]);
    const output = h("div", { role: "status" });
    const cancel = button("Batal", () => close(false));
    const submit = h("button", { type: "submit", class: "primary" }, "Buka backup");
    const entry = h("div", {}, element);
    let info = null;
    const busy = (text) => {
      cancel.disabled = submit.disabled = Boolean(text);
      if (text) output.replaceChildren(h("p", {}, text));
    };
    const fail = (error) => { busy(""); output.replaceChildren(h("p", { class: "bad" }, String(error))); };
    const check = async () => {
      busy("Memeriksa file backup…");
      try { info = await invoke("check_backup", { password: password.value }); } catch (error) { fail(error); return password.select(); }
      password.value = "";
      entry.hidden = password.disabled = true;
      output.replaceChildren(
        h("dl", { class: "facts" }, [
          ["Dibuat", dateTime(info.at)], ["Akun", info.accounts.join(", ") || "Tidak ada"],
          ["Kontak", num(info.contacts)], ["Kampanye", num(info.campaigns)], ["Email", num(info.messages)],
        ].map(([name, value]) => [h("dt", {}, name), h("dd", {}, value)])),
        h("p", { class: "warning" }, "Data di aplikasi ini diganti dengan isi backup. Data yang sekarang disimpan di file terpisah, dan daftar berhenti langganan digabung."),
        h("p", {}, "Akun email mungkin perlu login ulang. Kampanye yang belum selesai dijeda, dan tidak ada email yang terkirim sendiri."));
      busy("");
      submit.textContent = "Pulihkan";
    };
    const restore = async () => {
      try { await flush(); } catch { /* data lama tetap tersimpan di file terpisah */ }
      busy("Memulihkan data. Jangan tutup aplikasi…");
      try { await invoke("restore_backup"); close(true); } catch (error) { fail(`${error} Data yang lama tidak berubah.`); submit.hidden = true; cancel.textContent = "Tutup"; }
    };
    const form = h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); if (info) restore(); else check(); } },
      h("p", {}, "File ", h("strong", { class: "path" }, file)), entry, output, h("div", { class: "actions" }, cancel, submit));
    // Esc tidak boleh menutup dialog selagi data sedang diganti.
    queueMicrotask(() => form.closest("dialog").addEventListener("cancel", (e) => { if (cancel.disabled) e.preventDefault(); }));
    return form;
  });
  if (done) {
    sessionStorage.setItem("dipulihkan", "1");
    location.reload();
  }
}

/** Dipanggil setelah aplikasi dibuka lagi dengan data hasil pemulihan. */
export function announceRestored() {
  if (!sessionStorage.getItem("dipulihkan")) return;
  sessionStorage.removeItem("dipulihkan");
  toast("Data dari backup sudah dipulihkan.", null, 8);
}
