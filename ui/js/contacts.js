// Kontak: daftar, tag, tabel, detail, impor, dan ekspor (KT-1 sampai KT-7).
import { attempt, avatar, button, confirm, dialog, h, iconButton, invoke, shortDate, toast } from "./dom.js";
import { backupText } from "./backup.js";
import { openCleanup } from "./cleanup.js";
import { setHead, setNote } from "./head.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { checkbox, dateTime, debounced, field, num, option, pager, pill, swap } from "./parts.js";
import { actions, state } from "./state.js";

const STATUS = { active: [tr("Aktif"), "ok"], unsubscribed: [tr("Berhenti langganan"), "neutral"], bounced: ["Bounce", "bad"] };
const statusPill = (status) => pill(...STATUS[status]);
const nameOf = (c) => c.name || c.email;

const NEW = { search: "", list: null, tag: null, segment: null, status: null, page: 0 };
let query = { ...NEW };
let groups = { total: 0, lists: [], tags: [], segments: [] };
let found = { rows: [], total: 0, pageSize: 50 };
let selected = new Set();
let detail = null; // { contact, history, saved, timer }
let ui = null;
let ticket = 0;

export async function open(root) {
  const search = h("input", { type: "search", "data-search": true, value: query.search, placeholder: tr("Cari nama, email, perusahaan…"), "aria-label": tr("Cari kontak"), title: tr("Cari (Ctrl+K atau /)"), autocomplete: "off", spellcheck: "false",
    oninput: debounced(() => { if (query.search !== search.value) browse({ search: search.value }); }) });
  const status = h("select", { class: "soft", "aria-label": tr("Saring status"), onchange: () => browse({ status: status.value || null }) },
    option("", tr("Semua status")), Object.entries(STATUS).map(([value, [text]]) => option(value, text)));
  status.value = query.status ?? "";
  ui = {
    search, status,
    groups: h("nav", { class: "pills", "aria-label": tr("Daftar kontak dan tag") }),
    bar: h("div", { class: "bar", hidden: true }),
    table: h("div", { class: "table-scroll" }), pager: h("div"),
    saved: h("footer", { class: "statusline" }),
    detail: h("aside", { class: "glass detail", "aria-label": tr("Detail kontak"), hidden: true }),
  };
  setHead({ search, actions: [button([icon("plus"), tr("Tambah Kontak")], () => edit(), { class: "primary", title: tr("Tambah kontak (N)") })] });
  root.className = "view contacts";
  root.replaceChildren(
    h("div", { class: "strip" }, ui.groups, h("div", { class: "strip-tools" }, status,
      button([icon("sparkle"), tr("Rapikan")], async () => { await flushNotes(); if (await openCleanup()) { selected.clear(); renderBar(); await refresh(); } }, { class: "soft", title: tr("Periksa alamat dan gabungkan kontak ganda") }),
      button([icon("upload"), tr("Impor Excel/CSV")], startImport, { class: "soft" }), button([icon("download"), tr("Ekspor")], exportAll, { class: "soft" }))),
    h("section", { class: "glass sheet", "aria-label": tr("Kontak") }, ui.bar, ui.table, ui.pager),
    ui.detail,
    ui.saved);
  backupChanged();
  ui.table.append(h("p", { class: "empty" }, tr("Memuat kontak…")));
  renderBar();
  await refresh();
}

/** Baris status paling bawah: data ada di komputer ini, dan kapan terakhir dicadangkan. */
export function backupChanged() {
  const b = state.backup, bad = b.overdue || Boolean(b.error);
  ui?.saved.replaceChildren(h("span", { class: `dot saved-dot${bad ? " warn" : ""}` }), tr`Tersimpan di komputer ini · ${backupText()}${bad && b.error ? tr(" · Backup hari ini gagal") : ""}`,
    ...(b.folder && !bad ? [] : [button(b.folder ? tr("Periksa backup") : tr("Atur backup"), actions.openBackup, { class: "quiet" })]));
}

