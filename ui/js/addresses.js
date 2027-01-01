// Saran alamat di kolom Kepada, Cc, dan Bcc.
import { avatar, h, invoke } from "./dom.js";
import { tr } from "./i18n.js";
import { debounced, pill } from "./parts.js";

const NOTES = { bounced: [tr("Pernah ditolak"), "warn"], unsubscribed: [tr("Berhenti langganan"), "neutral"] };
let serial = 0;

/** Awal dan akhir alamat yang sedang diketik. Koma di dalam tanda kutip bukan pemisah. */
function entry(text, caret) {
  let start = 0, quoted = false;
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === '"') quoted = !quoted;
    else if (!quoted && (text[i] === "," || text[i] === ";")) {
      if (i >= caret) return [start, i];
      start = i + 1;
    }
  }
  return [start, text.length];
}

const write = ({ name, email }) => {
  if (!name) return email;
  return `${/[^\p{L}\p{N} '-]/u.test(name) ? `"${name.replace(/["\\]/g, "")}"` : name} <${email}>`;
};

/** Membungkus kolom alamat dengan daftar saran. `changed` dipanggil setelah saran dipakai. */
export function withSuggestions(input, changed) {
  const id = `saran-${(serial += 1)}`;
  const list = h("ul", { id, class: "suggestions", role: "listbox", "aria-label": tr("Saran alamat"), hidden: true });
  const status = h("span", { class: "sr", role: "status" });
  let found = [], at = -1, request = 0;
  for (const [name, value] of Object.entries({ role: "combobox", "aria-autocomplete": "list", "aria-expanded": "false", "aria-controls": id })) input.setAttribute(name, value);

  const close = () => {
    request += 1;
    found = [];
    list.hidden = true;
    status.textContent = "";
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
  };
  const mark = (next) => {
    at = next;
    [...list.children].forEach((row, i) => row.setAttribute("aria-selected", String(i === at)));
    input.setAttribute("aria-activedescendant", `${id}-${at}`);
    list.children[at].scrollIntoView({ block: "nearest" });
  };
  const use = (person) => {
    const [start, end] = entry(input.value, input.selectionStart);
    const before = input.value.slice(0, start).trimEnd();
    const after = input.value.slice(end).replace(/^[\s,;]+/, "");
    const head = `${before ? `${before} ` : ""}${write(person)}, `;
    input.value = head + after;
    input.setSelectionRange(head.length, head.length);
    input.scrollLeft = input.scrollWidth;
    close();
    changed();
  };
  const row = (person, i) => {
    const note = NOTES[person.status];
    // mousedown dicegah supaya kolomnya tidak kehilangan fokus sebelum klik terbaca.
    return h("li", { id: `${id}-${i}`, role: "option", "aria-selected": "false", onmousedown: (e) => e.preventDefault(), onclick: () => use(person) },
      avatar(person.name || person.email, { class: "small" }),
      h("span", { class: "label" }, h("strong", {}, person.name || person.email), h("small", {}, [person.name && person.email, person.company].filter(Boolean).join(" · "))),
      note && pill(...note));
  };
  const look = async () => {
    const [start, end] = entry(input.value, input.selectionStart);
    const search = input.value.slice(start, end).trim();
    const mine = (request += 1);
    // Alamat yang sudah lengkap dengan <> tidak perlu disarankan lagi.
    if (search.length < 2 || search.endsWith(">")) return close();
    const people = await invoke("suggest_recipients", { search }).catch(() => []);
    if (mine !== request || document.activeElement !== input) return;
    const exact = people.length === 1 && people[0].email.toLowerCase() === search.toLowerCase();
    if (!people.length || exact) return close();
    found = people;
    list.replaceChildren(...found.map(row));
    list.hidden = false;
    input.setAttribute("aria-expanded", "true");
    status.textContent = tr`${found.length} saran. Pilih dengan panah lalu Enter.`;
    mark(0);
  };
  const later = debounced(look, 120);
  input.addEventListener("input", later);
  input.addEventListener("blur", close);
  input.addEventListener("keydown", (e) => {
    if (list.hidden || e.ctrlKey || e.altKey || e.metaKey) return;
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) mark((at + step + found.length) % found.length);
    else if (e.key === "Enter" || (e.key === "Tab" && !e.shiftKey)) use(found[at]);
    else if (e.key === "Escape") close();
    else return;
    e.preventDefault();
    e.stopPropagation(); // Esc di sini hanya menutup saran, bukan jendela tulis
  });
  return [list, status];
}
