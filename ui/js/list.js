// Daftar percakapan, draf, dan Kotak Keluar.
import { $, attempt, avatar, button, confirm, h, iconButton, invoke, nameOf, shortDate, toast } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { movedToast, closeReader } from "./reader.js";
import { chooseTarget, newFolder } from "./move.js";
import { checkbox, dateTime, num, swap } from "./parts.js";
import { accountOf, actions, labelOf, state } from "./state.js";

export const PLACES = {
  inbox: tr("Kotak Masuk"), starred: tr("Berbintang"), drafts: tr("Draf", "folder"), sent: tr("Terkirim"), waiting: tr("Belum dibalas"), archive: tr("Arsip"),
  outbox: tr("Kotak Keluar"), junk: "Spam", trash: tr("Sampah"),
};
const ICONS = { starred: "star", waiting: "bell" };
const EMPTY = {
  inbox: tr("Kotak masuk kosong."), starred: tr("Belum ada email berbintang."), drafts: tr("Tidak ada draf."),
  sent: tr("Belum ada email terkirim."), waiting: tr("Semua email yang perlu diingatkan sudah dibalas."), outbox: tr("Tidak ada email yang menunggu dikirim."),
  archive: tr("Belum ada email yang diarsipkan."), folder: tr("Folder ini kosong."),
  junk: tr("Tidak ada spam."), trash: tr("Sampah kosong."),
};

const folderOpen = () => state.counts.folders.find((f) => f.id === state.folder);
const title = (place) => (place === "folder" ? folderOpen()?.name ?? "Folder" : place === "inbox" && state.account === null && state.accounts.length > 1 ? tr("Semua Inbox") : PLACES[place]);
const dot = (id) => {
  const account = accountOf(id);
  return h("span", { class: `dot c${account?.color ?? 0}`, role: "img", "aria-label": tr`Akun ${labelOf(account)}`, title: account?.email });
};

/** Folder yang selalu tampil sebagai pil. Sisanya ada di menu "Folder lain". */
const PILLS = ["inbox", "starred", "drafts", "sent", "waiting", "archive", "outbox", "trash"];

export function renderPlaces() {
  const { counts } = state;
  const inbox = Object.entries(counts.inbox).reduce((n, [id, c]) => (state.account === null || Number(id) === state.account ? n + c : n), 0);
  const numbers = { inbox, junk: counts.junk, drafts: counts.drafts, waiting: counts.waiting, outbox: counts.outbox, folder: folderOpen()?.unread };
  const pill = (place) => h("li", {}, h("button", { type: "button", class: "pill-button", "data-key": place, "aria-current": state.place === place ? "page" : null, onclick: () => actions.selectPlace(place) },
    icon(ICONS[place] ?? place), h("span", { class: "label" }, title(place)),
    place === "outbox" && counts.failed > 0 && h("span", { class: "mark auth" }, tr("Gagal")),
    numbers[place] > 0 && h("span", { class: "count" }, num(numbers[place]))));
  const quiet = { waiting: counts.waiting, outbox: counts.outbox };
  swap($("places"), PILLS.filter((place) => !(place in quiet) || quiet[place] > 0 || state.place === place).map(pill));

  const pick = (place, folder) => () => { $("folder-menu").hidePopover(); actions.selectPlace(place, folder); };
  const entry = (key, glyph, name, unread, current, run, after) => h("li", {}, h("button", { type: "button", title: name, "data-key": key, "aria-current": current ? "page" : null, onclick: run },
    icon(glyph), h("span", { class: "label" }, name), after, unread > 0 && h("span", { class: "count" }, num(unread))));
  const others = counts.folders.filter((f) => state.account === null || f.account === state.account);
  swap($("others"),
    entry("junk", "junk", PLACES.junk, counts.junk, state.place === "junk", pick("junk")),
    !(counts.outbox > 0) && entry("outbox", "outbox", PLACES.outbox, 0, state.place === "outbox", pick("outbox")),
    others.map((f) => entry(`f${f.id}`, "folder", f.name, f.unread, state.place === "folder" && state.folder === f.id, pick("folder", f.id), state.account === null && state.accounts.length > 1 && dot(f.account))));
  $("new-folder").hidden = !state.accounts.length;
  // Folder yang sedang dibuka dari menu tetap terlihat namanya di deretan pil.
  const inMenu = state.place === "junk" || state.place === "folder";
  const hidden = counts.junk + others.reduce((n, f) => n + f.unread, 0);
  const shown = inMenu ? numbers[state.place] : hidden;
  $("more-folders").toggleAttribute("aria-current", inMenu);
  $("more-folders").querySelector(".label").textContent = inMenu ? title(state.place) : tr("Folder lain");
  $("more-count").hidden = !(shown > 0);
  $("more-count").textContent = num(shown ?? 0);

  $("list-title").textContent = title(state.place);
  $("search").disabled = state.place === "outbox";
  $("filters").hidden = state.place === "outbox";
  $("filters").querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.filter === state.filter)));
}

