# Yomiri v0.6.0 · Pembaca, PDF Adaptif dan referensi

Dokumen kerja untuk fase 1 sampai 10 di `develop`. Rilis publik v0.5.0 masih memiliki mode Asli dan Teks.

## Fase 1 · Temuan dan perlindungan data

| Temuan di v0.5.0 | Penanganan dan cara memeriksa |
| --- | --- |
| Hasil pengenalan yang panjang dapat mengalahkan teks digital yang baik. | Saring derau dan karakter rusak dalam pemilihan otomatis. Pilihan sumber manual tetap tersedia di Teks. |
| Gambar dan diagram terlepas saat menyusun aliran teks. | Petakan koordinat PDF ke koordinat teks untuk menyisipkan potongan halaman sesuai urutan baca. |
| Tabel numerik dua kolom dapat terbaca sebagai dua paragraf. | Periksa kesejajaran dan isi numerik beberapa baris. Uji ini juga mencakup prosa dua kolom berisi angka. |
| Perubahan posisi paragraf dapat menggeser jalur elemen tersimpan. | Cari kutipan unik pada halaman yang sama bila posisi struktural gagal. Periksa sorotan setelah menyisipkan teks dari gambar. |
| Pemulihan perlu mempertahankan pengaturan dan koreksi. | Uji database sementara untuk halaman fisik 49, subhalaman 2, XPath, kutipan, aturan lokal, gaya buku dan kesamaan berkas setelah snapshot serta ZIP. HDZ diuji terpisah untuk gaya. |

Fase 1 memakai skema 9. Fase 7 menambahkan skema 10. Pilihan Adaptif disimpan dalam gaya buku menggunakan `pdf_adaptive`. Koreksi memakai aturan per buku yang sudah ada. Satu koreksi berlaku pada setiap kecocokan persis dalam satu bagian teks dengan kapitalisasi yang sama. Seleksi lintas format tidak selalu dapat dikoreksi sekaligus. Ekspor ZIP lengkap menyertakan aturan. HDZ hanya membawa gaya buku untuk pengaturan ini.

## Fase 2 · Perilaku dan batas

- Asli mempertahankan geometri halaman. Teks mengutamakan teks digital atau pengenalan satu halaman. Adaptif memakai dokumen PDF yang sama, lalu menggabungkan teks, gambar, garis vektor, rumus dan hasil pengenalan berdasarkan lokasi.
- Model Indonesia dan Inggris bawaan memproses paling banyak dua area gambar yang berpotensi berisi teks per halaman. Hasil area disimpan sementara dalam memori dokumen untuk empat halaman. Hasil area tidak menggantikan indeks OCR halaman penuh. Meninggalkan halaman membatalkan pekerjaan adaptif yang sedang aktif.
- Sisi kanvas terpanjang dibatasi sekitar 1.800 piksel. Halaman dengan banyak operasi grafis atau lebih dari 12 area menggunakan pratinjau halaman utuh. Buka Asli untuk memeriksa konten yang meragukan.
- Tabel bergaris dapat memiliki sel gabungan horizontal dan vertikal. Bentuk tabel harus tertutup, setiap batas harus dapat ditentukan dan teks harus berada di dalam sel. Batas analisis per tabel adalah 24 kolom, 100 baris, 600 petak dan 512 segmen garis. Bila garis putus, teks rusak atau bentuk sel ambigu, periksa gambar asli yang disertakan. Untuk tabel angka tanpa garis, posisi kolom yang konsisten membantu mempertahankan sel kosong. Tabel tanpa garis tidak dipakai untuk menyimpulkan sel gabungan.
- Rumus mempertahankan potongan asli. Bila posisi karakter mendukung, lapisan teks menandai pangkat, indeks bawah dan pembilang serta penyebut pecahan sederhana. Beberapa garis pecahan yang berbagi karakter ditampilkan bersama dan ditandai untuk diperiksa. Urutan matematis rumus bertingkat tetap perlu dibandingkan dengan Asli.
- Garis yang saling terhubung disatukan dalam satu ilustrasi. Batas gambar yang saling menyentuh kadang menyatukan dua objek yang berbeda. Pada naskah vertikal dengan arah eksplisit, kolom dibaca dari kanan ke kiri, lalu tiap kolom dari atas ke bawah. Tata letak campuran, tulisan miring dan label diagram yang diputar masih bisa ambigu.
- Pada halaman campuran, OCR hanya mengganti bagian rusak jika fragmen teks utuh masih ditemukan dalam urutan yang sama. Konflik mempertahankan teks asli dan menampilkan peringatan. Bila koordinat hasil pengenalan tidak kompatibel, hasil satu halaman tetap dapat dibaca lewat pemilihan sumber teks. Nomor halaman fisik dan indeks OCR tersimpan tidak berubah.
- Penanda [1] dengan paragraf [1] yang cocok pada halaman yang sama membuka catatan kaki. Sambungan paragraf menampilkan bagian akhir kalimat sebelumnya secara visual ketika awal halaman berikutnya diawali huruf kecil. Panjang konteks dibatasi. Seleksi, pembacaan suara dan indeks tetap mengikuti teks halaman fisik.

### Verifikasi penguatan Fase 2