export async function refresh() {
  const mine = ++ticket;
  let next;
  try {
    next = await Promise.all([invoke("contact_groups"), invoke("contacts", { query }), detail && invoke("contact", { id: detail.contact.id }).catch(() => null), detail && invoke("contact_history", { id: detail.contact.id }).catch(() => [])]);
  } catch (error) {
    if (mine === ticket) ui.table.replaceChildren(h("div", { class: "empty bad" }, h("p", {}, String(error)), button(tr("Coba lagi"), refresh)));
    return;
  }
  if (mine !== ticket) return;
  let contact, history;
  [groups, found, contact, history] = next;
  const last = Math.max(0, Math.ceil(found.total / found.pageSize) - 1);
  if (query.page > last) return browse({ page: last });
  // Daftar atau tag yang sudah hilang tidak boleh tetap menjadi saringan.
  if (query.list && !groups.lists.some((l) => l.id === query.list)) return browse({ list: null });
  if (query.tag && !groups.tags.some((t) => t.name === query.tag)) return browse({ tag: null });
  if (query.segment && !groups.segments.some((s) => s.id === query.segment)) return browse({ segment: null });
  renderGroups();
  renderTable();
  if (detail) {
    if (contact) showDetail(contact, history); else closeDetail();
  }
}

export async function leave() {
  await flushNotes();
  return true;
}

export const keys = { n: () => edit() };
export function escape() {
  if (selected.size) { selected.clear(); renderTable(); renderBar(); } else if (detail) closeDetail();
}

function browse(changes) {
  if (!("page" in changes)) query.page = 0;
  Object.assign(query, changes);
  if (!("page" in changes)) selected.clear();
  renderBar();
  return refresh();
}

/** Dari layar lain: menampilkan satu kontak. */
export async function reveal(id) {
  const contact = await attempt(() => invoke("contact", { id }));
  if (contact) await select(contact);
}

// ---------------------------------------------------------------- daftar dan tag

function renderGroups() {
  const all = !query.list && !query.tag && !query.segment;
  const show = (changes) => browse({ list: null, tag: null, segment: null, ...changes });
  const row = (key, glyph, name, count, active, run, manage) => h("li", { class: active && manage ? "managed" : null },
    button([glyph && icon(glyph), h("span", { class: "label" }, name), h("span", { class: "number" }, num(count))], run, { class: "pill-button", "data-key": key, title: name, ...(active && { "aria-current": "true" }) }),
    active && manage);
  swap(ui.groups, h("ul", {},
    row("all", null, tr("Semua Kontak"), groups.total, all, () => show({})),
    groups.lists.map((l) => row(`l${l.id}`, null, l.name, l.count, query.list === l.id, () => show({ list: l.id }),
      iconButton("edit", tr`Ubah daftar ${l.name}`, () => editList(l), { "data-key": `el${l.id}` }))),
    groups.segments.map((s) => row(`s${s.id}`, "filter", s.name, s.count, query.segment === s.id, () => show({ segment: s.id }),
      iconButton("edit", tr`Ubah segmen ${s.name}`, () => editSegment(s), { "data-key": `es${s.id}` }))),
    groups.tags.map((t) => row(`t${t.name}`, null, `#${t.name}`, t.count, query.tag === t.name, () => show({ tag: query.tag === t.name ? null : t.name }))),
    h("li", {}, button([icon("plus"), tr("Daftar")], () => editList(), { class: "pill-button new", "data-key": "new-list", title: tr("Buat daftar"), "aria-label": tr("Buat daftar") })),
    h("li", {}, button([icon("plus"), tr("Segmen", "satu")], () => editSegment(), { class: "pill-button new", "data-key": "new-segment", title: tr("Simpan saringan yang sering dipakai, misalnya klien yang lama tidak dihubungi."), "aria-label": tr("Buat segmen") }))));
}

