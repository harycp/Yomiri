# Quiet Ivory — Design System Specification (`Yomiri`)

**Quiet Ivory** adalah pakem desain resmi untuk seluruh antarmuka **Yomiri** (*Yomi* + *Shiori* — *"Your books. Your quiet place."*, Desktop & Mobile). Dokumen ini menjadi acuan tunggal (_single source of truth_) bagi seluruh pengembangan UI agar setiap layar, panel, menu, popover, modal, dan kontrol pembaca memiliki rasa visual yang utuh, tenang, editorial, dan konsisten.

---

## 1. Filosofi & Prinsip Inti

1. **Content-First Monochrome ("Quiet Frame")**
   - Antarmuka aplikasi berfungsi sebagai bingkai sunyi di sekitar karya tulis. Sampul buku, ilustrasi komik, dan tipografi bacaan adalah satu-satunya pusat warna dan fokus visual.
   - Elemen chrome tidak boleh bersaing menarik perhatian pembaca melalui warna aksen terang, gradien dekoratif, atau garis batas berat.

2. **Zero Synthetic Blue / Indigo Chrome**
   - Seluruh tema kerja **dilarang keras** menggunakan warna biru tersaturasi, indigo, cyan, atau neon (`#5c78e2`, `#74ade8`, `#38bdf8`, slate kebiruan, `accent-blue`, atau ring fokus biru bawaan browser) pada tombol, tab aktif, sidebar, slider, checkbox, maupun kartu.
   - Semua interaksi utama memakai kontras monokrom karbon atau tinta kertas hangat.

3. **Tonal Layering Over Hard Borders**
   - Pemisahan ruang dibentuk melalui gradasi _luminance_ permukaan (`--hr-bg` → `--hr-surface` → `--hr-elevated`) dan sudut membulat yang lembut.
   - Garis batas (`--hr-border` / `--hr-border-subtle`) hanya digunakan seperlunya untuk elemen melayang (_popover_, _menu_, _modal_), pembatas panel vertikal utama (`border-r` / `border-l` / `border-t` / `border-b`), serta kontainer `.hr-card` / `.hr-input`. Hindari membungkus item daftar atau sampul buku dengan kotak ber-border kaku (`rounded border`).

4. **Warm Paper & True Carbon Craftsmanship**
   - Tema terang memakai kertas hangat yang lembut di mata (`#f6f6f4` / `#f3ede2`), bukan putih klinis yang menyilaukan.
   - Tema gelap memakai karbon netral sejati (`#18181a`), bukan navy atau abu-abu kebiruan, agar nyaman untuk sesi baca berjam-jam.

5. **Human-Centric Copy (Zero Developer Jargon)**
   - Gunakan bahasa Indonesia atau Inggris yang ringkas dan alami sesuai pilihan pembaca di **Pengaturan → Umum → Bahasa aplikasi**. Daftarkan teks antarmuka di `apps/ui/src/lib/en.ts` dan tampilkan dengan `tr`. Pertahankan bahasa asli isi buku, metadata, dan catatan pengguna.
   - Jangan pernah mengekspos istilah implementasi internal (`SQLite`, `FTS5`, `LocalVault`, `WAL-Safe`, `Mencari di Rust`, `Tabs: 0`, path direktori OS) pada header, placeholder pencarian, footer, atau toast status. Informasi diagnostik vault hanya berada di **Pengaturan**.

6. **Strict Brand Hygiene**
   - Semua CSS custom properties menggunakan prefiks `--hr-*`, primitif UI menggunakan prefiks `.hr-*`, atribut CSS kustom memakai `data-yomiri-app-css`, dan font kode menggunakan `.font-mono-hr`. Tidak boleh ada penamaan merek pihak ketiga di kode maupun teks UI.

---

## 2. Sistem Token Warna & Tiga Tema Resmi

Sumber implementasi: [yomiri-theme.css](../apps/ui/src/styles/yomiri-theme.css)

Aplikasi menyediakan tiga tema global melalui atribut `data-theme` pada root dokumen (`obsidian_dark` sebagai nilai `:root` default):

### 2.1 Permukaan, Batas, Teks & Aksen Utama

| Kategori          | Token CSS            | `obsidian_dark` (Default)   | `paper_light`          | `warm_sepia`             | Peran & Aturan Pakai                                                                                             |
| :---------------- | :------------------- | :-------------------------- | :--------------------- | :----------------------- | :--------------------------------------------------------------------------------------------------------------- |
| **Canvas**        | `--hr-bg`            | `#18181a`                   | `#f6f6f4`              | `#f3ede2`                | Latar kanvas utama pustaka, panggung baca, footer, container `.hr-segment`, dan input inset.                     |
| **Surface**       | `--hr-surface`       | `#202023`                   | `#eeeeea`              | `#eae2d3`                | Panel samping (TOC, Inspector, Note Drawer), kartu `.hr-card`, search bar header, `.hr-pill-btn`, `.hr-select`.  |
| **Elevated**      | `--hr-elevated`      | `#28282c`                   | `#ffffff`              | `#faf6ee`                | Permukaan melayang: `.hr-popover`, `.hr-menu`, modal dialog, Zen Card, dan pin badge catatan.                    |
| **Tab Chrome**    | `--hr-tab-bar`       | `#141416`                   | `#eaeae5`              | `#e4dbc9`                | Latar dasar strip tab atau bar sekunder terdalam.                                                                |
| **Active Tab**    | `--hr-active-tab`    | `#202023`                   | `#f6f6f4`              | `#f3ede2`                | Tab aktif bila memakai strip tab bertingkat.                                                                     |
| **Hover**         | `--hr-hover`         | `#2a2a2e`                   | `#e6e6e1`              | `#ddd3c0`                | State hover item daftar, tombol ikon, tombol ghost, dan baris kartu.                                             |
| **Selected**      | `--hr-selected`      | `rgba(255, 255, 255, 0.08)` | `rgba(0, 0, 0, 0.065)` | `rgba(74, 59, 44, 0.09)` | State aktif untuk `.hr-nav-item`, `.hr-segment-btn`, `.hr-pill-btn`, `.hr-btn-ghost`, tab header, dan `TocTree`. |
| **Border**        | `--hr-border`        | `#2e2e33`                   | `#e1e1db`              | `#d8cebc`                | Border standar untuk `.hr-popover`, `.hr-menu`, `.hr-input`, checkbox non-aktif, dan thumb scrollbar.            |
| **Border Subtle** | `--hr-border-subtle` | `#26262a`                   | `#e8e8e3`              | `#e0d6c4`                | Pembatas panel (`border-r/l/t/b`), `.hr-card`, `.hr-card-inset`, `.hr-select`, serta bingkai halaman PDF.        |
| **Text Primary**  | `--hr-text`          | `#ececef`                   | `#1c1c1e`              | `#2c241d`                | Judul, isi utama, teks aktif, thumb slider, dan cincin aktif swatch.                                             |
| **Text Muted**    | `--hr-text-muted`    | `#9a9aa2`                   | `#68686f`              | `#6e6052`                | Subjudul, nama penulis, ikon sekunder, label form, dan border fokus `.hr-input`.                                 |
| **Text Faint**    | `--hr-text-faint`    | `#64646c`                   | `#9b9ba1`              | `#9a8b7b`                | Placeholder input, metadata pendukung, label uppercase kecil, dan chevron pasif.                                 |
| **Accent**        | `--hr-accent`        | `#e4e4e7`                   | `#2c2c30`              | `#4a3b2c`                | Latar CTA utama (`.hr-btn-primary`, `.hr-btn-primary-sm`), checkbox tercentang, link bacaan.                     |
| **Accent FG**     | `--hr-accent-fg`     | `#141416`                   | `#ffffff`              | `#faf6ee`                | Warna teks/ikon di atas `--hr-accent`.                                                                           |
| **Accent Hover**  | `--hr-accent-hover`  | `#ffffff`                   | `#000000`              | `#2c241d`                | State hover tombol CTA utama.                                                                                    |