- Jalankan `node --test apps/ui/tests/pdf*.test.mjs` dari akar proyek. Skenario meliputi tabel bersel gabungan, batas yang terputus, skala berbeda, glyph rusak, konflik OCR, kolom, rotasi, teks vertikal dan rumus. Jalankan `node --max-old-space-size=96 apps/ui/tests/reflow.bench.mjs` untuk memeriksa beban dokumen sintetis.
- Jalankan `pnpm --dir apps/ui dev` lalu buka `/tests/reflow.browser.html?grid` di server lokal dan aktifkan **Adaptif**. Pastikan tabel memiliki tujuh sel, judul Population meliputi dua kolom, Flores meliputi dua baris, angka 2 tampil sebagai pangkat, pecahan a per b utuh, teks di sebelah rumus tetap terpisah dan satu diagram tersambung terlihat. Ulangi pada lebar 320, 390, 820 dan 1280 piksel. Tanpa `?grid`, periksa dokumen campuran dan pergantian mode.
- Uji lanjutan pada perangkat Windows dan Android perlu mencakup PDF nyata dengan tabel lintas halaman, rumus bertingkat, naskah vertikal campuran, diagram saling menimpa dan pemindaian miring. Cocokkan isi, seleksi dan nomor halaman dengan Asli.

## Fase 3 · Pengenalan teks lokal

Di PDF **Asli**, buka **Kenali teks**. Bila ada beberapa metode, pilih **Bawaan Yomiri** untuk melihat pengaturan gambar dan paket bahasa.

- Pembersihan menyesuaikan kontras per petak dan mengurangi bintik terisolasi. Matikan jika tanda baca kecil menghilang. Opsi **Bahasa Indonesia + English** memakai kedua model sekaligus. Hasilnya tetap perlu diperiksa, terutama untuk huruf kecil, catatan tangan dan halaman buram.
- Mode otomatis memperkirakan kemiringan hingga 4° dan membandingkan arah baris. Di bawah skor 60, pembaca mencoba arah sebaliknya. Jika skor masih di bawah 35, pembaca dapat mencoba kedua arah tegak lurus. Saat pembersihan aktif, sebagian percobaan memakai gambar asli. Ada paling banyak empat percobaan per halaman. Pilihan putaran manual selalu dipertahankan.
- Skor memperhitungkan panjang kata dan mengabaikan nilai di luar rentang serta derau. Pemilihan mempertimbangkan banyaknya huruf dan angka yang pulih. Skor tinggi dari satu kata pendek belum cukup untuk mengganti paragraf yang sudah terbaca.
- **Pilih area halaman** mengikuti bahasa, pembersihan dan orientasi yang dipilih. Tarik untuk membatasi bagian yang dibaca lalu pilih **Baca area**. Hasil mempertahankan pemisah baris. Salin sebelum menutup panel atau mengganti pengaturan. Potongan tidak masuk ke indeks buku. Hasil satu halaman dipetakan kembali ke koordinat halaman asli untuk seleksi.
- Rentang halaman memakai nomor mulai 1 dan mencakup kedua batas. **Baca yang belum tersimpan** melewati halaman yang sudah memiliki teks tersimpan. Halaman kosong dilaporkan terpisah dan dapat dicoba lagi. Tiga kesalahan pemrosesan berturut-turut menghentikan antrean. **Jeda** menunggu halaman aktif selesai. **Batal** menghentikan antrean serta membatalkan pemrosesan bawaan yang masih berlangsung. Proses perangkat atau penyimpanan yang sudah dikirim dapat menyelesaikan halaman aktif. Jalankan rentang yang sama untuk melanjutkan sesudah menutup buku.
- **Periksa teks** menandai baris dengan kata berskor di bawah 65% bila mesin menyediakan skor. Simpan koreksi per baris untuk memperbarui teks serta indeks pencarian sekaligus. Kotak kata lama diganti dengan area baris yang dikoreksi. **Baca Ulang Halaman** meminta konfirmasi sebelum mengganti hasil. Hasil kosong, pemindaian otomatis dan penyimpanan yang memakai versi lama tidak dapat mengganti teks yang sudah ada. Bila versi berubah, buka kembali buku sebelum mencoba lagi.
- Untuk bahasa tambahan, pilih berkas LSTM `.traineddata` lokal tanpa kompresi hingga 32 MiB dan masukkan kode tiga huruf kecil. Perangkat memeriksa tabel komponen, jumlah karakter dan kecocokan tabel pengodean sebelum memasang berkas. Pemeriksaan struktur tidak menjamin mutu model. Pakai sumber tepercaya dan uji satu halaman contoh. Paket tambahan tidak diunduh otomatis.
- Ukuran per buku menghitung teks dan posisi tersimpan, di luar indeks dan ruang internal SQLite. Konfirmasi penghapusan juga menghapus koreksi hasil pengenalan. Buku dan aturan tampilan tetap ada.

### Verifikasi penguatan Fase 3

- Jalankan `node --test apps/ui/tests/ocrPreparation.test.mjs` serta `cargo test --locked -p yomiri-services -p yomiri-storage ocr` dari akar proyek. Tes mencakup gambar rusak, perbandingan hasil, jeda, pembatalan, batas waktu proses lokal, koreksi yang bersaing, kegagalan indeks dan paket bahasa terpotong.
- Jalankan `pnpm --dir apps/ui dev` lalu buka `/tests/ocr.browser.html` pada server lokal. Uji ini memakai model bawaan untuk membaca empat baris Indonesia dan Inggris pada 0°, 3°, 90°, 180° dan 270°. Periksa juga pembatalan saat menunggu dan saat mesin aktif, pembacaan area serta penggunaan kembali mesin setelah dibatalkan.
- Pada perangkat, gunakan salinan buku uji. Simpan koreksi, buka ulang, lalu cari teks baru. Periksa bahwa rentang yang sama melewati halaman itu. Coba baca ulang lalu batalkan. Periksa lagi teks, seleksi dan hasil pencarian. Uji tambahan perlu mencakup kamera ponsel, pencahayaan tidak merata, paket bahasa pihak ketiga dan buku panjang pada perangkat bermemori terbatas.

## Fase 4 · Profil, navigasi, dan kenyamanan

Pada buku yang teksnya dapat mengalir, termasuk mode PDF **Teks** dan **Adaptif**, buka **Aa**.

