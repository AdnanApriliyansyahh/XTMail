# XTMail

**Bahasa Indonesia** | [English](README.en.md)

Aplikasi email desktop untuk Windows yang menyatukan semua akun email, daftar kontak, dan kampanye email marketing di satu tempat. Semuanya berjalan di komputer Anda sendiri, tanpa hosting, VPS, atau langganan cloud.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gambar/email-gelap.png">
  <img alt="Kotak Masuk XTMail dengan tiga akun dalam satu daftar" src="docs/gambar/email.png">
</picture>

**[Unduh XTMail 0.2.0 untuk Windows](https://github.com/AdnanApriliyansyahh/XTMail/releases/download/v0.2.0/XTMail_0.2.0_x64-setup.exe)** (7,3 MB), lalu ikuti [Mulai memakai](#mulai-memakai).

[![Dukung di Saweria](https://img.shields.io/badge/Dukung_di_Saweria-faae2b?style=for-the-badge)](https://saweria.co/XTrovert)

XTMail dibuat oleh **XTrovert Dev** untuk staf marketing dan sales, misalnya di hotel, yang setiap hari membalas klien dari banyak akun, mengelola daftar klien, dan mengirim penawaran. Aplikasinya gratis dan tersedia dalam bahasa Indonesia dan Inggris, mengikuti bahasa Windows Anda. Bahasanya bisa diganti di **Pengaturan > Tampilan**.

> **Status:** versi 0.2.0, masih dalam pengembangan. Fitur di bawah sudah berfungsi dan diuji dengan server email tiruan. Login Google dan Outlook serta pengiriman kampanye belum diuji dengan penyedia aslinya.

## Daftar isi

**Untuk pengguna:** [Masalah yang diselesaikan](#masalah-yang-diselesaikan) · [Keunggulan](#keunggulan) · [Tampilan](#tampilan) · [Fitur](#fitur) · [Mulai memakai](#mulai-memakai) · [Cara kerja pengiriman kampanye](#cara-kerja-pengiriman-kampanye) · [Pintasan keyboard](#pintasan-keyboard) · [Keamanan dan privasi](#keamanan-dan-privasi) · [Batasan](#batasan) · [Pemecahan masalah](#pemecahan-masalah) · [Dukung pengembangan](#dukung-pengembangan)

**Untuk pengembang:** [Menjalankan dari kode sumber](#menjalankan-dari-kode-sumber) · [Teknologi](#teknologi) · [Panduan pengembang](#panduan-pengembang) · [Rencana berikutnya](#rencana-berikutnya) · [Dokumentasi](#dokumentasi)

## Masalah yang diselesaikan

- Email kerja tersebar di beberapa akun dan harus dibuka satu per satu.
- Daftar klien ada di file Excel terpisah, tanpa riwayat komunikasi.
- Kirim massal lewat BCC tidak bisa dipantau, tidak punya tombol berhenti langganan, dan berisiko membuat akun diblokir.

## Keunggulan

- **Data tetap di komputer Anda.** Email, kontak, dan kampanye disimpan di database terenkripsi. Kuncinya dijaga Windows Credential Manager.
- **Tidak butuh server tambahan.** Berhenti langganan, balasan, dan email yang ditolak dibaca langsung dari inbox Anda.
- **Tidak mengirim ganda secara diam-diam.** Antrean disimpan sebelum email pertama dikirim. Jika aplikasi mati atau koneksi putus di tengah pengiriman, penerima yang belum pasti tidak dikirimi ulang sebelum Anda memutuskan.
- **Menghormati penerima.** Setiap email kampanye punya link berhenti langganan yang tidak bisa dimatikan. Kontak yang berhenti tidak akan menerima kampanye dari akun mana pun, dan impor ulang tidak mengaktifkannya lagi.
- **Menjaga reputasi pengirim.** Ada batas harian, jeda acak antar email, pemeriksaan SPF/DKIM/DMARC, dan penghentian otomatis saat terlalu banyak email ditolak.
- **Aman saat membaca email.** Script dibuang, gambar pelacak dari internet diblokir sampai Anda mengizinkan, dan alamat link ditampilkan lengkap sebelum dibuka.
- **Angka laporan yang jujur.** Laporan memakai data yang sama dengan log penerima. Hal yang tidak bisa diukur, seperti klik, tidak dikarang.
- **Berbahasa Indonesia dan Inggris**, dengan mode terang dan gelap yang bisa diganti dari bilah atas, serta pintasan keyboard.

### Dibanding kirim massal lewat BCC

| | BCC biasa | XTMail |
|---|---|---|
| Alamat penerima lain | Tersembunyi, tetapi mudah bocor jika salah kolom | Setiap penerima mendapat email sendiri |
| Sapaan dengan nama | Tidak bisa | Bisa, dengan pengganti jika datanya kosong |
| Berhenti langganan | Dicatat manual | Dikenali dari inbox dan berlaku untuk semua akun |
| Email yang ditolak | Dicari satu per satu di inbox | Kontaknya ditandai otomatis |
| Batas kirim penyedia | Mudah terlewati | Dijaga dengan batas harian dan jeda |
| Hasil pengiriman | Tidak terlihat | Status setiap penerima dan laporan |

## Tampilan

Setiap layar punya mode terang dan gelap. Gantilah lewat tombol di bilah atas.

| Kontak | Daftar kampanye |
|---|---|
| ![Kontak](docs/gambar/kontak.png) | ![Daftar kampanye](docs/gambar/kampanye.png) |
| Daftar, tag, dan status tiap klien, dengan riwayat di samping tabel | Status, kemajuan, dan balasan setiap kampanye |

| Menyusun kampanye | Progres kampanye |
|---|---|
| ![Menyusun kampanye](docs/gambar/kampanye-isi.png) | ![Progres kampanye](docs/gambar/kampanye-progres.png) |
| Empat langkah, dengan pemeriksaan sebelum kirim di kanan | Status setiap penerima saat kampanye berjalan |

| Laporan | Pengaturan |
|---|---|
| ![Laporan](docs/gambar/laporan-gelap.png) | ![Pengaturan](docs/gambar/pengaturan-gelap.png) |
| Jumlah terkirim, balasan, bounce, dan berhenti langganan | Bahasa, notifikasi, dan tombol donasi, di halaman yang sama dengan akun dan backup |

Nama, alamat, dan perusahaan di semua gambar adalah data contoh.

## Fitur

### Email harian

- Multi akun: Gmail, Outlook, Yahoo, dan server IMAP/SMTP sendiri
- Kotak Masuk gabungan dengan penanda warna dan nama singkat tiap akun
- Pilih banyak email sekaligus untuk ditandai, diarsipkan, dipindah, atau dihapus
- Folder dan label lain di server ikut tampil, bisa dicari, dan bisa menjadi tujuan pemindahan. Folder baru bisa dibuat lewat menu **Folder lain**
- Arsip untuk merapikan Kotak Masuk tanpa menghapus email
- Urungkan hapus dan pindah, langsung dari pesan di bawah layar
- Saran alamat saat menulis, dari Kontak dan dari orang yang pernah berkirim email
- Sinkronisasi dua arah: status baca, bintang, pindah, dan hapus
- Tampilan percakapan, filter, dan pencarian offline
- Editor berformat, mode kode HTML dengan pratinjau, atau teks biasa
- Balasan siap pakai untuk tulisan yang sering dikirim
- Draf tersimpan otomatis, urungkan kirim, dan tanda tangan tiap akun
- Jadwalkan kirim: 1 jam lagi, besok pagi, Senin pagi, atau waktu pilihan sendiri
- Pengingat jika email terkirim belum dibalas setelah 1, 3, 7, atau 14 hari
- Simpan pengirim ke Kontak langsung dari email
- Lampiran sampai 18 MB per email, dengan peringatan untuk file yang bisa menjalankan program
- Kotak Keluar yang menampilkan alasan saat email gagal terkirim
- Email yang sudah disinkronkan tetap bisa dibaca saat offline
- Notifikasi Windows dan tetap berjalan di system tray

### Kontak

- Daftar, tag, status, catatan, dan asal izin kontak
- Impor Excel/CSV dengan pencocokan kolom, pratinjau, dan alasan untuk baris yang ditolak
- Impor sampai 200.000 baris atau 50 MB per file
- Alamat yang sama hanya tersimpan sekali
- Tambah tag, masukkan ke daftar, atau hapus banyak kontak sekaligus
- Segmen tersimpan dari gabungan daftar, tag, status, dan waktu terakhir dihubungi, bisa dipakai sebagai penerima kampanye
- Rapikan kontak: temukan domain salah ketik atau yang tidak menerima email, dan gabungkan kontak ganda
- Ekspor hasil saringan ke Excel atau CSV
- Riwayat email dan kampanye untuk setiap kontak

### Kampanye

- Penyusunan empat langkah: Penerima, Isi Email, Pengiriman, Tinjau
- Isi yang menyesuaikan penerima, misalnya `{{nama|Bapak/Ibu}}`
- Editor blok seret-dan-lepas: judul, teks, gambar, tombol, garis, dan jarak. Tersedia juga editor berformat, kode HTML, dan teks biasa
- Template, lampiran, pratinjau, dan email uji
- Perkiraan risiko spam dan peringatan alamat salah ketik sebelum kirim
- Uji dua subjek (A/B) yang dibandingkan dari balasan
- Follow-up otomatis setelah 1 sampai 30 hari, hanya ke yang belum membalas
- Jadwal, batas harian, jeda antar email, dan perkiraan waktu selesai
- Jeda, lanjutkan, atau batalkan kapan saja
- Status pengiriman setiap penerima, bisa diekspor

### Laporan

- Jumlah terkirim, bounce, balasan, dan berhenti langganan
- Perbandingan antar kampanye per periode, bisa diekspor

### Backup

- Sekali sehari, kontak, kampanye, template, balasan siap pakai, draf, dan email disalin ke folder pilihan Anda selama aplikasi terbuka. Tujuh backup terakhir disimpan.
- File backup terkunci dengan password pemulihan. Kata sandi akun email tidak ikut disimpan di dalamnya.
- Setiap backup dibaca ulang setelah dibuat. Peringatan muncul jika sudah lebih dari 7 hari tanpa backup baru.
- Pemulihan bisa dilakukan di komputer lain, juga saat data di komputer ini rusak.

## Mulai memakai

### Pasang aplikasi

1. Unduh [`XTMail_0.2.0_x64-setup.exe`](release/XTMail_0.2.0_x64-setup.exe) dari folder `release`.
2. Jalankan file itu. XTMail terpasang untuk pengguna Windows yang sedang masuk, tanpa hak administrator.
3. Jika muncul peringatan SmartScreen, klik **Info selengkapnya**, lalu **Tetap jalankan**. Peringatan ini muncul karena installer belum ditandatangani.

Untuk memastikan file tidak berubah, jalankan `Get-FileHash` di PowerShell dan cocokkan hasilnya:

```powershell
Get-FileHash .\XTMail_0.2.0_x64-setup.exe
```

```
65CE1FAD628D6DC61CA45EF59762879155DD986564FA3A723568FA2391E96A9A
```

### Perbarui atau copot

- **Memperbarui:** keluar dari XTMail lewat ikonnya di dekat jam, lalu jalankan installer baru. Akun, email, dan kontak tetap ada.
- **Mencopot:** lewat **Pengaturan Windows > Aplikasi**. Data Anda tetap tersimpan, jadi akun muncul lagi jika XTMail dipasang ulang.
- **Mencopot sekaligus menghapus data:** centang **Hapus juga akun, email, dan draf di komputer ini** saat mencopot. Ini tidak bisa dibatalkan, jadi buat backup dulu.

### 1. Hubungkan akun email

Buka aplikasi, lalu pilih penyedia Anda.

| Penyedia | Cara masuk |
|---|---|
| Gmail | Login lewat browser, atau sandi aplikasi jika Client ID belum diisi |
| Outlook | Login lewat browser. Membutuhkan Client ID |
| Yahoo | Sandi aplikasi dari Keamanan Akun Yahoo |
| Email lain | Alamat, kata sandi, serta server IMAP dan SMTP. Aplikasi mencoba keduanya sebelum menyimpan |

Untuk **menghapus akun**, buka **Pengaturan** (`Ctrl+,`) lalu pilih **Hapus** di bagian Akun email, atau klik **Semua akun** di kiri atas layar Email lalu tombol `⋯` di sebelah akun. Email, draf, dan data loginnya dihapus dari komputer ini. Email di server, kontak, dan laporan kampanye tetap ada. Draf kampanye dari akun itu dipindah ke akun lain, atau ikut dihapus jika tidak ada akun lain. Akun yang dipakai kampanye terjadwal, berjalan, atau dijeda baru bisa dihapus setelah kampanye itu dibatalkan atau selesai.

### 2. Isi kontak

Buka **Kontak**, lalu pilih **Impor Excel/CSV**. Contoh isi file:

| Nama | Email | Perusahaan | Telepon | Tag |
|---|---|---|---|---|
| Budi Santoso | budi@contoh.id | PT Contoh | 0411000000 | Meeting |

Judul kolom boleh berbeda. Aplikasi menebaknya, dan Anda bisa mengubahnya sebelum impor. Hanya kolom email yang wajib ada.

### 3. Kirim kampanye pertama

1. Buka **Kampanye**, lalu pilih **Buat Kampanye**.
2. Pilih penerima dari semua kontak, atau dari daftar dan tag tertentu.
3. Tulis subjek dan isi. Pakai tombol **Nama** atau **Perusahaan** untuk menyisipkan data penerima.
4. Atur akun pengirim, batas harian, jeda, dan jadwal.
5. Periksa hasilnya di **Tinjau**, kirim email uji ke akun Anda sendiri, lalu mulai.

Mulailah dengan jumlah kecil, terutama dari akun atau domain yang belum pernah dipakai mengirim massal.

### 4. Atur backup

1. Buka **Pengaturan > Backup**, lalu klik **Atur backup**.
2. Pilih folder. Sebaiknya di flashdisk, drive lain, atau folder yang tersinkron seperti OneDrive, supaya tetap ada jika laptop rusak atau hilang.
3. Buat password pemulihan, dan catat di luar komputer ini. Jika lupa, backup tidak bisa dibuka oleh siapa pun.

Untuk memulihkan, klik **Pulihkan dari backup…** di layar pertama atau di Pengaturan, lalu pilih file `.xtbackup`. Setelah itu:

- Akun email perlu login ulang, kecuali akun yang masih tersambung di komputer yang sama.
- Kampanye yang belum selesai dijeda. Email yang terkirim setelah backup dibuat tidak tercatat, jadi periksa folder Terkirim sebelum melanjutkannya.
- Data sebelum pemulihan tidak dihapus. Filenya bernama `mail sebelum dipulihkan …` di folder data aplikasi.

### Data penerima yang bisa disisipkan

| Tulisan | Hasil |
|---|---|
| `{{nama}}` | Nama kontak |
| `{{perusahaan}}` | Nama perusahaan |
| `{{jabatan}}` | Jabatan |
| `{{telepon}}` | Nomor telepon |
| `{{email}}` | Alamat email |
| `{{nama\|Bapak/Ibu}}` | Nama kontak, atau "Bapak/Ibu" jika kosong |

Nama Inggrisnya, yaitu `{{name}}`, `{{company}}`, `{{title}}`, dan `{{phone}}`, juga berlaku di kedua bahasa.

## Cara kerja pengiriman kampanye

1. Seluruh antrean disimpan sebelum email pertama dikirim.
2. Status kontak diperiksa lagi tepat sebelum setiap email dikirim.
3. Status "sedang mengirim" disimpan sebelum menghubungi server, supaya kejadian aplikasi mati bisa dikenali.
4. Gagal sementara dicoba lagi setelah 5 menit, 30 menit, lalu 2 jam.
5. Balasan, email yang ditolak, dan permintaan berhenti dibaca dari inbox akun pengirim.

Kampanye berhenti sendiri jika:

- lebih dari 5% email ditolak, setelah minimal 50 email
- 5 email berturut-turut gagal
- penyedia menolak karena batas kirim
- login akun pengirim ditolak

Pengiriman juga menunggu jika inbox pengirim belum tersinkron dalam 15 menit terakhir, karena permintaan berhenti yang baru mungkin belum terbaca.

Batas harian dihitung dari 24 jam terakhir, gabungan semua kampanye dan email biasa dari akun itu.

| Status penerima | Artinya |
|---|---|
| Dalam antrean | Belum dikirim |
| Terkirim | Diterima oleh server pengirim |
| Bounce | Alamatnya ditolak. Kontak tidak dikirimi kampanye lagi |
| Gagal | Tidak terkirim karena alasan lain, yang tertulis di kolom Aktivitas |
| Dilewati | Kontak berhenti langganan sebelum gilirannya, atau kampanye dibatalkan |
| Tidak pasti | Terputus saat mengirim. Anda memilih kirim ulang atau anggap terkirim |

## Pintasan keyboard

| Tombol | Fungsi |
|---|---|
| `Ctrl+K` atau `/` | Cari di layar yang terbuka |
| `N` | Tulis email, tambah kontak, atau buat kampanye, sesuai layarnya |
| `R` / `A` / `F` | Balas / balas semua / teruskan |
| `S` / `U` | Beri bintang / tandai belum dibaca |
| `E` / `V` | Arsipkan / pindahkan ke folder lain |
| `Delete` | Hapus email |
| `X` | Pilih email yang sedang disorot. `Shift`+klik memilih serentang, `Ctrl+A` memilih semua yang tampil |
| `↑` `↓` atau `K` `J` | Pindah di daftar email |
| `Ctrl+Enter` | Kirim email yang sedang ditulis |
| `Ctrl+B` / `Ctrl+I` / `Ctrl+U` | Tebal / miring / garis bawah |
| `Ctrl+K` di dalam editor | Sisipkan link |
| `Esc` | Tutup jendela tulis atau detail kontak, atau lepas pilihan email |
| `F5` | Periksa email baru |
| `Ctrl+,` | Pengaturan |
| `Ctrl+L` | Kunci aplikasi, jika PIN sudah dipasang |

## Keamanan dan privasi

- **Penyimpanan:** data berada di `%LOCALAPPDATA%\com.rustmymail.desktop\mail.db` dan terenkripsi. File ini tidak bisa dibuka tanpa kunci di Windows Credential Manager komputer yang sama.
- **Kata sandi:** login Google dan Outlook dilakukan di browser, jadi kata sandinya tidak pernah lewat aplikasi. Kata sandi akun lain tersimpan di database terenkripsi.
- **Backup:** terenkripsi dengan password pemulihan yang tidak disimpan aplikasi. Kata sandi dan token akun tidak ikut.
- **Kunci PIN:** pasang di **Pengaturan > Keamanan**. Aplikasi meminta PIN saat dibuka dan setelah komputer ditinggal, sedangkan email tetap diterima dan dikirim. PIN menutup layar dari orang lain, bukan pengganti kata sandi Windows. Simpan kode pemulihannya di luar komputer.
- **Koneksi:** memakai TLS, dan sertifikat yang tidak valid ditolak. Koneksi tanpa enkripsi hanya bisa dipilih setelah peringatan.
- **Isi email:** dibersihkan lebih dulu, lalu ditampilkan di area terpisah yang tidak bisa menjalankan script.
- **Tanpa pelacakan:** aplikasi tidak mengirim data Anda ke pembuatnya. Aplikasi hanya terhubung ke server email, layanan login, dan DNS untuk pemeriksaan domain, serta memuat gambar dari internet jika Anda mengizinkannya.

Kirim kampanye hanya ke orang yang setuju menerimanya. Kolom **Sumber izin** tersedia untuk mencatat asal persetujuan tersebut.

## Batasan

- Kampanye hanya terkirim selama komputer menyala dan aplikasi terbuka, termasuk di system tray. Setelah terhenti, pengiriman lanjut sendiri.
- Berhenti langganan berjalan lewat email, bukan satu klik. Karena itu XTMail tidak cocok untuk mengirim lebih dari 5.000 email per hari ke Gmail.
- Klik dan jumlah email yang dibuka tidak dihitung. Uji A/B dinilai dari balasan, jadi butuh cukup banyak penerima sebelum ada pemenang.
- Risiko spam hanya perkiraan dari isi email. Pemeriksaan alamat tidak bisa memastikan kotak suratnya benar-benar ada.
- Backup hanya berjalan selama aplikasi terbuka, termasuk di system tray. Lampiran yang pernah diunduh tidak ikut, tetapi bisa diunduh lagi dari server.
- Email terjadwal dan pengingat hanya berjalan selama XTMail terbuka, boleh di tray. Jika waktunya terlewat, email dikirim saat aplikasi dibuka lagi.
- Folder di server bisa dibuat dari XTMail, tetapi belum bisa diganti nama atau dihapus. Lakukan itu lewat webmail.
- Hanya untuk Windows. Installer belum ditandatangani, jadi Windows bisa menampilkan peringatan.

## Pemecahan masalah

| Masalah | Yang bisa dilakukan |
|---|---|
| Kata sandi Gmail atau Yahoo ditolak | Pakai sandi aplikasi, bukan kata sandi biasa. Verifikasi dua langkah harus aktif |
| Outlook tidak bisa dipilih | Client ID Microsoft belum diisi. Lihat [panduan pendaftaran login](docs/pendaftaran-login.md) |
| Akun bertanda perlu login ulang | Klik tanda itu, lalu masuk lagi |
| Kampanye menolak dimulai karena inbox belum tersinkron | Tekan `F5` di layar Email, lalu coba lagi setelah akun tersambung |
| Email kampanye masuk spam | Lengkapi SPF, DKIM, dan DMARC domain Anda, kecilkan lampiran, dan turunkan batas harian |
| PIN lupa | Ketik kode pemulihan di kolom PIN. PIN lama dihapus, lalu pasang yang baru |
| Database tidak bisa dibuka | Klik **Pulihkan dari backup…** di layar yang sama. File lama tidak dihapus |
| Folder backup tidak ditemukan | Sambungkan lagi drive-nya, atau pilih folder lain di Pengaturan > Backup |
| Folder yang baru dibuat di webmail belum terlihat | Tekan `F5` di layar Email |
| Notifikasi tidak muncul | Periksa Pengaturan Windows > Sistem > Notifikasi dan mode Jangan Ganggu |
| Akun lama muncul setelah dipasang ulang | Data memang tidak dihapus saat mencopot. Lihat [Perbarui atau copot](#perbarui-atau-copot) |
| Jendela hilang setelah ditutup | Aplikasi masih berjalan di dekat jam. Klik kanan ikonnya lalu pilih Keluar untuk menutup sepenuhnya |
| Aplikasi hanya menampilkan layar kosong saat pengembangan | Jalankan `npm run dev`, bukan `tauri dev` |

## Menjalankan dari kode sumber

### Prasyarat

- Windows 10 atau 11 dengan WebView2
- [Rust](https://rustup.rs) dan MSVC Build Tools
- [Node.js](https://nodejs.org)
- [Strawberry Perl](https://strawberryperl.com) dan [NASM](https://www.nasm.us), untuk mengompilasi OpenSSL

Jalankan perintah berikut dari PowerShell, bukan Git Bash. Build pertama cukup lama karena mengompilasi OpenSSL.

| Perintah | Kegunaan |
|---|---|
| `npm install` | Memasang alat yang dibutuhkan |
| `npm run dev` | Menjalankan aplikasi |
| `npm test` | Menjalankan tes inti |
| `npm run build` | Membuat installer di `target/release/bundle/nsis` |

Singkatnya:

```powershell
git clone https://github.com/AdnanApriliyansyahh/XTMail.git
cd XTMail
npm install
npm run dev
```

### Login Google dan Outlook

Login lewat browser membutuhkan Client ID milik Anda sendiri. Ikuti [panduan pendaftaran login](docs/pendaftaran-login.md). Tanpa Client ID, Gmail tetap bisa dipakai dengan sandi aplikasi, sedangkan Outlook belum bisa digunakan.

## Teknologi

| Bagian | Teknologi |
|---|---|
| Aplikasi desktop | Tauri 2 dan WebView2 |
| Logika inti | Rust |
| Database | SQLite terenkripsi (SQLCipher) dengan pencarian FTS5 |
| Tampilan | HTML, CSS, dan JavaScript tanpa framework |

```
crates/core   Logika inti: akun, sinkronisasi, pengiriman, kontak, kampanye
src-tauri     Penghubung antara tampilan dan inti, notifikasi, system tray
ui            Tampilan aplikasi
docs          Panduan desain dan pendaftaran login
release       Installer siap pakai untuk Windows
```

Tampilan tidak pernah berhubungan langsung dengan server email, database, atau kata sandi. Semuanya lewat inti Rust.

```
Tampilan (WebView2)
      |  perintah dan event Tauri
Inti Rust: akun, sinkronisasi, pengiriman, kontak, kampanye
      |                      |
SQLite terenkripsi     IMAP / SMTP / login browser
```

## Panduan pengembang

### Mencoba tanpa akun sungguhan

Jalankan server email tiruan di satu terminal, lalu aplikasi di terminal lain:

```powershell
node crates/core/tests/common/mail-server.mjs --manual
```

Tambahkan akun lewat **Email lain** dengan nilai berikut:

| Isian | Nilai |
|---|---|
| Alamat | `sales@hotelcontoh.id` |
| Kata sandi | `sandi-uji` |
| Server IMAP | `127.0.0.1`, port `14301`, tanpa enkripsi |
| Server SMTP | `127.0.0.1`, port `14250`, tanpa enkripsi |

Akun ini akan masuk ke database yang sama dengan akun Anda. Untuk memisahkannya, buat file `uji.json` berisi `{"identifier":"com.rustmymail.test"}`, lalu jalankan:

```powershell
npm run dev -- --config uji.json
```

### Pemeriksaan sebelum mengirim perubahan

```powershell
npm test
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

### Menambah atau mengubah teks

Bahasa Indonesia adalah bahasa sumber, dan teks Indonesianya sekaligus menjadi kunci terjemahannya.

- **Tampilan:** tulis `tr("Simpan")` atau ``tr`${n} detik` ``, lalu tambahkan teks Inggrisnya di `ui/js/en.js`.
- **Rust:** tulis `t!("Isi subjek email.")`, lalu tambahkan teks Inggrisnya di `crates/core/src/en.rs`.

`npm test` gagal jika ada terjemahan yang kurang atau tidak terpakai lagi.

## Rencana berikutnya

- [ ] Pengujian dengan Gmail, Outlook, dan Yahoo asli
- [ ] Verifikasi Google dan Microsoft, serta installer yang ditandatangani

## Dokumentasi

- [PRD.md](PRD.md): kebutuhan produk dan keputusan yang sudah diambil
- [docs/desain.md](docs/desain.md): panduan desain antarmuka
- [docs/pendaftaran-login.md](docs/pendaftaran-login.md): cara mendaftarkan login Google dan Outlook

## Dukung pengembangan

Jika XTMail membantu pekerjaan Anda, Anda bisa mendukung pengembangannya lewat Saweria. Donasi bersifat sukarela dan tidak membuka fitur tambahan. Tombolnya juga ada di bagian bawah **Pengaturan**. Masukan dan laporan bug juga sangat membantu.

[![Dukung di Saweria](https://img.shields.io/badge/Dukung_di_Saweria-faae2b?style=for-the-badge)](https://saweria.co/XTrovert)
