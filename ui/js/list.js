// Daftar percakapan, draf, dan Kotak Keluar.
import { $, attempt, avatar, button, confirm, h, iconButton, invoke, nameOf, shortDate, toast } from "./dom.js";
import { icon } from "./icons.js";
import { movedToast, closeReader } from "./reader.js";
import { chooseTarget, newFolder } from "./move.js";
import { checkbox, dateTime, num } from "./parts.js";
import { accountOf, actions, labelOf, state } from "./state.js";

export const PLACES = {
  inbox: "Kotak Masuk", starred: "Berbintang", drafts: "Draf", sent: "Terkirim", waiting: "Belum dibalas", archive: "Arsip",
  outbox: "Kotak Keluar", junk: "Spam", trash: "Sampah",
};
const ICONS = { starred: "star", waiting: "bell" };
const EMPTY = {
  inbox: "Kotak masuk kosong.", starred: "Belum ada email berbintang.", drafts: "Tidak ada draf.",
  sent: "Belum ada email terkirim.", waiting: "Semua email yang perlu diingatkan sudah dibalas.", outbox: "Tidak ada email yang menunggu dikirim.",
  archive: "Belum ada email yang diarsipkan.", folder: "Folder ini kosong.",
  junk: "Tidak ada spam.", trash: "Sampah kosong.",
};

const folderOpen = () => state.counts.folders.find((f) => f.id === state.folder);
const title = (place) => (place === "folder" ? folderOpen()?.name ?? "Folder" : place === "inbox" && state.account === null && state.accounts.length > 1 ? "Semua Inbox" : PLACES[place]);
const dot = (id) => {
  const account = accountOf(id);
  return h("span", { class: `dot c${account?.color ?? 0}`, role: "img", "aria-label": `Akun ${labelOf(account)}`, title: account?.email });
};

export function renderPlaces() {
  const { counts } = state;
  const inbox = Object.entries(counts.inbox).reduce((n, [id, c]) => (state.account === null || Number(id) === state.account ? n + c : n), 0);
  const numbers = { inbox, junk: counts.junk, drafts: counts.drafts, waiting: counts.waiting, outbox: counts.outbox, folder: folderOpen()?.unread };
  const item = (place) =>
    h("li", {}, h("button", { type: "button", "aria-current": state.place === place ? "page" : null, onclick: () => actions.selectPlace(place) },
      icon(ICONS[place] ?? place), h("span", { class: "label" }, title(place)),
      place === "outbox" && counts.failed > 0 && h("span", { class: "mark auth" }, "Gagal"),
      numbers[place] > 0 && h("span", { class: "count" }, numbers[place])));
  $("inbox-place").replaceChildren(item("inbox"));
  $("places").replaceChildren(...Object.keys(PLACES).filter((place) => place !== "inbox" && (place !== "waiting" || counts.waiting > 0 || state.place === place)).map(item));
  const others = counts.folders.filter((f) => state.account === null || f.account === state.account);
  const focused = document.activeElement?.dataset?.folder;
  $("other-title").hidden = !state.accounts.length;
  $("others").replaceChildren(...others.map((f) => h("li", {}, h("button", {
    type: "button", title: f.name, "data-folder": f.id, "aria-current": state.place === "folder" && state.folder === f.id ? "page" : null,
    onclick: () => actions.selectPlace("folder", f.id),
  }, icon("folder"), h("span", { class: "label" }, f.name), state.account === null && state.accounts.length > 1 && dot(f.account),
    f.unread > 0 && h("span", { class: "count" }, f.unread)))));
  if (focused) $("others").querySelector(`[data-folder="${focused}"]`)?.focus();
  $("list-count").textContent = numbers[state.place] ?? "";
  $("list-count").hidden = !numbers[state.place];
  $("list-title").textContent = title(state.place);
  $("search").hidden = state.place === "outbox";
  $("filters").hidden = state.place === "outbox" || !$("selection").hidden;
  $("filters").querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.filter === state.filter)));
}