1. Di **Tampilan → Profil membaca**, pilih Novel, Akademik, Belajar bahasa, Malam hari, atau Membaca cepat. Pratinjau menampilkan contoh sebelum diterapkan. Simpan hingga 24 profil pribadi. Gaya khusus buku didahulukan, disusul format lalu pengaturan global. Gunakan **Reset format** untuk kembali ke pengaturan global pada format tersebut. Profil menyimpan tampilan tanpa menyalin daftar profil, aturan koreksi atau isi buku.
2. **Kenyamanan membaca** mengatur jarak kata, lebar baca, pemenggalan sesuai dukungan perangkat, kontras dan jadwal kertas gelap menurut jam lokal. Jam mulai dan akhir yang sama menonaktifkan interval. Dua halaman otomatis memerlukan mode halaman, layar nonponsel mendatar dan ruang baca minimal 700 piksel. Memilih tata letak manual mematikan pilihan otomatis.
3. Di **Halaman → Gestur dan navigasi**, atur area ketuk, aksi ketuk dua kali, penggunaan satu tangan, geser halaman, cubit untuk ukuran huruf, kecerahan kertas di sisi kiri, geser dua jari untuk bab, tombol samping tetikus dan touchpad. Gestur tambahan bersifat opsional. Kecerahan hanya mengubah tampilan bacaan. Gerakan mencubit dan kecerahan diterapkan saat jari dilepas.
4. Mode perpindahan mencakup lipatan, geser, pudar, dorong dan instan. Preferensi perangkat untuk mengurangi gerakan didahulukan. Gulir tetap tersedia sebagai tata letak. Pembaca dokumen tetap menggunakan navigasi dan perbesaran khusus formatnya. Layar penuh desktop memerlukan dukungan WebView dan keluar saat pembaca ditangguhkan oleh kunci atau dialog aplikasi.

Saat mengubah ukuran huruf atau beralih antara halaman dan gulir, pembaca mempertahankan paragraf acuan selama teksnya masih dapat ditemukan. Nomor halaman dapat berubah. Perubahan tampilan yang cepat disimpan berurutan untuk masing-masing buku. Jika penyimpanan terakhir gagal, pembaca kembali ke pengaturan terakhir yang berhasil disimpan. Nama profil pribadi harus unik, termasuk setelah normalisasi Unicode dan pengabaian huruf besar atau kecil.

**Verifikasi Fase 4**

- Jalankan `node --test apps/ui/tests/readerProfiles.test.mjs` untuk memeriksa cakupan profil, batas nilai, jadwal, gestur dan kegagalan penyimpanan.
- Jalankan `pnpm --dir apps/ui dev`, buka `/tests/reflow.browser.html?profiles` pada lebar 1280 piksel dan tunggu hingga teks terlihat. Jalankan `await window.demo.verify()` di konsol pada halaman baru. Hasil `PASS` memeriksa pemulihan tampilan saat penyimpanan gagal, posisi saat berganti mode dan perubahan ukuran huruf sesaat setelah membalik halaman. Halaman ini menggunakan buku contoh serta penyimpanan dalam memori.
- Pada perangkat sentuh, batalkan geseran dan pastikan halaman tetap. Geser satu jari untuk berpindah satu halaman. Aktifkan gestur tambahan lalu uji cubit, kecerahan di tepi kiri dan seleksi teks secara terpisah. Periksa kembali sesudah memutar perangkat dan membuka ulang buku di aplikasi.

## Fase 5 · Kamus dan bacaan dua bahasa

Seleksi kata atau frasa lalu pilih **Arti**. Pencarian memeriksa kamus aktif menurut urutannya. Bila tidak ada entri persis, Yomiri mencoba beberapa kemungkinan bentuk dasar. Periksa kata yang benar-benar ditemukan sebelum memilih arti. Deteksi bahasa menggunakan aksara, kata umum dan bahasa buku sebagai petunjuk. Pilihan arah Inggris–Indonesia bisa dibalik manual.

- **Dengarkan istilah** memakai suara lokal dan menjeda narasi. Panel menyimpan 20 pencarian singkat terakhir per buku. Gunakan **Hapus riwayat** untuk menghapus daftar tersebut.
- **Baca dua bahasa** menampilkan paragraf sumber dan padanannya di panel terpisah dari teks buku. Yomiri memilih frasa terpanjang yang dikenali, lalu mencoba padanan kata. Kata yang tidak dikenali tetap dalam bahasa sumber. Angka kata yang belum diterjemahkan membantu menilai cakupan. Hasil merupakan bantuan kosakata dengan keterbatasan tata bahasa dan konteks.
- Di **Penyimpanan**, pasang satu berkas UTF-8 TSV dengan kolom Inggris dan Indonesia, tanpa judul kolom. Contoh satu baris adalah `red fox` diikuti tab dan `rubah merah`. Maksimum 2 MiB, 30.000 baris dan 512 byte per kolom. Pasangan tambahan mengungguli daftar bawaan. Berkas tidak valid ditolak sebelum paket lama diganti. Menghapus paket tambahan mempertahankan daftar bawaan.
- **Simpan ke Kosakata** dari seleksi asli menyertakan contoh dan lokasi. **Kosakata → Contoh dan lokasi** menyimpan hingga 20 contoh terbaru per entri. Teks mengalir menggunakan posisi dan kutipan untuk memulihkan seleksi setelah tata letak berubah. PDF Asli kembali ke halaman fisik. Entri versi sebelumnya tetap bisa dibuka di bukunya meski belum memiliki lokasi terperinci.

**Perilaku saat membaca**

