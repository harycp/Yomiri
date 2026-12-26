# Panduan Setup Infrastruktur Free Tier & BYO Sync — **yomiri**

`yomiri` berjalan 100% **offline-first** menggunakan SQLite v3 (WAL + FTS5) lokal. Untuk sinkronisasi lintas perangkat, `yomiri` mendukung dua arsitektur resmi tanpa vendor lock-in:

1. **Mode Gateway (`yomiri Cloud`)** mengelola kredensial PostgreSQL, JWT, SMTP, Upstash, Cloudinary dan Backblaze B2 di `crates/yomiri-server`. Jangan sertakan kredensial ini dalam aplikasi klien.
2. **Mode Serverless BYO Direct Drive**: Pengguna dapat menyinkronkan database delta (`yomiri-sync/manifest.json` + TTL lock `.lock`) dan biner buku langsung ke **WebDAV** pribadi, bucket **Backblaze B2 / S3 / MinIO**, atau **Folder Lokal** (OneDrive/Dropbox/Syncthing/NAS) tanpa menjalankan `yomiri-server`. Semua rahasia lokal (token sesi, password WebDAV, S3 secret access key, maupun App Password Gmail pribadi) disimpan di **OS Keyring (`yomiri.vault`)**.

---

## Pemeriksaan sebelum deployment

Gunakan `APP_ENV=production` untuk layanan publik dan `APP_ENV=staging` untuk pengujian integrasi.
Mode pengembangan lokal mengizinkan pengaturan bawaan untuk JWT, cache memori, dan simulasi email.
Simpan rahasia pada pengelola rahasia hosting. Gunakan `.env` hanya di komputer lokal.

