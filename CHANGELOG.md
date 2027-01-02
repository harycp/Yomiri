# Changelog

This log tracks changes readers and people running the Gateway will notice.
Published builds will appear on [GitHub Releases](https://github.com/harycp/Yomiri/releases).

## 0.6.1

### Organize your library

- Select multiple books in the library, shelves, reading picks, local results and Trash. Drag from a checkbox, use Shift to select a range or press Ctrl+A to select all loaded books in the current list.
- Add or move books between shelves, remove them from a shelf, send them to Trash or restore them together. Permanent deletion requires confirmation.

### Reading statistics and cards

- The reading calendar fills the available width and marks month changes. Long periods keep weekday labels visible while you scroll.
- Reading recaps adapt to narrow screens and offer a shortcut back to the current period. Use the arrow keys to browse recap slides.
- Quote cards omit chapter and page labels, avoid duplicate quotation marks and allow longer titles to wrap. Reading progress is optional and appears in the footer.

## 0.6.0

### App Lock

- Yomiri waits for the lock check before loading the library. If the check fails, retry without clearing your data. A missing credential can no longer unlock the library.

### Backups and recovery

- After an interrupted full restore, reopening the library finishes recovery using the database commit and a local file journal.
- HDZ imports stream the book and cover to temporary files and check size limits before committing changes.
- The reading position slider now reports the current page or section and the total to assistive technology.

- Resume at your latest position even if an earlier save needs a retry. Returning to a previous page on purpose is respected.
- Snapshot and full backup restores now wait for unsaved changes. The library reloads with the restored reading preferences before you can edit it again.
- Full backups now check for missing or changed local books before replacing an archive or restoring a library. New ZIPs distinguish database snapshots from full backups.
- HDZ exports report unreadable ink pages and protect existing archives if a write fails. Choose a new empty document for backups on Android.

### Read and compare

- Scroll through long PDFs with fewer live canvases. Switching between original pages and text keeps the open document available even with the idle cache disabled.
- Ink edits and clears save in order. If a page's ink cannot be read, retry loading before editing it. Updates wait for unsaved changes, and Windows warns before closing after a failed save.
- Keep your paragraph when switching reading profiles or scroll mode. Rapid style changes are saved in order, with recovery after a failed save. Touchpad gestures, pinch, and edge brightness controls avoid unintended page turns.
- Offline text recognition checks alternative orientations, preserves line breaks in copied areas and continues past blank pages. Rescanning requires confirmation, and stale results cannot replace a newer correction.
- Adaptive PDF reflow preserves merged cells in closed grids, aligned blank values, simple fractions and connected diagrams. It keeps intact text when recognition conflicts with damaged passages and improves reading order for vertical and mixed-direction text.
- Open a second book, another section, notes or a local dictionary alongside the current page. A temporary sheet adapts to narrow screens. Use the reference arrows, pin a bookmark and follow detected bibliography entries. Zoom illustrations or preview footnotes without leaving the text.
- Keep the reference panel's scroll position and PDF mode while navigating. Follow chapter links across books and retry a failed preview without losing the main reading position. Late footnote replies no longer replace a newer selection.
- Compare a PDF with its reflowed text. Adaptive layout handles mixed pages, figures and tables. Review OCR output, correct lines and choose reading profiles, motion and gestures.
- Match longer bilingual phrases, including numbers, punctuation and accented text. Dictionary history stays in order during rapid lookups. Repeated saves retain existing examples and definitions when no replacement is provided.
- Read aloud follows the selected occurrence and highlights each spoken clause. Seeking while paused stays silent. Long Android chapters retain their listening position across queue boundaries.
- Resume listening, use phrase translation and revisit vocabulary examples. Android includes a foreground read-aloud service for supported voices.

### Recall and search

- Revisit recent passages, highlights and notes. Search by phrase, keyword group, spelling variation or page range. Inspect matching chapters and control the spoiler boundary.
- Compare distinct passages across digital text and recognized pages. Repeated quotes return to their occurrence in flowing text. Move through recall questions with answers hidden until opened.
- Explore cited passages and recall exercises offline. Import optional word vectors with a matching SHA-256. Generative answers and automatic model downloads are unavailable.
- Manage indexes, OCR, word vectors and the idle PDF cache in Settings. Back up your library before upgrading. Schema 10 adds optional indexes and model storage. Creating an index copies the entire book text. Removing it keeps books and reading positions.

[Reader guide and limitations](docs/READER_v0.6.0.md) · [Backup guide](docs/OFFLINE_GUIDE.md)

## 0.5.0

### Find a book and make time to read

- Search books, authors, series, quotes, notes and vocabulary together. Include previously recognized pages when you need them. Local search stays on the device.
- Save rules as Smart shelves, correct series order and find gaps. Ask for up to three reading suggestions and start a focus session for 5, 15, 30 minutes or an open-ended read.
- Explore two Indonesian reading paths with six open access books from Penerbit BRIN. [Sources, licenses and coverage](docs/CATALOG_SOURCES.md).
- Search up to three chosen catalogs. Each reports results and pagination independently. Compare editions, save a wishlist and queue downloads one at a time. Interrupted downloads require a new action.
- Schema 9 adds local tables. Create a full ZIP before upgrading. Keep each edition’s reading history and notes with its original file.

## 0.4.1

### Updates while you read

- Choose **Update** in Settings and keep reading while Yomiri downloads the next release. See progress, cancel a download, skip a version or install later in the same session.
- Windows checks the signed version and installer before offering **Install and restart**. Android verifies the package and signing certificate before asking you to confirm installation.
- Before installing, Yomiri saves reading progress, drafts and activity and creates a database recovery point. After a successful upgrade it reopens available books and shows what changed.
- Update checks remain manual by default. Optional checks when opening Settings, automatic downloads after a check and Wi-Fi restrictions stay on this device.

**Coming from v0.4.0 or earlier?** Install v0.4.1 manually once. It enables in-app installation for future compatible releases. See the [update guide](docs/OFFLINE_GUIDE.md#updates).

## 0.4.0

### Your Reading Journey

- Pick up one of your three most recent unfinished books from the library. Hide the row whenever you like and bring it back in General settings.
- Open a book’s reading journey to see your sessions, furthest position, annotations and completions. Mark it finished without moving your bookmark, or read it again while keeping past completions.
- Compare periods, explore your reading calendar and see which books and formats took the most time. Reading, listening and study time are tracked separately on your device.

### Make time for a book

- Set daily or weekly targets, plan how many books to finish, or try a 7-day or 30-day challenge. Set a deadline for one book to see a daily plan based on your pace.
- Start a [focus session](docs/OFFLINE_GUIDE.md#reading-stats-and-focus) with a timer or read without a time limit. Review pages advanced, highlights and notes at the end.

### Share a milestone

- Create [weekly, monthly, yearly and book completion cards](docs/OFFLINE_GUIDE.md#continue-reading-and-recaps). Titles and covers start hidden. Your note text stays private.
- Save PNG or SVG, export a carousel as a ZIP or share a PNG directly on Android. The reader now loads the PDF viewer and script conversion tools on demand.

### Upgrading your library

Save a full ZIP outside the app before updating. Upgrade all devices before syncing. Older versions may discard new activity and completion records. Existing reading positions and daily totals carry over. Earlier daily totals cannot reconstruct individual sessions, and completion dates for previously finished books are approximate. [Upgrade guide](docs/OFFLINE_GUIDE.md#finish-or-reread-a-book)

## 0.3.1

### Pick up where you left off

- Reopen a book at the last page or passage. A brief marker helps you find the text after a layout change. Progress is flushed on tab changes, backgrounding and Windows close.
- Explore a reference, note or search result and return to your place. Choose **Continue here** to keep the new position. The bookmarks panel keeps up to 20 previous session positions per book separately from your bookmarks.
- Recover local note drafts, discard them with confirmation and undo the most recent note deletion for ten seconds in the same view.

### Share a passage

- Choose from six layouts, cover-derived colours, phrase emphasis and portrait, Story, square or landscape formats. Notes are opt-in.
- Swipe through numbered slides. Save the current PNG or SVG, export all PNGs to one ZIP, or share the current PNG through the Android chooser.

### Storage

- Check available space before copying books and downloading catalog items or updates. Clean up old temporary transfer files in Storage. [Offline guide](docs/OFFLINE_GUIDE.md#resume-reading-and-review-references)

## 0.3.0

### Enhanced reading experience

- Swipe across a paginated book to turn the page. The paper follows your finger, and a short drag settles back. Touch navigation also works in single and spread views for PDFs, comics and fixed layouts.
- Keep text clear of Android camera cutouts and system bars. Mobile screens use more room for reading and show fewer repeated controls.
- Switch between Indonesian and English in **Settings → General**. Indonesian remains the default. Some system messages still appear in Indonesian.

### PDFs and scanned pages

- [Text view](docs/OFFLINE_GUIDE.md#read-pdfs-on-a-phone) improves reading order in multi-column documents, rotated pages and simple numeric tables. It also removes repeated headers and duplicate text more selectively.
- Read scans offline with bundled Indonesian and English recognition. Text view checks the current page for missing or damaged text and reuses saved results. Switch back to Original for precise diagrams or complex layouts.

### Catalogs and privacy

- Book covers load automatically as you browse a catalog. Public catalog, cover, metadata, web search and manual update requests are enabled by default. You can disable these connections for the session in Settings.
- Personal sync, progress sharing, email and Anki transfers still require session permission. Books and reading progress stay on your device unless you choose to share them.

## 0.2.0

### Offline-first library and optional services

- Reading and library management run locally. Account login, the shared Gateway, scheduled sync and startup update polling have been retired.
- Before upgrading, retrieve any remote-only books and export a full ZIP with your previous version. Keep the archive until you verify your library.
- Review storage usage and missing files, make backups, and run manual folder, WebDAV or S3 sync from Storage.
- Browse 11 collections including Wikisumber Indonesia or add a personal catalog. Grant network access separately for each feature in the current session.
- Search up to three saved collections, follow download progress, and review the last 50 successful book imports. Reimporting the same file repairs missing local copies.
- Stage ZIP exports and restores, and roll back file changes if the replacement fails.
- Load the reader and PDF code on demand to reduce the initial library bundle.
- Check for updates and save compatible GitHub installers in the app. Size and SHA-256 are verified before publishing the final file. Installation is manual.
- Restoring a backup keeps this device's integration targets and App Lock configuration. Book paths are rebuilt for the destination vault.


## 0.1.1

### Security & Stability Update

- Updated PDF, XML, ZIP and SQLite dependencies and switched the CB7 reader to sevenz-rust2.
- Check backup paths, ZIP headers and database integrity before restoring library files.
- Validate Gateway settings at startup, limit OTP verification attempts and allow only one request to claim a valid code.
- Run dependency checks for both Windows desktop and Gateway code in CI.

## 0.1.0

### First Windows build

- Choose the EXE or MSI installer for Windows x64. Both contain the same reader.
- Updated the HTML sanitizer to ammonia 4.2.7.

### Yomiri Stamp

- The new stamp follows the reading theme in the app and on quote cards. It also appears on launcher icons, browser tabs and account emails.

### Reading and study

- Organize a local library and return to saved reading positions without an account.
- Read reflowable books, fixed-layout PDFs, comics and office documents.
- Highlight text, draw on PDFs, save vocabulary and export notes or quote cards.
- Adjust fonts, page layout and paper colors for individual books.

### Storage and sync

- Back up the local library or sync with a folder, WebDAV, S3-compatible storage or the optional Gateway.
- Transfer Gateway book files directly to and from Backblaze B2 using temporary signed URLs.
- Configure cover storage with `CLOUDINARY_URL` and send account verification, login and password reset emails with plain-text and HTML versions.

### For people running the Gateway

- The [Gateway pipeline](https://github.com/harycp/Yomiri/blob/v0.1.1/docs/CI_CD.md) tests PostgreSQL migrations on a temporary database and publishes a Linux AMD64 container to GHCR after a verified merge.
- When moving an existing bucket to B2, copy the objects with their original keys. Updating the environment alone does not move book files. See the [infrastructure guide](https://github.com/harycp/Yomiri/blob/v0.1.1/docs/INFRASTRUCTURE_SETUP.md).
