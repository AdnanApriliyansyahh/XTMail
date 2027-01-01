// Membaca percakapan. Isi email tampil di iframe `sandbox` tanpa izin script.
import { $, attempt, avatar, button, confirm, h, iconButton, invoke, longDate, MAILVIEW, nameOf, shortDate, size, toast } from "./dom.js";
import { backupText } from "./backup.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { chooseTarget } from "./move.js";
import { accountOf, actions, state } from "./state.js";

let messages = [];
let signature = "";

export function closeReader() {
  state.open = null;
  messages = [];
  signature = "";
  $("reader").replaceChildren(h("p", { class: "empty" }, state.accounts.length ? tr("Pilih email untuk dibaca.") : tr("Tambahkan akun untuk mulai menerima email.")));
}

export async function openThread(thread) {
  const id = thread.latest.id;
  state.open = { ids: thread.ids, id };
  $("rows").querySelectorAll("[data-ids]").forEach((row) =>
    row.dataset.ids === thread.ids.join() ? row.setAttribute("aria-current", "true") : row.removeAttribute("aria-current"));
  signature = "";
  await refresh();
  if (thread.unread > 0) await attempt(() => invoke("set_seen", { ids: thread.ids, seen: true }));
}

/** Menyegarkan percakapan yang terbuka. Isi yang sedang dibaca tidak dimuat ulang jika tidak berubah. */
export async function refresh() {
  if (!state.open) return;
  const { id } = state.open;
  let found;
  try {
    found = await invoke("conversation", { id });
  } catch (error) {
    if (state.open?.id === id) $("reader").replaceChildren(h("p", { class: "empty bad" }, String(error)));
    return;
  }
  if (state.open?.id !== id) return;
  if (!found.some((m) => m.id === id)) return closeReader();
  messages = found;
  const next = JSON.stringify([id, found.map((m) => [m.id, m.role])]);
  if (next === signature) return renderToolbar();
  signature = next;
  await render();
}

const shown = () => messages.find((m) => m.id === state.open.id);

/** Email percakapan yang ikut dipindah atau dihapus: hanya yang terlihat di daftar ini. */
const targets = () => state.open.ids;

const act = (message, task) => attempt(async () => { await task(); closeReader(); toast(message); });

const moving = (message, task) => attempt(async () => { const moved = await task(); closeReader(); movedToast(message, moved); });

/** Memindah atau menghapus selalu bisa diurungkan, kecuali yang dihapus permanen. */
export function movedToast(message, moved) {
  toast(message, moved.length > 0 && { label: tr("Urungkan"), run: () => attempt(async () => {
    toast(tr("Mengembalikan email…"), null, 30);
    await invoke("restore_messages", { items: moved });
    toast(tr("Email dikembalikan."));
  }) }, 8);
}

function renderToolbar() {
  const m = shown();
  const bar = $("reader").querySelector(".toolbar");
  if (!m || !bar) return;
  const flagged = messages.some((x) => x.flagged);
  const ids = targets();
  const move = (role, text) => () => moving(text, () => invoke("move_messages", { ids, target: { role } }));
  const buttons = [
    iconButton("star", tr("Bintang (S)"), star, { "aria-pressed": String(flagged) }),
    iconButton("unread", tr("Tandai belum dibaca (U)"), unread),
    m.role === "junk" && button(tr("Bukan spam"), move("inbox", tr("Dipindah ke Kotak Masuk."))),
    m.role === "trash" && button(tr("Pulihkan"), move("inbox", tr("Dipindah ke Kotak Masuk."))),
    m.role === "archive" && iconButton("inbox", tr("Pindah ke Kotak Masuk"), move("inbox", tr("Dipindah ke Kotak Masuk."))),
    ARCHIVABLE.includes(m.role) && iconButton("archive", tr("Arsipkan (E)"), archive),
    m.role !== "drafts" && iconButton("move", tr("Pindahkan ke… (V)"), moveElsewhere),
    m.role === "inbox" && iconButton("junk", tr("Tandai sebagai spam"), move("junk", tr("Dipindah ke Spam."))),
    m.role === "trash"
      ? button([icon("trash"), tr("Hapus permanen")], remove, { title: tr("Hapus permanen (Delete)"), class: "danger-quiet" })
      : iconButton("trash", tr("Hapus (Delete)"), remove),
  ].filter(Boolean);
  const focused = bar.contains(document.activeElement) ? document.activeElement.title : null;
  bar.replaceChildren(...buttons);
  if (focused) buttons.find((b) => b.title === focused)?.focus();
}

