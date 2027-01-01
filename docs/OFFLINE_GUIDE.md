# Reading offline and moving a library

## If the app lock check fails

Yomiri checks the local lock setting before loading books. A failed check or a delay longer than ten seconds keeps the library locked. Unlock your device and choose **Coba lagi** to retry. This does not reset the PIN or erase your library. If the stored credential is permanently missing, retrying cannot recreate it. Preserve your app data and backups.

## Before leaving 0.1.1

Open each important book while still using the old version. Download missing books from your configured service and export a **full ZIP**. Keep your original installation, vault and archive until the replacement passes your checks. A record alone cannot reconstruct a missing book. The [previous release](https://github.com/harycp/Yomiri/releases/tag/v0.1.1) retains the legacy service code.

## Resume reading and review references

Reopen the same library entry to continue reading. For text, Yomiri looks for the saved passage within its paragraph. If the words are ambiguous, it uses the paragraph and saved page. Fixed pages use the saved page index. Layout changes can move a passage to a different page number.

When following a reference, use **Kembali** to return or **Lanjutkan dari sini** to start saving the new position. If the book closes during a preview, the original place is kept. Open the bookmark panel and expand **Riwayat otomatis** for the last 20 distinct saved session positions. Manual bookmarks stay separate.

### Finish or reread a book

The library menu **Tandai Selesai** records completion and keeps your current page. Opening the last page alone does not complete a new book. A book can show 100% while you are checking its last page. The bookmark panel shows the furthest position reached in the current pass. **Baca ulang dari awal** on a finished book opens a fresh pass. **Tandai Belum Dibaca** clears the resume position without opening the book. Both keep earlier completions and annotations.

The first upgrade from v0.3.1 keeps the old completion threshold for existing progress only. The last recorded update approximates the completion date for those books. Older daily totals remain available. The upgrade cannot recover missing start dates or individual sessions.

### How reading time works

The timer counts active reading, auto-scroll and playing speed reading. Listening and time in the note editor or ink tool are recorded separately. The timer pauses for hidden or unfocused windows, App Lock and reader settings. After 90 seconds without input it can pause for inactivity. That limit adapts up to five minutes during a session based on page turns. Estimated time remaining can use the median pace of at least three qualifying sessions for the same book.

Use the same version on each device before syncing. Older builds do not understand the new activity and completion records and may omit them when rewriting shared data. Make a full ZIP before upgrading. An unexpected system shutdown may lose activity since the last save, normally up to 20 seconds.

### Reading stats and focus

Open **Statistik Baca** to select a book or a period. Tap a calendar day to see titles and time. Choose **Atur target** to set daily or weekly minutes, reading days per week and monthly or yearly book counts. Zero disables a goal. Weeks start on Monday. A 7- or 30-day challenge counts each day with recorded reading time starting on the day you opt in. Goals always show the current periods for all books.

Choose **Perjalanan baca** from a book menu or the ranking to see its full history and set a deadline. Estimated minutes require a reliable pace. A daily page estimate also appears for fixed layouts with a known page count. The amount adjusts as you read. Remove or update an expired deadline at any time.

Tap the timer in the reader’s lower bar to start **Sesi fokus**. Select a preset, enter 1–1,440 minutes or choose **Tanpa batas**. Tap the timer to pause, resume or finish. The summary counts forward page turns in paginated views and newly saved notes and highlights. Switching tabs suspends the timer. Closing the book tab or quitting the app ends the timer. Recorded reading time stays in your history.

### Continue reading and recaps

The unfiltered library shows **Lanjut membaca** for up to three unfinished books with a saved position. Open a title to resume it. Hide the row with the close button and restore it under **Pengaturan → Umum → Lanjut membaca di pustaka**. Other shelves, search results and status filters keep their own layout.

In **Statistik Baca**, choose **Rekap baca**. The book filter applies to the recap. Its own calendar selector lets you browse weeks starting Monday, months or years. The current period ends today. Choose **Buat kartu** to preview the slides. A finished book also has a **Kartu tamat** button in **Perjalanan baca** with totals for all reading passes.

A recap can include stamps for finishing at least one book, reading on at least three consecutive days and reading for at least one hour in the selected period. A period with no reading, completions or annotations has no export. Titles and covers start hidden. Enable **Sertakan judul buku** to include the selected book or the book with the most reading time. Choose the cover separately. Check all slides before sharing.

Save the current slide as PNG or SVG, save the carousel as a ZIP of PNGs, or share a single PNG through Android. The current card is temporary. Closing the studio or locking the app dismisses it.

### Drafts

Reopen the same annotation and choose **Pulihkan** to continue a draft. **Buang draf** asks for confirmation. Saving applies your edits to the note. Drafts are limited to 1 MiB including tags and formatting. **Urungkan** restores a deleted note for ten seconds while the view stays open.

### Quote cards

Use the image button in the note editor. **Bookish** and **Cinematic** require a visible cover. Turn on **Warna sampul** for colours sampled on the device. Enter a phrase under **Penekanan** to emphasize its first occurrence on the card. Adding personal notes is optional.

Choose 4:5, 9:16, 1:1, 16:9 or Auto. Swipe or use the arrows for a longer quote. Save a PNG or SVG per slide. **Simpan semua (ZIP)** collects numbered PNGs, up to 100 slides and 32 MiB of encoded data per batch. Reduce resolution or save individual slides for larger sets. Android **Bagikan** opens the system chooser for one PNG.

### Free up storage

Open **Penyimpanan** and use **Bersihkan berkas sementara**. It only removes stale import, catalog and export copies older than 24 hours in the cache. It leaves books, covers, snapshots, notes, OCR and progress alone. When the destination reports free space, copying books and downloading updates preserve a 64 MiB reserve. Catalog downloads budget room for both the temporary and final files. A system document provider can impose additional limits.

## Choose the app language

Open **Pengaturan → Umum → Bahasa aplikasi** and choose **English**. To switch back, go to **Settings → General → App language** and choose **Bahasa Indonesia**. The change takes effect immediately and is saved with your library settings. Both languages work offline. Book text, notes, catalog entries and reading voices keep their original language.

## Look up a phrase and listen offline

Select text and open **Arti** to compare installed dictionaries, try a base form and hear a word. **Baca dua bahasa** shows the source paragraph with local phrase matches in English or Indonesian. Unknown words stay visible. This is a reading aid with limited phrase coverage. **Penyimpanan** accepts a UTF-8 file of English and Indonesian pairs separated by a tab, one per line, without a header. A replacement pack must pass validation before the previous one changes. **Kosakata → Contoh dan lokasi** returns to a saved example.

Press the headphones button to listen from a saved sentence within the current chapter. Select text and choose **Baca dari sini** to start elsewhere. The player accepts pronunciation rules such as `Yomiri = Yo mi ri`. Android uses an installed offline voice and a media service to read the prepared section. The next section needs the reader to load it. The notification shows playback controls without book content. Stop playback before changing books or removing voice data.

## Read PDFs on a phone

To review a scan, open **Asli → Kenali teks**. Choose **Bawaan Yomiri** for automatic straightening, image cleanup, manual rotation and local language packs. Select **Pilih area halaman** to copy a region without changing the saved page. A page range skips saved pages. Pause or cancel after the current page, then run the same range again to finish missing pages. **Periksa teks** updates a saved line and the offline search index. Rescanning the page or clearing its recognition results can remove these edits.

In reflowable books, **Aa → Tampilan → Profil membaca** applies a style to one book, its format or all books. Book preferences take precedence over format settings, which take precedence over global defaults. **Kenyamanan membaca** includes scheduled dark paper. Use **Aa → Halaman → Gestur dan navigasi** to customize taps, swipes and reduced motion.

In the development build, choose **Adaptif** to keep illustrations, diagrams and recognized equations alongside reflowed text. The first visit to a page with a text image may take longer while Yomiri reads it on the device. Results from individual image regions stay in memory for up to four recent pages. Use **Kenali teks** on the original page for a full, searchable scan. Use **Asli** to check the exact layout when a drawing, formula, column or table is ambiguous.

In **Adaptif**, follow a matching numbered reference such as [1] to preview its note on the same page. A subdued prefix at the beginning of a paragraph can show the end of the previous page's sentence. Copying or highlighting selects the current page's text. Wide numeric tables scroll independently.

In **Teks** or **Adaptif**, select a short continuous piece of text, choose **Koreksi teks** and enter its replacement. This creates a literal, case-sensitive display rule for matching text throughout this book. Disable or remove it under the text rules in **Aa**. The PDF, recognized text index and quoted text keep the source wording. Use a full backup ZIP to transfer corrections. An individual HDZ export includes book display preferences but omits text rules.

Choose **Teks** to reflow a PDF. The reader rebuilds paragraphs from the text layer and checks for saved recognition results. If the page has no readable text, the encoding appears damaged or a page-sized image has very little selectable text, Yomiri tries local recognition for that page. The bundled recognizer supports Indonesian and English. Windows can also use installed recognition languages. Results stay in the library and can be searched offline.

If the PDF has selectable text but the words are incomplete or out of order, choose **Kenali teks**. Use **Teks PDF** or **Teks dari gambar** to compare both readings when available. Use **Asli** for drawings, formulas, complex tables and layouts where exact positioning matters. The original file stays intact. In **Asli**, open **Kenali teks** to choose the language, process multiple pages or clear saved recognition results.

In paginated mode, swipe horizontally from the reading area. Release after roughly a quarter of the screen, or flick to turn. Slide back before releasing to stay on the page. Long-press selects text. Continuous scrolling, custom zoom and active drawing tools keep their own gestures.

## Read and protect your books

1. Import a file from the device. Turn off the network and verify a page, a note, a bookmark and search after restarting.
2. Open **Penyimpanan → Lokal**. Check the missing-file list. Size estimates cover named vault folders and the database file. SQLite journals and system overhead can consume additional space.
3. Use a **snapshot** to save database state. Daily snapshots are local and subject to retention. A snapshot cannot recover lost book binaries.
4. Use **Ekspor cadangan** for the full ZIP. It includes the database and local books, covers, fonts and dictionaries. Keep a second copy off the device. For individual books use HDZ export and review the import preview on the receiving device.
5. To restore, close open books, create a separate full backup of the destination and open **Pengaturan → Data**. Choose a trusted archive. Ensure space for the archive, extracted files and a safety snapshot. Finish any imports, transfers, manual sync or updates first. Yomiri waits for pending saves before opening the ZIP picker or applying a snapshot. If saving fails, check free space and retry before closing the app. Cancelling the picker leaves the current library in place. The app checks the database and extracts the archive into temporary storage before replacing files. If the app closes during replacement, reopen it to let recovery finish. Yomiri uses the database commit to decide which files to keep. Preserve the vault, including the hidden recovery folder, if opening fails. Keep your separate backup until verification is complete. Sudden power loss can still affect files pending on the device.
6. After a successful restore, the app reloads the library automatically. Check book counts and local availability, open a sample of books and verify progress, notes, fonts, reading preferences and dictionaries. Reconfigure integrations on a new device. Keep the old vault until verification is complete.

### HDZ size limits

A portable package can contain up to 64 entries. The book limit is 4 GiB and the cover limit is 16 MiB. Each JSON file is limited to 16 MiB with a 32 MiB combined limit. Older packages above these limits are rejected. Keep the original library or use a full backup instead.

### When a backup cannot finish

- A full ZIP requires every book recorded as local, including recoverable books in Trash. Books that have never been downloaded can remain remote. If a file is missing, check the local storage list and reimport the original file before retrying.
- New ZIPs identify snapshots and full backups separately. Older full ZIPs remain readable when the required local files are present. Older archives may lack checksums or a type marker. Keep the original library until you have checked the restored books.
- An HDZ export stops if an active ink page is unreadable. Keep the original book, the database and your last good copy. Check the reported page before trying again.
- On Windows, a failed write leaves the previous archive in place. On Android, choose a new, empty document for a ZIP or HDZ. If your provider cannot open it for reading and writing, try a new file in local storage. Discard an incomplete new copy after a transfer error.

## Optional features

Use **Katalog** to choose a collection. Adding a source saves its address. Opening the directory itself does not load any feeds. Filter long pages by title or author without sending another request. Use the catalog search box for provider-side search when available. Results depend on the provider and some titles require an account. As you scroll, Yomiri loads available covers automatically. To skip these requests for the current session, turn off **Sampul** under **Pengaturan → Umum → Akses jaringan → Atur per layanan**. Check local copyright rules before downloading.

### Find and save books

1. Search in **Buku**. Select a note to return to the book or include previously recognized pages. **Cari di katalog** lets you edit the search before sending it. No personal notes are added.
2. Open **Rak Pintar** to combine filters with **Semua syarat** or **Salah satu**. A search term narrows the matching books. Save a named rule or select an author or series. Use **Atur seri** to enter a positive volume number. The remove button on a rule leaves your books untouched.
3. **Pilih bacaan** offers up to three unfinished books on your device. A finish estimate needs at least three comparable reading segments in the recorded layout. Listening and study are excluded. Reset exclusions from **Pengaturan → Umum → Pulihkan pilihan bacaan**.
4. **Katalog → Jelajah** starts with six BRIN titles. **Sumber** lets you add public collections and personal feeds. Select up to three saved sources on **Jelajah** and press **Cari**. For a feed without search, Yomiri filters the pages you load. Each source can be retried separately.
5. Use **Bandingkan edisi** to check format and access. A Wikisumber Indonesia export may contain a single page. A sample or lending link does not qualify for **Bisa diunduh**. See [source notes](CATALOG_SOURCES.md).
6. **Ingin dibaca** stores the reference. To read offline, choose a supported download and wait for import. Files are limited to 500 MiB and space is reserved for both copies plus 64 MiB. Choose **Tersimpan** to find an interrupted transfer. Check the source again and choose the format to restart. No downloads start on launch.
7. Identical file bytes reuse the existing library ID. A different edition keeps its own progress and notes. Clearing download history leaves the books and wishlist intact. Keep a full ZIP before upgrading to schema 10. Smart shelves, series corrections and the wishlist travel with the full backup. HDZ continues to carry individual book data.

### Personal sync

Under **Penyimpanan → Sinkronisasi** choose a separate desktop folder or a personal WebDAV or S3 destination. When changing an endpoint or user, re-enter the credential or select its removal checkbox before saving. Save, test, then sync manually. Use a new empty destination for your first test. Avoid editing the same book on two devices before both have synced. Review conflict preferences and make a backup first. Android users can use HDZ, a ZIP or their own remote storage. Folder sync currently requires desktop.

### Updates

Install v0.4.1 manually once if your version is older. Keep a full ZIP backup outside the app. From v0.4.1 onward, use **Pengaturan → Umum → Pembaruan Aplikasi**.

1. Choose **Periksa Sekarang** to check the official GitHub releases. Select **Perbarui** to download the matching package. You can leave Settings and read while Yomiri is running. Closing the app ends the session and discards the staged file.
2. You can cancel, skip a version, or choose **Nanti saja** and return to Settings later in this session. In-app downloads verify the size and SHA-256 digest, then check the Windows signature and signed version or the installed Android signing certificate, package ID and version.
3. Finish any import or sync. Choose **Pasang dan mulai ulang** for Windows x64. Windows may ask for confirmation. On Android ARM64, choose **Pasang**. If Android opens source permissions, review the permission, return to Yomiri and tap **Pasang** again. Confirm in the system installer, then reopen Yomiri.
4. Installation stops if unsaved work or a database snapshot cannot be written. The snapshot excludes book files. On the next launch of the intended version, Yomiri tries to reopen up to 32 available book tabs after unlock and shows the release summary.

Under **Pilihan pembaruan**, you can opt into one check when you first open General settings per session, automatic downloads after a check, and Wi-Fi only for in-app downloads. Checks and manual file exports can use other networks. Switching networks can interrupt an in-app download. Retry it on Wi-Fi. Nothing runs at launch or when closing a book.

**Simpan berkas manual** saves a file after a size and SHA-256 check. Review the file before opening it. Windows installers do not have Authenticode signatures. When automatic verification fails, keep the installed version and check the official release details.


## Reading memory and local search

Schema 10 adds an optional digital text index and a local word vector package. Upgrading creates empty tables. Building an index explicitly copies text from the entire book, including unread chapters. Protected searches use only earlier sections and the supplied portion of the current section. With fixed pages they stop before the current page. Search history is kept per book and can be cleared separately from dictionary history.

Manage the index in the search panel or in Settings under Data. Removing an index preserves the book, annotations, OCR and reading progress. Clearing OCR also removes corrected text. A full database backup can contain indexes, search history and an imported model. Protect the archive accordingly. See [reader testing notes](READER_v0.6.0.md).
