<p align="center">
  <img src="docs/social-preview.png" width="100%" alt="Yomiri — An offline ebook reader for Windows and Android. The Yomiri stamp, mobile library and reading preferences." />
</p>

<p align="center">
  <a href="https://github.com/harycp/Yomiri/actions/workflows/quality-gate.yml"><img src="https://github.com/harycp/Yomiri/actions/workflows/quality-gate.yml/badge.svg?branch=master" alt="Yomiri CI on master" /></a>
  <a href="https://github.com/harycp/Yomiri/releases"><img src="https://img.shields.io/github/v/release/harycp/Yomiri?color=855538" alt="Latest release" /></a>
  <a href="https://github.com/harycp/Yomiri/releases"><img src="https://img.shields.io/github/downloads/harycp/Yomiri/total?color=58534C" alt="Release downloads" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-474B40" alt="License AGPL-3.0-or-later" /></a>
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> ·
  <a href="#supported-formats">Formats</a> ·
  <a href="#development">Build from source</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

# Yomiri

Yomiri is a local e-book reader for **Windows and Android**. Open a book,
mark a passage, and pick up where you left off. Your library, reading history,
and notes stay on your device unless you choose to sync or export them.
You can read offline without an account.

The name pairs *yomi* (reading) with *shiori* (bookmark).

## Install

