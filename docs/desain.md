# XTMail — Design System & UI Specification (`desain.md`)

> Spesifikasi desain UI untuk **XTMail**, aplikasi desktop Windows *email client* dengan *email marketing* bawaan. Dokumen ini dirancang agar AI agent / developer dapat mengimplementasikan tampilan yang konsisten, modern, tenang, dan siap produksi di seluruh layar aplikasi.

---

## 1. Identitas & Prinsip Desain

- **Nama Produk**: XTMail
- **Platform Target**: Desktop Windows 11 (referensi viewport utama `1440 × 900`, minimum `1280 × 720`)
- **Bahasa UI**: 100% Bahasa Indonesia formal-ringkas
- **Karakter Visual**: *Calm, dense, flagship productivity* — bersih, berlapis halus, kontras tinggi di navigasi utama, tanpa dekorasi berlebih.
- **Aturan Visual Wajib**:
  - Gunakan **satu warna aksen utama** (Emerald Forest Green) untuk aksi primer, status aktif, dan indikator terpilih.
  - Gunakan **permukaan berlapis** (*floating panels* putih di atas kanvas *warm pearl*) dengan *border* 1px tipis dan bayangan sangat halus.
  - **Dilarang**: warna ungu/violet, *glassmorphism*, *gradient* mencolok, *card* terlalu besar/kosong, ilustrasi dekoratif, atau *placeholder* `lorem ipsum`.

---

## 2. Design Tokens

Gunakan token berikut secara konsisten (CSS Variables / theme config):

### 2.1 Warna (Color Palette)

```css
:root {
  /* Navigation Rail (Dark Deep Pine) */
  --rail-bg: #13261F;
  --rail-text: rgba(255, 255, 255, 0.72);
  --rail-text-active: #FFFFFF;
  --rail-active-bg: #16653E;
  --rail-hover-bg: rgba(255, 255, 255, 0.08);
  --rail-divider: rgba(255, 255, 255, 0.10);

  /* Surfaces */
  --canvas-bg: #F3F2EE;          /* Warm Pearl Canvas */
  --surface-panel: #FFFFFF;      /* Floating Panel / Card */
  --surface-subtle: #F8F7F4;     /* Input hover, sub-header, muted chip */
  --surface-selected: #EAF4EE;   /* Soft Mint active row / selected item */
  --border-subtle: #E5E3DC;      /* 1px thin structural divider */
  --border-strong: #D2CFC6;      /* Input border / focus idle */

  /* Typography */
  --text-primary: #141514;       /* Near-black */
  --text-secondary: #666862;     /* Warm slate gray */
  --text-muted: #8C8E87;         /* Timestamp, hint, disabled */

  /* Brand Accent (Primary Only) */
  --accent-primary: #16653E;     /* Deep Emerald Green */
  --accent-hover: #115232;
  --accent-soft: #EAF4EE;        /* Soft Mint tint */
  --accent-border: #A7D3BB;

  /* Semantic Status (Muted & Professional) */
  --status-success-bg: #EAF4EE;
  --status-success-text: #16653E;
  --status-warning-bg: #FDF4E3;
  --status-warning-text: #9A6300;
  --status-warning-border: #F2D7A4;
  --status-danger-bg: #FBECEC;
  --status-danger-text: #A63232;
  --status-danger-border: #E8C0C0;
  --status-neutral-bg: #EFEDE8;
  --status-neutral-text: #5C5E58;

  /* Multi-Account Indicator Dots */
  --account-reservasi: #2B6CB0;  /* Blue */
  --account-sales: #D69E2E;      /* Amber */
  --account-event: #1D8A8A;      /* Teal */

  /* Elevation & Radius */
  --radius-panel: 10px;
  --radius-control: 8px;
  --radius-badge: 9999px;
  --shadow-panel: 0 1px 2px rgba(20, 21, 20, 0.04), 0 4px 12px rgba(20, 21, 20, 0.03);
}
```

### 2.2 Tipografi

