# Panduan desain XTMail

Dokumen ini menjelaskan tampilan XTMail dan alasannya. Desain awalnya dibuat di Google Stitch, lalu disesuaikan dengan fitur yang benar-benar ada. Jika dokumen ini berbeda dari aplikasi, token di awal [`ui/style.css`](../ui/style.css) yang berlaku.

## 1. Prinsip

- **Tenang dan mudah dipindai.** Panel kaca di atas latar bercahaya lembut. Isi tetap lebih menonjol daripada hiasannya.
- **Satu warna aksen: jeruk.** Dipakai untuk tindakan utama, menu aktif, dan pilihan. Warna lain hanya menandai status, akun, atau avatar.
- **Angka apa adanya.** Layar tidak menampilkan data yang tidak dimiliki aplikasi. Klik dan jumlah email yang dibuka tidak dihitung, jadi tidak ditampilkan.
- **Terang dan gelap setara.** Setiap warna punya dua nilai, dan semua layar diperiksa di kedua mode.

Jendela acuan 1440 × 900, minimum 1200 × 700.

## 2. Token

Warna hanya ditulis sebagai token di awal `ui/style.css`, dengan `light-dark(terang, gelap)`. Jangan menulis warna langsung di komponen.

### Permukaan

| Token | Kegunaan | Terang | Gelap |
|---|---|---|---|
| `--canvas-bg` | Warna dasar jendela | `#e6e9ef` | `#0e1116` |
| `--atmosphere` | Latar dengan tiga cahaya: biru kiri atas, jeruk kanan, abu-abu bawah | | |
| `--glass` | Panel, kartu, bilah | putih 66% | `rgb(31 37 48)` 68% |
| `--glass-strong` | Kartu terpilih, kolom cari, tombol di atas kaca | putih 92% | `rgb(39 46 59)` 95% |
| `--glass-border` | Garis tepi kaca | putih 95% | `rgb(62 71 87)` 75% |
| `--hero-from`, `-via`, `-to` | Gradien kartu utama | jeruk muda ke biru muda | cokelat tua ke biru tua |
| `--surface-panel` | Permukaan padat: dialog, menu, kolom isian | `#ffffff` | `#1f2530` |
| `--surface-subtle` | Latar redup, baris saat disorot | `#f4f6f9` | `#272e3b` |

Kaca dibuat dari warna tembus pandang tanpa `backdrop-filter`, karena latarnya sudah lembut dan efek itu berat saat daftar digulir. Hanya latar di belakang dialog yang diburamkan.

### Teks dan aksen

| Token | Kegunaan | Terang | Gelap |
|---|---|---|---|
| `--text-primary` | Judul dan isi | `#141619` | `#eceff4` |
| `--text-secondary` | Keterangan | `#4e5560` | `#b4bcc8` |
| `--text-muted` | Waktu, petunjuk | `#5c636e` | `#9aa3b0` |
| `--accent-primary` | Tombol utama, menu aktif | `#b83b0a` | `#fb923c` |
| `--on-accent` | Teks di atas aksen | `#ffffff` | `#2b1000` |
| `--accent-soft`, `--accent-soft-text` | Pilihan lembut | `#ffedd5`, `#9a3412` | `#3b2314`, `#fed7aa` |

Jeruk di mode terang sengaja lebih tua daripada di desain awal, supaya teks putih di atasnya memenuhi WCAG AA.

### Status

| Status | Token | Contoh |
|---|---|---|
| Berhasil | `--status-ok-*` (hijau) | Aktif, Terkirim, Selesai |
| Berjalan | `--status-info-*` (biru) | Sedang berjalan |
| Menunggu waktu | `--accent-soft*` (jeruk muda) | Terjadwal |
| Perlu perhatian | `--status-warning-*` (kuning) | SPF belum ada |
| Gagal | `--status-danger-*` (merah) | Bounce, Hapus |
| Netral | `--status-neutral-*` (abu-abu) | Draf, Berhenti langganan |

Status selalu disertai teks atau ikon, tidak hanya warna. Titik akun memakai `--c0` sampai `--c7`, avatar memakai `--a0` sampai `--a5`.

### Bentuk

| Token | Nilai | Kegunaan |
|---|---|---|
| `--radius-panel` | 20px | Panel besar |
| `--radius-card` | 16px | Kartu, menu, peringatan |
| `--radius-control` | 12px | Kolom isian |
| `--radius-badge` | penuh | Tombol, pil, bilah atas, menu utama |

## 3. Huruf

Semua dibundel di `ui/fonts`, tanpa CDN.

