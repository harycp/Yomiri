# Audit kesiapan produksi Yomiri v0.6.0

**Tahap 7 sedang diverifikasi. Rilis stabil ditunda.** Periksa Quality Gate untuk SHA kandidat di develop. Pengujian enam jam dan upgrade Android dengan kunci resmi ditangani pemilik perangkat.

## Perbaikan Tahap 1 · Integritas ZIP dan HDZ

Bagian temuan di bawah mempertahankan hasil audit awal. Hasil pengujian setelah perbaikan dicatat secara terpisah di sini. Gunakan pustaka uji terisolasi saat mengulang pemeriksaan.

| ID | Perubahan | Bukti regresi |
| --- | --- | --- |
| A01 | [Inventaris](../crates/yomiri-storage/src/snapshot/inventory.rs) dibuat dari salinan SQLite yang masuk arsip. ZIP baru membedakan snapshot dan cadangan penuh. Validasi mencocokkan nama, ukuran dan sidik isi yang tersedia, mencatat SHA-256 kumpulan berkas saat ekspor, lalu memeriksanya sebelum pemulihan | Buku hilang, isi berubah dengan ukuran sama, isi terpotong, berkas lama bernama sama di tujuan, pustaka kosong, buku tanpa unduhan, snapshot dan ZIP lama. Kegagalan validasi tidak membuat direktori kamus di tujuan |
| A02 | [Penulisan arsip](../crates/yomiri-storage/src/vault.rs#L304) menggunakan berkas sementara di direktori tujuan, menyelesaikan ZIP dan menyinkronkannya sebelum penggantian. [Penyalinan dokumen](../apps/desktop/src/lib.rs#L422) hanya menulis ke dokumen kosong melalui deskriptor yang dibuka tanpa pemotongan | Kunci Windows pada sumber atau tujuan, galat ruang habis dan tulis nol yang disimulasikan, direktori terkelola, penulisan pendek, tujuan hanya baca dan dokumen yang sudah berisi data |
| A03 | [Ekspor tinta](../crates/yomiri-storage/src/notes_repo.rs#L356) menolak baris aktif yang rusak, tidak memiliki coretan, atau menggandakan halaman. Nomor yang ditampilkan dimulai dari satu | Tinta rusak di halaman 49 menghentikan ekspor dan mempertahankan arsip lama. Dua halaman valid tetap sama setelah diimpor ulang dan halaman yang sudah dihapus tidak muncul lagi |

**Hasil lokal Tahap 1.** Enam dari delapan tes integrasi awal gagal sebelum perbaikan. Setelah perbaikan dan perluasan cakupan, 11 tes integrasi arsip, satu tes simulasi kegagalan penulisan dan dua tes penyalinan dokumen lulus. Total rangkaian Rust di Windows mencapai 157 lulus, 0 gagal dan 7 diabaikan. Clippy lulus untuk workspace, host Windows dan pustaka Android ARM64.

**Cara mengulang** — Jalankan dari akar proyek dengan dependensi Cargo tersedia.

```sh
cargo test --locked -p yomiri-storage --test archive_integrity
cargo test --locked -p yomiri-storage vault::tests
cargo test --locked -p yomiri-desktop --lib backup_document_tests
```

[Pengujian integrasi](../crates/yomiri-storage/tests/archive_integrity.rs) juga dijalankan oleh [job Windows](../.github/workflows/quality-gate.yml#L102) agar kasus penguncian Windows tidak terlewat di CI Linux.

**Batas kompatibilitas.** ZIP lama yang tidak memiliki penanda jenis diperiksa berdasarkan database dan berkas lokal wajib. Snapshot lama tanpa buku lokal tidak dapat dibedakan secara pasti dari ZIP lama kosong. Arsip lama tanpa sidik isi hanya dapat diperiksa berdasarkan nama dan ukuran yang tersedia. Pemeriksaan SHA-256 pada arsip baru mendeteksi perubahan isi buku terhadap penanda yang disimpan. Gunakan arsip dari sumber tepercaya.

**Verifikasi Android yang tersisa.** Pengujian lokal menggunakan deskriptor berkas, tanpa penyedia dokumen fisik. Pilih dokumen baru untuk ZIP dan HDZ pada perangkat, buka kembali hasilnya di pustaka uji lain, lalu uji pembatalan, tujuan yang sudah berisi data dan ruang terbatas. Periksa bahwa kegagalan tidak menampilkan pesan sukses dan arsip lama tetap identik. Penyedia yang menolak akses baca-tulis memerlukan tujuan lokal lain. Salinan baru yang terputus bisa tersisa sebagian. Cadangan pengaman otomatis hanya memuat database. Pertahankan salinan pustaka terpisah selama verifikasi.

## Perbaikan Tahap 2 · Posisi baca dan pergantian pustaka

| ID | Perubahan | Bukti regresi |
| --- | --- | --- |
| A04 | [Pemeriksaan simpan](../apps/ui/src/store/useYomiriStore.ts) menunggu posisi baca dan dengar, tinta, draf, aktivitas, preferensi global dan gaya buku. [Koordinator](../apps/ui/src/store/restoreLibrary.ts) menolak pemulihan saat buku masih terbuka atau operasi lain masih aktif. [Sesi](../apps/ui/src/lib/librarySession.ts) menahan penutupan jendela saat pemulihan dan menolak IPC dari tampilan lama selama pergantian | Penghapusan tinta, posisi dan draf gagal disimpan. Pemulihan tertahan sampai penyimpanan berhasil. ID buku sama dan berbeda, pembatalan, kegagalan pemulihan, draf yang datang saat antrean lain menunggu, penutupan ganda dan penundaan pemasangan pembaruan diuji |
| A05 | [Penulis posisi](../apps/ui/src/lib/readingProgress.ts) menempatkan setiap percobaan ulang di antrean buku yang sama dengan penulisan biasa. Urutan tindakan menentukan posisi terakhir | Penulisan pertama gagal dan percobaan kedua ditahan. Urutan 48 → 49 berakhir di 49 dan 49 → 12 berakhir di 12. Keempat tes tambahan gagal pada implementasi awal |
| A07 | Setelah snapshot atau ZIP berhasil dipulihkan, tampilan lama tetap terkunci sampai WebView dimuat ulang. Aplikasi membaca ulang pengaturan, rak, font, buku dan posisi sebelum mengizinkan interaksi | Chrome menjalankan navigasi ulang dengan IPC simulasi. Setelah hanya target baca diubah dan tampilan dibuka ulang, tema, bahasa serta ukuran huruf dari cadangan tetap benar. SQLite nyata mempertahankan identitas, konfigurasi integrasi dan waktu penguncian tujuan |

**Cara mengulang** — Jalankan pengujian dengan dependensi lokal dan Chrome tersedia.

```sh
node --test apps/ui/tests/readingProgress.test.mjs apps/ui/tests/librarySession.test.mjs
node apps/ui/tests/resources.browser.mjs
cargo test --locked -p yomiri-storage --test archive_integrity
```

**Bukti lokal Tahap 2.** Sebanyak 150 tes Node dan 60 tes Rust untuk penyimpanan lulus. Satu tes Rust diabaikan. Build produksi UI, Clippy penyimpanan, kebijakan offline, rustfmt dan pengujian Chrome pada empat lebar lulus.

**Uji Tauri Windows.** Dua proses debug menggunakan identitas aplikasi uji, vault terpisah, WebView2 dan IPC asli. Skrip sementara mengimpor TXT sintetis, menyimpan halaman 12, tema terang, huruf 25 px dan target 20 menit, lalu membuat snapshot. Setelah menjadwalkan halaman 50 dan mengganti tampilan menjadi sepia 16 px, skrip memulihkan snapshot lewat koordinator aplikasi. WebView memuat ulang halaman 12 dan pengaturan cadangan. Setelah target diubah menjadi 45 menit dan pemeriksaan simpan sebelum tutup berhasil, proses dihentikan. Proses kedua membuka kembali buku di halaman 12, tema terang, huruf 25 px dan target 45 menit. Skrip memanggil koordinator langsung, tanpa mengklik tombol jendela atau menjalankan penginstal.

**Batas dan verifikasi lanjutan.** Periksa pemilih ZIP asli, tombol tutup Windows, tombol kembali Android dan pemasangan pembaruan pada kandidat rilis. Periksa posisi setelah membatalkan pemulihan lalu menutup aplikasi. Saat ruang habis, pastikan pemulihan dan pembaruan tertahan. Sediakan ruang dan ulangi. Risiko interupsi daya di tengah penggantian berkas ZIP tetap dicatat di A08.

## Perbaikan Tahap 3 · A06 · App Lock saat aplikasi dibuka

[Tampilan awal](../apps/ui/src/App.tsx) menunggu status sebelum memasang komponen pustaka. Selama pemeriksaan, daftar buku, kutipan, pembaca, pintasan dan proses pemuatan pustaka belum berjalan. Hasil yang sah membedakan kunci nonaktif, kunci manual, permintaan verifikasi dan akses setelah verifikasi. Jika pemeriksaan gagal atau melebihi 10 detik, aplikasi tetap terkunci. **Coba lagi** memulai pemeriksaan baru. Jawaban yang terlambat dari percobaan sebelumnya diabaikan.

[Host](../apps/desktop/src/ecosystem.rs) membedakan perangkat yang belum mengatur kunci dari konfigurasi tersimpan yang rusak. Jika kunci aktif, kesalahan [penyimpanan kredensial](../apps/desktop/src/keyring_vault.rs), hash hilang atau format hash rusak menghentikan pemeriksaan. Verifikasi, perubahan dan penonaktifan kunci membutuhkan hash yang dapat dibaca. Kegagalan verifikasi tidak membuka pustaka.

**Bukti lokal.** Tiga tes Rust menggunakan konfigurasi sintetis dan penyedia hash tiruan. [Uji Chrome](../apps/ui/tests/lock.browser.html) memasang komponen App dengan IPC simulasi dan penghitung pemuatan pustaka. Uji mencakup respons lebih lambat dari splash, batas waktu, percobaan ulang, hasil lama, kegagalan layanan, status tidak lengkap, verifikasi gagal lalu berhasil, kunci manual dan kunci nonaktif.

```sh
cargo test --locked -p yomiri-desktop --lib lock_status_tests
node apps/ui/tests/resources.browser.mjs
```

**Batas bukti.** Uji ini memeriksa kendali akses pada tampilan awal. Uji ulang pada profil Windows dan perangkat Android khusus pengujian, termasuk saat penyimpanan kredensial tidak tersedia lalu pulih. Pastikan buku dan kutipan tidak muncul saat menunggu. Hash yang hilang permanen tidak dapat dibuat kembali oleh tombol coba lagi. Pengujian tidak menghapus atau mengubah kredensial pengguna.

## Tahap 4 · Ketahanan dan pemeriksaan sebelum merge

**Regresi lokal.** Sebanyak 150 tes Node dan 145 tes Rust workspace di luar host lulus. Lima tes Rust diabaikan. Uji pustaka sintetis memulihkan 1.000 rekaman buku, termasuk satu buku lokal dengan 100 halaman tinta. Setelah pustaka ditutup dan dibuka kembali, jumlah rekaman dan tinta pada buku dengan ID asal tetap sesuai. Clippy penyimpanan dan host Android ARM64, rustfmt, build UI, kebijakan offline dan pemeriksaan whitespace lulus. Vite masih memperingatkan ukuran beberapa berkas hasil build.

| ID | Perubahan | Bukti dan batas |
| --- | --- | --- |
| A08 | [Jurnal pemulihan](../crates/yomiri-storage/src/snapshot/recovery.rs) dipublikasikan sebelum perubahan berkas. ID transaksi ikut masuk dalam penggantian database SQLite. Saat pustaka dibuka kembali, ID yang cocok mempertahankan versi baru. Jika belum cocok, berkas lama dikembalikan dan tambahan baru dibuang. Penguncian berkas mencegah dua pemulihan bersamaan | Proses anak berhenti tanpa pembersihan pada enam titik, dari penerbitan jurnal sampai sesudah commit, serta saat rollback. Pustaka dibuka ulang dua kali per kasus. Kegagalan SQLite akibat transaksi tujuan yang aktif juga diuji. Uji ini tidak menyimulasikan hilangnya daya atau cache tulis perangkat |
| A09 | [HDZ](../crates/yomiri-storage/src/package_hdz.rs) memeriksa anggaran entri dan metadata, menyalin biner bertahap ke berkas sementara di volume tujuan dan memeriksa jumlah byte aktual. Publikasi tanpa menimpa berkas yang sudah ada dilakukan menjelang commit | Uji putar balik 32 MiB, JSON melebihi batas, input terpotong atau terlalu panjang, tujuan tulis terbatas dan integritas pustaka tujuan. Ruang penyimpanan fisik tidak sengaja dipenuhi |
| A10 | Penggeser memakai angka mulai dari satu, nama terjemahan dan deskripsi halaman atau bagian beserta jumlah total. Indeks internal tetap mulai dari nol | Pohon aksesibilitas Chrome pada lebar 320, 390, 820 dan 1280 piksel. Panah kanan lalu kiri berpindah 1 → 2 → 1 dengan fokus tetap pada kontrol. Narrator dan TalkBack belum diuji |
| A11 | [Quality Gate](../.github/workflows/quality-gate.yml) kini menunggu kompilasi APK ARM64 tanpa tanda tangan dan pemeriksaan manifest. CI dan rilis memakai [skrip build yang sama](../.github/scripts/build-android-unsigned.sh). Job PR tidak menerima rahasia penandatanganan | Parsing YAML, sintaks Bash, dependensi job, kompilasi Kotlin release dan manifest gabungan lokal diperiksa. Verifikasi isi APK hasil runner Linux masih menunggu GitHub Actions |

**Pengukuran tambahan.** Pada Chrome headless, lebar 390 piksel dan DPR 3, PDF sintetis 240 halaman melayani 200 perpindahan. Waktu diukur dari perintah navigasi sampai indeks aktif dan lapisan teks siap, dengan polling 50 ms. Tiap kelompok berisi 50 perpindahan. Median berturut-turut 52,7 / 53,7 / 53,2 / 53,5 ms dan p95 107,1 / 59,3 / 56,9 / 56,8 ms. Sampel heap JavaScript 24 / 25 / 39 / 28 MiB. Hasil ini tidak mengukur waktu gambar selesai, total memori proses atau pemakaian baterai.

**Cara mengulang** di PowerShell dari akar proyek.

```powershell
cargo test --locked -p yomiri-storage
$env:YOMIRI_PDF_STEPS = '200'
node apps/ui/tests/resources.browser.mjs
Remove-Item Env:YOMIRI_PDF_STEPS
```

**Kriteria perangkat yang masih terbuka.** Gunakan perangkat yang sama untuk v0.5.0 dan kandidat v0.6.0 dengan pustaka uji yang sama. Catat model, OS, RAM, waktu buka dingin, CPU, memori proses dan baterai awal, tiap jam dan akhir selama 6–12 jam. Ulangi navigasi pada EPUB, PDF digital dan pindaian, komik dan dokumen vektor. Periksa posisi dan anotasi setelah rotasi, mode pesawat, perpindahan aplikasi, kunci layar serta interupsi audio. Catat kegagalan dokumen rusak dan cek bahwa buku berikutnya tetap bisa dibuka. Verifikasi penggeser dengan Narrator dan TalkBack. Belum ada perangkat Android terhubung pada uji ini.

## Tahap 5 · A12 · Pemisahan penyimpanan, pemulihan dan siklus hidup

| Bagian | Tanggung jawab setelah pemisahan |
| --- | --- |
| [Posisi baca](../apps/ui/src/components/reader/useReadingProgress.ts) | Mengukur posisi setelah tata letak siap, menjaga jangkar saat profil berubah dan menyelesaikan pengukuran sebelum tab dilepas. Antrean per buku tetap di `readingProgress.ts` |
| [Koordinasi penyimpanan](../apps/ui/src/lib/librarySaves.ts) | Menjalankan simpan latar belakang sesuai kebutuhan dan menunggu seluruh penulis untuk tutup, pemulihan dan pembaruan. Penulis yang gagal secara sinkron tetap memberi kesempatan penulis lain menyelesaikan tugas |
| [Akses awal](../apps/ui/src/components/security/StartupAccessGate.tsx) dan [siklus hidup](../apps/ui/src/store/useLibraryLifecycle.ts) | Memeriksa akses sebelum pustaka dipasang, menangani kehilangan fokus, perpindahan ke latar belakang dan penutupan jendela Windows |
| [Arsip di host Rust](../apps/desktop/src/archives.rs) | Sebelas perintah snapshot, ZIP dan HDZ tetap memakai nama, parameter UI dan tipe hasil sebelumnya. Snapshot dan ZIP memakai satu pemeriksaan sinkronisasi, sesi buku dan pencabutan izin. Salinan sementara untuk pratinjau HDZ Android dipertahankan sampai impor sukses, pratinjau berikutnya atau akhir sesi |

**Pengujian.** [Tes koordinasi](../apps/ui/tests/librarySaves.test.mjs) memeriksa kegagalan saat pengukuran, penulis yang belum selesai dan perubahan yang datang selama penutupan. Chrome memeriksa penyimpanan halaman 49 dan kembalinya pembaca ke halaman 1 pada empat lebar, perubahan profil yang cepat, pemulihan setelah gagal simpan, App Lock dan pemulihan pustaka. Pengujian berkas sementara menggunakan direktori uji. Pemilih dokumen Android asli masih perlu diverifikasi di Tahap 6.

**Batas perubahan.** Pemisahan berfokus pada alur yang berisiko terhadap data. Navigasi, tata letak dan interaksi pembaca masih berada di komponen utama. Pemetaan modul ada di [arsitektur](ARCHITECTURE.md#saving-and-recovery-in-060).

## Tahap 6 · Kinerja dan ketahanan perangkat

**Status sementara, 1 Januari 2027.** Pengujian lokal menggunakan data sintetis. Uji ketahanan belum dinyatakan lulus.

### Android fisik

Samsung SM-M526BR, Android 13, SM7325 ARM64, RAM terdeteksi 7.540.864 KiB. Baterai 8–12% selama pengujian awal dengan pengisian USB. APK debug terpisah `app.yomiri.reader.qa6` memakai kode kerja v0.6.0. Gradle lokal semula memakai metadata lama 0.1.1 dari proyek hasil generate. Pengukuran awal ini tidak memvalidasi paket rilis atau jalur pembaruan aplikasi utama.

- Impor TXT, PDF digital, PDF gambar, CBZ dan PPTX berhasil. Pembaca menampilkan teks, kanvas, gambar komik dan teks SVG. PDF dengan tabel referensi rusak ditolak. SHA-256 setiap berkas sintetis diperiksa setelah transfer.
- Android melaporkan waktu mulai aktivitas 1.765 ms saat pertama dibuka, 88 ms saat kembali dari latar belakang dan 708 ms setelah proses dihentikan. Waktu ini tidak mencakup kesiapan isi buku.
- PDF digital 60 halaman menyimpan halaman 49 dengan indeks 48. Setelah berpindah ke layar utama, kembali ke aplikasi, menghentikan proses dan membuka buku lagi, teks halaman 49 muncul. Pada 30 lompatan lewat slider sampai teks tujuan terlihat, median 34 ms, p95 51 ms dan p99 57 ms.
- PSS proses aplikasi 148.821 KiB di pustaka kosong, 171.771 KiB saat PDF dibuka, lalu 186.764 KiB setelah berpindah antarformat dan restart. Sampel lintas proses ini tidak mengukur tren kebocoran atau seluruh memori renderer WebView.
- Uji TXT menemukan nama berkas internal sebagai judul bab. Parser kini memakai judul pustaka untuk judul bawaan, mengamankan HTML dan mempertahankan judul bab asli. Tes regresi Rust mencakup daftar isi, metadata bagian, HTML dan judul yang mengandung markup. Setelah pembaruan QA ke versionName 0.6.0, judul “Island” tampil benar dan posisi PDF 49 tetap tersimpan.

### Windows dan Chrome

Victus by HP Gaming Laptop 15-fa0xxx, Windows 11 build 26300, i5-12500H, RAM 16.052 MiB, tersambung daya. Chrome headless 159.0.8154.113 dengan profil baru, 390 × 820, DPR 2. Kedua versi menggunakan PDF sintetis 240 halaman dengan SHA-256 `54b0852b6ffde5788029617fc75ee0f88427ec9e3734a45b7cd6fb1c0485a750`. Pengukuran 200 lompatan dimulai dari aksi navigasi sampai kanvas dan lapisan teks baru terlihat. Sampel awal yang dapat menghitung ulang teks lama pada v0.5.0 dikeluarkan. Waktu buka termasuk server pengembangan dan pemuatan modul. Working set menjumlahkan proses Chrome sesi uji dan dapat menghitung halaman memori bersama lebih dari sekali. Angka ini tidak mengukur WebView2 produksi.

| UI | Buka (ms) | Median (ms) | p95 (ms) | p99 (ms) | Working set akhir (MiB) | CPU kumulatif proses hidup (s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| v0.5.0 | 4.368,2 | 59,8 | 90,4 | 98,3 | 898,1 | 49,92 |
| v0.6.0 lokal | 6.142,5 | 75,1 | 103,4 | 128,4 | 894,4 | 52,89 |

Selisih p95 sebesar 13 ms perlu ditelusuri lagi pada beberapa putaran terisolasi. Satu pasangan pengukuran dengan beban latar belakang belum cukup untuk menyimpulkan penyebabnya.

Pemeriksaan offline lewat emulasi Chrome mempertahankan halaman 49 saat rotasi viewport, tab disembunyikan dan ditampilkan lagi, lalu berhasil ke halaman 50. Pemeriksaan empat lebar layar, pemulihan, App Lock, OCR, interupsi suara sintetis serta tes Rust workspace di luar host lulus. Uji Rust mencakup 1.000 buku, 100 halaman tinta dan kegagalan penulisan.

```powershell
node apps/ui/tests/resources.browser.mjs --extended
node apps/ui/tests/endurance.browser.mjs --lifecycle
node apps/ui/tests/endurance.browser.mjs --baseline
node apps/ui/tests/endurance.browser.mjs
$env:YOMIRI_SOAK_MINUTES = "360"
$env:YOMIRI_LOG = "$env:TEMP/yomiri-soak.jsonl"
node apps/ui/tests/endurance.browser.mjs
```

Uji enam jam dimulai 20.46 WIB di Chrome dengan satu perpindahan per lima detik. Sampel 60 perpindahan mencapai halaman 61 dengan satu kanvas dan heap JS 10 MiB. Periksa entri akhir `pass`, durasi aktif dan entri `gap` sebelum mengambil kesimpulan. Jeda lebih dari satu menit tidak dihitung. Uji singkat berjalan bersamaan sehingga waktu pemrosesan dapat berubah.

**Masih terbuka.** Sesi panjang dan tren memori, rotasi fisik, mode pesawat, kehilangan fokus audio Android, daya tanpa pengisian, serta perbandingan aplikasi native dengan v0.5.0 pada perangkat dan buku yang sama. Pengaturan sistem ponsel tidak diubah.

### Optimasi pembaca PDF dan pengujian ulang

Pengukuran tambahan menghitung penetapan lebar positif pada kanvas PDF utama. Angka ini menggambarkan perubahan ukuran buffer, bukan jumlah alokasi GPU. Sebelum optimasi ada 282 penetapan untuk halaman awal dan 200 lompatan. Ukuran lama bisa memicu render ulang ketika orientasi halaman berubah. Tinggi sementara juga bisa memunculkan scrollbar dan mengubah lebar area baca.

- [Viewer PDF](../apps/ui/src/components/reader/PdfCanvasViewer.tsx) menghitung skala dari halaman tujuan. Ukuran sementara mengikuti mode fit. Pada tampilan tunggal, kanvas berukuran sama dipakai kembali setelah piksel dan status grafis direset. Render yang gagal atau dibatalkan sebelum gambar selesai melepaskan buffer. Tinta tetap memiliki identitas per halaman. Geometri seleksi dan sorotan hanya digunakan untuk halaman aktif.
- Permintaan awal teks berjalan bersamaan dengan gambar. Lapisan teks menunggu gambar berhasil. Perpindahan cepat membatalkan permintaan lama. Indikator pemuatan baru muncul setelah 180 ms. Penyimpanan sampul tidak memulai ulang sesi PDF.
- [Persiapan halaman](../apps/ui/src/lib/pdfRetention.ts) dimulai setelah 450 ms pada navigasi berurutan dalam tampilan tunggal. Hanya metadata satu halaman berikutnya yang diminta, atau dua jika RAM yang dilaporkan minimal 8 GiB dan batas retensi minimal dua. RAM terlapor sampai 2 GiB, retensi nol, lompatan jauh, tab ditangguhkan dan aplikasi tersembunyi menonaktifkan persiapan. Arahan pelepasan sumber daya membatalkan antrean berikutnya. Tidak ada kanvas spekulatif atau OCR otomatis.
- Panel studi, tipografi, koreksi PDF, editor catatan dan RSVP dimuat sesuai kebutuhan. Uji interaksi menemukan penundaan jika kontrol audio dan kamus dimuat terpisah. Keduanya tetap tersedia sejak awal.
- [Tes browser](../apps/ui/tests/endurance.browser.mjs) memeriksa jumlah perubahan ukuran kanvas pada setiap sampel. Untuk Chrome yang mendukung reset, urutan standar membutuhkan 81 penetapan termasuk halaman pertama. Browser tanpa reset memakai jalur pelepasan buffer. Mode `--lifecycle` menambahkan penanda teks dan warna pada PDF uji agar halaman lama yang tertinggal bisa dideteksi setelah rotasi viewport, kembali dari latar belakang, navigasi offline dan lompatan bertubi-tubi. Mode `--sequential` memberi jeda 650 ms untuk menguji persiapan halaman berurutan.

**Perbandingan ulang di Windows.** Empat putaran untuk tiap mode menggunakan urutan v0.5.0, lokal, lokal, v0.5.0 dan profil Chrome baru setiap kali. Setiap putaran memuat PDF yang sama dan melakukan 200 lompatan dengan langkah 59 modulo 240. Waktu CPU di sini adalah selisih jumlah detik CPU proses Chrome yang hidup antara sampel pertama dan terakhir. Angka dapat berubah saat proses keluar. Waktu buka dihitung dari navigasi halaman uji sampai teks pertama siap. Tidak ada kompilasi aplikasi lain selama putaran. Uji ketahanan awal tetap berjalan di latar belakang. Ini pengukuran lokal, bukan hasil CI atau bukti performa WebView native.

**Mode pengembangan** menggunakan Vite dan React development. Profil CPU lokal menunjukkan banyak sampel di fungsi pembentukan elemen JSX development.

| Urutan | UI | Buka (ms) | Median (ms) | p95 (ms) | p99 (ms) | Lebar kanvas disetel | Memori akhir (MiB) | CPU selama navigasi (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | v0.5.0 | 4604 | 62,4 | 97,8 | 104,8 | 282 | 897,3 | 40,72 |
| 2 | v0.6.0 lokal | 4427 | 70,8 | 99,6 | 104,1 | 81 | 817,1 | 32,14 |
| 3 | v0.6.0 lokal | 2070 | 76,2 | 99,9 | 110,4 | 81 | 815,2 | 37,2 |
| 4 | v0.5.0 | 4331 | 55,2 | 92,9 | 112 | 282 | 902,6 | 39,66 |

**Bundle produksi** memakai build Vite untuk entri pengujian yang sama dan server pratinjau lokal. Kompilasi selesai sebelum pengukuran dimulai. Folder sementara dibersihkan setelah uji. Perintah dari root proyek memakai Node 24 dan Chrome. Jalankan di proses PowerShell baru agar variabel uji ketahanan tidak terbawa.

```powershell
node apps/ui/tests/endurance.browser.mjs --production --baseline
node apps/ui/tests/endurance.browser.mjs --production
node apps/ui/tests/endurance.browser.mjs --production
node apps/ui/tests/endurance.browser.mjs --production --baseline
```

| Urutan | UI | Buka (ms) | Median (ms) | p95 (ms) | p99 (ms) | Lebar kanvas disetel | Memori akhir (MiB) | CPU selama navigasi (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | v0.5.0 | 1004 | 19,1 | 26,7 | 31,5 | 282 | 799,1 | 20,57 |
| 2 | v0.6.0 lokal | 836 | 15,4 | 21,4 | 23,3 | 81 | 747,4 | 10,64 |
| 3 | v0.6.0 lokal | 940 | 19,1 | 24,6 | 29,8 | 81 | 778,6 | 17,78 |
| 4 | v0.5.0 | 956 | 19,5 | 30 | 37,6 | 282 | 787,8 | 28,7 |

**Interpretasi.** Dalam dua pasang uji, kedua bundle produksi v0.6.0 memenuhi target sementara median ≤ 50 ms, p95 ≤ 80 ms dan p99 ≤ 100 ms. Memori akhir dan waktu CPU terukur lebih rendah dari v0.5.0 pada kedua pasangan. Penetapan lebar kanvas turun dari 282 ke 81 (71,3%). Pada mode pengembangan, median dan p95 tetap lebih tinggi dari v0.5.0. Kedua mode menggunakan data yang sama, namun biaya React development dan penyajian modul berbeda. Dua putaran per versi belum membuktikan hasil yang sama untuk seluruh format maupun perangkat. Pemeriksaan tambahan 16 langkah berurutan lulus dengan tujuh penetapan lebar kanvas dan halaman akhir 17.

**Verifikasi lokal.** Build UI, pemeriksaan kebijakan offline, 155 tes Node, uji browser pada empat lebar, OCR, penguncian, pemulihan, suara, kamus, studi, referensi, perpindahan cepat dan APK debug ARM64 lulus. Pada Samsung SM-M526BR, 30 lompatan di PDF sintetis yang sama menghasilkan median 34 ms, p95 51 ms dan p99 51 ms. Median dan p95 tetap sama dengan pengujian awal v0.6.0 di ponsel. PSS aplikasi setelah lompatan 166.759 KiB. Halaman 49 dan indeks 48 tetap sesuai setelah kembali dari latar belakang dan memulai ulang proses. Android mencatat 82 ms saat aktivitas kembali dan 650 ms setelah penghentian proses. Ini bukan perbandingan native dengan v0.5.0.

**Batas bukti.** Uji enam jam yang dimulai pukul 20.46 WIB memakai pembaca sebelum optimasi. Uji kedua pada bundle produksi terbaru dimulai pukul 21.24 WIB, dengan log terpisah. Kedua proses berbagi laptop sehingga hasilnya hanya untuk ketahanan. Periksa durasi aktif dan status akhir masing-masing. Jangan menyimpulkan efisiensi daya dari kedua proses tersebut. Konsumsi baterai tanpa pengisian, rotasi fisik, mode pesawat, fokus audio Android, pengukuran jangka panjang versi akhir dan perbandingan native masih terbuka. Status lanjutan tercatat di bagian Tahap 7.

## Tahap 7 · Verifikasi kandidat

- Gunakan SHA dari push ke `develop` untuk meninjau Quality Gate. Jangan menyamakan hasil lokal dengan hasil CI. Ulangi pemeriksaan bila sumber berubah.
- [Data uji upgrade](../crates/yomiri-storage/src/upgrade_fixture.rs) memeriksa migrasi skema 9 ke 10, integritas SQLite, relasi, ID dan isi PDF 60 halaman, posisi 49, tinta, catatan, penanda, OCR dan target harian. Tes pustaka sementara lulus lokal setelah dua pembukaan ulang.
- [Pengujian installer](../.github/scripts/upgrade-windows.ps1) berjalan di dua runner Windows terpisah. Installer v0.5.0 diverifikasi terhadap SHA-256 sebelum dijalankan. Versi program dan skema diperiksa sebelum pembacaan melalui API penyimpanan. Pengujian ini memakai data sintetis, tanpa kunci rilis dan tanpa publikasi. Verifikasi program berhasil dibuka dan data tetap sesuai tidak menggantikan pemeriksaan visual halaman.
- Uji logika pembatalan, batas ruang dan penolakan digest tidak valid terpisah dari simulasi membatalkan wizard atau disk fisik penuh.
- Android tetap menggunakan QA terpisah. Pemilik perangkat akan memeriksa upgrade resmi dari v0.5.0 dengan sertifikat yang sama. Pada perangkat uji dengan cadangan terverifikasi, batalkan pembaruan dan pastikan aplikasi lama masih terbuka, lalu perbarui tanpa menghapus data. Cocokkan buku, halaman 49, tinta, penanda, catatan, OCR dan pengaturan sesudah dua restart. Catat versi, checksum, model, hasil dan anomali tanpa kredensial.
- Hasil uji ketahanan enam jam dinilai pemilik perangkat dari log terpisah. Kriteria rilis tetap mencakup bukti ini dan pemeriksaan perangkat yang masih terbuka.

## Cakupan dan batas bukti

Audit lokal Windows pada cabang `develop` dengan basis `5775f2dbf855317efe9128e6b3d6723d74b8c9cc`. Saat audit dimulai ada 59 berkas terlacak yang berubah dan 46 berkas baru. Hash commit saja tidak mewakili kode yang diuji. Audit menggunakan isi direktori kerja, termasuk modul baru. Belum ada hasil GitHub Actions untuk seluruh perubahan lokal ini.

Lingkungan menggunakan Node 24.13.0, pnpm 12.9.1, Cargo 1.100.1 dan Chrome headless lokal. Uji penyimpanan memakai direktori sementara terisolasi. Tidak ada data pengguna, instalasi, tanda tangan rilis atau publikasi yang digunakan. Lihat [lampiran reproduksi](AUDIT_REPRO_v0.6.0.md).

| Area | Bukti yang tersedia | Batas atau keputusan |
| --- | --- | --- |
| 1. Arsitektur | Pemeriksaan alur React, Zustand, IPC, Rust dan SQLite | Pergantian pustaka menggunakan satu koordinator untuk kedua jenis pemulihan |
| 2. Integritas dan pemulihan | Migrasi skema 9 ke 10, snapshot, ZIP, HDZ, uji kegagalan simpan | A01–A03 diuji ulang di Tahap 1. A04, A05 dan A07 diuji ulang di Tahap 2 |
| 3. Kinerja | Reflow 300 halaman dan 200 perpindahan PDF | Memori proses, CPU dan baterai perangkat masih perlu diukur |
| 4. Siklus hidup | Penutupan Windows, pemulihan, layanan audio Android dan pembaruan ditelusuri | Uji penghentian proses dan interupsi nyata tertunda |
| 5. Reader dan format | Tes Rust lintas format, PDF, OCR, referensi dan anotasi | Belum ada bukti menyeluruh untuk setiap format, ukuran dan dokumen rusak |
| 6. Antarmuka dan aksesibilitas | Empat ukuran layar serta pohon aksesibilitas Chrome | A10 lulus uji Chrome Tahap 4. Belum menguji pembaca layar fisik |
| 7. Privasi | Pemeriksaan kebijakan offline, izin sesi, App Lock, pemisahan rahasia dan pemulihan | A06 diuji ulang di Tahap 3. Pemeriksaan statis belum mengukur trafik aplikasi terpasang |
| 8. Ketahanan | Simulasi penulisan gagal, berkas terkunci, arsip tidak lengkap, perpindahan cepat | Belum ada uji 6–12 jam atau putus daya nyata |
| 9. Tes dan CI | Tes lokal, lint, inspeksi workflow dan pemeriksaan dependensi offline | A11. Hasil lokal belum menggantikan pemeriksaan commit rilis di CI |
| 10. Kandidat rilis | Pemeriksaan versi, paket, langkah penandatanganan dan instalasi | Pembaruan terpasang dari v0.5.0 di kedua platform belum terbukti |

## Temuan yang menghalangi rilis

P1 berarti perlu diperbaiki dan dibuktikan kembali sebelum distribusi stabil. Urutan di bawah mengikuti potensi dampak kepada pengguna. Bukti dari simulasi menunjukkan perilaku fungsi yang dipanggil. Bukti itu tidak mengukur seberapa sering kondisi tersebut terjadi di perangkat.

### A01 · P1 · ZIP tidak lengkap dapat mengganti pustaka tujuan

**Terbukti melalui dua jalur penyimpanan.** Snapshot resmi yang hanya memuat database diterima oleh `restore_full_vault_backup`. Buku awal di tujuan tidak lagi tercantum pada database aktif dan berkas untuk buku baru tidak ada. Pada percobaan lain, saat satu berkas lokal yang dirujuk database dipindahkan sementara, ekspor ZIP penuh dan pemulihan ke pustaka kosong sama-sama berhasil tanpa berkas itu. Kontrol dengan ZIP lengkap menghasilkan berkas yang tersedia. Tidak ada bukti bahwa semua berkas fisik pustaka lama terhapus.

Saat audit awal, ekspor dan pemulihan memproses direktori yang tersedia tanpa mencocokkan seluruh buku lokal yang dirujuk. Lihat implementasi [ekspor](../crates/yomiri-storage/src/snapshot.rs#L153), [pemulihan](../crates/yomiri-storage/src/snapshot.rs#L169) dan [pemilih ZIP](../apps/desktop/src/lib.rs#L1650) setelah perbaikan.

**Syarat lulus.** Bedakan snapshot dan cadangan penuh. Cocokkan buku lokal yang wajib disertakan dengan arsip sebelum publikasi ZIP dan sebelum pergantian database. Tetap dukung ZIP lama yang lengkap, pustaka kosong yang sah, serta entri yang memang belum diunduh. Jika ada berkas wajib hilang, batalkan sebelum mengubah tujuan, sebutkan jumlah yang hilang, dan pertahankan arsip lama. Uji juga arsip dengan isi berbeda pada nama berkas sama.

### A02 · P1 · Ekspor HDZ yang gagal merusak arsip sebelumnya

**Terbukti di Windows.** Setelah satu ekspor valid, berkas sumber sintetis dikunci sementara. Ekspor berikutnya ke tujuan yang sama mengembalikan kesalahan tetapi isi arsip lama berubah. Dalam satu pengulangan ukurannya berubah dari 1.691 menjadi 1.561 byte. Ukuran ZIP dapat bervariasi. Pembanding yang menentukan adalah kesamaan byte.

Saat audit awal, [host Windows](../apps/desktop/src/lib.rs#L448) meneruskan jalur tujuan langsung dan penulis HDZ memotong berkas sebelum pembacaan buku. [Penulis HDZ](../crates/yomiri-storage/src/package_hdz.rs#L168) sekarang memakai prosedur publikasi yang sama dengan ZIP penuh.

**Syarat lulus.** Tulis ke berkas sementara, selesaikan dan sinkronkan arsip, lalu ganti tujuan setelah sukses. Uji sumber terkunci, kegagalan tulis, ruang habis dan tujuan terkunci. Seluruh kegagalan harus mempertahankan byte lama di Windows. Uji penyalinan akhir ke penyedia dokumen Android secara terpisah karena kemampuan penggantian tiap penyedia dapat berbeda.

### A03 · P1 · Ekspor HDZ bisa kehilangan tinta tanpa peringatan

**Terbukti di penyimpanan Rust.** Pada satu rekaman tinta sintetis yang rusak, pembacaan per halaman mengembalikan kesalahan. Ekspor HDZ justru sukses dan `ink_pages.json` berisi `[]`. Tinta di database sumber tidak dihapus oleh percobaan ini.

Saat audit awal, [daftar tinta](../crates/yomiri-storage/src/notes_repo.rs#L356) melewatkan baris yang tidak bisa dibaca. [Ekspor](../crates/yomiri-storage/src/package_hdz.rs#L148) menggunakan hasil yang sudah kehilangan baris tersebut.

**Syarat lulus.** Tolak ekspor lengkap jika satu halaman gagal dibaca, pertahankan arsip sebelumnya, dan beritahu nomor halaman. Verifikasi dua halaman valid, campuran valid dan rusak, serta halaman yang sudah dihapus secara sah. Setelah impor ulang, cocokkan jumlah dan isi coretan.

### A04 · P1 · Penulisan tertunda dapat menimpa hasil pemulihan

**Simulasi antrean asli dengan penyimpanan pengganti.** Simpan halaman 50 dibuat gagal, kemudian posisi pada penyimpanan diganti menjadi halaman 12 untuk meniru pemulihan buku dengan ID yang sama. Saat penutupan mencoba menyimpan ulang, hasilnya kembali ke halaman 50. Percobaan kedua menunjukkan perintah hapus tinta yang sebelumnya gagal dapat mengosongkan tinta yang baru dipulihkan. Pengujian antarmuka Tauri lengkap masih diperlukan.

[Penutupan tab](../apps/ui/src/store/useYomiriStore.ts#L598) menunggu `flush`, tetapi [penulis posisi](../apps/ui/src/lib/readingProgress.ts#L30) menangkap kesalahan dan menyimpan baris gagal. [Snapshot](../apps/ui/src/components/library/SettingsPanel.tsx#L187) dan [ZIP penuh](../apps/ui/src/components/library/SettingsPanel.tsx#L337) tidak mengoordinasikan seluruh antrean yang tertinggal. Menutup tab memenuhi pemeriksaan sesi Rust meski antrean UI masih memiliki pekerjaan. [Penutupan jendela](../apps/ui/src/App.tsx#L489) memicu percobaan penyimpanan berikutnya.

**Syarat lulus.** Sebelum pemulihan, hentikan penulisan baru dan tuntaskan posisi, tinta, draf, aktivitas dan preferensi. Jika masih gagal, hentikan pemulihan sambil mempertahankan perubahan untuk dicoba lagi. Setelah pergantian sukses, batalkan hasil asinkron pustaka lama dan muat ulang status. Uji ID buku sama dan berbeda, pembatalan, kegagalan restore, penutupan dan pembukaan ulang.

### A05 · P1 · Percobaan ulang posisi dapat menimpa penulisan yang lebih baru

**Terbukti pada penulis posisi dengan waktu penyimpanan yang dikendalikan.** Penulisan halaman 48 gagal. Percobaan ulang ditahan, halaman 49 berhasil disimpan, lalu percobaan ulang 48 selesai. Hasil akhir menjadi 48. Ini menjelaskan satu kemungkinan regresi posisi pada kegagalan tulis. Penyebab keluhan pengguna di perangkat sebelumnya belum dapat dipastikan.

[beforeUpdate](../apps/ui/src/lib/readingProgress.ts#L52) memanggil `write(row)` langsung di luar urutan penulisan normal. [SQLite](../crates/yomiri-storage/src/reading_activity.rs#L58) menerima posisi yang dikirim. Risiko muncul bila penulisan tumpang tindih saat menutup jendela atau menyiapkan pembaruan.

**Syarat lulus.** Urutkan semua penulisan dan percobaan ulang untuk buku yang sama. Tunggu antrean benar-benar selesai. Penanda urutan perubahan harus mengutamakan tindakan terakhir, termasuk saat pembaca sengaja kembali ke halaman lebih kecil. Uji 48 → 49 dan 49 → 12 dengan urutan penyelesaian terbalik.

### A06 · P1 · Status App Lock yang gagal dibaca belum ditangani secara aman

**Temuan dari kode, belum diuji pada perangkat dengan penyimpanan rahasia bermasalah.** [Pembacaan status](../apps/desktop/src/ecosystem.rs#L658) memerlukan konfigurasi dan status rahasia. [Penyimpanan platform](../apps/desktop/src/keyring_vault.rs#L117) dapat memetakan kesalahan pembacaan ke nilai yang sama dengan rahasia yang tidak tersedia. Di [awal aplikasi](../apps/ui/src/App.tsx#L415), `appLocked` mulai dalam keadaan nonaktif. Penolakan permintaan status tetap dapat menyelesaikan `Promise.allSettled`. [Layar pembuka](../apps/ui/src/components/brand/SplashIntro.tsx#L57) juga memiliki batas waktu sendiri.

**Syarat lulus.** Pisahkan status memeriksa, nonaktif yang sudah dikonfirmasi, terkunci, terbuka setelah verifikasi, dan gagal memeriksa. Selama status belum diketahui, jangan tampilkan pustaka, kutipan atau isi bacaan. Beri pilihan coba lagi tanpa menghapus data. Uji dengan penyedia status tiruan yang lambat, gagal dan kembali normal. Pastikan pengguna tanpa App Lock tetap dapat masuk secara wajar.

## Temuan lanjutan

P2 memerlukan perbaikan atau penerimaan risiko berdasarkan hasil uji sebelum rilis stabil. P3 perlu dijadwalkan agar perubahan berikutnya lebih mudah diuji.

| ID | Risiko dan bukti | Kriteria penerimaan |
| --- | --- | --- |
| A07 · P2 | [Pemulihan pengaturan](../apps/ui/src/components/library/SettingsPanel.tsx#L349) memuat ulang daftar buku dan font. [refreshLibrary](../apps/ui/src/store/useYomiriStore.ts#L473) tidak memuat pengaturan. Perubahan berikutnya dapat mengirim [seluruh objek lama](../apps/ui/src/store/useYomiriStore.ts#L354) ke [SQLite](../crates/yomiri-storage/src/lib.rs#L666). Temuan kode | Pulihkan pustaka dengan tema dan tipografi berbeda. Ubah satu opsi, buka ulang, dan pastikan opsi lain dari cadangan tetap benar. Pertahankan identitas dan integrasi tujuan |
| A08 · P2 | [Pemulihan ZIP](../crates/yomiri-storage/src/snapshot.rs#L394) dapat membatalkan perubahan berkas bila fungsi mengembalikan kesalahan. Proses yang mati di antara penggantian berkas dan database dapat menyisakan keduanya pada versi berbeda. Batas ini juga tercatat di [panduan](OFFLINE_GUIDE.md#L91) | Simpan catatan pemulihan tahan restart atau gunakan pergantian direktori yang dapat dipulihkan. Hentikan proses uji pada setiap batas pergantian. Saat dibuka kembali, semua buku dan database harus konsisten pada versi yang sama |
| A09 · P2 | [Ekspor HDZ](../crates/yomiri-storage/src/package_hdz.rs#L738) sudah menyalin biner bertahap pada Tahap 1. [Impor](../crates/yomiri-storage/src/package_hdz.rs#L760) membaca seluruh entri ke memori. [Validasi arsip](../crates/yomiri-storage/src/vault.rs#L349) memeriksa nama dan konsistensi, tanpa anggaran byte di fungsi tersebut. Belum terbukti terjadi kehabisan memori | Salin biner bertahap, batasi pembacaan metadata dan jumlah byte aktual. Uji buku besar dan ruang terbatas. Proses harus bisa gagal terkontrol tanpa merusak tujuan |
| A10 · P2 | Pohon aksesibilitas Chrome menunjukkan satu kontrol tanpa nama pada keempat lebar, yaitu [penggeser posisi baca](../apps/ui/src/components/reader/ReaderWorkspace.tsx#L5000). Nilai internal dimulai dari nol | Sediakan nama terjemahan dan nilai yang dibacakan sebagai halaman atau bagian saat ini dari jumlah keseluruhan. Uji tombol panah, fokus, Narrator dan TalkBack |
| A11 · P2 | [Quality Gate](../.github/workflows/quality-gate.yml#L127) hanya menunggu kebijakan, Rust, UI dan desktop. Build Android muncul pada [workflow rilis](../.github/workflows/release.yml#L153). Kegagalan Kotlin atau manifest dapat baru terdeteksi setelah merge | Tambahkan kompilasi tanpa penandatanganan dan pemeriksaan manifest Android sebelum merge. Pastikan hasilnya diwajibkan oleh Quality Gate. Jangan berikan rahasia rilis ke job PR |
| A12 · P3 | [ReaderWorkspace](../apps/ui/src/components/reader/ReaderWorkspace.tsx) 5.352 baris, [host](../apps/desktop/src/lib.rs) 3.048 dan [App](../apps/ui/src/App.tsx) 2.346. Alur navigasi, penyimpanan dan siklus hidup tersebar. Ukuran berkas sendiri tidak membuktikan adanya bug | Setelah perbaikan data memiliki tes regresi, pisahkan koordinasi simpan dan pemulihan terlebih dahulu. Pertahankan kontrak IPC dan ukur regresi tiap perubahan |

## Hasil pemeriksaan audit sebelum Tahap 1

| Pemeriksaan | Hasil lokal |
| --- | --- |
| Node dengan batas old-space 96 MiB | 139 lulus, 0 gagal |
| Rust workspace selain host | 128 lulus, 5 diabaikan |
| Rust host Windows | 15 lulus, 2 diabaikan |
| TypeScript, build UI, rustfmt, pemeriksaan whitespace Git dan kebijakan offline | Lulus. Vite memperingatkan ukuran hasil minifikasi PDF 500,12 kB, berkas utama 500,73 kB dan konversi aksara 1.100,39 kB |
| Clippy dengan peringatan sebagai kesalahan | Lulus untuk workspace, host Windows seluruh target dan pustaka Android ARM64 |
| Android debug | Kotlin dan pemrosesan resource Gradle lulus, 58 tugas sudah mutakhir. Menggunakan proyek Android lokal yang sudah dibuat |
| cargo-deny 0.22.3 | Advisories, bans dan sources lulus dengan data lokal. Mode offline dan konfigurasi CI yang memperlakukan unmaintained sebagai peringatan. Belum memeriksa data advisori terbaru |
| Versi dan catatan rilis | Skrip lokal menerima v0.6.0. Workflow rilis memeriksa commit master, penginstal Windows, tanda tangan pembaruan, APK dan checksum. Tahap rilis tidak dieksekusi |
| OCR dan referensi | Gambar sintetis 0°, 3°, 90°, 180° dan 270°, dua bahasa, potongan gambar, pembatalan dan penggunaan ulang lulus. Skenario referensi lulus pada empat lebar |
| PDF dan aksesibilitas | PDF sintetis 240 halaman lulus uji sumber daya di 320, 390, 820 dan 1.280 piksel dengan kepadatan 3×. Pengukuran aksesibilitas terpisah pada kepadatan 1× menghasilkan satu penggeser tanpa nama di tiap ukuran |

Jumlah 282 tes lulus berasal dari 139 tes Node dan 143 tes Rust. Tujuh tes Rust yang diabaikan tetap di luar jumlah tersebut. Eksperimen kegagalan di lampiran dan pemeriksaan browser dihitung terpisah. Keberhasilan tes normal belum mencakup hasil buruk A01–A05.

### Pengukuran terbatas untuk PDF

Uji reflow memproses 300 halaman setelah 20 pemanasan dengan 756.000 karakter. Dalam satu putaran lokal, median tata letak teks 0,95 ms, p95 2,10 ms dan p95 komposisi adaptif 2,16 ms. Angka ini hanya untuk komputasi tata letak sintetis. Waktu membuka buku, decoding, OCR, animasi dan penggunaan GPU tidak diukur oleh benchmark ini.

Uji tambahan pada Chrome headless 390 × 820, DPR 1, menggunakan mode Gulir dari fixture yang sama. Posisi gulir diubah sebanyak 200 kali. Setiap pemeriksaan menunggu sedikitnya 120 ms. Pengambilan sampel memakai pengumpulan sampah secara eksplisit di Chrome.

| Perpindahan | Heap JS terpakai (MiB) | Node DOM | Pendengar peristiwa | Halaman terpasang | Piksel kanvas |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 8,4 | 240 | 183 | 4 | 602.112 |
| 50 | 9,9 | 274 | 183 | 6 | 903.168 |
| 100 | 10,5 | 274 | 183 | 6 | 903.168 |
| 150 | 10,6 | 274 | 183 | 6 | 903.168 |
| 200 | 10,7 | 274 | 183 | 6 | 903.168 |

Pada 200 dari 200 pemeriksaan, setidaknya satu halaman beririsan dengan viewport dan memiliki kanvas berlebar positif. Pengukuran tidak memeriksa piksel gambar atau membuktikan render selesai dalam 120 ms. Heap naik 2,3 MiB dari awal dan 0,2 MiB selama 100 perpindahan terakhir. Sampel ini belum cukup untuk menyimpulkan ada atau tidaknya kebocoran. Belum ada pengukuran memori total proses, worker, GPU atau WebView Android.

## Urutan perbaikan dan keputusan berikutnya

1. **Lindungi salinan pengguna.** A01–A03 sudah diperbaiki dan diuji lokal. Lengkapi uji penyedia dokumen Android pada perangkat nyata.
2. **Lindungi perubahan aktif.** Perbaikan A04, A05 dan A07 lulus uji lokal Tahap 2. Lengkapi uji interaksi jendela, pemilih ZIP dan pemasangan pembaruan pada kandidat rilis.
3. **Lindungi akses saat startup.** A06 lulus uji lokal Tahap 3. Ulangi pada perangkat dengan penyimpanan kredensial asli.
4. **Ketahanan dan CI.** A08–A11 sudah diterapkan dan diuji lokal. Lengkapi bukti pada Tahap 6 dan 7.
5. **Pisahkan tanggung jawab.** A12 memisahkan pengukuran posisi, koordinasi simpan, penguncian awal dan pemulihan. Pertahankan tes regresi lintas modul.
6. **Uji kinerja dan ketahanan perangkat.** Uji format reflowable, PDF digital dan pindaian, komik, vektor serta dokumen rusak yang sah digunakan. Sertakan perpustakaan besar, anotasi lama, kegagalan tulis, 6–12 jam membaca, aplikasi di latar belakang, kehilangan fokus audio, mode pesawat dan rotasi. Catat model perangkat, versi OS, RAM, CPU, baterai, waktu buka dingin, persentil perpindahan halaman dan memori proses. Bandingkan dengan v0.5.0 pada perangkat dan buku yang sama.
7. **Uji kandidat rilis yang identik.** Pastikan seluruh berkas baru ditinjau dan semua sumber yang diperlukan tersedia pada checkout bersih. Jalankan CI pada commit kandidat. Uji jalur NSIS dan MSI di Windows terisolasi, lalu APK ARM64 dengan kunci rilis yang sama pada Android fisik. Mulai dari v0.5.0, periksa pembatalan, ruang terbatas, penolakan paket tidak valid dan pembukaan ulang. Bandingkan ID buku, berkas, halaman 49, tinta, penanda, catatan, OCR dan pengaturan setelah restart. Pemeriksaan payload di [skrip Windows](../.github/scripts/test-windows-installers.ps1) belum membuktikan upgrade instalasi pengguna.

Saat audit awal ADB belum mendeteksi perangkat. Hasil Android berikutnya tercatat di Tahap 6. Penginstal Windows, APK bertanda tangan, tombol media perangkat fisik, konsumsi daya dan GitHub Actions jarak jauh belum diuji dalam audit ini. Rekomendasi rilis perlu ditinjau kembali setelah semua P1 ditutup dengan bukti, P2 diselesaikan atau risikonya diterima secara eksplisit, serta pengujian upgrade dan perangkat memenuhi kriteria di atas.