- Tanda baca, apostrof lurus atau melengkung, angka dan aksen Unicode dapat menjadi bagian frasa. Untuk frasa yang dimulai di posisi sama, padanan terpanjang didahulukan. Jika paket memuat beberapa padanan untuk kunci yang sama, baris terakhir di paket berlaku untuk arah tersebut. Yomiri memakai ejaan asli bila kata tidak dikenali.
- Panel menampilkan hingga 3.500 unit UTF-16 dari paragraf. Untuk menyimpan ke Kosakata, pilih istilah pendek hingga 240 unit. Riwayat mencatat pencarian hingga 100 unit dan menggabungkan perbedaan kapitalisasi serta spasi. Pencarian berikutnya menggantikan hasil sebelumnya meski respons kamus sebelumnya terlambat.
- Menyimpan ulang kata tanpa arti atau contoh baru mempertahankan data lama. Gunakan **Ubah arti** untuk mengosongkan definisi. Bila teks berubah dan sejumlah kutipan sama kuatnya, Yomiri memberi tahu bahwa kalimat asal belum ditemukan. Pada PDF Asli, lokasi mengikuti halaman seleksi.
- Setiap baris isi paket memerlukan tepat satu tab. Paket lama tetap tersedia bila pemasangan gagal. Bila paket tersimpan gagal dibaca, panel menampilkan pemberitahuan dan tetap menyediakan daftar bawaan.

**Verifikasi Fase 5**

- Jalankan `node --test apps/ui/tests/readerCompanion.test.mjs` serta `cargo test -p yomiri-storage --lib -- reader_state:: vocab_repo::`. Pengujian mencakup 30.000 pasangan, batas berkas, kesalahan saat menyimpan contoh, pemisahan buku serta penghapusan.
- Jalankan `pnpm --dir apps/ui dev`. Buka halaman baru `/tests/reflow.browser.html?profiles` dalam bahasa Indonesia. Saat teks terlihat, jalankan `await window.demo.verifyDictionary()` di konsol. Hasil `PASS` memeriksa seleksi, pilihan arti, terjemahan balik, contoh bergeser atau ambigu, respons terlambat dan urutan penghapusan riwayat. Halaman ini memakai penyimpanan dan kamus simulasi.
- Pada perangkat, buka kamus terpasang tanpa jaringan, dengarkan istilah saat narasi berjalan dan pastikan suara tidak tumpang tindih. Simpan dari halaman kedua PDF dalam tampilan dua halaman. Buka ulang aplikasi dan periksa halaman tujuan dari Kosakata.

## Fase 6 · Baca Suara dan Android

- Tekan ikon headphone untuk memulai sendiri. Dalam bab yang sama, pemutar memeriksa indeks dan cuplikan terakhir, lalu mencari kecocokan unik bila indeks bergeser. **Baca dari sini** pada seleksi mengutamakan teks yang dipilih. Tidak ada pemutaran otomatis saat aplikasi dibuka.
- Pengaturan pemutar memuat pilihan suara lokal, kecepatan, batas waktu, akhir bab, pengucapan dan penanda. Contoh aturan pengucapan adalah `Yomiri = Yo mi ri`. Aturan mengubah bunyi tanpa mengganti isi dokumen. Penyorotan tetap mengikuti rentang kalimat sumber. Estimasi waktu dan tombol ±10 detik bekerja menurut panjang teks, kecepatan dan batas segmen.
- Di Android, pemutar menyerahkan segmen bagian aktif ke layanan media lokal. Tombol notifikasi dan sesi media mengatur putar, jeda, kembali, lanjut dan berhenti. Interupsi sementara menjeda audio dan mengizinkan kelanjutan setelah fokus kembali. Pengguna dapat menonaktifkan jeda saat perangkat audio dilepas. Notifikasi tidak memuat judul buku atau isi kalimat.
- Layanan memerlukan suara perangkat yang dapat bekerja tanpa jaringan. Satu permintaan dibatasi 12.000 segmen dan 2.000.000 byte teks. Setelah bagian aktif selesai, kelanjutan membutuhkan WebView untuk menyiapkan bab atau halaman berikutnya. Aplikasi yang dihentikan tidak memutar ulang sendiri. Perangkat fisik perlu diuji untuk memastikan perilaku layar terkunci, penghematan baterai, perubahan rute audio dan fokus.
- Hingga fase 6, penyimpanan menggunakan skema 9. Riwayat, titik dengar, contoh dan paket frasa tambahan disimpan dalam basis data lokal. Gunakan cadangan basis data lengkap untuk memindahkan data pendamping ini. Ekspor kosakata dan sinkronisasi kosakata tetap menggunakan entri utama.

**Pemutaran dan pemulihan**

- Bila pemutar dijeda, berpindah kalimat atau melompat sekitar sepuluh detik hanya memindahkan posisi. Tekan **Putar** untuk melanjutkan. Perubahan pengucapan dan jeda mempertahankan keadaan pemutar. Aturan terpanjang mendapat prioritas dan hasil penggantian tidak diproses lagi.
- Dalam teks mengalir, **Bacakan dari teks ini** mengikuti rentang seleksi saat kalimat berulang. Sorotan mengikuti bagian kalimat yang sedang dibacakan tanpa mengubah isi buku. Jika suara terputus atau tidak merespons, pemutar berhenti pada bagian tersebut.
- Android membagi bab besar menjadi beberapa antrean dengan batas per permintaan di atas. Nomor segmen tetap dihitung dari awal bab. WebView diperlukan untuk menyiapkan antrean lanjutan. Saat pindah bab, pemutar menunggu teks tujuan dan dapat melewati hingga lima bagian kosong berturut-turut. **Akhir bab** menghentikan kelanjutan otomatis. Mengunci aplikasi menjeda narasi dan membuka kunci tidak memulai ulang suara.

**Verifikasi Fase 6**