function threadRow(thread) {
  const m = thread.latest;
  const outgoing = m.role === "sent" || m.role === "drafts";
  const face = outgoing ? m.to[0] : m.from;
  const people = outgoing ? tr`Kepada: ${m.to.map(nameOf).join(", ") || "-"}` : nameOf(m.from);
  const open = (e) => {
    if (e.shiftKey) return pickTo(m.id);
    if (e.ctrlKey) return pick(m.id, !state.selected.has(m.id));
    return m.role === "drafts" ? actions.compose("edit", m.id) : actions.openThread(thread);
  };
  const box = checkbox(tr`Pilih: ${m.subject || tr("(tanpa subjek)")} dari ${face ? nameOf(face) : "-"}`, state.selected.has(m.id), (on) => pick(m.id, on), { class: "box pick-box", "data-pick": m.id });
  box.addEventListener("click", (e) => { if (e.shiftKey) {
    e.preventDefault();
    pickTo(m.id);
    setTimeout(renderSelection); // centangnya baru dibatalkan browser setelah ini
  } });
  return h("div", { class: "pickable" }, h("button", {
    type: "button", class: `item${thread.unread ? " unread" : ""}`, "data-id": m.id, "data-ids": thread.ids.join(),
    "aria-current": state.open?.ids.some((id) => thread.ids.includes(id)) ? "true" : null, onclick: open,
  },
    avatar(face ? nameOf(face) : ""),
    h("span", { class: "line top" },
      h("span", { class: "who" }, people, thread.count > 1 ? ` (${thread.count})` : ""),
      thread.unread > 0 && h("span", { class: "new", role: "img", "aria-label": tr("Belum dibaca") }),
      h("time", {}, shortDate(m.date))),
    h("span", { class: "line" },
      h("span", { class: "domain mono" }, face?.addr?.split("@").pop() ?? ""),
      thread.attachments && h("span", { class: "clip", role: "img", "aria-label": tr("Ada lampiran"), title: tr("Ada lampiran") }, icon("clip")),
      thread.flagged && h("span", { class: "star", role: "img", "aria-label": tr("Berbintang") }, icon("star")),
      state.accounts.length > 1 && dot(m.accountId)),
    h("span", { class: "subject" }, m.subject || tr("(tanpa subjek)")),
    m.snippet && h("span", { class: "snippet" }, m.snippet)), h("label", { class: "pick-area" }, box));
}

// ---------------------------------------------------------------- pilih banyak

let threadsShown = []; // percakapan di daftar, sesuai urutannya
let lastPicked = null;
let listed = ""; // folder dan saringan yang sedang tampil

function pick(id, on) {
  const thread = threadsShown.find((t) => t.latest.id === id);
  if (on && thread) state.selected.set(id, thread.ids); else state.selected.delete(id);
  lastPicked = id;
  renderSelection();
}

/** Shift+klik: semua baris dari pilihan terakhir sampai baris ini. */
function pickTo(id) {
  const at = (x) => threadsShown.findIndex((t) => t.latest.id === x);
  const [from, to] = [at(lastPicked) < 0 ? at(id) : at(lastPicked), at(id)].sort((a, b) => a - b);
  for (const t of threadsShown.slice(from, to + 1)) state.selected.set(t.latest.id, t.ids);
  lastPicked = id;
  renderSelection();
}

