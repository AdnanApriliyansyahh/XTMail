// Kampanye: daftar, penyusunan empat langkah, dan progres (KP-1 sampai KP-11).
import { createBody, showPreview } from "./body.js";
import { attempt, avatar, button, confirm, dialog, h, iconButton, invoke, shortDate, size, toast } from "./dom.js";
import { icon } from "./icons.js";
import { checkbox, dateTime, debounced, field, num, option, pager, percent, pill, swap } from "./parts.js";
import { actions, state } from "./state.js";

export const STATUS = {
  draft: ["Draf", "neutral"], scheduled: ["Terjadwal", "warn"], running: ["Sedang berjalan", "ok"],
  paused: ["Dijeda", "warn"], done: ["Selesai", "neutral"], cancelled: ["Dibatalkan", "neutral"],
};
export const statusPill = (c) => pill(...STATUS[c.status]);
const nameOf = (c) => c.name || "Kampanye tanpa nama";
const STEPS = ["Penerima", "Isi Email", "Pengiriman", "Tinjau"];
const VARIABLES = [["nama", "Nama"], ["perusahaan", "Perusahaan"], ["jabatan", "Jabatan"], ["email", "Email"], ["telepon", "Telepon"]];
const AWAKE = "Kampanye hanya terkirim selama komputer menyala dan aplikasi terbuka, termasuk di system tray. Setelah terhenti, pengiriman lanjut sendiri dari penerima berikutnya.";

let root = null;
let page = null; // { kind: "list" | "wizard" | "progress", refresh, leave, escape }

export async function open(element) {
  root = element;
  page = null;
  await showList();
}
export const refresh = () => page?.refresh?.();
export const escape = () => page?.escape?.();
export async function leave() {
  try { await page?.leave?.(); return true; } catch { return false; }
}
export const keys = { n: () => page?.kind === "list" && create() };

/** Membuka satu kampanye: penyusunan untuk draf, progres untuk lainnya. */
export async function show(id) {
  if (!(await leave())) return;
  const campaign = await attempt(() => invoke("campaign", { id }));
  if (!campaign) return;
  if (campaign.status === "draft") await showWizard(campaign); else await showProgress(campaign);
}

function enter(next, className, ...children) {
  page?.close?.();
  page = next;
  root.className = `view ${className}`;
  root.replaceChildren(...children);
}

const back = () => button([icon("back"), "Semua kampanye"], async () => { if (await leave()) await showList(); }, { class: "quiet back" });

// ---------------------------------------------------------------- daftar

async function create() {
  if (!state.accounts.length) return actions.addAccount();
  const c = await attempt(() => invoke("create_campaign"));
  if (c) await showWizard(c);
}

async function showList() {
  const table = h("div", { class: "table-scroll" }, h("p", { class: "empty" }, "Memuat kampanye…"));
  const count = h("span", { class: "count strong", hidden: true });
  const mine = { kind: "list", refresh: load };
  async function load() {
    let list;
    try { list = await invoke("campaigns"); } catch (error) {
      if (page === mine) table.replaceChildren(h("div", { class: "empty bad" }, h("p", {}, String(error)), button("Coba lagi", load)));
      return;
    }
    if (page !== mine) return;
    count.hidden = !list.length;
    count.textContent = `${num(list.length)} total`;
    if (!list.length) {
      return table.replaceChildren(h("div", { class: "empty" }, h("h2", {}, "Belum ada kampanye"),
        h("p", {}, "Kirim satu email ke banyak kontak, satu per satu, dengan nama masing-masing."), button([icon("plus"), "Buat Kampanye"], create, { class: "primary" })));
    }
    swap(table, h("table", {},
      h("thead", {}, h("tr", {}, ["Kampanye", "Status", "Pengirim", "Terkirim", "Balasan", "Tanggal"].map((t, i) => h("th", { scope: "col", class: i === 3 || i === 4 ? "n" : null }, t)), h("th", {}, h("span", { class: "sr" }, "Tindakan")))),
      h("tbody", {}, list.map((c) => h("tr", { onclick: (e) => { if (!e.target.closest("button")) show(c.id); } },
        h("td", {}, button(h("span", { class: "label" }, nameOf(c)), () => show(c.id), { class: "cell strong", "data-key": `c${c.id}`, title: nameOf(c) })),
        h("td", {}, statusPill(c)), h("td", { title: c.sender }, c.sender),
        h("td", { class: "n" }, c.status === "draft" ? "–" : `${num(c.tally.sent)} dari ${num(c.tally.total)}`),
        h("td", { class: "n" }, c.status === "draft" ? "–" : num(c.tally.replied)),
        h("td", {}, c.status === "scheduled" ? dateTime(c.scheduledAt) : shortDate(c.startedAt ?? c.updatedAt)),
        h("td", { class: "pick" }, c.status === "draft" && iconButton("trash", `Hapus draf ${nameOf(c)}`, () => remove(c))))))));
  }
  enter(mine, "single", h("section", { class: "panel sheet", "aria-label": "Kampanye" },
    h("header", {}, h("h1", {}, "Kampanye"), count, h("span", { class: "grow" }), button([icon("plus"), "Buat Kampanye"], create, { class: "primary", title: "Buat kampanye (N)" })), table));
  await load();
}

async function remove(c) {
  if (!(await confirm("Hapus draf kampanye?", `"${nameOf(c)}" beserta isi emailnya akan dihapus. Ini tidak bisa dibatalkan.`, "Hapus draf", { danger: true }))) return false;
  return attempt(async () => { await invoke("delete_campaign", { id: c.id }); await refresh(); return true; });
}

// ---------------------------------------------------------------- penyusunan