async function editList(list = null) {
  const saved = await dialog(list ? tr("Ubah daftar") : tr("Daftar baru"), (close) => {
    const name = h("input", { value: list?.name ?? "", required: true, maxlength: 80, autofocus: true, placeholder: tr("Misalnya: Klien Korporat") });
    const error = h("p", { class: "bad", role: "alert" });
    const save = async (event) => {
      event.preventDefault();
      try { close(await invoke("save_list", { id: list?.id ?? null, name: name.value })); } catch (e) { error.textContent = String(e); }
    };
    const remove = async () => {
      const used = groups.segments.filter((s) => s.list === list.id).map((s) => s.name);
      if (!(await confirm(tr("Hapus daftar ini?"), tr`Daftar "${list.name}" dihapus. Kontak di dalamnya tetap ada.${used.length ? tr` Segmen yang memakainya ikut dihapus: ${used.join(", ")}.` : ""}`, tr("Hapus daftar"), { danger: true }))) return;
      try { await invoke("delete_list", { id: list.id }); close(null); } catch (e) { error.textContent = String(e); }
    };
    return h("form", { class: "account", onsubmit: save }, field(tr("Nama daftar"), name), error,
      h("div", { class: "actions" }, list && button(tr("Hapus daftar"), remove, { class: "danger-quiet" }), h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
  });
  if (saved === undefined) return;
  if (saved && !list) await browse({ list: saved, tag: null, segment: null }); else await refresh();
}

/** Segmen (KT-8): syarat yang tidak dipilih tidak dipakai, sisanya harus cocok semua. */
async function editSegment(segment = null) {
  const saved = await dialog(segment ? tr("Ubah segmen") : tr("Segmen baru"), (close) => {
    const name = h("input", { value: segment?.name ?? "", required: true, maxlength: 80, autofocus: true, autocomplete: "off", placeholder: tr("Misalnya: MICE yang lama tidak dihubungi") });
    const pick = (value, any, rows, props = {}) => { const input = h("select", props, option("", any), rows.map(([v, text]) => option(v, text))); input.value = value ?? ""; return input; };
    const list = pick(segment?.list, tr("Semua daftar"), groups.lists.map((l) => [l.id, l.name]));
    const names = groups.tags.map((t) => t.name);
    if (segment?.tag && !names.some((t) => t.toLowerCase() === segment.tag.toLowerCase())) names.push(segment.tag);
    const tag = pick(names.find((t) => t.toLowerCase() === segment?.tag?.toLowerCase()), tr("Semua tag"), names.map((t) => [t, t]));
    const status = pick(segment?.status, tr("Semua status"), Object.entries(STATUS).map(([value, [text]]) => [value, text]));
    const contacted = pick(segment?.contacted, tr("Kapan saja"), [["within", tr("Dihubungi dalam…")], ["quiet", tr("Tidak dihubungi…")]], { onchange: () => { days.closest(".field").hidden = !contacted.value; } });
    const days = h("input", { type: "number", min: 1, max: 3650, value: segment?.days || 30 });
    const daysField = field(tr("Jumlah hari terakhir"), days);
    daysField.hidden = !contacted.value;
    const error = h("p", { class: "bad", role: "alert" });
    const save = async (event) => {
      event.preventDefault();
      error.textContent = "";
      try {
        close(await invoke("save_segment", { segment: { id: segment?.id ?? 0, name: name.value, list: Number(list.value) || null, tag: tag.value || null, status: status.value || null, contacted: contacted.value || null, days: Math.round(Number(days.value)) || 0 } }));
      } catch (e) { error.textContent = String(e); }
    };
    const remove = async () => {
      if (!(await confirm(tr("Hapus segmen ini?"), tr`Segmen "${segment.name}" dihapus. Kontaknya tetap ada. Draf kampanye yang memakainya tidak lagi mengirim ke segmen ini.`, tr("Hapus segmen"), { danger: true }))) return;
      try { await invoke("delete_segment", { id: segment.id }); close(null); } catch (e) { error.textContent = String(e); }
    };
    return h("form", { class: "account", onsubmit: save }, field(tr("Nama segmen"), name),
      h("div", { class: "pair" }, field(tr("Daftar"), list), field("Tag", tag), field("Status", status), field(tr("Terakhir dihubungi"), contacted), daysField),
      h("p", { class: "hint" }, tr("Kontak harus cocok dengan semua syarat. Isi segmen berubah sendiri saat datanya berubah.")), error,
      h("div", { class: "actions" }, segment && button(tr("Hapus segmen"), remove, { class: "danger-quiet" }), h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
  });
  if (saved === undefined) return;
  if (saved) await browse({ segment: saved, list: null, tag: null }); else await refresh();
}

// ---------------------------------------------------------------- tabel

function renderBar() {
  ui.bar.hidden = !selected.size;
  if (!selected.size) return ui.bar.replaceChildren();
  swap(ui.bar, h("strong", { role: "status" }, tr`${num(selected.size)} dipilih`),
    button(tr("Tambah tag"), () => bulkTag("addTag")), button(tr("Lepas tag"), () => bulkTag("removeTag")),
    button(tr("Masukkan ke daftar"), () => bulkList("addToList")), button(tr("Keluarkan dari daftar"), () => bulkList("removeFromList")),
    button(tr("Hapus"), () => removeContacts([...selected]), { class: "danger-quiet" }),
    h("span", { class: "grow" }), button(tr("Batal pilih"), escape, { class: "quiet" }));
}

function toggle(ids, on) {
  for (const id of ids) if (on) selected.add(id); else selected.delete(id);
  renderBar();
  renderTable();
}

function renderTable() {
  const filtered = query.search || query.list || query.tag || query.segment || query.status;
  setNote(`${num(found.total)} total`);
  swap(ui.pager, found.total > 0 && pager({ ...found, page: query.page, noun: tr("kontak"), go: (page) => browse({ page }) }));
  if (!found.rows.length) {
    ui.table.replaceChildren(filtered
      ? h("div", { class: "empty" }, h("p", {}, tr("Tidak ada kontak yang cocok.")), button(tr("Hapus saringan"), () => { ui.search.value = ui.status.value = ""; browse({ ...NEW }); }))
      : h("div", { class: "empty" }, h("h2", {}, tr("Belum ada kontak")), h("p", {}, tr("Impor dari Excel atau CSV, atau tambahkan satu per satu.")),
        h("div", { class: "actions" }, button([icon("upload"), tr("Impor Excel/CSV")], startImport), button([icon("plus"), tr("Tambah Kontak")], () => edit(), { class: "primary" }))));
    return;
  }
  const page = found.rows.map((c) => c.id);
  const chosen = page.filter((id) => selected.has(id)).length;
  const all = checkbox(tr("Pilih semua di halaman ini"), chosen === page.length, (on) => toggle(page, on), { "data-key": "all" });
  all.indeterminate = chosen > 0 && chosen < page.length;
  swap(ui.table, h("table", {},
    h("thead", {}, h("tr", {}, h("th", { class: "pick" }, all), [tr("Nama"), "Email", tr("Perusahaan"), "Tag", "Status", tr("Dihubungi")].map((t, i) => h("th", { scope: "col", class: `col${i}` }, t)))),
    h("tbody", {}, found.rows.map((c) => h("tr", { "aria-selected": String(detail?.contact.id === c.id), onclick: (e) => { if (!e.target.closest("button, input")) select(c); } },
      h("td", { class: "pick" }, checkbox(tr`Pilih ${nameOf(c)}`, selected.has(c.id), (on) => toggle([c.id], on), { "data-key": `p${c.id}` })),
      h("td", { class: "col0" }, button([avatar(nameOf(c), { class: "small" }), h("span", { class: "label" }, nameOf(c))], () => select(c), { class: "cell", "data-key": `c${c.id}`, title: nameOf(c) })),
      h("td", { class: "col1 mono", title: c.email }, c.email), h("td", { class: "col2", title: c.company }, c.company),
      h("td", { class: "col3", title: c.tags.join(", ") }, c.tags.slice(0, 1).map((t) => h("span", { class: "tag" }, t)), c.tags.length > 1 && h("span", { class: "tag" }, `+${c.tags.length - 1}`)),
      h("td", { class: "col4" }, statusPill(c.status)), h("td", { class: "col5" }, c.lastContacted ? shortDate(c.lastContacted) : "–"))))));
}

async function change(ids, action, message) {
  if (await attempt(async () => { await invoke("change_contacts", { ids, change: action }); return true; })) {
    toast(message);
    await refresh();
    return true;
  }
}

async function bulkTag(kind) {
  const ids = [...selected];
  const tag = await dialog(kind === "addTag" ? tr("Tambah tag") : tr("Lepas tag"), (close) => {
    const input = h("input", { list: "tag-names", required: true, maxlength: 80, autofocus: true, autocomplete: "off" });
    return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); if (input.value.trim()) close(input.value.trim()); } },
      field("Tag", input, tr`Berlaku untuk ${num(ids.length)} kontak.`), h("datalist", { id: "tag-names" }, groups.tags.map((t) => h("option", { value: t.name }))),
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, kind === "addTag" ? tr("Tambah") : tr("Lepas"))));
  });
  if (tag) await change(ids, { kind, tag }, kind === "addTag" ? tr`Tag "${tag}" ditambahkan.` : tr`Tag "${tag}" dilepas.`);
}