- Jalankan `node --test apps/ui/tests/readerCompanion.test.mjs` dan `cargo test -p yomiri-storage --lib -- listening_position`. Uji mencakup batas byte, karakter Unicode, aturan pengucapan dan pembukaan ulang basis data.
- Jalankan `pnpm --dir apps/ui dev` lalu buka `/tests/reflow.browser.html?profiles&speech` dalam bahasa Indonesia. Pada halaman baru, jalankan `await demo.verifyDesktop()`, `await demo.verifyNative()` dan `await demo.verifySpeech()` berurutan di konsol. Untuk bab kosong dan akhir buku, buka `/tests/reflow.browser.html?profiles&speech&chapters` lalu jalankan `await demo.verifyChapters()`. Uji menggunakan buku contoh, suara simulasi dan penyimpanan dalam memori.
- Pada Android fisik, uji tanpa internet dengan suara terpasang. Matikan layar saat membaca, gunakan tombol notifikasi, lepas earphone, dan terima interupsi audio sementara. Periksa jeda manual selama interupsi, batas waktu, penguncian aplikasi, serta posisi setelah aplikasi ditutup dan dibuka lagi. Ulangi dengan suara lokal yang tidak tersedia.

## Fase 7 · Ingatan dan pencarian

- Buka panel **Cari** atau tekan Ctrl+F. **Ingatan** menampilkan kutipan, tiga istilah utama, maksimal dua sorotan, catatan terakhir dan titik baca terdahulu jika tersedia. Sesudah jeda 48 jam, tombol **Tinjau sebentar** muncul pada pemberitahuan saat melanjutkan buku. Estimasi bagian memakai 200 kata per menit.
- Pilih nama dalam teks lalu cari di buku. **Hindari spoiler** aktif secara bawaan. Batasnya adalah akhir seleksi atau teks yang terlihat saat panel dibuka. Di halaman tetap tanpa posisi teks yang dapat dipastikan, pencarian terlindungi hanya memakai halaman sebelumnya. Pencarian OCR dan anotasi terlindungi memakai bagian yang sudah dilewati. Batas mengikuti posisi, jadi bab yang dilompati juga bisa muncul. Membuka kembali panel memperbarui batas.
- Pilih frasa persis, semua kata dalam jendela 200 byte, atau satu kata dengan satu kesalahan ketik mulai dari empat huruf. Rentang dihitung dari satu, per bab untuk teks dan per halaman fisik untuk PDF. Pilih batang distribusi untuk mempersempit pencarian. **Teks dan OCR** memakai OCR jika tidak ada hasil digital pada halaman itu. Filter OCR mencari hasil pemindaian yang sudah tersimpan. Kirim kueri atau buka hasil untuk menyimpan riwayat, maksimal 20 per buku.
- **Indeks lokal** dibangun hanya atas permintaan. Indeks berisi salinan teks digital seluruh buku, termasuk bagian sesudah posisi baca. Batas teks 4 MiB per bagian dan 64 MiB per buku, di luar ruang indeks SQLite. Pembuatan berlangsung per kelompok maksimal 32 bagian dan dapat dihentikan lalu dilanjutkan. Pencarian tetap membaca bagian yang belum diindeks. OCR dan anotasi dibaca langsung agar koreksi berikutnya segera terlihat.
- Skema 10 menambahkan tabel teks, indeks FTS5, pemicu, dan penyimpanan model. Migrasi transaksional dijalankan pada basis data lokal. Buat cadangan lengkap sebelum memperbarui. Menghapus indeks mempertahankan buku, posisi dan anotasi. Ruang kosong di basis data dapat dipakai kembali meskipun ukuran berkas belum berkurang.

## Fase 8 · Asisten lokal dan paket

- Pilih **Tinjau konteks** atau **Cari → Asisten**. Pertanyaan digunakan untuk mencari kutipan dengan istilah terkait. Pilih kutipan untuk kembali ke sumber. Tandai dua kutipan untuk membandingkan konteks. Ringkasan memakai kalimat asli dari maksimal 16.000 byte terakhir. Latihan ingatan memakai kata dan kalimat dari sumber yang sama.
- Pengelolaan tersedia di **Pengaturan → Data** dan **Penyimpanan → Lokal**. Periksa penggunaan ruang indeks dan OCR per buku sebelum menghapus. Menghapus OCR juga menghilangkan koreksi. Pelepasan memori OCR menunggu pekerjaan yang sedang berjalan selesai. Paket frasa tetap berada di Penyimpanan.
- Pencarian berjalan tanpa model. Untuk perluasan istilah eksperimental, impor berkas vektor kata UTF-8 dalam format teks word2vec dengan SHA-256 tepercaya. Baris pertama berisi jumlah kata dan dimensi. Setiap baris berikutnya berisi satu kata lalu komponen angka yang dipisahkan spasi. Batas 16 MiB, 2–100.000 kata dan 2–512 dimensi. Sidik berkas diperiksa saat pemasangan dan pemakaian. Maksimal delapan istilah diambil berdasarkan kemiripan kosinus minimal 0,68. Model dibaca saat digunakan. Aplikasi tidak mengunduh model atau mengirim teks buku.
- Asisten bersifat ekstraktif. Model bahasa generatif, parafrasa otomatis dan unduhan model dari katalog belum tersedia.

### Cara asisten memilih sumber