- **Font Family**: `"Inter", "Segoe UI", system-ui, sans-serif`
- **Angka Tabular**: Aktifkan `font-variant-numeric: tabular-nums;` pada seluruh angka hitungan, port, tanggal, persentase, dan metrik tabel.
- **Skala Ukuran**:
  - Page Title: `20px`, SemiBold (`600`), line-height `1.3`
  - Panel / Section Title: `15px`, SemiBold (`600`), line-height `1.35`
  - Body / Email / Table Cell: `13px`–`14px`, Regular (`400`), line-height `1.45`
  - Label Form / Table Header: `12px`, Medium (`500`)–SemiBold (`600`), uppercase opsional untuk *sidebar group* (`letter-spacing: 0.04em`)
  - Rail Label / Micro Badge: `11px`, Medium (`500`)
  - KPI Big Number: `24px`, Bold (`700`), tabular-nums

---

## 3. Arsitektur Layout Bersama (App Shell)

Semua 5 layar wajib berbagi *shell* yang sama:

```
+-------------------------------------------------------------------+
| Top Titlebar (44px) · Logo "XTMail" · Global Search · HN · WinCtrl|
+------+------------------------------------------------------------+
| Rail | Main Canvas (--canvas-bg: #F3F2EE, padding: 12px-16px)     |
| 64px |                                                            |
| Dark |  [ Floating White Panels (gap: 12px, radius: 10px) ]       |
| Pine |                                                            |
|      |                                                            |
+------+------------------------------------------------------------+
```

### 3.1 Top Titlebar (`44px`)
- Kiri: Logo mark `XTMail` (ikon amplop/pesawat kertas emerald + teks bold) dan *breadcrumb* kontekstual opsional.
- Tengah (khusus Inbox / global): Pill pencarian cepat `"Cari email, kontak, atau kampanye..."` dengan pintasan `Ctrl+K`.
- Kanan: Avatar inisial akun aktif (`HN`), ikon notifikasi/bantuan opsional, dan kontrol jendela Windows (minimize, maximize, close).

### 3.2 Far-Left Navigation Rail (`64px`, `#13261F`)
5 item vertikal wajib pada **setiap** layar dengan ikon outline + label kecil `11px`:
1. **Email** (ikon amplop) → Layar 1: Semua Inbox
2. **Kontak** (ikon orang) → Layar 3: Kontak
3. **Kampanye** (ikon megafon) → Layar 4 & 5: Kampanye
4. **Laporan** (ikon grafik batang)
5. **Pengaturan** (ikon roda gigi) → diletakkan di bagian bawah rail → Layar 2: Tambah Akun

State item aktif: latar `#16653E` (rounded `8px`), ikon & teks putih penuh (`#FFFFFF`).

---

## 4. Spesifikasi Per Layar

### Layar 1 — Semua Inbox (`Email`)
**Layout**: 3 floating panel sejajar (`sidebar 220px` | `message list 340px` | `reading pane flex-1`).

1. **Left Sidebar Panel**:
   - Tombol primer penuh atas: `+ Tulis Email` (`--accent-primary`)
   - Item aktif: `Semua Inbox` + badge jumlah belum dibaca (`18`)
   - Grup `AKUN EMAIL` (3 akun dengan *color dot* + *unread count*):
     - `reservasi@hotelnirmala.id` (dot biru, `12`)
     - `sales@hotelnirmala.id` (dot amber, `4`)
     - `event@hotelnirmala.id` (dot teal, `2`)
   - Grup `FOLDER`: `Terkirim`, `Draf`, `Arsip`, `Sampah`, `Spam`
2. **Message List Panel**:
   - Header: `Semua Inbox` + badge count `18`
   - Segmented pill filter tabs: `Semua` (aktif), `Belum dibaca`, `Berlampiran`
   - Baris/kartu pesan padat dengan:
     - Avatar inisial bulat warna hangat (`BS`, `RW`, `AP`, `TN`, `DL`)
     - Nama pengirim, waktu (`10.42`, `Kemarin`, `25 Des`)
     - Subjek (1 baris), cuplikan pesan (1 baris *ellipsis*)
     - *Account color dot* kecil di pojok kanan bawah baris
     - State terpilih: latar `--surface-selected` (`#EAF4EE`) + aksen garis vertikal kiri `3px` `--accent-primary`.
