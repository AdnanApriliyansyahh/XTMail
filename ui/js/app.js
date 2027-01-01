import { $, attempt, confirm, h, invoke, listen, toast, WINDOWS, windowControls } from "./dom.js";
import { changeLanguage, language, translatePage, tr } from "./i18n.js";
import { icon } from "./icons.js";
import { actions, state } from "./state.js";
import { addAccount, renderAccounts, renderBanners } from "./accounts.js";
import { accountRemoved, closeCompose, compose, dropUntouched, flush, openDraft, sendCurrent, undoSend } from "./compose.js";
import { addFolder, archivePicked, clearSelection, loadList, markPicked, pickFocused, removePicked, renderPlaces, selectAll, sendPickedTo, starPicked, toggleSelecting } from "./list.js";
import * as settings from "./settings.js";
import { startHead, switchTheme } from "./head.js";
import { announceRestored, loadBackup, restoreBackup } from "./backup.js";
import * as campaigns from "./campaigns.js";
import * as contacts from "./contacts.js";
import { confirmQuit, isLocked, lockScreen } from "./lock.js";
import * as reports from "./reports.js";
import { archive, closeReader, moveElsewhere, openThread, refresh as refreshReader, remove, reply, star, unread } from "./reader.js";

async function loadAccounts() {
  state.accounts = await invoke("accounts");
  renderAccounts();
  renderBanners();
  if (!state.open) closeReader();
}

async function loadCounts() {
  state.counts = await invoke("counts", { account: state.account });
  // Folder yang sedang dibuka bisa hilang dari server.
  if (state.place === "folder" && !state.counts.folders.some((f) => f.id === state.folder)) return show({ place: "inbox", folder: null });
  renderPlaces();
  renderAccounts();
}

const refresh = () => attempt(() => Promise.all([loadCounts(), loadList(), refreshReader()]));

const VIEWS = { contacts, campaigns, reports, settings };

/** Berpindah layar. Layar yang ditinggalkan menyimpan ketikan terakhirnya lebih dulu. */
async function go(view) {
  if (state.view === view) return true;
  if ((await VIEWS[state.view]?.leave?.()) === false) return false;
  state.view = view;
  $("app").dataset.view = view;
  document.querySelectorAll(".dock [data-view]").forEach((b) => (b.dataset.view === view ? b.setAttribute("aria-current", "page") : b.removeAttribute("aria-current")));
  $("view").hidden = view === "mail";
  $("view").replaceChildren();
  startHead(view);
  if (view === "mail") await refresh(); else await VIEWS[view].open($("view"));
  return true;
}

let waitingMessage = null; // email dari notifikasi yang diklik selagi terkunci

/** `part` adalah id bagian yang langsung ditampilkan. */
async function openSettings(part) {
  if (!document.querySelector("dialog[open]") && (await go("settings")) && part) settings.reveal(part);
}

/** Menyimpan ketikan, mengunci di Rust, lalu menutup layar sampai PIN benar. */
async function lock() {
  if (isLocked() || $("app").hidden) return;
  // Gagal menyimpan tidak boleh membatalkan kunci. Ketikannya tetap ada di belakang layar.
  await Promise.allSettled([flush(), VIEWS[state.view]?.leave?.()]);
  if (!(await attempt(() => invoke("lock_app")))) return;
  await lockScreen();
  await attempt(async () => { await loadPin(); await loadBackup(); await loadAccounts(); await refresh(); });
  await VIEWS[state.view]?.refresh();
  await openWaiting();
}
async function openWaiting() {
  const message = waitingMessage;
  waitingMessage = null;
  if (message) await openMessage(message);
}
const loadPin = async () => { $("lock").hidden = !(await invoke("lock_state")).enabled; };

/** Banyak perubahan beruntun saat sinkronisasi cukup digambar sekali. */
function throttled(task, wait) {
  let timer = null, again = false;
  const run = async () => {
    again = false;
    // Setelah kunci dibuka, semuanya dimuat ulang.
    if (!isLocked()) await task();
    timer = setTimeout(() => { timer = null; if (again) start(); }, wait);
  };
  const start = () => { if (timer) again = true; else { timer = -1; run(); } };
  return start;
}

async function show(changes) {
  Object.assign(state, { limit: 100 }, changes);
  closeReader();
  renderAccounts();
  renderBanners();
  renderPlaces();
  await attempt(() => Promise.all([loadCounts(), loadList({ reset: true })]));
}

const clearSearch = () => { $("search").value = ""; return { search: "", filter: "all" }; };

