// Bagian yang dipakai bersama oleh layar Kontak, Kampanye, dan Laporan.
import { button, h } from "./dom.js";
import { LOCALE, tr } from "./i18n.js";

const number = new Intl.NumberFormat(LOCALE);
const share = new Intl.NumberFormat(LOCALE, { style: "percent", maximumFractionDigits: 1 });
const moment = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
// Windows sering hanya mengenal "GMT+7", padahal pengguna mengenal nama zonanya.
const ZONES = { "-420": "WIB", "-480": "WITA", "-540": "WIT" };

export const num = (value) => number.format(value);
/** Tanpa pembanding tidak ada persentase yang bisa dihitung. */
export const percent = (part, whole) => (whole > 0 ? share.format(part / whole) : "–");
export const dateTime = (seconds) => {
  const date = new Date(seconds * 1000);
  return `${moment.format(date)} ${ZONES[date.getTimezoneOffset()] ?? ""}`.trim();
};

export const field = (label, input, hint) => h("label", { class: "field" }, h("span", {}, label), input, hint && h("small", {}, hint));
export const pill = (text, tone = "neutral") => h("span", { class: `pill ${tone}` }, text);
export const option = (value, text) => h("option", { value }, text);
export const checkbox = (label, checked, onchange, props = {}) => {
  const input = h("input", { type: "checkbox", class: "box", "aria-label": label, onchange: () => onchange(input.checked, input), ...props });
  input.checked = checked;
  return input;
};

/** "Menampilkan 1–50 dari 850 kontak" dan tombol halaman. `page` mulai dari 0. */
export function pager({ page, total, pageSize, noun, go }) {
  const pages = Math.max(1, Math.ceil(total / pageSize));
  const from = total ? page * pageSize + 1 : 0;
  return h("footer", { class: "pager" },
    h("span", { role: "status" }, tr`Menampilkan ${num(from)}–${num(Math.min(total, (page + 1) * pageSize))} dari ${num(total)} ${noun}`),
    h("span", { class: "grow" }),
    pages > 1 && [
      button(tr("Sebelumnya"), () => go(page - 1), { disabled: page === 0 }),
      h("span", {}, tr`Halaman ${num(page + 1)} dari ${num(pages)}`),
      button(tr("Berikutnya"), () => go(page + 1), { disabled: page + 1 >= pages }),
    ]);
}

/** Menunda tugas sampai pengguna berhenti mengetik. */
export function debounced(task, wait = 250) {
  let timer;
  return () => { clearTimeout(timer); timer = setTimeout(task, wait); };
}

/** Mengganti isi `box` tanpa menghilangkan fokus keyboard. Kuncinya atribut `data-key`. */
export function swap(box, ...children) {
  const key = box.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  box.replaceChildren(...children.flat(2).filter(Boolean));
  if (key) [...box.querySelectorAll("[data-key]")].find((e) => e.dataset.key === key)?.focus();
}