| Token | Font | Kegunaan |
|---|---|---|
| `--font` | Instrument Sans | Antarmuka dan isi |
| `--font-title` | Red Hat Text | Judul, nama pengirim, angka besar |
| `--font-mono` | Red Hat Mono | Alamat email, kode HTML, alamat link, pintasan |

Cadangannya Segoe UI. Angka memakai `tabular-nums` supaya sejajar di tabel.

## 4. Kerangka

```
+--------------------------------------------------------------+
| (o) Judul   Semua akun v   [ Cari ... ]  Tema  Aksi  | _ [] x |  bilah atas
|  [Semua Inbox 4] [Berbintang] [Draf] ...   Semua | Belum dibaca | deretan pil
|  +-------------+  +---------------------------------------+   |
|  | kartu email |  | email yang dibaca                     |   |  isi
|  +-------------+  +---------------------------------------+   |
|        ( Email | Kontak | Kampanye | Laporan | Pengaturan )   |  menu utama
+--------------------------------------------------------------+
```

- **Bilah atas** berbentuk pil: ikon dan judul layar, pencarian (`Ctrl+K`), tombol tema, tindakan utama, lalu tombol jendela. Setiap layar mengisinya lewat `setHead()` di `js/head.js`. Jendela tidak punya bingkai bawaan sistem, jadi bagian kosongnya dipakai untuk menggeser jendela.
- **Menu utama** ada di tengah bawah dengan lima layar. Layar aktif berlatar jeruk.
- **Deretan pil** menggantikan panel kiri: folder di Email, daftar, segmen, dan tag di Kontak. Folder lain dan daftar akun dibuka sebagai menu.
- Di bawah 1340 px, ikon pada pil folder disembunyikan supaya tetap satu baris.
- Di layar sangat lebar, isi dibatasi 1640 px dan diletakkan di tengah.

## 5. Layar

| Layar | Susunan |
|---|---|
| Email | Kartu percakapan di kiri, panel baca di kanan. Kartu memuat avatar, pengirim, domain, subjek, cuplikan, waktu, dan titik akun. Email belum dibaca bertitik jeruk dan berhuruf tebal |
| Tulis email | Jendela di atas layar yang terbuka |
| Kontak | Pil daftar, segmen, dan tag, lalu tabel. Detail kontak terbuka di kanan. Bilah tindakan muncul saat ada yang dipilih |
| Kampanye | Kartu ajakan dengan gradien, lalu satu kartu per kampanye berisi status, penerima, kemajuan, dan balasan |
| Susun kampanye | Empat langkah di samping judul, isian di kiri, pemeriksaan sebelum kirim di kanan |
| Progres kampanye | Bilah kemajuan, lima kartu angka, lalu tabel penerima |
| Laporan | Cincin pengiriman dan kartu angka di kiri, perbandingan kampanye di kanan |
| Pengaturan | Satu halaman: akun, backup, keamanan, tampilan, dan seterusnya, ditutup dengan kartu donasi Saweria |
| Kunci PIN | Satu kartu di tengah. Isi aplikasi tidak terlihat di belakangnya |

Semua layar punya keadaan kosong, memuat, gagal, dan offline.

## 6. Komponen

- **Tombol** berbentuk pil setinggi 34–42px. Satu layar hanya punya satu tindakan utama berwarna jeruk. Tindakan yang menghapus data memakai merah dan selalu meminta konfirmasi atau bisa diurungkan.
- **Tombol ikon** dibuat dengan `iconButton()`, yang mengisi tooltip dan nama untuk pembaca layar. Ikonnya dari `js/icons.js`.
- **Kolom isian** berlatar padat, supaya teksnya tetap terbaca di atas kaca.
- **Isi email** ditampilkan di `iframe` terpisah. Teks biasa memakai latar panel, sedangkan email HTML tetap di latarnya sendiri karena warnanya ditentukan pengirim.
- **Gerakan** hanya perubahan warna 120 ms, dan dimatikan jika sistem meminta gerakan dikurangi.

## 7. Aksesibilitas

- Kontras teks minimal 4,5:1 di kedua mode.
- Semua fungsi bisa dipakai dengan keyboard, dan fokusnya selalu terlihat. Di menu, tombol panah berpindah pilihan dan `Esc` menutup.
- Jika sistem mengurangi transparansi, panel kaca menjadi padat. Mode kontras tinggi juga didukung.
- Setiap teks tersedia dalam bahasa Indonesia dan Inggris. Sisakan ruang, karena panjangnya bisa berbeda.
