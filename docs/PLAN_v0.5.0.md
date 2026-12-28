# Yomiri v0.5.0 — Perpustakaan dan penemuan buku

**Status implementasi lokal.** Rencana awal di bawah ini tetap menjadi acuan penerimaan. Lihat [catatan verifikasi](CATALOG_SOURCES.md) untuk hasil aktual dan batas pengujian. Paket pilihan berasal dari Penerbit BRIN. Integrasi DOAB, OAPEN dan Z-Library belum diaktifkan.

## Hasil yang ingin dirasakan pembaca

1. “Saya punya waktu 15 menit. Buku mana yang bisa saya lanjutkan atau selesaikan?”
2. “Saya ingat satu kalimat di catatan saya. Di buku mana saya menulisnya?”
3. “Saya mau buku tentang laut Indonesia yang bisa dibaca di kereta tanpa sinyal.”
4. “Saya sudah punya PDF ini. Apa bedanya dengan EPUB yang baru saya temukan?”

Keempat pertanyaan ini menjadi skenario demonstrasi rilis. Ukur keberhasilan dari pembaca yang bisa menemukan, memilih dan membuka bacaan yang tepat. Jumlah penyedia hanya salah satu ukuran cakupan.

## Temuan dari v0.4.1

| Yang sudah tersedia | Keputusan desain |
| --- | --- |
| [Direktori 11 koleksi](../apps/ui/src/lib/catalogs.json), termasuk beberapa koleksi Wikisource | Audit masing-masing. Hitung koleksi, penyedia independen, dan judul yang benar-benar tersedia secara terpisah. |
| [Pencarian hingga tiga koleksi](../apps/ui/src/components/library/OpdsCatalogWorkspace.tsx) menunggu hasil grup. Tanpa layanan pencarian, hanya halaman pertama yang disaring | Tampilkan tiap sumber segera setelah selesai. Bedakan “Halaman pertama”, “Tidak ditemukan”, dan “Sumber tidak merespons”. |
| [Pembaca OPDS 1 dan 2](../crates/yomiri-services/src/opds.rs) mengenali tautan dari format berkas. [Model tautan](../crates/yomiri-models/src/ecosystem.rs) menyimpan relasi | Baca jenis akses dan ketentuan sumber sebelum menawarkan tindakan. Ekstensi PDF sendiri belum membuktikan buku lengkap boleh diunduh. |
| [Pencarian metadata Open Library](../crates/yomiri-services/src/lib.rs) sudah tersedia | Gunakan kembali untuk mencocokkan edisi ketika pembaca meminta. Jangan menghitungnya sebagai penyedia unduhan baru. |
| [Impor](../apps/desktop/src/session.rs) mengenali sidik berkas yang sudah ada dan bisa memulihkan salinan lokal yang hilang | Pertahankan jalur impor. Tambahkan perbandingan edisi dan tinjauan kemiripan tanpa menggabungkan data baca. |
| [Indeks lokal](../crates/yomiri-storage/src/migrations.rs) tersedia untuk buku, catatan, kosakata dan hasil pengenalan teks | Satukan hasil yang sudah diindeks. Hindari membaca ulang semua isi buku, terutama di ponsel. |

## Tiga alur utama

### Pilih bacaan untuk 15 menit

Di bawah **Lanjutkan membaca**, tampilkan satu tindakan **Pilih bacaan**. Pembaca memilih 5, 15, 30 menit atau bebas, lalu **Lanjutkan**, **Hampir selesai** atau **Coba yang lain**. Tampilkan maksimal tiga pilihan dan alasan singkat. Utamakan buku yang tersedia di perangkat. Baris ini bisa disembunyikan.

- Contoh ilustratif. “Sekitar 12 menit lagi · terakhir dibaca Minggu.” Perkiraan menggunakan perubahan progres pada sesi baca aktif yang konsisten. Abaikan lompatan bab, membaca ulang, waktu diam, mendengarkan dan belajar. Tunda angka sampai ada sedikitnya tiga sesi yang layak pada buku dan tata letak yang sama. Bulatkan menjadi rentang jika bervariasi.
- Tanpa data cukup, tawarkan **Baca selama 15 menit** dengan sesi fokus yang sudah ada. Hindari janji bahwa buku akan selesai. Pustaka baru mendapat pilihan **Impor** atau **Jelajahi katalog** tanpa personalisasi semu.
- **Lewati dulu** menyembunyikan pilihan selama sesi. **Jangan sarankan lagi** berlaku lokal hingga dibatalkan dari pengaturan. Jangan mengubah favorit, progres, atau status selesai. Sediakan pemulihan preferensi saran.