export async function addFolder() {
  const id = await newFolder();
  if (id) await actions.selectPlace("folder", id);
}

/** Tombol X: memilih baris yang sedang difokus, atau menampilkan semua kotak pilih. */
export function pickFocused() {
  const id = Number(document.activeElement?.closest?.("#rows .pickable")?.querySelector("[data-ids]").dataset.id);
  if (id) pick(id, !state.selected.has(id)); else toggleSelecting();
}
export function toggleSelecting() {
  if (state.selecting || state.selected.size) return clearSelection();
  state.selecting = true;
  renderSelection();
}
export function selectAll() {
  for (const t of threadsShown) state.selected.set(t.latest.id, t.ids);
  renderSelection();
}
export function clearSelection() {
  const active = state.selecting || state.selected.size > 0;
  const inside = $("selection").contains(document.activeElement);
  state.selecting = false;
  state.selected.clear();
  lastPicked = null;
  renderSelection();
  if (inside) $("select").focus();
  return active;
}

const pickedIds = () => [...state.selected.values()].flat();

/** Menjalankan tindakan untuk semua yang dipilih. Pilihan dilepas hanya jika berhasil. */
const forPicked = (task) => attempt(async () => {
  const ids = pickedIds();
  const text = tr`${num(state.selected.size)} percakapan`;
  await task(ids, text);
  clearSelection();
});
const pickedThreads = () => threadsShown.filter((t) => state.selected.has(t.latest.id));
export const canArchive = () => !["archive", "junk", "trash", "drafts", "outbox"].includes(state.place);
export const archivePicked = () => canArchive() && movePicked("move_messages", { target: { role: "archive" } }, tr("Arsip"));
export async function sendPickedTo() {
  if (state.place === "drafts") return;
  const chosen = await chooseTarget(pickedThreads().map((t) => t.latest.accountId), { role: state.place, folder: state.place === "folder" ? state.folder : null });
  if (chosen) await movePicked("move_messages", { target: chosen.target }, chosen.name);
}
const movePicked = (command, args, where) => forPicked(async (ids, text) => {
  const moved = await invoke(command, { ids, ...args });
  if (state.open && ids.includes(state.open.id)) closeReader();
  const none = command === "delete_messages" ? tr`${text} dihapus permanen.` : tr`${text} sudah ada di ${where}.`;
  movedToast(moved.length ? tr`${text} dipindah ke ${where}.` : none, moved);
});

export async function removePicked() {
  if (state.place === "trash" && !(await confirm(tr("Hapus permanen?"), tr`${num(pickedIds().length)} email akan dihapus dari komputer ini dan dari server. Ini tidak bisa dibatalkan.`, tr("Hapus permanen"), { danger: true }))) return;
  await movePicked("delete_messages", {}, tr("Sampah"));
}
export const markPicked = (seen) => forPicked(async (ids, text) => { await invoke("set_seen", { ids, seen }); toast(tr`${text} ditandai ${seen ? tr("sudah") : tr("belum")} dibaca.`); });
export const starPicked = () => forPicked(async (ids, text) => { await invoke("set_flagged", { ids, flagged: true }); toast(tr`${text} diberi bintang.`); });

