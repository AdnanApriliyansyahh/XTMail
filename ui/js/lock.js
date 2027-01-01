// Kunci aplikasi dengan PIN (KM-11). Yang menahan data adalah Rust; layar ini hanya
// menutupi tampilan dan meminta PIN.
import { attempt, button, confirm, dialog, h, invoke, toast, windowControls } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { field, option } from "./parts.js";

const TIMES = [[1, tr("1 menit")], [5, tr("5 menit")], [15, tr("15 menit")], [30, tr("30 menit")], [60, tr("1 jam")], [0, tr("Jangan otomatis")]];
let showing = null; // janji yang selesai saat kunci terbuka

export const isLocked = () => showing !== null;

const pinInput = (props = {}) => h("input", { type: "password", inputmode: "numeric", autocomplete: "off", spellcheck: "false", required: true, ...props });

/** Menutup layar sampai PIN benar. Aman dipanggil lagi selagi terkunci. */
export function lockScreen() {
  showing ??= new Promise((resolve) => {
    const before = document.activeElement;
    const input = pinInput({ maxlength: 24, autofocus: true });
    const error = h("p", { class: "bad", role: "alert" });
    const submit = h("button", { type: "submit", class: "primary" }, tr("Buka kunci"));
    const open = async (event) => {
      event.preventDefault();
      submit.disabled = true;
      error.textContent = "";
      try {
        const how = await invoke("unlock", { pin: input.value });
        showing = null;
        box.close();
        box.remove();
        before?.focus?.();
        resolve(how);
      } catch (e) {
        error.textContent = String(e);
        input.value = "";
        input.focus();
      }
      submit.disabled = false;
    };
    const box = h("dialog", { class: "lock", "aria-label": tr("Aplikasi terkunci"), oncancel: (e) => e.preventDefault(), onclose: () => { if (showing) box.showModal(); } },
      h("form", { onsubmit: open }, h("span", { class: "lock-mark" }, icon("lock")), h("h1", {}, tr("XTMail terkunci")),
        h("p", {}, tr("Email tetap diterima dan dikirim di belakang layar.")), field("PIN", input), error, submit,
        h("details", {}, h("summary", {}, tr("Lupa PIN?")), h("p", {}, tr("Tulis kode pemulihan 16 huruf dan angka yang Anda simpan saat memasang PIN. PIN lama akan dihapus.")))),
      h("div", { class: "dialog-titlebar", "data-tauri-drag-region": true }, windowControls()));
    document.body.append(box);
    box.showModal();
  }).then((how) => {
    if (how === "recovery") toast(tr("PIN sudah dihapus. Pasang yang baru di Pengaturan > Keamanan."), null, 10);
    return how;
  });
  return showing;
}

/** Memasang PIN baru atau menggantinya. Mengembalikan true jika berhasil. */
async function askPin(change) {
  const code = await dialog(change ? tr("Ganti PIN") : tr("Pasang PIN"), (close) => {
    const digits = { minlength: 4, maxlength: 12, pattern: "[0-9]*", title: tr("4 sampai 12 angka") };
    const current = pinInput({ maxlength: 24, autofocus: change });
    const first = pinInput({ ...digits, autofocus: !change });
    const second = pinInput(digits);
    const matches = () => second.setCustomValidity(first.value === second.value ? "" : tr("Kedua PIN belum sama."));
    first.addEventListener("input", matches);
    second.addEventListener("input", matches);
    const error = h("p", { class: "bad", role: "alert" });
    const submit = h("button", { type: "submit", class: "primary" }, change ? tr("Ganti PIN") : tr("Pasang PIN"));
    const save = async (event) => {
      event.preventDefault();
      submit.disabled = true;
      try { close(await invoke("set_pin", { current: change ? current.value : null, pin: first.value })); } catch (e) { error.textContent = String(e); submit.disabled = false; }
    };
    return h("form", { class: "account", onsubmit: save },
      h("p", {}, tr("PIN menutup layar aplikasi dari orang lain yang memakai laptop ini. PIN bukan pengganti kata sandi komputer: orang yang bisa masuk ke akun Anda di komputer ini dan paham teknis masih mungkin membaca datanya.")),
      change && field(tr("PIN sekarang"), current), field(tr("PIN baru"), first, tr("4 sampai 12 angka. Enam angka atau lebih lebih aman.")), field(tr("Ulangi PIN baru"), second), error,
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), submit));
  });
  if (!code) return false;
  await dialog(tr("Simpan kode pemulihan"), (close) => {
    const kept = h("input", { type: "checkbox", required: true, autofocus: true });
    return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); close(true); } },
      h("p", {}, tr("Kode ini membuka aplikasi jika PIN lupa. Kode hanya ditampilkan sekali.")),
      h("p", { class: "recovery mono" }, code),
      h("p", { class: "warning" }, tr("Tanpa PIN dan kode ini, aplikasi hanya bisa dibuka dengan menghapus datanya di komputer ini, lalu memulihkan backup.")),
      h("label", { class: "tick" }, kept, tr("Saya sudah mencatat kode ini di luar komputer ini.")),
      h("div", { class: "actions" }, h("span", { class: "grow" }), h("button", { type: "submit", class: "primary" }, tr("Selesai"))));
  });
  return true;
}

