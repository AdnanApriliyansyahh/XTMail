// Memindah email ke folder lain (IN-14) dan ke arsip (IN-15).
import { button, dialog, h, invoke, toast } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { field, option } from "./parts.js";
import { labelOf, state } from "./state.js";

const COMMON = [["inbox", tr("Kotak Masuk")], ["archive", tr("Arsip")], ["junk", "Spam"], ["trash", tr("Sampah")]];

/**
 * Memilih folder tujuan. `accounts` adalah akun pemilik emailnya, dan `from` tempatnya sekarang.
 * Hasilnya { target, name }, atau undefined jika dibatalkan.
 */
export function chooseTarget(accounts, from) {
  const [account, ...more] = new Set(accounts);
  const special = COMMON.filter(([role]) => role !== from.role).map(([role, name]) => ({ name, image: role, target: { role } }));
  // Folder di server milik satu akun saja, jadi hanya ditawarkan jika semua emailnya dari akun itu.
  const own = more.length ? [] : state.counts.folders.filter((f) => f.account === account && f.id !== from.folder)
    .map((f) => ({ name: f.name, image: "folder", target: { folder: f.id } }));
  const all = [...special, ...own];
  return dialog(tr("Pindahkan ke"), (close) => {
    const rows = h("ul", { class: "targets" });
    const search = h("input", { type: "search", placeholder: tr("Cari folder"), "aria-label": tr("Cari folder"), autofocus: true, autocomplete: "off", spellcheck: "false", oninput: () => draw() });
    const matching = () => all.filter((t) => t.name.toLowerCase().includes(search.value.trim().toLowerCase()));
    const draw = () => {
      const found = matching();
      rows.replaceChildren(...(found.length ? found.map((t) => h("li", {}, button([icon(t.image), h("span", {}, t.name)], () => close(t), { title: t.name })))
        : [h("li", { class: "empty" }, tr("Tidak ada folder yang cocok."))]));
    };
    draw();
    const step = (e) => {
      const buttons = [...rows.querySelectorAll("button")];
      const at = buttons.indexOf(document.activeElement);
      if (e.key === "ArrowDown") { e.preventDefault(); buttons[Math.min(at + 1, buttons.length - 1)]?.focus(); }
      if (e.key === "ArrowUp") { e.preventDefault(); (at > 0 ? buttons[at - 1] : search).focus(); }
      if (e.key === "Enter" && e.target === search) { e.preventDefault(); const [first] = matching(); if (first) close(first); }
    };
    return h("div", { class: "move", onkeydown: step }, search, rows,
      more.length > 0 && h("p", { class: "hint" }, tr("Email yang dipilih berasal dari beberapa akun, jadi folder milik tiap akun tidak ditampilkan.")),
      h("div", { class: "actions" }, button(tr("Batal"), () => close())));
  }, { class: "narrow" });
}

/** Membuat folder di server (IN-16). Hasilnya id folder, atau undefined jika tidak ada yang bisa dibuka. */
export async function newFolder() {
  const accounts = state.accounts.filter((a) => state.account === null || a.id === state.account);
  const id = await dialog(tr("Folder baru"), (close) => {
    const name = h("input", { required: true, maxlength: 60, autofocus: true, autocomplete: "off", placeholder: tr("Misalnya: Klien Korporat") });
    const account = h("select", {}, accounts.map((a) => option(a.id, labelOf(a))));
    const error = h("p", { class: "bad", role: "alert" });
    const save = h("button", { type: "submit", class: "primary" }, tr("Buat folder"));
    const submit = async (event) => {
      event.preventDefault();
      if (save.disabled) return;
      error.textContent = "";
      save.disabled = true;
      save.textContent = tr("Membuat…");
      try { close(await invoke("create_folder", { account: Number(account.value), name: name.value })); } catch (e) { error.textContent = String(e); }
      save.disabled = false;
      save.textContent = tr("Buat folder");
    };
    return h("form", { class: "account", onsubmit: submit }, field(tr("Nama folder"), name), accounts.length > 1 && field(tr("Akun"), account),
      h("p", { class: "hint" }, tr("Folder dibuat di server email, jadi juga terlihat di ponsel dan webmail.")), error,
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), save));
  }, { class: "narrow" });
  if (id === undefined) return undefined;
  toast(id ? tr("Folder dibuat.") : tr("Folder dibuat dan dipakai sebagai folder khusus, misalnya Arsip atau Sampah."));
  return id || undefined;
}
