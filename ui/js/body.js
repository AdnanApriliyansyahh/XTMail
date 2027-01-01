// Isi email yang bisa ditulis berformat, sebagai kode HTML, atau teks biasa. Dipakai jendela
// tulis dan kampanye.
import { createBlocks, newDesign } from "./blocks.js";
import { createEditor } from "./editor.js";
import { attempt, button, confirm, dialog, h, invoke, MAILVIEW } from "./dom.js";
import { LOCALE, tr } from "./i18n.js";

const BLOCKS = ["blocks", tr("Blok seret-dan-lepas")];
const FORMATS = [["rich", tr("Berformat")], ["code", tr("Kode HTML")], ["text", tr("Teks biasa")]];

/**
 * `images` adalah gambar sisipan draf `id`. `changed` dipanggil pada setiap ketikan dan
 * `preview` oleh tombol Pratinjau. `load` harus dipanggil sekali sebelum isinya dibaca.
 * `withBlocks` menambahkan editor blok, hanya untuk kampanye.
 */
export function createBody({ id, images, changed, preview, withBlocks = false }) {
  let body = null, format = "rich", closed = false;

  /** Gambar baru dicatat di `images`, agar tetap dikenal setelah ganti format. */
  async function pickImages() {
    const added = await invoke("insert_images", { draft: id });
    images.push(...added);
    return added;
  }

  /** Teks biasa dan kode HTML memakai kotak ketik; format lain memakai editor. */
  function make(kind, content) {
    if (kind === "rich") {
      return createEditor({
        html: content, images, changed, addImages: pickImages,
        pasteImage: async (file) => {
          const image = await invoke("paste_image", new Uint8Array(await file.arrayBuffer()), { headers: { draft: String(id) } });
          images.push(image);
          return image;
        },
      });
    }
    if (kind === "blocks") return createBlocks({ content, images, changed, addImages: pickImages });
    const code = kind === "code";
    const box = h("textarea", { "aria-label": code ? tr("Kode HTML") : tr("Isi email"), oninput: changed, class: code ? "mono" : null, spellcheck: code ? "false" : null, placeholder: code ? tr("Tulis atau tempel kode HTML di sini") : null });
    box.value = content;
    return {
      element: box, ready: Promise.resolve(), read: () => box.value,
      focus: () => { box.focus(); box.setSelectionRange(0, 0); box.scrollTop = 0; }, // di atas tanda tangan dan kutipan
      insert: (text) => { box.setRangeText(text, box.selectionStart, box.selectionEnd, "end"); box.focus(); changed(); },
      signature: (before, after) => {
        if (code) return;
        const [old, next] = [before, after].map((s) => (s ? `\n\n-- \n${s}` : ""));
        if (old && box.value.includes(old)) box.value = box.value.replace(old, () => next);
        else if (!old && !box.value.trim()) box.value = next;
      },
    };
  }

  async function load(kind, content) {
    const next = make(kind, content);
    // Isi lama tetap terbaca oleh penyimpanan otomatis sampai penggantinya siap.
    holder.replaceChildren(...(body ? [body.element] : []), next.element);
    await next.ready;
    if (closed) return;
    body?.element.remove();
    body = next;
    format = kind;
    select.value = kind;
    imageButton.hidden = kind !== "code";
    previewButton.hidden = kind === "text" && !preview.text;
  }

  async function convert(content, from, to) {
    if (to === "blocks") {
      const plain = from === "text" ? { content, removed: [] } : await invoke("convert_body", { content, from, to: "text" });
      return { ...plain, content: newDesign(plain.content) };
    }
    if (from === "blocks") return invoke("convert_body", { content: await invoke("render_blocks", { blocks: content }), from: "code", to });
    return invoke("convert_body", { content, from, to });
  }

  async function switchFormat() {
    const from = format, to = select.value, before = body;
    const content = body.read();
    const converted = await attempt(() => convert(content, from, to));
    let question = null;
    if (from === "blocks") question = tr("Susunan blok hilang dan tidak bisa dikembalikan. Isinya tetap ada dalam format baru.");
    else if (to === "blocks" && content.trim()) question = tr("Isi sekarang dipindahkan sebagai teks biasa ke satu blok. Gambar, warna, dan format lain hilang.");
    else if (to === "text" && /<(?!\/?(br|div|p)\b)|style=/i.test(content)) question = tr("Tulisan tebal, warna, link, gambar, dan format lain akan hilang.");
    if (to === "rich" && from === "code" && (converted?.removed.length || /<style/i.test(content))) question = tr("Blok <style> dan bagian yang tidak didukung editor akan dibuang, jadi tampilan templat bisa berubah. Pakai Pratinjau jika hanya ingin melihat hasilnya.");
    const same = () => !closed && body === before;
    const ok = converted && same() && (!question || await confirm(tr("Ganti format?"), question, tr("Ganti format"), { danger: true }));
    if (!ok || !same()) { select.value = format; return; }
    await load(to, converted.content);
    if (closed) return;
    changed();
    body.focus();
  }

  async function insertImageCode() {
    const list = await attempt(pickImages);
    if (list?.length && !closed) body.insert(list.map((i) => `<img src="cid:${i.cid}" alt="" style="max-width:100%">`).join("\n"));
  }

  const holder = h("div", { class: "holder" });
  const select = h("select", { "aria-label": tr("Format isi email"), title: tr("Format isi email"), onchange: switchFormat }, (withBlocks ? [BLOCKS, ...FORMATS] : FORMATS).map(([value, text]) => h("option", { value }, text)));
  const imageButton = button(tr("Sisipkan gambar"), insertImageCode);
  const previewButton = button(tr("Pratinjau"), preview.run);
  return {
    holder, select, imageButton, previewButton, load,
    get ready() { return body !== null; },
    /** Bagian draf yang berasal dari isi email. */
    read: () => {
      const content = body.read();
      if (format === "blocks") return { format: "code", body: "", html: "", blocks: content };
      return format === "text" ? { format, body: content, html: "", blocks: "" } : { format, body: "", html: content, blocks: "" };
    },
    focus: () => body?.focus(),
    insert: (text) => body?.insert(text),
    /** `html` sudah bersih. Mengikuti format isi email yang sedang dipakai. */
    insertHtml: async (html) => {
      const before = body;
      if (format === "rich") return before.insertHtml(html);
      const converted = await attempt(() => invoke("convert_body", { content: html, from: "code", to: format }));
      if (converted && !closed && body === before) before.insert(converted.content);
    },
    signature: (before, after) => body?.signature(before, after),
    close: () => { closed = true; },
  };
}

const list = new Intl.ListFormat(LOCALE);
/** `draft` adalah draf yang diperiksa, `path` alamat pratinjaunya, `intro` keterangan di atasnya. */
export async function showPreview(draft, path, intro = null) {
  const check = await attempt(() => invoke("check_draft", { id: draft }));
  if (!check) return;
  const [kind, id] = path;
  await dialog(tr("Pratinjau"), (close) => {
    const frame = h("iframe", { sandbox: "allow-popups", title: tr("Pratinjau email"), src: `${MAILVIEW}/${kind}/${id}` });
    const images = h("div", { class: "banner" }, h("p", {}, tr("Gambar dari internet belum ditampilkan di pratinjau ini.")),
      button(tr("Tampilkan gambar"), () => { frame.src = `${MAILVIEW}/${kind}-remote/${id}`; images.remove(); }));
    return [
      intro,
      check.removed.length > 0 && h("p", { class: "warning" }, tr`Tidak ikut dikirim karena tidak didukung aplikasi email: ${list.format(check.removed)}.`),
      check.remote && images,
      frame,
      h("div", { class: "actions" }, button(tr("Tutup"), () => close(), { class: "primary", autofocus: true })),
    ].filter(Boolean);
  }, { class: "wide preview" });
}