### Cari sekali, pilih jangkauan

Ketik “karang” di **Buku**. Hasil lokal langsung dikelompokkan menurut buku, penulis atau seri, kutipan dan catatan, lalu kosakata. Hasil teks halaman yang sudah dikenali tersedia melalui filter. Tekan catatan untuk membuka konteksnya. Kembali mengembalikan kueri, filter, posisi gulir dan fokus.

**Cari di katalog** membawa istilah ke layar konfirmasi ringan yang dapat diedit dengan sumber tujuan terlihat. Hanya tombol **Cari** di katalog yang mengirim permintaan. Jangan salin isi catatan, pilihan teks, nama rak atau riwayat ke layanan publik. Jangan kirim kueri per ketukan. Jika kosong atau luring, tawarkan pencarian di pilihan tersimpan.

### Dari katalog ke rak tanpa unduhan ganda

1. Pilih **Bahasa Indonesia** dan **Bisa diunduh**. Tampilkan buku yang memiliki setidaknya satu pilihan unduhan lengkap yang terverifikasi. Judul yang hanya bisa dibuka di situs tersedia di filter **Semua akses**.
2. Satu hasil mewakili satu karya bila ada bukti kuat. Buka **Bandingkan edisi** untuk melihat bahasa, penerjemah jika diketahui, tahun, format, sumber, ukuran bila tersedia, jenis akses dan kecocokan dengan pustaka.
3. Jika PDF sudah dimiliki, tawarkan **Lanjutkan PDF** lebih dahulu. Bila ada EPUB lain, jelaskan manfaat teks yang bisa diatur dan beri pilihan **Simpan EPUB juga**. Posisi, catatan dan sorotan tetap melekat pada berkas asal.
4. **Ingin dibaca** menyimpan detail dan referensi sumber. **Siap luring** hanya muncul setelah berkas berhasil diimpor dan bisa dibuka. Detail tetap dapat dilihat tanpa jaringan. Periksa ulang akses sebelum mengunduh dari pilihan lama.

## Riset sumber dan keputusan integrasi

### Z-Library