async function bulkList(kind) {
  if (!groups.lists.length) return toast(tr("Belum ada daftar. Buat lewat tombol + Daftar di atas tabel."));
  const ids = [...selected];
  const add = kind === "addToList";
  const list = await dialog(add ? tr("Masukkan ke daftar") : tr("Keluarkan dari daftar"), (close) => {
    const input = h("select", { autofocus: true }, groups.lists.map((l) => option(l.id, l.name)));
    if (query.list) input.value = query.list;
    return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); close(Number(input.value)); } }, field(tr("Daftar"), input, tr`Berlaku untuk ${num(ids.length)} kontak.`),
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, add ? tr("Masukkan") : tr("Keluarkan"))));
  });
  if (list) await change(ids, { kind, list }, add ? tr("Kontak dimasukkan ke daftar.") : tr("Kontak dikeluarkan dari daftar."));
}

async function removeContacts(ids) {
  const many = ids.length === 1 ? tr("Kontak ini") : tr`${num(ids.length)} kontak`;
  if (!(await confirm(tr("Hapus kontak?"), tr`${many} akan dihapus beserta catatannya. Alamatnya tetap ada di riwayat kampanye dan daftar berhenti langganan. Ini tidak bisa dibatalkan.`, tr("Hapus"), { danger: true }))) return;
  if (await change(ids, { kind: "delete" }, tr("Kontak dihapus."))) { ids.forEach((id) => selected.delete(id)); renderBar(); }
}

