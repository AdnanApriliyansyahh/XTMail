# PRD: XTMail

| | |
|---|---|
| Produk | Aplikasi email desktop untuk Windows dan Linux dengan blast email marketing |
| Nama | XTMail |
| Pengembang | XTrovert Dev |
| Versi dokumen | 1.8, 1 Januari 2027 |
| Status | Draf untuk ditinjau |
| Teknologi | Tauri 2, Rust, SQLite, HTML + Tailwind + JavaScript |

## 1. Ringkasan

XTMail menyatukan beberapa akun email (Google, Outlook, Yahoo, dan server IMAP/SMTP sendiri) dalam satu aplikasi desktop. Dari akun yang sama, pengguna bisa mengelola daftar klien dan mengirim kampanye email. Daftar klien dan isi email disimpan di komputer pengguna, bukan di cloud.

### Masalah yang diselesaikan

- Email kerja tersebar di beberapa akun dan harus dibuka satu per satu.
- Daftar klien ada di file Excel terpisah, tanpa riwayat komunikasi.
- Blast manual lewat BCC tidak bisa dipantau, tidak punya tombol berhenti langganan, dan berisiko membuat akun diblokir.

### Pengguna

| Pengguna | Kebutuhan utama |
|---|---|
| Staf marketing atau sales hotel | Membalas klien dari banyak akun, mengirim penawaran, menindaklanjuti |
| Pengelola daftar klien | Impor Excel, merapikan kontak, menjaga data tetap bersih |

### Asumsi yang perlu dikonfirmasi

1. Satu instalasi dipakai satu orang di satu komputer. Berbagi daftar klien antar komputer belum termasuk. (Dikonfirmasi 27 Desember 2026.)
2. Aplikasi akan dirilis untuk umum. (Diputuskan 27 Desember 2026, sebelumnya hanya untuk pemakaian sendiri atau tim. Dampaknya ada di bagian 9, 10, dan 13. Bagian 7, 8, dan 12 sudah ditinjau ulang.)
3. Bahasa antarmuka Indonesia dan Inggris. (Diputuskan 1 Januari 2027, sebelumnya hanya Indonesia.) Data baru mengikuti bahasa sistem, dan bahasanya bisa diganti di Pengaturan. Kutipan balasan dan catatan kaki kampanye memakai bahasa yang sama.
4. Aplikasi tersedia untuk Windows dan Linux. (Diputuskan 1 Januari 2027, sebelumnya hanya Windows.) Di Linux, sasarannya Ubuntu 22.04 ke atas, Debian 12 ke atas, dan distro setara, dalam bentuk `.deb` dan AppImage. Fitur dan format datanya sama, tetapi data tidak tersinkron antar komputer.

Jika asumsi 1 atau 2 berubah, bagian 7, 8, dan 12 harus ditinjau ulang sebelum pengerjaan dilanjutkan.

## 2. Tujuan dan ukuran keberhasilan

Angka berikut adalah target usulan.

| Tujuan | Target |
|---|---|
| Semua akun dalam satu inbox | Minimal 5 akun aktif bersamaan |
| Aplikasi ringan | RAM di bawah 300 MB saat diam, termasuk WebView2 |
| Inbox cepat | Daftar tampil di bawah 1 detik dari data lokal dengan 50.000 email |
| Kampanye aman | Tidak ada penerima yang mendapat email ganda akibat aplikasi tertutup |
| Menghormati penerima | Tidak ada kampanye terkirim ke kontak yang berhenti langganan |
| Reputasi pengirim terjaga | Laporan spam di bawah 0,1%, bounce di bawah 2% |

### Di luar cakupan

- Aplikasi HP dan macOS
- Kalender, chat, dan panggilan
- Mencari atau mengumpulkan alamat email dari internet
- Menggilir akun untuk melewati batas kirim penyedia
- Sinkronisasi daftar klien antar komputer

## 3. Tahapan rilis

| Versi | Isi |
|---|---|
| **1. Email harian** | Login akun, multi akun, unified inbox, kirim dan balas, database lokal terenkripsi |
| **2. Kampanye** | Kontak, impor/ekspor, template, blast dengan antrean, unsubscribe, bounce, backup dan restore |
| **3. Otomatisasi** | Follow-up otomatis, laporan lengkap, bantuan AI, POP3 |