function threadRow(thread) {
  const m = thread.latest;
  const outgoing = m.role === "sent" || m.role === "drafts";
  const face = outgoing ? m.to[0] : m.from;
  const people = outgoing ? `Kepada: ${m.to.map(nameOf).join(", ") || "-"}` : nameOf(m.from);
  const open = (e) => {
    if (e.shiftKey) return pickTo(m.id);
    if (e.ctrlKey) return pick(m.id, !state.selected.has(m.id));
    return m.role === "drafts" ? actions.compose("edit", m.id) : actions.openThread(thread);
  };
  const box = checkbox(`Pilih: ${m.subject || "(tanpa subjek)"} dari ${face ? nameOf(face) : "-"}`, state.selected.has(m.id), (on) => pick(m.id, on), { class: "box pick-box", "data-pick": m.id });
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
    h("span", { class: "line" },
      h("span", { class: "who" }, people, thread.count > 1 ? ` (${thread.count})` : ""),
      h("time", {}, shortDate(m.date))),
    h("span", { class: "line" },
      h("span", { class: "subject" }, m.subject || "(tanpa subjek)"),
      thread.unread > 0 && h("span", { class: "sr" }, "Belum dibaca"),
      thread.attachments && h("span", { class: "clip", role: "img", "aria-label": "Ada lampiran", title: "Ada lampiran" }, icon("clip")),
      thread.flagged && h("span", { class: "star", role: "img", "aria-label": "Berbintang" }, icon("star"))),
    h("span", { class: "line" }, h("span", { class: "snippet" }, m.snippet), dot(m.accountId))), h("label", { class: "pick-area" }, box));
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
  const text = `${num(state.selected.size)} percakapan`;
  await task(ids, text);
  clearSelection();
});
const pickedThreads = () => threadsShown.filter((t) => state.selected.has(t.latest.id));
export const canArchive = () => !["archive", "junk", "trash", "drafts", "outbox"].includes(state.place);
export const archivePicked = () => canArchive() && movePicked("move_messages", { target: { role: "archive" } }, "Arsip");
export async function sendPickedTo() {
  if (state.place === "drafts") return;
  const chosen = await chooseTarget(pickedThreads().map((t) => t.latest.accountId), { role: state.place, folder: state.place === "folder" ? state.folder : null });
  if (chosen) await movePicked("move_messages", { target: chosen.target }, chosen.name);
}
const movePicked = (command, args, where) => forPicked(async (ids, text) => {
  const moved = await invoke(command, { ids, ...args });
  if (state.open && ids.includes(state.open.id)) closeReader();
  const none = command === "delete_messages" ? `${text} dihapus permanen.` : `${text} sudah ada di ${where}.`;
  movedToast(moved.length ? `${text} dipindah ke ${where}.` : none, moved);
});

export async function removePicked() {
  if (state.place === "trash" && !(await confirm("Hapus permanen?", `${num(pickedIds().length)} email akan dihapus dari komputer ini dan dari server. Ini tidak bisa dibatalkan.`, "Hapus permanen", { danger: true }))) return;
  await movePicked("delete_messages", {}, "Sampah");
}
export const markPicked = (seen) => forPicked(async (ids, text) => { await invoke("set_seen", { ids, seen }); toast(`${text} ditandai ${seen ? "sudah" : "belum"} dibaca.`); });
export const starPicked = () => forPicked(async (ids, text) => { await invoke("set_flagged", { ids, flagged: true }); toast(`${text} diberi bintang.`); });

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
  $("filters").hidden = active || state.place === "outbox";
  if (!active) return bar.replaceChildren();
  const all = checkbox("Pilih semua yang tampil", count > 0 && count === threadsShown.length, (on) => (on ? selectAll() : (state.selected.clear(), state.selecting = true, renderSelection())), { title: "Pilih semua yang tampil (Ctrl+A)" });
  all.indeterminate = count > 0 && count < threadsShown.length;
  const tool = (name, label, run, props = {}) => iconButton(name, label, run, { disabled: !count, ...props });
  const back = ["junk", "trash", "archive"].includes(state.place);
  const toInbox = { junk: "Bukan spam, pindah ke Kotak Masuk", trash: "Pulihkan ke Kotak Masuk", archive: "Pindah ke Kotak Masuk" }[state.place];
  bar.replaceChildren(...[all, h("strong", { role: "status" }, count ? `${num(count)} dipilih` : "Pilih email"), h("span", { class: "grow" }),
    tool("read", "Tandai sudah dibaca", () => markPicked(true)),
    tool("unread", "Tandai belum dibaca (U)", () => markPicked(false)),
    !["junk", "trash"].includes(state.place) && tool("star", "Beri bintang (S)", starPicked),
    back && tool("inbox", toInbox, () => movePicked("move_messages", { target: { role: "inbox" } }, "Kotak Masuk")),
    canArchive() && tool("archive", "Arsipkan (E)", archivePicked),
    state.place !== "drafts" && tool("move", "Pindahkan ke… (V)", sendPickedTo),
    tool("trash", state.place === "trash" ? "Hapus permanen (Delete)" : "Hapus (Delete)", removePicked),
    iconButton("close", "Selesai memilih (Esc)", clearSelection)].filter(Boolean));
  if (key) ([...bar.querySelectorAll("[title]")].find((b) => b.title === key && !b.disabled) ?? all).focus();
}

