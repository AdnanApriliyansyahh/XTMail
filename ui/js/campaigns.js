// Kampanye: daftar, penyusunan empat langkah, dan progres (KP-1 sampai KP-11).
import { createBody, showPreview } from "./body.js";
import { attempt, avatar, button, confirm, dialog, h, iconButton, invoke, shortDate, size, toast } from "./dom.js";
import { setHead, setNote } from "./head.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { checkbox, dateTime, debounced, field, num, option, pager, percent, pill, swap } from "./parts.js";
import { actions, state } from "./state.js";

export const STATUS = {
  draft: [tr("Draf"), "neutral"], scheduled: [tr("Terjadwal"), "warm"], running: [tr("Sedang berjalan"), "live"],
  paused: [tr("Dijeda"), "warn"], done: [tr("Selesai"), "ok"], cancelled: [tr("Dibatalkan"), "neutral"],
};
export const statusPill = (c) => pill(...STATUS[c.status]);
const nameOf = (c) => c.name || tr("Kampanye tanpa nama");
const STEPS = [tr("Penerima"), tr("Isi Email"), tr("Pengiriman"), tr("Tinjau")];
const VARIABLES = [[tr("nama"), tr("Nama")], [tr("perusahaan"), tr("Perusahaan")], [tr("jabatan"), tr("Jabatan")], ["email", "Email"], [tr("telepon"), tr("Telepon")]];
const AWAKE = tr("Kampanye hanya terkirim selama komputer menyala dan aplikasi terbuka, termasuk di system tray. Setelah terhenti, pengiriman lanjut sendiri dari penerima berikutnya.");

let root = null;
let page = null; // { kind: "list" | "wizard" | "progress", refresh, leave, escape }

export async function open(element) {
  root = element;
  page = null;
  await showList();
}
export const refresh = () => page?.refresh?.();
/** Draf yang sedang dibuka bisa sudah berganti pengirim atau terhapus, jadi kembali ke daftar. */
export const accountRemoved = () => (page?.kind === "wizard" ? showList() : refresh());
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
  setNote("");
  setHead();
  root.className = `view ${className}`;
  root.replaceChildren(...children);
}

const back = () => button([icon("back"), tr("Semua kampanye")], async () => { if (await leave()) await showList(); }, { class: "quiet back" });

// ---------------------------------------------------------------- daftar

async function create() {
  if (!state.accounts.length) return actions.addAccount();
  const c = await attempt(() => invoke("create_campaign"));
  if (c) await showWizard(c);
}

async function showList() {
  const cards = h("div", { class: "cards" }, h("p", { class: "empty" }, tr("Memuat kampanye…")));
  const search = h("input", { type: "search", "data-search": true, placeholder: tr("Cari kampanye…"), "aria-label": tr("Cari kampanye"), title: tr("Cari (Ctrl+K atau /)"), autocomplete: "off", spellcheck: "false", oninput: () => draw() });
  const mine = { kind: "list", refresh: load };
  let list = [], groups = { lists: [], segments: [] };

  /** Nama daftar, segmen, dan tag yang dituju. */
  const audience = (c) => {
    if (c.audience.all) return tr("Semua kontak");
    const names = (ids, all) => ids.map((id) => all.find((x) => x.id === id)?.name).filter(Boolean);
    return [...names(c.audience.lists, groups.lists), ...names(c.audience.segments, groups.segments), ...c.audience.tags.map((t) => `#${t}`)].join(", ") || tr("Belum dipilih");
  };
  const card = (c) => {
    const draft = c.status === "draft";
    return h("article", { class: "glass card" },
      h("div", { class: "row" }, statusPill(c), h("span", { class: "grow" }), h("time", {}, c.status === "scheduled" ? dateTime(c.scheduledAt) : shortDate(c.startedAt ?? c.updatedAt)),
        draft && iconButton("trash", tr`Hapus draf ${nameOf(c)}`, () => remove(c), { "data-key": `d${c.id}` })),
      h("h2", {}, button(nameOf(c), () => show(c.id), { class: "cover", "data-key": `c${c.id}`, title: nameOf(c) })),
      h("p", { class: "hint" }, tr`Penerima: ${audience(c)}`),
      h("p", { class: "hint mono", title: c.sender }, c.sender),
      h("footer", { class: "row" }, h("span", {}, draft ? tr("Belum dikirim") : tr`${num(c.tally.sent)} dari ${num(c.tally.total)} terkirim`), h("span", { class: "grow" }),
        !draft && c.status !== "scheduled" && h("strong", {}, tr`${percent(c.tally.replied, c.tally.sent)} balasan`)));
  };
  function draw() {
    const wanted = search.value.trim().toLowerCase();
    const found = list.filter((c) => [nameOf(c), c.sender, audience(c)].some((t) => t.toLowerCase().includes(wanted)));
    setNote(list.length ? `${num(list.length)} total` : "");
    if (found.length) return swap(cards, found.map(card));
    cards.replaceChildren(list.length ? h("p", { class: "empty" }, tr("Tidak ada kampanye yang cocok."))
      : h("div", { class: "glass empty" }, h("h2", {}, tr("Belum ada kampanye")), h("p", {}, tr("Kampanye yang Anda buat muncul di sini, lengkap dengan jumlah terkirim dan balasannya."))));
  }
  async function load() {
    let next;
    try { next = await Promise.all([invoke("campaigns"), invoke("contact_groups")]); } catch (error) {
      if (page === mine) cards.replaceChildren(h("div", { class: "empty bad" }, h("p", {}, String(error)), button(tr("Coba lagi"), load)));
      return;
    }
    if (page !== mine) return;
    [list, groups] = next;
    draw();
  }
  enter(mine, "campaign-list",
    h("section", { class: "hero" }, h("div", {}, h("h2", {}, tr("Satu email, disapa satu per satu")), h("p", {}, tr("Kirim satu email ke banyak kontak, satu per satu, dengan nama masing-masing."))),
      button(tr("Buat Kampanye"), create, { class: "primary" })), cards);
  setHead({ search, actions: [button([icon("plus"), tr("Kampanye Baru")], create, { class: "primary", title: tr("Buat kampanye (N)") })] });
  await load();
}