**[Windows x64 downloads](https://github.com/harycp/Yomiri/releases)** · Open the
latest release and choose the `.exe` for a personal computer or the `.msi` for
a managed installation. Both installers lack Windows Authenticode signatures. Check the release notes
for known limitations and compare the download with `SHA256SUMS.txt`.

**[Android ARM64 downloads](https://github.com/harycp/Yomiri/releases/latest)** ·
Choose the signed `_arm64.apk` for Android 7.0 or newer on ARM64 devices.
If you installed a debug build, export a full backup to a separate location
and verify it before uninstalling that build. Install the release and restore
your backup. Future signed releases can update the app in place.

## In-app updates from v0.4.1

Install v0.4.1 manually if you use an older version. For the next release, open **Settings → General → App updates**, check for updates and choose **Update**. You can keep reading during the download. When you are ready, choose **Install and restart** on Windows or **Install** on Android and follow any system prompts. [How updates work](docs/OFFLINE_GUIDE.md#updates)

## Reading and references in v0.6.0

- Choose Original, Text or Adaptive in a PDF. Review recognized text, switch reading profiles and adjust page gestures.
- Select text for dictionary lookup, phrase translation, read aloud or a review of related passages. The assistant quotes your book and works locally.
- Open **Search → Memory** to revisit recent passages. Restrict search to your reading position or deliberately include the entire book. Build or remove an optional local text index.
- Open **Preview reference** beside the progress slider. Compare books or two parts of a book, switch between original PDF and text, open a bibliography when detected, or pin a section as a bookmark. Narrow screens use a temporary sheet.
- Manage optional resources and idle PDF retention under **Settings → Data**. Back up your library before upgrading to schema 10. [Reader guide and test coverage](docs/READER_v0.6.0.md).

## Find your next read in v0.5.0

- **Search your library** by title, author, series or ISBN. Find a quote, note or word across books and include previously recognized pages when needed.
- **Smart shelves** adapt to changes in your collection. Save a rule such as unread Indonesian books available on this device. Set a series and volume number from a result.
- **Pick a book** for a short focus session or an open-ended read. Suggestions and time estimates run locally.
- **Explore** two Indonesian reading paths with six books from [Penerbit BRIN](https://penerbit.brin.go.id/press/openaccess). Compare editions, save a wishlist and download one file at a time. See [coverage and attribution](docs/CATALOG_SOURCES.md) and [how to use discovery](docs/OFFLINE_GUIDE.md#find-and-save-books).

## Your Reading Journey in v0.4.0

Resume one of your three most recent unfinished books from the library. Open
**Reading stats** to explore your calendar or choose a book to see its history.
Set a finish date to get a daily reading plan as Yomiri learns your pace.

- **[Focus sessions](docs/OFFLINE_GUIDE.md#reading-stats-and-focus)** track active reading. Pause for a break and review your pages, highlights and notes when you finish.
- **[Reading goals](docs/OFFLINE_GUIDE.md#reading-stats-and-focus)** let you choose minutes, reading days or books finished. Try a 7-day or 30-day challenge.
- **[Recap cards](docs/OFFLINE_GUIDE.md#continue-reading-and-recaps)** turn a week, month, year or finished book into a shareable image. Titles and covers start hidden.

**Upgrading from v0.3.1?** Save a full ZIP outside the app first. Update every
device before syncing so older builds cannot overwrite the new history.
[Read the upgrade guide](docs/OFFLINE_GUIDE.md#finish-or-reread-a-book).

## Inside the reader

| When you want to… | Yomiri lets you… |
| --- | --- |
| Settle into a novel | Pick your own font and paper color, switch between scrolling and page turns, and save settings for one book. |
| Resume reading | [Return to your last passage](docs/OFFLINE_GUIDE.md#resume-reading-and-review-references), revisit earlier sessions and follow references without losing your place. |
| Study a PDF | Switch between original pages and [reflow](docs/OFFLINE_GUIDE.md#read-pdfs-on-a-phone), draw on the page, or read scans with offline Indonesian and English text recognition. |
| Keep a passage | Highlight text, add a note, or save a quote card as PNG or SVG. Choose a layout, match the cover and export a whole carousel as a ZIP. Share PNGs directly on Android. |
| Learn a word | Look it up in a local dictionary, save it to your vocabulary list, and export it to Anki. |
| Take your notes elsewhere | Export Markdown, PDF, HTML, JSON, CSV, or plain text. Create a database snapshot or a full ZIP backup with books. |

## Screenshots

These screenshots show the Indonesian interface before the Yomiri stamp replaced
the original logo. Open any image for a closer look.

### Windows

| Library | Reader |
| :---: | :---: |
| [![Four books in the Windows library with shelves and reading progress](docs/screenshots/windows-library.png)](docs/screenshots/windows-library.png) | [![The Brothers Karamazov open beside its table of contents](docs/screenshots/windows-reader.png)](docs/screenshots/windows-reader.png) |
| **Typography** | **App settings** |
| [![Page color, brightness and type controls beside a chapter](docs/screenshots/windows-typography.png)](docs/screenshots/windows-typography.png) | [![Theme, daily reading goal and app lock settings](docs/screenshots/windows-settings.png)](docs/screenshots/windows-settings.png) |

### Android

| Library | Reader | Styling |
| :---: | :---: | :---: |
| [![Android library with five covers in a grid](docs/screenshots/android-library.png)](docs/screenshots/android-library.png) | [![A Tale of Two Cities open in the Android reader](docs/screenshots/android-reader.png)](docs/screenshots/android-reader.png) | [![Android reading preferences with font size and paper colors](docs/screenshots/android-typography.png)](docs/screenshots/android-typography.png) |

## Supported formats

| Collection | File types |
| --- | --- |
| E-books | EPUB, MOBI, PRC, AZW, AZW3, FB2, UMD, CHM |
| Documents and slides | PDF, DjVu, XPS, OXPS, OFD, DOC, DOCX, PPT, PPTX, RTF |
| Comics | CBZ, CBR, CBT, CB7 |
| Text and web | TXT, Markdown, HTML, MHTML |
| Dictionaries and backups | MDict, StarDict, Yomiri `.hdz` packages |

Some formats use a fixed page layout. Others let the text reflow to fit the
screen. Encrypted books may need a DRM-free copy.

## Storage and sync

The 0.2 development line opens your local library without a Yomiri account, hosted API or environment file. Published 0.1.x installers still have the previous behavior. Before upgrading, download any remote-only files with the previous version and export a full backup.

- **Storage** shows estimated vault usage and lists missing book files. Snapshots include the database. A full ZIP adds local books, covers, fonts and dictionaries.
- **Personal sync** runs on request. Choose a desktop folder, WebDAV or S3-compatible storage. Connected folders may be uploaded by another application.
- **App language** defaults to Bahasa Indonesia. Choose English under **Pengaturan → Umum → Bahasa aplikasi** on Windows or Android. Both languages work offline.
- **Catalogs** include 11 online collections alongside the bundled BRIN reading paths. Browse [Wikisumber Indonesia](https://id.wikisource.org/) alongside Project Gutenberg, Wikisource in four other languages, Unglue.it, ManyBooks, Wolne Lektury, Bibliothèque numérique romande and The Anarchist Library. Search up to three saved collections together, or add your own OPDS feed. Available covers load automatically as you browse. See the [directory](apps/ui/src/lib/catalogs.json). Availability and reuse rights vary by title and country.
- **Updates** use GitHub Releases. Checks are manual by default. Installing a verified update always requires your confirmation.

See [offline use and recovery](docs/OFFLINE_GUIDE.md) and [privacy and permissions](PRIVACY.md). The old self-hosted service remains available at [v0.1.1](https://github.com/harycp/Yomiri/tree/v0.1.1).

## Development

Use stable Rust with edition 2024 support, Node.js 24, pnpm 12, and the
[Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.
The commands below start the desktop app on Windows using PowerShell.

```powershell
git clone --branch develop https://github.com/harycp/Yomiri.git
Set-Location Yomiri
pnpm --dir apps/ui install --frozen-lockfile
Set-Location apps/desktop
..\ui\node_modules\.bin\tauri.cmd dev
```

The desktop host starts the development server locally. Build dependencies require network access on a clean machine. See [architecture](docs/ARCHITECTURE.md).

## Contributing

A small test book, a clear bug report, or a patch can help someone read a
book that did not open correctly. Read the [contribution guide](CONTRIBUTING.md)
for setup and testing, then open your pull request against **`develop`**.

[Report a bug](https://github.com/harycp/Yomiri/issues/new?template=bug_report.yml)
· [Suggest a feature](https://github.com/harycp/Yomiri/issues/new?template=feature_request.yml)
· [Report a security issue privately](SECURITY.md)

| For readers | For contributors |
| --- | --- |
| [Changelog](CHANGELOG.md) | [Engineering guide](AGENTS.md) |
| [Roadmap](ROADMAP.md) | [Quiet Ivory design system](docs/QUIET_IVORY_DESIGN_SYSTEM.md) |
| [Releases](https://github.com/harycp/Yomiri/releases) | [CI and release process](docs/CI_CD.md) |

## License and contact

Yomiri is licensed under the [GNU Affero General Public License, version 3 or later](LICENSE).
Maintained by [Hary Capri](https://github.com/harycp) · [omegahary88@gmail.com](mailto:omegahary88@gmail.com).