function renderSelection() {
  const bar = $("selection");
  const count = state.selected.size;
  const active = state.selecting || count > 0;
  const key = bar.contains(document.activeElement) ? document.activeElement.title : null;
  $("rows").classList.toggle("selecting", active);
  $("select").setAttribute("aria-pressed", String(active));
  $("select").hidden = state.place === "outbox";
  for (const box of $("rows").querySelectorAll("[data-pick]")) {
    box.checked = state.selected.has(Number(box.dataset.pick));
    box.tabIndex = active ? 0 : -1;
    box.closest(".pickable").classList.toggle("picked", box.checked);
  }
  bar.hidden = !active;
  if (!active) return bar.replaceChildren();
  const all = checkbox(tr("Pilih semua yang tampil"), count > 0 && count === threadsShown.length, (on) => (on ? selectAll() : (state.selected.clear(), state.selecting = true, renderSelection())), { title: tr("Pilih semua yang tampil (Ctrl+A)") });
  all.indeterminate = count > 0 && count < threadsShown.length;
  const tool = (name, label, run, props = {}) => iconButton(name, label, run, { disabled: !count, ...props });
  const back = ["junk", "trash", "archive"].includes(state.place);
  const toInbox = { junk: tr("Bukan spam, pindah ke Kotak Masuk"), trash: tr("Pulihkan ke Kotak Masuk"), archive: tr("Pindah ke Kotak Masuk") }[state.place];
  bar.replaceChildren(...[all, h("strong", { role: "status" }, count ? tr`${num(count)} dipilih` : tr("Pilih email")), h("span", { class: "grow" }),
    tool("read", tr("Tandai sudah dibaca"), () => markPicked(true)),
    tool("unread", tr("Tandai belum dibaca (U)"), () => markPicked(false)),
    !["junk", "trash"].includes(state.place) && tool("star", tr("Beri bintang (S)"), starPicked),
    back && tool("inbox", toInbox, () => movePicked("move_messages", { target: { role: "inbox" } }, tr("Kotak Masuk"))),
    canArchive() && tool("archive", tr("Arsipkan (E)"), archivePicked),
    state.place !== "drafts" && tool("move", tr("Pindahkan ke… (V)"), sendPickedTo),
    tool("trash", state.place === "trash" ? tr("Hapus permanen (Delete)") : tr("Hapus (Delete)"), removePicked),
    iconButton("close", tr("Selesai memilih (Esc)"), clearSelection)].filter(Boolean));
  if (key) ([...bar.querySelectorAll("[title]")].find((b) => b.title === key && !b.disabled) ?? all).focus();
}

function draftRow(draft) {
  return h("button", { type: "button", class: "item", "data-id": `d${draft.id}`, onclick: () => actions.openDraft(draft.id) },
    avatar(draft.to),
    h("span", { class: "line top" }, h("span", { class: "who" }, tr`Kepada: ${draft.to || "-"}`), h("time", {}, shortDate(draft.updatedAt))),
    h("span", { class: "line" }, h("span", { class: "tag", title: tr("Draf di komputer ini") }, tr("Draf lokal")), h("span", { class: "grow" }), state.accounts.length > 1 && dot(draft.accountId)),
    h("span", { class: "subject" }, draft.subject || tr("(tanpa subjek)")),
    draft.body.trim() && h("span", { class: "snippet" }, draft.body.slice(0, 160)));
}

const OUTBOX = { queued: tr("Menunggu dikirim"), sending: tr("Sedang dikirim"), failed: tr("Gagal dikirim"), uncertain: tr("Belum pasti terkirim") };

function outboxRow(draft) {
  const send = async () => {
    if (draft.status === "uncertain" && !(await confirm(tr("Kirim ulang email ini?"),
      tr("Email ini mungkin sudah sampai. Jika dikirim ulang, penerima bisa mendapatkannya dua kali. Periksa folder Terkirim lebih dulu."), tr("Kirim ulang"), { danger: true }))) return;
    await attempt(async () => { await invoke("send_draft", { id: draft.id, at: null }); toast(tr("Email akan dikirim lagi.")); });
  };
  const remove = async () => {
    if (await confirm(tr("Hapus email ini?"), tr("Email dihapus dari Kotak Keluar dan tidak bisa dikembalikan."), tr("Hapus"), { danger: true }))
      await attempt(() => invoke("delete_draft", { id: draft.id }));
  };
  // Diurungkan dulu, jadi jika aplikasi mati di tengahnya email tetap ada sebagai draf.
  const now = () => attempt(async () => { await invoke("undo_send", { id: draft.id }); await invoke("send_draft", { id: draft.id, at: null }); toast(tr("Email akan dikirim sebentar lagi.")); });
  const scheduled = draft.status === "queued" && draft.sendAt > Date.now() / 1000 + 60;
  const stuck = draft.status === "failed" || draft.status === "uncertain";
  return h("div", { class: "item outgoing", "data-id": `o${draft.id}` },
    h("span", { class: "line" }, dot(draft.accountId), h("span", { class: "who" }, tr`Kepada: ${draft.to || draft.cc || draft.bcc}`), h("time", {}, shortDate(draft.updatedAt))),
    h("span", { class: "subject" }, draft.subject || tr("(tanpa subjek)")),
    h("p", { class: stuck ? "bad" : "" }, h("strong", {}, scheduled ? tr`Terjadwal ${dateTime(draft.sendAt)}` : OUTBOX[draft.status]), draft.error ? ` — ${draft.error}` : ""),
    h("div", { class: "actions" },
      draft.status === "queued" && button(scheduled ? tr("Batalkan jadwal") : tr("Urungkan"), () => actions.undoSend(draft.id)),
      scheduled && button(tr("Kirim sekarang"), now),
      stuck && button(draft.status === "failed" ? tr("Coba lagi") : tr("Kirim ulang"), send, { class: "primary" }),
      stuck && button(tr("Ubah"), () => actions.openDraft(draft.id)),
      stuck && button(tr("Hapus"), remove)));
}

