// Email contoh untuk `node mail-server.mjs --manual`. Kata sandi semua akun: sandi-uji
const PNG = "iVBORw0KGgoAAAANSUhEUgAAAAoAAAAKCAYAAACNMs+9AAAAFUlEQVR42mNkYPhfz0AEYBxVSF+FABJADveWkH6oAAAAAElFTkSuQmCC";
const crlf = (s) => s.replace(/\r?\n/g, "\r\n");
const ago = (minutes) => new Date(Date.now() - minutes * 60e3);

export default async function seed({ account, append, bulk, createFolder, oauth }) {
  const put = (email, minutes, from, subject, id, extra, body, more = {}) =>
    append({ email, date: ago(minutes), ...more, raw: Buffer.from(crlf(
      `From: ${from}\nTo: ${email}\nSubject: ${subject}\nMessage-ID: <${id}@contoh.id>\nDate: ${ago(minutes).toUTCString()}\nMIME-Version: 1.0\n${extra}\n${body}\n`)).toString("binary") });
  const text = "Content-Type: text/plain; charset=utf-8\n";

  await account({ email: "sales@hotelcontoh.id", kind: "modern" });
  await account({ email: "budi@contoh.id", kind: "sederhana" });
  const sales = "sales@hotelcontoh.id", budi = "budi@contoh.id";
  oauth({ email: sales });
  bulk({ email: sales, count: 150 });
  for (const path of ["Klien/Bandung", "Tamu &- Rapat"]) createFolder({ email: sales, path });
  createFolder({ email: budi, path: "INBOX.Langganan" });

  put(sales, 200, "Rina Kartika <rina@klien.id>", "Penawaran kamar rombongan", "rombongan-1", text,
    "Selamat pagi,\n\nKami butuh 20 kamar untuk 12-14 Februari. Berapa harganya?\n\nRina");
  put(sales, 60, "Rina Kartika <rina@klien.id>", "Re: Penawaran kamar rombongan", "rombongan-2",
    `In-Reply-To: <rombongan-1@contoh.id>\nReferences: <rombongan-1@contoh.id>\nCc: Dewi <dewi@klien.id>\n${text}`,
    "Tambahan: mohon sekalian ruang rapat untuk 40 orang. Contoh susunannya ada di https://klien.id/denah?ruang=2&lantai=3.\n\nTerima kasih");
  put(sales, 5000, "Hendra <hendra@bandung.id>", "Kontrak kamar 2027", "kontrak", text, "Kontraknya sudah kami tanda tangani.", { path: "Klien/Bandung" });
  put(budi, 45, "Toko Uji <promo@toko.id>", "Promo akhir tahun", "promo",
    "Content-Type: multipart/mixed; boundary=luar\n",
    `--luar\nContent-Type: multipart/related; boundary=dalam\n\n--dalam\nContent-Type: text/html; charset=utf-8\n
<style>h1{color:red}</style><script>document.title="JAHAT";parent.postMessage("JAHAT","*");fetch("http://127.0.0.1:9/")</script>
<table width="600" style="background-color:#f3f3f3"><tr><td style="padding:20px"><h1>Diskon 30%</h1><img src="cid:logo@toko" width="40" height="40" alt="Logo" onload="document.title='JAHAT'">
<p>Berlaku sampai 31 Desember. <a href="https://toko.id/promo?a=1&amp;b=2">Lihat promo</a> atau <a href="mailto:cs@toko.id">tulis ke kami</a>.</p>
<a href="javascript:parent.document.title='JAHAT'">klik</a><img src="https://pelacak.example/buka.gif" onerror="document.title='JAHAT'" alt="Banner"><form action="https://jahat.example"><input name="sandi"><button>Masuk</button></form><iframe src="https://jahat.example"></iframe></td></tr></table>
--dalam\nContent-Type: image/png\nContent-ID: <logo@toko>\nContent-Transfer-Encoding: base64\n\n${PNG}\n--dalam--
--luar\nContent-Type: application/pdf; name="Brosur.pdf"\nContent-Disposition: attachment; filename="Brosur.pdf"\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQgdWpp
--luar\nContent-Type: application/octet-stream; name="tagihan.pdf.exe"\nContent-Disposition: attachment; filename="tagihan.pdf.exe"\nContent-Transfer-Encoding: base64\n\nTVqQAA==\n--luar--`);
  put(budi, 30, "Bank Uji <info@bank.id>", "Laporan bulanan", "laporan", text, "Laporan Anda sudah siap.");
  put(budi, 900, "Spammer <x@spam.id>", "Anda menang undian", "spam-1", text, "Klik di sini", { path: "INBOX.Junk" });
}
