// Pembantu tampilan. Data email selalu masuk sebagai teks, tidak pernah sebagai HTML.
import { LOCALE, tr } from "./i18n.js";
import { icon } from "./icons.js";

export const $ = (id) => document.getElementById(id);
export const invoke = window.__TAURI__.core.invoke;
export const listen = window.__TAURI__.event.listen;

export function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (name === "value") element.value = value;
    else element.setAttribute(name, value === true ? "" : value);
  }
  element.append(...children.flat(2).filter((c) => c !== null && c !== undefined && c !== false));
  return element;
}

export const button = (label, onclick, props = {}) => h("button", { type: "button", onclick, ...props }, label);

/** Tombol yang hanya berisi ikon. Namanya tetap terbaca lewat tooltip dan pembaca layar. */
export const iconButton = (name, label, onclick, props = {}) =>
  button(icon(name), onclick, { title: label, "aria-label": label, ...props, class: `icon ${props.class ?? ""}`.trim() });

/** Lingkaran inisial. Hiasan saja, karena namanya selalu tertulis di sebelahnya. */
export function avatar(name, props = {}) {
  const words = name.replace(/@.*/, "").split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const letters = words.filter((w) => /^\p{L}/u.test(w));
  const initials = (letters.length ? letters : words).slice(0, 2).map((w) => [...w][0]).join("").toUpperCase() || "?";
  const tone = [...name].reduce((sum, c) => sum + c.codePointAt(0), 0) % 6;
  return h("span", { "aria-hidden": "true", ...props, class: `avatar a${tone} ${props.class ?? ""}`.trim() }, initials);
}

/** Di Linux halaman dibuka lewat skema `tauri:`, di Windows lewat http. */
export const WINDOWS = location.protocol !== "tauri:";
document.documentElement.classList.toggle("linux", !WINDOWS);
/** Alamat isi email. Nilainya juga ada di `html::ORIGIN`. */
export const MAILVIEW = WINDOWS ? "http://mailview.localhost" : "mailview://localhost";

/** Tombol jendela, karena bingkai bawaannya diganti bilah judul aplikasi. */
export function windowControls() {
  const win = window.__TAURI__.window.getCurrentWindow();
  const control = (name, label, run) => iconButton(name, label, () => attempt(run), { tabindex: -1, class: `caption ${name}` });
  return h("div", { class: "window-controls" },
    control("minimize", tr("Kecilkan"), () => win.minimize()),
    control("maximize", tr("Perbesar atau pulihkan"), () => win.toggleMaximize()),
    control("close", tr("Tutup"), () => win.close()));
}

const time = new Intl.DateTimeFormat(LOCALE, { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short" });
const year = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", year: "numeric" });
const full = new Intl.DateTimeFormat(LOCALE, { dateStyle: "full", timeStyle: "short" });

export function shortDate(seconds) {
  const date = new Date(seconds * 1000);
  const now = new Date();
  if (date.toDateString() === now.toDateString()) return time.format(date);
  return (date.getFullYear() === now.getFullYear() ? day : year).format(date);
}
export const longDate = (seconds) => full.format(new Date(seconds * 1000));

export function size(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  const [value, unit] = bytes < 1048576 ? [bytes / 1024, "KB"] : [bytes / 1048576, "MB"];
  return `${value.toLocaleString(LOCALE, { maximumFractionDigits: 1 })} ${unit}`;
}

export const nameOf = (address) => address.name || address.addr || tr("(tanpa pengirim)");

let toastTimer;
/** Pesan singkat di bawah layar. `action` adalah { label, run } dan boleh kosong. */
export function toast(message, action, seconds = 5) {
  const box = $("toast");
  clearTimeout(toastTimer);
  box.replaceChildren(h("span", {}, message));
  if (action) box.append(button(action.label, () => { hideToast(); action.run(); }));
  box.hidden = false;
  toastTimer = setTimeout(hideToast, seconds * 1000);
}
export function hideToast() {
  clearTimeout(toastTimer);
  $("toast").hidden = true;
}

/** Menjalankan tugas dan menampilkan alasannya jika gagal. */
export async function attempt(task) {
  try {
    return await task();
  } catch (error) {
    toast(String(error), null, 8);
    return undefined;
  }
}

/** Dialog modal. `build(close)` mengembalikan isinya; hasilnya nilai yang diberikan ke `close`. */
export function dialog(title, build, props = {}) {
  return new Promise((resolve) => {
    const before = document.activeElement;
    let result;
    const box = h("dialog", { "aria-label": title, ...props });
    const close = (value) => { result = value; box.close(); };
    box.addEventListener("close", () => { box.remove(); before?.focus?.(); resolve(result); });
    // Dialog modal mematikan semua di luarnya, jadi bilah judul harus ikut ada di dalamnya.
    const bar = h("div", { class: "dialog-titlebar", "data-tauri-drag-region": true }, windowControls());
    box.append(h("h2", {}, title), ...[build(close)].flat(), bar);
    document.body.append(box);
    box.showModal();
  });
}

/** Mengembalikan true jika pengguna setuju. Fokus awal selalu di pilihan aman. */
export const confirm = (title, body, yes, { danger = false, no = tr("Batal") } = {}) =>
  dialog(title, (close) => [
    ...[body].flat().map((b) => (typeof b === "string" ? h("p", {}, b) : b)),
    h("div", { class: "actions" },
      button(no, () => close(false), { autofocus: true }),
      button(yes, () => close(true), { class: danger ? "danger" : "primary" })),
  ]).then(Boolean);