Versi berikutnya baru dimulai setelah kriteria selesai versi sebelumnya terpenuhi (bagian 11).

## 4. Kebutuhan fungsional

Prioritas: **W** = wajib, **S** = sebaiknya ada, **O** = opsional.

### Versi 1: Email harian

#### Akun

| ID | Kebutuhan | Prioritas |
|---|---|---|
| AK-1 | Login Google dan Outlook lewat OAuth di browser bawaan sistem (PKCE). Aplikasi tidak pernah meminta kata sandinya. | W |
| AK-2 | Tambah akun IMAP/SMTP manual: email, kata sandi, server, port, jenis keamanan. | W |
| AK-3 | Yahoo lewat IMAP/SMTP dengan app password dan server terisi otomatis. | W |
| AK-4 | "Tes Koneksi" benar-benar login ke IMAP dan SMTP, lalu menampilkan penyebab gagal yang jelas. | W |
| AK-5 | Hapus akun beserta token dan email lokalnya, setelah konfirmasi. | W |
| AK-6 | Jika login kedaluwarsa, tampilkan tanda pada akun dan tombol login ulang. | W |
| AK-7 | Tanda tangan berbeda untuk tiap akun. | S |
| AK-8 | Nama singkat tiap akun untuk menu akun. Tidak pernah ikut terkirim. | S |

#### Inbox

| ID | Kebutuhan | Prioritas |
|---|---|---|
| IN-1 | "Semua Inbox" menggabungkan semua akun, dengan titik warna penanda akun. | W |
| IN-2 | Folder: Kotak Masuk, Terkirim, Draf, Berbintang, Spam, Sampah, dipetakan ke folder server. | W |
| IN-3 | Sinkronisasi dua arah: status baca, bintang, pindah, dan hapus ikut berubah di server. | W |
| IN-4 | Email baru masuk otomatis (IMAP IDLE, atau cek berkala jika tidak didukung) dengan notifikasi sistem. | W |
| IN-5 | Pencarian offline pada pengirim, subjek, dan isi. | W |
| IN-6 | Filter Semua, Belum dibaca, dan Berlampiran. | W |
| IN-7 | Percakapan dikelompokkan dari header `Message-ID`, `In-Reply-To`, dan `References`. | W |
| IN-8 | Lampiran diunduh saat diminta. File yang bisa dijalankan diberi peringatan. | W |
| IN-9 | Gambar dari internet diblokir sampai pengguna mengizinkan. | W |
| IN-10 | Email yang pernah disinkronkan tetap bisa dibaca saat offline. | W |
| IN-11 | Snooze. | O |
| IN-12 | Pilih banyak percakapan sekaligus untuk ditandai, diberi bintang, dipindah, atau dihapus. | S |
| IN-13 | Hapus dan pindah bisa diurungkan, juga setelah sampai ke server. Hapus permanen tidak bisa, dan selalu meminta konfirmasi. Folder Sampah dibuat di server jika belum ada, supaya menghapus tidak pernah langsung permanen. | S |
| IN-14 | Folder lain di server, termasuk label Gmail, tampil per akun, ikut dicari, dan bisa menjadi tujuan pemindahan. Folder kumpulan seperti "Semua Email" tidak ditampilkan supaya email tidak muncul dua kali. | S |
| IN-15 | Arsip: mengeluarkan email dari Kotak Masuk tanpa menghapusnya. Folder arsip dibuat di server jika belum ada. Di Gmail, arsip berarti email yang tidak ada di Kotak Masuk, Terkirim, atau Draf. | S |
| IN-16 | Folder baru bisa dibuat dari aplikasi, langsung di server email. | S |

#### Menulis dan mengirim