async function remove(c) {
  if (!(await confirm(tr("Hapus draf kampanye?"), tr`"${nameOf(c)}" beserta isi emailnya akan dihapus. Ini tidak bisa dibatalkan.`, tr("Hapus draf"), { danger: true }))) return false;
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
  const stepper = h("ol", { class: "stepper", "aria-label": tr("Langkah") });
  const form = h("section", { class: "panel wizard" });
  const checklist = h("aside", { class: "panel checklist", "aria-label": tr("Pemeriksaan sebelum kirim") });
  const error = h("p", { class: "bad", role: "alert" });

  function changed() {
    saved.textContent = tr("Menyimpan…");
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
        if (saved.textContent) saved.textContent = tr("Tersimpan");
        error.textContent = "";
        if (moved || written) review();
      } catch (e) {
        saved.textContent = tr("Belum tersimpan");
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
    const heading = h("h2", { tabindex: -1 }, [tr("Siapa yang menerima"), tr("Isi email"), tr("Pengaturan pengiriman"), tr("Tinjau kampanye")][step]);
    const parts = await [recipients, message, delivery, overview][step]();
    if (page !== mine) return;
    const next = step === 3 ? startButton() : button([tr("Lanjut ke "), STEPS[step + 1]].join(""), () => goTo(step + 1), { class: "primary" });
    form.replaceChildren(h("div", { class: step === 1 ? "wizard-body fill" : "wizard-body" }, heading, parts), error,
      h("footer", { class: "actions" }, step > 0 ? button(tr("Kembali"), () => goTo(step - 1)) : button(tr("Hapus draf"), async () => { if (await remove(c)) await showList(); }, { class: "danger-quiet" }), h("span", { class: "grow" }), next));
    if (step === 1 && body) {
      await loadBody(body, content);
      if (page === mine && body?.ready) lastContent = JSON.stringify({ ...content, accountId: c.accountId, ...body.read() });
    }
  }

  // ---- 1. penerima
  async function recipients() {
    const groups = await attempt(() => invoke("contact_groups")) ?? { total: 0, lists: [], tags: [], segments: [] };
    const name = h("input", { value: c.name, maxlength: 120, autocomplete: "off", placeholder: tr("Misalnya: Promo Paket Meeting Q1 2027"), oninput: () => { c.name = name.value.trim(); changed(); } });
    const result = h("p", { class: "summary", role: "status" });
    const count = async () => {
      const mineToo = ++sized;
      const s = await attempt(() => invoke("audience_size", { audience: c.audience }));
      if (!s || mineToo !== sized) return;
      const skipped = [s.unsubscribed && tr`${num(s.unsubscribed)} berhenti langganan`, s.bounced && tr`${num(s.bounced)} bounce`].filter(Boolean);
      result.replaceChildren(icon("users"), h("span", {}, h("strong", {}, tr`${num(s.active)} kontak akan menerima email ini.`), skipped.length ? tr` Dilewati: ${skipped.join(tr(" dan "))}.` : ""));
    };
    const pick = h("div", { class: "picker" });
    const update = () => { changed(); count(); };
    const flip = (values, value, on) => (on ? [...values, value] : values.filter((v) => v !== value));
    const choices = (legend, rows) => rows.length > 0 && h("fieldset", {}, h("legend", {}, legend), h("div", { class: "options" }, rows));
    const drawPick = () => pick.replaceChildren(...(c.audience.all ? [] : [
      choices(tr("Daftar"), groups.lists.map((l) => h("label", { class: "option" }, checkbox(l.name, c.audience.lists.includes(l.id), (on) => { c.audience = { ...c.audience, lists: flip(c.audience.lists, l.id, on) }; update(); }), l.name, h("small", {}, num(l.count))))),
      choices(tr("Tag", "banyak"), groups.tags.map((t) => h("label", { class: "option" }, checkbox(t.name, c.audience.tags.includes(t.name), (on) => { c.audience = { ...c.audience, tags: flip(c.audience.tags, t.name, on) }; update(); }), t.name, h("small", {}, num(t.count))))),
      choices(tr("Segmen"), groups.segments.map((s) => h("label", { class: "option" }, checkbox(s.name, c.audience.segments.includes(s.id), (on) => { c.audience = { ...c.audience, segments: flip(c.audience.segments, s.id, on) }; update(); }), s.name, h("small", {}, num(s.count))))),
      !groups.lists.length && !groups.tags.length && !groups.segments.length && h("p", { class: "hint" }, tr("Belum ada daftar, tag, atau segmen. Buat di layar Kontak.")),
    ].filter(Boolean)));
    const mode = segmented(tr("Penerima"), [["all", tr("Semua kontak")], ["some", tr("Pilih daftar, tag, atau segmen")]], c.audience.all ? "all" : "some", (value) => { c.audience = { ...c.audience, all: value === "all" }; drawPick(); update(); });
    drawPick();
    count();
    return [field(tr("Nama kampanye"), name, tr("Hanya terlihat oleh Anda.")), h("div", { class: "field" }, h("span", {}, tr("Penerima")), mode), pick, result,
      groups.total === 0 && h("div", { class: "note" }, tr("Belum ada kontak. "), button(tr("Buka Kontak"), async () => document.querySelector('.rail [data-view="contacts"]').click()))];
  }

  // ---- 2. isi
  async function message() {
    content = await attempt(() => invoke("draft", { id: c.contentId }));
    if (!content) return h("p", { class: "bad" }, tr("Isi email tidak bisa dibuka."));
    const { images, attachments, ...draft } = content;
    content = { id: c.contentId, to: "", cc: "", bcc: "", subject: draft.subject, format: draft.format, body: draft.body, html: draft.html, blocks: draft.blocks };
    const view = async () => {
      try { await flush(); } catch { return; }
      const sample = await attempt(() => invoke("campaign_sample", { id: c.id }));
      if (sample) await showPreview(c.contentId, ["campaign", c.id], h("p", {}, tr`Contoh untuk ${sample.name || sample.email}. Subjek: `, h("strong", {}, sample.subject || tr("(kosong)"))));
    };
    body = createBody({ id: c.contentId, images, changed, preview: { run: view, text: true }, withBlocks: true });
    let target = null; // kotak subjek yang terakhir ditulis
    const subject = h("input", { value: content.subject, autocomplete: "off", placeholder: tr("Penawaran khusus untuk {{perusahaan|Anda}}"), onfocus: () => { target = subject; }, oninput: () => { content.subject = subject.value; changed(); } });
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
    const secondField = field(tr("Subjek B"), second, tr("Penerima dibagi dua secara acak. Yang dibandingkan adalah balasan, karena email yang dibuka tidak bisa dihitung tanpa server."));
    secondField.hidden = !c.subjectB;
    const test = h("label", { class: "tick" }, checkbox(tr("Uji dua subjek (A/B)"), Boolean(c.subjectB), (on) => {
      secondField.hidden = !on;
      c.subjectB = on ? second.value : "";
      if (!on && target === second) target = null;
      changed();
      if (on) second.focus();
    }), tr("Uji dua subjek (A/B)"));
    const files = h("ul", { class: "files", "aria-label": tr("Lampiran") });
    const drawFiles = (list) => files.replaceChildren(...list.map((f) => h("li", {}, icon("clip"), h("span", { class: "filename" }, f.filename), h("span", { class: "size" }, size(f.size)),
      button(tr("Lepas"), () => changeFiles(() => invoke("detach_file", { draft: c.contentId, file: f.id })), { "aria-label": tr`Lepas ${f.filename}` }))));
    const changeFiles = async (task) => {
      await attempt(task);
      const fresh = await attempt(() => invoke("draft", { id: c.contentId }));
      if (fresh && page === mine) { drawFiles(fresh.attachments); review(); }
    };
    drawFiles(attachments);
    return [field(tr("Subjek"), subject), test, secondField,
      h("div", { class: "variables", role: "group", "aria-label": tr("Sisipkan data penerima") }, h("span", {}, tr("Sisipkan data penerima:")), VARIABLES.map(([name, label]) => button(label, () => insert(name), { class: "chip" })),
        h("small", {}, tr("Tulisan setelah tanda | dipakai jika datanya kosong."))),
      h("div", { class: "content-box" }, body.holder, files,
        h("div", { class: "actions" }, button([icon("clip"), tr("Lampirkan file")], () => changeFiles(() => invoke("attach_files", { draft: c.contentId }))), body.imageButton, body.previewButton, body.select,
          h("span", { class: "grow" }), button(tr("Pakai template"), chooseTemplate), button(tr("Simpan sebagai template"), saveTemplate)))];
  }

  async function chooseTemplate() {
    try { await flush(); } catch { return; }
    let list = await attempt(() => invoke("templates"));
    if (!list) return;
    const id = await dialog(tr("Pakai template"), (close) => {
      const rows = h("div", { class: "stack" });
      const draw = () => rows.replaceChildren(...(list.length ? list.map((t) => h("div", { class: "row" },
        button([h("strong", {}, t.name), h("small", {}, `${t.subject || tr("(tanpa subjek)")} · ${shortDate(t.updatedAt)}`)], () => close(t.id), { class: "template" }),
        iconButton("trash", tr`Hapus template ${t.name}`, async () => {
          if (await confirm(tr("Hapus template ini?"), tr`"${t.name}" akan dihapus. Ini tidak bisa dibatalkan.`, tr("Hapus template"), { danger: true })) {
            await attempt(() => invoke("delete_template", { id: t.id }));
            list = await attempt(() => invoke("templates")) ?? [];
            draw();
          }
        }))) : [h("p", {}, tr("Belum ada template. Tulis isi email, lalu pilih Simpan sebagai template."))]));
      draw();
      return [rows, h("div", { class: "actions" }, button(tr("Batal"), () => close(), { autofocus: true }))];
    });
    if (!id) return;
    const current = body.read();
    const filled = content.subject.trim() || (current.body || current.html).replace(/<[^>]*>|&nbsp;/g, "").trim() || /<img/i.test(current.html) || current.blocks;
    if (filled && !(await confirm(tr("Ganti isi email?"), tr("Subjek, isi, dan lampiran yang sekarang akan diganti dengan isi template."), tr("Ganti"), { danger: true }))) return;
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
    const name = await dialog(tr("Simpan sebagai template"), (close) => {
      const input = h("input", { value: c.name, required: true, maxlength: 80, autofocus: true });
      return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); if (input.value.trim()) close(input.value.trim()); } }, field(tr("Nama template"), input),
        h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
    });
    if (!name) return;
    if (list.some((t) => t.name.toLowerCase() === name.toLowerCase()) && !(await confirm(tr("Ganti template lama?"), tr`Template "${name}" sudah ada dan akan diganti.`, tr("Ganti"), { danger: true }))) return;
    await attempt(async () => { await invoke("save_template", { campaign: c.id, name }); toast(tr("Template tersimpan.")); });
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
      await showPreview(id, ["campaign", child], h("p", {}, tr("Contoh dengan data kontak pertama.")));
    };
    const editor = createBody({ id, images: draft.images, changed: later, preview: { run: view, text: true }, withBlocks: true });
    saveFollowUp = async () => {
      if (!editor.ready) return;
      const next = read(), text = JSON.stringify(next);
      if (text === written) return;
      try { await invoke("save_draft", { draft: next }); written = text; problem.textContent = ""; } catch (e) { problem.textContent = String(e); throw e; }
    };
    let finish;
    const done = dialog(tr("Isi follow-up"), (close) => {
      finish = async () => { try { await flush(); } catch { return; } close(); };
      return h("div", { class: "follow-up" },
        h("p", { class: "hint" }, tr`Dikirim ${num(c.followDays)} hari setelah email pertama, dengan subjek "Re: …" yang sama, hanya ke yang belum membalas.`),
        h("div", { class: "variables", role: "group", "aria-label": tr("Sisipkan data penerima") }, h("span", {}, tr("Sisipkan data penerima:")), VARIABLES.map(([name, label]) => button(label, () => editor.insert(variable(name)), { class: "chip" }))),
        h("div", { class: "content-box" }, editor.holder, h("div", { class: "actions" }, editor.imageButton, editor.previewButton, editor.select)), problem,
        h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Selesai"), () => finish(), { class: "primary" })));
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
      return h("div", { class: "field" }, h("label", { for: input.id }, label), h("div", { class: "stepper-input" }, iconButton("minus", tr`Kurangi ${label.toLowerCase()}`, () => move(-by)), input, h("span", {}, unit), iconButton("plus", tr`Tambah ${label.toLowerCase()}`, () => move(by))), h("small", {}, hint));
    };
    const local = (date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString();
    const at = new Date((c.scheduledAt ?? 0) * 1000);
    const start = c.scheduledAt ? at : new Date(Date.now() + 86400000);
    if (!c.scheduledAt) start.setHours(8, 30, 0, 0);
    const pick = () => { const t = new Date(`${date.value}T${time.value}`).getTime(); if (t) { c.scheduledAt = Math.floor(t / 1000); changed(); } };
    const date = h("input", { type: "date", value: local(start).slice(0, 10), min: local(new Date()).slice(0, 10), onchange: pick });
    const time = h("input", { type: "time", value: local(start).slice(11, 16), onchange: pick });
    const when = h("div", { class: "pair" }, field(tr("Tanggal"), date), field(tr("Jam"), time, tr("Waktu komputer ini.")));
    when.hidden = !c.scheduledAt;
    const mode = segmented(tr("Jadwal pengiriman"), [["now", tr("Kirim sekarang")], ["later", tr("Jadwalkan nanti")]], c.scheduledAt ? "later" : "now", (value) => { when.hidden = value === "now"; if (value === "now") { c.scheduledAt = null; changed(); } else pick(); });
    const days = number(tr("Tunggu"), "followDays", tr("hari"), 1, 30, 1, tr("Dihitung untuk tiap penerima sejak email pertamanya terkirim."));
    const daysInput = days.querySelector("input");
    const follow = h("div", { class: "follow-up-settings" }, days, button([icon("edit"), tr("Tulis isi follow-up")], writeFollowUp),
      h("p", { class: "hint" }, tr("Yang sudah membalas, berhenti langganan, atau emailnya bounce tidak dikirimi. Follow-up ikut memakai batas harian.")));
    follow.hidden = !c.followDays;
    const followToggle = h("label", { class: "tick" }, checkbox(tr("Kirim follow-up otomatis"), c.followDays > 0, (on) => {
      follow.hidden = !on;
      c.followDays = on ? Number(daysInput.value) || 3 : 0;
      if (on) daysInput.value = c.followDays;
      changed();
    }), tr("Kirim follow-up otomatis ke yang belum membalas"));
    return [field(tr("Akun pengirim"), account),
      h("div", { class: "pair" }, number(tr("Batas harian"), "dailyLimit", tr("email / hari"), 1, 10000, 50, tr("Dihitung dari 24 jam terakhir, termasuk email biasa dan kampanye lain dari akun ini.")),
        number(tr("Jeda antar email"), "delaySeconds", tr("detik"), 5, 3600, 5, tr("Jeda sebenarnya sedikit diacak supaya pengiriman tidak kaku."))),
      h("div", { class: "field" }, h("span", {}, tr("Jadwal pengiriman")), mode), when, followToggle, follow, h("p", { class: "summary", "data-estimate": true }), h("p", { class: "hint" }, AWAKE)];
  }

  // ---- 4. tinjau
  async function overview() {
    const [draft, sample] = await Promise.all([attempt(() => invoke("draft", { id: c.contentId })), attempt(() => invoke("campaign_sample", { id: c.id }))]);
    const account = state.accounts.find((a) => a.id === c.accountId);
    const line = (label, value, at) => [h("dt", {}, label), h("dd", {}, value), h("dd", {}, button(tr("Ubah"), () => goTo(at), { class: "quiet", "aria-label": tr`Ubah ${label.toLowerCase()}` }))];
    return [h("dl", { class: "overview" },
      line(tr("Penerima"), h("span", { "data-audience": true }, "…"), 0), line(tr("Subjek"), sample?.subject || tr("(kosong)"), 1), c.subjectB.trim() && line(tr("Subjek B"), c.subjectB, 1),
      line(tr("Lampiran"), draft?.attachments.length ? draft.attachments.map((f) => f.filename).join(", ") : tr("Tidak ada"), 1),
      line(tr("Pengirim"), account?.email ?? "", 2), line(tr("Kecepatan"), tr`Paling banyak ${num(c.dailyLimit)} email per hari, jeda ${num(c.delaySeconds)} detik`, 2),
      line(tr("Mulai"), c.scheduledAt ? dateTime(c.scheduledAt) : tr("Segera setelah disetujui"), 2),
      line("Follow-up", c.followDays ? tr`${num(c.followDays)} hari kemudian, ke yang belum membalas` : tr("Tidak ada"), 2)),
    h("p", { class: "summary", "data-estimate": true }),
    h("div", { class: "actions" }, button([icon("eye"), tr("Pratinjau")], () => showPreview(c.contentId, ["campaign", c.id], sample && h("p", {}, tr`Contoh untuk ${sample.name || sample.email}. Subjek: `, h("strong", {}, sample.subject || tr("(kosong)"))))),
      button([icon("sent"), tr("Kirim email uji")], sendTest)),
    h("p", { class: "hint" }, tr("Setiap penerima mendapat email sendiri. Permintaan berhenti langganan dan balasan dibaca dari inbox akun pengirim.")), h("p", { class: "hint" }, AWAKE)];
  }

  async function sendTest() {
    const account = await dialog(tr("Kirim email uji"), (close) => {
      const to = h("select", { autofocus: true }, state.accounts.map((a) => option(a.id, a.email)));
      to.value = c.accountId;
      return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); close(Number(to.value)); } }, field(tr("Kirim ke akun Anda"), to, tr("Memakai data kontak pertama sebagai contoh.")),
        h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Kirim uji"))));
    });
    if (!account) return;
    toast(tr("Mengirim email uji…"), null, 60);
    await attempt(async () => { await invoke("send_test", { campaign: c.id, account }); toast(tr("Email uji terkirim. Periksa inbox Anda.")); });
  }

  const startButton = () => button(c.scheduledAt ? tr("Jadwalkan kampanye") : tr("Mulai kampanye"), async () => {
    const r = await attempt(async () => { await flush(); return invoke("review_campaign", { id: c.id }); });
    if (!r) return;
    if (r.problems.length) { error.textContent = r.problems.join(" "); return; }
    const missing = r.missing.length ? tr` Data berikut kosong pada sebagian penerima: ${r.missing.map((m) => `${m.name} (${num(m.count)})`).join(", ")}.` : "";
    const ok = await confirm(c.scheduledAt ? tr("Jadwalkan kampanye ini?") : tr("Mulai kampanye ini?"),
      [tr`${num(r.audience.active)} email akan dikirim satu per satu${c.scheduledAt ? tr` mulai ${dateTime(c.scheduledAt)}` : tr(" mulai sekarang")}. Email yang sudah terkirim tidak bisa ditarik.${missing}`,
        ...(c.followDays ? [tr`Yang belum membalas dikirimi follow-up ${num(c.followDays)} hari kemudian.`] : []), h("p", {}, AWAKE)], c.scheduledAt ? tr("Jadwalkan") : tr("Mulai kirim"));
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
      ...r.problems.map((text) => ["bad", tr("Perlu dilengkapi"), text]),
      ...(domain.checks ?? []).map((d) => [d.state, d.title, d.text]),
      ["ok", tr("Link berhenti langganan"), tr("Selalu terpasang di bawah isi email")],
      r.largeFiles.length ? ["warning", tr("Lampiran besar"), tr`${r.largeFiles.map(([name, bytes]) => `${name} (${size(bytes)})`).join(", ")}. Disarankan di bawah 2 MB agar tidak dianggap spam.`] : ["ok", tr("Ukuran lampiran"), tr("Tidak ada lampiran di atas 2 MB")],
      r.missing.length ? ["warning", tr("Data penerima kosong"), r.missing.map((m) => tr`${m.name}: ${num(m.count)} kontak`).join(", ")] : ["ok", tr("Data penerima"), tr("Lengkap untuk variabel yang dipakai")],
      r.audience.active > 0 && ["ok", tr("Daftar penerima"), tr`${num(r.audience.active)} kontak aktif, tanpa alamat ganda`],
      r.mistyped > 0 && ["warning", tr("Alamat salah ketik"), tr`${num(r.mistyped)} alamat tampak salah ketik. Perbaiki lewat Kontak > Rapikan supaya tidak bounce.`],
      r.spam && [r.spam.level === "low" ? "ok" : "warning", { low: tr("Risiko spam rendah"), medium: tr("Risiko spam sedang"), high: tr("Risiko spam tinggi") }[r.spam.level], [...r.spam.findings, tr("Ini perkiraan dari isi email, bukan jaminan.")].join(" ")],
    ].filter(Boolean);
    const rank = { bad: 0, warning: 1, unknown: 2, ok: 3 };
    items.sort((a, b) => rank[a[0]] - rank[b[0]]);
    const count = (...states) => items.filter(([s]) => states.includes(s)).length;
    const [bad, warning, unknown] = [count("bad"), count("warning"), count("unknown")];
    // Yang tidak bisa dipastikan bukan kegagalan, jadi tidak ikut mengubah kesimpulan.
    const verdict = bad ? pill(tr`${bad} perlu dilengkapi`, "bad") : warning ? pill(tr`${warning} perlu diperhatikan`, "warn") : pill(tr("Tidak ada masalah"), "ok");
    const word = { bad: tr("Perlu dilengkapi"), warning: tr("Peringatan"), unknown: tr("Tidak bisa dipastikan"), ok: tr("Lolos") };
    swap(checklist, h("header", {}, h("h2", {}, tr("Pemeriksaan sebelum kirim")), verdict),
      h("p", { class: "hint" }, [tr`${count("ok")} lolos`, unknown && tr`${unknown} tidak bisa dipastikan`].filter(Boolean).join(", ")),
      h("ul", {}, items.map(([s, name, text]) => h("li", { class: s }, icon({ ok: "check", unknown: "help" }[s] ?? "alert"), h("div", {}, h("strong", {}, name), h("span", { class: "sr" }, ` (${word[s]})`), h("p", {}, text))))),
      domain.checks ? button(tr("Periksa domain lagi"), () => { checkDomain(true); review(); }, { class: "quiet", "data-key": "domain" }) : h("p", { class: "hint" }, tr("Memeriksa domain pengirim…")));
    for (const e of form.querySelectorAll("[data-estimate]")) e.replaceChildren(icon("clock"), h("span", {}, r.estimate ? tr`Perkiraan selesai ${dateTime(r.estimate)} untuk ${num(r.audience.active)} penerima.` : tr("Perkiraan selesai muncul setelah penerima dipilih.")));
    const audience = form.querySelector("[data-audience]");
    if (audience) audience.textContent = tr`${num(r.audience.active)} kontak aktif`;
  }

  enter(mine, "campaign", h("header", { class: "page-head" }, back(), h("div", { class: "row" }, title, saved), stepper), form, checklist);
  await render();
  await review();
}