function askRemove() {
  return dialog(tr("Hapus PIN"), (close) => {
    const input = pinInput({ maxlength: 24, autofocus: true });
    const error = h("p", { class: "bad", role: "alert" });
    const run = async (event) => {
      event.preventDefault();
      try { await invoke("remove_pin", { pin: input.value }); close(true); } catch (e) { error.textContent = String(e); input.value = ""; }
    };
    return h("form", { class: "account", onsubmit: run }, field(tr("PIN sekarang"), input), error,
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "danger" }, tr("Hapus PIN"))));
  }, { class: "narrow" });
}

/** Bagian "Keamanan" di Pengaturan. `lockNow` mengunci sekarang. */
export function lockSection(tell, changed, lockNow) {
  const box = h("div", { class: "setting-list", id: "lock-settings" });
  const draw = async () => {
    const pin = await attempt(() => invoke("lock_state"));
    if (!pin) return;
    changed(pin.enabled);
    if (!pin.enabled) {
      return box.replaceChildren(h("div", { class: "setting" }, h("span", { class: "who" }, h("strong", {}, tr("Kunci dengan PIN")), h("small", {}, tr("Aplikasi meminta PIN saat dibuka dan setelah laptop ditinggal."))),
        button(tr("Pasang PIN"), async () => { if (await askPin(false)) { tell(tr("PIN terpasang.")); draw(); } }, { class: "soft" })));
    }
    const minutes = h("select", { onchange: async () => {
      try { await invoke("set_pin_minutes", { minutes: Number(minutes.value) }); tell(""); } catch (e) { tell(String(e), true); draw(); }
    } }, TIMES.map(([value, text]) => option(value, text)));
    minutes.value = pin.minutes;
    box.replaceChildren(
      h("label", { class: "setting" }, h("span", { class: "who" }, h("strong", {}, tr("Kunci otomatis setelah")), h("small", {}, tr("Dihitung sejak keyboard dan mouse terakhir disentuh."))), minutes),
      h("div", { class: "actions" }, button(tr("Hapus PIN"), async () => { if (await askRemove()) { tell(tr("PIN sudah dihapus.")); draw(); } }, { class: "danger-quiet" }), h("span", { class: "grow" }),
        button(tr("Ganti PIN"), async () => { if (await askPin(true)) tell(tr("PIN sudah diganti.")); }), button(tr("Kunci sekarang"), lockNow, { title: tr("Kunci (Ctrl+L)") })));
  };
  draw();
  return box;
}

/** Menutup aplikasi tanpa PIN boleh, karena saat dibuka lagi PIN tetap diminta. */
export const confirmQuit = () => confirm(tr("Tutup XTMail?"), tr("Email terjadwal dan kampanye baru dikirim lagi setelah aplikasi dibuka."), tr("Tutup aplikasi"), { no: tr("Biarkan terbuka") });