### 2.2 Aksen Semantik & Bayangan (_Elevation_)

Warna semantik memakai saturasi yang diredam (_muted editorial tones_) dan **hanya** digunakan untuk menyampaikan arti fungsional (status, bahaya, atau penanda bacaan), **bukan** sebagai hiasan layout.

| Token CSS     | `obsidian_dark` | `paper_light` | `warm_sepia` | Penggunaan yang Diizinkan                                                                                        |
| :------------ | :-------------- | :------------ | :----------- | :--------------------------------------------------------------------------------------------------------------- |
| `--hr-amber`  | `#d9b36c`       | `#b07a1a`     | `#a87428`    | Ikon bookmark aktif, peringatan konflik impor `.hdz` / perlu masuk ulang, highlight aktif pencarian.             |
| `--hr-green`  | `#8fb583`       | `#4f7f4a`     | `#55794f`    | Status berhasil / konfirmasi selesai / indikator sinkronisasi sehat.                                             |
| `--hr-red`    | `#d9777b`       | `#c2493f`     | `#b04a44`    | Aksi destruktif (`[data-danger="true"]`, hapus permanen, cabut perangkat, hapus catatan/bookmark) & kartu error. |
| `--hr-purple` | `#b494c4`       | `#7e5a8c`     | `#81587f`    | Penanda kategori minor / tag khusus bila diperlukan.                                                             |

**Bayangan (_Shadows_):**

- `--hr-shadow`:
  - `obsidian_dark`: `0 12px 32px rgba(0, 0, 0, 0.5)`
  - `paper_light`: `0 12px 32px rgba(20, 20, 24, 0.14)`
  - `warm_sepia`: `0 12px 32px rgba(44, 36, 29, 0.16)`
- `--hr-cover-shadow` & `--hr-cover-shadow-hover`: Bayangan dua lapis (_contact shadow_ tipis + _ambient shadow_ lembut) khusus sampul buku fisik `.hr-cover`.

### 2.3 Transparansi Dinamis (`color-mix`)

Bila membutuhkan variasi opasitas dari warna tema aktif, gunakan `color-mix(in srgb, ...)` alih-alih nilai `rgba(...)` yang di-hardcode per tema:

- **Range slider track**: `color-mix(in srgb, var(--hr-text) 25%, transparent)`
- **Seleksi teks PDF (`.hr-pdf-text-layer ::selection`)**: `color-mix(in srgb, var(--hr-text) 24%, transparent)`
- **Heatmap statistik (`StatsDashboard`)**: 4 tingkat opasitas berbasis `var(--hr-text)` (mis. `10%`, `26%`, `50%`, `82%`) di atas latar sel netral `--hr-bg`.
- **Reading Ruler Overlay**: Garis rambut amber hangat netral `rgba(217, 160, 70, 0.4)` agar terasa seperti mistar baca di atas semua tema tanpa warna neon.

---

## 3. Sistem Tipografi

### 3.1 Font Stacks

| Peran                           | Font Stack                                                                                             | Aturan Pemakaian                                                                                                                                                                                                                                            |
| :------------------------------ | :----------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **UI Sans (Default)**           | `"Inter", "Segoe UI", -apple-system, BlinkMacSystemFont, sans-serif`                                   | Seluruh teks antarmuka, tombol, tab, menu, badge, form, statistik, dan readout angka.                                                                                                                                                                       |
| **Brand Wordmark**              | `"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif` (italic, `letter-spacing: -0.02em`) | Wordmark `Yomiri` di header (`25px`) dan tanda tangan editorial pada kartu kutipan (`QuoteCardModal`).                                                                                                                                                      |
| **Editorial Empty Cover**       | `Georgia, "Times New Roman", serif`                                                                    | Judul buku pada `EmptyCover` saat buku tidak memiliki gambar sampul.                                                                                                                                                                                        |
| **Monospace (`.font-mono-hr`)** | `"JetBrains Mono", "Cascadia Code", "Fira Code", Consolas, monospace`                                  | **KHUSUS** `<textarea>` CSS Kustom (di `SettingsPanel` & `TypographyInspector`) dan blok `pre`/`code` di dalam `.hr-reader-prose`. **DILARANG** dipakai untuk badge pintasan (`Ctrl+F`), angka halaman, persentase, kredensial, atau statistik UI. |

### 3.2 Hirarki Ukuran & Angka Tabular

- **Base Font Size**: `13px` pada `html, body, #root` dengan `-webkit-font-smoothing: antialiased`.
- **Tabular Numerals (`tabular-nums`)**: **Wajib** digunakan pada seluruh angka yang berubah atau sejajar kolom—indikator halaman (`Hal 2 / 553`), persentase progres (`48%`), angka KPI statistik, jumlah perubahan sinkronisasi, slider readout (`18 px`, `1.6`), dan badge pintasan (`Ctrl+F`, `Ctrl+K`).
- **Skala Tipografi UI**:
  - `10px–11px`: Metadata tersier, status sinkron/chapter, sub-label kontrol, badge format uppercase (`tracking-wide uppercase`).
  - `12px–12.5px`: Tombol toolbar (`.hr-btn-ghost`, `.hr-pill-btn`, `.hr-segment-btn`), subjudul kartu, meta buku di grid.
  - `13px–14px`: Input, menu item, item navigasi sidebar (`.hr-nav-item`), judul kartu buku (`.hr-cover` caption), teks body pengaturan dan sinkronisasi pribadi.
  - `15px–20px`: Judul modal & section heading (`font-semibold`).
  - `22px–26px`: Angka KPI utama (`tabular-nums font-semibold`) & wordmark `Yomiri`.