async function showWizard(campaign) {
  const c = { ...campaign };
  let step = 0, content = null, body = null, timer, saving = Promise.resolve(), sized = 0, checked = 0;
  let domain = null; // { account, checks }
  let last = "", lastContent = "";
  let writing = false;
  let saveFollowUp = null; // selama isi follow-up sedang ditulis
  const settings = () => ({ id: c.id, name: c.name, accountId: c.accountId, audience: c.audience, dailyLimit: c.dailyLimit, delaySeconds: c.delaySeconds, scheduledAt: c.scheduledAt, subjectB: c.subjectB, followDays: c.followDays });
  last = JSON.stringify(settings());

  const mine = { kind: "wizard", refresh: () => review(), leave: flush, close: () => { clearTimeout(timer); body?.close(); }, escape: null };
  const saved = h("span", { class: "saved", role: "status" });
  const title = h("h1", {}, nameOf(c));
  const stepper = h("ol", { class: "stepper", "aria-label": "Langkah" });
  const form = h("section", { class: "panel wizard" });
  const checklist = h("aside", { class: "panel checklist", "aria-label": "Pemeriksaan sebelum kirim" });
  const error = h("p", { class: "bad", role: "alert" });

  function changed() {
    saved.textContent = "Menyimpan…";
    title.textContent = nameOf(c);
    clearTimeout(timer);
    timer = setTimeout(() => flush().catch(() => {}), 500);
  }

  /** Penyimpanan berurutan. Gagal simpan selalu terlihat dan dilempar. */
  function flush() {
    clearTimeout(timer);
    const run = async () => {
      if (page !== mine) return;
      const next = JSON.stringify(settings());
      const draft = content && body?.ready ? { ...content, accountId: c.accountId, ...body.read() } : null;
      const text = JSON.stringify(draft);
      try {
        const moved = next !== last, written = draft && text !== lastContent;
        if (moved) { await invoke("save_campaign", { campaign: JSON.parse(next) }); last = next; }
        if (written) { await invoke("save_draft", { draft }); lastContent = text; }
        await saveFollowUp?.();
        if (saved.textContent) saved.textContent = "Tersimpan";
        error.textContent = "";
        if (moved || written) review();
      } catch (e) {
        saved.textContent = "Belum tersimpan";
        error.textContent = String(e);
        throw e;
      }
    };
    saving = saving.catch(() => {}).then(run);
    return saving;
  }

  async function goTo(next) {
    try { await flush(); } catch { return; }
    if (page !== mine) return;
    body?.close();
    body = content = null;
    step = next;
    await render();
    if (page !== mine) return;
    form.querySelector("h2")?.focus();
    review();
  }

  async function render() {
    stepper.replaceChildren(...STEPS.map((name, i) => h("li", { class: i < step ? "done" : i === step ? "now" : null },
      button([h("span", { class: "step-mark" }, i < step ? icon("tick") : String(i + 1)), name], () => goTo(i), { class: "quiet", ...(i === step && { "aria-current": "step" }) }))));
    const heading = h("h2", { tabindex: -1 }, ["Siapa yang menerima", "Isi email", "Pengaturan pengiriman", "Tinjau kampanye"][step]);
    const parts = await [recipients, message, delivery, overview][step]();
    if (page !== mine) return;
    const next = step === 3 ? startButton() : button(["Lanjut ke ", STEPS[step + 1]].join(""), () => goTo(step + 1), { class: "primary" });
    form.replaceChildren(h("div", { class: step === 1 ? "wizard-body fill" : "wizard-body" }, heading, parts), error,
      h("footer", { class: "actions" }, step > 0 ? button("Kembali", () => goTo(step - 1)) : button("Hapus draf", async () => { if (await remove(c)) await showList(); }, { class: "danger-quiet" }), h("span", { class: "grow" }), next));
    if (step === 1 && body) {
      await loadBody(body, content);
      if (page === mine && body?.ready) lastContent = JSON.stringify({ ...content, accountId: c.accountId, ...body.read() });
    }
  }

  // ---- 1. penerima
  async function recipients() {
    const groups = await attempt(() => invoke("contact_groups")) ?? { total: 0, lists: [], tags: [], segments: [] };
    const name = h("input", { value: c.name, maxlength: 120, autocomplete: "off", placeholder: "Misalnya: Promo Paket Meeting Q1 2027", oninput: () => { c.name = name.value.trim(); changed(); } });
    const result = h("p", { class: "summary", role: "status" });
    const count = async () => {
      const mineToo = ++sized;
      const s = await attempt(() => invoke("audience_size", { audience: c.audience }));
      if (!s || mineToo !== sized) return;
      const skipped = [s.unsubscribed && `${num(s.unsubscribed)} berhenti langganan`, s.bounced && `${num(s.bounced)} bounce`].filter(Boolean);
      result.replaceChildren(icon("users"), h("span", {}, h("strong", {}, `${num(s.active)} kontak akan menerima email ini.`), skipped.length ? ` Dilewati: ${skipped.join(" dan ")}.` : ""));
    };
    const pick = h("div", { class: "picker" });
    const update = () => { changed(); count(); };
    const flip = (values, value, on) => (on ? [...values, value] : values.filter((v) => v !== value));
    const choices = (legend, rows) => rows.length > 0 && h("fieldset", {}, h("legend", {}, legend), h("div", { class: "options" }, rows));
    const drawPick = () => pick.replaceChildren(...(c.audience.all ? [] : [
      choices("Daftar", groups.lists.map((l) => h("label", { class: "option" }, checkbox(l.name, c.audience.lists.includes(l.id), (on) => { c.audience = { ...c.audience, lists: flip(c.audience.lists, l.id, on) }; update(); }), l.name, h("small", {}, num(l.count))))),
      choices("Tag", groups.tags.map((t) => h("label", { class: "option" }, checkbox(t.name, c.audience.tags.includes(t.name), (on) => { c.audience = { ...c.audience, tags: flip(c.audience.tags, t.name, on) }; update(); }), t.name, h("small", {}, num(t.count))))),
      choices("Segmen", groups.segments.map((s) => h("label", { class: "option" }, checkbox(s.name, c.audience.segments.includes(s.id), (on) => { c.audience = { ...c.audience, segments: flip(c.audience.segments, s.id, on) }; update(); }), s.name, h("small", {}, num(s.count))))),
      !groups.lists.length && !groups.tags.length && !groups.segments.length && h("p", { class: "hint" }, "Belum ada daftar, tag, atau segmen. Buat di layar Kontak."),
    ].filter(Boolean)));
    const mode = segmented("Penerima", [["all", "Semua kontak"], ["some", "Pilih daftar, tag, atau segmen"]], c.audience.all ? "all" : "some", (value) => { c.audience = { ...c.audience, all: value === "all" }; drawPick(); update(); });
    drawPick();
    count();
    return [field("Nama kampanye", name, "Hanya terlihat oleh Anda."), h("div", { class: "field" }, h("span", {}, "Penerima"), mode), pick, result,
      groups.total === 0 && h("div", { class: "note" }, "Belum ada kontak. ", button("Buka Kontak", async () => document.querySelector('.rail [data-view="contacts"]').click()))];
  }

  // ---- 2. isi
  async function message() {
    content = await attempt(() => invoke("draft", { id: c.contentId }));
    if (!content) return h("p", { class: "bad" }, "Isi email tidak bisa dibuka.");
    const { images, attachments, ...draft } = content;
    content = { id: c.contentId, to: "", cc: "", bcc: "", subject: draft.subject, format: draft.format, body: draft.body, html: draft.html, blocks: draft.blocks };
    const view = async () => {
      try { await flush(); } catch { return; }
      const sample = await attempt(() => invoke("campaign_sample", { id: c.id }));
      if (sample) await showPreview(c.contentId, ["campaign", c.id], h("p", {}, `Contoh untuk ${sample.name || sample.email}. Subjek: `, h("strong", {}, sample.subject || "(kosong)")));
    };
    body = createBody({ id: c.contentId, images, changed, preview: { run: view, text: true }, withBlocks: true });
    let target = null; // kotak subjek yang terakhir ditulis
    const subject = h("input", { value: content.subject, autocomplete: "off", placeholder: "Penawaran khusus untuk {{perusahaan|Anda}}", onfocus: () => { target = subject; }, oninput: () => { content.subject = subject.value; changed(); } });
    body.holder.addEventListener("focusin", () => { target = null; });
    const insert = (name) => {
      const text = variable(name);
      if (!target) return body.insert(text);
      target.setRangeText(text, target.selectionStart, target.selectionEnd, "end");
      target.dispatchEvent(new Event("input"));
      target.focus();
    };
    // Tanpa subjek kedua tidak ada uji, jadi mematikan tombolnya mengosongkan yang tersimpan.
    const second = h("input", { value: c.subjectB, maxlength: 500, autocomplete: "off", onfocus: () => { target = second; }, oninput: () => { c.subjectB = second.value; changed(); } });
    const secondField = field("Subjek B", second, "Penerima dibagi dua secara acak. Yang dibandingkan adalah balasan, karena email yang dibuka tidak bisa dihitung tanpa server.");
    secondField.hidden = !c.subjectB;
    const test = h("label", { class: "tick" }, checkbox("Uji dua subjek (A/B)", Boolean(c.subjectB), (on) => {
      secondField.hidden = !on;
      c.subjectB = on ? second.value : "";
      if (!on && target === second) target = null;
      changed();
      if (on) second.focus();
    }), "Uji dua subjek (A/B)");
    const files = h("ul", { class: "files", "aria-label": "Lampiran" });
    const drawFiles = (list) => files.replaceChildren(...list.map((f) => h("li", {}, icon("clip"), h("span", { class: "filename" }, f.filename), h("span", { class: "size" }, size(f.size)),
      button("Lepas", () => changeFiles(() => invoke("detach_file", { draft: c.contentId, file: f.id })), { "aria-label": `Lepas ${f.filename}` }))));
    const changeFiles = async (task) => {
      await attempt(task);
      const fresh = await attempt(() => invoke("draft", { id: c.contentId }));
      if (fresh && page === mine) { drawFiles(fresh.attachments); review(); }
    };
    drawFiles(attachments);
    return [field("Subjek", subject), test, secondField,
      h("div", { class: "variables", role: "group", "aria-label": "Sisipkan data penerima" }, h("span", {}, "Sisipkan data penerima:"), VARIABLES.map(([name, label]) => button(label, () => insert(name), { class: "chip" })),
        h("small", {}, "Tulisan setelah tanda | dipakai jika datanya kosong.")),
      h("div", { class: "content-box" }, body.holder, files,
        h("div", { class: "actions" }, button([icon("clip"), "Lampirkan file"], () => changeFiles(() => invoke("attach_files", { draft: c.contentId }))), body.imageButton, body.previewButton, body.select,
          h("span", { class: "grow" }), button("Pakai template", chooseTemplate), button("Simpan sebagai template", saveTemplate)))];
  }

  async function chooseTemplate() {
    try { await flush(); } catch { return; }
    let list = await attempt(() => invoke("templates"));
    if (!list) return;
    const id = await dialog("Pakai template", (close) => {
      const rows = h("div", { class: "stack" });
      const draw = () => rows.replaceChildren(...(list.length ? list.map((t) => h("div", { class: "row" },
        button([h("strong", {}, t.name), h("small", {}, `${t.subject || "(tanpa subjek)"} · ${shortDate(t.updatedAt)}`)], () => close(t.id), { class: "template" }),
        iconButton("trash", `Hapus template ${t.name}`, async () => {
          if (await confirm("Hapus template ini?", `"${t.name}" akan dihapus. Ini tidak bisa dibatalkan.`, "Hapus template", { danger: true })) {
            await attempt(() => invoke("delete_template", { id: t.id }));
            list = await attempt(() => invoke("templates")) ?? [];
            draw();
          }
        }))) : [h("p", {}, "Belum ada template. Tulis isi email, lalu pilih Simpan sebagai template.")]));
      draw();
      return [rows, h("div", { class: "actions" }, button("Batal", () => close(), { autofocus: true }))];
    });
    if (!id) return;
    const current = body.read();
    const filled = content.subject.trim() || (current.body || current.html).replace(/<[^>]*>|&nbsp;/g, "").trim() || /<img/i.test(current.html) || current.blocks;
    if (filled && !(await confirm("Ganti isi email?", "Subjek, isi, dan lampiran yang sekarang akan diganti dengan isi template.", "Ganti", { danger: true }))) return;
    if (!(await attempt(async () => { await invoke("use_template", { campaign: c.id, template: id }); return true; }))) return;
    body.close();
    body = content = null; // jangan sampai isi lama menimpa template
    await render();
    review();
  }

  async function saveTemplate() {
    try { await flush(); } catch { return; }
    const list = await attempt(() => invoke("templates"));
    if (!list) return;
    const name = await dialog("Simpan sebagai template", (close) => {
      const input = h("input", { value: c.name, required: true, maxlength: 80, autofocus: true });
      return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); if (input.value.trim()) close(input.value.trim()); } }, field("Nama template", input),
        h("div", { class: "actions" }, h("span", { class: "grow" }), button("Batal", () => close()), h("button", { type: "submit", class: "primary" }, "Simpan")));
    });
    if (!name) return;
    if (list.some((t) => t.name.toLowerCase() === name.toLowerCase()) && !(await confirm("Ganti template lama?", `Template "${name}" sudah ada dan akan diganti.`, "Ganti", { danger: true }))) return;
    await attempt(async () => { await invoke("save_template", { campaign: c.id, name }); toast("Template tersimpan."); });
  }

  /** Isi follow-up ditulis di jendela sendiri. Subjeknya selalu mengikuti email pertama. */
  async function writeFollowUp() {
    if (writing) return; // klik ganda tidak membuka dua jendela
    writing = true;
    try { await editFollowUp(); } finally { writing = false; }
  }
  async function editFollowUp() {
    // Draf follow-up baru dibuat saat pengaturannya tersimpan.
    try { await flush(); } catch { return; }
    const fresh = await attempt(() => invoke("campaign", { id: c.id }));
    if (!fresh?.followUp || page !== mine) return;
    const { id: child, contentId: id } = fresh.followUp;
    const draft = await attempt(() => invoke("draft", { id }));
    if (!draft || page !== mine) return;
    const base = { id, to: "", cc: "", bcc: "", subject: "", format: draft.format, body: draft.body, html: draft.html, blocks: draft.blocks };
    const problem = h("p", { class: "bad", role: "alert" });
    let written = "", wait;
    const later = () => { clearTimeout(wait); wait = setTimeout(() => flush().catch(() => {}), 500); };
    const read = () => ({ ...base, accountId: c.accountId, ...editor.read() });
    const view = async () => {
      try { await flush(); } catch { return; }
      await showPreview(id, ["campaign", child], h("p", {}, "Contoh dengan data kontak pertama."));
    };
    const editor = createBody({ id, images: draft.images, changed: later, preview: { run: view, text: true }, withBlocks: true });
    saveFollowUp = async () => {
      if (!editor.ready) return;
      const next = read(), text = JSON.stringify(next);
      if (text === written) return;
      try { await invoke("save_draft", { draft: next }); written = text; problem.textContent = ""; } catch (e) { problem.textContent = String(e); throw e; }
    };
    let finish;
    const done = dialog("Isi follow-up", (close) => {
      finish = async () => { try { await flush(); } catch { return; } close(); };
      return h("div", { class: "follow-up" },
        h("p", { class: "hint" }, `Dikirim ${num(c.followDays)} hari setelah email pertama, dengan subjek "Re: …" yang sama, hanya ke yang belum membalas.`),
        h("div", { class: "variables", role: "group", "aria-label": "Sisipkan data penerima" }, h("span", {}, "Sisipkan data penerima:"), VARIABLES.map(([name, label]) => button(label, () => editor.insert(variable(name)), { class: "chip" }))),
        h("div", { class: "content-box" }, editor.holder, h("div", { class: "actions" }, editor.imageButton, editor.previewButton, editor.select)), problem,
        h("div", { class: "actions" }, h("span", { class: "grow" }), button("Selesai", () => finish(), { class: "primary" })));
    }, { class: "wide tall", oncancel: (e) => { if (e.target.matches("dialog")) { e.preventDefault(); finish(); } } });
    await loadBody(editor, base);
    if (editor.ready) written = JSON.stringify(read());
    editor.focus();
    await done;
    clearTimeout(wait);
    editor.close();
    saveFollowUp = null;
    review();
  }

  // ---- 3. pengiriman
  function delivery() {
    const account = h("select", { onchange: () => { c.accountId = Number(account.value); changed(); } }, state.accounts.map((a) => option(a.id, a.name && a.name !== a.email ? `${a.email} · ${a.name}` : a.email)));
    account.value = c.accountId;
    const number = (label, name, unit, min, max, by, hint) => {
      const input = h("input", { type: "number", min, max, value: c[name], oninput: () => { if (input.checkValidity() && input.value) { c[name] = Number(input.value); changed(); } }, onchange: () => { input.value = c[name] = Math.min(max, Math.max(min, Math.round(Number(input.value)) || min)); changed(); } });
      const move = (d) => { input.value = c[name] = Math.min(max, Math.max(min, c[name] + d)); changed(); };
      input.id = `campaign-${name}`;
      return h("div", { class: "field" }, h("label", { for: input.id }, label), h("div", { class: "stepper-input" }, iconButton("minus", `Kurangi ${label.toLowerCase()}`, () => move(-by)), input, h("span", {}, unit), iconButton("plus", `Tambah ${label.toLowerCase()}`, () => move(by))), h("small", {}, hint));
    };
    const local = (date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString();
    const at = new Date((c.scheduledAt ?? 0) * 1000);
    const start = c.scheduledAt ? at : new Date(Date.now() + 86400000);
    if (!c.scheduledAt) start.setHours(8, 30, 0, 0);
    const pick = () => { const t = new Date(`${date.value}T${time.value}`).getTime(); if (t) { c.scheduledAt = Math.floor(t / 1000); changed(); } };
    const date = h("input", { type: "date", value: local(start).slice(0, 10), min: local(new Date()).slice(0, 10), onchange: pick });
    const time = h("input", { type: "time", value: local(start).slice(11, 16), onchange: pick });
    const when = h("div", { class: "pair" }, field("Tanggal", date), field("Jam", time, "Waktu komputer ini."));
    when.hidden = !c.scheduledAt;
    const mode = segmented("Jadwal pengiriman", [["now", "Kirim sekarang"], ["later", "Jadwalkan nanti"]], c.scheduledAt ? "later" : "now", (value) => { when.hidden = value === "now"; if (value === "now") { c.scheduledAt = null; changed(); } else pick(); });
    const days = number("Tunggu", "followDays", "hari", 1, 30, 1, "Dihitung untuk tiap penerima sejak email pertamanya terkirim.");
    const daysInput = days.querySelector("input");
    const follow = h("div", { class: "follow-up-settings" }, days, button([icon("edit"), "Tulis isi follow-up"], writeFollowUp),
      h("p", { class: "hint" }, "Yang sudah membalas, berhenti langganan, atau emailnya bounce tidak dikirimi. Follow-up ikut memakai batas harian."));
    follow.hidden = !c.followDays;
    const followToggle = h("label", { class: "tick" }, checkbox("Kirim follow-up otomatis", c.followDays > 0, (on) => {
      follow.hidden = !on;
      c.followDays = on ? Number(daysInput.value) || 3 : 0;
      if (on) daysInput.value = c.followDays;
      changed();
    }), "Kirim follow-up otomatis ke yang belum membalas");
    return [field("Akun pengirim", account),
      h("div", { class: "pair" }, number("Batas harian", "dailyLimit", "email / hari", 1, 10000, 50, "Dihitung dari 24 jam terakhir, termasuk email biasa dan kampanye lain dari akun ini."),
        number("Jeda antar email", "delaySeconds", "detik", 5, 3600, 5, "Jeda sebenarnya sedikit diacak supaya pengiriman tidak kaku.")),
      h("div", { class: "field" }, h("span", {}, "Jadwal pengiriman"), mode), when, followToggle, follow, h("p", { class: "summary", "data-estimate": true }), h("p", { class: "hint" }, AWAKE)];
  }

  // ---- 4. tinjau
  async function overview() {
    const [draft, sample] = await Promise.all([attempt(() => invoke("draft", { id: c.contentId })), attempt(() => invoke("campaign_sample", { id: c.id }))]);
    const account = state.accounts.find((a) => a.id === c.accountId);
    const line = (label, value, at) => [h("dt", {}, label), h("dd", {}, value), h("dd", {}, button("Ubah", () => goTo(at), { class: "quiet", "aria-label": `Ubah ${label.toLowerCase()}` }))];
    return [h("dl", { class: "overview" },
      line("Penerima", h("span", { "data-audience": true }, "…"), 0), line("Subjek", sample?.subject || "(kosong)", 1), c.subjectB.trim() && line("Subjek B", c.subjectB, 1),
      line("Lampiran", draft?.attachments.length ? draft.attachments.map((f) => f.filename).join(", ") : "Tidak ada", 1),
      line("Pengirim", account?.email ?? "", 2), line("Kecepatan", `Paling banyak ${num(c.dailyLimit)} email per hari, jeda ${num(c.delaySeconds)} detik`, 2),
      line("Mulai", c.scheduledAt ? dateTime(c.scheduledAt) : "Segera setelah disetujui", 2),
      line("Follow-up", c.followDays ? `${num(c.followDays)} hari kemudian, ke yang belum membalas` : "Tidak ada", 2)),
    h("p", { class: "summary", "data-estimate": true }),
    h("div", { class: "actions" }, button([icon("eye"), "Pratinjau"], () => showPreview(c.contentId, ["campaign", c.id], sample && h("p", {}, `Contoh untuk ${sample.name || sample.email}. Subjek: `, h("strong", {}, sample.subject || "(kosong)")))),
      button([icon("sent"), "Kirim email uji"], sendTest)),
    h("p", { class: "hint" }, "Setiap penerima mendapat email sendiri. Permintaan berhenti langganan dan balasan dibaca dari inbox akun pengirim."), h("p", { class: "hint" }, AWAKE)];
  }

  async function sendTest() {
    const account = await dialog("Kirim email uji", (close) => {
      const to = h("select", { autofocus: true }, state.accounts.map((a) => option(a.id, a.email)));
      to.value = c.accountId;
      return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); close(Number(to.value)); } }, field("Kirim ke akun Anda", to, "Memakai data kontak pertama sebagai contoh."),
        h("div", { class: "actions" }, h("span", { class: "grow" }), button("Batal", () => close()), h("button", { type: "submit", class: "primary" }, "Kirim uji")));
    });
    if (!account) return;
    toast("Mengirim email uji…", null, 60);
    await attempt(async () => { await invoke("send_test", { campaign: c.id, account }); toast("Email uji terkirim. Periksa inbox Anda."); });
  }

  const startButton = () => button(c.scheduledAt ? "Jadwalkan kampanye" : "Mulai kampanye", async () => {
    const r = await attempt(async () => { await flush(); return invoke("review_campaign", { id: c.id }); });
    if (!r) return;
    if (r.problems.length) { error.textContent = r.problems.join(" "); return; }
    const missing = r.missing.length ? ` Data berikut kosong pada sebagian penerima: ${r.missing.map((m) => `${m.name} (${num(m.count)})`).join(", ")}.` : "";
    const ok = await confirm(c.scheduledAt ? "Jadwalkan kampanye ini?" : "Mulai kampanye ini?",
      [`${num(r.audience.active)} email akan dikirim satu per satu${c.scheduledAt ? ` mulai ${dateTime(c.scheduledAt)}` : " mulai sekarang"}. Email yang sudah terkirim tidak bisa ditarik.${missing}`,
        ...(c.followDays ? [`Yang belum membalas dikirimi follow-up ${num(c.followDays)} hari kemudian.`] : []), h("p", {}, AWAKE)], c.scheduledAt ? "Jadwalkan" : "Mulai kirim");
    if (!ok || page !== mine) return;
    try { await invoke("start_campaign", { id: c.id }); } catch (e) { error.textContent = String(e); return; }
    await show(c.id);
  }, { class: "primary" });

  // ---- panel pemeriksaan
  async function checkDomain(force = false) {
    const account = c.accountId;
    if (!force && domain?.account === account) return;
    domain = { account, checks: null };
    const checks = await invoke("check_domain", { account }).catch(() => []);
    if (page !== mine || domain.account !== account) return;
    domain.checks = checks;
    review();
  }
  async function review() {
    const mineToo = ++checked;
    checkDomain();
    let r;
    try { r = await invoke("review_campaign", { id: c.id }); } catch (e) { if (page === mine) error.textContent = String(e); return; }
    if (page !== mine || mineToo !== checked) return;
    const items = [
      ...r.problems.map((text) => ["bad", "Perlu dilengkapi", text]),
      ...(domain.checks ?? []).map((d) => [d.state, d.title, d.text]),
      ["ok", "Link berhenti langganan", "Selalu terpasang di bawah isi email"],
      r.largeFiles.length ? ["warning", "Lampiran besar", `${r.largeFiles.map(([name, bytes]) => `${name} (${size(bytes)})`).join(", ")}. Disarankan di bawah 2 MB agar tidak dianggap spam.`] : ["ok", "Ukuran lampiran", "Tidak ada lampiran di atas 2 MB"],
      r.missing.length ? ["warning", "Data penerima kosong", r.missing.map((m) => `${m.name}: ${num(m.count)} kontak`).join(", ")] : ["ok", "Data penerima", "Lengkap untuk variabel yang dipakai"],
      r.audience.active > 0 && ["ok", "Daftar penerima", `${num(r.audience.active)} kontak aktif, tanpa alamat ganda`],
      r.mistyped > 0 && ["warning", "Alamat salah ketik", `${num(r.mistyped)} alamat tampak salah ketik. Perbaiki lewat Kontak > Rapikan supaya tidak bounce.`],
      r.spam && [r.spam.level === "low" ? "ok" : "warning", { low: "Risiko spam rendah", medium: "Risiko spam sedang", high: "Risiko spam tinggi" }[r.spam.level], [...r.spam.findings, "Ini perkiraan dari isi email, bukan jaminan."].join(" ")],
    ].filter(Boolean);
    const rank = { bad: 0, warning: 1, unknown: 2, ok: 3 };
    items.sort((a, b) => rank[a[0]] - rank[b[0]]);
    const count = (...states) => items.filter(([s]) => states.includes(s)).length;
    const [bad, warning, unknown] = [count("bad"), count("warning"), count("unknown")];
    // Yang tidak bisa dipastikan bukan kegagalan, jadi tidak ikut mengubah kesimpulan.
    const verdict = bad ? pill(`${bad} perlu dilengkapi`, "bad") : warning ? pill(`${warning} perlu diperhatikan`, "warn") : pill("Tidak ada masalah", "ok");
    const word = { bad: "Perlu dilengkapi", warning: "Peringatan", unknown: "Tidak bisa dipastikan", ok: "Lolos" };
    swap(checklist, h("header", {}, h("h2", {}, "Pemeriksaan sebelum kirim"), verdict),
      h("p", { class: "hint" }, [`${count("ok")} lolos`, unknown && `${unknown} tidak bisa dipastikan`].filter(Boolean).join(", ")),
      h("ul", {}, items.map(([s, name, text]) => h("li", { class: s }, icon({ ok: "check", unknown: "help" }[s] ?? "alert"), h("div", {}, h("strong", {}, name), h("span", { class: "sr" }, ` (${word[s]})`), h("p", {}, text))))),
      domain.checks ? button("Periksa domain lagi", () => { checkDomain(true); review(); }, { class: "quiet", "data-key": "domain" }) : h("p", { class: "hint" }, "Memeriksa domain pengirim…"));
    for (const e of form.querySelectorAll("[data-estimate]")) e.replaceChildren(icon("clock"), h("span", {}, r.estimate ? `Perkiraan selesai ${dateTime(r.estimate)} untuk ${num(r.audience.active)} penerima.` : "Perkiraan selesai muncul setelah penerima dipilih."));
    const audience = form.querySelector("[data-audience]");
    if (audience) audience.textContent = `${num(r.audience.active)} kontak aktif`;
  }

  enter(mine, "campaign", h("header", { class: "page-head" }, back(), h("div", { class: "row" }, title, saved), stepper), form, checklist);
  await render();
  await review();
}

