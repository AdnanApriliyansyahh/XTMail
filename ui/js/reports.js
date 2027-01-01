// Laporan: perbandingan kampanye (OT-2). Angkanya sama dengan log penerima.
import { attempt, button, h, invoke, shortDate, toast } from "./dom.js";
import { setHead } from "./head.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { num, option, percent } from "./parts.js";
import { statusPill } from "./campaigns.js";
import { actions } from "./state.js";

const PERIODS = [["30", tr("30 hari terakhir")], ["90", tr("90 hari terakhir")], ["365", tr("1 tahun terakhir")], ["", tr("Semua waktu")]];
let period = "90";
let ui = null;
let ticket = 0;

const since = () => (period ? Math.floor(Date.now() / 1000) - Number(period) * 86400 : null);

export async function open(root) {
  const select = h("select", { class: "soft", "aria-label": tr("Periode"), onchange: () => { period = select.value; refresh(); } }, PERIODS.map(([value, text]) => option(value, text)));
  select.value = period;
  const save = button([icon("download"), tr("Ekspor")], () => attempt(async () => { if (await invoke("export_report", { since: since() })) toast(tr("Laporan sudah diekspor.")); }), { class: "soft" });
  ui = {
    save, total: h("section", { class: "glass total", "aria-label": tr("Ringkasan") }),
    note: h("span", { class: "hint" }), list: h("div", { class: "compare-list" }, h("p", { class: "empty" }, tr("Memuat laporan…"))),
  };
  setHead({ actions: [select, save] });
  root.className = "view report";
  root.replaceChildren(ui.total, h("section", { class: "glass compare", "aria-label": tr("Perbandingan kampanye") },
    h("header", {}, h("h2", {}, tr("Perbandingan kampanye")), ui.note), ui.list));
  await refresh();
}

const SVG = "http://www.w3.org/2000/svg";
/** Cincin persentase. Angkanya juga tertulis di tengah. */
function ring(part, whole) {
  const svg = document.createElementNS(SVG, "svg");
  for (const [name, value] of Object.entries({ viewBox: "0 0 36 36", class: "ring", "aria-hidden": "true" })) svg.setAttribute(name, value);
  const circle = (name, share) => {
    const c = document.createElementNS(SVG, "circle");
    for (const [key, value] of Object.entries({ cx: 18, cy: 18, r: 15.9155, class: name, "stroke-dasharray": `${share} 100` })) c.setAttribute(key, value);
    return c;
  };
  const share = whole ? (part / whole) * 100 : 0;
  svg.append(circle("ring-track", 100), ...(share ? [circle("ring-value", share)] : []));
  return h("div", { class: "ring-box" }, svg, h("strong", {}, percent(part, whole)));
}

function tile(label, value, [part, whole], text, tone = "") {
  const bar = h("progress", { max: whole || 1, class: tone, "aria-hidden": "true" });
  bar.value = part;
  return h("div", { class: "tile" }, h("span", {}, label), h("strong", {}, num(value)), bar, h("small", {}, text));
}

export async function refresh() {
  const mine = ++ticket;
  let r;
  try { r = await invoke("report", { since: since() }); } catch (error) {
    if (mine === ticket) ui.list.replaceChildren(h("div", { class: "empty bad" }, h("p", {}, String(error)), button(tr("Coba lagi"), refresh)));
    return;
  }
  if (mine !== ticket) return;
  const t = r.total;
  const done = r.campaigns.filter((c) => c.status === "done").length;
  ui.save.disabled = !r.campaigns.length;
  ui.total.replaceChildren(
    h("div", { class: "headline" }, h("div", {}, h("p", { class: "hint" }, tr("Total terkirim")), h("p", { class: "big" }, h("strong", {}, num(t.sent)), ` / ${num(t.total)}`), h("p", { class: "hint" }, tr("dari semua penerima"))), ring(t.sent, t.total)),
    h("div", { class: "tiles" },
      tile(tr("Kampanye"), r.campaigns.length, [done, r.campaigns.length], tr`${num(done)} selesai`),
      tile(tr("Balasan"), t.replied, [t.replied, t.sent], tr`${percent(t.replied, t.sent)} dari terkirim`),
      tile("Bounce", t.bounced, [t.bounced, t.sent + t.bounced], tr`${percent(t.bounced, t.sent + t.bounced)} dari yang dikirim`, "cool"),
      tile(tr("Berhenti langganan"), t.unsubscribed, [t.unsubscribed, t.sent], tr`${percent(t.unsubscribed, t.sent)} dari terkirim`, "cool")),
    h("p", { class: "hint" }, tr("Klik dan jumlah email yang dibuka tidak dihitung, karena itu membutuhkan server. Bounce, balasan, dan berhenti langganan dibaca dari inbox akun pengirim.")));
  ui.note.textContent = r.campaigns.length ? tr("Persen di kanan adalah balasan dari email terkirim.") : "";
  if (!r.campaigns.length) return ui.list.replaceChildren(h("div", { class: "empty" }, h("h2", {}, tr("Belum ada data")), h("p", {}, tr("Laporan muncul setelah kampanye mulai dikirim pada periode ini."))));
  const focused = ui.list.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  ui.list.replaceChildren(...r.campaigns.map((c) => {
    const n = c.tally;
    const facts = [tr`${num(n.sent)} dari ${num(n.total)} terkirim`, tr`${num(n.replied)} balasan`, tr`${num(n.bounced)} bounce (${percent(n.bounced, n.sent + n.bounced)})`, tr`${num(n.unsubscribed)} berhenti (${percent(n.unsubscribed, n.sent)})`];
    return h("button", { type: "button", class: "compare-item", "data-key": `c${c.id}`, onclick: () => actions.openCampaign(c.id) },
      h("span", { class: "about" }, h("span", { class: "row" }, h("strong", {}, c.name), statusPill(c), h("time", {}, shortDate(c.startedAt))), h("span", { class: "hint" }, facts.join(" · "))),
      h("span", { class: `pill ${n.replied ? "warm" : "neutral"}`, title: tr("Balasan") }, percent(n.replied, n.sent)));
  }));
  if (focused) [...ui.list.children].find((e) => e.dataset.key === focused)?.focus();
}