Object.assign(actions, {
  compose, openDraft, openThread, undoSend, refresh, lock,
  pinChanged: (enabled) => { $("lock").hidden = !enabled; },
  selectPlace: (place, folder = null) => show({ place, folder, ...clearSearch() }),
  selectAccount: (account) => {
    const own = state.place !== "folder" || account === null || state.counts.folders.some((f) => f.id === state.folder && f.account === account);
    return show({ account, ...(own ? {} : { place: "inbox", folder: null }), ...clearSearch() });
  },
  addAccount: async () => {
    const id = await addAccount();
    if (id) await attempt(loadAccounts);
    settings.accountsChanged();
  },
  openCampaign: async (id) => { if (await go("campaigns")) await campaigns.show(id); },
  saveContact: ({ name, addr }) => contacts.save({ name, email: addr }),
  openContact: async (id) => { if (await go("contacts")) await contacts.reveal(id); },
  readMessage: async (id) => { if (await go("mail")) await openThread({ ids: [id], latest: { id }, unread: 0 }); },
  openBackup: () => openSettings("backup-settings"),
  restoreBackup,
  accountDeleted: async (id) => {
    if (state.account === id) state.account = null;
    accountRemoved(id);
    await attempt(loadAccounts);
    await show({});
    settings.accountsChanged();
    const view = VIEWS[state.view];
    await (view?.accountRemoved ?? view?.refresh)?.();
  },
});

function moveInList(step) {
  const rows = [...$("rows").querySelectorAll("[data-id], .more")];
  const at = rows.indexOf(document.activeElement.closest?.("[data-id], .more"));
  const open = rows.findIndex((r) => r.getAttribute("aria-current"));
  rows[Math.max(0, Math.min(rows.length - 1, (at >= 0 ? at : open) + step))]?.focus();
}

const KEYS = {
  n: () => compose("new"), r: () => reply("reply"), a: () => reply("replyAll"), f: () => reply("forward"),
  // Selama ada yang dipilih, tombol berlaku untuk pilihan itu.
  s: () => (state.selected.size ? starPicked() : star()),
  u: () => (state.selected.size ? markPicked(false) : unread()),
  e: () => (state.selected.size ? archivePicked() : archive()),
  v: () => (state.selected.size ? sendPickedTo() : moveElsewhere()),
  Delete: () => (state.selected.size ? removePicked() : remove()),
  x: pickFocused, Escape: clearSelection,
  ArrowDown: () => moveInList(1), ArrowUp: () => moveInList(-1), j: () => moveInList(1), k: () => moveInList(-1),
};

function focusSearch() {
  const box = state.view === "mail" ? $("search") : document.querySelector("#head-search [data-search], #view [data-search]");
  box?.focus();
  box?.select();
}

function onKey(event) {
  if (event.key.toLowerCase() === "l" && event.ctrlKey && !$("lock").hidden) { event.preventDefault(); return lock(); }
  // Esc dipakai browser untuk menutup menu.
  if (document.querySelector("dialog[open]") || (event.key === "Escape" && document.querySelector(".menu:popover-open"))) return;
  const inCompose = $("compose").contains(document.activeElement);
  const other = VIEWS[state.view];
  if (event.key === "F5") { event.preventDefault(); return sync(); }
  if (event.key === "," && event.ctrlKey) { event.preventDefault(); return openSettings(); }
  if (event.key.toLowerCase() === "k" && event.ctrlKey && !inCompose) { event.preventDefault(); return focusSearch(); }
  if (inCompose) {
    if (event.key === "Escape") { event.preventDefault(); closeCompose(); }
    if (event.key === "Enter" && event.ctrlKey) { event.preventDefault(); sendCurrent(); }
    return;
  }
  if (event.key.toLowerCase() === "a" && event.ctrlKey && !other && state.place !== "outbox" && !event.target.matches("input:not([type=checkbox]), textarea, select")) { event.preventDefault(); return selectAll(); }
  if (event.ctrlKey || event.altKey || event.metaKey) return;
  if (event.target.matches("input:not([type=checkbox]), textarea, select")) {
    if (other) return;
    if (event.key === "Escape" && event.target === $("search")) { $("search").value = ""; search(); $("rows").querySelector("[data-id]")?.focus(); }
    if (event.key === "ArrowDown" && event.target === $("search")) { event.preventDefault(); $("rows").querySelector("[data-id]")?.focus(); }
    return;
  }
  if (other && event.key === "Escape") return other.escape?.();
  const action = event.key === "/" ? focusSearch : (other ? other.keys ?? {} : KEYS)[event.key];
  if (action) { event.preventDefault(); action(); }
}