### 3.3 Tipografi Isi Buku (`.hr-reader-prose`)

- Warna teks mengikat `--hr-reader-fg` (dengan fallback `var(--hr-text)`).
- Heading scale proporsional terhadap ukuran font pembaca: `h1: 1.65em`, `h2: 1.35em`, `h3: 1.15em` (`font-weight: 600`, `line-height: 1.3`, `break-after: avoid`).
- Paragraf mengikuti variabel dinamis `--hr-paragraph-gap` dan `--hr-paragraph-indent`.
- Blockquote memiliki aksen garis kiri `3px solid var(--hr-accent)` di atas latar `--hr-surface` (`border-radius: 0 4px 4px 0`).
- Catatan kaki EPUB3 (`aside[epub\:type*="footnote"]`, dll.) disembunyikan inline dan ditampilkan via `FootnotePopover`.

---

## 4. Geometri, Radius, Spasi & Elevation

### 4.1 Skala Sudut Membulat (_Border Radius_)

Konsistensi bentuk di **Quiet Ivory** mengikuti tingkat kedekatan dan ukuran elemen:

| Elemen                                   | Nilai Radius                  | Kelas / Primitif                                                                                                                        |
| :--------------------------------------- | :---------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- |
| **Sampul Buku Fisik**                    | `3px 5px 5px 3px`             | `.hr-cover` (kiri lebih tegas seperti punggung buku, kanan lebih halus)                                                                 |
| **Checkbox Kustom**                      | `5px`                         | `input[type="checkbox"]`                                                                                                                |
| **Item Daftar TOC & Mini Cover**         | `6px` (`rounded-md`)          | `TocTree` row, thumbnail sampul mini di `QuoteCardModal`, `BookMetadataModal`, `SendToKindleModal`                                      |
| **Tombol Segmented Aktif**               | `7px`                         | `.hr-segment-btn`                                                                                                                       |
| **Item Menu, List Buku & Halaman PDF**   | `8px` (`rounded-lg`)          | `.hr-menu-item`, `BookCard` (list), halaman `PdfCanvasViewer`                                                                           |
| **Input, Select & Segmented Track**      | `10px`                        | `.hr-input`, `.hr-select`, `.hr-segment`                                                                                                |
| **Menu, Card Inset & Sub-Kartu Sidebar** | `12px` (`rounded-xl`)         | `.hr-menu`, `.hr-card-inset`, kartu pencarian/catatan/bookmark di sidebar, kandidat metadata, daftar perangkat aktif, `BookCard` (card) |
| **Kartu Konten Utama**                   | `14px`–`16px` (`rounded-2xl`) | `.hr-card`, KPI stats, kartu Penyimpanan, note card di `NotesWorkspace`, Zen Focus Card                                        |
| **Popover & Modal Dialog**               | `16px` (`rounded-2xl`)        | `.hr-popover`, `CommandPalette`, `QuoteCardModal`, `BookMetadataModal`, `SendToKindleModal`, modal konflik `.hdz`                       |
| **Rail Navigasi Kiri**                   | `0 999px 999px 0`             | `.hr-nav-item` (rata tepi kiri, kapsul di kanan)                                                                                        |
| **Tombol, Pill, Search Bar & Tab**       | `999px` (`rounded-full`)      | `.hr-btn-primary`, `.hr-btn-primary-sm`, `.hr-pill-btn`, `.hr-btn-ghost`, `.hr-icon-btn`, search pill, reader tab pill                  |

### 4.2 Ritme Spasi & Dimensi Bar

- **Library Header**: `h-14` (`56px`), `px-3`, `gap-3`.
- **Reader Top Bar**: `h-12` (`48px`), `px-3`, `border-b var(--hr-border-subtle)`.
- **PDF Secondary Toolbar**: `h-11` (`44px`), `px-3`, `border-b var(--hr-border-subtle)`.
- **Reader Footer Scrubber**: `h-10` (`40px`), `px-5`, `border-t var(--hr-border-subtle)`.
- **Library Footer**: `h-12` (`48px`), `px-6`, `gap-5`.
- **Lebar Panel Samping**:
  - Sidebar Pustaka: `w-60` (`240px`)
  - Sidebar Reader (TOC/Cari/Bookmark/Catatan): `w-68` (`272px`)
  - Inspector Tipografi (`Aa`): `w-[328px]` (`328px`, 3 tab ringkas `Tampilan | Halaman | Bantu`)
  - Note Editor Drawer: `280px`–`640px` (_resizable_, default `352px`)
- **Z-Index Layers**:
  - Reader Prose & Visual Highlights: `z-[1]`
  - PDF TextLayer: `z-[2]`
  - Note Pin Badges Overlay: `z-[4]` / `z-10`
  - PDF Vector Ink Canvas: `z-[10]`
  - Selection / Footnote / Overlap Popover & Context Menu Backdrop: `z-40`–`z-50`
  - Status Toast: `z-[70]`
  - `.hr-menu` Dropdown: `z-80`

---

## 5. Katalog Primitif & Pola Interaksi

### 5.1 Tombol (_Button Hierarchy_)

| Primitif                 | Ukuran                                                | Latar & Teks                                                                  | Kapan Digunakan                                                                                                                                                |
| :----------------------- | :---------------------------------------------------- | :---------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`.hr-btn-primary`**    | `h: 38px`, `px: 18px`, `14px semibold`                | `--hr-accent` / `--hr-accent-fg`, hover `--hr-accent-hover`                   | CTA utama layar (`Impor`, CTA empty-state pustaka, aksi konfirmasi modal utama). Maksimal 1–2 per layar.                                                       |
| **`.hr-btn-primary-sm`** | `h: 32px`, `px: 14px`, `12.5px semibold`              | `--hr-accent` / `--hr-accent-fg`, hover `--hr-accent-hover`                   | CTA utama di dalam panel padat, modal, atau inspector (`Simpan Catatan`, `Sinkronkan Sekarang`, `Masuk`, `Kirim ke Kindle`, `Terapkan Metadata`, `Unduh PNG`). |
| **`.hr-pill-btn`**       | `h: 32px`, `px: 13px`, `12.5px medium`                | `--hr-surface` / `--hr-text-muted`, aktif `--hr-selected`, hover `--hr-hover` | Tombol kontrol kapsul sekunder (`Aa`, `Uji Koneksi`, `Salin SVG`, `Tutup`, aksi export).                                                                       |
| **`.hr-btn-ghost`**      | `h: 30px`, `px: 10px`, `12px medium`                  | `transparent` / `--hr-text-muted`, aktif `--hr-selected`, hover `--hr-hover`  | Kontrol toolbar ringan (`← Pustaka`, `Fit Lebar`, `Fit Halaman`, `Tinta PDF`, `Ekspor`).                                                                       |
| **`.hr-icon-btn`**       | `34×34px` (header `38px`, reader `32px`, mini `28px`) | `transparent` / `--hr-text-muted`, aktif `--hr-hover` / `--hr-text`           | Tombol ikon tunggal berbentuk lingkaran sempurna (`PanelLeft`, `Cloud`/`RefreshCw`, `ArrowUpDown`, `Command`, `Sun/Moon`, `•••`, navigasi panah).              |

