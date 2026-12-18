# Panduan Setup Infrastruktur Free Tier & BYO Sync — **haread**

`haread` berjalan 100% **offline-first** menggunakan SQLite v3 (WAL + FTS5) lokal. Untuk sinkronisasi lintas perangkat, `haread` mendukung dua arsitektur resmi tanpa vendor lock-in:

1. **Mode Gateway (`haread Cloud`)**: Seluruh layanan free-tier dikelola lewat **Gateway Server Rust (`crates/haread-server`)** sehingga kredensial infrastruktur (`DATABASE_URL`, `JWT_SECRET`, `GMAIL_SMTP_*`, `UPSTASH_*`, `CLOUDINARY_*`, `R2_*`) tetap aman di sisi server.
2. **Mode Serverless BYO Direct Drive**: Pengguna dapat menyinkronkan database delta (`haread-sync/manifest.json` + TTL lock `.lock`) dan biner buku langsung ke **WebDAV** pribadi, bucket **Cloudflare R2 / S3 / MinIO / Backblaze B2**, atau **Folder Lokal** (OneDrive/Dropbox/Syncthing/NAS) tanpa menjalankan `haread-server`. Semua rahasia lokal (token sesi, password WebDAV, S3 secret access key, maupun App Password Gmail pribadi) disimpan di **OS Keyring (`haread.vault`)**.

---

## 1. Database PostgreSQL (`database/migrations/001` – `003`)

- Gunakan PostgreSQL gratis standar (500 MB free tier sudah sangat lega untuk metadata, anotasi, gaya baca, dan statistik) melalui variabel `DATABASE_URL` (dengan optional pool sizing via `sqlx::postgres::PgPoolOptions`).
- Jalankan seluruh migrasi SQL secara berurutan:
  1. `database/migrations/001_initial_schema.sql` — Skema inti autentikasi manual (`users`, `auth_sessions`, `auth_otps`, `user_devices`), perpustakaan (`books`, `shelves`, `collections`), anotasi (`notes`, `bookmarks`, `vocab_words`), progres & statistik (`reading_progress`, `reading_sessions`), serta pengaturan (`user_settings`, `book_style_overrides`).
  2. `database/migrations/002_phase2_annotations_and_styles.sql` — Paritas kolom Phase 2 (`bookmarks.chapter_index/page`, `book_style_overrides.enabled/custom_css`, indeks unik `reading_sessions`, dan tabel `text_rules`).
  3. `database/migrations/003_phase3_sync_parity.sql` — Tombstone soft-delete (`deleted_at`) pada `shelf_books`, `collection_books`, `reading_progress`, `reading_sessions`, `book_style_overrides`; tabel `plugins`; indeks delta `(user_id, updated_at desc)` untuk seluruh 14 entitas tersinkronisasi; serta penghapusan trigger `trg_text_rules_updated_at` agar resolusi LWW mempertahankan timestamp klien secara presisi.
- Seluruh autentikasi dikelola **manual** (Argon2id password hashing + JWT access/refresh token + OTP verifikasi email + manajemen sesi perangkat `GET/DELETE /api/v1/auth/devices`), mendukung deep-link callback `haread://auth/callback`.

## 2. Gmail SMTP Gratis (Auth OTP & Dual-Mode Send-to-Kindle)

1. Aktifkan **2-Step Verification** pada akun Google Anda.
2. Buat **App Password** (16 karakter) di halaman keamanan akun Google.
3. **Untuk Gateway Mode**: Isi `GMAIL_SMTP_USER` dan `GMAIL_SMTP_APP_PASSWORD` pada server gateway (`haread-server`) untuk pengiriman email OTP (`auth`) dan fitur **Send-to-Kindle** (`POST /api/v1/mail/send-to-kindle`, maks 50 MB per buku, dilindungi rate limiter Upstash Redis).
4. **Untuk Personal SMTP Mode (Tanpa Gateway)**: Pengguna dapat mengisi email Gmail dan App Password pribadi langsung di halaman **Cloud & Sinkronisasi → Kirim ke Kindle (SMTP Pribadi)** di aplikasi desktop; password disimpan terenkripsi di **OS Keyring (`haread.vault`)** dan dikirim langsung oleh Rust (`lettre`).

## 3. Upstash Redis + Moka L1 (`HybridCache`)

1. Buat database Redis gratis di Upstash (500.000 commands/bulan, 256 MB).
2. Isi `UPSTASH_REDIS_REST_URL` dan `UPSTASH_REDIS_REST_TOKEN` pada server gateway.
3. `haread-server` menggabungkan `moka` L1 in-memory cache + Upstash Redis REST L2 (`HybridCache`) untuk:
   - Penyimpanan OTP sementara (TTL 10 menit).
   - Rate-limiting pengiriman OTP & Send-to-Kindle.
   - Caching hasil lookup metadata buku (`POST /api/v1/books/metadata-lookup` ke OpenLibrary & Google Books, TTL 7 hari). Catatan: klien desktop juga memiliki fallback lookup langsung dari Rust bila Gateway belum dikonfigurasi, dengan unduhan sampul yang divalidasi HTTPS, non-private-IP SSRF guard, batas 5 MB, dan magic bytes gambar.

## 4. Cloudinary Gratis (Penyimpanan Cover Buku & Avatar)

1. Buat akun Cloudinary gratis (25 credits/bulan).
2. Ambil `CLOUDINARY_CLOUD_NAME`, `CLOUDINARY_API_KEY`, dan `CLOUDINARY_API_SECRET`.
3. `haread-server` menerbitkan **Signed Upload Parameters** (`POST /api/v1/media/cloudinary-sign` dengan SHA-256 signature) dan menyimpan konfirmasi metadata cover ke PostgreSQL (`POST /api/v1/media/cover-commit`) agar klien dapat mengunggah cover buku langsung dengan optimasi otomatis (`w_400,c_limit,f_auto,q_auto`).

## 5. Cloudflare R2 & BYO Direct Storage Drivers

1. Buat bucket di **Cloudflare R2** (gratis **10 GB storage** dan **0 biaya egress**).
2. Buat R2 API Token (Object Read & Write pada bucket `haread-books`).
3. **Gateway Presigned Mode**: Isi `R2_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY`, `R2_BUCKET`, dan `R2_ENDPOINT` di `haread-server`. Server menerbitkan URL presigned AWS Signature V4 (`POST /api/v1/storage/r2-presign-upload` & `r2-presign-download`) via modul pure-Rust `pkg/storage/r2.rs`.
4. **BYO Direct Drive Mode (`crates/haread-sync`)**: Pengguna dapat memilih salah satu penyimpanan langsung di **Cloud & Sinkronisasi**:
   - **S3 / R2 Direct**: Autentikasi AWS SigV4 langsung dari Rust dengan **S3 Multipart Upload** otomatis untuk file > 8 MiB (dilengkapi auto-abort bila gagal) dan listing `ListObjectsV2`.
   - **WebDAV**: Mendukung Nextcloud/ownCloud/NAS dengan `MKCOL` rekursif, `PROPFIND Depth: 1` XML parser (`quick-xml`), dan streaming 64 KiB `PUT`/`GET`.
   - **Folder Lokal**: Sinkronisasi atomik (`.tmp` → rename) ke folder sinkron OS seperti OneDrive, Dropbox, Google Drive mount, atau Syncthing.
   - Seluruh driver memverifikasi koneksi secara jujur menggunakan siklus **Write → Read & Byte-Verify → Delete**.