3. **Reading Pane Panel**:
   - Toolbar atas: ikon cepat (Bintang, Arsip, Sampah, Balas, Teruskan, Lainnya)
   - Header email: Judul subjek (`18px`–`20px`), avatar inisial pengirim, nama + email pengirim (`Budi Santoso <b.santoso@sinarjaya.co.id>`), `Kepada: sales@hotelnirmala.id`, tanggal (`27 Des 2026, 10.42`)
   - Isi email: tipografi `14px`, nyaman dibaca, spasi paragraf lega, mendukung *bullet list*
   - Kartu lampiran: `Brief_Meeting_PT_SinarJaya.pdf · 420 KB` dengan tombol ikon unduh & pratinjau
   - Action bar bawah: tombol primer `Balas` (emerald), outlined `Balas Semua`, outlined `Teruskan`.

---

### Layar 2 — Tambah Akun (`Pengaturan / Tambah Akun`)
**Layout**: Konten terpusat (`max-width: 820px`) di atas canvas `--canvas-bg`.

1. **Header**: Breadcrumb `Pengaturan > Tambah Akun`, judul `Hubungkan Akun Email`, subjudul singkat 1 baris.
2. **Provider Selector Grid (4 kartu sejajar)**:
   - `Google` (`Gmail / Workspace`)
   - `Outlook` (`Exchange / Microsoft 365`)
   - `Yahoo` (`Yahoo Mail`)
   - `IMAP/SMTP lainnya` (`Server khusus IMAP & SMTP`) — state aktif dengan border `--accent-primary`, latar `--accent-soft`, ikon centang hijau di sudut kanan atas.
3. **Panel Konfigurasi Manual** (floating white panel):
   - Baris 1 (2 kolom): `Alamat Email` (`marketing@hotelnirmala.id`) | `Kata Sandi / App Password` (masked + toggle *eye icon*)
   - Baris 2 (2 kolom terpisah divider vertikal):
     - **Server Masuk (IMAP)**: `Server IMAP` (`imap.hotelnirmala.id`), `Port` (`993`), dropdown `Keamanan` (`SSL/TLS`)
     - **Server Keluar (SMTP)**: `Server SMTP` (`smtp.hotelnirmala.id`), `Port` (`465`), dropdown `Keamanan` (`SSL/TLS`)
   - Toggle aktif: `Gunakan kredensial yang sama untuk server SMTP`
   - **Banner Status Verifikasi (Success State)**: latar `--status-success-bg`, ikon centang bulat hijau, teks `"Koneksi berhasil diverifikasi"`, badge kanan `"142 ms · TLS 1.3"`
4. **Action Bar Bawah (rata kanan)**:
   - Ghost button `Batal`
   - Outlined button `Tes Koneksi`
   - Primary button `Simpan Akun` (`--accent-primary`)

---

### Layar 3 — Kontak (`Kontak`)
**Layout**: 3 floating panel (`lists/tags 210px` | `table flex-1` | `detail panel 280px`) + slim footer status bar.

1. **Left Panel**:
   - Grup `DAFTAR KONTAK` (+ tombol tambah daftar `+`): `Semua Kontak` (aktif, `850`), `Klien Korporat` (`240`), `Travel Agent` (`185`), `Wedding & Event` (`120`), `Tamu VIP` (`305`)
   - Grup `TAG` (chip warna kalem): `Ballroom`, `Meeting`, `MICE`, `Lebaran 2027`, `Repeat Guest`
2. **Center Panel (Data Table)**:
   - Header: `Kontak` + pill `850 total`
   - Toolbar: input `Cari nama, email, perusahaan...`, tombol outlined `Impor Excel/CSV`, outlined `Ekspor`, primary `+ Tambah Kontak`
   - Kolom tabel: Checkbox, `Nama` (dengan avatar inisial bulat), `Email`, `Perusahaan`, `Tag` (chip kecil), `Status` (pill), `Terakhir Dihubungi`
   - Varian Status Pill:
     - `Aktif` → hijau (`--status-success-bg` / `--status-success-text`)
     - `Berhenti langganan` → abu hangat (`--status-neutral-bg` / `--status-neutral-text`)
     - `Bounce` → merah lembut (`--status-danger-bg` / `--status-danger-text`)
   - Footer tabel: info pagination (`Menampilkan 1–7 dari 850 kontak · Halaman 1 dari 122`).