const variable = (name) => (name === "email" ? "{{email}}" : `{{${name}|${{ nama: "Bapak/Ibu", perusahaan: "perusahaan Anda" }[name] ?? ""}}}`);
const loadBody = (body, d) => (d.blocks ? body.load("blocks", d.blocks) : body.load(d.format, d.format === "text" ? d.body : d.html));

/** Pilihan berdampingan. Panah kiri dan kanan berfungsi karena memakai radio. */
let radios = 0;
function segmented(label, choices, value, change) {
  const name = `pilihan-${++radios}`;
  return h("div", { class: "segmented", role: "radiogroup", "aria-label": label }, choices.map(([key, text]) => {
    const input = h("input", { type: "radio", name, value: key, class: "sr", onchange: () => change(key) });
    input.checked = key === value;
    return h("label", {}, input, h("span", {}, text));
  }));
}

// ---------------------------------------------------------------- progres

const DELIVERY = { pending: ["Dalam antrean", "neutral"], sending: ["Sedang dikirim", "warn"], sent: ["Terkirim", "ok"], failed: ["Gagal", "bad"], skipped: ["Dilewati", "neutral"], uncertain: ["Tidak pasti", "warn"] };
const deliveryPill = (r) => (r.status === "failed" && r.bouncedAt ? pill("Bounce", "bad") : pill(...DELIVERY[r.status]));
const FILTERS = [["", "Semua status"], ["sent", "Terkirim"], ["pending", "Dalam antrean"], ["bounced", "Bounce"], ["failed", "Gagal, termasuk bounce"], ["uncertain", "Tidak pasti"], ["skipped", "Dilewati"], ["replied", "Membalas"], ["unsubscribed", "Berhenti langganan"]];

