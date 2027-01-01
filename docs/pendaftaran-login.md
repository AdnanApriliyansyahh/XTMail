# Mendaftarkan login Google dan Outlook

Aplikasi perlu Client ID dari Google dan Microsoft. Pendaftarannya memakai akun Anda sendiri. Nama menu di kedua situs bisa sedikit berbeda dari yang tertulis di sini.

## Google

1. Buka <https://console.cloud.google.com> dan buat proyek baru.
2. Di **APIs & Services > Library**, aktifkan **Gmail API**.
3. Di **Google Auth Platform**, isi nama aplikasi dan email dukungan. Pilih jenis pengguna **External**.
4. Di **Data Access**, tambahkan izin `openid`, `email`, `profile`, dan `https://mail.google.com/`.
5. Di **Audience**, tambahkan alamat Gmail yang akan dipakai menguji sebagai **Test users**.
6. Di **Clients**, buat client baru dengan jenis **Desktop app**. Alamat balik tidak perlu diisi.
7. Salin **Client ID** dan **Client secret**.

Selama statusnya "Testing", login kedaluwarsa setelah 7 hari dan hanya Test users yang bisa masuk. Itu cukup untuk menguji.

## Microsoft

1. Buka <https://entra.microsoft.com> dengan akun kerja, lalu masuk ke **App registrations > New registration**.
2. Untuk jenis akun, pilih yang mencakup **organisasi mana pun dan akun Microsoft pribadi**.
3. Untuk Redirect URI, pilih **Mobile and desktop applications** (kadang tertulis "Public client/native") dan isi persis `http://localhost`.
4. Di **API permissions**, tambahkan izin *delegated* `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`, `openid`, `email`, dan `profile`.
5. Salin **Application (client) ID**. Client secret tidak diperlukan, jadi jangan dibuat.

Pada akun kantor, admin Microsoft 365 bisa mematikan SMTP AUTH atau IMAP. Jika begitu, aplikasi menampilkan alasan penolakan dari server, dan admin perlu mengaktifkannya untuk kotak surat tersebut.

## Memasukkannya ke aplikasi

1. Salin `oauth-clients.example.json` menjadi `oauth-clients.json` di folder yang sama.
2. Isi nilainya. Boleh salah satu saja. Tanpa Client ID, Gmail tetap bisa dipakai dengan sandi aplikasi, sedangkan Outlook hanya menampilkan penjelasan.
3. Jalankan `npm run dev`.

File `oauth-clients.json` tidak ikut Git. Client secret Google untuk aplikasi desktop ikut tertanam di aplikasi dan [tidak dianggap rahasia oleh Google](https://developers.google.com/identity/protocols/oauth2/native-app), tetapi tetap jangan disebar.

## Sebelum rilis umum

- **Google:** ajukan verifikasi. Perlu domain sendiri, situs produk, kebijakan privasi, dan penjelasan mengapa butuh izin Gmail penuh: aplikasi ini memakai IMAP dan SMTP, dan keduanya hanya menerima izin `https://mail.google.com/`. Tanyakan juga apakah audit keamanan diperlukan, karena data Gmail tidak pernah lewat server kita.
- **Microsoft:** selesaikan verifikasi penerbit (*publisher verification*).