const ARCHIVABLE = ["inbox", "sent", "other"];
export function archive() {
  if (state.open && ARCHIVABLE.includes(shown()?.role)) moving(tr("Dipindah ke Arsip."), () => invoke("move_messages", { ids: targets(), target: { role: "archive" } }));
}

export async function moveElsewhere() {
  const m = state.open && shown();
  if (!m || m.role === "drafts") return;
  const ids = targets();
  const chosen = await chooseTarget([m.accountId], { role: m.role, folder: state.place === "folder" ? state.folder : null });
  if (chosen) moving(tr`Dipindah ke ${chosen.name}.`, () => invoke("move_messages", { ids, target: chosen.target }));
}

export function star() {
  if (!state.open) return;
  const flagged = messages.filter((m) => m.flagged).map((m) => m.id);
  attempt(() => invoke("set_flagged", flagged.length ? { ids: flagged, flagged: false } : { ids: [state.open.id], flagged: true }));
}

export function unread() {
  if (state.open) act(tr("Ditandai belum dibaca."), () => invoke("set_seen", { ids: [state.open.id], seen: false }));
}

export async function remove() {
  if (!state.open) return;
  const ids = targets();
  if (shown()?.role !== "trash") return moving(tr("Dipindah ke Sampah."), () => invoke("delete_messages", { ids }));
  const many = ids.length > 1 ? tr`${ids.length} email` : tr("Email ini");
  if (await confirm(tr("Hapus permanen?"), tr`${many} akan dihapus dari komputer ini dan dari server. Ini tidak bisa dibatalkan.`, tr("Hapus permanen"), { danger: true }))
    act(tr("Email dihapus permanen."), () => invoke("delete_messages", { ids }));
}

export function reply(kind) {
  if (state.open) actions.compose(kind, state.open.id);
}

async function render() {
  const reader = $("reader");
  const current = shown();
  const account = accountOf(current.accountId);
  const heads = messages.map((m) => (m.id === current.id ? openMessage(m) : closedMessage(m)));
  reader.replaceChildren(
    h("header", { class: "subject-line" },
      h("div", { class: "about" }, h("h2", {}, current.subject || tr("(tanpa subjek)")),
        account && state.accounts.length > 1 && h("p", { class: "via" }, h("span", { class: `dot c${account.color}` }), h("span", { class: "mono" }, account.email))),
      h("div", { class: "toolbar", role: "toolbar", "aria-label": tr("Tindakan email") })),
    h("div", { class: "reader-scroll" }, h("div", { class: "conversation" }, heads)),
    h("footer", { class: "reply-bar" },
      button([icon("reply"), tr("Balas")], () => reply("reply"), { class: "primary", title: tr("Balas (R)") }),
      button([icon("replyAll"), tr("Balas Semua")], () => reply("replyAll"), { title: tr("Balas semua (A)") }),
      button([icon("forward"), tr("Teruskan")], () => reply("forward"), { title: tr("Teruskan (F)") }),
      h("span", { class: "grow" }), h("span", { class: "kept" }, tr`Tersimpan di komputer ini · ${backupText()}`)));
  renderToolbar();
  reader.querySelector(".message.open")?.scrollIntoView({ block: "nearest" });
}

const closedMessage = (m) => h("button", { type: "button", class: "message closed", onclick: () => { state.open.id = m.id; refresh(); } },
  avatar(nameOf(m.from), { class: "small" }), h("strong", {}, nameOf(m.from)), h("span", { class: "snippet" }, m.snippet), h("time", {}, shortDate(m.date)));