- Isi `DATABASE_URL` dengan alamat PostgreSQL dan gunakan TLS untuk database jarak jauh.
- Gunakan dua nilai acak berbeda untuk `JWT_ACCESS_SECRET` dan `JWT_REFRESH_SECRET`. Buat masing-masing dari setidaknya 32 byte acak. Nilai bawaan dan contoh ditolak. Token akses memakai HS256. Token refresh berupa token acak yang disimpan sebagai hash. Mengganti variabel refresh saja tidak mencabut sesi aktif.
- Gunakan masa berlaku positif dalam detik. Nilai standar untuk akses dan refresh masing-masing 900 dan 2592000. Masa berlaku refresh harus lebih panjang.
- Isi `GMAIL_SMTP_USER`, `GMAIL_SMTP_APP_PASSWORD`, `UPSTASH_REDIS_REST_URL` (HTTPS) dan `UPSTASH_REDIS_REST_TOKEN`. Pastikan token Redis dapat menjalankan `GET`, `SET` dan [skrip EVAL](https://upstash.com/docs/redis/sdks/ts/commands/scripts/eval) untuk konsumsi OTP dan pembatasan permintaan. Uji dengan akun staging. Setiap kombinasi email dan tujuan memiliki batas 10 percobaan verifikasi dalam 10 menit.

Untuk memeriksa konfigurasi di PowerShell tanpa membuka port atau mengubah `.env`, jalankan dari root proyek.

```powershell
$previous = $env:APP_ENV
try {
    $env:APP_ENV = 'production'
    cargo run --locked -p yomiri-server --bin api -- --check-config
} finally {
    $env:APP_ENV = $previous
}
```

Pemeriksaan ini memvalidasi konfigurasi lokal. Uji koneksi melalui `/ready` dan uji integrasi di staging sebelum mengarahkan trafik publik.

Jika kunci Cloudinary terekspos, [buat pasangan kunci pengganti](https://cloudinary.com/documentation/ts_how_to_rotate_api_keys_in_the_console) pada environment yang sama. Perbarui `CLOUDINARY_URL` secara privat di setiap Gateway, mulai ulang, uji unggah gambar, lalu nonaktifkan kunci lama dan periksa aktivitas akun. Jangan kirim tangkapan layar yang menampilkan rahasia.

## 1. Database PostgreSQL (`database/migrations/001` – `003`)

- Gunakan PostgreSQL gratis standar (500 MB free tier sudah sangat lega untuk metadata, anotasi, gaya baca, dan statistik) melalui variabel `DATABASE_URL` (dengan optional pool sizing via `sqlx::postgres::PgPoolOptions`).
- Jalankan seluruh migrasi SQL secara berurutan:
  1. `database/migrations/001_initial_schema.sql` — Skema inti autentikasi manual (`users`, `auth_sessions`, `auth_otps`, `user_devices`), perpustakaan (`books`, `shelves`, `collections`), anotasi (`notes`, `bookmarks`, `vocab_words`), progres & statistik (`reading_progress`, `reading_sessions`), serta pengaturan (`user_settings`, `book_style_overrides`).
  2. `database/migrations/002_phase2_annotations_and_styles.sql` — Paritas kolom Phase 2 (`bookmarks.chapter_index/page`, `book_style_overrides.enabled/custom_css`, indeks unik `reading_sessions`, dan tabel `text_rules`).
  3. `database/migrations/003_phase3_sync_parity.sql` — Tombstone soft-delete (`deleted_at`) pada `shelf_books`, `collection_books`, `reading_progress`, `reading_sessions`, `book_style_overrides`; tabel `plugins`; indeks delta `(user_id, updated_at desc)` untuk seluruh 14 entitas tersinkronisasi; serta penghapusan trigger `trg_text_rules_updated_at` agar resolusi LWW mempertahankan timestamp klien secara presisi.
- Seluruh autentikasi dikelola **manual** (Argon2id password hashing + JWT access/refresh token + OTP verifikasi email + manajemen sesi perangkat `GET/DELETE /api/v1/auth/devices`), mendukung deep-link callback `yomiri://auth/callback`.

## 2. Gmail SMTP Gratis (Auth OTP & Dual-Mode Send-to-Kindle)

1. Aktifkan **2-Step Verification** pada akun Google Anda.
2. Buat **App Password** (16 karakter) di halaman keamanan akun Google.
3. **Untuk Gateway Mode**: Isi `GMAIL_SMTP_USER` dan `GMAIL_SMTP_APP_PASSWORD` pada server gateway (`yomiri-server`) untuk pengiriman email OTP (`auth`) dan fitur **Send-to-Kindle** (`POST /api/v1/mail/send-to-kindle`, maks 50 MB per buku, dilindungi rate limiter Upstash Redis).
4. **Untuk Personal SMTP Mode (Tanpa Gateway)**: Pengguna dapat mengisi email Gmail dan App Password pribadi langsung di halaman **Cloud & Sinkronisasi → Kirim ke Kindle (SMTP Pribadi)** di aplikasi desktop; password disimpan terenkripsi di **OS Keyring (`yomiri.vault`)** dan dikirim langsung oleh Rust (`lettre`).

## 3. Upstash Redis + Moka L1 (`HybridCache`)

1. Buat database Redis gratis di Upstash (500.000 commands/bulan, 256 MB).
2. Isi `UPSTASH_REDIS_REST_URL` dan `UPSTASH_REDIS_REST_TOKEN` pada server gateway.
3. `yomiri-server` menggabungkan `moka` L1 in-memory cache + Upstash Redis REST L2 (`HybridCache`) untuk:
   - Penyimpanan OTP sementara (TTL 10 menit).
   - Rate-limiting pengiriman OTP & Send-to-Kindle.
   - Caching hasil lookup metadata buku (`POST /api/v1/books/metadata-lookup` ke OpenLibrary & Google Books, TTL 7 hari). Catatan: klien desktop juga memiliki fallback lookup langsung dari Rust bila Gateway belum dikonfigurasi, dengan unduhan sampul yang divalidasi HTTPS, non-private-IP SSRF guard, batas 5 MB, dan magic bytes gambar.

## 4. Cloudinary Gratis (Penyimpanan Cover Buku & Avatar)

1. Buat akun Cloudinary gratis (25 credits/bulan).
2. Di `.env` milik Gateway, isi `CLOUDINARY_URL` dengan format `cloudinary://API_KEY:API_SECRET@CLOUD_NAME`. Gunakan pasangan kunci dari environment yang sama dan lakukan percent-encoding pada karakter khusus di kredensial. Jangan sertakan path tambahan, query, atau fragmen. Simpan URL ini hanya di server.
   - `CLOUDINARY_UPLOAD_FOLDER` tetap terpisah dan secara bawaan bernilai `yomiri/covers`.
   - Jika `CLOUDINARY_URL` kosong atau tidak ada, server membaca `CLOUDINARY_CLOUD_NAME`, `CLOUDINARY_API_KEY`, dan `CLOUDINARY_API_SECRET`. Jika URL terisi tetapi formatnya salah, server menolak konfigurasi saat dijalankan.
   - Setelah menjalankan ulang Gateway, cek `cloudinaryConfigured` melalui `GET /ready`. Indikator ini memeriksa kelengkapan konfigurasi. Uji unggah sampul untuk memastikan Cloudinary menerima kredensial.
3. `yomiri-server` menerbitkan **Signed Upload Parameters** (`POST /api/v1/media/cloudinary-sign` dengan SHA-256 signature) dan menyimpan konfirmasi metadata cover ke PostgreSQL (`POST /api/v1/media/cover-commit`) agar klien dapat mengunggah cover buku langsung dengan optimasi otomatis (`w_400,c_limit,f_auto,q_auto`).

## 5. Backblaze B2 dan penyimpanan pribadi

1. Buat bucket privat di Backblaze B2. Buat Application Key khusus bucket tersebut dengan izin baca dan tulis. Gunakan Key ID untuk `B2_ACCESS_KEY_ID` dan Application Key untuk `B2_SECRET_ACCESS_KEY`.
2. Isi `B2_BUCKET` dengan nama bucket dan `B2_REGION` dengan wilayah pada [endpoint S3 Backblaze](https://www.backblaze.com/docs/cloud-storage-call-the-s3-compatible-api). Misalnya, `s3.us-west-004.backblazeb2.com` menggunakan wilayah `us-west-004`. `B2_ENDPOINT` boleh berupa nama host atau URL HTTPS tanpa path. Jika kosong, Gateway membentuknya dari wilayah. Simpan kredensial Gateway hanya di server.
3. Jalankan ulang Gateway. `GET /health` menampilkan `binaryStorage=backblaze_b2` dan `GET /ready` melaporkan kelengkapan konfigurasi melalui `b2Configured`. Uji unggah dan unduh buku untuk memeriksa akses. Klien meminta tautan sementara melalui `POST /api/v1/storage/b2-presign-upload` dan `POST /api/v1/storage/b2-presign-download`. Versi lama tetap dapat meminta tautan B2 melalui alamat API sebelumnya. Jika sudah ada buku di penyimpanan lama, salin objek ke B2 dengan kunci yang sama sebelum beralih. Perubahan konfigurasi tidak menyalin data.
4. **BYO Direct Drive Mode (`crates/yomiri-sync`)**: Pengguna dapat memilih salah satu penyimpanan langsung di **Cloud & Sinkronisasi**:
   - **S3 / B2 Direct**: Autentikasi AWS SigV4 langsung dari Rust dengan **S3 Multipart Upload** otomatis untuk file > 8 MiB (dilengkapi auto-abort bila gagal) dan listing `ListObjectsV2`.
   - **WebDAV**: Mendukung Nextcloud/ownCloud/NAS dengan `MKCOL` rekursif, `PROPFIND Depth: 1` XML parser (`quick-xml`), dan streaming 64 KiB `PUT`/`GET`.
   - **Folder Lokal**: Sinkronisasi atomik (`.tmp` → rename) ke folder sinkron OS seperti OneDrive, Dropbox, Google Drive mount, atau Syncthing.
   - Seluruh driver memverifikasi koneksi secara jujur menggunakan siklus **Write → Read & Byte-Verify → Delete**.
