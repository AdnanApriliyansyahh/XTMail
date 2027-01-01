// Editor email berformat (TL-8). Isinya berada di iframe `sandbox` tanpa izin script dan
// dikendalikan dari sini, jadi HTML dari email orang lain tidak pernah bisa berjalan.
// HTML yang masuk selalu sudah dibersihkan di Rust.
import { attempt, button, dialog, h, invoke } from "./dom.js";
import { icon } from "./icons.js";

const MAILVIEW = "http://mailview.localhost";
// Ukuran 2 sama dengan ukuran bawaan surat (13px).
const SIZES = [["1", "Kecil"], ["2", "Biasa"], ["4", "Besar"], ["6", "Judul"]];

export function createEditor({ html, images, changed, addImages, pasteImage }) {
  const frame = h("iframe", { class: "paper", sandbox: "allow-same-origin", title: "Isi email", src: "/editor.html" });
  const doc = () => frame.contentDocument;
  // Dokumen lepas: gambar di dalamnya tidak dimuat dan tidak ada yang berjalan. Pengurainya
  // milik iframe, karena CSP halaman ini membuang style di dalam HTML.
  const inert = (source = "") => new frame.contentWindow.DOMParser().parseFromString(source, "text/html");

  function prepare(source) {
    const { body } = inert(source);
    for (const img of body.querySelectorAll("img")) {
      const src = img.getAttribute("src") ?? "";
      if (src.startsWith("cid:")) {
        img.dataset.cid = src.slice(4);
        const image = images.find((i) => i.cid.toLowerCase() === src.slice(4).toLowerCase());
        if (image) img.setAttribute("src", `${MAILVIEW}/draft-image/${image.id}`); else img.removeAttribute("src");
      } else if (src) {
        img.dataset.remote = src;
        img.title = "Gambar dari internet. Lihat di Pratinjau.";
        img.removeAttribute("src");
      } else img.remove();
    }
    return body;
  }
  function read() {
    const { body } = inert();
    for (const node of doc().body.childNodes) body.append(body.ownerDocument.importNode(node, true));
    for (const img of body.querySelectorAll("img")) {
      if (img.dataset.cid) img.setAttribute("src", `cid:${img.dataset.cid}`);
      else if (img.dataset.remote) { img.setAttribute("src", img.dataset.remote); img.removeAttribute("title"); }
      delete img.dataset.cid;
      delete img.dataset.remote;
    }
    return body.getHTML();
  }
  const focus = () => { frame.focus(); doc().body.focus(); };
  function run(command, value = null) {
    focus();
    // Tag lama seperti <b> dan <u> dipahami semua aplikasi email. CSS hanya untuk warna dan perataan.
    doc().execCommand("styleWithCSS", false, /^(foreColor|justify)/.test(command));
    doc().execCommand(command, false, value);
    doc().execCommand("styleWithCSS", false, false);
    changed();
    reflect();
  }
  const insert = (source) => run("insertHTML", prepare(source).getHTML());

  async function link() {
    const selection = doc().getSelection();
    const range = selection.rangeCount ? selection.getRangeAt(0).cloneRange() : null;
    const inside = selection.anchorNode?.parentElement?.closest("a")?.getAttribute("href");
    const url = await dialog("Sisipkan link", (close) => {
      const input = h("input", { value: inside ?? "", class: "mono", placeholder: "https://contoh.com", autofocus: true, spellcheck: "false", autocomplete: "off" });
      const error = h("p", { class: "bad", role: "alert" });
      const save = () => {
        const text = input.value.trim();
        const full = /^(https?|mailto|tel):/i.test(text) ? text : /^[^\s@/]+@[^\s@/]+$/.test(text) ? `mailto:${text}` : `https://${text}`;
        if (!text || !URL.canParse(full) || (/^[a-z][a-z0-9+.-]*:(?!\d)/i.test(text) && full !== text)) { error.textContent = "Alamat link tidak valid."; return; }
        close(full);
      };
      return h("form", { class: "account", onsubmit: (e) => { e.preventDefault(); save(); } },
        h("label", { class: "field" }, h("span", {}, "Alamat"), input), error,
        h("div", { class: "actions" }, inside && button("Hapus link", () => close("")), h("span", { class: "grow" }),
          button("Batal", () => close(null)), h("button", { type: "submit", class: "primary" }, "Sisipkan")));
    });
    if (url === null || url === undefined) return focus();
    focus();
    if (range) { selection.removeAllRanges(); selection.addRange(range); }
    if (!url) return run("unlink");
    if (selection.isCollapsed && !inside) {
      const a = inert().createElement("a");
      a.href = url;
      a.textContent = url.replace(/^(mailto|tel):/i, "");
      return run("insertHTML", `${a.outerHTML}&nbsp;`);
    }
    run("createLink", url);
  }

  const images_ = async (load) => {
    const list = await attempt(load);
    if (!doc()) return; // jendela tulis sudah ditutup
    if (!list?.length) return focus();
    insert(list.map((i) => `<img src="cid:${i.cid}" alt="" style="max-width:100%">`).join("<br>"));
  };

  const toggles = new Map();
  const plain = (image, name, task, props = {}) => button(icon(image), task, { title: name, "aria-label": name, ...props });
  const tool = (image, name, command, props) => {
    const element = plain(image, name, () => run(command), props);
    if (props?.["aria-pressed"]) toggles.set(command, element);
    return element;
  };
  const state = { "aria-pressed": "false" };
  const size = h("select", { "aria-label": "Ukuran tulisan", title: "Ukuran tulisan", onchange: () => run("fontSize", size.value) }, SIZES.map(([value, text]) => h("option", { value }, text)));
  size.value = "2";
  const color = h("input", { type: "color", "aria-label": "Warna tulisan", title: "Warna tulisan", onchange: () => run("foreColor", color.value) });
  const gap = () => h("span", { class: "gap", "aria-hidden": "true" });
  const toolbar = h("div", { class: "tools", role: "toolbar", "aria-label": "Format tulisan" },
    size, color,
    tool("bold", "Tebal (Ctrl+B)", "bold", state),
    tool("italic", "Miring (Ctrl+I)", "italic", state),
    tool("underline", "Garis bawah (Ctrl+U)", "underline", state),
    tool("strike", "Coret", "strikeThrough", state), gap(),
    tool("bullets", "Daftar berpoin", "insertUnorderedList", state),
    tool("numbers", "Daftar bernomor", "insertOrderedList", state),
    plain("quote", "Kutipan", () => (doc().getSelection().anchorNode?.parentElement?.closest("blockquote") ? run("outdent") : run("formatBlock", "blockquote"))), gap(),
    tool("alignLeft", "Rata kiri", "justifyLeft", state),
    tool("alignCenter", "Rata tengah", "justifyCenter", state),
    tool("alignRight", "Rata kanan", "justifyRight", state), gap(),
    plain("link", "Sisipkan link (Ctrl+K)", link),
    addImages && plain("image", "Sisipkan gambar", () => images_(addImages)),
    tool("clearFormat", "Hapus format", "removeFormat"));
  // Satu perhentian Tab untuk seluruh bilah, lalu panah untuk berpindah.
  const items = [...toolbar.querySelectorAll("button, select, input")];
  const stop = (at) => items.forEach((item, i) => { item.tabIndex = i === at ? 0 : -1; });
  stop(0);
  toolbar.addEventListener("focusin", (e) => stop(items.indexOf(e.target)));
  toolbar.addEventListener("keydown", (e) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    items[(items.indexOf(e.target) + step + items.length) % items.length].focus();
  });

  function reflect() {
    for (const [command, element] of toggles) element.setAttribute("aria-pressed", String(doc().queryCommandState(command)));
    const now = doc().queryCommandValue("fontSize");
    size.value = SIZES.some(([value]) => value === now) ? now : "2";
  }

  async function onPaste(event) {
    const data = event.clipboardData;
    const source = data.getData("text/html");
    const files = [...data.files].filter((f) => f.type.startsWith("image/"));
    if (source) {
      event.preventDefault();
      const clean = await attempt(() => invoke("convert_body", { content: source, from: "code", to: "rich" }));
      if (clean && doc()) insert(clean.content);
    } else if (files.length) {
      event.preventDefault();
      if (pasteImage) images_(() => Promise.all(files.map(pasteImage)));
    }
  }

  const ready = new Promise((resolve) => frame.addEventListener("load", () => {
    const d = doc();
    d.body.contentEditable = "true";
    d.body.setAttribute("aria-label", "Isi email");
    d.body.setAttribute("role", "textbox");
    d.body.setAttribute("aria-multiline", "true");
    d.body.append(...[...prepare(html).childNodes].map((n) => d.adoptNode(n)));
    d.execCommand("defaultParagraphSeparator", false, "div");
    d.addEventListener("input", changed);
    d.addEventListener("selectionchange", reflect);
    d.addEventListener("paste", onPaste);
    d.addEventListener("drop", (e) => { if (e.dataTransfer.types.includes("Files")) e.preventDefault(); });
    d.addEventListener("keydown", (e) => {
      const ctrl = e.ctrlKey && !e.altKey;
      if (ctrl && e.key.toLowerCase() === "k") { e.preventDefault(); return link(); }
      // Pintasan aplikasi tidak terdengar dari dalam iframe, jadi diteruskan.
      if (["Escape", "F5"].includes(e.key) || (ctrl && ["Enter", ",", "r"].includes(e.key))) {
        e.preventDefault();
        if (e.key !== "r") frame.dispatchEvent(new KeyboardEvent("keydown", { key: e.key, ctrlKey: e.ctrlKey, bubbles: true, cancelable: true }));
      }
    });
    resolve();
  }, { once: true }));

  /** Mengganti tanda tangan lama, selama belum diubah pengguna. */
  function signature(before, after) {
    const d = doc();
    const lines = (text) => `-- \n${text}`.split("\n").flatMap((line, i) => (i ? [d.createElement("br"), line] : [line]));
    const old = [...d.querySelectorAll("div.tanda-tangan")].find((e) => !e.closest("blockquote"));
    const plain = (text) => text.replace(/\s+/g, " ").trim();
    if (old) {
      if (plain(old.innerText) !== plain(`-- ${before}`)) return;
      if (after) old.replaceChildren(...lines(after)); else old.remove();
    } else if (!before && after && !d.body.innerText.trim() && !d.querySelector("img")) {
      const box = d.createElement("div");
      box.className = "tanda-tangan";
      box.append(...lines(after));
      d.body.replaceChildren(d.createElement("br"), d.createElement("br"), box);
    }
  }

  return { element: h("div", { class: "editor" }, toolbar, frame), ready, read, focus, signature, insert: (text) => run("insertText", text), insertHtml: insert };
}
