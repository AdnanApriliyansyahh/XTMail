// Bilah atas: judul layar, pencarian, dan tombol tindakannya.
import { $, attempt, invoke } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";

const HEADS = {
  mail: ["mail", "XTMail"], contacts: ["users", tr("Kontak")], campaigns: ["megaphone", tr("Kampanye")],
  reports: ["chart", tr("Laporan")], settings: ["settings", tr("Pengaturan")],
};

/** Mengosongkan bilah atas untuk layar `view`. Layarnya lalu mengisi sendiri lewat `setHead`. */
export function startHead(view) {
  const [glyph, title] = HEADS[view];
  const mail = view === "mail";
  $("head-icon").replaceChildren(icon(glyph));
  $("head-title").textContent = title;
  $("account-button").hidden = $("new").hidden = $("search").hidden = !mail;
  setNote("");
  setHead();
}

export function setHead({ search = null, actions = [] } = {}) {
  $("head-search").hidden = !search;
  $("head-search").replaceChildren(...(search ? [search] : []));
  $("head-actions").replaceChildren(...actions);
}

export function setNote(text) {
  $("head-note").textContent = text;
  $("head-note").hidden = !text;
}

// ---------------------------------------------------------------- tema

const dark = matchMedia("(prefers-color-scheme: dark)");

function drawTheme() {
  $("theme").replaceChildren(icon(dark.matches ? "sun" : "moon"), dark.matches ? tr("Terang") : tr("Gelap"));
}

/** Menukar terang dan gelap. Hasilnya tema yang tersimpan, atau undefined jika gagal. */
export const switchTheme = () => attempt(async () => {
  const { autostart, version, ...settings } = await invoke("settings");
  const theme = dark.matches ? "light" : "dark";
  await invoke("save_settings", { settings: { ...settings, theme } });
  return theme;
});

dark.addEventListener("change", drawTheme);
drawTheme();