| ID | Kebutuhan | Prioritas |
|---|---|---|
| TL-1 | Tulis, Balas, Balas Semua, Teruskan, dengan CC, BCC, dan lampiran. | W |
| TL-2 | Balasan otomatis memakai akun yang menerima email tersebut, dan akun itu terlihat jelas sebelum dikirim. | W |
| TL-3 | Draf tersimpan otomatis dan tidak hilang saat pindah layar atau aplikasi tertutup. | W |
| TL-4 | Email gagal masuk Kotak Keluar dengan alasan dan tombol coba lagi. | W |
| TL-5 | Email terkirim tersimpan di folder Terkirim server tanpa duplikat. | W |
| TL-6 | Urungkan kirim, bawaan 10 detik. | S |
| TL-7 | Balasan siap pakai: disimpan dengan nama, berformat tanpa gambar, dan disisipkan di posisi kursor. | S |
| TL-8 | Isi email bisa ditulis berformat, sebagai kode HTML dengan pratinjau, atau sebagai teks biasa. Email HTML selalu disertai versi teks, dan script serta formulir tidak ikut dikirim. | W |
| TL-9 | Saran alamat di Kepada, Cc, dan Bcc, dari Kontak dan dari orang yang pernah berkirim email. | S |
| TL-10 | Email biasa bisa dijadwalkan sampai satu tahun ke depan, dibatalkan, atau dikirim lebih awal. Email hanya terkirim selama aplikasi berjalan; jika waktunya terlewat, email dikirim saat aplikasi dibuka lagi. | S |
| TL-11 | Pengingat jika email terkirim belum dibalas setelah beberapa hari. Hilang sendiri saat ada balasan, dan laporan gagal kirim tidak dianggap balasan. | S |

### Versi 2: Kampanye

#### Kontak

| ID | Kebutuhan | Prioritas |
|---|---|---|
| KT-1 | Data kontak: nama, email, perusahaan, telepon, tag, daftar, status, catatan, dan asal izin kontak. | W |
| KT-2 | Impor `.xlsx` dan `.csv` dengan pencocokan kolom, pratinjau, dan laporan baris yang ditolak. | W |
| KT-3 | Email yang sama hanya tersimpan sekali. Saat impor, pengguna memilih lewati atau perbarui. | W |
| KT-4 | Impor **tidak boleh** mengaktifkan kembali kontak yang berhenti langganan atau bounce. | W |
| KT-5 | Ekspor hasil saringan ke `.xlsx` atau `.csv`. | W |
| KT-6 | Status: Aktif, Berhenti langganan, Bounce. | W |
| KT-7 | Riwayat interaksi: email masuk, keluar, dan kampanye yang diterima. | S |
| KT-8 | Segmen tersimpan dari gabungan tag, daftar, status, dan waktu terakhir dihubungi. | S |
| KT-9 | Pengirim email bisa langsung disimpan ke Kontak dari layar baca. | S |
| KT-10 | Pemeriksaan alamat: domain salah ketik dan domain yang tidak menerima email. Yang tidak bisa dipastikan tidak disebut salah. | S |
| KT-11 | Kontak ganda bisa digabungkan setelah dikonfirmasi pengguna. Status berhenti langganan selalu ikut terbawa. | S |

#### Kampanye

| ID | Kebutuhan | Prioritas |
|---|---|---|
| KP-1 | Empat langkah: Penerima, Isi Email, Pengiriman, Tinjau. | W |
| KP-2 | Penerima dipilih dari daftar, tag, atau segmen. Kontak tidak aktif otomatis dikeluarkan dan jumlahnya ditampilkan. | W |
| KP-3 | Template dengan variabel seperti `{{nama}}` dan `{{perusahaan}}`, serta nilai pengganti jika data kosong. | W |
| KP-4 | Tiap email dikirim ke satu penerima, tidak memakai BCC massal. | W |
| KP-5 | Versi teks biasa selalu disertakan bersama versi HTML. | W |
| KP-6 | Kirim tes ke alamat sendiri. | W |
| KP-7 | Pemeriksaan sebelum kirim: SPF, DKIM, DMARC, link berhenti langganan, dan variabel yang kosong. | W |
| KP-8 | Batas harian, jeda antar email, dan jadwal, dengan perkiraan waktu selesai. | W |
| KP-9 | Jeda, lanjutkan, dan batalkan. Pembatalan meminta konfirmasi. | W |
| KP-10 | Berhenti otomatis jika bounce melewati 5% setelah minimal 50 email, atau penyedia menolak karena batas kirim. | W |
| KP-11 | Progres dan log status tiap penerima. | W |
| KP-12 | Editor template drag-and-drop. | S |
| KP-13 | A/B test subjek, dinilai dari balasan. Pemenang hanya disebut jika bedanya cukup jelas. | O |
| KP-14 | Perkiraan risiko spam dari subjek dan isi sebelum kirim, disebut sebagai perkiraan. | S |