/** Menu kecil muncul di bawah tombolnya dan tidak keluar dari jendela. */
function placeMenu(menu, opener) {
  const at = opener.getBoundingClientRect();
  menu.style.left = `${Math.max(12, Math.min(at.left, innerWidth - 320))}px`;
  menu.style.top = `${at.bottom + 8}px`;
}
function menuKeys(event) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  event.stopPropagation();
  if (!step) return;
  event.preventDefault();
  const buttons = [...event.currentTarget.querySelectorAll("button:not(.manage)")];
  buttons[(buttons.indexOf(document.activeElement) + step + buttons.length) % buttons.length]?.focus();
}

const sync = () => attempt(async () => { await invoke("sync_now"); toast(tr("Memeriksa email baru…"), null, 2); });

let searchTimer;
function search() {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    if (state.search === $("search").value) return;
    Object.assign(state, { search: $("search").value, limit: 100 });
    loadList();
  }, 200);
}

function mailto(address) {
  const url = new URL(address);
  // Hanya penerima dan subjek. Isi dari link tidak dipakai supaya pengguna tidak
  // mengirim kalimat yang tidak ia tulis.
  let to = url.pathname;
  try { to = decodeURIComponent(to); } catch { /* biarkan apa adanya */ }
  compose("new", null, { to, subject: url.searchParams.get("subject") ?? "" });
}

async function openLink(address) {
  if (/^mailto:/i.test(address)) return mailto(address);
  if (!/^https?:/i.test(address)) return toast(tr("Jenis link ini tidak bisa dibuka."));
  const url = new URL(address);
  const ok = await confirm(tr("Buka link ini di browser?"), [
    h("p", {}, tr("Link ini menuju "), h("strong", { class: "mono" }, url.host)),
    h("p", { class: "mono link" }, address),
  ], tr("Buka"));
  if (ok) attempt(() => invoke("open_link", { url: address }));
}

/** Pertanyaan dari menu tray harus terlihat walau jendela sedang tersembunyi. */
async function ask(...question) {
  await invoke("show_window");
  return confirm(...question);
}

/** Dari notifikasi: membuka email itu di kotak masuk gabungan. */
async function openMessage(id) {
  if (isLocked() || $("app").hidden) { waitingMessage = id; return; }
  if (document.querySelector("dialog[open]") || !(await go("mail"))) return;
  await show({ place: "inbox", account: null, ...clearSearch() });
  const row = [...$("rows").querySelectorAll("[data-ids]")].find((r) => r.dataset.ids.split(",").includes(String(id)));
  // Email terkirim yang belum dibalas tidak ada di Kotak Masuk.
  if (row) { row.click(); row.focus(); } else await openThread({ ids: [id], latest: { id }, unread: 0 });
}

async function onClosing() {
  if (isLocked()) {
    await invoke("show_window");
    if (await confirmQuit()) invoke("quit");
    return;
  }
  try {
    await flush();
    await VIEWS[state.view]?.leave?.();
    // Follow-up yang baru waktunya nanti tidak perlu ditunggu.
    const later = (c) => c.parentId && c.nextAt > Date.now() / 1000 + 3600;
    const running = (await invoke("campaigns")).filter((c) => c.status === "scheduled" || (c.status === "running" && !later(c))).length;
    if (running && !(await ask(tr("Kampanye belum selesai"), tr`${running} kampanye masih berjalan atau terjadwal. Kampanye hanya terkirim selama aplikasi terbuka, dan lanjut sendiri saat aplikasi dibuka lagi.`, tr("Tutup aplikasi"), { no: tr("Biarkan terbuka") }))) return;
    const waiting = (await invoke("outbox", { account: null })).filter((d) => d.status === "queued" || d.status === "sending").length;
    if (waiting && !(await ask(tr("Masih ada email yang belum terkirim"), tr`${waiting} email masih menunggu. Jika aplikasi ditutup sekarang, email itu baru dikirim saat aplikasi dibuka lagi.`, tr("Tutup aplikasi"), { no: tr("Tunggu") }))) return;
  } catch (error) {
    if (!(await ask(tr("Draf belum tersimpan"), tr`${error} Tulisan terakhir bisa hilang.`, tr("Tetap tutup"), { danger: true }))) return;
  }
  await dropUntouched().catch(() => {});
  invoke("quit");
}

