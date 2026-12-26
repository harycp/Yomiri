# Changelog

This log tracks changes readers and people running the Gateway will notice.
Published builds will appear on [GitHub Releases](https://github.com/harycp/Yomiri/releases).

## Unreleased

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