- Asisten selalu memakai batas baca, termasuk ketika perlindungan spoiler di **Cari** dimatikan. Bagian aktif hanya menyumbang teks sampai akhir seleksi atau baris terakhir yang terlihat penuh. Bila posisi tidak tersedia atau teks melewati batas 4 MiB, asisten membatasi pencarian ke bagian sebelumnya. Pada halaman tetap, hasil OCR halaman aktif tidak dibuka secara otomatis.
- Setiap kalimat menyumbang paling banyak satu cuplikan. Kecocokan beberapa kata kunci yang berdekatan mendapat prioritas. Frasa persis mendapat bobot tambahan. Kata dari model memberi alternatif dengan prioritas lebih rendah. Cuplikan identik dalam satu bagian digabung, termasuk hasil dari teks digital dan OCR. Tampilan memuat maksimal 40 cuplikan. Pilih dua cuplikan untuk membandingkan dan pilih **Reset** untuk membatalkan pilihan.
- Tinjauan mengambil sampai tiga kutipan berbeda dan menampilkan asal teksnya. Jika bagian aktif belum memiliki teks yang terbaca, tinjauan mengambil satu bagian sebelumnya dan memakai OCR tersimpan bila teks digital kosong. Teks sebelum jendela tinjauan hanya dipakai untuk menghitung kemunculan kutipan. Pada dokumen mengalir, ketuk kutipan untuk menyorot kemunculannya. Ketepatan sorotan bergantung pada kesesuaian teks yang diekstrak dengan tampilan.
- Buka pertanyaan untuk melihat jawaban dari sumber. **Soal berikutnya** tersedia bila beberapa istilah cocok sebagai kata utuh. Setiap soal baru dimulai dengan jawaban tertutup.

### Pemulihan paket dan pengujian

- Pilih **Batal** untuk mempertahankan indeks, hasil pengenalan, atau paket. Pembatalan pemilih berkas mempertahankan sidik yang dimasukkan. Saat status salah satu kelompok gagal dimuat, kelompok lainnya tetap dapat diakses. Pilih **Coba lagi** untuk memuat ulang.
- Pemasangan memeriksa ukuran, sidik, struktur, jumlah baris, dimensi dan komponen setiap vektor sebelum mengganti paket. Berkas dengan entri kata identik, vektor nol atau angka tidak terhingga ditolak. Jika paket tidak dapat dipakai, pencarian berlanjut dengan kata asli. Pemasangan dan penggunaan vektor diproses bergiliran.
- Jalankan `cargo test -p yomiri-desktop --lib -- study:: word_model::`, `cargo test -p yomiri-formats --lib -- study::`, `cargo test -p yomiri-storage --lib -- reader_index::` dan `node --test apps/ui/tests/readerStudy.test.mjs`. Untuk interaksi, buka ulang `/tests/reflow.browser.html?profiles` melalui server pengembangan lalu jalankan `await window.demo.verifyStudy()`. Halaman uji memakai buku dan respons IPC simulasi. Ulangi dengan buku asli di perangkat sebelum rilis.

## Fase 9 · Referensi dan navigasi

Buka **Pratinjau referensi** di dekat penggeser progres. Pilih buku lokal dan masukkan nomor bagian atau halaman, lalu tekan **Ke**. Panel samping muncul mulai lebar 960 px. Pada layar sempit, panel bawah bisa ditutup dengan tombol tutup, Escape atau ketukan di luar panel.

- Panel referensi memiliki riwayat maju dan mundur sendiri. Pembaca utama tetap menyimpan posisi buku utama. Membuka buku lain lewat panel tidak mengubah tanggal terakhir dibaca. **Buka di pembaca** memindahkan bacaan utama secara sengaja.
- Bandingkan halaman PDF asli dengan tampilan teks yang menggunakan lapisan digital atau hasil OCR tersimpan. Panel ini tidak otomatis menjalankan pengenalan baru. Pada EPUB dan dokumen mengalir, nomor merujuk ke bagian dokumen. Penanda referensi menyimpan awal bagian atau halaman fisik. Nomor halaman hasil tata letak dapat berubah sesuai ukuran layar.
- Pilih **Catatan** atau **Kamus** untuk membaca referensi sambil mempertahankan buku utama. **Daftar pustaka** tampil jika judul bagian atau entri daftar isi dikenali. Pada buku utama, pilih rujukan catatan kaki untuk melihat isinya. Ketuk ilustrasi lokal untuk memperbesar.
- Setelah mengikuti tautan, gunakan **Kembali**, **Maju** atau **Kembali ke awal penelusuran**. Pilihan **Lanjutkan dari sini** memakai posisi sekarang. Riwayat menampung 40 lokasi termasuk titik awal.

### Ketepatan lokasi dan pemulihan

- Panah di **Referensi** menyimpan bagian, posisi gulir dan pilihan PDF asli atau teks. Beralih ke **Catatan** atau **Kamus** mempertahankan tempat terakhir di panel. Perubahan progres di pembaca utama tidak memuat ulang referensi. Penelusuran baru setelah mundur mengganti jalur maju.
- **Buka di pembaca** mempertahankan tujuan tautan di dalam bab, termasuk ketika buku berbeda. Penanda yang memiliki lokasi paragraf bisa dibuka langsung di sana. Untuk catatan teks, panel mencoba mencocokkan kutipan dengan isi bagian. Jika target tidak bisa ditemukan, periksa teks sumber. Penanda baru dari panel tetap mengacu ke awal bagian atau halaman fisik.
- Tautan lokal memakai jalur bagian dan fragmen yang sudah dibaca dari alamat. Nama berkas saja dipakai jika hanya ada satu calon yang cocok. Tautan eksternal tidak dibuka oleh panel. Catatan kaki yang terlambat dimuat tidak akan menimpa pilihan berikutnya. Tekan Escape untuk menutup pratinjau.
- Jika satu buku atau daftar penanda gagal dimuat, pilih **Coba lagi**. Isi yang tersedia tetap bisa dibaca ketika penanda gagal dimuat. Buku yang sudah berada di Sampah tidak bisa dibuka sebagai sesi referensi baru.

### Pengujian referensi

Jalankan `node --test apps/ui/tests/readerReferences.test.mjs` dan `cargo test -p yomiri-desktop --lib -- session::import_tests::referencing_a_book`. Pada server pengembangan, buka `/tests/reflow.browser.html?profiles&references`, kemudian jalankan `await window.demo.verifyReferences()`. Muat ulang halaman untuk setiap pengulangan. Uji menggunakan EPUB simulasi, PDF sintetis yang dirender langsung, serta respons IPC simulasi. Cakupan meliputi respons terlambat, pemulihan setelah kegagalan, perpindahan cepat antarbuku, riwayat, penanda ganda dan pemulihan tujuan setelah membuka tab. Validasi fisik Android tetap diperlukan.