// ---------------------------------------------------------------- detail

async function select(contact) {
  await flushNotes();
  detail = { contact, saved: contact.notes };
  renderTable();
  const history = await attempt(() => invoke("contact_history", { id: contact.id }));
  if (detail?.contact.id === contact.id) showDetail(contact, history ?? []);
}

function closeDetail() {
  flushNotes();
  detail = null;
  ui.detail.hidden = true;
  ui.detail.replaceChildren();
  renderTable();
}

async function flushNotes() {
  if (!detail?.notes) return;
  clearTimeout(detail.timer);
  const { contact, notes, saved } = detail;
  if (notes.value === saved) return;
  detail.saved = notes.value;
  try {
    await invoke("save_contact_notes", { id: contact.id, notes: notes.value });
    if (detail?.notes === notes) detail.state.textContent = tr("Tersimpan");
  } catch (error) {
    if (detail?.notes === notes) { detail.saved = saved; detail.state.textContent = tr("Belum tersimpan"); }
    toast(String(error), null, 8);
  }
}

const KIND = { in: ["mail", tr("Email masuk")], out: ["sent", tr("Email terkirim")], campaign: ["megaphone", tr("Kampanye", "satu")] };

function showDetail(c, history) {
  // Catatan yang sedang diketik tidak boleh tertimpa penyegaran.
  const typing = detail.notes && detail.shown === c.id && (detail.notes === document.activeElement || detail.notes.value !== detail.saved);
  const notes = typing ? detail.notes : h("textarea", { rows: 5, "aria-label": tr("Catatan"), placeholder: tr("Catatan tentang kontak ini"), maxlength: 20000, oninput: () => {
    detail.state.textContent = tr("Menyimpan…");
    clearTimeout(detail.timer);
    detail.timer = setTimeout(flushNotes, 500);
  } });
  if (!typing) { notes.value = c.notes; detail.saved = c.notes; }
  const state = typing ? detail.state : h("small", { class: "saved", role: "status" });
  Object.assign(detail, { contact: c, notes, state, shown: c.id });
  const line = (label, value) => value && [h("dt", {}, label), h("dd", {}, value)];
  const focused = typing && document.activeElement === notes;
  const lists = c.lists.map((id) => groups.lists.find((l) => l.id === id)?.name).filter(Boolean);
  const scroll = ui.detail.scrollTop;
  ui.detail.hidden = false;
  swap(ui.detail,
    h("div", { class: "detail-tools" }, iconButton("edit", tr("Ubah kontak"), () => edit(c), { "data-key": "edit" }), iconButton("trash", tr("Hapus kontak"), () => removeContacts([c.id])), iconButton("close", tr("Tutup detail (Esc)"), closeDetail)),
    h("header", {}, avatar(nameOf(c), { class: "huge" }), h("h2", {}, nameOf(c)), h("p", {}, [c.title, c.company].filter(Boolean).join(" · ")), statusPill(c.status)),
    h("div", { class: "pair" },
      button([icon("mail"), "Email"], () => actions.compose("new", null, { to: c.email }), { "data-key": "mail" }),
      button([icon("phone"), tr("Telepon")], () => attempt(() => invoke("open_link", { url: `tel:${c.phone.replace(/[^\d+]/g, "")}` })), { disabled: !/\d/.test(c.phone), title: c.phone ? tr`Telepon ${c.phone}` : tr("Nomor telepon belum diisi") })),
    h("dl", {}, line("Email", c.email), line(tr("Telepon"), c.phone), line(tr("Perusahaan"), c.company), line(tr("Jabatan"), c.title),
      line(tr("Daftar"), lists.join(", ")), c.tags.length > 0 && line("Tag", h("span", { class: "chips" }, c.tags.map((t) => h("span", { class: "tag" }, t)))),
      line(tr("Dihubungi"), c.lastContacted && dateTime(c.lastContacted)), line(tr("Sumber izin"), c.consent), c.statusAt && line(c.status === "bounced" ? "Bounce" : tr("Berhenti langganan"), dateTime(c.statusAt))),
    c.status === "active"
      ? button(tr("Tandai berhenti langganan"), () => stopMail(c), { class: "quiet" })
      : button(tr("Aktifkan lagi"), () => reactivate(c), { class: "quiet" }),
    h("section", {}, h("h3", {}, tr("Riwayat interaksi")), history.length
      ? h("ol", { class: "timeline" }, history.map((item) => h("li", {}, button([icon(KIND[item.kind][0]), h("span", {}, h("small", {}, `${shortDate(item.date)} · ${KIND[item.kind][1]}`), item.title || tr("(tanpa subjek)"))],
        () => (item.kind === "campaign" ? actions.openCampaign(item.id) : actions.readMessage(item.id)), { class: "quiet" }))))
      : h("p", { class: "hint" }, tr("Belum ada email dengan kontak ini."))),
    h("section", {}, h("div", { class: "row" }, h("h3", { class: "grow" }, tr("Catatan")), state), notes));
  ui.detail.scrollTop = scroll;
  if (focused) notes.focus();
}