function openMessage(m) {
  const list = (label, people) => people.length > 0 && h("p", { class: "people" }, `${label}: `, h("span", { class: "mono" }, people.map((p) => (p.name ? `${p.name} <${p.addr}>` : p.addr)).join(", ")));
  const extras = h("div", { class: "extras" });
  const files = h("div", { class: "attachments" });
  const holder = h("div", { class: "body" });
  const frame = () => h("iframe", { sandbox: "allow-popups", referrerpolicy: "no-referrer", title: tr`Isi email dari ${nameOf(m.from)}`, src: `${MAILVIEW}/message/${m.id}?${Date.now()}` });
  holder.append(frame());
  const load = () => attempt(async () => {
    const detail = await invoke("message", { id: m.id });
    extras.replaceChildren(
      detail.images === "blocked" ? h("div", { class: "banner" }, h("p", {}, tr("Gambar dari internet diblokir supaya pengirim tidak tahu email ini dibuka.")),
        button(tr("Tampilkan gambar"), () => attempt(async () => { await invoke("allow_images", { id: m.id }); holder.replaceChildren(frame()); await load(); }))) : "");
    const sender = ["inbox", "archive", "other"].includes(m.role) && await invoke("campaign_sender", { message: m.id }).catch(() => null);
    if (sender?.[1] === "active") {
      const notice = h("div", { class: "banner calm" }, h("p", {}, tr`${sender[0]} adalah penerima kampanye Anda. Jika ia minta berhenti, tandai di sini.`),
        button(tr("Hentikan langganan"), () => attempt(async () => { await invoke("unsubscribe_contact", { email: sender[0] }); notice.remove(); toast(tr("Alamat ini tidak akan menerima kampanye lagi.")); })));
      extras.append(notice);
    }
    if (detail.reminder) extras.append(reminder(m, detail.reminder));
    files.replaceChildren(
      detail.attachments.length ? h("ul", { class: "files", "aria-label": tr("Lampiran") }, detail.attachments.map(attachment)) : "");
  });
  load();
  const contact = h("span", { class: "to-contact" });
  if (["inbox", "archive", "other"].includes(m.role)) showContact(contact, m.from);
  return h("section", { class: "message open" },
    h("header", {}, avatar(nameOf(m.from), { class: "large" }), h("div", { class: "sender" },
      h("div", { class: "line" }, h("strong", {}, nameOf(m.from)), m.from.name && h("span", { class: "mono address" }, m.from.addr), h("time", {}, longDate(m.date))),
      list(tr("Kepada"), m.to), list("Cc", m.cc)), contact),
    extras, holder, files);
}

/** Pengirim yang belum ada di Kontak bisa langsung disimpan (KT-9). */
async function showContact(slot, from) {
  if (!from.addr || state.accounts.some((a) => a.email.toLowerCase() === from.addr.toLowerCase())) return;
  const id = await invoke("contact_by_email", { email: from.addr }).catch(() => undefined);
  if (id === undefined) return;
  slot.replaceChildren(id === null
    ? button([icon("userPlus"), tr("Simpan ke Kontak")], async () => { if (await actions.saveContact(from)) await showContact(slot, from); }, { class: "quiet" })
    : button([icon("users"), tr("Buka di Kontak")], () => actions.openContact(id), { class: "quiet" }));
}

function reminder(m, at) {
  const due = at * 1000 <= Date.now();
  const box = h("div", { class: due ? "banner" : "banner calm" },
    h("p", {}, due ? tr`Belum ada balasan sejak ${longDate(m.date)}.` : tr`Anda akan diingatkan ${longDate(at)} jika email ini belum dibalas.`),
    button(due ? tr("Tandai selesai") : tr("Batalkan pengingat"), () => attempt(async () => { await invoke("dismiss_reminder", { message: m.id }); box.remove(); toast(tr("Pengingat dihapus.")); })));
  return box;
}

function attachment(file) {
  const label = h("span", {}, tr("Simpan"));
  const save = button([icon("download"), label], async () => {
    if (file.dangerous && !(await confirm(tr("File ini bisa berbahaya"), [
      h("p", { class: "mono" }, file.filename),
      tr("File jenis ini bisa menjalankan program di komputer Anda. Simpan hanya jika Anda mengenal pengirimnya dan memang menunggu file ini."),
    ], tr("Tetap simpan"), { danger: true }))) return;
    save.disabled = true;
    label.textContent = tr("Mengunduh…");
    await attempt(async () => { if (await invoke("save_attachment", { id: file.id })) toast(tr`${file.filename} tersimpan.`); });
    save.disabled = false;
    label.textContent = tr("Simpan");
  }, { "aria-label": tr`Simpan ${file.filename}` });
  return h("li", {}, icon("clip"), h("span", { class: "filename" }, file.filename), h("span", { class: "size" }, size(file.size)),
    file.dangerous && h("span", { class: "mark auth" }, tr("Berisiko")), save);
}