#### Unsubscribe dan bounce

| ID | Kebutuhan | Prioritas |
|---|---|---|
| UB-1 | Semua email kampanye punya link berhenti langganan dan header `List-Unsubscribe`, keduanya berupa alamat email (`mailto:`) dengan kode acak. Tidak bisa dimatikan. | W |
| UB-2 | Status berhenti langganan berlaku untuk kampanye dari **semua** akun. | W |
| UB-3 | Permintaan berhenti dibaca dari inbox akun pengirim. Kampanye hanya dimulai dan berjalan jika inbox itu tersinkron dalam 15 menit terakhir. | W |
| UB-4 | Bounce permanen langsung mengubah status kontak. Bounce sementara dicoba lagi maksimal 3 kali. | W |
| UB-5 | Balasan yang meminta berhenti bisa ditandai manual dengan satu klik. | S |

#### Backup

| ID | Kebutuhan | Prioritas |
|---|---|---|
| BK-1 | Backup otomatis harian ke folder pilihan pengguna, terenkripsi dengan password pemulihan. | W |
| BK-2 | Restore di komputer lain memakai password tersebut. Akun perlu login ulang. | W |
| BK-3 | Waktu backup terakhir terlihat, dengan peringatan jika lebih dari 7 hari. | W |
| BK-4 | Pengguna diberi tahu bahwa backup tidak bisa dibuka jika passwordnya lupa. | W |
| BK-5 | Setelah pemulihan tidak ada email yang terkirim sendiri. Kampanye yang belum selesai dijeda, dan antrean email menunggu keputusan pengguna. | W |
| BK-6 | Pemulihan di atas data yang ada tidak menghapus data lama, dan daftar berhenti langganan digabung. | W |

### Versi 3: Otomatisasi

| ID | Kebutuhan | Prioritas |
|---|---|---|
| OT-1 | Follow-up otomatis setelah beberapa hari, berhenti jika penerima membalas, bounce, atau berhenti langganan. | W |
| OT-2 | Laporan kampanye: terkirim, bounce, balasan, berhenti langganan, dan perbandingan antar kampanye. Klik tidak dihitung karena membutuhkan server. | W |
| OT-3 | Open rate hanya sebagai perkiraan, karena pembacaannya sering tidak akurat. | O |
| OT-4 | AI untuk menulis draf dan meringkas. Mati secara bawaan, dan pengguna diberi tahu data apa yang dikirim. | S |
| OT-5 | POP3 untuk akun yang tidak mendukung IMAP. | S |

## 5. Aturan pengiriman kampanye

Ini bagian paling berisiko, jadi perilakunya ditetapkan di sini.

1. Antrean disimpan di database sebelum email pertama dikirim.
2. Status tiap penerima: `menunggu` → `mengirim` → `terkirim`, `gagal`, `dilewati`, atau `tidak pasti`.
3. Status diubah menjadi `mengirim` dan disimpan **sebelum** SMTP dipanggil.
4. Jika aplikasi mati saat status `mengirim`, statusnya menjadi `tidak pasti` dan **tidak dikirim ulang otomatis**. Pengguna yang memutuskan.
5. Tepat sebelum tiap pengiriman, status kontak diperiksa lagi.
6. Batas harian dihitung per akun dari 24 jam terakhir, gabungan semua kampanye dan email biasa.
7. Saat batas tercapai, pengiriman lanjut setelah email tertua berumur 24 jam, jadi sekitar jam yang sama keesokan harinya.
8. Pengiriman hanya berjalan saat komputer menyala dan aplikasi terbuka, termasuk di system tray. Ini harus tertulis di layar Pengiriman dan Tinjau.

**Rumus perkiraan selesai:** (jumlah hari penuh sebelum hari terakhir) + (sisa email hari terakhir × jeda). Contoh: 850 email, batas 500 per hari, jeda 45 detik, mulai 28 Desember 08.30, selesai sekitar 29 Desember 12.52.

## 6. Layar dan desain

Acuan tampilan adalah [docs/desain.md](docs/desain.md), yang dibuat dari desain Google Stitch milik proyek ini. Semua layar sudah punya desain.

