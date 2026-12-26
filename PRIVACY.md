# Yomiri privacy and permissions

This notice describes the 0.2 development line. The maintainer is Hary Capri. For private questions see [Security](SECURITY.md).

## Reading locally

Books, annotations, searches, reading history, OCR results, settings and dictionaries live in the application vault. Yomiri requires no account and operates no analytics or central sync service. The reader uses local app protocols for book pages and covers. OCR and speech require compatible local engines and language resources.

No network permission is granted on a fresh launch. An explicit action can prompt for a service for the rest of the session. Review or revoke access under **Pengaturan → Umum → Akses jaringan**. Restarting the process or restoring a library clears grants. Revocation cannot recall data already sent. Android needs internet permission for optional integrations.

## Where information goes

| Action | Recipient and information |
| --- | --- |
| Open or search a catalog | Search contacts up to three selected providers. Providers with search receive the query. Personal catalog credentials are scoped to their configured origin. Book links may point to other hosts. Indonesian title queries go to id.wikisource.org and EPUB requests go to ws-export.wmcloud.org. |
| Find metadata | [Open Library](https://archive.org/about/terms.php) and [Google Books](https://policies.google.com/privacy) receive search terms such as title, author or ISBN. |
| Preview or apply a cover | The image host receives the requested URL. |
| Web search | The browser and configured search engine receive selected text. |
| Personal sync | Your WebDAV or S3 provider receives synchronized records, preferences and selected file payloads. A shared folder can be copied by a separate sync client. |
| Email a book | Your email service and the receiving service process the book, sender and recipient. |
| Other integrations | The configured progress service receives book identifiers and progress. AnkiConnect receives selected notes or vocabulary. Folder export writes Markdown to the selected location. |
| Check or download updates | [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) and its download infrastructure receive release or asset requests, including the client version. |

External services can observe connection details including the IP address. Their own policies, licenses and charges apply. Check providers before using private documents. Operating system updates, browser behavior and file providers are controlled separately.

## Retention and deletion

Desktop credentials use the OS keyring. Android uses app-private storage separate from the library. Old account credentials are no longer read by 0.2. Removing a provider or upgrading does not revoke an existing external account. Revoke credentials with the provider when retiring it.

Catalog history links up to 50 recent book IDs to source names and dates in the local database. The history excludes request URLs, query strings and passwords. You can clear it under **Katalog Buku → Riwayat unduhan**. Existing library backups may retain older entries.

App Lock gates the interface. Local data and exported ZIPs are not encrypted by Yomiri. Protect them with device security and store backups privately. Removing a book from the library can leave copies in Trash, snapshots, archives and external storage. Remove these separately if required. Never send your vault, secrets or private books with a bug report.
