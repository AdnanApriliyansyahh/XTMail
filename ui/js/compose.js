// Jendela tulis email. Semua ketikan disimpan otomatis ke database (TL-3).
import { withSuggestions } from "./addresses.js";
import { createBody, showPreview } from "./body.js";
import { $, attempt, button, confirm, h, hideToast, iconButton, invoke, size, toast } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { dateTime, option } from "./parts.js";
import { chooseReply } from "./replies.js";
import { chooseTime } from "./schedule.js";
import { accountOf, actions, state } from "./state.js";

const DELAY = 400;
const REMIND = [[0, tr("Pengingat: tidak")], [1, tr("Pengingat: 1 hari")], [3, tr("Pengingat: 3 hari")], [7, tr("Pengingat: 7 hari")], [14, tr("Pengingat: 14 hari")]];
let current = null; // { id, fresh, inputs, body, sender, timer, saving, saved }

const read = () => {
  const { id, inputs: i, body } = current;
  return { id, accountId: Number(i.from.value), to: i.to.value, cc: i.cc.value, bcc: i.bcc.value, subject: i.subject.value, remindDays: Number(i.remind.value), ...body.read() };
};

function changed() {
  const draft = current;
  draft.fresh = false;
  draft.status.textContent = tr("Menyimpan…");
  clearTimeout(draft.timer);
  draft.timer = setTimeout(() => flush().catch(() => {}), DELAY);
}

/** Menyimpan perubahan yang belum tersimpan. Gagal simpan selalu terlihat dan dilempar. */
export async function flush() {
  const draft = current;
  if (!draft?.body.ready) return; // editor belum selesai dibuka, jadi belum ada ketikan
  clearTimeout(draft.timer);
  await draft.saving?.catch(() => {});
  const data = current === draft ? read() : null;
  const text = JSON.stringify(data);
  if (!data || text === draft.saved) return;
  draft.saving = invoke("save_draft", { draft: data });
  try {
    await draft.saving;
    draft.saved = text;
    draft.status.textContent = tr("Tersimpan");
  } catch (error) {
    draft.status.textContent = tr("Belum tersimpan");
    draft.error.textContent = String(error);
    throw error;
  }
}

function hide() {
  current?.body.close();
  current = null;
  $("compose").hidden = true;
  $("compose").replaceChildren();
  actions.refresh();
}

/** Menutup jendela. Draf yang tidak pernah disentuh dibuang, selain itu disimpan. */
export async function closeCompose() {
  if (!current) return true;
  const { id, fresh, status } = current;
  try {
    if (fresh) await invoke("delete_draft", { id });
    else {
      await flush();
      toast(tr("Draf tersimpan."));
    }
  } catch (error) {
    status.textContent = String(error);
    return false;
  }
  hide();
  return true;
}

/** Draf milik akun yang dihapus ikut terhapus, jadi jendelanya ditutup tanpa menyimpan. */
export function accountRemoved(id) {
  if (!current) return;
  if (current.sender === id) {
    clearTimeout(current.timer);
    hide();
  } else {
    [...current.inputs.from.options].find((o) => Number(o.value) === id)?.remove();
  }
}

/** Saat aplikasi ditutup: draf yang tidak pernah disentuh tidak perlu disimpan. */
export async function dropUntouched() {
  if (current?.fresh) await invoke("delete_draft", { id: current.id });
}

/** `prefill` berisi { to, subject } dari link mailto dan boleh kosong. */
export async function compose(kind, message = null, prefill = {}) {
  if (kind === "new" && state.accounts.length === 0) return actions.addAccount();
  if (!(await closeCompose())) return;
  if (kind === "forward" || kind === "edit") toast(tr("Menyiapkan email…"), null, 60);
  const draft = await attempt(() => invoke("compose", { kind, message, account: state.account }));
  if (!draft) return;
  hideToast();
  await show({ ...draft, ...prefill }, kind !== "edit" && !prefill.to);
  if (prefill.to) changed();
}

export async function openDraft(id) {
  if (current?.id === id) return current.body.focus();
  if (!(await closeCompose())) return;
  const draft = await attempt(() => invoke("draft", { id }));
  if (draft) await show(draft, false);
}

async function preview() {
  const { id } = current;
  if (await attempt(async () => { await flush(); return true; })) await showPreview(id, ["draft", id]);
}