| Layar | Versi |
|---|---|
| Semua Inbox | 1 |
| Tulis Email (jendela) | 1 |
| Tambah Akun (jendela) | 1 |
| Pengaturan | 1 |
| Kontak dan impor kontak | 2 |
| Daftar kampanye | 2 |
| Kampanye: Penerima, Isi Email, Pengiriman, Tinjau | 2 |
| Progres kampanye | 2 |
| Laporan | 3 |

### Aturan desain

- Warna, font, dan radius hanya ditulis sebagai token di awal `ui/style.css`. Jangan membuat palet baru.
- Font: Instrument Sans (antarmuka), Red Hat Text (judul), Red Hat Mono (alamat email, kode HTML, dan link), dengan cadangan Segoe UI. Semua dibundel, tanpa CDN.
- Panel kaca di atas latar bercahaya lembut, dengan satu warna aksen jeruk. Gradien hanya untuk latar dan kartu utama. Tanpa ilustrasi hiasan.
- Mode terang dan gelap wajib di semua layar.
- Ukuran jendela minimum 1200 × 700, acuan 1440 × 900.
- Semua layar punya kondisi kosong, memuat, gagal, dan offline.
- Semua fungsi bisa dipakai dengan keyboard, dan kontras teks memenuhi WCAG AA.

## 7. Arsitektur

```
Tampilan (WebView2)
  HTML + Tailwind + JS
        |  perintah dan event Tauri
Inti (Rust)
  akun | sinkronisasi | kirim | kampanye | kontak | backup
        |                          |
SQLite terenkripsi          IMAP / SMTP / OAuth
```

Tampilan tidak pernah berhubungan langsung dengan server email, database, atau kata sandi.

### Pustaka yang diusulkan

Versi dan status pemeliharaannya perlu dicek saat mulai dipasang.

| Kebutuhan | Pustaka |
|---|---|
| IMAP | `async-imap` |
| SMTP dan menyusun email | `lettre` |
| Membaca email | `mail-parser` |
| OAuth | `reqwest`, dengan alur login ditulis sendiri mengikuti RFC 8252 dan PKCE |
| Database | `rusqlite` dengan SQLCipher, pencarian memakai FTS5 |
| Penyimpanan kunci: Windows Credential Manager, dan Secret Service di Linux | `keyring-core` dengan penyimpanan tiap sistem |
| Membersihkan HTML email | `ammonia` |
| Baca dan tulis Excel | `calamine`, `rust_xlsxwriter` |

### Data utama

| Tabel | Isi |
|---|---|
| `accounts` | Jenis, alamat, server, warna, batas harian |
| `folders`, `messages`, `attachments` | Email lokal dan posisi sinkronisasi (`UIDVALIDITY`, UID terakhir) |
| `replies` | Balasan siap pakai |
| `outbox` | Email yang menunggu atau gagal dikirim |
| `contacts`, `lists`, `tags` | Data klien |
| `suppressions` | Alamat yang tidak boleh menerima kampanye. Tetap ada walaupun kontaknya dihapus |
| `templates`, `campaigns` | Isi dan pengaturan kampanye |
| `campaign_recipients` | Status tiap penerima dan kode unsubscribe acak |
| `campaign_events` | Balasan, bounce, dan berhenti langganan |
| `send_log` | Waktu tiap email terkirim, untuk batas harian |

### Tanpa server (diputuskan 27 Desember 2026)

XTMail berjalan di laptop pengguna saja, tanpa hosting atau VPS. Akibatnya:

- Berhenti langganan berjalan lewat email. Link di kaki email membuka email berisi kode acak ke akun pengirim, lalu aplikasi membacanya dari inbox. Penerima harus menekan kirim.
- Bounce dan balasan juga dibaca dari inbox akun pengirim, serta dari spam, arsip, dan folder lain jika aturan di server menaruhnya di sana.
- Permintaan berhenti yang datang saat laptop mati baru diproses saat aplikasi dibuka, sebelum kampanye mengirim lagi.
- Klik tidak bisa dihitung.
- `List-Unsubscribe-Post` (berhenti satu klik) tidak bisa dipakai karena membutuhkan alamat HTTPS yang selalu aktif.

## 8. Keamanan dan privasi