3. **Right Panel (Detail Kontak Terpilih)**:
   - Avatar inisial besar (`BS`), Nama (`Budi Santoso`), jabatan & perusahaan (`Manajer Umum · PT Sinar Jaya`)
   - 2 tombol aksi cepat outlined: `Email`, `Telepon`
   - Info key-value: Email, Telepon, Perusahaan, Jabatan, Tag
   - Timeline vertikal `RIWAYAT INTERAKSI` (dot + tanggal + ringkasan aktivitas)
   - Kartu `CATATAN` (textarea bergaya tenang untuk catatan tim).
4. **Bottom Status Bar (di seluruh lebar kanan rail)**:
   - Dot hijau kecil + teks: `"Tersimpan di komputer ini · Backup terakhir hari ini 09.00"`

---

### Layar 4 — Buat Kampanye (`Kampanye / Buat Kampanye`)
**Layout**: Header + 4-step stepper horizontal, diikuti 2 kolom floating panel (`form flex-1` | `checklist 340px`).

1. **Header & Stepper**:
   - Badge kecil `Buat Kampanye`, judul `Promo Paket Meeting Q1 2027`
   - Stepper horizontal 4 tahap dengan garis penghubung:
     1. `1. Penerima` (selesai — lingkaran hijau isi centang)
     2. `2. Isi Email` (selesai — lingkaran hijau isi centang)
     3. `3. Pengiriman` (aktif — ring hijau + teks tebal)
     4. `4. Tinjau` (belum — abu-abu)
2. **Left Panel — Pengaturan Pengiriman**:
   - `Akun Pengirim`: dropdown menampilkan *account color dot* + `sales@hotelnirmala.id · Hotel Nirmala Makassar` + ikon verifikasi kecil
   - Baris 2 kolom numeric stepper (`-` / input / `+`):
     - `Batas Harian`: `300 email / hari` + helper text batas kuota
     - `Jeda Antar Email`: `45 detik` + helper text jeda acak anti-spam
   - `Jadwal Pengiriman`: *segmented control* (`Kirim sekarang` | `Jadwalkan nanti` aktif)
   - Input tanggal & jam: `28 Des 2026` | `08.30 WITA`
   - Info summary card (`--accent-soft` dengan ikon jam): `"Estimasi selesai: 30 Des 2026 pukul 11.15 WITA · Total 850 penerima (±3 hari kerja)"`
   - Action bar bawah: outlined `Kembali` (kiri), primary `Lanjut ke Tinjau →` (kanan).
3. **Right Panel — Pemeriksaan Sebelum Kirim**:
   - Header + *circular progress badge* `5/6 lolos`
   - Daftar item checklist:
     - ✅ `SPF Valid` — `hotelnirmala.id terverifikasi`
     - ✅ `DKIM Aktif` — `tanda tangan digital sesuai`
     - ✅ `DMARC Ditemukan` — `kebijakan p=quarantine`
     - ✅ `Tautan berhenti langganan` — `terpasang di footer`
     - ⚠️ Warning card (`--status-warning-bg`, border `--status-warning-border`): `Lampiran berukuran besar` — `Brosur_2027.pdf (4,2 MB), disarankan < 2 MB agar tidak masuk spam`
     - ✅ `Daftar penerima` — `850 kontak aktif, 0 duplikat`

---

### Layar 5 — Progres Kampanye (`Kampanye / Progres`)
**Layout**: Stack vertikal floating panels (Header → Progress Banner → 5 KPI Cards → Recipient Status Table).