function draftRow(draft) {
  return h("button", { type: "button", class: "item", "data-id": `d${draft.id}`, onclick: () => actions.openDraft(draft.id) },
    avatar(draft.to),
    h("span", { class: "line" }, h("span", { class: "who" }, `Kepada: ${draft.to || "-"}`), h("time", {}, shortDate(draft.updatedAt))),
    h("span", { class: "line" }, h("span", { class: "subject" }, draft.subject || "(tanpa subjek)"), h("span", { class: "tag", title: "Draf di komputer ini" }, "Draf lokal")),
    h("span", { class: "line" }, h("span", { class: "snippet" }, draft.body.slice(0, 160)), dot(draft.accountId)));
}

const OUTBOX = { queued: "Menunggu dikirim", sending: "Sedang dikirim", failed: "Gagal dikirim", uncertain: "Belum pasti terkirim" };

function outboxRow(draft) {
  const send = async () => {
    if (draft.status === "uncertain" && !(await confirm("Kirim ulang email ini?",
      "Email ini mungkin sudah sampai. Jika dikirim ulang, penerima bisa mendapatkannya dua kali. Periksa folder Terkirim lebih dulu.", "Kirim ulang", { danger: true }))) return;
    await attempt(async () => { await invoke("send_draft", { id: draft.id, at: null }); toast("Email akan dikirim lagi."); });
  };
  const remove = async () => {
    if (await confirm("Hapus email ini?", "Email dihapus dari Kotak Keluar dan tidak bisa dikembalikan.", "Hapus", { danger: true }))
      await attempt(() => invoke("delete_draft", { id: draft.id }));
  };
  // Diurungkan dulu, jadi jika aplikasi mati di tengahnya email tetap ada sebagai draf.
  const now = () => attempt(async () => { await invoke("undo_send", { id: draft.id }); await invoke("send_draft", { id: draft.id, at: null }); toast("Email akan dikirim sebentar lagi."); });
  const scheduled = draft.status === "queued" && draft.sendAt > Date.now() / 1000 + 60;
  const stuck = draft.status === "failed" || draft.status === "uncertain";
  return h("div", { class: "item outgoing", "data-id": `o${draft.id}` },
    h("span", { class: "line" }, dot(draft.accountId), h("span", { class: "who" }, `Kepada: ${draft.to || draft.cc || draft.bcc}`), h("time", {}, shortDate(draft.updatedAt))),
    h("span", { class: "subject" }, draft.subject || "(tanpa subjek)"),
    h("p", { class: stuck ? "bad" : "" }, h("strong", {}, scheduled ? `Terjadwal ${dateTime(draft.sendAt)}` : OUTBOX[draft.status]), draft.error ? ` — ${draft.error}` : ""),
    h("div", { class: "actions" },
      draft.status === "queued" && button(scheduled ? "Batalkan jadwal" : "Urungkan", () => actions.undoSend(draft.id)),
      scheduled && button("Kirim sekarang", now),
      stuck && button(draft.status === "failed" ? "Coba lagi" : "Kirim ulang", send, { class: "primary" }),
      stuck && button("Ubah", () => actions.openDraft(draft.id)),
      stuck && button("Hapus", remove)));
}

let request = 0;
/** Memuat ulang daftar tanpa memindahkan fokus atau posisi gulir. */
export async function loadList({ reset = false } = {}) {
  const current = ++request;
  const box = $("rows");
  if (reset) { box.replaceChildren(h("p", { class: "empty" }, "Memuat…")); box.scrollTop = 0; }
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
    if (current === request) box.replaceChildren(h("div", { class: "empty" }, h("p", { class: "bad" }, String(error)), button("Coba lagi", () => loadList({ reset: true }))));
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
    if (more) box.append(button("Muat lebih banyak", () => { state.limit += 100; loadList(); }, { class: "quiet more" }));
  }
  box.scrollTop = top;
  renderSelection();
  if (focused) (box.querySelector(picking ? `[data-pick="${picking}"]` : `[data-id="${focused}"]`) ?? box.querySelector("[data-id]"))?.focus({ preventScroll: true });
}

function emptyText() {
  if (state.search.trim()) return "Tidak ada email yang cocok.";
  if (state.filter !== "all") return "Tidak ada email dengan saringan ini.";
  const waiting = state.accounts.some((a) => a.state === "new" && (state.account === null || a.id === state.account));
  return waiting ? "Email sedang diunduh…" : EMPTY[state.place];
}
