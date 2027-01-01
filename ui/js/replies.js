// Balasan siap pakai (TL-7): potongan tulisan yang disisipkan saat menulis email.
import { attempt, button, confirm, dialog, h, iconButton, invoke } from "./dom.js";
import { createEditor } from "./editor.js";
import { tr } from "./i18n.js";

/** Menampilkan daftar balasan. Hasilnya HTML balasan yang dipilih, atau undefined. */
export async function chooseReply() {
  let list = await attempt(() => invoke("replies"));
  if (!list) return undefined;
  return dialog(tr("Balasan siap pakai"), (close) => {
    const rows = h("ul", { class: "canned" });
    const add = button(tr("Balasan baru"), () => edit(null), { class: "quiet" });
    async function reload() {
      list = await attempt(() => invoke("replies")) ?? list;
      draw();
    }
    async function edit(reply) {
      if (await editReply(reply)) await reload();
    }
    async function remove(reply) {
      if (!(await confirm(tr("Hapus balasan ini?"), tr`“${reply.name}” akan dihapus. Email yang sudah memakainya tidak berubah.`, tr("Hapus"), { danger: true }))) return;
      await attempt(() => invoke("delete_reply", { id: reply.id }));
      await reload();
      (rows.querySelector("button") ?? add).focus();
    }
    function draw() {
      rows.replaceChildren(...list.map((r) => h("li", {},
        button([h("strong", {}, r.name), h("span", {}, r.preview)], () => close(r.html), { class: "use", title: tr`Sisipkan “${r.name}”` }),
        iconButton("edit", tr`Ubah “${r.name}”`, () => edit(r), { class: "quiet" }),
        iconButton("trash", tr`Hapus “${r.name}”`, () => remove(r), { class: "quiet" }))));
      if (!list.length) rows.append(h("li", { class: "empty" }, tr("Belum ada balasan. Simpan tulisan yang sering Anda pakai, misalnya ucapan terima kasih atau info harga, lalu sisipkan dengan sekali klik.")));
    }
    draw();
    return [rows, h("div", { class: "actions" }, add, h("span", { class: "grow" }), button(tr("Tutup"), () => close(), { autofocus: true }))];
  }, { class: "wide" });
}

/** `reply` kosong berarti balasan baru. Mengembalikan true jika disimpan. */
function editReply(reply) {
  return dialog(reply ? tr("Ubah balasan") : tr("Balasan baru"), (close) => {
    let dirty = false, asking = false;
    const changed = () => { dirty = true; };
    const name = h("input", { value: reply?.name ?? "", maxlength: 60, autofocus: true, autocomplete: "off", placeholder: tr("Contoh: Terima kasih"), oninput: changed });
    const editor = createEditor({ html: reply?.html ?? "", images: [], changed });
    const error = h("p", { class: "bad", role: "alert" });
    const cancel = async () => {
      if (asking) return;
      asking = true;
      if (!dirty || await confirm(tr("Buang perubahan?"), tr("Tulisan yang belum disimpan akan hilang."), tr("Buang"), { danger: true })) close(false);
      asking = false;
    };
    const save = async () => {
      error.textContent = "";
      try {
        await editor.ready;
        await invoke("save_reply", { id: reply?.id ?? null, name: name.value, html: editor.read() });
        close(true);
      } catch (e) { error.textContent = String(e); }
    };
    const form = h("form", { class: "reply-form", onsubmit: (e) => { e.preventDefault(); save(); } },
      h("label", { class: "field" }, h("span", {}, tr("Nama")), name), editor.element, error,
      h("div", { class: "actions" }, button(tr("Batal"), cancel), h("button", { type: "submit", class: "primary" }, tr("Simpan"))));
    // Escape tidak boleh membuang tulisan begitu saja. Dari dalam editor, tombolnya diteruskan.
    form.addEventListener("keydown", (e) => {
      if (e.key === "Escape") { e.preventDefault(); cancel(); }
      if (e.key === "Enter" && e.ctrlKey) { e.preventDefault(); save(); }
    });
    queueMicrotask(() => form.closest("dialog").addEventListener("cancel", (e) => { e.preventDefault(); cancel(); }));
    return form;
  }, { class: "wide" });
}