1. **Header**:
   - Judul `Promo Paket Meeting Q1 2027` + badge status `● Sedang berjalan` (hijau lembut)
   - Metadata: `Pengirim: sales@hotelnirmala.id · Dimulai 27 Des 2026, 08.30 WITA`
   - Aksi kanan: outlined `Jeda` (ikon pause), outlined danger `Batalkan` (ikon silang merah lembut).
2. **Progress Banner**:
   - Kiri: teks tebal `320 dari 850 terkirim` + pill `37,6%`
   - Kanan: ikon jam + `Estimasi selesai: 29 Des 2026, 14.20 WITA`
   - Progress bar horizontal penuh (`height: 8px`, rounded pill, track `#E8E6E0`, fill `--accent-primary`).
3. **5 KPI Cards (grid 5 kolom sama lebar)**:
   1. `Terkirim`: `320` (`37,6%` + mini sparkline hijau)
   2. `Bounce`: `6` (`0,7%` + dot merah lembut)
   3. `Klik`: `48` (`15,0% CTR` + mini sparkline hijau)
   4. `Balasan`: `14` (`4,4% respons`)
   5. `Berhenti langganan`: `3` (`0,4%`)
4. **Recipient Delivery Status Table Panel**:
   - Header: `Status Pengiriman Penerima`, search `Cari penerima...`, dropdown filter `Semua Status`
   - Kolom: `Nama` (avatar inisial), `Email`, `Perusahaan`, `Status Pengiriman`, `Waktu`, `Aktivitas`
   - Status pengiriman yang didukung: `Terkirim` (hijau), `Bounce` (merah lembut), `Berhenti langganan` (abu hangat), `Dalam antrean` (abu netral muda)
   - Footer pagination: `Menampilkan 1–8 dari 850 penerima` + tombol halaman (`Sebelumnya`, `1`, `2`, `3`, `...`, `106`, `Berikutnya`).

---

## 5. Komponen Reusable & Aturan Interaksi

- **Buttons**: Tinggi standar `36px`, padding horizontal `14px`–`16px`, radius `8px`, font `13px Medium`.
  - Primary: bg `--accent-primary`, text putih.
  - Secondary / Outlined: bg putih, border `1px solid --border-strong`, text `--text-primary`.
  - Danger Outlined: bg putih, border `1px solid --status-danger-border`, text `--status-danger-text`.
- **Inputs & Dropdowns**: Tinggi `36px`–`38px`, bg putih, border `1px solid --border-strong`, radius `8px`. Focus state: border `--accent-primary` + subtle ring `0 0 0 3px rgba(22, 101, 62, 0.12)`.
- **Status Pills**: Padding `2px 10px`, radius `9999px`, font `12px Medium`, tanpa border tebal.
- **Hover & Selection**: Baris tabel dan item list memiliki transisi halus `120ms ease`. Jangan gunakan animasi *bouncy*.

---

## 6. Panduan Implementasi untuk AI Agent

1. **Gunakan CSS Variables dari Bagian 2** — hindari *hardcode* hex warna di komponen individu.
2. **Pisahkan komponen App Shell** (`Titlebar`, `NavRail`, `Panel`) agar seluruh layar berbagi grid, radius, dan spacing yang identik.
3. **Pastikan data contoh realistis** (konteks bisnis perhotelan Indonesia, mis. Hotel Nirmala Makassar, PT Sinar Jaya, Momen Indah WO, Bank Sulawesi, PT Travelindo Nusantara). Hindari teks Inggris campur-campur kecuali istilah teknis standar (`IMAP`, `SMTP`, `SSL/TLS`, `SPF`, `DKIM`, `DMARC`, `Bounce`, `CTR`, `Excel/CSV`).
4. **Dukung aksesibilitas dasar**: kontras teks minimal WCAG AA (`4.5:1`), atribut `aria-label` untuk tombol ikon, dan navigasi keyboard (`Tab`, `Enter`, `Esc`, `Ctrl+K` untuk pencarian global).
5. **Responsivitas desktop**: pada lebar `1280px`, *detail panel* Kontak atau *sidebar* dapat dipersempit ringan tanpa memecah tabel atau menyebabkan *horizontal overflow* di halaman utama.