let request = 0;
/** Memuat ulang daftar tanpa memindahkan fokus atau posisi gulir. */
export async function loadList({ reset = false } = {}) {
  const current = ++request;
  const box = $("rows");
  if (reset) { box.replaceChildren(h("p", { class: "empty" }, tr("Memuat…"))); box.scrollTop = 0; }
  const { place, account, filter, search, limit } = state;
  const folder = place === "folder" ? state.folder : null;
  // Pilihan hanya berlaku untuk daftar yang sedang terlihat.
  const key = JSON.stringify([place, folder, account, filter, search]);
  if (key !== listed) { listed = key; threadsShown = []; clearSelection(); }
  let rows, more, threads = [];
  try {
    if (place === "outbox") rows = (await invoke("outbox", { account })).map(outboxRow);
    else {
      const local = place === "drafts" && filter === "all" && !search.trim() ? await invoke("drafts", { account }) : [];
      threads = await invoke("threads", { query: { place, folder, account, filter, search, limit } });
      more = threads.length === limit;
      rows = [...local.map(draftRow), ...threads.map(threadRow)];
    }
  } catch (error) {
    if (current === request) box.replaceChildren(h("div", { class: "empty" }, h("p", { class: "bad" }, String(error)), button(tr("Coba lagi"), () => loadList({ reset: true }))));
    return;
  }
  if (current !== request) return;
  const active = box.contains(document.activeElement) ? document.activeElement : null;
  const picking = active?.dataset.pick;
  const focused = picking ?? active?.closest("[data-id]")?.dataset.id;
  // Percakapan yang berubah sejak dipilih, misalnya ada balasan baru, dilepas dari pilihan
  // supaya email yang belum terlihat tidak ikut dihapus.
  threadsShown = threads;
  for (const [id, ids] of state.selected) {
    const now = threads.find((t) => t.latest.id === id);
    if (!now || now.ids.some((x) => !ids.includes(x))) state.selected.delete(id); else state.selected.set(id, now.ids);
  }
  const top = box.scrollTop;
  if (rows.length === 0) box.replaceChildren(h("p", { class: "empty" }, emptyText()));
  else {
    box.replaceChildren(...rows);
    if (more) box.append(button(tr("Muat lebih banyak"), () => { state.limit += 100; loadList(); }, { class: "quiet more" }));
  }
  box.scrollTop = top;
  renderSelection();
  if (focused) (box.querySelector(picking ? `[data-pick="${picking}"]` : `[data-id="${focused}"]`) ?? box.querySelector("[data-id]"))?.focus({ preventScroll: true });
}

function emptyText() {
  if (state.search.trim()) return tr("Tidak ada email yang cocok.");
  if (state.filter !== "all") return tr("Tidak ada email dengan saringan ini.");
  const waiting = state.accounts.some((a) => a.state === "new" && (state.account === null || a.id === state.account));
  return waiting ? tr("Email sedang diunduh…") : EMPTY[state.place];
}