## Fase 10 · Batas sumber daya dan persiapan rilis

Di **Pengaturan → Data → Paket & Penyimpanan**, pilih 0, 1, 2 atau 4 dokumen PDF yang boleh ditahan sementara setelah ditutup. Bawaan satu dokumen. Masa tunggu maksimal 12 detik. Dokumen yang sedang dibaca atau dibandingkan tetap aktif. Render halaman PDF referensi dibatasi sekitar tiga juta piksel dan 4.096 piksel pada sisi terpanjang.

### Penggunaan memori

- Mode Gulir merender jendela bergerak sampai 12 halaman. Tinggi halaman yang sudah diukur dipakai lagi saat kembali. Peralihan antara Asli dan Teks tetap menggunakan dokumen aktif meski batas cache nol.
- Sisi kanvas dibatasi 4.096 piksel. Anggaran kanvas utama adalah enam juta piksel untuk Tunggal, empat juta per halaman untuk Dua halaman dan dua belas juta dibagi antarkanvas untuk Gulir. Resolusi raster bisa berkurang saat zoom tinggi. Posisi teks dan tinta tetap mengikuti ukuran halaman di layar.
- Lapisan tinta memakai hingga tiga juta piksel per halaman dan melepas kanvas kosong. Batas piksel ini tidak mencakup memori mesin PDF, gambar terdekode, OCR, GPU atau WebView.
- Ketika aplikasi disembunyikan atau dikunci, pembaca melepas dokumen yang sudah tidak digunakan dan mengantrekan pelepasan mesin OCR setelah pekerjaan aktif selesai.

### Perlindungan perubahan

Penyimpanan tinta diurutkan per buku dan halaman. Membuka ulang halaman menunggu penyimpanan sebelumnya, termasuk penghapusan. Jika SQLite gagal menyimpan, salinan terakhir dipertahankan di memori selama proses hidup. Instalasi pembaruan tertunda selama masih ada perubahan yang gagal disimpan. Di Windows, batalkan penutupan jika muncul peringatan, kosongkan ruang penyimpanan lalu coba lagi. Penghentian proses secara paksa tetap dapat menghilangkan perubahan yang belum tersimpan.

Jika tinta gagal dibaca, pilih coba lagi. Pembaca menahan pengeditan agar data lama tidak tertimpa halaman kosong.

### Verifikasi sebelum publikasi

1. Gunakan pustaka uji v0.5.0 dan simpan cadangan terpisah. Catat posisi halaman 49, penanda, sorotan, coretan serta hasil OCR. Uji pembaruan NSIS dan WiX pada Windows terisolasi serta APK ARM64 bertanda tangan dengan kunci yang sama di Android. Verifikasi versi, peluncuran ulang dan isi pustaka.
2. Dalam mode pesawat, buka PDF campuran, lompat ke halaman 49, gulir ke akhir dan kembali. Ubah orientasi, profil dan zoom. Coba edit, hapus lalu batalkan coretan. Kunci layar dan buka kembali. Periksa audio latar belakang, penghentian proses setelah simpan dan pemulihan posisi.
3. Pada perangkat dengan RAM kecil, ulangi buka dan tutup dokumen serta pindah Asli, Teks dan Adaptif. Ukur waktu pembukaan dingin, latensi perpindahan halaman, kelancaran animasi dan puncak memori proses. Ulangi dengan cache nol dan empat. Selidiki jika penggunaan memori terus meningkat setelah semua buku ditutup dan mesin OCR dilepas.
4. Pada salinan pustaka, uji ruang hampir habis, pembatalan pemasangan dan paket yang gagal diverifikasi. Pastikan versi lama tetap bisa dibuka dan tidak ada data yang diganti diam-diam.

## Mengulang pengujian

Jalankan dari akar repositori dengan Node 24 dan dependensi UI terpasang.

```sh
node --max-old-space-size=96 --test --test-concurrency=1 apps/ui/tests/*.test.mjs
node --max-old-space-size=96 apps/ui/tests/reflow.bench.mjs
node apps/ui/tests/resources.browser.mjs
pnpm --dir apps/ui build
python .github/scripts/offline-policy.py
cargo fmt --all -- --check
cargo test --locked -p yomiri-storage
cargo clippy --locked -p yomiri-storage --all-targets -- -D warnings
```

Uji otomatis `resources.browser.mjs` membutuhkan Chrome lokal. Atur `CHROME_PATH` jika lokasinya berbeda. Skrip menjalankan Vite di alamat loopback dan menghapus profil browser sementara saat selesai.

Untuk uji browser jalankan `pnpm --dir apps/ui dev` dan buka `http://127.0.0.1:1420/tests/reflow.browser.html`. Halaman membuat PDF uji dalam memori serta membuka komponen reader yang dipakai aplikasi.