async function stopMail(c) {
  if (await confirm(tr("Tandai berhenti langganan?"), tr`${c.email} tidak akan menerima kampanye lagi dari akun mana pun. Email biasa tetap bisa dikirim.`, tr("Tandai")))
    if (await attempt(async () => { await invoke("unsubscribe_contact", { email: c.email }); return true; })) { toast(tr("Kontak ditandai berhenti langganan.")); refresh(); }
}

async function reactivate(c) {
  const why = c.status === "bounced" ? tr("Email ke alamat ini pernah ditolak. Aktifkan hanya jika alamatnya sudah benar.") : tr("Kontak ini pernah meminta berhenti. Aktifkan hanya jika ia sendiri meminta menerima email lagi.");
  if (await confirm(tr("Aktifkan lagi?"), why, tr("Aktifkan"), { danger: true }))
    if (await attempt(async () => { await invoke("reactivate_contact", { email: c.email }); return true; })) { toast(tr("Kontak aktif lagi.")); refresh(); }
}

async function edit(contact = null) {
  await flushNotes();
  if (contact) contact = detail?.contact.id === contact.id ? { ...contact, notes: detail.saved } : contact;
  const id = await form(contact, { tags: query.tag ? [query.tag] : [], lists: query.list ? [query.list] : [] });
  if (!id) return;
  toast(tr("Kontak tersimpan."));
  const saved = await attempt(() => invoke("contact", { id }));
  if (saved) await select(saved);
  await refresh();
}