const variable = (name) => (name === "email" ? "{{email}}" : `{{${name}|${{ [tr("nama")]: tr("Bapak/Ibu"), [tr("perusahaan")]: tr("perusahaan Anda") }[name] ?? ""}}}`);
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

const DELIVERY = { pending: [tr("Dalam antrean"), "neutral"], sending: [tr("Sedang dikirim"), "warn"], sent: [tr("Terkirim"), "ok"], failed: [tr("Gagal"), "bad"], skipped: [tr("Dilewati"), "neutral"], uncertain: [tr("Tidak pasti"), "warn"] };
const deliveryPill = (r) => (r.status === "failed" && r.bouncedAt ? pill("Bounce", "bad") : pill(...DELIVERY[r.status]));
const FILTERS = [["", tr("Semua status")], ["sent", tr("Terkirim")], ["pending", tr("Dalam antrean")], ["bounced", "Bounce"], ["failed", tr("Gagal, termasuk bounce")], ["uncertain", tr("Tidak pasti")], ["skipped", tr("Dilewati")], ["replied", tr("Membalas")], ["unsubscribed", tr("Berhenti langganan")]];

async function showProgress(first) {
  const { id } = first;
  const query = { campaign: id, search: "", state: "", page: 0 };
  let ticket = 0;
  const top = h("div", { class: "progress-top" });
  const table = h("div", { class: "table-scroll" });
  const foot = h("div");
  const search = h("input", { type: "search", "data-search": true, placeholder: tr("Cari penerima…"), "aria-label": tr("Cari penerima"), autocomplete: "off", spellcheck: "false", oninput: debounced(() => { Object.assign(query, { search: search.value, page: 0 }); load(); }) });
  const filter = h("select", { "aria-label": tr("Saring status penerima"), onchange: () => { Object.assign(query, { state: filter.value, page: 0 }); load(); } }, FILTERS.map(([value, text]) => option(value, text)));
  const mine = { kind: "progress", refresh: load };

  async function load() {
    const turn = ++ticket;
    const reply = await attempt(() => Promise.all([invoke("campaign", { id }), invoke("campaign_recipients", { query })]));
    if (!reply || page !== mine || turn !== ticket) return;
    const [c, found] = reply;
    if (c.status === "draft") return showWizard(c);
    head(c);
    swap(foot, found.total > 0 && pager({ ...found, page: query.page, noun: tr("penerima"), go: (to) => { query.page = to; load(); } }));
    if (!found.rows.length) return table.replaceChildren(h("p", { class: "empty" }, tr("Tidak ada penerima yang cocok.")));
    swap(table, h("table", {},
      h("thead", {}, h("tr", {}, [tr("Nama"), "Email", tr("Perusahaan"), "Status", tr("Waktu"), tr("Aktivitas")].map((t) => h("th", { scope: "col" }, t)))),
      h("tbody", {}, found.rows.map((r) => h("tr", {},
        h("td", {}, button([avatar(r.name || r.email, { class: "small" }), h("span", { class: "label" }, r.name || r.email)], () => actions.openContact(r.contactId), { class: "cell", disabled: !r.contactId, "data-key": `r${r.id}`, title: r.contactId ? tr("Buka kontak") : tr("Kontak sudah dihapus") })),
        h("td", { title: r.email }, r.email), h("td", { title: r.company }, r.company), h("td", {}, deliveryPill(r), c.test && h("small", {}, tr`Subjek ${r.variant.toUpperCase()}`)), h("td", {}, r.sentAt ? shortDate(r.sentAt) : "–"),
        h("td", { class: "activity" }, r.status === "uncertain"
          ? [button(tr("Kirim ulang"), () => resolve(r, true), { "data-key": `u${r.id}` }), button(tr("Anggap terkirim"), () => resolve(r, false))]
          : [r.unsubscribedAt && tr`Berhenti langganan ${shortDate(r.unsubscribedAt)}`, r.repliedAt && tr`Membalas ${shortDate(r.repliedAt)}`, r.error].filter(Boolean).map((t) => h("p", { title: t }, t))))))));
  }

  async function resolve(r, resend) {
    if (resend && !(await confirm(tr("Kirim ulang ke alamat ini?"), tr`Aplikasi tertutup atau koneksi putus saat mengirim ke ${r.email}, jadi email mungkin sudah sampai. Jika dikirim ulang, ia bisa menerima dua kali.`, tr("Kirim ulang")))) return;
    await attempt(() => invoke("resolve_recipient", { id: r.id, resend }));
    await load();
  }

  /** Setelah dipulihkan dari backup, email yang sudah terkirim bisa tercatat belum terkirim. */
  async function resume(c) {
    if (/^(Dipulihkan dari|Restored from a) backup/.test(c.note ?? "") && !(await confirm(tr("Lanjutkan kampanye ini?"), c.note, tr("Tetap lanjutkan"), { danger: true }))) return;
    await act("resume_campaign");
  }

  const act = (command) => attempt(async () => { await invoke(command, { id }); await load(); });
  async function cancel(c) {
    const scheduled = c.status === "scheduled";
    const ok = scheduled
      ? await confirm(tr("Batalkan jadwal?"), tr("Kampanye kembali menjadi draf dan bisa diubah lagi. Belum ada email yang terkirim."), tr("Batalkan jadwal"), { no: tr("Kembali") })
      : await confirm(tr("Batalkan kampanye?"), tr`${num(c.tally.pending)} penerima yang belum dikirimi akan dilewati. Kampanye yang dibatalkan tidak bisa dilanjutkan.${c.followUp ? tr(" Follow-up-nya juga dibatalkan.") : ""}`, tr("Batalkan kampanye"), { danger: true, no: tr("Kembali") });
    if (ok) await act("cancel_campaign");
  }

  /** Hasil uji subjek. Pemenang hanya disebut jika bedanya cukup jelas (`better` dari Rust). */
  function subjectTest(c) {
    const { a, b, better } = c.test;
    const verdict = better ? tr`Subjek ${better.toUpperCase()} mendapat lebih banyak balasan, dan bedanya cukup jelas.` : tr("Belum ada pemenang. Bedanya masih bisa kebetulan, atau balasannya belum cukup banyak.");
    return h("section", { class: "panel progress subject-test", "aria-label": tr("Uji subjek") }, h("div", { class: "row" }, h("strong", {}, tr("Uji subjek")), h("span", { class: "hint" }, verdict)),
      h("table", {}, h("thead", {}, h("tr", {}, [tr("Versi"), tr("Subjek"), tr("Terkirim"), tr("Balasan"), tr("Berhenti")].map((t, i) => h("th", { scope: "col", class: i > 1 ? "n" : null }, t)))),
        h("tbody", {}, [["A", a], ["B", b]].map(([name, v]) => h("tr", {}, h("td", {}, h("strong", {}, name)), h("td", { title: v.subject }, v.subject), h("td", { class: "n" }, num(v.tally.sent)),
          h("td", { class: "n" }, num(v.tally.replied), h("small", {}, percent(v.tally.replied, v.tally.sent))), h("td", { class: "n" }, num(v.tally.unsubscribed)))))));
  }

  function head(c) {
    const t = c.tally;
    const kpi = (label, value, text) => h("div", { class: "kpi" }, h("span", {}, label), h("strong", {}, num(value)), h("small", {}, text));
    const waiting = t.pending + t.sending;
    const others = [t.failed && tr`${num(t.failed)} gagal`, t.uncertain && tr`${num(t.uncertain)} tidak pasti`, t.skipped && tr`${num(t.skipped)} dilewati`].filter(Boolean);
    const when = c.status === "scheduled" ? tr`Mulai ${dateTime(c.scheduledAt)}` : c.finishedAt ? `${c.status === "cancelled" ? tr("Dibatalkan") : tr("Selesai")} ${dateTime(c.finishedAt)}` : c.status === "running" && c.estimate ? tr`Perkiraan selesai ${dateTime(c.estimate)}` : "";
    const bar = h("progress", { max: t.total || 1, "aria-label": tr("Email terkirim") });
    bar.value = t.sent;
    swap(top,
      h("header", { class: "page-head" }, back(),
        h("div", { class: "row" }, h("h1", {}, nameOf(c)), statusPill(c), h("span", { class: "grow" }),
          c.status === "running" && button([icon("pause"), tr("Jeda")], () => act("pause_campaign"), { "data-key": "toggle" }),
          c.status === "paused" && button([icon("play"), tr("Lanjutkan")], () => resume(c), { class: "primary", "data-key": "toggle" }),
          ["running", "paused", "scheduled"].includes(c.status) && button([icon("close"), c.status === "scheduled" ? tr("Batalkan jadwal") : tr("Batalkan")], () => cancel(c), { class: "danger", "data-key": "cancel" })),
        h("p", { class: "meta" }, [tr`Pengirim: ${c.sender}`, c.startedAt && tr`Dimulai ${dateTime(c.startedAt)}`].filter(Boolean).join(" · ")),
        c.parentId && h("p", { class: "meta" }, tr("Ini follow-up otomatis. "), button(tr("Buka email pertama"), () => show(c.parentId), { class: "quiet inline", "data-key": "parent" })),
        c.followUp && c.status !== "cancelled" && h("p", { class: "meta" }, c.followUp.status === "draft" ? tr`Follow-up dikirim ${num(c.followDays)} hari setelah email pertama, ke yang belum membalas.` : ["Follow-up: ", STATUS[c.followUp.status][0].toLowerCase(), ". ", button(tr("Buka follow-up"), () => show(c.followUp.id), { class: "quiet inline", "data-key": "follow" })])),
      c.note && h("div", { class: "note", role: "status" }, c.note, c.nextAt && c.status === "running" ? tr` Berikutnya ${dateTime(c.nextAt)}.` : ""),
      t.uncertain > 0 && h("div", { class: "note row" }, h("span", { class: "grow" }, tr`${num(t.uncertain)} penerima belum pasti menerima email. Tidak ada yang dikirim ulang sebelum Anda memutuskan.`), button(tr("Lihat"), () => { filter.value = query.state = "uncertain"; query.page = 0; load(); })),
      h("section", { class: "panel progress", "aria-label": tr("Progres") }, h("div", { class: "row" }, h("strong", {}, tr`${num(t.sent)} dari ${num(t.total)} terkirim`), pill(percent(t.sent, t.total), "ok"), others.length > 0 && h("span", { class: "hint" }, others.join(" · ")), h("span", { class: "grow" }), when && [icon("clock"), h("span", {}, when)]), bar,
        ["running", "scheduled"].includes(c.status) && h("p", { class: "hint" }, AWAKE)),
      h("div", { class: "kpis" }, kpi(tr("Terkirim"), t.sent, tr`${percent(t.sent, t.total)} dari penerima`), kpi("Bounce", t.bounced, tr`${percent(t.bounced, t.sent + t.bounced)} dari yang dikirim`),
        kpi(tr("Balasan"), t.replied, tr`${percent(t.replied, t.sent)} dari terkirim`), kpi(tr("Berhenti langganan"), t.unsubscribed, tr`${percent(t.unsubscribed, t.sent)} dari terkirim`), kpi(tr("Menunggu"), waiting, waiting ? tr("Belum dikirim") : tr("Tidak ada antrean"))),
      c.test && subjectTest(c));
  }

  enter(mine, "progress-page", top, h("section", { class: "panel sheet", "aria-label": tr("Status pengiriman penerima") },
    h("header", {}, h("h2", {}, tr("Status pengiriman penerima")), h("span", { class: "grow" }), search, filter, button([icon("download"), tr("Ekspor")], () => attempt(async () => { if (await invoke("export_recipients", { campaign: id })) toast(tr("Log penerima sudah diekspor.")); }))), table, foot));
  head(first);
  await load();
}