1. Pilih Adaptif. Pastikan gambar, teks “Buku dan pengetahuan”, keterangan gambar, diagram dan rumus terlihat sesuai urutan.
2. Tekan [1] dan periksa isi catatan. Seleksi “ocean”, ganti menjadi “sea” dan periksa bahwa teks sumber tetap “ocean”. Pratinjau browser menyimpan perubahan selama sesi saja.
3. Bandingkan letak frasa “book collection” di Teks dan Adaptif. Uji perpindahan cepat ke Asli dan pastikan hasil pemrosesan sebelumnya tidak menggantikan halaman aktif.
4. Ulangi pada layar sempit dan lebar. Periksa pergantian halaman, lebar dokumen, navigasi keyboard dan posisi toolbar.
5. Di Asli, baca area gambar dan periksa frasa “Buku dan pengetahuan”. Di Adaptif, terapkan profil Novel, uji ketuk dua kali dan cubit, lalu masuk dan keluar layar penuh pada desktop.
6. Pada aplikasi terpasang, uji PDF banyak halaman. Jeda, lanjutkan, batalkan dan buka lagi rentang yang sama. Koreksi satu baris lalu cari kata baru, tutup dan buka kembali buku. Periksa juga bahwa pengaturan satu format tidak mengubah format lain.
7. Pilih “ocean”, buka **Arti** lalu **Baca dua bahasa**. Periksa teks sumber, ubah arah bahasa, pasang TSV berisi frasa baru dan pastikan aturan baru bisa dihapus. Simpan kata yang sama dari dua lokasi lalu kembali ke masing-masing setelah mengubah ukuran huruf.
8. Di Android, pasang suara luring Indonesia dan Inggris, aktifkan mode pesawat, mulai narasi, matikan layar dan periksa pergantian kalimat. Uji notifikasi, headset, interupsi panggilan, batas waktu, akhir bab, lepas headset, buka kembali aplikasi dan lanjutkan. Ulangi dengan mesin suara tanpa paket luring dan pastikan aplikasi memberi pesan yang dapat dipahami.

9. Uji buku tiga bab dengan nama yang berulang, termasuk dua kemunculan di bab aktif. Pilih nama yang pertama, periksa batas cuplikan sebelum dan sesudah membuat indeks. Hentikan dan lanjutkan pengindeksan. Hapus indeks, lalu pastikan hasil, sorotan dan titik baca tetap ada.
10. Pasang model kecil dengan nilai SHA-256 salah lalu benar. Cari istilah terkait, bandingkan dua kutipan, kembali ke buku, lalu hapus paket. Ulangi tanpa koneksi. Periksa panel di lebar 320 dan 390 piksel.

11. Bandingkan dua PDF di panel referensi. Beralih ke tampilan teks, kembali dan maju, ganti orientasi, buka kamus, sematkan halaman dan tutup panel. Periksa progres kedua buku secara terpisah. Ulangi dengan cache nol.
12. Jalankan `cargo test --locked -p yomiri-desktop --lib indexed_thousand -- --nocapture` untuk mengukur pencarian berindeks pada 1.000 bagian sintetis. Angka ini mencakup pemindaian Rust dan SQLite tanpa IPC, jeda input dan render.

### Hasil lokal

Pada Windows dengan Node 24, pengukuran sebelum perubahan menghasilkan p95 0,84 ms untuk tata letak teks. Satu pengukuran setelah perubahan menghasilkan 0,92 ms untuk Teks dan 0,94 ms untuk komposisi Adaptif tanpa gambar. Sampel memuat 300 halaman sintetis setelah 20 pemanasan, dengan total 756.000 karakter. Angka ini mengukur penyusunan teks di memori. Waktu dekode PDF, rasterisasi, OCR dan tampilan perlu diukur terpisah.

Uji browser Chrome dengan berkas sintetis dilakukan pada lebar 320, 390, 860 dan 1366 piksel. Pemulihan sorotan menggunakan kutipan yang sama berhasil saat isi gambar muncul di atas kutipan. Uji berikutnya pada perangkat fisik perlu mencakup PDF pengguna, tekanan memori, penggunaan baterai, pemulihan setelah aplikasi ditutup dan gesture tabel Android. Sertakan uji installer Windows serta pembaruan bertanda tangan dalam pemeriksaan rilis.

### Verifikasi fase 9 dan 10

- Pada Windows, uji pencarian frasa lokal dengan 1.000 bagian sintetis dan 20 kecocokan memberikan p95 3.213 ms sebelum optimasi dan 5,32 ms sesudahnya untuk 20 pengulangan. Perubahan menggabungkan pemeriksaan ketersediaan OCR dan memakai indeks untuk memilih kandidat sebelum mengambil teks. Pengujian juga memastikan batas baca di bagian 501 tetap berlaku. Waktu diukur dalam build uji Rust tanpa IPC atau render UI.
- Pembuatan indeks tetap bertahap hingga 32 bagian. Untuk frasa ASCII minimal tiga karakter pada rentang yang sudah terindeks penuh, satu permintaan bisa memeriksa hingga 1.024 bagian. Pencarian teks tetap memeriksa isi kandidat dan membatasi pembacaan per kelompok.
- Uji unit dengan batas 96 MB membatasi memori generasi lama V8. Uji tata letak menggunakan 100.000 halaman logis. Uji Chrome terpisah menggunakan PDF sintetis 240 halaman potret dan lanskap pada lebar 320, 390, 820 dan 1.280 piksel dengan kepadatan 3×. Pemeriksaan mencakup halaman terakhir, lompatan cepat, pelepasan kanvas, batas piksel dan pergantian mode.
- Uji Rust membuat pustaka sintetis skema 9 di disk. Migrasi ke skema 10, pemulihan snapshot dan pembukaan ulang memeriksa posisi halaman 49, jangkar, catatan terhapus, penanda, indeks OCR, integritas SQLite dan relasi antartabel. Uji ini tidak menjalankan penginstal.
- Chrome lokal dengan dua PDF sintetis pada lebar 320, 390, 820 dan 1.280 piksel memverifikasi perbandingan, pin, kamus, catatan, zoom ilustrasi, pratinjau catatan kaki, maju dan mundur pada kedua panel serta penutupan dengan Escape.
- Verifikasi lokal mencakup kompilasi Rust Android ARM64, Kotlin debug dan manifest. Verifikasi perangkat fisik, pembaruan dari APK bertanda tangan, installer Windows dan uji kinerja perangkat masih diperlukan sebelum menyimpulkan kesiapan distribusi.