> Aturan bahaya: Gunakan atribut `data-danger="true"` pada `.hr-menu-item`, `.hr-pill-btn`, atau `.hr-btn-ghost` agar warna teks menjadi `var(--hr-red)` secara konsisten.

### 5.2 Navigasi, Segmented Control & Prinsip Anti-Rumit (_Progressive Disclosure_)

- **Rail Kiri (`.hr-nav-item`)**: Tinggi `40px`, `font-size: 13.5px`, `line-height: 1.45` (menjaga ekor huruf `p`, `g`, `y` tetap utuh), `white-space: nowrap`, ikon `flex-shrink: 0`, radius kapsul hanya di sisi kanan (`0 999px 999px 0`). Item aktif memakai latar `var(--hr-selected)` dan `font-weight: 600` (tanpa garis aksen vertikal warna-warni di kiri). Kelompok utama, **Rak Buku**, dan grup bawah (**Statistik Baca · Sinkronisasi · Pengaturan**) dipisahkan garis halus `var(--hr-border-subtle)` agar hierarki langsung terbaca.
- **Segmented Control (`.hr-segment` & `.hr-segment-full`)**: Jalur luar berlatar `var(--hr-bg)` (`padding: 3px`, `radius: 10px`), tombol dalam `h: 28px`, `radius: 7px`. Wajib gunakan **`.hr-segment-full`** (`display: flex; width: 100%` dengan tombol `flex: 1; white-space: nowrap`) untuk seluruh kontrol tab/mode selebar penuh agar setiap opsi simetris tanpa ruang kosong maupun label patah 2 baris (`Tampilan | Halaman | Bantu`, `Umum | Baca | Data | Integrasi`, `Lokal | Sinkronisasi | Email`, `Tunggal | Dua | Gulir`, `Gulung | Geser | Mati`, `Isi | Cari | Bookmark | Catatan`).
- **Prinsip Progressive Disclosure (Anti-Rumit)**:
  1. **Tab 1-Kata & Maksimal 3–4 Tab**: Hindari halaman gulir panjang yang menumpuk semua pengaturan sekaligus; kelompokkan secara tematis dengan label 1 kata yang tidak pernah terpotong.
  2. **Preset 1-Klik Sebelum Slider Detail**: Sediakan pilihan cepat yang langsung pas (mis. *Kenyamanan baca*: `Ringkas | Nyaman | Lega`; *Target baca*: `15 | 30 | 45 | 60 mnt`; 6 warna kertas favorit) sebelum menyodorkan slider halus atau 20 opsi lengkap.
  3. **Form Kontekstual & Lipatan Lanjutan**: Form konfigurasi untuk fitur opsional (Kunci Aplikasi, Obsidian, Anki, KOReader, Email Kindle, Alamat Server Pribadi, Aturan Teks, Pintasan Keyboard, Gaya Lanjutan) **hanya tampil saat sakelar diaktifkan atau lipatan dibuka**—jangan pernah memajang dinding input kosong saat fitur dalam keadaan mati.

### 5.3 Kartu, Input & Kontrol Form

- **`.hr-card` vs `.hr-card-inset`**: Gunakan `.hr-card` (`--hr-surface`, `radius: 14px`) di atas latar `--hr-bg`. Bila ada kartu bersarang, baris perangkat aktif, kandidat metadata, atau area pratinjau di dalam panel yang berlatar `--hr-surface`, gunakan `.hr-card-inset` (`--hr-bg`, `radius: 12px`) agar kontras tonal tetap terjaga.
- **`.hr-input` & `.hr-select`**: Border `1px solid` halus, tidak menggunakan `ring` biru saat fokus; cukup ubah `border-color` ke `var(--hr-text-muted)`.
- **Input Pencarian Kapsul**: Pencarian global di header (`h-10 rounded-full bg-[var(--hr-surface)]`) dan pencarian di sidebar (`h-8 rounded-full bg-[var(--hr-bg)]`) tampil bersih tanpa border kotak.
- **Toggle Switch Quiet Ivory (`.hr-switch`)**: Sakelar pil monokrom (`34×20px`, trek `--hr-border` saat mati, `--hr-accent` + kenop `--hr-accent-fg` saat aktif) **wajib digunakan** untuk seluruh sakelar on/off fitur di seluruh aplikasi (`Aa`, Pengaturan Global, Sinkronisasi, Kartu Kutipan, Kirim ke Kindle, Kenali Teks, Katalog Buku). Hindari checkbox kotak mentah untuk pengaturan fitur.
- **Checkbox & Range Slider Kustom**:
  - `input[type="checkbox"]` hanya dipakai untuk daftar pilih majemuk padat (mis. kategori sorot teks atau daftar aturan aktif) dengan gaya global (`16×16px`, `radius: 5px`, `--hr-accent` + centang `--hr-accent-fg`).
  - `input[type="range"]` memakai track tipis `3px` (`color-mix` 25%) dan thumb bulat `14px` warna `var(--hr-text)`.

### 5.4 Menu, Popover, Drawer & Swatch Warna

- **`.hr-menu`**: `min-width: 180px`, `padding: 6px`, `radius: 12px`, `--hr-elevated`, `1px solid var(--hr-border)`, `--hr-shadow`.
- **`.hr-popover`**: `radius: 16px`, `--hr-elevated`, `1px solid var(--hr-border)`, `--hr-shadow`.
- **Modal Backdrop**: Overlay layar penuh `rgba(0, 0, 0, 0.55)`.
- **Double-Ring Swatch Invariant**:
  Setiap swatch bulat/kotak untuk memilih warna (tema, kertas bacaan, warna highlight, grup kata, template kartu kutipan) **wajib** memakai efek cincin ganda via `boxShadow`:
  - Aktif: `"0 0 0 2px var(--hr-elevated), 0 0 0 3.5px var(--hr-text)"` _(sesuaikan warna gap dalam dengan permukaan induknya, mis. `--hr-surface` atau `--hr-bg`)_
  - Non-aktif: `"inset 0 0 0 1px var(--hr-border)"` _(atau `"inset 0 0 0 1px rgba(128,128,128,0.35)"` untuk palet pastel)_

---

## 6. Spesifikasi Layout per Tampilan Aplikasi

### 6.1 Identitas Logo & Pustaka Utama (`BrandMark.tsx` + `App.tsx` + `BookCard.tsx` + `EmptyCover.tsx`)