| ID | Aturan |
|---|---|
| KM-1 | Database dienkripsi. Kuncinya disimpan di Windows Credential Manager, atau di GNOME Keyring/KWallet pada Linux. Tanpa penyimpanan kunci itu aplikasi tidak membuka data. |
| KM-2 | Token OAuth dan kata sandi disimpan terenkripsi di database, karena ukuran token bisa melebihi batas Credential Manager. |
| KM-3 | Isi email dibersihkan di Rust, lalu ditampilkan di iframe `sandbox` tanpa izin script. Tidak boleh lewat `innerHTML`. |
| KM-4 | TLS wajib. Sertifikat tidak valid ditolak. "Tanpa enkripsi" hanya tersedia dengan peringatan jelas. |
| KM-5 | Kata sandi, token, dan isi email tidak boleh masuk log. |
| KM-6 | Data email dan kontak tidak dikirim ke server XTMail. |
| KM-7 | Izin Tauri dibuat seminimal mungkin, dengan CSP ketat. |
| KM-9 | Login Google dan Microsoft dilakukan di browser bawaan dengan PKCE. Client ID diisi saat build dan tidak disimpan di Git. |
| KM-10 | Kebijakan privasi tersedia di situs produk sebelum rilis umum, dan menjelaskan data apa yang disimpan serta di mana. |
| KM-11 | Aplikasi bisa dikunci dengan PIN, manual atau otomatis setelah komputer ditinggal. PIN menutup layar dan bukan pengganti enkripsi. |
| KM-8 | Pengguna bisa mencatat asal izin kontak dan menghapus data klien jika diminta, sejalan dengan UU Pelindungan Data Pribadi. |

KM-8 bukan nasihat hukum. Kewajiban pastinya perlu dicek dengan bagian legal.

## 9. Ketentuan penyedia email

Aturan ini bisa berubah. Periksa lagi sebelum rilis.

| Penyedia | Ketentuan | Dampak |
|---|---|---|
| Google | Aplikasi yang belum diverifikasi dibatasi 100 pengguna baru. | Verifikasi wajib selesai sebelum rilis umum, dan bisa makan beberapa minggu. Perlu situs produk, kebijakan privasi, dan alasan memakai izin Gmail penuh. |
| Google | Aplikasi tipe External berstatus "Testing" mendapat refresh token yang kedaluwarsa setelah 7 hari. | Pengguna harus login ulang tiap minggu. Jangan memakai status ini untuk pemakaian harian. |
| Google | Tipe "Internal" hanya untuk akun dalam satu organisasi Google Cloud, dan status "Testing" tidak berlaku. | Tidak dipakai, karena aplikasi untuk umum. Tipe yang dipakai adalah External. |
| Google | Refresh token dengan izin Gmail bisa dicabut saat pengguna mengganti kata sandi Google. | Ditangani dengan tombol login ulang (AK-6). |
| Google | Data Gmail yang disimpan atau lewat di server memerlukan audit keamanan. | Data Gmail tetap di komputer pengguna. Pastikan ke Google saat pengajuan bahwa audit memang tidak diperlukan. |
| Google | Pengirim lebih dari 5.000 email per hari ke Gmail wajib punya SPF, DKIM, DMARC, dan unsubscribe satu klik. | Unsubscribe ada di semua email kampanye, tetapi lewat email, bukan satu klik. Karena itu XTMail tidak memenuhi syarat ini untuk lebih dari 5.000 email per hari. |
| Microsoft 365 | Login SMTP dengan kata sandi dinonaktifkan secara bawaan mulai akhir Desember 2026. | Wajib OAuth. |
| Microsoft | Aplikasi tanpa verifikasi penerbit tampil sebagai "Unverified", dan pengguna kantor bisa diminta persetujuan admin. | Daftarkan aplikasi dengan akun kerja Microsoft Entra, lalu selesaikan verifikasi penerbit sebelum rilis umum. |
| Yahoo | OAuth memerlukan permohonan dan perjanjian. | Mulai dengan app password. |

Akun Gmail atau Outlook hanya untuk kampanye kecil. Volume besar memakai domain sendiri dan layanan SMTP khusus.

## 10. Risiko

