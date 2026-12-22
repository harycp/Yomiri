<div align="center">

# haread

**A fast, local-first, cross-platform e-book reader built with Rust.**

[![Rust](https://img.shields.io/badge/Rust-Edition%202024-orange.svg)](#architecture)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-24C8DB.svg)](#architecture)
[![SQLite FTS5](https://img.shields.io/badge/SQLite%20v5-WAL%20%2B%20FTS5-003B57.svg)](#architecture)
[![License: AGPL-3.0](https://img.shields.io/badge/License-AGPL--3.0--or--later-blue.svg)](#license)

[Features](#features) · [Supported Formats](#supported-formats) · [Architecture](#architecture) · [Free-Tier Infrastructure](#free-tier-cloud-infrastructure) · [Development](#local-development) · [Roadmap](#roadmap)

</div>

---

## Overview

**haread** is a modern, lightweight, privacy-focused e-book reader engineered around a native **Rust** core and **Tauri v2**. It is designed to deliver instant startup, minimal memory footprint, full-text SQLite FTS5 search, and a serene editorial reading workspace — starting with **Desktop (Windows, macOS, Linux)** and sharing 100% of its Rust core crates for **Android** expansion.

All cloud and sync capabilities are strictly **optional** (offline-first by default) and engineered to support both **100% free-tier Gateway Cloud** (`PostgreSQL`, `Upstash Redis`, `Gmail SMTP`, `Cloudinary`, `Cloudflare R2`) and **serverless BYO Direct Sync** (`WebDAV`, pure-Rust `S3 / R2`, or `Local Folder`) with zero vendor lock-in. The companion Gateway API (`crates/haread-server`) enforces **Clean Architecture + Hexagonal Ports & Adapters** with automated boundary tests, structured `ApiResponse<T>` envelopes, `X-Correlation-ID` distributed tracing, and `secrecy::SecretString` credential protection, while desktop secrets live securely inside the native **OS Keyring (`haread.vault`)**.

---

## Features

### Library & Quiet Ivory Workspace

- **Instant Local Vault & SQLite v5 FTS5**: Unified single-database storage (`haread.db` WAL + FTS5) with BM25 full-text search across titles, authors, descriptions, ISBNs, notes, vocabulary (`vocab_words_fts`), scanned pages (`ocr_pages_fts`), and indexed book content.
- **Native OS Drag-and-Drop & Dialog Import**: Drop books or portable `.hdz` book archives directly onto the desktop window or use the native file picker with automatic MD5/partial-MD5 deduplication, cover extraction, and automatic PDF page-1 thumbnail generation.
- **Quiet Ivory Design System**: Monochrome editorial workspace across three built-in themes (**Obsidian Dark**, **Paper Light**, **Warm Sepia**) using `--hr-*` tokens, tonal surface layering, **20 curated reading paper presets**, custom background/text hex pickers, brightness dimmer, **Per-Book Style Overrides** (sparse inheritance over global settings), custom local fonts (`.ttf`/`.otf`/`.woff`/`.woff2`), and Global/Per-Book Custom CSS.
- **High-Precision Library Navigation**: Collapsible dock sidebar, multi-tab workspace bar, grid/list bookshelf views, shelves, collections, favorites, finished/unread status badges, trash bin, interactive header cloud-sync status pill, and a keyboard-driven **Command Palette (`Ctrl+K`)**.
- **Zero-Copy Streaming (`haread://`)**: Custom URI protocol streams chapters, images, scoped stylesheets, fixed-layout pages, raw PDFs, covers, and validated user-installed fonts directly from Rust without loading entire books into frontend memory.

### Reading Engine, Annotations & Study Tools

- **True Paginated & Reflowable Engine**: Pixel-exact horizontal multi-column pagination (`Single`, `Double` with odd-column tail spacer), continuous vertical scroll (`Scroll`), RTL (`direction: rtl`), vertical CJK (`writing-mode: vertical-rl`), smooth page-turn animation, cross-chapter stepping, scoped EPUB CSS + `@font-face` + inline SVG rendering, `#fragment` internal link navigation, and a **Floating Return Banner** after TOC/footnote/note jumps.
- **Canonical EPUB CFI 1.1 & Precision Search**: Native Rust CFI 1.1 parser/serializer/comparator (`crates/haread-formats/src/cfi.rs`), structural XPath + CFI reopen restoration, chapter byte-weighted progress, and Rust streaming in-book full-text search (`Ctrl+F`) highlighted via `CSS.highlights`.
- **Zero-DOM Anti-Drift Annotations & Footnotes**:
  - Highlights in 4 visual styles (`background`, `underline`, `strikethrough`, `wavy`) rendered via `CSS.highlights` with **Triple-Selector Anti-Drift Anchors** (`cfi_range`, UTF-16 `text_position`, and W3C `TextQuoteSelector` auto-healing) and out-of-flow note icon badges.
  - Dockable **Note Editor Drawer** supporting `Plain Text`, `Markdown`, and `HTML` with live XSS-safe Rust preview (`pulldown-cmark` + `ammonia`), multi-tag pills, and IME-safe `Ctrl+Enter`.
  - Structural **Bookmarks (`Ctrl+D`)** with active ribbon indicator and 4-tab in-reader left sidebar (`Daftar Isi` | `Cari` | `Bookmark` | `Catatan`).
  - Semantic + DOM-cloning **Inline Footnote Popover** (same-chapter & cross-chapter loading, backlink loop protection).
- **High-DPI PDF, Reflow Mode, Vector Ink, Fixed-Layout SVG & Local Offline OCR**:
  - PDF vector canvas with aligned selectable `TextLayer` + Adaptive Gap-Bridging, zoom-invariant PDF text highlights (descending-width deduplication + clickable note badges), native PDF Outline TOC, and **Normalized Vector PDF Ink Canvas** (Pen, Highlighter, 5 Shapes, FreeText, Partial/Stroke Eraser, Command-Pattern Undo/Redo, Stylus auto-switch, enabled on **all** PDFs).
  - **Zero-Reload PDF Reflow Mode (`Asli | Reflow`)**: 6-stage spatial XY-cut multi-column engine (character-weighted font histogram, running header/footer stripper, rotation projection, real `<h1>`–`<h3>` & lists, smart de-hyphenation) sharing a single ref-counted `PDFDocumentProxy` cache and inheriting all 20 paper themes, `Aa` typography, 5-Stage Reading Aids, and `CSS.highlights`.
  - **Native Local Offline OCR (Zero Cloud / Zero Subprocess on Windows)**: In-process Windows WinRT `Windows.Media.Ocr` (~40–120 ms/page, full word bounding boxes) + cross-platform `tesseract` CLI (`stdin -> TSV`) with persistent **SQLite v4 FTS5** caching (`ocr_pages` + `ocr_pages_fts`), single/batch scan controls, searchable via `Ctrl+F`, and a selectable transparent `OcrTextLayerOverlay` over scanned PDFs, Comics, and DjVu pages.
  - **Crisp Vector Fixed-Layout & Comic Viewers**: Native pure-Rust vector SVG renderer for `XPS`/`OXPS`, `OFD` (GB/T 33190), `PPTX`, and legacy `PPT` (with collapsible **Catatan Pembicara** speaker-notes drawer and native selectable `<text>`), pure-Rust MRC `DjVu` decoder (`FORM:DJVU`/`FORM:DJVM`, IW44 + JB2 + `TXTa`/`TXTz` overlay), and Comic viewer (`CBZ`/`CBR`/`CBT`/`CB7` + `ComicInfo.xml`) with `Single`/`Spread (Solo Cover)`/`Webtoon` and `RTL Manga` reading mode.
- **Canonical 5-Stage Reading Aids Pipeline**:
  - Chinese `S2T`/`T2S`/`S2TW`/`S2HK` conversion (text-node-only with `WeakMap` revert), Global & Per-Book **Text Rules** (`replace`, `delete`, `highlight` via CSS `::after`), Semantic **Text Color** (6 Unicode categories + Latin-dominant auto-disable + custom word groups), **Bionic Reading** (instant unwrap revert), and zero-DOM host overlays: **Reading Ruler** (stepped line-snapped & smooth pointer-follow), **RSVP Speed Reading** (ORP reticle, `Intl.Segmenter`, WPM 100–1200, sentence rewind/forward, sync-back), In-Place **Paragraph Focus Mode**, and delta-time **Auto-Scroll**.
- **Global Knowledge Hub, Quote Card Studio & Reading Statistics**:
  - Unified **Highlights, Notes & Bookmarks Hub** (`Semua | Catatan | Sorotan | Bookmark`) powered by SQLite FTS5 (`notes_fts`), multi-tag AND filtering, book/style filters, inline editing, and Jump-to-Book.
  - **Quote Card Studio**: 5 editorial templates, 4 aspect ratios (`1:1`, `4:5`, `16:9`, `Auto`), and high-DPI PNG (2x/3x) + pure vector SVG export.
  - **Reading Stats Dashboard**: 20s SQLite heartbeat tracking with 90s idle timeout, visibility/focus pause, midnight splitting, live EWMA ETA, 5 KPI cards (strict `books_finished >= 99.5%`, separate Current vs Longest Streak, Daily Goal ring), native SVG Bar/Area trend chart with Rust adaptive bucketing, 52-week activity heatmap, and Top 10 books leaderboard.
- **Multi-Format Export, `.hdz` Portability & WAL-Safe Auto-Snapshots**:
  - Native Rust export across **6 formats** (`Markdown`, RFC-4180 `CSV` with UTF-8 BOM, `JSON`, `Plain Text`, standalone `HTML`, and selectable-text vector `PDF`), automatic multi-book `.zip` bundling, and round-trip `.json`/`.csv` import with MD5 book matching.
  - Portable **`.hdz` Book Archives** bundling book binary, cover, notes, PDF ink layers (UUIDv5-normalized), bookmarks, progress, reading sessions, and per-book style overrides with transactional pre-validated import.
  - **WAL-Safe Automated SQLite Snapshots (`VACUUM INTO` + ZIP)** on startup with automatic 30-snapshot rotation, `PRAGMA integrity_check`-verified restore (with pre-restore safety snapshot), tombstone-preserving sync consistency, and **Full Vault Backup/Restore** (including `books/`, `covers/`, `fonts/`, and `dicts/`).

### Auth, Dual-Mode Delta Sync, Metadata Lookup & Send-to-Kindle

- **Manual Auth, OTP & Active Device Management**:
  - Email + Argon2id password registration/login, email **OTP login & verification**, deep-link callback (`haread://auth/callback` with single-flight 5-second deduplication), single-flight JWT refresh with non-destructive auth expiry handling (never wipes local library or sync settings), and in-app **Active Device Management** (inspect & revoke sessions).
  - All tokens, WebDAV passwords, S3/R2 secret access keys, and optional Gmail App Passwords are stored exclusively in the OS credential manager (**OS Keyring `"haread.vault"`**: Windows Credential Manager, macOS Keychain, Linux Secret Service).
- **Offline-First Two-Phase Row-Level Delta Sync (`haread-sync`)**:
  - Synchronizes 14 entities (`books`, `shelves`, `shelf_books`, `collections`, `collection_books`, `reading_progress`, `notes`, `bookmarks`, `vocab_words`, `reading_sessions`, `user_settings`, `book_style_overrides`, `text_rules`, `plugins`) with per-row UTC timestamps, soft-delete tombstones (`deleted_at`), `local_path` preservation, and configurable conflict resolution (`LastWriteWins`, `PreferLocal`, `PreferCloud`).
  - **Two-Phase Cursor Commit**: Remote deltas are applied inside a single atomic SQLite transaction, and push/pull cursors advance only after full batch success.
  - **Dual-Mode Storage Backends**:
    - **`haread Cloud`**: Gateway PostgreSQL delta sync + SHA-256 signed Cloudinary covers + pure-Rust AWS SigV4 presigned **Cloudflare R2** binary transfers.
    - **Serverless BYO Direct Drives**: Sync both delta manifests (`haread-sync/manifest.json` + TTL advisory lock `haread-sync/.lock`) and binaries directly to **`WebDAV`** (recursive `MKCOL`, `quick-xml` `PROPFIND`, 64 KiB streaming), **`S3 / Cloudflare R2 / MinIO / B2`** (pure-Rust SigV4 + automatic **8 MiB Multipart Upload** with abort-on-failure), or **`Local Folder`** (atomic `.tmp` rename for OneDrive/Dropbox/Syncthing/NAS) — no companion server required.
  - **Single-Flight Auto-Sync Orchestrator**: Coordinates startup sync, debounced post-book-close sync, periodic background intervals, and manual sync triggers under a single-flight mutex.
  - **True Round-Trip Connection Probe**: Verifies `Write → Read & Byte-Compare → Delete` before reporting connection success.
- **Online Book Metadata Lookup & Hardened Cover Downloader**:
  - Search **OpenLibrary & Google Books** by ISBN, title, or author via `haread-server` (7-day cached via Moka L1 + Upstash Redis L2) with automatic **direct Rust fallback** when offline from Gateway.
  - Selected cover images are downloaded natively by Rust (`reqwest`) with strict **HTTPS-only, non-private-IP SSRF guard, 5 MB limit, and PNG/JPEG/WebP/GIF magic-byte validation**.
- **Dual-Mode Send-to-Kindle (up to 50 MB)**:
  - Dispatch `EPUB`, `PDF`, `TXT`, and other Kindle-compatible books directly from Library or Reader via **Gateway Mode** (Upstash rate-limited) or **Personal SMTP Mode** (user Gmail + App Password stored in OS Keyring `"haread.vault"`).

### Local Ecosystem, Read Aloud, Dictionaries, OPDS & Security

- **Local Offline Read Aloud (Baca Suara)**: Zero-DOM-mutation sentence highlighting via `CSS.highlights` (`hr-read-aloud`, preserving all UTF-16 highlight & CFI offsets), offline OS voice synthesis with anti-stall watchdog & speed control (`0.5×`–`2.5×`), **Sleep Timer** (`15`/`30`/`45`/`60` min or soft-stop at **End of Chapter**), automatic page/chapter turn, PDF text/OCR reading, and **"Baca dari sini"** selection trigger.
- **Pure-Rust Offline Dictionaries & Vocabulary**: 100% pure-Rust zero-C **MDict (`.mdx`/`.mdd` v1.2 & v2.0, RIPEMD-128 `encrypt & 2`, LZO1X + zlib, `@@@LINK=`)** and **StarDict (`.ifo` + `.idx`/`.idx.gz` 32/64-bit + `.dict`/`.dict.dz` DictZip + `.syn`)** engines with LRU block caching, `ammonia`-sanitized definitions, `/dict/<id>/asset/...` streaming, inline **Dictionary Popover**, and delta-sync-compliant **Vocabulary Workspace** (`vocab_words` + SQLite v5 `vocab_words_fts` + CSV & Anki export).
- **OPDS Book Catalogs & KOReader Progress Sync**: SSRF-hardened, cross-origin auth-isolated **OPDS 1.2 (Atom XML) & OPDS 2.0 (JSON)** catalog browser with OpenSearch & direct streaming download into `LocalVault` (passwords stored in OS Keyring); plus **KOReader (`kosync` v1)** progress sync with `partial_md5` matching and `DocFragment[N]` XPointer conversion.
- **Local Note Integrations (Obsidian / Markdown Folder & Anki)**: Idempotent per-book YAML-frontmatter Markdown export preserving user text outside managed blocks (`<!-- haread:start/end -->`) with optional auto-sync on note save/delete; plus local **AnkiConnect (JSON-RPC v6)** export for both notes/highlights and vocabulary cards.
- **App Lock, Custom Keyboard Shortcuts & GitHub Releases Checker**: Local **Argon2id** PIN/Password App Lock stored exclusively in OS Keyring (`"haread.vault"`) with startup lock, inactivity auto-lock, and 5-failure cooldown; canonical cross-platform custom keyboard shortcuts (`shortcuts.ts`) synced via `UserSettings`; and read-only GitHub Releases semver update checking opening official release pages safely.
- **Optional BYO AI Assistant (Deferred)**: Intentionally deferred so 100% of current features remain free and local-first without paid API requirements.

---

## Supported Formats

`haread-formats` implements a unified `BookDocument` trait with magic-byte detection across 25+ document and archive formats, rolled out across three tiers:

| Tier                  | Formats                                                                                                                 | Engine Strategy                                                                                                                                                                     |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Tier 1 (Live)**     | `EPUB` (2 & 3, scoped CSS & SVG), `PDF` (+ Vector Ink), `CBZ`, `CBT`, `CB7`, `TXT`, `MD`, `HTML`, `MHTML`, `FB2`, `HDZ` | 100% pure-Rust ZIP/TAR/7-Zip (`sevenz-rust`) streaming, `ammonia` HTML + scoped CSS sanitization, cached `lopdf` + vector canvas `TextLayer`, `chardetng`, transactional `.hdz`    |
| **Tier 2 (Live)**     | `CBR`, `MOBI`, `PRC`, `AZW`, `AZW3` (KF8), `DOCX`, `RTF`, `UMD`, `CHM`, `XPS`, `OXPS`, `DJVU`                           | 100% pure-Rust zero-C parsers: `rar-reader` + `ComicInfo.xml`, PalmDOC/HUFF-CDIC/KF8/DRM check, OOXML `docx`, byte-level `rtf`, UTF-16LE `umd`, ITSF+`lzxd` `chm`, OPC+`.odttf` `xps` SVG, IFF85/ZP/BZZ/JB2/IW44+`zune-jpeg` `djvu` PNG + `TXTz` |
| **Tier 3 (Live)**     | `DOC` (Word 6/95 & 97–2007), `OFD` (GB/T 33190), `PPTX`, `PPT` (MS-PPT), PDF Reflow + Native Local Offline OCR          | 100% pure-Rust `cfb` binary `doc`/`ppt`, `ofd` & `pptx`/`ppt` vector SVG + speaker notes, 6-stage XY-cut PDF Reflow, Windows in-process WinRT `OcrEngine` + Tesseract CLI + SQLite v4 FTS5 |

---

## Architecture

```mermaid
flowchart TB
    subgraph App["haread Client (Tauri v2 — Desktop now, Android ready)"]
        UI["apps/ui (Quiet Ivory UI · React 19 · TypeScript · Tailwind v4 · Zustand)"]
        Host["apps/desktop (126 Tauri IPC Commands · haread:// Protocol · OS Keyring haread.vault · Auto-Sync Orchestrator)"]
        Core["Rust Core Crates: haread-models · haread-formats · haread-storage · haread-sync · haread-services"]
        SQLite[("Local SQLite v5 WAL + FTS5 (Books · Notes · Vocab · OCR) + LocalVault + Snapshots")]
    end

    subgraph DirectBYO["Serverless BYO Direct Sync (No Gateway Required)"]
        BYO["WebDAV (PROPFIND/Stream) · Pure-Rust S3/R2 (SigV4 + 8 MiB Multipart) · Local Folder"]
    end

    subgraph Cloud["Optional 100% Free-Tier Cloud Stack"]
        Gateway["crates/haread-server (7 Clean Architecture Modules · Axum Gateway)"]
        PG[("PostgreSQL (database/migrations 001–003)")]
        Cache[("Hybrid Cache: Moka L1 + Upstash Redis L2")]
        Mail["Gmail SMTP (OTP & Send-to-Kindle)"]
        Cloudy["Cloudinary (SHA-256 Signed Cover Images)"]
        R2["Cloudflare R2 (10GB Free, Pure-Rust SigV4 Presign)"]
    end

    UI <-->|"Tauri IPC + haread://"| Host
    Host --> Core
    Core --> SQLite
    Core <-->|"Direct Streaming Sync + manifest.json"| BYO
    Core <-->|"HTTPS JSON Envelope + JWT + X-Correlation-ID"| Gateway
    Core -.->|"Direct Signed Upload"| Cloudy
    Core -.->|"Presigned Binary Sync"| R2
    Core -.->|"Direct Fallback Lookup + SMTP (Optional)"| Mail
    Gateway --> PG
    Gateway --> Cache
    Gateway --> Mail
    Gateway --> Cloudy
    Gateway --> R2
```

### Workspace Crates

| Path                     | Responsibility                                                                                                                                                                                                                                                                |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/haread-models`   | Shared domain entities (`Book`, `Note`, `TextAnchor`, `PdfInkPage`, `Bookmark`, `TextRule`, `BookStyleOverride`, `CustomFont`, `OcrPageResult`, `LocalDictionary`, `VocabWord`, `OpdsCatalog`, `KoreaderConfig`, `IntegrationsConfig`, `AppLockStatus`, `UpdateCheckResult`, `SyncConfig`, `AuthStatus`, `UserSettings`, `HareadError`). |
| `crates/haread-formats`  | Unified `BookDocument` trait, magic-byte & container detector, canonical EPUB CFI 1.1 engine, XSS-safe Markdown/HTML & dictionary HTML sanitizer, scoped CSS/SVG sanitizer, streaming in-book search, **100% pure-Rust Tier 1–3 parsers (25+ formats)**, and pure-Rust **MDict & StarDict** dictionary engines. |
| `crates/haread-storage`  | Local SQLite v5 WAL + FTS5 database (`sync_repo`, `notes_repo`, `bookmarks_repo`, `vocab_repo` + `vocab_words_fts`, `dicts_repo`, `styles_repo`, `stats_repo`, `ocr_repo` + `ocr_pages_fts`), `LocalVault` filesystem containment, 6-format annotation exporter/importer, idempotent Obsidian/Markdown exporter, `.hdz` archive engine, WAL-safe snapshots & backup. |
| `crates/haread-sync`     | Offline-first Two-Phase Cursor Commit `DeltaSyncEngine`, LWW/PreferLocal/PreferCloud conflict resolution, and streaming `RemoteObjectStore` implementations (`GatewayR2Store`, `WebDavStore`, `S3R2Store` with 8 MiB multipart, `LocalFolderStore`) + round-trip probe.            |
| `crates/haread-services` | Client-side `HareadApiClient` (`ApiEnvelope<T>` unwrapping + single-flight token refresh), OpenLibrary & Google Books direct metadata fallback, SSRF/magic-byte-guarded cover downloader, Personal SMTP `lettre` client, **Native Offline OCR** (WinRT + Tesseract), **OPDS 1.2/2.0**, **KOReader `kosync`**, **AnkiConnect**, **Argon2id App Lock**, and **GitHub Releases** update checker. |
| `crates/haread-server`   | Clean Architecture Rust Axum API Gateway with 7 feature modules (`auth`, `books`, `mail`, `media`, `storage`, `sync`, `system`), `pkg/storage/r2.rs` pure-Rust SigV4 presigner, `pkg/database/` optional PostgreSQL pool, and automated boundary tests.                            |
| `apps/desktop`           | Tauri v2 host registering `haread://` streaming protocol (`book/`, `cover/`, `font/`, `dict/`, `auth/callback` deep-link), OS Keyring `"haread.vault"`, single-flight Auto-Sync Orchestrator, `BookSessionPool`, `DictSessionPool`, startup auto-snapshots, and **126 typed IPC commands**. |
| `apps/ui`                | Thin React 19 + TypeScript + Tailwind CSS v4 frontend implementing the **Quiet Ivory Design System** (Obsidian Dark, Paper Light, Warm Sepia, 20 paper presets), `CSS.highlights`, vector PDF Ink, 6-stage PDF Reflow, Fixed SVG/DjVu & OCR overlays, Reading Aids, Offline Read Aloud, Dictionary Popover, Vocab & OPDS Catalog workspaces, App Lock overlay, Knowledge Hub, Stats, Quote Card Studio, and Cloud Sync Hub. |
| `database/migrations`    | Standard PostgreSQL SQL migrations (`001_initial_schema.sql`, `002_phase2_annotations_and_styles.sql`, `003_phase3_sync_parity.sql`) providing full 1:1 row-level delta sync parity with SQLite v3.                                                                           |

---

## Free-Tier Cloud Infrastructure

All server-side secrets remain inside `haread-server` wrapped in `secrecy::SecretString`, while personal user credentials remain inside the native **OS Keyring (`haread.vault`)**:

| Service                         | Purpose                                                                                  | Free-Tier Strategy                                                                          |
| ------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| **PostgreSQL** (`database/`)    | Manual auth (`users`, `auth_sessions`, `auth_otps`) & 14-entity delta sync               | Text & metadata only (migrations `001`–`003`) — easily fits within 500 MB free tiers        |
| **Cloudinary**                  | Book cover images & user avatars                                                         | Server-issued SHA-256 signed direct uploads with automatic `f_auto,q_auto` optimization     |
| **Cloudflare R2 / S3 / WebDAV** | Optional cloud sync for large book binaries (`EPUB`/`PDF`/`CBZ`) & BYO direct drive sync | **10 GB storage + 0 egress fees** on R2 via presigned URLs or direct BYO SigV4/WebDAV/Local |
| **Gmail SMTP**                  | Auth OTP verification emails & Send-to-Kindle delivery (up to 50 MB)                     | App Password via Rust `lettre`, either rate-limited on Gateway or via Personal OS Keyring   |
| **Moka L1 + Upstash Redis L2**  | Ephemeral OTP TTL, rate-limiting, & OpenLibrary/Google Books metadata caching            | In-memory L1 absorbs hot reads + 500,000 commands/month free Upstash REST L2 (7d TTL)       |
| **BYO AI**                      | Translation, Q&A, summaries, AI dictionary                                               | Direct client connection to Gemini Free, Groq, OpenRouter `:free`, or local Ollama          |
| **GitHub Releases**             | Cross-platform desktop installers & auto-updates                                         | Free global distribution CDN                                                                |

See [`docs/INFRASTRUCTURE_SETUP.md`](./docs/INFRASTRUCTURE_SETUP.md) for step-by-step setup instructions and [`docs/QUIET_IVORY_DESIGN_SYSTEM.md`](./docs/QUIET_IVORY_DESIGN_SYSTEM.md) for the UI design specification.

---

## Local Development

### Prerequisites

- **Rust** (stable toolchain, edition 2024 — `rustc`, `cargo`, `rustfmt`, `clippy`)
- **Node.js** `>= 20` and **pnpm** `>= 10`
- OS WebView dependencies for Tauri v2 (WebView2 on Windows, WebKitGTK on Linux, Xcode CLT on macOS)

### Setup & Run

1. **Copy environment template**:

   ```bash
   cp .env.example .env
   ```

2. **Install UI dependencies & build frontend**:

   ```bash
   pnpm --dir apps/ui install
   pnpm --dir apps/ui build
   ```

3. **Verify Rust workspace, Clean Architecture boundaries, formatting, lints, and tests**:

   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --exclude haread-desktop --all-targets -- -D warnings
   cargo clippy -p haread-desktop -- -D warnings
   cargo test --workspace --exclude haread-desktop
   pnpm --dir apps/ui exec tsc --noEmit
   ```

4. **Launch desktop app in development mode**:

   ```bash
   pnpm --dir apps/ui tauri dev
   ```

5. _(Optional)_ **Run the Rust API Gateway locally**:
   ```bash
   cargo run -p haread-server --bin api
   ```

---

## Roadmap

- [x] **Phase 0 — Workspace & Infrastructure Foundation**: 7-crate Rust workspace (`rustfmt.toml`, `clippy.toml`, `deny.toml`), Tauri v2 host + `haread://` protocol, SQLite WAL + FTS5, PostgreSQL manual-auth schema (`database/`), Clean Architecture `haread-server` (Argon2id+JWT, Gmail SMTP, Hybrid Moka+Upstash cache, Cloudinary SHA-256 signing, `ApiResponse<T>`, `X-Correlation-ID`, automated `architecture_boundaries` tests), and high-precision UI shell with Command Palette (`Ctrl+K`).
- [x] **Phase 1 — Core Local Reader MVP**: Book import to `LocalVault` with MD5/partial-MD5 deduplication & cover extraction, native Rust Tier 1 parsers (`EPUB`, `PDF`, `CBZ/CBT`, `TXT`, `MD`, `HTML/MHTML`, `FB2`), zero-copy `haread://` protocol streaming (`BookSessionPool`), Bookshelf/Shelves/Trash management, and multi-tab Reader workspace.
- [x] **Phase 1.5 — Core Engine Hardening**: True horizontal multi-column pagination (`Single`/`Double` with odd-column tail spacer & RTL), cross-chapter page stepping, structural XPath/CFI reopen restoration, byte-weighted reading progress, scoped EPUB CSS + `@font-face` + inline SVG rewriting, `#fragment` TOC & internal link navigation, Rust streaming in-book full-text search (`Ctrl+F`) with anti-drift `CSS.highlights`, PDF `TextLayer` + native Outline TOC + `Single`/`Spread (Solo Cover)`/`Continuous Scroll` + automatic page-1 cover thumbnail generation, Comic `CB7` (`sevenz-rust`) + `Solo Cover` + `RTL Manga`, and native OS Drag-and-Drop import.
- [x] **Phase 2 — Annotations, PDF Ink, Reading Aids, Stats & Portability**: Canonical Rust CFI 1.1 & XSS-safe Markdown preview, zero-DOM `CSS.highlights` with Triple-Selector auto-healing anchors, Selection Popover & Note Editor Drawer, structural Bookmarks & semantic DOM-cloning Footnote Popover, Normalized Vector PDF Ink (all PDFs, Stylus auto-switch, Undo/Redo, Partial/Stroke Eraser) + zoom-invariant PDF highlights + Adaptive TextLayer gap-bridging, 5-Stage Reading Aids Pipeline (S2T/T2S, Text Rules, Text Color, Bionic, Reading Ruler, RSVP, Paragraph Focus, Auto-Scroll), 20 Paper Presets + Per-Book Style Overrides + Custom Local Fonts (`haread://font/`) + Custom CSS, Global Notes/Bookmarks Hub (`notes_fts`), Quote Card Studio (PNG/SVG), Reading Stats Dashboard (20s heartbeat, idle/focus pause, midnight split, Current vs Longest Streak, adaptive chart, 52-week heatmap, EWMA ETA), 6-format Export + Round-Trip Import, portable `.hdz` archives, WAL-safe `VACUUM INTO` auto-snapshots + Full Vault Backup/Restore, and **Quiet Ivory Design System** unification across every workspace screen.
- [x] **Phase 3 — Auth, Dual-Mode Delta Sync, Metadata Lookup & Send-to-Kindle**: Full `haread-server` PostgreSQL auth/OTP/devices/sync/R2-presign/books-lookup implementation across 7 Clean Architecture modules; SQLite v3 + PG `003` tombstone & UUIDv5 sync parity; OS Keyring `"haread.vault"` secret vault; Two-Phase Cursor Commit `DeltaSyncEngine` across 14 entities (`LastWriteWins`, `PreferLocal`, `PreferCloud`, preserving `local_path`); Gateway R2/Cloudinary cloud sync + Serverless BYO Direct Drivers (`WebDAV` `PROPFIND`/streaming, pure-Rust `S3/R2` SigV4 + 8 MiB multipart upload with auto-abort, `LocalFolder` atomic rename) with honest `Write → Read/Verify → Delete` connection probing; single-flight auto-sync orchestrator + `haread://auth/callback` deep-link deduplication; OpenLibrary/Google Books cached + direct fallback metadata lookup with SSRF/HTTPS/magic-byte-hardened Rust cover downloads; Dual-Mode Send-to-Kindle (`50 MB`); `PRAGMA integrity_check` snapshot/backup hardening; and Quiet Ivory Cloud/Sync, Metadata Lookup, & Kindle UI.
- [x] **Phase 4 — Tier 2 & Tier 3 Format Expansion, PDF Reflow & Native Local Offline OCR**: 100% pure-Rust zero-C parsers across all 25+ formats (`CBR` via `rar-reader` + `ComicInfo.xml`, `MOBI`/`PRC`/`AZW`/`AZW3` KF8 with DRM check + HUFF/CDIC + `FONT` XOR+zlib, `DOCX` OOXML, byte-level `RTF`, UTF-16LE `UMD`, `CHM` ITSF+PMGL+`lzxd`+LCID+`.hhc`/`#TOCIDX`, `XPS`/`OXPS` OPC+`.odttf` XOR SVG, `DJVU` IFF85/ZP/BZZ/JB2/IW44+`zune-jpeg` PNG+`TXTz`, legacy binary `DOC` via `cfb`, `OFD` GB/T 33190 SVG, `PPTX`/`PPT` SVG + Speaker Notes drawer, cached `lopdf` + PDF Outlines); 6-stage XY-cut multi-column **PDF Reflow Mode** (`Asli | Reflow` zero-reload toggle sharing a single `PDFDocumentProxy` cache and inheriting all 5-Stage Reading Aids, 20 paper presets, & `CSS.highlights`); **Native Local Offline OCR** (in-process Windows WinRT `OcrEngine` with MTA pinning + `tesseract` CLI `stdin -> TSV` + SQLite v4 `ocr_pages`/`ocr_pages_fts` merged into `Ctrl+F`); Quiet Ivory `FixedDocumentViewer`, `OcrPopoverControl`, & selectable `OcrTextLayerOverlay`; and **92 typed Tauri IPC commands**.
- [x] **Phase 5 — Advanced Local Ecosystem (100% Free & Offline-First; Paid AI Deferred)**: Zero-DOM-mutation **Offline Read Aloud** (`CSS.highlights` `hr-read-aloud`, Sleep Timer, auto page/chapter turn, PDF text/OCR support, "Baca dari sini"); 100% pure-Rust **MDict (`.mdx`/`.mdd`, RIPEMD-128, LZO1X) & StarDict (32/64-bit, DictZip, `.syn`)** local dictionaries + `/dict/<id>/asset/...` streaming + `DictionaryPopover` + delta-sync **Vocabulary Workspace** (`SQLite v5` + `vocab_words_fts`); SSRF/cross-origin-hardened **OPDS 1.2 & 2.0 Book Catalogs**; **KOReader (`kosync` v1)** progress sync (`partial_md5` + `DocFragment[N]`); idempotent **Obsidian / Markdown Folder** export (with auto-sync) & local **AnkiConnect** export; **Argon2id App Lock** in OS Keyring `"haread.vault"` with idle auto-lock & cooldown; canonical **Custom Keyboard Shortcuts**; read-only **GitHub Releases** update checker; and **126 typed Tauri IPC commands**. _(Paid/BYO AI assistant intentionally deferred per user preference.)_
- [x] **Phase 6 — Android Expansion (Tauri v2 Mobile)**: Shared Rust core compiled natively for `aarch64-linux-android` (0% rewrite across all 6 core crates + bundled SQLite FTS5 + 25+ pure-Rust parsers), Android SAF `content://` FD streaming (`tauri-plugin-fs` + magic-byte/ZIP sniffing), sandboxed app-private credential vault on Android (OS Keyring on desktop), `http://haread.localhost` custom protocol + `usesCleartextTraffic` support, adaptive launcher icons, edge-to-edge safe-area insets, Android hardware Back button handling, **Quiet Ivory Mobile UI** (compact header, 3-cover pocket grid, 5-tab bottom nav, slide-over drawer, immersive auto-hiding reader chrome, swipe flip & 3-zone tap navigation, mobile `selectionchange` support, rounded bottom sheets for Typography & Note Editor, scrollable fixed-layout toolbars), and debug-signed `arm64-v8a` APK packaging (`app-arm64-debug.apk`).

---

## Contributing

Please read [`AGENTS.md`](./AGENTS.md) before making changes to understand crate boundaries, Clean Architecture enforcement rules, IPC registration rules, Quiet Ivory design tokens, and security invariants.

---

## License

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**.
