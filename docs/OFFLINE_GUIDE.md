# Reading offline and moving a library

## Before leaving 0.1.1

Open each important book while still using the old version. Download missing books from your configured service and export a **full ZIP**. Keep your original installation, vault and archive until the replacement passes your checks. A record alone cannot reconstruct a missing book. The [previous release](https://github.com/harycp/Yomiri/releases/tag/v0.1.1) retains the legacy service code.

## Resume reading and review references

Reopen the same library entry to continue reading. For text, Yomiri looks for the saved passage within its paragraph. If the words are ambiguous, it uses the paragraph and saved page. Fixed pages use the saved page index. Layout changes can move a passage to a different page number.

When following a reference, use **Kembali** to return or **Lanjutkan dari sini** to start saving the new position. If the book closes during a preview, the original place is kept. Open the bookmark panel and expand **Riwayat otomatis** for the last 20 distinct saved session positions. Manual bookmarks stay separate.

### Drafts

Reopen the same annotation and choose **Pulihkan** to continue a draft. **Buang draf** asks for confirmation. Saving applies your edits to the note. Drafts are limited to 1 MiB including tags and formatting. **Urungkan** restores a deleted note for ten seconds while the view stays open.

### Quote cards

Use the image button in the note editor. **Bookish** and **Cinematic** require a visible cover. Turn on **Warna sampul** for colours sampled on the device. Enter a phrase under **Penekanan** to emphasize its first occurrence on the card. Adding personal notes is optional.

Choose 4:5, 9:16, 1:1, 16:9 or Auto. Swipe or use the arrows for a longer quote. Save a PNG or SVG per slide. **Simpan semua (ZIP)** collects numbered PNGs, up to 100 slides and 32 MiB of encoded data per batch. Reduce resolution or save individual slides for larger sets. Android **Bagikan** opens the system chooser for one PNG.

### Free up storage

Open **Penyimpanan** and use **Bersihkan berkas sementara**. It only removes stale import, catalog and export copies older than 24 hours in the cache. It leaves books, covers, snapshots, notes, OCR and progress alone. When the destination reports free space, copying books and downloading updates preserve a 64 MiB reserve. Catalog downloads budget room for both the temporary and final files. A system document provider can impose additional limits.

## Choose the app language

Open **Pengaturan → Umum → Bahasa aplikasi** and choose **English**. To switch back, go to **Settings → General → App language** and choose **Bahasa Indonesia**. The change takes effect immediately and is saved with your library settings. Both languages work offline. Book text, notes, catalog entries and reading voices keep their original language.

## Read PDFs on a phone

Choose **Teks** to reflow a PDF. The reader rebuilds paragraphs from the text layer and checks for saved recognition results. If the page has no readable text, the encoding appears damaged or a page-sized image has very little selectable text, Yomiri tries local recognition for that page. The bundled recognizer supports Indonesian and English. Windows can also use installed recognition languages. Results stay in the library and can be searched offline.

If the PDF has selectable text but the words are incomplete or out of order, choose **Kenali teks**. Use **Teks PDF** or **Teks dari gambar** to compare both readings when available. Use **Asli** for drawings, formulas, complex tables and layouts where exact positioning matters. The original file stays intact. In **Asli**, open **Kenali teks** to choose the language, process multiple pages or clear saved recognition results.

In paginated mode, swipe horizontally from the reading area. Release after roughly a quarter of the screen, or flick to turn. Slide back before releasing to stay on the page. Long-press selects text. Continuous scrolling, custom zoom and active drawing tools keep their own gestures.

## Read and protect your books

1. Import a file from the device. Turn off the network and verify a page, a note, a bookmark and search after restarting.
2. Open **Penyimpanan → Lokal**. Check the missing-file list. Size estimates cover named vault folders and the database file. SQLite journals and system overhead can consume additional space.
3. Use a **snapshot** to save database state. Daily snapshots are local and subject to retention. A snapshot cannot recover lost book binaries.
4. Use **Ekspor cadangan** for the full ZIP. It includes the database and local books, covers, fonts and dictionaries. Keep a second copy off the device. For individual books use HDZ export and review the import preview on the receiving device.
5. To restore, close open books, create a separate full backup of the destination and open **Pengaturan → Data**. Choose a trusted archive. Ensure space for the archive, extracted files and a safety snapshot. Wait for manual sync to finish and close all book tabs. The app checks the database and extracts the archive into temporary storage before replacing files. If a write or database replacement fails, it attempts to restore the previous files. Keep your separate backup until verification is complete. Power loss during the final file changes can interrupt that rollback. If the app reports a recovery folder in the cache, preserve it before attempting another restore.
6. Restart, check book counts and local availability, open a sample of books and verify progress, notes, fonts and dictionaries. Reconfigure integrations on a new device. Keep the old vault until verification is complete.

## Optional features

Use **Katalog** to choose a collection. Adding a source saves its address. Opening the directory itself does not load any feeds. Filter long pages by title or author without sending another request. Use the catalog search box for provider-side search when available. Results depend on the provider and some titles require an account. As you scroll, Yomiri loads available covers automatically. To skip these requests for the current session, turn off **Sampul** under **Pengaturan → Umum → Akses jaringan → Atur per layanan**. Check local copyright rules before downloading.

### Find and save books

1. Choose **Tambahkan & buka** on the directory. **Wikisumber Indonesia** starts with a search for *Hikayat*. Type another title into the search box and press Enter. Some results are individual pages or chapters.
2. Return to **Semua koleksi**. Open **Cari judul di beberapa koleksi** and choose up to three saved sources. Only the selected sources are contacted. A collection without a search endpoint filters its first page locally. Open a result group to browse. Other groups remain available if one request fails.
3. Choose a format. The app shows the bytes received, plus the total if supplied. A transfer that fails must restart. An identical file uses the existing book ID. A different edition or regenerated EPUB with different bytes can be a separate book.
4. **Riwayat unduhan** lists up to 50 recent successful imports. **Hapus riwayat saja** leaves the books in the library.

### Personal sync

Under **Penyimpanan → Sinkronisasi** choose a separate desktop folder or a personal WebDAV or S3 destination. When changing an endpoint or user, re-enter the credential or select its removal checkbox before saving. Save, test, then sync manually. Use a new empty destination for your first test. Avoid editing the same book on two devices before both have synced. Review conflict preferences and make a backup first. Android users can use HDZ, a ZIP or their own remote storage. Folder sync currently requires desktop.

### Updates

For manual updates, open **Pengaturan → Umum → Pembaruan Aplikasi**. Select a channel and check GitHub. Save a compatible package under a new filename. Verification checks the GitHub digest and size, not the publisher identity. Windows x64 supports EXE and MSI. Android ARM64 requires a published APK. Never install an unexpected package. If the app is offline, continue using the installed version.