| Risiko | Penanganan |
|---|---|
| Akun atau domain diblokir | Batas harian, jeda, berhenti otomatis, dan pemeriksaan SPF/DKIM/DMARC |
| Email terkirim ganda | Aturan antrean di bagian 5 |
| Data klien hilang bersama laptop | Backup otomatis terenkripsi |
| Data setelah backup terakhir hilang jika laptop rusak atau kunci di penyimpanan kunci sistem terhapus | Backup harian (BK-1). Email yang ada di server disinkronkan ulang setelah login |
| Verifikasi Google lama atau ditolak | Mulai dari IMAP/SMTP, dan ajukan verifikasi segera setelah login Google berfungsi |
| Perilaku server IMAP berbeda-beda | Uji pada Gmail, Outlook, Yahoo, dan server cPanel sejak Versi 1 |
| SQLCipher sulit dikompilasi di Windows | Uji kompilasi di minggu pertama |
| Desktop Linux berbeda-beda: tidak semua punya tray, penyimpanan kunci, atau info waktu diam | Jendela diperkecil jika tidak ada tray, pesan jelas jika penyimpanan kunci tidak ada, dan kunci otomatis dihitung dari pemakaian aplikasi |
| Bounce tidak masuk ke inbox pengirim pada SMTP khusus | Tambahkan pembacaan laporan bounce per layanan jika diperlukan |

## 11. Kriteria selesai

### Versi 1

- [ ] Akun Google, Outlook, Yahoo, dan IMAP cPanel bisa login, menerima, dan mengirim.
- [ ] Status baca dan hapus sama dengan yang terlihat di webmail.
- [ ] Balasan dari Semua Inbox selalu memakai akun yang benar.
- [ ] Aplikasi ditutup paksa saat menulis, dan draf tetap ada.
- [ ] Email uji berisi script tidak menjalankan apa pun.
- [ ] File database tidak bisa dibuka tanpa kunci.
- [ ] Installer berjalan di Windows 10 dan 11 yang bersih.
- [ ] Paket `.deb` dan AppImage berjalan di Ubuntu 22.04, Ubuntu terbaru, dan Debian 12 yang bersih.

### Versi 2

- [ ] Impor 10.000 kontak selesai tanpa membekukan tampilan.
- [ ] Aplikasi ditutup paksa di tengah kampanye, lalu lanjut tanpa email ganda.
- [ ] Kontak yang berhenti langganan di akun A tidak menerima kampanye dari akun B.
- [ ] Impor ulang tidak mengaktifkan kontak yang berhenti langganan.
- [ ] Permintaan berhenti dari Gmail dan Outlook asli dikenali dari inbox.
- [ ] Backup berhasil dipulihkan di komputer lain.

### Versi 3

- [ ] Follow-up berhenti setelah penerima membalas.
- [ ] Angka laporan sama dengan jumlah di log penerima.

## 12. Urutan pengerjaan Versi 1

1. Database terenkripsi dan penyimpanan kunci
2. Tambah akun IMAP/SMTP dan Tes Koneksi sungguhan
3. Sinkronisasi inbox dan penyimpanan lokal
4. Membaca email dengan aman, termasuk lampiran
5. Tulis, balas, draf, dan Kotak Keluar
6. Multi akun, Semua Inbox, dan pencarian
7. OAuth Google, lalu Outlook
8. Notifikasi, pengaturan, dan installer
9. Persiapan rilis umum: verifikasi Google dan Microsoft, situs produk dan kebijakan privasi, tanda tangan kode installer, dan pembaruan aplikasi

Setiap langkah harus bisa dijalankan dan diuji sebelum lanjut ke langkah berikutnya.

## 13. Keputusan yang masih terbuka

| No | Pertanyaan | Diperlukan sebelum |
|---|---|---|
| 1 | ~~Dipakai internal atau dijual ke umum?~~ **Diputuskan 27 Desember 2026: untuk umum.** | Selesai |
| 2 | ~~Apakah tim perlu berbagi daftar klien?~~ **Diputuskan 27 Desember 2026: tidak, satu pengguna saja.** | Selesai |
| 3 | Nama produk final? | Pengajuan OAuth dan installer |
| 4 | ~~Domain dan hosting untuk server unsubscribe?~~ **Diputuskan 27 Desember 2026: tanpa server, aplikasi hanya berjalan di laptop pengguna.** | Selesai |
| 5 | Layanan SMTP untuk volume besar? | Versi 2 |
| 6 | Penyedia AI? | Versi 3 |
| 7 | Domain untuk situs produk dan kebijakan privasi? | Pengajuan verifikasi Google |
