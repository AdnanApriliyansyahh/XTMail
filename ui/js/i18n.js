// Bahasa tampilan. Teks sumbernya bahasa Indonesia dan sekaligus menjadi kunci di en.js.
//
// Ditulis sebagai tr("Simpan") atau tr`${n} detik`. Kunci yang kedua adalah "{0} detik", dan
// terjemahannya boleh menukar urutan. {0|contact|contacts} memilih kata dari angkanya.
// `npm test` memeriksa bahwa semua teks punya terjemahan.
import { EN } from "./en.js";

const STORED = "bahasa";
export const LANGUAGES = [["id", "Bahasa Indonesia"], ["en", "English"]];

/** Banyak teks dibuat saat modul dimuat, jadi bahasanya harus diketahui tanpa menunggu Rust. */
function first() {
  const saved = localStorage.getItem(STORED);
  if (LANGUAGES.some(([code]) => code === saved)) return saved;
  return navigator.language.toLowerCase().startsWith("id") ? "id" : "en";
}
export const language = first();
/** Format tanggal dan angka. Inggris Britania menulis tanggal lebih dulu, sama seperti di sini. */
export const LOCALE = { id: "id-ID", en: "en-GB" }[language];

const fill = (text, values) => text.replace(/\{(\d)(?:\|([^|}]*)\|([^}]*))?\}/g, (_, i, one, many) =>
  one === undefined ? String(values[i]) : String(values[i]) === "1" ? one : many);

/** `context` membedakan kata yang artinya dua: tr("Draf", "folder") memakai kunci "Draf@folder". */
export function tr(source, ...values) {
  if (typeof source === "string") {
    const [context] = values;
    return language === "en" ? EN[context ? `${source}@${context}` : source] ?? source : source;
  }
  const key = source.reduce((text, part, i) => `${text}{${i - 1}}${part}`);
  return fill(language === "en" ? EN[key] ?? key : key, values);
}

/** Dimuat ulang, karena semua teks yang sudah tampil harus ikut berganti. */
export function changeLanguage(next) {
  localStorage.setItem(STORED, next);
  location.reload();
}

/** Teks tetap di index.html. Hanya dipanggil sekali, sebelum ada data email di halaman. */
export function translatePage() {
  document.documentElement.lang = language;
  if (language === "id") return;
  for (const element of document.body.querySelectorAll("*")) {
    for (const name of ["title", "aria-label", "placeholder"]) {
      if (element.hasAttribute(name)) element.setAttribute(name, tr(element.getAttribute(name)));
    }
    for (const node of element.childNodes) {
      if (node.nodeType === Node.TEXT_NODE && node.data.trim()) node.data = tr(node.data.trim());
    }
  }
}