**Tunda penyedia bawaan.** Alamat Indonesia yang diajukan tidak dapat saya verifikasi melalui alat riset. Ini tidak menyimpulkan situs sedang mati. [Diskusi permintaan OPDS](https://lib-talk.io/viewtopic.php?p=437) menyebut belum tersedianya katalog publik saat jawaban diberikan. [Contoh klien komunitas](https://github.com/Advik-B/Z-Library) menyatakan integrasi mereka tidak resmi. Belum ditemukan kontrak API publik yang dapat diandalkan untuk Yomiri atau dasar untuk mengizinkan unduhan setiap edisi.

[Departemen Kehakiman AS](https://www.justice.gov/usao-edny/pr/two-russian-nationals-charged-running-massive-e-book-piracy-website) mengumumkan dakwaan dan penyitaan domain dalam perkara Z-Library. [Panduan DJKI](https://www.dgip.go.id/artikel/detail-artikel-berita/tips-mengidentifikasi-buku-digital-ilegal?kategori=Berita+Resmi+Desain+Industri) menjelaskan pentingnya sumber dan izin distribusi. Riwayat perkara tersebut tidak menentukan status setiap judul.

Evaluasi ulang bila tersedia antarmuka resmi yang mengizinkan klien pihak ketiga, identitas penyedia dapat diverifikasi, dan koleksi yang diizinkan dapat dipisahkan per edisi. Hindari pemeliharaan mirror, pengambilan halaman secara otomatis, dan pengumpulan akun situs. Impor lokal serta katalog pribadi OPDS yang sudah ada tetap tersedia.

### Sumber yang layak diuji

| Prioritas dan sumber | Nilai bagi pembaca | Cara masuk dan batas |
| --- | --- | --- |
| Utama · [Penerbit BRIN](https://penerbit.brin.go.id/press/openaccess) | Buku Indonesia tentang alam, sains dan kebudayaan | Mulai dari daftar pilihan yang merujuk halaman penerbit. Periksa lisensi tiap edisi, atribusi, izin akses aplikasi dan stabilitas tautan sebelum mengaktifkan unduhan. Belum memverifikasi API pencarian publik. |
| Utama · [DOAB](https://doabooks.org/en/librarians/doab-metadata) | Menemukan buku akademik akses terbuka | Uji paket metadata CC0 terpilih dari ekspor subjek atau penerbit untuk pencarian lokal. Jangan membundel seluruh indeks atau berkas buku. Tautan penerbit tetap diperiksa per edisi. |
| Utama · [OAPEN](https://oapen.org/librarians/metadata) | Melengkapi pilihan buku ilmiah dengan tautan teks lengkap | Cocokkan hasil pilihan dengan DOI atau ISBN. Tampilkan OAPEN sebagai pilihan akses untuk edisi yang sama. Jangan menghitung ulang judul yang sudah ditemukan lewat DOAB. |
| Pendamping · [Open Library](https://openlibrary.org/dev/docs/api/search) | Penulis, bahasa, identitas karya dan perbandingan edisi | [Contoh respons](https://openlibrary.org/search.json?q=the+lord+of+the+rings) mengandung buku berteks lengkap dengan akses pinjam. Hormati [kebijakan pemakaian](https://openlibrary.org/developers/api), batasi satu permintaan per detik tanpa identifikasi dan hindari pengambilan massal. |
| Kandidat · [Thoth](https://thoth.pub/books) | Pencarian langsung metadata penerbit akademik | Uji GraphQL terbatas untuk judul dan format. Ikuti [kebijakan API](https://thoth.pub/docs/policies/api-usage). CC0 untuk metadata tidak menetapkan izin berkas. |
| Kurasi · [SIBI](https://buku.kemendikdasmen.go.id/panduan/siswa) dan [Let's Read](https://www.letsreadasia.org/book/pesan-warna-warni) | Buku sekolah dan cerita anak berbahasa Indonesia | Mulai dengan **Buka sumber**. Ketersediaan baca gratis belum menjamin izin pengambilan otomatis, penyalinan sampul, atau akses ke semua format. |
| Pelengkap · [Standard Ebooks](https://standardebooks.org/feeds) | Edisi klasik dengan tata buku yang rapi | RSS/Atom rilis baru terbuka. Akses OPDS penuh bersyarat, sehingga tidak masuk hitungan katalog gratis bawaan. |
| Sudah ada · [Project Gutenberg](https://www.gutenberg.org/ebooks/offline_catalogs) dan [Wikisumber](https://id.wikisource.org/) | Klasik dan naskah lokal | Gunakan jalur katalog yang disediakan. Ikuti [aturan Gutenberg](https://www.gutenberg.org/policy/terms_of_use). Bedakan halaman, bab, dan buku lengkap. Jangan menganggap status domain publik di satu negara berlaku di semua negara. |

**Eksperimen pembeda — Jalur baca.** Pembaca mengikuti topik melalui tiga judul pendekatan berbeda. Setiap langkah berisi satu kalimat kurator tentang alasan memilih buku tersebut, sumber, status kepemilikan dan tindakan berikutnya. Bisa dimulai dari langkah mana pun. Progres berasal dari aktivitas membaca setempat. Melewati langkah tidak menandai buku selesai.

Contoh kurasi **Dari dapur ke sejarah Indonesia**, menggunakan halaman resmi Penerbit BRIN.

1. [Tahu Sejarah Tahu Sumedang](https://penerbit.brin.go.id/press/catalog/book/258) mengajak pembaca mulai dari satu makanan yang akrab.
2. [Olah Rasa Ujung Timur Jawa](https://penerbit.brin.go.id/press/catalog/book/262) menghubungkan makanan dengan ritual masyarakat Osing.
3. [Pemajuan Budaya Kuliner Tradisional Indonesia](https://penerbit.brin.go.id/press/catalog/book/361) memperluas topik ke pelestarian budaya kuliner.

Rute kedua bisa dimulai dari [Jenis-Jenis Karang di Teluk Ambon](https://penerbit.brin.go.id/press/catalog/book/218). Rute disertakan sebagai metadata editorial sederhana, tanpa berkas buku atau gambar dari pihak ketiga. Judul tetap dapat ditemukan dari katalog lokal tanpa internet. Tombol **Buka sumber** memerlukan jaringan. Ukur jumlah judul yang dapat diimpor terpisah dari jumlah tautan.

### Keputusan tindakan per edisi

Gunakan [relasi OPDS 1.2](https://specs.opds.io/opds-1.2.html) dan [jenis akses OPDS 2](https://opds.io/catalog.html). Evaluasi di Rust, termasuk saat perintah dipanggil langsung tanpa UI.

| Bukti | Tindakan |
| --- | --- |
| Buku yang cocok tersedia dan dapat dibuka | **Buka** atau **Lanjutkan**. Tetap tampilkan edisi alternatif. |
| Teks lengkap, akses langsung dinyatakan sumber, format didukung dan penyedia mengizinkan pengambilan | **Unduh EPUB** atau **Unduh PDF**. Tampilkan ukuran bila tersedia. |
| Akses pinjam atau cuplikan | **Pinjam di sumber** atau **Baca contoh**. Keluarkan dari filter unduhan lengkap. |
| Akses pembelian, langganan, akun eksternal, data bertentangan atau kurang jelas | **Buka sumber** bila ada halaman HTTPS yang sah. Tanpa halaman, berikan alasan dan **Simpan judul**. |
| Katalog pribadi dengan autentikasi sah | Hormati akses pengguna dan hubungan akuisisi katalog sendiri. Pertahankan unduhan yang diizinkan. Jangan meneruskan kredensial ke domain lain. |
| Sumber tidak dapat dijangkau | Pertahankan hasil lain dan tawarkan **Coba lagi** hanya pada sumber tersebut. |

Pisahkan hak baca, jenis tautan, keterangan lisensi dan bukti asal. Jangan menandai satu penyedia sepenuhnya bebas unduh. Detail yang disimpan menampilkan waktu pemeriksaan terakhir.

## Urutan kerja dan syarat kelulusan

### Pasangan pertama · fondasi dan pencarian

**Fase 1 — Identitas buku dan audit data.** Pisahkan karya, edisi, berkas lokal dan penawaran sumber. Satu karya bisa mempunyai banyak terjemahan, satu edisi bisa punya beberapa format. Buat contoh uji dari 11 koleksi, catat waktu verifikasi, kemampuan pencarian, paginasi, bahasa, asal sampul, kegagalan dan jenis akses. Audit jaringan dijalankan manual. Pengujian rutin memakai data uji lokal.

- Normalisasi ISBN-10/13 yang valid, DOI dan penanda karya yang tepercaya. ISBN atau DOI yang cocok menjadi kandidat edisi. Jika bahasa, volume atau jenis publikasi bertentangan, perlu tinjauan.
- Judul dan nama penulis yang serupa hanya memunculkan saran. Pertahankan tanda urutan, jilid, terjemahan dan edisi revisi. Sediakan **Bukan buku yang sama**. Jangan menghapus, memindahkan sorotan atau menyatukan progres otomatis.
- **Lulus** jika impor ulang berkas yang sama memakai ID lama, dua buku berjudul sama dari penulis berbeda tetap terpisah, dan cadangan lama dapat dibuka tanpa mengubah riwayat.

**Fase 2 — Pencarian lokal terpadu.** Prioritaskan ISBN persis, judul persis, awalan, lalu metadata dan kecocokan isi catatan. Kelompokkan jenis hasil, batasi jumlah awal, dan muat sisanya sesuai kebutuhan. Gunakan filter bahasa, format, status, ketersediaan perangkat dan rak. Tampilkan cakupan pencarian secara jujur untuk teks halaman. Jangan mengindeks seluruh isi pustaka secara otomatis.

- **Lulus** jika kueri dengan kutip, aksen, teks non-Latin dan karakter khusus aman, hasil lama tidak menimpa kueri baru, buku di Sampah tidak bocor, dan tidak muncul permintaan jaringan selama pencarian lokal.
- **Demo** dari impor PDF dan EPUB hingga menemukan satu kutipan, membuka lokasinya dan kembali ke hasil semula.

### Pasangan kedua · pustaka pribadi

**Fase 3 — Rak Pintar, penulis dan seri.** Ubah filter menjadi aturan tersimpan **Semua syarat** atau **Salah satu**. Contoh “Belum dibaca · Bahasa Indonesia · tersedia di perangkat” dan “Terhenti 30 hari · belum selesai”. Pratinjau jumlah sebelum menyimpan. Nilai ulang ketika pustaka berubah atau rak dibuka. Menghapus aturan tidak menyentuh buku. Halaman penulis menampilkan buku yang dimiliki. Halaman seri memakai urutan eksplisit yang dapat dikoreksi. Nomor yang terlewat hanya ditandai bila urutan diketahui.

- **Lulus** jika perubahan status, impor, pindah ke Sampah dan pemulihan langsung tercermin, rak manual tidak berubah, dan ketukan **Cari jilid berikutnya** tetap menunggu pengiriman pencarian oleh pembaca.

**Fase 4 — Pilihan bacaan personal.** Gunakan prioritas lokal yang dapat dijelaskan. Dahulukan buku yang bisa dibuka, kemudian maksud pembaca, kecocokan waktu yang cukup meyakinkan, urutan seri, kesamaan subjek dan variasi penulis. Satu hasil per karya. Tampilkan hanya alasan yang dapat dibuktikan. Gunakan data sesi v0.4.0 tanpa layanan rekomendasi eksternal.

- **Lulus** jika pustaka kosong, buku tanpa jumlah halaman, sesi fokus yang terputus dan perubahan tata letak menghasilkan pilihan yang masuk akal atau penjelasan singkat. Buku yang dikecualikan tidak disarankan lagi.
- **Demo** buat rak dari pencarian, pilih bacaan 15 menit, mulai sesi fokus, lalu lihat keanggotaan rak menyesuaikan progres.

### Pasangan ketiga · katalog dan akses

**Fase 5 — Katalog terpadu.** Tampilkan **Jelajah**, **Tersimpan** dan **Sumber**. Buat dua jalur kurasi dan uji penerbit Indonesia terlebih dahulu. Siapkan satu paket metadata akses terbuka terpilih dengan asal, tanggal, versi dan lisensi yang dapat diperiksa. Pengguna memilih hingga tiga sumber daring per pencarian pada tahap awal. Kembalikan hasil per sumber, gabungkan penawaran yang identik, dan pertahankan paginasi tiap sumber. Jangan mengirim ulang kueri hanya karena filter lokal berubah.

- **Lulus** jika dua sumber berhasil saat satu gagal, sumber lambat tidak menahan yang cepat, pencarian yang dibatalkan tidak mengubah layar, dan label cakupan sesuai kemampuan sumber. Hanya aktifkan penyedia yang lulus pengujian izin, pencarian dan akses terkait.
- **Target perluasan** minimal satu koleksi baru menyediakan impor teks lengkap yang teruji di kedua platform. Jika semua kandidat baru hanya menyediakan tautan, laporkan target belum tercapai. Jangan menghitung tombol **Buka sumber** sebagai unduhan.

**Fase 6 — Bandingkan, simpan, unduh.** Bangun halaman edisi, daftar **Ingin dibaca**, dan antrean unduhan satu per satu selama aplikasi berjalan. Tampilkan ukuran, kemajuan, pembatalan, kegagalan dan coba ulang per item. Gunakan pemeriksaan ruang awal, batas berkas 500 MiB serta cadangan ruang 64 MiB yang sudah ada. Berkas sementara dan salinan akhir harus diperhitungkan. Setelah aplikasi ditutup, simpan niat unduh tanpa token. Pembaca memilih untuk memulai ulang dan akses diperiksa lagi.

- **Lulus** jika koneksi putus, ukuran palsu, respons HTML pengganti buku, berkas rusak, penyimpanan penuh dan pembatalan tidak menghasilkan buku kosong atau merusak salinan lama. Menghapus riwayat unduhan tidak menghapus buku atau daftar keinginan.
- **Demo** temukan judul, bandingkan dua format, batalkan satu unduhan, ulangi, aktifkan mode pesawat dan buka hasilnya.

### Pasangan keempat · pengalaman perangkat dan rilis

**Fase 7 — Penyesuaian Windows dan Android.** Ikuti [Quiet Ivory](QUIET_IVORY_DESIGN_SYSTEM.md). Tetap gunakan lima tab bawah Android dan satu judul per layar. Gunakan panel bawah untuk filter dan perbandingan edisi. Di Windows, gunakan panel detail di kanan bila cukup ruang. Enter membuka pilihan, Escape menutup panel dan mengembalikan fokus. Sampul tetap dominan. Detail panjang, status akses dan tindakan tambahan muncul saat dibutuhkan.

- **Lulus** jika tema terang, gelap dan sepia, bahasa Indonesia dan Inggris, lebar 320–430 px, teks besar, kamera depan, papan ketik, rotasi, navigasi kembali dan pembaca layar tidak kehilangan akses ke tindakan utama.

**Fase 8 — Perlindungan data dan distribusi.** Uji migrasi dari salinan v0.4.1, pemeriksaan jaringan, pemulihan, pemakaian ruang dan performa. Verifikasi pembaruan bertanda tangan dengan instalasi uji terisolasi. Uji alur publik v0.4.1 ke v0.5.0 setelah rilis benar-benar tersedia. Perbarui README, panduan luring, privasi, changelog dan daftar kemampuan sumber sebelum rilis.

- **Lulus** jika buku, rak, sesi, posisi, sorotan, catatan dan pengaturan lama tetap utuh. Uji snapshot saat WAL aktif, ZIP penuh dan HDZ secara terpisah. Verifikasi sertifikat Android dan pembaruan Windows. Instalasi hanya setelah tindakan pembaca.
- Perubahan masuk ke develop dan melalui Quality Gate sebelum PR rilis ke master. Publikasi tetap menunggu instruksi pemilik proyek.

## Catatan implementasi untuk fase pertama

| Bagian | Tanggung jawab |
| --- | --- |
| yomiri-models | Definisikan identitas karya dan edisi, jenis akses, asal data, kemampuan sumber, filter bertipe, alasan rekomendasi dan hasil pencarian. Data tidak dikenal tetap dapat dibaca. |
| yomiri-storage | Migrasi tambahan dan indeks lokal. Simpan aturan rak, koreksi seri, pembanding edisi dan daftar keinginan terpisah dari buku. Gunakan parameter kueri dengan daftar kolom yang diizinkan. |
| yomiri-services | Pertahankan OPDS dan jalur Wikisumber. Tambahkan pengurai metadata terpilih serta adaptor layanan jika pengujian mengizinkan. Terapkan batas, jeda sesuai respons penyedia dan pembatalan per pencarian. |
| Host Tauri | Periksa kebijakan sesi, izin sumber, tujuan tautan dan pengalihan di Rust. Pisahkan pilihan sumber dari pencarian metadata lama yang memanggil dua layanan sekaligus. Unduh berdasarkan pilihan yang sudah divalidasi oleh host. |
| apps/ui | Gunakan IPC bertipe berikut jalur pratinjau tanpa jaringan. Simpan status tampilan, fokus, ID pencarian dan filter. Pemeringkatan dan pencocokan berada di Rust. |

**Batas data.** Atribusi penerbit disimpan bersama referensi edisi. Jangan simpan sandi, URL bertoken, kueri pribadi atau jalur absolut dalam data kurasi. Jangan teruskan autentikasi ke asal lain. Jangan memuat situs atau skrip penerbit di WebView aplikasi. Batasi sampul sesuai kebijakan saat ini. Bersihkan hasil sensitif saat terkunci dan batalkan pekerjaan lama saat pemulihan. Jangan jalankan jaringan saat peluncuran, melalui pengatur waktu atau saat buku ditutup.

**Portabilitas.** ID buku lama tetap menjadi acuan utama. Aturan rak, koreksi pengguna dan daftar keinginan disertakan dalam cadangan penuh. Indeks yang bisa dibangun ulang, antrean sementara, izin sesi dan rahasia tidak ikut. Untuk v0.5.0, data pengelompokan baru bersifat lokal di tiap perangkat. Sinkronisasi lama tidak boleh menimpa atau menghapusnya. Jangan mengubah kontrak HDZ hanya untuk membawa preferensi pustaka.

**Target pengujian awal, belum hasil pengukuran.** Pakai data sintetis 10.000 buku dan 50.000 catatan. Catat perangkat, ukuran basis data, waktu indeks awal dan tambahan ruang. Setelah pemanasan, ukur persentil ke-95 dari pengiriman kueri sampai hasil lokal pertama untuk sedikitnya 100 pencarian. Sasaran awal 200 ms di Windows dan 400 ms di Android. Uji juga saat perangkat benar-benar luring. Ukur waktu menunggu koneksi penyedia secara terpisah.

**Di luar cakupan.** Tidak ada server pusat, akun Yomiri, unduh massal, penyalinan buku antarsumber, penghapusan otomatis duplikat, pemindahan sorotan lintas edisi, pemindaian penuh perangkat atau model rekomendasi besar. Jika jadwal terbatas, tunda integrasi Thoth dan rute kurasi tambahan sebelum mengurangi perlindungan data atau pengujian lintas perangkat.