/** Dari layar email: menambah pengirim ke Kontak. Hasilnya id kontak, atau undefined. */
export async function save(person) {
  const latest = await attempt(() => invoke("contact_groups"));
  if (!latest) return undefined;
  groups = latest;
  const id = await form(null, person);
  if (id) toast(tr("Kontak tersimpan."), { label: tr("Buka"), run: () => actions.openContact(id) });
  return id;
}

/** `filled` adalah isian awal untuk kontak baru. */
function form(contact, filled) {
  const known = contact ?? filled;
  const text = (name, props = {}) => h("input", { value: known[name] ?? "", autocomplete: "off", maxlength: 200, ...props });
  const chosen = new Set(known.lists ?? []);
  return dialog(contact ? tr("Ubah kontak") : tr("Tambah kontak"), (close) => {
    const inputs = {
      name: text("name", { autofocus: true }), email: text("email", { type: "email", required: true, spellcheck: "false" }),
      company: text("company"), title: text("title"), phone: text("phone", { type: "tel" }), consent: text("consent", { placeholder: tr("Misalnya: formulir pameran Mei 2026") }),
    };
    const tags = h("input", { value: (known.tags ?? []).join(", "), autocomplete: "off" });
    const error = h("p", { class: "bad", role: "alert" });
    const save = async (event) => {
      event.preventDefault();
      error.textContent = "";
      const values = Object.fromEntries(Object.entries(inputs).map(([name, input]) => [name, input.value]));
      try {
        close(await invoke("save_contact", { contact: { id: contact?.id ?? null, ...values, notes: contact?.notes ?? "", tags: tags.value.split(",").map((t) => t.trim()).filter(Boolean), lists: [...chosen] } }));
      } catch (e) { error.textContent = String(e); }
    };
    return h("form", { class: "account", onsubmit: save },
      h("div", { class: "pair" }, field(tr("Nama"), inputs.name), field("Email", inputs.email), field(tr("Perusahaan"), inputs.company), field(tr("Jabatan"), inputs.title), field(tr("Telepon"), inputs.phone), field("Tag", tags, tr("Pisahkan dengan koma."))),
      groups.lists.length > 0 && h("fieldset", {}, h("legend", {}, tr("Daftar")), h("div", { class: "options" }, groups.lists.map((l) =>
        h("label", { class: "option" }, checkbox(l.name, chosen.has(l.id), (on) => (on ? chosen.add(l.id) : chosen.delete(l.id))), l.name)))),
      field(tr("Sumber izin"), inputs.consent, tr("Dari mana kontak ini setuju menerima email Anda.")), error,
      h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
  }, { class: "wide" });
}

// ---------------------------------------------------------------- impor dan ekspor

const exportAll = () => attempt(async () => { if (await invoke("export_contacts", { query })) toast(tr("Kontak yang tampil sudah diekspor.")); });

const FIELDS = [["", tr("Jangan diimpor")], ["name", tr("Nama")], ["email", "Email"], ["company", tr("Perusahaan")], ["title", tr("Jabatan")], ["phone", tr("Telepon")], ["tags", "Tag"], ["notes", tr("Catatan")], ["consent", tr("Sumber izin")]];

async function startImport() {
  const sheet = await attempt(() => invoke("open_import"));
  if (!sheet) return;
  const done = await dialog(tr("Impor kontak"), (close) => {
    const body = h("div", { class: "import" });
    const error = h("p", { class: "bad", role: "alert" });
    const columns = sheet.headers.map((title, i) => {
      const input = h("select", { "aria-label": tr`Isi kolom ${title}` }, FIELDS.map(([value, text]) => option(value, text)));
      input.value = sheet.columns[i] ?? "";
      return input;
    });
    const mode = h("select", {}, option("skip", tr("Lewati, jangan diubah")), option("update", tr("Perbarui dengan isi file")));
    const list = h("select", { onchange: () => { newList.hidden = list.value !== "new"; } }, option("", tr("Tidak dimasukkan ke daftar")), groups.lists.map((l) => option(l.id, l.name)), option("new", tr("Buat daftar baru…")));
    if (query.list) list.value = query.list;
    const name = h("input", { maxlength: 80 });
    const newList = field(tr("Nama daftar baru"), name);
    newList.hidden = true;
    const tag = h("input", { maxlength: 80, autocomplete: "off" });
    const consent = h("input", { maxlength: 200, placeholder: tr("Misalnya: tamu yang mengisi formulir 2026") });
    const options = () => ({ columns: columns.map((c) => c.value || null), update: mode.value === "update", list: Number(list.value) || null, newList: list.value === "new" ? name.value : "", tag: tag.value, consent: consent.value });
    const run = async (task, trigger) => {
      error.textContent = "";
      trigger.disabled = true;
      try { await task(); } catch (e) { error.textContent = String(e); }
      trigger.disabled = false;
    };
    const mapping = () => {
      const next = button(tr("Periksa"), () => run(async () => {
        if (list.value === "new" && !name.value.trim()) throw tr("Isi nama daftar baru.");
        summary(await invoke("plan_import", { options: options() }));
      }, next), { class: "primary" });
      body.replaceChildren(
        h("p", {}, tr`${sheet.filename} · ${num(sheet.total)} baris. Cocokkan tiap kolom dengan data kontak.`),
        h("div", { class: "table-scroll map" }, h("table", {}, h("thead", {}, h("tr", {}, [tr("Kolom di file"), tr("Contoh isi"), tr("Diimpor sebagai")].map((t) => h("th", { scope: "col" }, t)))),
          h("tbody", {}, sheet.headers.map((title, i) => h("tr", {}, h("td", {}, title || tr`Kolom ${i + 1}`), h("td", { class: "sample" }, sheet.sample.map((r) => r[i]).filter(Boolean).slice(0, 3).join(" · ")), h("td", {}, columns[i])))))),
        h("div", { class: "pair" }, field(tr("Jika kontak sudah ada"), mode), field(tr("Tambahkan tag"), tag, tr("Boleh kosong.")), field(tr("Masukkan ke daftar"), list), field(tr("Sumber izin"), consent, tr("Dipakai jika kolomnya kosong.")), newList),
        error, h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), next));
    };
    const summary = (plan) => {
      const { update } = options();
      const total = plan.new + (update ? plan.existing : 0);
      const go = button(tr`Impor ${num(total)} kontak`, () => run(async () => close(await invoke("run_import", { options: options() })), go), { class: "primary", disabled: total === 0 });
      const figure = (value, label) => h("div", { class: "kpi" }, h("span", {}, label), h("strong", {}, num(value)));
      swap(body,
        h("div", { class: "kpis three" }, figure(plan.new, tr("Kontak baru")), figure(plan.existing, update ? tr("Diperbarui") : tr("Sudah ada, dilewati")), figure(plan.rejected.length, tr("Baris ditolak"))),
        plan.inactive > 0 && h("p", { class: "note" }, tr`${num(plan.inactive)} alamat pernah berhenti langganan atau bounce. Statusnya tidak berubah, jadi tetap tidak menerima kampanye.`),
        plan.rejected.length > 0 && h("div", { class: "table-scroll map" }, h("table", {}, h("thead", {}, h("tr", {}, [tr("Baris"), "Email", tr("Alasan")].map((t) => h("th", { scope: "col" }, t)))),
          h("tbody", {}, plan.rejected.slice(0, 200).map((r) => h("tr", {}, h("td", {}, num(r.row)), h("td", {}, r.email), h("td", {}, r.reason)))))),
        plan.rejected.length > 200 && h("p", { class: "hint" }, tr("Hanya 200 baris pertama yang ditampilkan.")),
        error, h("div", { class: "actions" }, button(tr("Kembali"), mapping), h("span", { class: "grow" }), button(tr("Batal"), () => close()), go));
      go.focus();
    };
    mapping();
    return body;
  }, { class: "wide" });
  await attempt(() => invoke("close_import"));
  if (!done) return;
  toast(tr`Impor selesai: ${num(done.new)} kontak baru.`);
  await refresh();
}