function wire() {
  document.querySelectorAll(".dock [data-view]").forEach((b) => b.addEventListener("click", () => {
    if (b.dataset.view === "mail" && state.view === "mail") actions.selectPlace("inbox"); else go(b.dataset.view);
  }));
  $("new").addEventListener("click", () => compose("new"));
  $("new-folder").addEventListener("click", addFolder);
  $("add-account").addEventListener("click", actions.addAccount);
  $("sync").addEventListener("click", sync);
  $("select").addEventListener("click", toggleSelecting);
  $("lock").addEventListener("click", lock);
  $("theme").addEventListener("click", async () => { const theme = await switchTheme(); if (theme) settings.themeChanged(theme); });
  for (const [menu, opener] of [["account-menu", "account-button"], ["folder-menu", "more-folders"]]) {
    $(menu).addEventListener("beforetoggle", (e) => { if (e.newState === "open") placeMenu($(menu), $(opener)); });
    $(menu).addEventListener("toggle", (e) => { if (e.newState === "open") ($(menu).querySelector("[aria-current]") ?? $(menu).querySelector("button"))?.focus(); });
    $(menu).addEventListener("keydown", menuKeys);
  }
  $("search").addEventListener("input", search);
  $("filters").addEventListener("click", (e) => {
    const filter = e.target.dataset.filter;
    if (filter) { Object.assign(state, { filter, limit: 100 }); renderPlaces(); loadList({ reset: true }); }
  });
  document.addEventListener("keydown", onKey);
  if (!WINDOWS) reportUse();
  listen("mail", throttled(refresh, 400));
  listen("accounts", throttled(() => attempt(async () => { await loadAccounts(); await loadCounts(); settings.accountsChanged(); }), 400));
  listen("contacts", throttled(() => VIEWS[state.view]?.refresh(), 400));
  listen("campaigns", throttled(() => VIEWS[state.view]?.refresh(), 400));
  listen("lock", lock);
  listen("backup", () => isLocked() || attempt(async () => { await loadBackup(); renderBanners(); VIEWS[state.view]?.backupChanged?.(); }));
  listen("link", (e) => openLink(e.payload));
  listen("closing", onClosing);
  listen("hidden", () => isLocked() || attempt(async () => { await flush(); await VIEWS[state.view]?.leave?.(); }));
  listen("open", (e) => openMessage(e.payload));
  listen("compose", () => { if (!document.querySelector("dialog[open]")) compose("new"); });
}

/** Ketikan terakhir disimpan dulu, karena halaman dimuat ulang. */
/** Windows tahu kapan laptop terakhir disentuh. Di Linux tidak selalu, jadi dikabari dari sini. */
function reportUse() {
  let last = 0;
  const report = () => {
    if (Date.now() - last < 15_000) return;
    last = Date.now();
    invoke("touched").catch(() => {});
  };
  for (const name of ["keydown", "pointerdown", "pointermove", "wheel"]) addEventListener(name, report, { capture: true, passive: true });
}

actions.switchLanguage = async (next) => {
  await flush();
  if ((await VIEWS[state.view]?.leave?.()) === false) throw tr("Draf belum tersimpan");
  await dropUntouched().catch(() => {});
  const { autostart, version, ...saved } = await invoke("settings");
  await invoke("save_settings", { settings: { ...saved, language: next } });
  changeLanguage(next);
};

let wired = false;
async function start() {
  $("retry").hidden = $("restore").hidden = true;
  $("status").textContent = tr("Membuka database…");
  try {
    // Bahasa yang tersimpan di database menang atas dugaan di awal.
    const saved = await invoke("open_database", { language });
    if (saved !== language) return changeLanguage(saved);
    // Sebelum layar kunci, supaya tombol tutup dan notifikasi sudah didengar.
    if (!wired) wire();
    wired = true;
    if ((await invoke("lock_state")).locked) await lockScreen();
    await loadPin();
    state.providers = await invoke("login_providers");
    await loadBackup();
    await loadAccounts();
  } catch (error) {
    $("status").textContent = String(error);
    $("retry").hidden = $("restore").hidden = false;
    $("retry").focus();
    return;
  }
  $("start").hidden = true;
  $("app").hidden = $("theme").hidden = false;
  startHead(state.view);
  await show({});
  announceRestored();
  if (state.accounts.length === 0) actions.addAccount();
  await openWaiting();
}

translatePage();
document.querySelectorAll("[data-icon]").forEach((e) => e.append(icon(e.dataset.icon)));
$("titlebar").append(windowControls());
$("retry").addEventListener("click", start);
$("restore").addEventListener("click", restoreBackup);
start();
