// Merapikan kontak: memeriksa alamat (KT-10) dan menggabungkan kontak ganda (KT-11).
import { button, confirm, dialog, h, invoke, toast } from "./dom.js";
import { icon } from "./icons.js";
import { checkbox, num, swap } from "./parts.js";

const TAG = "periksa alamat";
const REASON = { email: "Alamat Gmail yang masuk ke kotak yang sama", name: "Nama yang sama", phone: "Nomor telepon yang sama" };

/** Mengembalikan true jika ada kontak yang berubah. */
export async function openCleanup() {
  let changed = false;
  await dialog("Rapikan kontak", (close) => {
    const body = h("div", { class: "cleanup" });
    const start = () => body.replaceChildren(
      card("check", "Periksa alamat", "Mencari domain salah ketik seperti gmial.com, dan domain yang tidak bisa menerima email. Hanya nama domainnya yang ditanyakan ke DNS.", "Periksa", addresses),
      card("users", "Kontak ganda", "Mencari orang yang tercatat lebih dari sekali, lalu menggabungkannya menjadi satu kontak.", "Cari", duplicates));
    const card = (name, title, text, label, run) => h("div", { class: "setting" }, icon(name), h("span", { class: "grow" }, h("strong", {}, title), h("small", {}, text)), button(label, run, { "aria-label": title }));
    const failed = (e) => body.replaceChildren(h("p", { class: "bad", role: "alert" }, String(e)), button("Kembali", start));
    const nothing = (text) => h("p", { class: "check", role: "status" }, icon("check"), text);

    async function addresses() {
      body.replaceChildren(h("p", { role: "status" }, "Memeriksa domain. Bisa sampai satu menit jika kontaknya banyak…"));
      let report;
      try { report = await invoke("check_addresses"); } catch (e) { return failed(e); }
      let rows = report.issues;
      const picked = new Set();
      const error = h("p", { class: "bad", role: "alert" });
      const fix = async (row) => {
        error.textContent = "";
        try {
          const contact = await invoke("contact", { id: row.contact });
          await invoke("save_contact", { contact: { ...contact, email: row.suggestion } });
          changed = true;
          rows = rows.filter((r) => r !== row);
          picked.delete(row.contact);
          draw();
        } catch (e) { error.textContent = `${e} Jika orangnya sudah tercatat dengan alamat yang benar, centang baris ini lalu pilih Hapus terpilih.`; }
      };
      const mark = async () => {
        try {
          await invoke("change_contacts", { ids: [...picked], change: { kind: "addTag", tag: TAG } });
          changed = true;
          toast(`${num(picked.size)} kontak diberi tag "${TAG}".`);
          close();
        } catch (e) { error.textContent = String(e); }
      };
      const remove = async () => {
        if (!(await confirm("Hapus kontak?", `${num(picked.size)} kontak akan dihapus beserta catatannya. Ini tidak bisa dibatalkan.`, "Hapus", { danger: true }))) return;
        try {
          await invoke("change_contacts", { ids: [...picked], change: { kind: "delete" } });
          changed = true;
          rows = rows.filter((r) => !picked.has(r.contact));
          picked.clear();
          draw();
        } catch (e) { error.textContent = String(e); }
      };
      const draw = () => {
        const all = checkbox("Pilih semua", rows.length > 0 && picked.size === rows.length, (on) => { picked.clear(); if (on) rows.forEach((r) => picked.add(r.contact)); draw(); }, { "data-key": "all" });
        swap(body,
          h("p", { role: "status" }, `${num(report.checked)} kontak aktif diperiksa, ${rows.length ? `${num(rows.length)} perlu dilihat` : "tidak ada masalah tersisa"}.`),
          report.unknown > 0 && h("p", { class: "hint" }, `${num(report.unknown)} alamat tidak bisa dipastikan karena DNS tidak menjawab. Coba lagi saat internet lancar.`),
          rows.length ? h("div", { class: "table-scroll map" }, h("table", {},
            h("thead", {}, h("tr", {}, h("th", { class: "pick" }, all), ["Kontak", "Masalah", "Perbaikan"].map((t) => h("th", { scope: "col" }, t)))),
            h("tbody", {}, rows.map((r) => h("tr", {}, h("td", { class: "pick" }, checkbox(`Pilih ${r.email}`, picked.has(r.contact), (on) => { if (on) picked.add(r.contact); else picked.delete(r.contact); draw(); }, { "data-key": `p${r.contact}` })),
              h("td", { title: `${r.name} ${r.email}`.trim() }, r.email, r.name && h("small", {}, r.name)),
              h("td", {}, r.kind === "typo" ? "Tampak salah ketik" : "Domain tidak menerima email"),
              h("td", {}, r.suggestion ? button(`Ganti ke @${r.suggestion.split("@")[1]}`, () => fix(r), { "data-key": `f${r.contact}`, title: r.suggestion }) : "–")))))) : nothing("Semua alamat yang bisa diperiksa tampak benar."),
          h("p", { class: "hint" }, "Pemeriksaan ini tidak bisa memastikan kotak suratnya ada. Itu baru diketahui saat email dikirim."),
          error,
          h("div", { class: "actions" }, button("Kembali", start, { class: "quiet" }), h("span", { class: "grow" }),
            rows.length > 0 && [button("Hapus terpilih", remove, { class: "danger-quiet", disabled: !picked.size }), button(`Beri tag "${TAG}"`, mark, { disabled: !picked.size })],
            button("Selesai", () => close(), { class: "primary" })));
      };
      draw();
    }

    async function duplicates() {
      body.replaceChildren(h("p", { role: "status" }, "Mencari kontak ganda…"));
      let groups;
      try { groups = await invoke("duplicates"); } catch (e) { return failed(e); }
      const error = h("p", { class: "bad", role: "alert" });
      const done = h("p", { class: "hint", role: "status" });
      const draw = () => body.replaceChildren(...[
        h("p", {}, groups.length ? `${num(groups.length)} kelompok ditemukan. Periksa tiap kelompok sebelum menggabungkan.` : "Tidak ada kontak ganda yang ditemukan."), done, error,
        groups.length ? h("div", { class: "groups" }, groups.slice(0, 50).map(group)) : nothing("Setiap orang tercatat satu kali."),
        groups.length > 50 && h("p", { class: "hint" }, "Yang ditampilkan 50 kelompok pertama."),
        h("div", { class: "actions" }, button("Kembali", start, { class: "quiet" }), h("span", { class: "grow" }), button("Selesai", () => close(), { class: "primary" })),
      ].filter(Boolean));
      const group = (g, index) => {
        // Kontak dengan data paling lengkap menjadi usulan utama, asal alamatnya tidak bounce.
        const filled = (c) => (c.status === "bounced" ? -100 : 0) + ["name", "company", "title", "phone", "notes"].filter((k) => c[k]).length + c.tags.length + c.lists.length;
        let main = g.contacts.reduce((best, c) => (filled(c) > filled(best) ? c : best)).id;
        const chosen = new Set(g.sure ? g.contacts.map((c) => c.id) : [main]);
        const merge = button("Gabungkan", async () => {
          const kept = g.contacts.find((c) => c.id === main);
          const others = [...chosen].filter((id) => id !== main);
          const stopped = g.contacts.some((c) => chosen.has(c.id) && c.status === "unsubscribed") && kept.status !== "unsubscribed";
          if (!(await confirm("Gabungkan kontak ini?", [`${num(others.length)} kontak digabungkan ke ${kept.email}. Data yang kosong diisi, catatan, tag, dan daftar disatukan. Alamat lainnya dicatat di catatan. Ini tidak bisa dibatalkan.`,
            ...(stopped ? ["Salah satunya sudah berhenti langganan, jadi kontak gabungannya juga tidak dikirimi kampanye."] : [])], "Gabungkan"))) return;
          error.textContent = "";
          try {
            await invoke("merge_contacts", { main, others });
            changed = true;
            groups = await invoke("duplicates");
            draw();
            done.textContent = `Kontak digabungkan ke ${kept.email}.`;
          } catch (e) { error.textContent = String(e); }
        });
        const update = () => { merge.disabled = [...chosen].filter((id) => id !== main).length === 0; };
        const element = h("fieldset", { class: "group" }, h("legend", {}, REASON[g.reason]),
          !g.sure && h("p", { class: "hint" }, "Bisa saja orang yang berbeda. Centang hanya yang benar-benar sama."),
          h("ul", {}, g.contacts.map((c) => {
            const pick = checkbox(`Gabungkan ${c.email}`, chosen.has(c.id), (on) => { if (on || c.id === main) { chosen.add(c.id); pick.checked = true; } else chosen.delete(c.id); update(); });
            const radio = h("input", { type: "radio", name: `utama-${index}`, onchange: () => { main = c.id; chosen.add(c.id); pick.checked = true; update(); } });
            radio.checked = c.id === main;
            return h("li", {}, pick, h("span", { class: "grow who" }, h("strong", {}, c.name || c.email), h("small", {}, [c.name && c.email, c.company, c.phone].filter(Boolean).join(" · "))), h("label", { class: "main-choice" }, radio, "Utama"));
          })), h("div", { class: "actions" }, h("span", { class: "grow" }), merge));
        update();
        return element;
      };
      draw();
    }

    start();
    return body;
  }, { class: "wide" });
  return changed;
}