- **Identitas Logo Resmi (Yomiri Stamp)**
  - Gunakan SVG asli berukuran 280 × 280 di `apps/ui/src/assets/brand/`. Pertahankan kemiringan, tepi bergerigi dan bidang merah jingga pada prangko. Warna ini khusus untuk logo.
  - Komponen **`<BrandMark />`** dan kartu kutipan memakai `yomiri-mark-light.svg` untuk latar terang atau sepia dan `yomiri-mark-dark.svg` untuk latar gelap. Favicon mengikuti tema sistem.
  - Ikon sistem menggunakan stamp terang. Foreground adaptif Android memiliki ruang untuk masker peluncur.
  - Jalankan `node apps/ui/scripts/generate-icons.mjs` dari akar proyek setelah mengganti SVG Light atau membuat ulang proyek Android. Skrip memakai CLI Tauri dari dependensi UI dan memperbarui `apps/desktop/icons/` serta ikon peluncur di `apps/desktop/gen/android/` jika tersedia.
  - **Titik Tampil**: Layar Intro Pembuka (`SplashIntro.tsx`, `<BrandMark />` polos berukuran besar `136px` langsung di atas kanvas tanpa kotak/latar + wordmark `Yomiri` `34px` + tagline *"Your books. Your quiet place."* + bar progres tipis `2px`, tampil `~1.15s` sambil memuat pustaka lalu memudar halus), Header Desktop (`28px` + wordmark `Yomiri` serif italic), Header & Drawer Mobile (`26px` + wordmark), Layar Kunci Aplikasi (`56px` polos), serta tanda tangan Kartu Kutipan.
- **Header**: Toggle sidebar (`38px`), `<BrandMark />` + wordmark `Yomiri` serif italic (`25px`), pil tab buku terbuka (`Pustaka` + judul buku ringkas), search pill di tengah (`max-w-[420px]`), akses cepat **Penyimpanan** untuk cadangan lokal dan sinkronisasi pribadi, tombol cepat **Kunci Aplikasi** (saat kunci aktif), dan ikon `Urutkan`, `Palet Perintah`, `Tema` + tombol split-pill `Impor` di kanan.
- **Cover Grid (Default)**:
  - Grid responsif `repeat(auto-fill, minmax(coverSize, 1fr))` dengan `coverSize` `110px`–`230px` dan `gap: 30px 26px`.
  - Sampul `aspect-[2/3.05]` diletakkan langsung di atas `--hr-bg` tanpa kotak kartu. Memiliki guratan punggung kiri halus (`.hr-cover::after`) dan efek terangkat `translateY(-3px)` saat hover.
  - Di bawah sampul hanya ada maksimal 2 blok informasi: judul (`line-clamp-2`) dan satu baris meta sunyi (`Baru` / `4.3%` / `Selesai` di kiri + tombol `•••` di kanan). Menu `•••` memuat aksi: `Buka Buku`, `Edit & Cari Metadata`, `Kirim ke Kindle`, `Tandai Selesai / Belum Dibaca`, `Favorit`, `Pindah ke Rak`, `Ekspor Paket .hdz`, dan `Hapus ke Sampah`.
- **EmptyCover**: Bila sampul belum tersedia, render sampul tipografis dari 8 palet kertas/kain editorial (`#6d5443`, `#444f40`, `#4f4352`, `#2e2e32`, `#8b7050`, `#7b4540`, `#d8cfbd`, `#c4bdb0`) dengan garis pemisah tipis dan font Georgia Serif.
- **Detailed Card & Compact List**: Gunakan hover tonal `hover:bg-[var(--hr-hover)]` dan progress bar monokrom tipis `h-[3px]` (`--hr-text-muted` di atas `--hr-border`).

**Pemilihan buku** berlaku pada buku lokal yang ditampilkan di pustaka, rak, hasil penelusuran, Pilih Bacaan, dan Sampah. Tampilkan tanda pilihan hanya selama mode pilih. Batasi **Pilih semua** pada daftar yang sudah dimuat. Seret dari tanda pilihan untuk memilih atau membatalkan satu rentang. Area lain tetap bisa digulir di ponsel. Dukung Ctrl+A, Shift+klik, Shift+panah, dan Esc saat fokus ada di daftar. Konfirmasikan penghapusan permanen dan tampilkan jumlah buku sebelum memprosesnya.

### 6.2 Ruang Baca (`ReaderWorkspace.tsx`, `TocTree.tsx`, `PdfCanvasViewer.tsx`, `FixedDocumentViewer.tsx`, `ComicViewer.tsx`, `OcrPopoverControl.tsx`)

Panel dua bahasa menempatkan teks asli di atas padanan frasa lokal dalam satu panel kamus yang bisa digulir. Tampilkan jumlah kata yang belum diterjemahkan. Pertahankan isi asli dokumen, sorotan dan jangkar seleksi. Simpan kontrol pengucapan, estimasi waktu, lompat singkat dan penanda audio di panel pemutar agar bilah utama tetap ringkas. Notifikasi layar kunci hanya memuat nama aplikasi dan kontrol umum.

Pada pengembangan v0.6.0, pemilih mode PDF menggunakan satu segmen **Asli | Teks | Adaptif**. Pertahankan warna asli ilustrasi, tampilkan konteks lanjutan dengan tinta lebih ringan, dan biarkan tabel lebar menerima geseran sendiri. Koreksi tersedia pada seleksi singkat yang dapat diganti utuh.

