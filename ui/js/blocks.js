// Editor blok seret-dan-lepas (KP-12). Di sini hanya data blok; HTML emailnya disusun Rust.
// Seret memakai pointer event, karena seret bawaan HTML ditahan WebView2.
import { attempt, button, h, iconButton, toast } from "./dom.js";
import { icon } from "./icons.js";
import { field, option } from "./parts.js";

const MAILVIEW = "http://mailview.localhost";
const KINDS = {
  heading: ["heading", "Judul", { text: "Judul", align: "left" }],
  text: ["alignLeft", "Teks", { text: "Tulis teks di sini.", align: "left" }],
  image: ["image", "Gambar", { cid: "", alt: "", link: "", width: 100 }],
  button: ["cursor", "Tombol", { text: "Lihat selengkapnya", link: "", align: "center" }],
  columns: ["columns", "Gambar + teks", { cid: "", alt: "", text: "Tulis teks di sini.", right: false }],
  divider: ["minus", "Garis", {}],
  space: ["space", "Jarak", { height: 24 }],
};
// Sama dengan COLORS di blocks.rs.
const COLORS = [["#16653e", "Hijau"], ["#1d4f91", "Biru"], ["#a63232", "Merah"], ["#8a4b08", "Cokelat"], ["#5b3a8c", "Ungu"], ["#141514", "Hitam"]];
const START = { color: "#16653e", blocks: [
  { kind: "heading", text: "Halo {{nama|Bapak/Ibu}}", align: "left" },
  { kind: "text", text: "Tulis isi email di sini.\n\nBuat **tulisan tebal** dengan dua bintang.", align: "left" },
  { kind: "button", text: "Lihat selengkapnya", link: "", align: "left" },
] };

/** Rancangan awal. `text` adalah isi lama yang ikut dipindahkan. */
export const newDesign = (text = "") => JSON.stringify(text.trim() ? { ...START, blocks: [{ kind: "text", text: text.trim(), align: "left" }] } : START);

/** `**tebal**` dan `[teks](alamat)` seperti yang nanti disusun Rust. */
function inline(text) {
  return text.split(/(\*\*[^*]+\*\*|\[[^\]\n]+\]\([^)\s]+\))/).map((part) => {
    if (/^\*\*[^*]+\*\*$/.test(part)) return h("strong", {}, part.slice(2, -2));
    const link = part.match(/^\[([^\]\n]+)\]\([^)\s]+\)$/);
    return link ? h("span", { class: "link-look" }, link[1]) : part;
  });
}