async function show(draft, fresh) {
  const line = (label, input) => h("label", { class: "address" }, h("span", {}, label), input);
  const input = (value, props) => h("input", { value, autocomplete: "off", oninput: changed, ...props });
  const address = (value, label) => input(value, { class: "mono", spellcheck: "false", placeholder: label });
  const from = h("select", { onchange: () => {
    // Tanda tangan mengikuti akun, selama belum diubah pengguna.
    current.body.signature(accountOf(current.sender)?.signature ?? "", accountOf(Number(from.value))?.signature ?? "");
    current.sender = Number(from.value);
    changed();
  } }, state.accounts.map((a) => h("option", { value: a.id }, a.name && a.name !== a.email ? `${a.name} <${a.email}>` : a.email)));
  from.value = draft.accountId;
  const to = address(draft.to, tr("nama@contoh.com, …"));
  const cc = address(draft.cc, "");
  const bcc = address(draft.bcc, "");
  const subject = input(draft.subject, {});
  const body = createBody({ id: draft.id, images: draft.images, changed, preview: { run: preview } });
  // Daftar saran di luar label, supaya kliknya tidak dianggap klik pada label.
  const people = (label, input) => h("div", { class: "people-line" }, line(label, input), withSuggestions(input, changed));
  const ccLine = people("Cc", cc);
  const bccLine = people("Bcc", bcc);
  ccLine.hidden = !draft.cc;
  bccLine.hidden = !draft.bcc;
  const more = button("Cc/Bcc", () => { ccLine.hidden = bccLine.hidden = false; more.hidden = true; cc.focus(); }, { class: "quiet" });
  more.hidden = Boolean(draft.cc && draft.bcc);
  const error = h("p", { class: "bad", role: "alert" });
  const status = h("span", { class: "saved", role: "status" });
  const files = h("ul", { class: "files", "aria-label": tr("Lampiran") });
  const send = button([icon("sent"), tr("Kirim")], () => submit(), { class: "primary", title: tr("Kirim (Ctrl+Enter)") });
  const remind = h("select", { "aria-label": tr("Pengingat jika belum dibalas"), title: tr("Ingatkan saya jika email ini belum dibalas"), onchange: changed }, REMIND.map(([days, text]) => option(days, text)));
  remind.value = draft.remindDays;

  current = { id: draft.id, fresh, sender: draft.accountId, inputs: { from, to, cc, bcc, subject, remind }, body, status, error, files, send };
  const opened = current;
  renderFiles(draft.attachments);
  $("compose").replaceChildren(
    h("header", {}, h("h2", {}, draft.subject || tr("Email baru")), status, iconButton("close", tr("Simpan sebagai draf dan tutup (Esc)"), closeCompose, { class: "quiet" })),
    h("div", { class: "addresses" }, line(tr("Dari"), from), h("div", { class: "to" }, people(tr("Kepada"), to), more), ccLine, bccLine, line(tr("Subjek"), subject)),
    body.holder, files, error,
    h("footer", { class: "actions" }, send, iconButton("clock", tr("Jadwalkan kirim…"), schedule), remind, button([icon("clip"), tr("Lampirkan file")], attach), button([icon("canned"), tr("Balasan")], insertReply, { title: tr("Sisipkan balasan siap pakai") }), body.imageButton, body.previewButton, body.select, h("span", { class: "grow" }), iconButton("trash", tr("Buang draf"), discard, { class: "danger-quiet" })));
  $("compose").hidden = false;
  await body.load(draft.format, draft.format === "text" ? draft.body : draft.html);
  if (current !== opened) return;
  current.saved = JSON.stringify(read());
  if (draft.to) body.focus(); else to.focus();
}

function renderFiles(list) {
  current.files.replaceChildren(...list.map((file) => h("li", {}, icon("clip"), h("span", { class: "filename" }, file.filename), h("span", { class: "size" }, size(file.size)),
    button(tr("Lepas"), () => attachments(() => invoke("detach_file", { draft: current.id, file: file.id })), { "aria-label": tr`Lepas ${file.filename}` }))));
}

async function attachments(task) {
  const draft = current;
  draft.error.textContent = "";
  draft.send.disabled = true; // jangan terkirim sebelum lampirannya lengkap
  try {
    await task();
  } catch (error) {
    draft.error.textContent = String(error);
  }
  const fresh = await attempt(() => invoke("draft", { id: draft.id }));
  draft.send.disabled = false;
  if (!fresh || current !== draft) return;
  if (fresh.attachments.length) draft.fresh = false;
  renderFiles(fresh.attachments);
}
async function insertReply() {
  const draft = current;
  const html = await chooseReply();
  if (current !== draft) return;
  if (html) await draft.body.insertHtml(html); else draft.body.focus();
}
const attach = () => attachments(() => invoke("attach_files", { draft: current.id }));

async function schedule() {
  const draft = current;
  if (!draft?.body.ready || draft.send.disabled) return;
  const at = await chooseTime();
  if (at && current === draft) await submit(at);
}

/** `later` adalah waktu kirim yang dipilih. Tanpa itu, email dikirim sekarang. */
async function submit(later = null) {
  const draft = current;
  if (!draft?.body.ready || draft.send.disabled) return;
  draft.error.textContent = "";
  draft.send.disabled = true;
  try {
    if (!draft.inputs.subject.value.trim() && !(await confirm(tr("Kirim tanpa subjek?"), tr("Email ini belum punya subjek."), tr("Tetap kirim")))) return;
    await flush();
    const at = await invoke("send_draft", { id: draft.id, at: later });
    hide();
    if (later) return toast(tr`Email dijadwalkan ${dateTime(at)}.`, { label: tr("Urungkan"), run: () => undoSend(draft.id) }, 8);
    const seconds = Math.max(1, at - Math.floor(Date.now() / 1000));
    toast(tr("Email akan dikirim sebentar lagi."), { label: tr("Urungkan"), run: () => undoSend(draft.id) }, seconds);
  } catch (error) {
    draft.error.textContent = String(error);
  } finally {
    draft.send.disabled = false;
  }
}
export const sendCurrent = () => submit();

export const undoSend = (id) => attempt(async () => { await invoke("undo_send", { id }); await openDraft(id); });

async function discard() {
  const { id, fresh } = current;
  if (!fresh && !(await confirm(tr("Buang draf ini?"), tr("Tulisan dan lampirannya akan dihapus dan tidak bisa dikembalikan."), tr("Buang draf"), { danger: true }))) return;
  clearTimeout(current.timer);
  await current.saving?.catch(() => {});
  if (await attempt(async () => { await invoke("delete_draft", { id }); return true; })) hide();
}

