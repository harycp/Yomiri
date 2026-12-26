<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./apps/ui/src/assets/brand/yomiri-mark-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="./apps/ui/src/assets/brand/yomiri-mark-light.svg" />
  <img src="./apps/ui/src/assets/brand/yomiri-mark-light.svg" alt="Yomiri logo" width="84" height="84" />
</picture>

# Yomiri

**Your books. Your quiet place.**

Local-first e-book reader built with Rust and Tauri v2 for desktop and Android.

</div>

---

## Overview

Development happens on `develop`. Production Gateway images are published to GHCR
after a successful release pull request into `master`. See the
[branch policy and CI setup](docs/CI_CD.md) before the first release.

**Yomiri** — from *Yomi* (reading) and *Shiori* (bookmark) — stores your library, notes, highlights, and reading history locally in SQLite without requiring an account. Cloud sync and external services are completely optional.

### Core Capabilities

- **25+ formats** — `EPUB`, `PDF` (native canvas, reflow mode, vector ink, offline text recognition), `MOBI`/`AZW3`, `CBZ`/`CBR`/`CBT`/`CB7`, `DOCX`/`DOC`, `RTF`, `TXT`/`MD`/`HTML`, `FB2`, `DjVu`, `CHM`, `XPS`/`OXPS`, `OFD`, `PPTX`/`PPT`, `UMD`, and portable `.hdz` book packages.
- **Reading experience** — paginated single/double-page or continuous scroll, tactile page-turn animation with offline paper audio, custom fonts, 3 workspace themes + 20 paper presets, and per-book style overrides.
- **Annotations & study** — highlights, notes, bookmarks, inline footnotes, quote card export (PNG/SVG), reading statistics, local offline dictionaries (`MDict` & `StarDict`), vocabulary list, and offline read aloud.
- **Portability & integrations** — export notes (`MD`, `PDF`, `HTML`, `JSON`, `CSV`, `TXT`), auto-snapshots & full vault backup, Obsidian folder sync, Anki export, OPDS catalogs, KOReader progress sync, Send-to-Kindle, and local PIN/password app lock.
- **Optional sync** — use local-only storage, sync via WebDAV / S3 / Backblaze B2 / local folder, or self-host the included Rust API gateway (`yomiri-server`).

---

## Repository Structure

| Path | Description |
| --- | --- |
| `apps/desktop` | Tauri v2 host (Windows, macOS, Linux, Android) & `yomiri://` asset protocol |
| `apps/ui` | React 19 + TypeScript + Tailwind v4 frontend |
| `crates/yomiri-models` | Shared domain models and configuration types |
| `crates/yomiri-formats` | Pure-Rust document parsers, EPUB CFI, sanitizers, and dictionary engines |
| `crates/yomiri-storage` | Local SQLite (WAL + FTS5) vault, exporters, `.hdz` archives, and backups |
| `crates/yomiri-sync` | Delta sync engine and storage drivers (Gateway, WebDAV, S3/B2, Local Folder) |
| `crates/yomiri-services` | Offline text recognition, OS speech, OPDS, KOReader, Anki, App Lock, updater |
| `crates/yomiri-server` | Optional Axum API gateway (PostgreSQL, Redis, Cloudinary, Backblaze B2, SMTP) |
| `database/migrations` | PostgreSQL migrations for `yomiri-server` |

---

## Development

### Prerequisites

- Rust (stable, edition 2024)
- Node.js `>= 20` and `pnpm >= 10`
- Platform WebView dependencies for Tauri v2

### Quick Start

```bash
# Install and build frontend
pnpm --dir apps/ui install
pnpm --dir apps/ui build

# Run desktop app in dev mode
pnpm --dir apps/ui tauri dev

# Run checks & tests
cargo fmt --all -- --check
cargo test --workspace --exclude yomiri-desktop
pnpm --dir apps/ui exec tsc --noEmit
```

To run the optional cloud gateway locally:

```bash
cp .env.example .env
cargo run -p yomiri-server --bin api
```

---

## Documentation

- [Design System](./docs/QUIET_IVORY_DESIGN_SYSTEM.md)
- [Cloud Infrastructure Setup](./docs/INFRASTRUCTURE_SETUP.md)
- [Architecture & Contribution Rules](./AGENTS.md)

## License

[AGPL-3.0-or-later](./Cargo.toml)
