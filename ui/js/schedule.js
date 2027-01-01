// Memilih waktu kirim untuk email biasa (TL-10).
import { button, dialog, h } from "./dom.js";
import { tr } from "./i18n.js";
import { icon } from "./icons.js";
import { dateTime, field } from "./parts.js";

const seconds = (date) => Math.floor(date.getTime() / 1000);
const local = (date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString();

function morning(days) {
  const date = new Date();
  date.setDate(date.getDate() + days);
  date.setHours(8, 30, 0, 0);
  return date;
}

function choices() {
  const monday = (8 - new Date().getDay()) % 7 || 7;
  return [
    [tr("1 jam lagi"), new Date(Date.now() + 3600000)],
    [tr("Besok pagi"), morning(1)],
    // Jika besok hari Senin, pilihannya sama dengan "Besok pagi".
    monday > 1 && [tr("Senin pagi"), morning(monday)],
  ].filter(Boolean);
}

/** Hasilnya waktu dalam detik, atau undefined jika dibatalkan. */
export const chooseTime = () => dialog(tr("Jadwalkan kirim"), (close) => {
  const start = morning(1);
  const date = h("input", { type: "date", required: true, value: local(start).slice(0, 10), min: local(new Date()).slice(0, 10) });
  const time = h("input", { type: "time", required: true, value: local(start).slice(11, 16) });
  const error = h("p", { class: "bad", role: "alert" });
  const submit = (event) => {
    event.preventDefault();
    const at = new Date(`${date.value}T${time.value}`);
    if (!(at.getTime() > Date.now())) { error.textContent = tr("Waktu yang dipilih sudah lewat."); return; }
    close(seconds(at));
  };
  return h("form", { class: "account", onsubmit: submit },
    h("ul", { class: "targets times" }, choices().map(([label, at], i) => h("li", {},
      button([icon("clock"), h("span", { class: "grow" }, label), h("small", {}, dateTime(seconds(at)))], () => close(seconds(at)), { autofocus: i === 0 })))),
    h("div", { class: "pair" }, field(tr("Tanggal"), date), field(tr("Jam"), time, tr("Waktu komputer ini."))),
    h("p", { class: "hint" }, tr("Aplikasi harus terbuka pada waktu itu, boleh di tray. Jika tertutup atau laptop tidur, email dikirim saat aplikasi berjalan lagi.")),
    error,
    h("div", { class: "actions" }, h("span", { class: "grow" }), button(tr("Batal"), () => close()), h("button", { type: "submit", class: "primary" }, tr("Jadwalkan"))));
});
