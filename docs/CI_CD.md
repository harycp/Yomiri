# Pipeline Yomiri

```text
feature/* atau fix/* → PR ke develop → PR rilis ke master → Quality Gate → GHCR
```

Kerjakan perubahan di `develop` atau buat branch singkat dari `develop`.
Pertahankan branch `develop` di GitHub setelah rilis. Branch `main` tidak
memicu pipeline. Hanya Gateway Rust yang dipaketkan. Pemilihan hosting,
deployment, migrasi produksi, installer desktop dan APK berada di luar workflow ini.

## Aktivasi pertama

1. Tinjau perubahan lokal di `develop`. Sertakan `Cargo.lock` di root, lockfile pnpm,
   aset email dan seluruh sumber yang dibutuhkan build. Jangan sertakan `.env`.
2. Setelah perubahan disetujui untuk dikirim, push `develop` dan buka PR
   dari `harycp/yomiri:develop` ke `master`. Pastikan GitHub Actions diizinkan
   dan tunggu hingga check **Quality Gate** muncul dan lulus.
3. **Sebelum merge pertama**, buka [Settings → Rules → Rulesets](https://github.com/harycp/yomiri/settings/rules).
   Gunakan **New ruleset → Import a ruleset** dan pilih
   [master.json](../.github/rulesets/master.json). Periksa target `refs/heads/master`,
   sumber check **GitHub Actions**, status **Active**, lalu pilih **Create**.
   Menyimpan file JSON di Git tidak mengaktifkan proteksi.
4. Aktifkan **Allow merge commits** dan matikan **Automatically delete head branches**
   di pengaturan repository. Pastikan tidak ada konflik dan semua percakapan
   review terselesaikan. Gunakan **Create a merge commit** pada PR rilis.
5. Periksa workflow pada commit hasil merge, lalu periksa paket di GHCR.
   Perbarui `develop` dari `master` setelah rilis. Jika tidak ada pekerjaan baru
   di `develop`, cukup lakukan fast-forward ke `origin/master`. Jika sudah ada
   perubahan baru, gabungkan `master` ke `develop` tanpa menulis ulang riwayat.

Ruleset mewajibkan PR yang mutakhir terhadap `master`, memblokir penghapusan
dan force push, serta tidak memberikan bypass. Jumlah persetujuan disetel ke
nol agar pengelola tunggal bisa melakukan merge sendiri. Naikkan ke satu
jika sudah ada reviewer lain. Tinjau perubahan pada workflow dan Dockerfile
dengan cermat sebelum merge.

## Pemeriksaan

[Workflow](../.github/workflows/quality-gate.yml) berjalan pada push ke
`develop` dan `master`, PR ke keduanya, serta pemicu manual untuk validasi.

| Job | Yang diperiksa |
| --- | --- |
| Branch policy | PR ke master harus berasal dari develop di repository yang sama. Push master harus cocok dengan SHA hasil merge PR tersebut di API GitHub. |
| Rust | rustfmt dan Clippy ketat pada Gateway, jscpd maksimum 3%, cargo-deny pada grafik dependensi Gateway, tes crate bersama, tes arsitektur dan laporan LCOV Gateway. |
| UI | Instalasi dengan lockfile beku, TypeScript dan build produksi Vite. |
| Container | Migrasi pada PostgreSQL 16 sementara, build image Linux AMD64, lalu respons /health dan koneksi database melalui /ready. |
| Quality Gate | Semua job di atas harus berhasil. Job yang dilewati atau dibatalkan menggagalkan gate. |

Cargo-deny melaporkan status pemeliharaan dependensi sebagai peringatan.
Kerentanan, batasan dependensi dan sumber yang dilarang tetap menggagalkan
pemeriksaan Gateway. Audit semua crate dapat dijalankan terpisah dengan
`cargo deny --locked check advisories bans sources`. Cakupan baris dilaporkan
di ringkasan workflow dan artefak LCOV selama tujuh hari. Tetapkan ambang
setelah tersedia pengukuran awal dari runner Linux.

## Publikasi ke GHCR

Hanya event push ke `master` milik `harycp/yomiri` setelah merge yang dapat
mencapai job publikasi. Job ini memeriksa kembali HEAD dan label revisi
pada image hasil pengujian, lalu menggunakan izin `packages: write` dari
`GITHUB_TOKEN`. Job publikasi tidak checkout kode atau membangun ulang image.
PR, push ke `develop`, tag Git, dan pemicu manual tidak memublikasikan image.

- `ghcr.io/harycp/yomiri-server:sha-<SHA lengkap>` menandai commit rilis.
- `ghcr.io/harycp/yomiri-server:master` mengikuti publikasi terakhir yang berhasil.

Untuk deployment kelak, gunakan digest `ghcr.io/harycp/yomiri-server@sha256:…`
dari ringkasan job agar versi yang dijalankan dapat direproduksi atau
dikembalikan. Image mengekspor port 8080 dan berjalan sebagai UID 65532.
Sediakan konfigurasi dan semua rahasia produksi, termasuk kedua kunci JWT,
melalui pengelola rahasia runtime sesuai [panduan infrastruktur](INFRASTRUCTURE_SETUP.md).
CI tidak memerlukan kredensial produksi. Jika paket sudah ada dan publikasi
ditolak, periksa akses Actions repository ke paket tersebut.
