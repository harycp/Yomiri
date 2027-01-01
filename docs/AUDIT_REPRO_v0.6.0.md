# Reproduksi audit Yomiri v0.6.0

[Hasil dan keputusan](PRODUCTION_READINESS_v0.6.0.md)

Cuplikan berikut merekam eksperimen diagnostik terhadap versi saat audit. Keduanya sengaja mencetak hasil aktual. Kode keluar nol menunjukkan eksperimen selesai. Bandingkan hasil dengan kriteria penerimaan. Saat membuat tes regresi permanen, ubah setiap eksperimen menjadi tes mandiri yang gagal bila perilaku buruk kembali.

## A01–A03 · Penyimpanan Windows

Gunakan checkout uji di Windows. Simpan blok Rust sebagai berkas baru `crates/yomiri-storage/tests/readiness_local_probe_060.rs`. Jalankan dari akar proyek dengan `cargo test --locked --offline -p yomiri-storage --test readiness_local_probe_060 -- --nocapture`. Probe hanya membuat vault sementara. Biner PDF minimal di sini adalah muatan untuk uji arsip dan tidak dibuka oleh parser PDF.

| Baris keluaran | Hasil saat audit | Yang harus dijamin |
| --- | --- | --- |
| HDZ locked | failed true, original preserved false | Ekspor gagal dan arsip lama tetap identik |
| SNAPSHOT as FULL | accepted true, old book still listed false, restored binary exists false | Tolak pemulihan yang tidak lengkap sebelum mengganti pustaka |
| FULL valid | true | Berkas kontrol tetap tersedia |
| FULL missing | exported true, restored true, book exists false | Jangan laporkan ekspor atau pemulihan lengkap jika biner wajib hilang |
| INK | failed read true, export succeeded with ink [] | Laporkan kegagalan, jangan hasilkan arsip yang mengaku lengkap |

```rust
use std::{fs, io::Read, os::windows::fs::OpenOptionsExt};
use yomiri_models::{Book, BookFormat, InkLineStyle, InkObject, InkToolKind, PdfInkPage};
use yomiri_storage::StorageEngine;
#[test]
fn check_audit() {
    let dir = tempfile::tempdir().unwrap();
    let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
    let mut book = Book::new("Audit", "Local", "audit-a", BookFormat::Pdf);
    let sample = dir.path().join("sample.pdf");
    fs::write(&sample, b"%PDF-1.4\nsynthetic\n%%EOF").unwrap();
    let path = storage
        .vault()
        .import_book_file(&book.id, "pdf", &sample)
        .unwrap();
    book.local_path = Some(path.to_string_lossy().to_string());
    storage.upsert_book(&book).unwrap();
    let ink_page = PdfInkPage {
        book_id: book.id.clone(),
        page_index: 2,
        items: vec![InkObject::Stroke {
            id: "s1".to_string(),
            tool: InkToolKind::Pen,
            color: "#e53131".to_string(),
            opacity: 1.0,
            width_norm: 0.004,
            dash: InkLineStyle::Solid,
            points: vec![[0.1, 0.2, 0.5], [0.3, 0.4, 0.6]],
        }],
        updated_at: None,
    };
    storage.save_pdf_ink_page(&ink_page).unwrap();

    let hdz = dir.path().join("sample.hdz");
    storage.export_book_hdz(&book.id, &hdz).unwrap();
    let old = fs::read(&hdz).unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let overwrite = storage.export_book_hdz(&book.id, &hdz);
    drop(locked);
    println!(
        "HDZ locked export failed {} original preserved {} valid before {} after {}",
        overwrite.is_err(),
        fs::read(&hdz).unwrap() == old,
        old.len(),
        fs::metadata(&hdz).unwrap().len()
    );
    let src = storage.create_snapshot(10).unwrap();
    let dest = tempfile::tempdir().unwrap();
    let target = StorageEngine::open_in_vault(dest.path()).unwrap();
    let original = Book::new("Existing", "Local", "existing", BookFormat::Txt);
    target.upsert_book(&original).unwrap();
    let applied =
        target.restore_full_vault_backup(&storage.vault().snapshots_dir().join(src.file_name));
    let exists = target
        .get_book(&book.id)
        .unwrap()
        .and_then(|b| b.local_path)
        .is_some_and(|p| std::path::Path::new(&p).is_file());
    println!(
        "SNAPSHOT as FULL accepted {} old book still listed {} restored binary exists {}",
        applied.is_ok(),
        target.get_book(&original.id).unwrap().is_some(),
        exists
    );
    let backup = dir.path().join("normal.zip");
    storage.export_full_vault_backup(&backup).unwrap();
    target.restore_full_vault_backup(&backup).unwrap();
    let loaded = target
        .get_book(&book.id)
        .unwrap()
        .unwrap()
        .local_path
        .unwrap();
    println!(
        "FULL valid book readable {}",
        std::path::Path::new(&loaded).is_file()
    );
    let incomplete = dir.path().join("incomplete.zip");
    fs::rename(&path, dir.path().join("detached.pdf")).unwrap();
    let exported = storage.export_full_vault_backup(&incomplete);
    fs::rename(dir.path().join("detached.pdf"), &path).unwrap();
    let blank = tempfile::tempdir().unwrap();
    let clean = StorageEngine::open_in_vault(blank.path()).unwrap();
    println!(
        "FULL missing book exported {} restored {} book exists {}",
        exported.is_ok(),
        clean.restore_full_vault_backup(&incomplete).is_ok(),
        clean
            .get_book(&book.id)
            .unwrap()
            .and_then(|x| x.local_path)
            .is_some_and(|p| std::path::Path::new(&p).is_file())
    );
    let c = rusqlite::Connection::open(storage.vault().database_path()).unwrap();
    assert_eq!(
        c.execute(
            "UPDATE notes SET range_json='{' WHERE content_format='ink_svg'",
            []
        )
        .unwrap(),
        1
    );
    let err = storage.get_pdf_ink_page(&book.id, 2).is_err();
    storage.export_book_hdz(&book.id, &hdz).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&hdz).unwrap()).unwrap();
    let mut content = String::new();
    zip.by_name("ink_pages.json")
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    println!(
        "INK failed read {} export succeeded with ink {}",
        err, content
    );
}
```

