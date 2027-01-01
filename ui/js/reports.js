// Laporan: perbandingan kampanye (OT-2). Angkanya sama dengan log penerima.
import { attempt, button, h, invoke, shortDate, toast } from "./dom.js";
import { icon } from "./icons.js";
import { num, option, percent, swap } from "./parts.js";
import { statusPill } from "./campaigns.js";
import { actions } from "./state.js";

const PERIODS = [["30", "30 hari terakhir"], ["90", "90 hari terakhir"], ["365", "1 tahun terakhir"], ["", "Semua waktu"]];
let period = "90";
let ui = null;
let ticket = 0;

const since = () => (period ? Math.floor(Date.now() / 1000) - Number(period) * 86400 : null);

export async function open(root) {
  const select = h("select", { "aria-label": "Periode", onchange: () => { period = select.value; refresh(); } }, PERIODS.map(([value, text]) => option(value, text)));
  select.value = period;
  ui = { kpis: h("div", { class: "kpis" }), table: h("div", { class: "table-scroll" }, h("p", { class: "empty" }, "Memuat laporan…")), save: button([icon("download"), "Ekspor"], () => attempt(async () => { if (await invoke("export_report", { since: since() })) toast("Laporan sudah diekspor."); })) };
  root.className = "view report";
  root.replaceChildren(h("header", { class: "page-head" }, h("div", { class: "row" }, h("h1", {}, "Laporan"), h("span", { class: "grow" }), select, ui.save)), ui.kpis,
    h("section", { class: "panel sheet", "aria-label": "Perbandingan kampanye" }, h("header", {}, h("h2", {}, "Perbandingan kampanye")), ui.table),
    h("p", { class: "hint" }, "Klik dan jumlah email yang dibuka tidak dihitung, karena itu membutuhkan server. Bounce, balasan, dan berhenti langganan dibaca dari inbox akun pengirim."));
  await refresh();
}

export async function refresh() {
  const mine = ++ticket;
  let r;
  try { r = await invoke("report", { since: since() }); } catch (error) {
    if (mine === ticket) ui.table.replaceChildren(h("div", { class: "empty bad" }, h("p", {}, String(error)), button("Coba lagi", refresh)));
    return;
  }
  if (mine !== ticket) return;
  const t = r.total;
  const kpi = (label, value, text) => h("div", { class: "kpi" }, h("span", {}, label), h("strong", {}, num(value)), h("small", {}, text));
  ui.save.disabled = !r.campaigns.length;
  ui.kpis.replaceChildren(kpi("Kampanye", r.campaigns.length, "Pada periode ini"), kpi("Terkirim", t.sent, `${percent(t.sent, t.total)} dari penerima`), kpi("Bounce", t.bounced, `${percent(t.bounced, t.sent + t.bounced)} dari yang dikirim`),
    kpi("Balasan", t.replied, `${percent(t.replied, t.sent)} dari terkirim`), kpi("Berhenti langganan", t.unsubscribed, `${percent(t.unsubscribed, t.sent)} dari terkirim`));
  if (!r.campaigns.length) return ui.table.replaceChildren(h("div", { class: "empty" }, h("h2", {}, "Belum ada data"), h("p", {}, "Laporan muncul setelah kampanye mulai dikirim pada periode ini.")));
  const cell = (value, whole) => h("td", { class: "n" }, num(value), h("small", {}, percent(value, whole)));
  swap(ui.table, h("table", {},
    h("thead", {}, h("tr", {}, ["Kampanye", "Status", "Mulai", "Penerima", "Terkirim", "Bounce", "Balasan", "Berhenti"].map((name, i) => h("th", { scope: "col", class: i > 2 ? "n" : null }, name)))),
    h("tbody", {}, r.campaigns.map((c) => h("tr", { onclick: (e) => { if (!e.target.closest("button")) actions.openCampaign(c.id); } },
      h("td", {}, button(h("span", { class: "label" }, c.name), () => actions.openCampaign(c.id), { class: "cell strong", "data-key": `c${c.id}`, title: c.name })),
      h("td", {}, statusPill(c)), h("td", {}, shortDate(c.startedAt)), h("td", { class: "n" }, num(c.tally.total)),
      cell(c.tally.sent, c.tally.total), cell(c.tally.bounced, c.tally.sent + c.tally.bounced), cell(c.tally.replied, c.tally.sent), cell(c.tally.unsubscribed, c.tally.sent))))));
}
