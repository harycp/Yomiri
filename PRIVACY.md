# Yomiri privacy and permissions

This notice describes version 0.6.0. The maintainer is Hary Capri. For private questions see [Security](SECURITY.md).

## Reading locally

Local search uses existing indexes. Recognized-page search reads only recognition results already on your device. A saved Smart shelf stores its filter terms. Selecting **Search catalog** copies the typed query to an editable field. Pressing **Search** sends it only to selected services with a search endpoint. Opening a provider page uses your browser.

Series corrections, saved filters, edition associations and wishlist metadata are in the library database, snapshots and full backups. They stay out of personal sync and single-book exports. Suggestions use reading percentages, active time and a local layout marker. The layout marker, suggestion preferences and pending downloads stay out of backups. Closing Yomiri leaves a local reminder for unfinished transfers. Download addresses and offer tokens are kept in memory for the session.

Books, annotations, searches, reading history, OCR results, settings and dictionaries live in the application vault. Yomiri requires no account and operates no analytics or central sync service. The reader uses local app protocols for book pages and covers. OCR and speech require compatible local engines and language resources.

Catalogs, cover previews, metadata lookups, web searches and manual updates are available by default. Starting the reader, reading a local book and closing it do not initiate these requests. Android uses the system file picker for imports. Yomiri does not scan your device at startup.

Remote library sync, progress sync, sending books by email and sending notes or vocabulary to Anki require permission for the current session. Review or revoke access under **Pengaturan → Umum → Akses jaringan**. Restoring a library disables all services until you enable them or restart the app. Restarting restores the defaults. Revocation cannot recall data already sent.

Reading history includes session timestamps, local dates, start and end percentages, reading, listening and study durations, the platform and a randomly generated installation ID. Manual library sync and individual HDZ exports include these records and completion history. Share archives only with people you trust. Up to 512 recent progress checkpoints per book stay in the local database and its backups.

Book search history, dictionary lookups, listening positions, examples and corrected OCR text stay in the local database and can be included in full backups. Building a search index copies the entire digital text of the chosen book, including unread sections. Removing the index preserves your book and annotations. Clearing OCR also removes corrections. Imported word vectors and phrase lists are optional local resources. The reading assistant searches text locally. It does not send questions or book text to an AI service.

Reference navigation history stays in memory. Pinning a location creates an ordinary bookmark for that book. Android read aloud uses a foreground playback service and the installed speech engine. Voice availability depends on installed language data.

Reading patterns and estimates are calculated on the device. Weekly, monthly and yearly plans, challenge history and book deadlines stay in the local database and its full backups and snapshots. The daily goal remains part of your reading preferences. The focus timer stays in memory while its book tab is open. Focus time uses the same reading history as ordinary reading.

Drafts and up to 20 previous session positions per book are held in the local database. Database snapshots and full library backups can contain draft text and reading history. Store those backups privately. Drafts do not appear in normal annotation exports.

The library can show the three most recent unfinished books. Hide this row under General settings. Recap cards use local totals, dates and counts. They exclude note contents and quoted passages. A title and cover require separate choices per card session. The same choices apply to every slide. Check your preview before copying, saving or sharing. Exports remain wherever you save them.

Cover colours and quote cards are generated on your device. Personal notes are excluded unless selected. On Android, sharing grants the selected app read access to the chosen PNG. The app schedules removal of the temporary file after an hour and removes old shares on startup. The receiving app may keep its own copy.

## Where information goes

| Action | Recipient and information |
| --- | --- |
| Open or search a catalog | Search contacts up to three selected providers. Providers with search receive the query. Personal catalog credentials are scoped to their configured origin. Book links may point to other hosts. Indonesian title queries go to id.wikisource.org and EPUB requests go to ws-export.wmcloud.org. |
| Read a BRIN selection | Bundled descriptions work offline. Choosing a PDF contacts penerbit.brin.go.id. Opening the publisher page passes its public URL to your browser. |
| Find metadata | [Open Library](https://archive.org/about/terms.php) and [Google Books](https://policies.google.com/privacy) receive search terms such as title, author or ISBN. |
| Preview or apply a cover | Catalog and metadata results automatically request nearby previews from image hosts, which may differ from the catalog host. Applying a cover also contacts the image host. Preview requests omit catalog credentials. |
| Web search | The browser and configured search engine receive selected text. |
| Personal sync | Your WebDAV or S3 provider receives synchronized records, preferences and selected file payloads. A shared folder can be copied by a separate sync client. |
| Email a book | Your email service and the receiving service process the book, sender and recipient. |
| Other integrations | The configured progress service receives book identifiers and progress. AnkiConnect receives selected notes or vocabulary. Folder export writes Markdown to the selected location. |
| Check or download updates | [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) and its download infrastructure receive release or asset requests, including the client version. |

If you enable update checks in Settings, opening General settings can contact GitHub once per session. You can separately enable in-app downloads after a check. These options stay on this device. Wi-Fi detection uses local network status. Android asks for permission to install from this source only after you select Install. Yomiri shares the verified APK with the system installer through a temporary read grant. Open book IDs and release notes for resuming after an upgrade stay in the local app cache.

External services can observe connection details including the IP address. Their own policies, licenses and charges apply. Check providers before using private documents. Operating system updates, browser behavior and file providers are controlled separately.

## Retention and deletion

Desktop credentials use the OS keyring. Android uses app-private storage separate from the library. Old account credentials are no longer read by 0.2. Removing a provider or upgrading does not revoke an existing external account. Revoke credentials with the provider when retiring it.

Catalog history links up to 50 recent book IDs to source names and dates in the local database. The history excludes request URLs, query strings and passwords. You can clear it under **Katalog Buku → Riwayat unduhan**. Existing library backups may retain older entries.

App Lock gates the interface. Local data and exported ZIPs are not encrypted by Yomiri. Protect them with device security and store backups privately. Removing a book from the library can leave copies in Trash, snapshots, archives and external storage. Remove these separately if required. Never send your vault, secrets or private books with a bug report.