## A04, A05 dan A07 · Antrean dan pemulihan

Untuk memverifikasi Tahap 2, jalankan perintah berikut dari akar proyek. Tes Node menggunakan penahan yang dilepas sebelum menunggu kedua penulisan. Chrome menjalankan pemuatan ulang tampilan dengan IPC simulasi. Tes Rust menggunakan SQLite dan berkas sementara.

```sh
node --test apps/ui/tests/readingProgress.test.mjs apps/ui/tests/librarySession.test.mjs
node apps/ui/tests/resources.browser.mjs
cargo test --locked -p yomiri-storage --test archive_integrity
```

Hasil yang diharapkan meliputi halaman 49 setelah percobaan ulang 48, halaman 12 setelah sengaja kembali dari 49, serta tinta cadangan yang tidak terhapus. Saat muncul kegagalan simpan, pemulihan harus berhenti sebelum perintah penggantian dikirim. Setelah pemulihan berhasil, ubah satu opsi dan buka kembali pustaka. Pastikan tampilan lain dari cadangan tetap sama.

### Reproduksi historis sebelum Tahap 2

Blok berikut hanya berlaku pada versi sebelum perbaikan. Penggantian nilai langsung di dalam contoh melewati koordinator pemulihan. Jangan menjalankannya sebagai uji regresi saat ini karena penulisan kedua akan menunggu percobaan pertama yang sengaja ditahan. Saat audit awal, posisi setelah pemulihan menjadi 50, tinta kosong dan posisi terakhir 48 walaupun tindakan terbaru adalah 49.

```js
import { createProgressWriter } from "./apps/ui/src/lib/readingProgress.ts";
import { createInkWriter } from "./apps/ui/src/lib/pdfInkWrites.ts";
let result = "49",
  errors = 0,
  fail = true;
const writer = createProgressWriter(
  async (row) => {
    if (fail) throw Error("fake disk full");
    result = row.page;
  },
  () => errors++,
);
writer.schedule("a", () => ({ page: 50 }));
await writer.flush("a");
fail = false;
result = 12; // Restored snapshot for same book.
await writer.beforeUpdate();
console.log("post-restore page", result, "errors", errors);
let ink = "restored";
const pen = createInkWriter(
  async (p) => {
    if (fail) throw Error("fake disk full");
    ink = p.items.length ? "changed" : "empty";
  },
  () => errors++,
);
fail = true;
pen.schedule("a", 1, []);
await pen.flush("a", 1);
fail = false;
await pen.flushAll(true);
console.log("post-restore ink", ink);
const retry = Promise.withResolvers(),
  started = Promise.withResolvers();
let n = 0;
const p = createProgressWriter(
  async ({ page }) => {
    n++;
    if (n === 1) throw Error("disk full");
    if (n === 2) {
      started.resolve();
      await retry.promise;
    }
    result = page;
  },
  () => {},
);
p.schedule("a", () => ({ page: 48 }));
await p.flush("a");
const close = p.beforeUpdate();
await started.promise;
p.schedule("a", () => ({ page: 49 }));
await p.flush("a");
retry.resolve();
await close;
console.log("newest 49 actual", result);
```

## Pemeriksaan rutin

```sh
pnpm --dir apps/ui build
node --max-old-space-size=96 --test --test-concurrency=1 apps/ui/tests/*.test.mjs
node --max-old-space-size=96 apps/ui/tests/reflow.bench.mjs
node apps/ui/tests/resources.browser.mjs
python .github/scripts/offline-policy.py
python .github/scripts/release-notes.py v0.6.0
cargo fmt --all -- --check
cargo test --locked --offline --workspace --exclude yomiri-desktop
cargo test --locked --offline -p yomiri-desktop --lib
cargo clippy --locked --offline --workspace --exclude yomiri-desktop --all-targets -- -D warnings
cargo clippy --locked --offline -p yomiri-desktop --all-targets -- -D warnings
cargo deny --locked --offline --manifest-path apps/desktop/Cargo.toml check -W unmaintained advisories bans sources
```

Untuk mengulang sampel panjang, buka `/tests/reflow.browser.html?resources` dari Vite lokal di Chrome, ukuran 390 × 820 dan DPR 1. Pilih Gulir. Kontainer pengguliran adalah induk kedua dari elemen `[data-pdf-page]`. Untuk i dari 0 sampai 199, setel `scrollTop` menjadi `(scrollHeight - clientHeight) * ((i * 59) % 101) / 100`. Tunggu 120 ms setiap kali sebelum pemeriksaan. Ambil data awal dan setiap 50 perpindahan dengan Chrome DevTools Protocol melalui `HeapProfiler.collectGarbage`, jeda 150 ms, `Runtime.getHeapUsage` dan `Memory.getDOMCounters`. Hitung halaman dalam DOM dan jumlah `width * height` untuk seluruh kanvas dalam kontainer. Periksa nama kontrol dengan `Accessibility.getFullAXTree`. Lihat juga [panduan pengujian reader](READER_v0.6.0.md) dan [persiapan Android](CI_CD.md).