async function showProgress(first) {
  const { id } = first;
  const query = { campaign: id, search: "", state: "", page: 0 };
  let ticket = 0;
  const top = h("div", { class: "progress-top" });
  const table = h("div", { class: "table-scroll" });
  const foot = h("div");
  const search = h("input", { type: "search", "data-search": true, placeholder: "Cari penerima…", "aria-label": "Cari penerima", autocomplete: "off", spellcheck: "false", oninput: debounced(() => { Object.assign(query, { search: search.value, page: 0 }); load(); }) });
  const filter = h("select", { "aria-label": "Saring status penerima", onchange: () => { Object.assign(query, { state: filter.value, page: 0 }); load(); } }, FILTERS.map(([value, text]) => option(value, text)));
  const mine = { kind: "progress", refresh: load };

  async function load() {
    const turn = ++ticket;
    const reply = await attempt(() => Promise.all([invoke("campaign", { id }), invoke("campaign_recipients", { query })]));
    if (!reply || page !== mine || turn !== ticket) return;
    const [c, found] = reply;
    if (c.status === "draft") return showWizard(c);
    head(c);
    swap(foot, found.total > 0 && pager({ ...found, page: query.page, noun: "penerima", go: (to) => { query.page = to; load(); } }));
    if (!found.rows.length) return table.replaceChildren(h("p", { class: "empty" }, "Tidak ada penerima yang cocok."));
    swap(table, h("table", {},
      h("thead", {}, h("tr", {}, ["Nama", "Email", "Perusahaan", "Status", "Waktu", "Aktivitas"].map((t) => h("th", { scope: "col" }, t)))),
      h("tbody", {}, found.rows.map((r) => h("tr", {},
        h("td", {}, button([avatar(r.name || r.email, { class: "small" }), h("span", { class: "label" }, r.name || r.email)], () => actions.openContact(r.contactId), { class: "cell", disabled: !r.contactId, "data-key": `r${r.id}`, title: r.contactId ? "Buka kontak" : "Kontak sudah dihapus" })),
        h("td", { title: r.email }, r.email), h("td", { title: r.company }, r.company), h("td", {}, deliveryPill(r), c.test && h("small", {}, `Subjek ${r.variant.toUpperCase()}`)), h("td", {}, r.sentAt ? shortDate(r.sentAt) : "–"),
        h("td", { class: "activity" }, r.status === "uncertain"
          ? [button("Kirim ulang", () => resolve(r, true), { "data-key": `u${r.id}` }), button("Anggap terkirim", () => resolve(r, false))]
          : [r.unsubscribedAt && `Berhenti langganan ${shortDate(r.unsubscribedAt)}`, r.repliedAt && `Membalas ${shortDate(r.repliedAt)}`, r.error].filter(Boolean).map((t) => h("p", { title: t }, t))))))));
  }

  async function resolve(r, resend) {
    if (resend && !(await confirm("Kirim ulang ke alamat ini?", `Aplikasi tertutup atau koneksi putus saat mengirim ke ${r.email}, jadi email mungkin sudah sampai. Jika dikirim ulang, ia bisa menerima dua kali.`, "Kirim ulang"))) return;
    await attempt(() => invoke("resolve_recipient", { id: r.id, resend }));
    await load();
  }

  /** Setelah dipulihkan dari backup, email yang sudah terkirim bisa tercatat belum terkirim. */
  async function resume(c) {
    if (c.note?.startsWith("Dipulihkan dari backup") && !(await confirm("Lanjutkan kampanye ini?", c.note, "Tetap lanjutkan", { danger: true }))) return;
    await act("resume_campaign");
  }

  const act = (command) => attempt(async () => { await invoke(command, { id }); await load(); });
  async function cancel(c) {
    const scheduled = c.status === "scheduled";
    const ok = scheduled
      ? await confirm("Batalkan jadwal?", "Kampanye kembali menjadi draf dan bisa diubah lagi. Belum ada email yang terkirim.", "Batalkan jadwal", { no: "Kembali" })
      : await confirm("Batalkan kampanye?", `${num(c.tally.pending)} penerima yang belum dikirimi akan dilewati. Kampanye yang dibatalkan tidak bisa dilanjutkan.${c.followUp ? " Follow-up-nya juga dibatalkan." : ""}`, "Batalkan kampanye", { danger: true, no: "Kembali" });
    if (ok) await act("cancel_campaign");
  }

  /** Hasil uji subjek. Pemenang hanya disebut jika bedanya cukup jelas (`better` dari Rust). */
  function subjectTest(c) {
    const { a, b, better } = c.test;
    const verdict = better ? `Subjek ${better.toUpperCase()} mendapat lebih banyak balasan, dan bedanya cukup jelas.` : "Belum ada pemenang. Bedanya masih bisa kebetulan, atau balasannya belum cukup banyak.";
    return h("section", { class: "panel progress subject-test", "aria-label": "Uji subjek" }, h("div", { class: "row" }, h("strong", {}, "Uji subjek"), h("span", { class: "hint" }, verdict)),
      h("table", {}, h("thead", {}, h("tr", {}, ["Versi", "Subjek", "Terkirim", "Balasan", "Berhenti"].map((t, i) => h("th", { scope: "col", class: i > 1 ? "n" : null }, t)))),
        h("tbody", {}, [["A", a], ["B", b]].map(([name, v]) => h("tr", {}, h("td", {}, h("strong", {}, name)), h("td", { title: v.subject }, v.subject), h("td", { class: "n" }, num(v.tally.sent)),
          h("td", { class: "n" }, num(v.tally.replied), h("small", {}, percent(v.tally.replied, v.tally.sent))), h("td", { class: "n" }, num(v.tally.unsubscribed)))))));
  }

  function head(c) {
    const t = c.tally;
    const kpi = (label, value, text) => h("div", { class: "kpi" }, h("span", {}, label), h("strong", {}, num(value)), h("small", {}, text));
    const waiting = t.pending + t.sending;
    const others = [t.failed && `${num(t.failed)} gagal`, t.uncertain && `${num(t.uncertain)} tidak pasti`, t.skipped && `${num(t.skipped)} dilewati`].filter(Boolean);
    const when = c.status === "scheduled" ? `Mulai ${dateTime(c.scheduledAt)}` : c.finishedAt ? `${c.status === "cancelled" ? "Dibatalkan" : "Selesai"} ${dateTime(c.finishedAt)}` : c.status === "running" && c.estimate ? `Perkiraan selesai ${dateTime(c.estimate)}` : "";
    const bar = h("progress", { max: t.total || 1, "aria-label": "Email terkirim" });
    bar.value = t.sent;
    swap(top,
      h("header", { class: "page-head" }, back(),
        h("div", { class: "row" }, h("h1", {}, nameOf(c)), statusPill(c), h("span", { class: "grow" }),
          c.status === "running" && button([icon("pause"), "Jeda"], () => act("pause_campaign"), { "data-key": "toggle" }),
          c.status === "paused" && button([icon("play"), "Lanjutkan"], () => resume(c), { class: "primary", "data-key": "toggle" }),
          ["running", "paused", "scheduled"].includes(c.status) && button([icon("close"), c.status === "scheduled" ? "Batalkan jadwal" : "Batalkan"], () => cancel(c), { class: "danger", "data-key": "cancel" })),
        h("p", { class: "meta" }, [`Pengirim: ${c.sender}`, c.startedAt && `Dimulai ${dateTime(c.startedAt)}`].filter(Boolean).join(" · ")),
        c.parentId && h("p", { class: "meta" }, "Ini follow-up otomatis. ", button("Buka email pertama", () => show(c.parentId), { class: "quiet inline", "data-key": "parent" })),
        c.followUp && c.status !== "cancelled" && h("p", { class: "meta" }, c.followUp.status === "draft" ? `Follow-up dikirim ${num(c.followDays)} hari setelah email pertama, ke yang belum membalas.` : ["Follow-up: ", STATUS[c.followUp.status][0].toLowerCase(), ". ", button("Buka follow-up", () => show(c.followUp.id), { class: "quiet inline", "data-key": "follow" })])),
      c.note && h("div", { class: "note", role: "status" }, c.note, c.nextAt && c.status === "running" ? ` Berikutnya ${dateTime(c.nextAt)}.` : ""),
      t.uncertain > 0 && h("div", { class: "note row" }, h("span", { class: "grow" }, `${num(t.uncertain)} penerima belum pasti menerima email. Tidak ada yang dikirim ulang sebelum Anda memutuskan.`), button("Lihat", () => { filter.value = query.state = "uncertain"; query.page = 0; load(); })),
      h("section", { class: "panel progress", "aria-label": "Progres" }, h("div", { class: "row" }, h("strong", {}, `${num(t.sent)} dari ${num(t.total)} terkirim`), pill(percent(t.sent, t.total), "ok"), others.length > 0 && h("span", { class: "hint" }, others.join(" · ")), h("span", { class: "grow" }), when && [icon("clock"), h("span", {}, when)]), bar,
        ["running", "scheduled"].includes(c.status) && h("p", { class: "hint" }, AWAKE)),
      h("div", { class: "kpis" }, kpi("Terkirim", t.sent, `${percent(t.sent, t.total)} dari penerima`), kpi("Bounce", t.bounced, `${percent(t.bounced, t.sent + t.bounced)} dari yang dikirim`),
        kpi("Balasan", t.replied, `${percent(t.replied, t.sent)} dari terkirim`), kpi("Berhenti langganan", t.unsubscribed, `${percent(t.unsubscribed, t.sent)} dari terkirim`), kpi("Menunggu", waiting, waiting ? "Belum dikirim" : "Tidak ada antrean")),
      c.test && subjectTest(c));
  }

  enter(mine, "progress-page", top, h("section", { class: "panel sheet", "aria-label": "Status pengiriman penerima" },
    h("header", {}, h("h2", {}, "Status pengiriman penerima"), h("span", { class: "grow" }), search, filter, button([icon("download"), "Ekspor"], () => attempt(async () => { if (await invoke("export_recipients", { campaign: id })) toast("Log penerima sudah diekspor."); }))), table, foot));
  head(first);
  await load();
}
