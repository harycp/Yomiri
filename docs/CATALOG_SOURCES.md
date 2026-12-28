# Katalog Yomiri v0.5.0

## Pilihan Penerbit BRIN

Paket metadata v1 disusun pada 28 Desember 2026 dari halaman publik [Penerbit BRIN](https://penerbit.brin.go.id/press/openaccess). Enam catatan bibliografi dan dua jalur editorial disertakan untuk pencarian luring. Aplikasi mengambil PDF dari penerbit ketika pembaca memilih unduhan. Buku dan sampul penerbit tidak dibundel.

| Edisi dan atribusi lengkap | Penulis atau kontributor | Tahun | Byte saat diuji |
| --- | --- | --- | ---: |
| [Tahu Sejarah Tahu Sumedang](https://penerbit.brin.go.id/press/catalog/book/258) | Rusydan Fathy, Muhammad Luthfi Khair | 2021 | 3797463 |
| [Olah Rasa Ujung Timur Jawa: Makanan Ritual dalam Kebudayaan Osing](https://penerbit.brin.go.id/press/catalog/book/262) | Wiwin Indiarti | 2020 | 9803443 |
| [Pemajuan Budaya Kuliner Tradisional Indonesia: Hibriditas dalam Koding](https://penerbit.brin.go.id/press/catalog/book/361) | Muhammad Alie Humaedi dkk. | 2021 | 81368347 |
| [Jenis-Jenis Karang di Teluk Ambon](https://penerbit.brin.go.id/press/catalog/book/218) | Robert Alik | 2020 | 22983576 |
| [Manfaat Riset Iktioplankton dalam Mendukung Pengelolaan Sumber Daya Ikan di Indonesia](https://penerbit.brin.go.id/press/catalog/book/715) | Augy Syahailatua | 2022 | 8277862 |
| [Pengelolaan Sumber Daya Perikanan Laut Berkelanjutan](https://penerbit.brin.go.id/press/catalog/book/908) | Khairul Amri dkk. | 2023 | 11027433 |

Keenam halaman sumber menyebut [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/). Ikuti ketentuan atribusi, nonkomersial dan berbagi serupa pada edisi terkait. Tautan di atas memuat daftar kontributor lengkap. Berkas PDF tidak diubah. Tiga judul pertama membentuk jalur kuliner. Tiga berikutnya membahas ekologi laut dan perikanan. [Data paket](../apps/desktop/src/brin.json) mencantumkan identitas penerbit dan DOI jika tersedia.

## Audit direktori daring

Pada 28 Desember 2026, pengujian manual menjalankan klien Rust terhadap [11 alamat bawaan](../apps/ui/src/lib/catalogs.json). Entri halaman awal dapat berupa navigasi, halaman atau buku. Kolom pencarian menunjukkan tautan yang dikenali klien pada halaman awal. Bila tidak ada, pencocokan dilakukan pada halaman yang dimuat. Tidak satu pun dari 11 halaman awal memberikan tautan halaman berikutnya saat audit. Hasil pencarian dan subkatalog dapat memiliki halaman berikutnya.

| Koleksi | Entri awal | Pencarian sumber | Entri dengan pratinjau sampul | Akses yang diamati |
| --- | ---: | --- | ---: | --- |
| Wikisumber Indonesia | 3 | Ya | 0 | Ekspor halaman, bisa berupa bab |
| Project Gutenberg | 3 | Ya | 3 | Navigasi ke detail |
| Wikisource Inggris | 711 | Tidak | 74 | Tautan akuisisi |
| Unglue.it | 18 | Tidak | 0 | Jelajahi koleksi |
| ManyBooks | 4 | Ya | 0 | Periksa akun dan akses di sumber |
| Wolne Lektury | 5 | Ya | 5 | Navigasi |
| Bibliothèque numérique romande | 6 | Ya | 6 | Navigasi |
| The Anarchist Library | 4 | Ya | 0 | Navigasi |
| Wikisource Bengali | 653 | Tidak | 0 | Tautan akuisisi |
| Wikisource Telugu | 87 | Tidak | 6 | Tautan akuisisi |
| Wikisource Punjabi | 10 | Tidak | 0 | Tautan akuisisi |

Kelima koleksi Wikisource menggunakan infrastruktur terkait. Bengali dan Telugu sempat gagal pada putaran pertama. Seluruh halaman awal berhasil dimuat pada putaran kedua. Pencarian langsung juga berhasil untuk Wikisumber Indonesia, Project Gutenberg dan ManyBooks. Audit ini tidak menguji semua berkas, izin distribusi tiap karya atau ketersediaan semua sampul. Pratinjau menggunakan alamat dari umpan atau jalur sampul Gutenberg yang diturunkan dari ID numerik. Kredensial katalog tidak diteruskan ke layanan gambar.

Yomiri membaca [relasi OPDS](https://specs.opds.io/opds-1.2.html) dan [metadata OPDS 2](https://opds.io/catalog.html). Pembelian, pinjaman, contoh dan akses yang tidak jelas tidak mendapat tombol unduh penuh. Referensi tersimpan tidak memberi izin untuk menjalankan unduhan. Pilihan akses kedaluwarsa setelah 30 menit atau saat sesi dibersihkan. Periksa kembali sumber untuk memperoleh pilihan baru.

Permintaan percobaan metadata DOAB dan OAPEN mengembalikan HTTP 403. Belum ada integrasi langsung dengan kedua layanan tersebut. Z-Library tetap ditunda sesuai [rencana sumber dan batas akses](PLAN_v0.5.0.md#z-library).

## Cara mengulang verifikasi

Jalankan perintah berikut secara manual. Tiga perintah awal menghubungi penyedia. Uji impor mengunduh enam PDF ke pustaka sementara dan membuka kembali berkas melalui mesin format. Uji terakhir memakai data sintetis lokal.

~~~sh
cargo test -p yomiri-services --test public_sources live_catalogs -- --ignored --nocapture
cargo test -p yomiri-services --test public_sources live_title_search -- --ignored --nocapture
cargo test -p yomiri-desktop --lib publisher_import -- --ignored --nocapture
cargo test -p yomiri-storage benchmark_discovery -- --ignored --nocapture
~~~

## Batas verifikasi

- Windows x64 berhasil mengimpor dan membuka kembali keenam PDF dalam pustaka terpisah. Pemeriksaan Android ARM64 memakai kompilasi lintas target. Uji impor dan pembaruan langsung di ponsel masih diperlukan.
- Pengukuran awal Windows menggunakan build pengujian lokal, 10.000 buku, 50.000 catatan, lima pemanasan dan 100 kueri. Pembuatan data beserta indeks memakan waktu 726 ms dan basis data berukuran 12.701.696 byte. Persentil ke-95 operasi pencarian pada penyimpanan adalah 60,55 ms. Pengukuran ini belum mencakup penundaan input, IPC, penggambaran antarmuka atau kinerja ponsel.
- Simulasi Chromium dengan layanan tiruan mencakup kegagalan satu sumber, hasil cepat saat sumber lain tertunda, pembatalan, antrean berurutan dan dialog pada lebar 320, 390, 430, 860 dan 1366 piksel. Periksa pembaca layar, papan ketik virtual dan area kamera di perangkat sebelum distribusi.
- Pengujian migrasi memakai pustaka sintetis skema 8. Verifikasi jalur pembaruan bertanda tangan dari v0.4.1 memakai paket resmi setelah tersedia.