- **Top Bar (`h-12`)**: Tombol ghost `← Pustaka`, ikon panel kiri, ikon pencarian buku (`Ctrl+F` aktif di seluruh format termasuk teks hasil pengenalan gambar), ikon **Baca Suara** (`Headphones`), ikon bookmark (`--hr-amber` hanya saat halaman ditandai), tombol ikon **Kirim ke Kindle**, info judul + bab ringkas, stepper halaman `tabular-nums`, dan pil `Aa`.
- **Kontrol Baca Suara (`ReadAloudBar.tsx`)**: Bilah sekunder tonal (`--hr-surface`, `border-b var(--hr-border-subtle)`) dengan tombol putar/jeda, kalimat sebelum/berikutnya, kecepatan (`0.5×`–`2.5×`), pemilih suara lokal, dan pengatur waktu tidur (`Mati` / `15` / `30` / `45` / `60 mnt` / `Akhir bab`). Kalimat aktif disorot murni via `::highlight(hr-read-aloud)` tanpa mutasi DOM.
- **Popover Kamus Lokal (`DictionaryPopover.tsx`)**: Memakai `.hr-popover rounded-2xl`, entri arti ter-sanitasi di dalam `.hr-dict-scope` + tautan silang antar-entri, tombol **Simpan ke Kosakata**, serta pemicu dari `SelectionPopover` (**Arti** & **Baca dari sini**).
- **Single-Active TOC (`TocTree.tsx`)**: Hanya boleh ada **satu** node TOC aktif pada satu waktu. Node aktif memakai latar `--hr-selected`, teks `--hr-text`, dan `font-weight: 600` (tanpa garis aksen mencolok).
- **Kanvas Baca Utama & Animasi Balik Halaman (`ReaderWorkspace.tsx`, `PaperTurnOverlay.tsx`, `paperAudio.ts`)**:
  - **Saat Diam (Resting State)**: Kanvas bacaan **wajib 100% bersih, rata, dan full-bleed** menggunakan satu warna kertas seragam (`effectivePaperColors.bg`) tanpa bingkai kartu mengambang, tanpa latar meja yang digelapkan, tanpa garis bayangan tepi kiri, dan tanpa pola bintik tekstur.
  - **Standar Tipografi Default (Editorial Book Measure)**: `Literata Serif 19px`, spasi baris `1.80`, jarak paragraf `16px`, margin samping `72px` (~66–74 karakter/baris pada layar desktop), margin atas/bawah `44px`, jarak dua halaman `56px`, perataan `Rata kanan-kiri` (dengan pemenggalan kata otomatis). Stylesheet prioritas pengguna (`data-yomiri-user-typo`) disisipkan tepat setelah CSS penerbit EPUB agar seluruh kontrol di panel `Aa` selalu langsung bekerja pada setiap buku.
  - **Saat Membalik Halaman (Desktop dan Android)**: Animasi gulung kertas silinder penuh tepi-ke-tepi (`Single`, dengan tembus tinta tipis cerminan teks yang mengikuti lipatan) dan balik punggung buku 3D poros tengah (`Double`) **hanya muncul selama transisi halaman atau tarikan tetikus dari tepi luar 16% atau geseran jari horizontal dari area bacaan**, dilengkapi suara membalik kertas prosedural offline via Web Audio API.
  - **Panel Tipografi (`TypographyInspector.tsx`)**: 3 tab ringkas (`Tampilan | Halaman | Bantu`), kontrol ukuran huruf `A− / A+` di posisi paling atas, 6 warna kertas cepat + lipatan 20 warna lengkap, preset 1-klik (`Ringkas | Nyaman | Lega`), toggle switch `.hr-switch` dengan keterangan 1 baris, dan seluruh opsi lanjutan (detail jarak, aturan ganti teks, konversi aksara, gaya lanjutan buku) terlipat rapi.
- **Stage & Overlays**:
  - Pin catatan melayang memakai lingkaran `h-5 w-5 rounded-full` berlatar `--hr-elevated`, border warna sorotan catatan, dan ikon `var(--hr-text)`.
  - Pita bookmark di sudut kanan atas halaman memakai `--hr-accent` / `--hr-accent-fg` atau penanda sunyi.
  - Zen Focus Card dan Return Banner tampil sebagai permukaan melayang bersih (`rounded-2xl` / `rounded-full`).
- **Fixed-Layout (PDF, XPS/OXPS, OFD, PPTX/PPT, DjVu & Komik)**:
  - Toolbar sekunder memakai `h-11` dengan `.hr-segment` (`Tunggal | Dua halaman | Gulir`), `.hr-segment` perpindahan mode PDF (`Asli | Teks | Adaptif`), `.hr-btn-ghost` untuk seluruh aksi ringan (`Sampul solo`, `Tinta PDF`, `Kenali teks`, `Catatan pembicara`, `Fit lebar`, `Fit halaman`), tombol zoom `30×30`, dan kartu halaman `rounded-lg border bg-white shadow-lg` dengan border `--hr-border-subtle`.
  - **Popover Kenali Teks (`OcrPopoverControl.tsx`)**: Memakai `.hr-popover` (`p-4`), grup dalam memakai `.hr-card-inset`, pemilih bahasa bersih, checkbox kustom Quiet Ivory global, bar progres tipis `3px` + tombol **Batal**, tombol utama `.hr-btn-primary-sm` (**Baca Halaman**) / `.hr-pill-btn` (**Baca Semua**), dan footer **Salin teks** / **Hapus hasil** — tanpa aksen biru maupun istilah teknis (`OCR`, `Tesseract`, `WinRT`, `Cache`).
  - **Panel Catatan Pembicara (`FixedDocumentViewer.tsx`)**: Panel lipat tonal (`--hr-surface`, `border-t var(--hr-border-subtle)`) di bawah panggung slide untuk `PPTX`/`PPT`.

### 6.3 Sub-Halaman Workspace (`NotesWorkspace`, `StatsDashboard`, `SettingsPanel`, `QuoteCardModal`)

- **Catatan & Sorotan (`NotesWorkspace.tsx`)**: Top bar menyatu dengan `.hr-segment` tipe anotasi, tombol cepat **Obsidian** & **Anki**, panel ekspor lipat di dalam `.hr-card` dengan sakelar `.hr-switch`, pencarian kapsul, filter tag berbentuk pil, dan kartu catatan `.hr-card rounded-2xl`.
- **Statistik Baca (`StatsDashboard.tsx`)** memakai lima kartu ringkasan, grafik batang atau garis, kalender interaktif dengan legenda intensitas, dan daftar buku berdasarkan durasi. Filter buku dan periode berlaku untuk seluruh ringkasan. Pisahkan panel target semua buku untuk periode berjalan. Buka perjalanan lengkap dari menu buku atau peringkat. Ringkasan sesi fokus tetap memberi akses ke buku dan tidak menutup pembaca.
- **Pengaturan Global (`SettingsPanel.tsx` & `Phase5SettingsSections.tsx`)**: Dikelompokkan menjadi **4 tab 1-kata** (`.hr-segment-full`: **`Umum | Baca | Data | Integrasi`**) agar tidak menumpuk dalam satu guliran panjang:
  - `Umum`: 3 kartu tema berdeskripsi singkat, target baca harian 1-klik (`15 | 30 | 45 | 60 mnt`), pencarian web dengan alamat kustom terlipat, **Kunci Aplikasi** (form PIN/sandi hanya muncul saat dibuka/aktif), dan pembaruan aplikasi.
  - `Baca`: font kustom, kamus offline (`.hr-switch`), pintasan keyboard terlipat, dan gaya tampilan lanjutan terlipat (tanpa istilah *"CSS"*).
  - `Data`: cadangan perpustakaan & paket buku, ekspor/impor catatan, titik pulih otomatis, dan lokasi penyimpanan.
  - `Integrasi`: Obsidian, Anki, dan KOReader — masing-masing bergantung pada sakelar `.hr-switch` di header sehingga form hanya muncul saat fitur diaktifkan.