export function createBlocks({ content, images, changed, addImages }) {
  const design = { ...START, ...JSON.parse(content) };
  let blocks = design.blocks.map((b) => ({ ...KINDS[b.kind][2], ...b }));
  let current = 0, lastInput = null;
  const cards = new Map(); // blok -> { element, view }

  const canvas = h("ol", { class: "canvas", "aria-label": "Blok email" });
  const scroller = h("div", { class: "canvas-scroll" }, canvas);
  const marker = h("li", { class: "drop-marker", "aria-hidden": "true" });
  const live = h("p", { class: "sr", role: "status" });

  const picture = (cid, alt) => {
    const image = images.find((i) => i.cid.toLowerCase() === cid?.toLowerCase());
    return image ? h("img", { src: `${MAILVIEW}/draft-image/${image.id}`, alt, draggable: "false" }) : h("span", { class: "no-image" }, icon("image"), "Belum ada gambar");
  };
  const paint = {
    heading: (b) => h("div", { class: "b-heading" }, inline(b.text || "Judul kosong")),
    text: (b) => h("div", { class: "b-text" }, inline(b.text || "Teks kosong")),
    image: (b) => { const box = h("div", { class: "b-image" }, picture(b.cid, b.alt)); box.firstChild.style.width = b.cid ? `${b.width}%` : ""; return box; },
    button: (b) => { const look = h("span", { class: "b-button" }, b.text || "Tombol tanpa teks"); look.style.background = design.color; return look; },
    columns: (b) => h("div", { class: `b-columns${b.right ? " right" : ""}` }, h("div", {}, picture(b.cid, b.alt)), h("div", { class: "b-text" }, inline(b.text || "Teks kosong"))),
    divider: () => h("div", { class: "b-divider" }),
    space: (b) => { const gap = h("div", { class: "b-space" }, `Jarak ${b.height} piksel`); gap.style.height = `${b.height}px`; return gap; },
  };
  const missing = (b) => ((b.kind === "image" || b.kind === "columns") && !b.cid ? "Gambar belum dipilih" : b.kind === "button" && !b.link.trim() ? "Link belum diisi" : "");

  function repaint(b) {
    const { view, warn } = cards.get(b);
    view.replaceChildren(paint[b.kind](b));
    view.style.textAlign = b.align ?? "";
    warn.textContent = missing(b);
  }
  function set(b, values) { Object.assign(b, values); repaint(b); changed(); }

  // ---- isian tiap jenis blok
  function form(b) {
    const text = (name, label, hint, props = {}) => {
      const input = h("input", { value: b[name], autocomplete: "off", maxlength: 500, oninput: () => set(b, { [name]: input.value }), ...props });
      return field(label, input, hint);
    };
    const area = () => { const input = h("textarea", { rows: 5, maxlength: 20000, oninput: () => set(b, { text: input.value }) }); input.value = b.text; return field("Teks", input, "**tebal** untuk huruf tebal, [tulisan](alamat situs) untuk link."); };
    const choose = (name, label, rows, read = (v) => v) => { const input = h("select", { onchange: () => set(b, { [name]: read(input.value) }) }, rows.map(([v, t]) => option(v, t))); input.value = String(b[name]); return field(label, input); };
    const align = () => choose("align", "Perataan", [["left", "Kiri"], ["center", "Tengah"], ["right", "Kanan"]]);
    const image = () => button([icon("image"), b.cid ? "Ganti gambar" : "Pilih gambar"], async (e) => {
      const [added] = await attempt(addImages) ?? [];
      if (!added) return;
      set(b, { cid: added.cid });
      if (blocks[current] === b) draw("form");
    }, { "data-field": "image" });
    const alt = () => text("alt", "Keterangan gambar", "Dibaca jika gambar tidak tampil.");
    return h("div", { class: "block-form", onfocusin: (e) => { if (e.target.matches("input, textarea")) lastInput = e.target; } }, ...({
      heading: () => [text("text", "Judul"), align()],
      text: () => [area(), align()],
      image: () => [image(), h("div", { class: "pair" }, alt(), choose("width", "Lebar", [[100, "Penuh"], [75, "Tiga perempat"], [50, "Setengah"], [25, "Seperempat"]], Number)), text("link", "Link saat diklik", "Boleh kosong.", { spellcheck: "false", placeholder: "https://" })],
      button: () => [h("div", { class: "pair" }, text("text", "Tulisan tombol"), align()), text("link", "Link", null, { spellcheck: "false", placeholder: "https://" })],
      columns: () => [image(), alt(), area(), choose("right", "Letak gambar", [["false", "Kiri"], ["true", "Kanan"]], (v) => v === "true")],
      divider: () => [h("p", { class: "hint" }, "Garis pemisah tidak punya pengaturan.")],
      space: () => [choose("height", "Tinggi", [[16, "Kecil"], [24, "Sedang"], [48, "Besar"], [72, "Sangat besar"]], Number)],
    })[b.kind]());
  }

  // ---- kanvas
  /** `focus`: "form" ke isian pertama, "view" ke bloknya, atau kunci tombol. */
  function draw(focus) {
    cards.clear();
    if (lastInput && !lastInput.isConnected) lastInput = null;
    canvas.replaceChildren(...blocks.map((b, i) => {
      const [, name] = KINDS[b.kind];
      const active = i === current;
      const view = h("div", { class: "block-view" });
      const warn = h("span", { class: "block-warn" });
      const tool = (key, name, label, run, props = {}) => iconButton(name, label, run, { "data-tool": key, ...props });
      const head = h("div", { class: "block-head" }, h("span", { class: "grip", title: "Seret untuk memindahkan" }, icon("grip")), h("span", { class: "grow" }, name), warn,
        tool("up", "up", `Naikkan ${name.toLowerCase()}`, () => move(i, i - 1, "up"), { disabled: i === 0 }), tool("down", "down", `Turunkan ${name.toLowerCase()}`, () => move(i, i + 2, "down"), { disabled: i === blocks.length - 1 }),
        tool("copy", "copy", `Gandakan ${name.toLowerCase()}`, () => add({ ...b }, i + 1)), tool("remove", "trash", `Hapus ${name.toLowerCase()}`, () => remove(i)));
      const element = h("li", { class: `block${active ? " active" : ""}` }, head,
        h("button", { type: "button", class: "block-pick", "aria-expanded": String(active), "aria-label": `${name}, blok ${i + 1} dari ${blocks.length}`, onclick: () => { current = active ? -1 : i; draw("view"); } }, view), active && form(b));
      element.dataset.index = i;
      draggable(head, name, (at) => move(i, at));
      cards.set(b, { element, view, warn });
      repaint(b);
      return element;
    }), ...(blocks.length ? [] : [h("li", { class: "empty" }, "Seret blok dari kiri ke sini, atau klik salah satunya.")]));
    if (!focus) return;
    const card = canvas.children[current] ?? canvas.children[0];
    const at = focus === "form" ? card?.querySelector(".block-form :is(input, textarea, select, button)") : focus === "view" ? card?.querySelector(".block-pick") : card?.querySelector(`[data-tool="${focus}"]:not(:disabled)`);
    (at ?? card?.querySelector(".block-pick"))?.focus({ preventScroll: true });
    card?.scrollIntoView({ block: "nearest" });
  }
  function add(b, at = current >= 0 ? current + 1 : blocks.length) {
    blocks.splice(at, 0, b);
    current = at;
    changed();
    draw("form");
  }
  /** `to` adalah celah tujuan sebelum bloknya diangkat. */
  function move(from, to, focus = "view") {
    const at = to > from ? to - 1 : to;
    if (at === from || at < 0 || at >= blocks.length) return;
    const [b] = blocks.splice(from, 1);
    blocks.splice(at, 0, b);
    current = at;
    changed();
    draw(focus);
    live.textContent = `Dipindahkan ke posisi ${at + 1} dari ${blocks.length}.`;
  }
  function remove(i) {
    const [b] = blocks.splice(i, 1);
    current = Math.min(i, blocks.length - 1);
    changed();
    draw("view");
    toast(`${KINDS[b.kind][1]} dihapus.`, { label: "Urungkan", run: () => { if (canvas.isConnected) add(b, Math.min(i, blocks.length)); } });
  }

  // ---- seret
  function draggable(source, name, drop) {
    source.addEventListener("pointerdown", (down) => {
      if (down.button !== 0 || (source !== down.target.closest("button") && down.target.closest("button"))) return;
      let ghost = null, at = null, frame = 0, last = down;
      const follow = () => {
        frame = 0;
        ghost.style.transform = `translate(${last.clientX + 12}px, ${last.clientY + 12}px)`;
        const area = scroller.getBoundingClientRect();
        const inside = last.clientX >= area.left && last.clientX <= area.right && last.clientY >= area.top - 40 && last.clientY <= area.bottom + 40;
        marker.remove();
        at = null;
        if (!inside) return;
        if (last.clientY < area.top + 36) scroller.scrollTop -= 14; else if (last.clientY > area.bottom - 36) scroller.scrollTop += 14;
        const items = [...canvas.querySelectorAll(".block")];
        at = items.findIndex((e) => { const r = e.getBoundingClientRect(); return last.clientY < r.top + r.height / 2; });
        if (at < 0) at = items.length;
        canvas.insertBefore(marker, items[at] ?? null);
      };
      const moved = (e) => {
        last = e;
        if (!ghost) {
          if (Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < 5) return;
          ghost = h("div", { class: "drag-ghost" }, name);
          document.body.append(ghost);
          document.body.classList.add("dragging");
        }
        e.preventDefault();
        frame ||= requestAnimationFrame(follow);
      };
      const end = (commit) => {
        cancelAnimationFrame(frame);
        if (ghost && commit) follow();
        cancelAnimationFrame(frame);
        for (const [type, run] of listeners) window.removeEventListener(type, run, true);
        marker.remove();
        ghost?.remove();
        document.body.classList.remove("dragging");
        if (!ghost) return;
        // Klik yang menyusul setelah seret bukan klik pengguna.
        const swallow = (e) => { e.stopPropagation(); e.preventDefault(); };
        window.addEventListener("click", swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", swallow, true));
        if (commit && at !== null) drop(at);
      };
      const listeners = [["pointermove", moved], ["pointerup", (e) => { last = e; end(true); }], ["pointercancel", () => end(false)], ["blur", (e) => { if (e.target === window) end(false); }],
        ["keydown", (e) => { if (e.key === "Escape" && ghost) { e.preventDefault(); e.stopPropagation(); end(false); } }]];
      for (const [type, run] of listeners) window.addEventListener(type, run, true);
    });
  }

  const color = h("select", { "aria-label": "Warna tombol dan link", onchange: () => { design.color = color.value; changed(); blocks.forEach(repaint); } }, COLORS.map(([value, name]) => option(value, name)));
  color.value = design.color;
  if (!color.value) color.value = design.color = COLORS[0][0];
  const palette = h("div", { class: "palette", role: "toolbar", "aria-label": "Tambah blok", "aria-orientation": "vertical" }, Object.entries(KINDS).map(([kind, [mark, name, fresh]]) => {
    const element = button([icon(mark), name], () => add({ kind, ...fresh }), { title: `Tambah ${name.toLowerCase()}. Bisa juga diseret ke posisinya.` });
    draggable(element, name, (at) => add({ kind, ...fresh }, at));
    return element;
  }), field("Warna", color));

  draw();
  return {
    element: h("div", { class: "blocks" }, palette, scroller, live),
    ready: Promise.resolve(),
    read: () => JSON.stringify({ color: design.color, blocks }),
    focus: () => canvas.querySelector(".block-pick")?.focus(),
    insert: (text) => {
      if (!lastInput?.isConnected) {
        const b = blocks[current];
        if (typeof b?.text !== "string") return toast("Pilih blok judul atau teks dulu.");
        lastInput = [...canvas.querySelectorAll(".block-form :is(input, textarea)")].find((i) => i.value === b.text);
        lastInput?.setSelectionRange(lastInput.value.length, lastInput.value.length);
      }
      if (!lastInput) return;
      lastInput.setRangeText(text, lastInput.selectionStart, lastInput.selectionEnd, "end");
      lastInput.dispatchEvent(new Event("input"));
      lastInput.focus();
    },
    signature: () => {},
  };
}
