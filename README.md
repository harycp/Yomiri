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

Yomiri is a local-first e-book reader for **Windows and Android**. Open a book,
mark a passage, and pick up where you left off. Your library, reading history,
and notes stay on your device unless you choose to sync or export them.
You can read offline without an account.

The name pairs *yomi* (reading) with *shiori* (bookmark).

## Install

**[Windows x64 downloads](https://github.com/harycp/Yomiri/releases)** · Open the
latest release and choose the `.exe` for a personal computer or the `.msi` for
a managed installation. Both installers are unsigned. Check the release notes
for known limitations and compare the download with `SHA256SUMS.txt`.

**Android** · A signed Android package is still in preparation. The screenshots
below show a development build. You can also [build the desktop app](#development).

## Inside the reader

| When you want to… | Yomiri lets you… |
| --- | --- |
| Settle into a novel | Pick your own font and paper color, switch between scrolling and page turns, and save settings for one book. |
| Study a PDF | Switch between original pages and reflow, draw on the page, or run offline text recognition on scans. |
| Keep a passage | Highlight text, add a note, or share a quote card as PNG or SVG. |
| Learn a word | Look it up in a local dictionary, save it to your vocabulary list, and export it to Anki. |
| Take your notes elsewhere | Export Markdown, PDF, HTML, JSON, CSV, or plain text. Back up the whole library as a snapshot. |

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

Yomiri keeps a local SQLite database and a vault for book files. Choose the
setup that suits your library.

- **One device** — Read, annotate, search, and back up your library locally.
- **Your own storage** — Sync through a local folder, WebDAV, or S3-compatible storage such as Backblaze B2.
- **Self-hosted Gateway** — Run the optional Rust API for account access, sync, cover storage, and email delivery. See [infrastructure setup](docs/INFRASTRUCTURE_SETUP.md).

Online features such as catalog browsing, metadata lookup and email delivery
contact their respective providers. The Gateway container is a server component.
It does not install the reader.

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

The desktop host starts the UI development server. No Gateway credentials
are needed for local reading. For work on the server, start with the
[Gateway setup guide](docs/INFRASTRUCTURE_SETUP.md) and run
`cargo run --locked -p yomiri-server --bin api` from the repository root.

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