- **Studio Kartu Kutipan (`QuoteCardModal.tsx`)**: Modal `.hr-popover` dengan 5 palet editorial tenang (`Obsidian`, `Editorial`, `Sepia`, `Graphite`, `Sage` — nol gradien neon), `.hr-segment-full` rasio aspek (`4:5 | 9:16 | 1:1 | 16:9 | Auto`). Pratinjau, PNG dan SVG memakai satu tata letak. Sisakan ruang untuk kontrol Story dan bagi kutipan panjang menjadi slide bernomor. Enam tata letak tersedia, yaitu Editorial, Minimal, Bookish, Classic, Signature dan Cinematic. Bookish dan Cinematic memerlukan sampul. Palet dari sampul dan penekanan frasa hanya berlaku pada karya yang diekspor dan pratinjaunya. Pertahankan kontrol geser, ekspor ZIP dan berbagi PNG di Android. Gunakan sakelar `.hr-switch` untuk catatan pribadi, sampul, dan progres. Sertakan catatan hanya jika pengguna memilihnya. Pasangkan logo stamp dengan tanda tangan `Yomiri` serif miring. Kosongkan sudut kanan atas kartu kutipan. Jangan sertakan nama bab atau label halaman. Bila teks sudah diawali tanda petik, gunakan garis aksen pendek agar tanda petik tidak berulang. Batasi judul buku di bagian bawah hingga dua baris. Progres baca disembunyikan secara bawaan dan muncul di bagian bawah ketika diaktifkan.

### 6.4 Sinkronisasi, Metadata & Pengiriman (`StorageWorkspace`, `BookMetadataModal`, `SendToKindleModal`)

- **Penyimpanan** memakai tiga tab Lokal, Sinkronisasi dan Email. Gunakan kartu untuk ukuran berkas lokal, daftar buku yang hilang, snapshot dan cadangan lengkap. Aksi sinkronisasi dijalankan manual.
- **Privasi** memakai sakelar per layanan beserta keterangan data yang dibagikan. Sediakan tombol Matikan semua.
- **Pembaruan** menampilkan versi, ukuran, progres, pembatalan dan hasil verifikasi. Tawarkan pemasangan hanya pada paket yang sudah diverifikasi. Tunggu ketukan **Pasang** atau **Pasang dan mulai ulang**. Tampilkan opsi jaringan dan simpan manual di bagian yang bisa dilipat.
- **Katalog** menampilkan direktori lokal yang bisa dicari sebelum pengguna memilih sumber. Pencarian lintas koleksi dibuka sesuai kebutuhan dengan pilihan maksimal tiga sumber. Riwayat unduhan berada dalam bagian terlipat. Tampilkan kategori, nama dan deskripsi setiap sumber. Tampilkan sampul otomatis saat hasil mendekati layar. Gunakan sampul tipografi saat gambar tidak tersedia.
- **Edit & Cari Metadata (`BookMetadataModal.tsx`)**:
  - Modal `.hr-popover rounded-2xl` dua kolom berisi form edit detail buku (`.hr-input`) + pratinjau sampul dan panel pencarian online berdasarkan ISBN, judul, atau penulis.
  - Daftar kandidat disajikan dalam `.hr-card-inset rounded-xl` dengan sampul mini, badge sumber editorial netral, dan tombol `Terapkan` yang langsung memperbarui metadata serta mengunduh sampul tervalidasi secara lokal.
- **Kirim ke Kindle (`SendToKindleModal.tsx`)**:
  - Tampilkan ukuran berkas, batas 50 MB dan tujuan Kindle. Gunakan email pribadi yang dikonfigurasi di Penyimpanan.

### 6.5 Ekosistem Lokal & Keamanan (`VocabWorkspace`, `OpdsCatalogWorkspace`, `Phase5SettingsSections`, `AppLockOverlay`)

- **Kosakata (`VocabWorkspace.tsx`)**: Pencarian kapsul, filter per buku, kartu entri `.hr-card rounded-2xl` menampilkan kata, arti, konteks kalimat, dan tautan lompat ke buku, plus tombol ekspor **CSV** dan kirim langsung ke **Anki** (`.hr-pill-btn`).
- **Katalog Buku (`OpdsCatalogWorkspace.tsx`)**: Direktori koleksi publik dengan tombol katalog tersimpan yang dapat digulir, dialog tambah katalog pribadi `.hr-popover`, dan daftar buku dengan tombol **Unduh** langsung ke pustaka (`tabular-nums` ukuran & progres).
- **Bagian Pengaturan Ekosistem (`Phase5SettingsSections.tsx`)**: Kartu `.hr-card rounded-2xl` terpisah dan rapi untuk **Kamus Lokal** (impor `.mdx`/`.ifo`, aktif/nonaktif, hapus), **Integrasi Catatan** (folder Markdown/Obsidian + auto-sinkron & koneksi Anki lokal), **Sinkron Progres KOReader**, **Pintasan Keyboard** (perekam tombol interaktif + deteksi bentrok + kembalikan bawaan), **Kunci Aplikasi** (PIN/Kata Sandi + kunci otomatis saat diam), dan **Pembaruan Aplikasi** (periksa rilis resmi dan unduh installer).
- **Layar Kunci Aplikasi (`AppLockOverlay.tsx`)**: Layar penuh netral `var(--hr-bg)` dengan kartu tengah `.hr-card rounded-2xl`, input PIN/Kata Sandi monokrom, serta hitungan mundur cooldown yang tenang bila salah berkali-kali.

### 6.6 Antarmuka Mobile Android (`useIsMobile.ts`, `App.tsx`, `ReaderWorkspace.tsx`)

- **Safe-Area & Edge-to-Edge**: Android membatasi WebView dengan inset bilah sistem, kamera dan papan ketik. Area aplikasi tetap memakai `viewport-fit=cover` serta utilitas `.hr-safe-top`, `.hr-safe-bottom`, dan `.hr-safe-x` agar status bar, *notch*, dan bilah gestur Android tidak pernah menumpuk di atas header, navigasi, atau scrubber baca.
- **Header Ringkas & Pocket Bookshelf**: Setiap halaman memiliki satu judul dan hanya menampilkan aksi yang relevan. Header pustaka menampilkan wordmark `Yomiri`, pencarian, sinkronisasi jika dikonfigurasi dan **`+ Impor`**. Impor buku hanya tampil di pustaka utama. Grid sampul ponsel otomatis menampilkan **3 sampul buku per baris** (`minmax(102px, 1fr)`) dengan sub-bar filter ringkas tanpa slider berdesakan.
- **Navigasi Bawah 5 Tab & Slide-Over Drawer**: Bilah bawah monokrom `var(--hr-tab-bar)` berisi **`Buku` | `Catatan` | `Kosakata` | `Katalog` | `Menu`** dengan kapsul aktif halus `var(--hr-selected)` (tanpa biru aksen). Tab `Menu` membuka drawer samping (`.hr-drawer-left`) berisi *Terakhir Dibaca*, *Favorit*, *Rak Buku*, *Statistik Baca*, *Penyimpanan*, *Pengaturan*, *Sampah*, dan *Kunci Aplikasi*.
- **Ruang Baca Imersif & Bottom Sheet**: Saat membuka buku di ponsel, bilah bawah disembunyikan, margin halaman disesuaikan (`16–26px`), mode dua kolom otomatis menjadi satu kolom, dan header/scrubber disembunyikan otomatis (ketuk zona tengah untuk tampil/sembunyi, ketuk tepi kiri/kanan atau geser horizontal untuk pindah halaman). Lipatan kertas mengikuti jari saat membaca per halaman. Gestur yang dibatalkan harus kembali ke halaman awal. Pertahankan seleksi teks, gulir vertikal, zoom, dan tinta PDF. Panel *Isi/Cari/Bookmark/Catatan* tampil sebagai slide-over drawer, sedangkan `TypographyInspector` (`Aa`) dan `NoteEditorDrawer` tampil sebagai *bottom sheet* `rounded-t-2xl` (`.hr-sheet-up`).

---

## 7. Standar Copywriting & Kebersihan Bahasa

| Konteks               | Yang Dilarang                                          | Standar **Quiet Ivory**                                                                         |
| :-------------------- | :----------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| Placeholder / Loading | `Cari ... (SQLite FTS5)`, `Mencari di Rust...`         | `Cari frasa di seluruh buku…`, `Mencari…` (elipsis tipografis `…`)                              |
| Status Pustaka        | `...diimpor ke LocalVault`, `...ke Trash`              | `...diimpor ke perpustakaan.`, `Buku dipindahkan ke Sampah.`                                    |
| Penamaan Fitur        | `Quote Card Studio`, `WAL-Safe Snapshot`               | `Kartu Kutipan`, `Cadangan & Snapshot` / istilah pembaca yang wajar                             |
| Status Sinkronisasi   | `Row-level LWW delta commit`, `Keyring secret missing` | `Tersinkron baru saja`, `Tersimpan aman di sistem`, `Perlu masuk ulang`                         |
| Tombol & Tab          | Kata teknis internal (`Engine`, `Query`, `Index`, `OCR`, `Reflow`, `Cache`, `WinRT`, `Tesseract`, `TTS`, `SpeechSynthesis`, `OPDS XML`, `JSON-RPC`, `Argon2`, `XPointer`, `Semver`, `CSS Kustom`, `Regex`, `LTR/RTL`, `Bionic Reading`, `Semantik`, `SMTP`, `Path-Style URL`, `Unknown Author`) | Kata kerja & istilah pembaca langsung (`Impor`, `Buka`, `Isi`, `Cari`, `Catatan`, `Kenali teks`, `Asli | Teks | Adaptif`, `Hapus hasil`, `Baca Suara`, `Baca dari sini`, `Arti`, `Kosakata`, `Katalog Buku`, `Kunci Aplikasi`, `Simpan`, `Sinkronisasi`, `Gaya lanjutan`, `Pola lanjutan`, `Kiri → Kanan`, `Fokus awal kata`, `Sorot jenis teks`, `Email Pribadi`, `Penulis tidak diketahui`) |

---

## 8. Anti-Patterns & Daftar Periksa (Quality Gate)

Setiap perubahan UI di **Yomiri** wajib lolos pemeriksaan berikut sebelum dianggap selesai:

1. **Zero Synthetic Blue Check**: Tidak ada `#74ade8`, `#5c78e2`, `#38bdf8`, `accent-[...]`, atau warna biru aksen di chrome UI.
2. **Zero Boxy Wireframe Cards**: Tidak ada `rounded border` kaku untuk membungkus sampul buku, halaman bacaan diam, atau item navigasi/list.
3. **Zero Monospace Readouts**: `.font-mono-hr` hanya muncul pada input gaya lanjutan (`<textarea>`) dan blok kode isi buku—tidak pernah dipakai pada angka halaman, persentase, statistik, kode verifikasi, atau label pintasan.
4. **Zero Technical Jargon**: Tidak ada string `SQLite`, `FTS5`, `LocalVault`, `Rust`, `WAL-Safe`, `OCR`, `Reflow`, `Tesseract`, `WinRT`, `Cache`, `TTS`, `SpeechSynthesis`, `OPDS`, `JSON-RPC`, `Argon2`, `XPointer`, `Semver`, `CSS Kustom`, `Regex`, `LTR/RTL`, `Bionic Reading`, `SMTP`, atau `Unknown Author` di copy antarmuka pengguna (kecuali catatan teknis di luar UI).
5. **Single-Line Navigation & Symmetric Segments**: Seluruh `.hr-nav-item` tampil 1 baris utuh tanpa memotong ekor huruf (`line-height: 1.45`) dan seluruh kontrol segmented selebar penuh memakai `.hr-segment-full`.
6. **Three-Theme Verification**: Setiap komponen baru terbaca jelas dan harmonis di ketiga tema: **Obsidian Dark**, **Paper Light**, dan **Warm Sepia**.
7. **Brand Leak Check**: Nilai pemindaian nama merek pihak ketiga (sesuai daftar larangan di `AGENTS.md`) adalah `0` di seluruh file UI, CSS, dan dokumentasi.

## 9. Rekap dan akses baca

- Tampilkan **Lanjut membaca** sebagai satu baris ringkas yang dapat digeser di pustaka utama tanpa filter. Gunakan sampul kecil, judul, posisi baca, dan satu garis progres. Pembaca bisa menyembunyikannya.
- Panel **Rekap baca** dibuka sesuai permintaan. Tampilkan periode kalender secara eksplisit. Gunakan stempel untuk pencapaian yang sudah diraih dan pertahankan area aman di atas serta bawah Story.
- Kelompokkan waktu baca, hari aktif, buku dibaca, dan pencapaian dalam empat kolom di panel lebar atau dua kolom di panel sempit. Tombol periode menyediakan navigasi mundur dan maju serta jalan kembali ke periode berjalan. Tombol panah kiri dan kanan juga dapat berpindah slide saat fokus pada tombol pratinjau.
- Pratinjau dan ekspor kartu memakai komposisi yang sama. Mulai setiap rekap tanpa judul dan sampul buku. Gunakan angka agregat untuk anotasi dan pertahankan isi catatan tetap pribadi.

## Referensi dan tampilan berdampingan

- Tombol referensi berada di dekat penggeser progres. Lebar layar mulai 960 px memakai panel samping. Layar yang lebih sempit memakai panel bawah dengan area aman dan tombol tutup. Fokus kembali ke pembaca saat panel ditutup.
- Gunakan tata letak netral untuk teks dan gambar. Riwayat referensi terpisah dari posisi buku utama. Membuka catatan atau kamus tidak menambah penanda. Tombol sematkan memakai penanda buku yang sama dengan pembaca utama.
