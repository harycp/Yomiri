# AGENTS.md — Engineering & Architecture Guide for `yomiri`

This document defines the authoritative architecture, Clean Architecture boundaries, invariants, security rules, visual design laws, build commands, and coding conventions for **yomiri**. Read the relevant sections before modifying any crate, backend vertical slice, UI module, database migration, or IPC boundary.

---

## 1. Hard Rules (Non-Negotiable)

1. **Never Auto-Commit or Push**: Never run `git commit`, `git push`, or destructive git commands unless explicitly instructed by the user. Present changes and verification results so the user controls git history.
2. **Strict Brand Hygiene**: This repository is exclusively **yomiri**. Do not introduce third-party reader/editor brand names in identifiers, CSS variables, theme enums, comments, filenames, or UI copy. All theme tokens use the `--hr-*` prefix and `.font-mono-hr` utility class.
3. **Zero Secrets in Client Binaries**: Never embed database credentials (`DATABASE_URL`), JWT signing keys, `GMAIL_SMTP_APP_PASSWORD`, `UPSTASH_REDIS_REST_TOKEN`, `CLOUDINARY_API_SECRET`, `CLOUDINARY_URL`, `B2_SECRET_ACCESS_KEY`, or legacy `R2_SECRET_ACCESS_KEY` inside `apps/desktop` or `apps/ui`. All privileged cloud operations execute exclusively in `crates/yomiri-server` (Gateway Mode) and wrap secrets in `secrecy::SecretString`.
4. **OS Keyring Credential Isolation (`apps/desktop/src/keyring_vault.rs`)**: Client-side user credentials (Gateway `access_token`/`refresh_token`, WebDAV password, BYO S3/B2 `secret_access_key`, Personal SMTP password, `app_lock_secret_hash`, `kosync_auth_key`, `anki_connect_api_key`, `opds_password:<catalog_id>`) **MUST** live solely in the OS Keyring under service `"yomiri.vault"`. Never persist raw secrets to SQLite, `settings` JSON, or `tracing` logs. Passing `None` preserves an existing Keyring entry; passing `Some("")` explicitly deletes it.
5. **Strict Clean Architecture Boundaries (`crates/yomiri-server`)**: Layer rules are enforced automatically by `crates/yomiri-server/tests/architecture_boundaries.rs`. Never bypass them (see Section 4).
6. **No Direct DB/FS Access from WebView**: `apps/ui` must never touch SQLite or the local filesystem directly. All persistence, indexing, exports, snapshots, sync, and file streaming go through typed Tauri IPC commands (`apps/desktop/src/lib.rs`) and the `yomiri://` custom protocol.
7. **Vault Path Containment**: Any filesystem operation on user books, covers, fonts, or snapshots must pass through `yomiri_storage::LocalVault::validate_child_path` to prevent path traversal outside the vault root.
8. **Search Before Creating**: Check existing crates, vertical slices, models, and hooks before adding new modules or utility files.

---

## 2. Commands & Verification Matrix

### Branches and releases

Start work on `develop` or a feature branch based on it. Target `develop` for
feature PRs. Only a release PR from this repository's `develop` can target
`master`. Keep `develop` after merging. The required GitHub check is
`Quality Gate`. See [CI setup](docs/CI_CD.md) for ruleset activation and GHCR.
Include the root `Cargo.lock` whenever workspace dependencies change.

### Local verification

Run all Rust commands from the workspace root (`yomiri/`) and UI commands from `yomiri/apps/ui/` (or via root `package.json` scripts).

> **Tauri v2 CWD Note**: `tauri.conf.json` `beforeDevCommand` / `beforeBuildCommand` execute with `CWD = yomiri/apps/` (parent of `apps/desktop`), so they must use `pnpm --dir ui dev` / `pnpm --dir ui build`.

```bash
# --- Rust Workspace ---
cargo fmt --all -- --check                                                      # Enforce rustfmt.toml (max_width=100, reorder_imports)
cargo clippy --workspace --exclude yomiri-desktop --all-targets -- -D warnings  # Zero-warning strict lints (clippy.toml)
cargo clippy -p yomiri-desktop -- -D warnings                                   # Strict lints on Tauri desktop host
cargo check --workspace                                                         # Type-check all 7 crates (including Tauri desktop host)
cargo test --workspace --exclude yomiri-desktop                                 # Unit tests + Clean Architecture boundary & HTTP contract tests
cargo run -p yomiri-server --bin api                                            # Run the local Rust API Gateway (default 127.0.0.1:8787)

# --- Frontend UI (apps/ui) ---
pnpm --dir apps/ui install                                                      # Install frontend dependencies (pnpm-workspace.yaml allowBuilds)
pnpm --dir apps/ui typecheck                                                    # TypeScript strict check (tsc --noEmit)
pnpm --dir apps/ui build                                                        # Production bundle (tsc + vite build -> apps/ui/dist)
pnpm --dir apps/ui dev                                                          # Vite dev server on http://127.0.0.1:1420

# --- Desktop App (Tauri v2, run from apps/desktop) ---
..\ui\node_modules\.bin\tauri dev                                               # Launch desktop app with HMR
..\ui\node_modules\.bin\tauri build --no-bundle --debug                         # Build debug Windows desktop binary
..\ui\node_modules\.bin\tauri build                                             # Build release desktop installers

# --- Android Mobile (Tauri v2, arm64-v8a on Windows) ---
# Direct clang.exe linker avoids NDK .cmd wrapper quoting issues with --version-script on Windows.
cargo build --package yomiri-desktop --manifest-path apps/desktop/Cargo.toml --target aarch64-linux-android --features "tauri/custom-protocol" --lib
# Copy stripped libyomiri_desktop_lib.so into apps/desktop/gen/android/app/src/main/jniLibs/arm64-v8a/, then run:
.\gradlew.bat assembleArm64Debug -x rustBuildArm64Debug -PtargetList=aarch64 -PabiList=arm64-v8a -ParchList=arm64 --no-daemon
```

### Workspace Quality Configs

- **`rustfmt.toml`**: `edition = "2024"`, `max_width = 100`, `reorder_imports = true`, `use_field_init_shorthand = true`.
- **`clippy.toml`**: `cognitive-complexity-threshold = 25`, `too-many-arguments-threshold = 7`.
- **`deny.toml`**: Supply-chain license, advisory, and duplicate crate policy (`cargo deny check`).
- **`.cargo/config.toml`**: Sets `target-dir = "C:/Users/Public/yomiri-target"` so MinGW `windres` never fails on spaces in user profile paths and multi-GB build artifacts stay outside cloud-synced folders.
- **`apps/desktop/Cargo.toml`**: Keep `crate-type = ["rlib"]` for Windows GNU desktop builds (building `cdylib` on Windows GNU hits the PE 65,535 export-ordinal limit `export ordinal too large` and spikes link RAM/disk). Only use `cdylib` when compiling Android/iOS mobile targets (e.g. `cargo rustc --crate-type cdylib --target aarch64-linux-android`).
- **Android Build & Credential Vault**:
  - `resolve_default_vault_dir()` uses `app.path().app_local_data_dir()` inside `.setup(...)` so Android persists SQLite & books in permanent sandboxed storage (never `temp_dir`).
  - `default_protocol_origin()` returns `"http://yomiri.localhost"` on **both Windows and Android**.
  - On Android, `apps/desktop/src/keyring_vault.rs` uses an app-private sandboxed file (`<app_local_data_dir>/.private_secrets.json`, `0o600`, strictly outside `vault/` so it is never synced or backed up), while desktop continues using OS Keyring `"yomiri.vault"`.
  - File picking/exporting uses async `oneshot` dialogs without strict MIME filters on Android (so exotic extensions like `.azw3`, `.cbz`, `.hdz`, `.mdx` remain selectable) and streams SAF `content://` URIs via `tauri-plugin-fs` FD access with `sniff_book_extension()` ZIP/magic-byte detection.

---

## 3. Workspace Architecture

`yomiri` follows a **Rust-First Dual-Layer Architecture**: ~85% of application logic (parsing, archive streaming, CFI 1.1 parsing/ordering, Markdown/HTML sanitization, PDF metadata, SQLite FTS5 indexing, in-book search, reading statistics aggregation, multi-format export/import, `.hdz` packaging, WAL-safe snapshots, offline-first delta sync, WebDAV/S3/LocalFolder/Gateway drivers, online metadata lookup, authentication, and networking) resides in platform-agnostic Rust crates shared between Desktop (current focus) and Android (Phase 6 via Tauri v2 Mobile).

```text
yomiri/
├── Cargo.toml                                    # Rust Cargo Workspace root (edition 2024, uuid v4+v7, release profile)
├── rustfmt.toml                                  # Code formatting rules
├── clippy.toml                                   # Cognitive complexity & function signature lint thresholds
├── deny.toml                                     # Dependency security & license audit config
├── .cargo/config.toml                            # Space-free target-dir outside synced directories
├── .env.example                                  # Complete server & client env contract
├── database/
│   └── migrations/
│       ├── 001_initial_schema.sql                # Standard PostgreSQL schema (Manual Auth + Sync + Cloudinary + B2)
│       ├── 002_phase2_annotations_and_styles.sql # Phase 2 PostgreSQL parity (bookmarks, styles, sessions, text_rules)
│       └── 003_phase3_sync_parity.sql            # Phase 3 PostgreSQL parity (sync cursors, book/cover keys, devices)
├── crates/
│   ├── yomiri-models/                            # Pure domain structs (Book, Note, OCR, Dictionary, OPDS, KOReader, AppLock, Auth, Sync, Config)
│   ├── yomiri-formats/                           # BookDocument trait, detector, CFI 1.1, sanitizers, 100% pure-Rust Tier 1–3 parsers (25+ formats) + MDict/StarDict
│   ├── yomiri-storage/                           # SQLite WAL + FTS5 (v5: books/notes/vocab/ocr), LocalVault, repos, obsidian/6-format exporters, .hdz, snapshots, sync_repo
│   ├── yomiri-sync/                              # Offline-first DeltaSyncEngine, conflict resolution, drivers (Gateway B2/WebDAV/S3/LocalFolder)
│   ├── yomiri-services/                          # YomiriApiClient, MetadataLookup, Personal SMTP, Native Offline OCR, OPDS, KOReader, Anki, Argon2id AppLock, Updater
│   └── yomiri-server/                            # Clean Architecture Axum Gateway API (bin: api)
├── apps/
│   ├── desktop/                                  # Tauri v2 host (126 IPC commands, BookSessionPool, DictSessionPool, KeyringVault, SyncManager, yomiri:// protocol)
│   └── ui/                                       # Thin React 19 + TypeScript + Tailwind CSS v4 + Zustand workspace UI
└── docs/
    ├── INFRASTRUCTURE_SETUP.md                   # Free-tier deployment & credentials setup guide
    └── QUIET_IVORY_DESIGN_SYSTEM.md              # Canonical 'Quiet Ivory' UI design system specification
```

### Crate Dependency Boundaries

- `yomiri-models`: Leaf crate. Depends only on `serde`, `serde_json`, `thiserror`, `chrono`, `uuid`. Never add I/O, HTTP, or SQLite dependencies here.
- `yomiri-formats`: Depends on `yomiri-models` + **100% pure-Rust, zero-C** format/archive parsers (`zip`, `tar`, `sevenz-rust`, `rar-reader`, `flate2` with `rust_backend`, `lzxd`, `cfb`, `ttf-parser`, `png`, `zune-jpeg`, `lopdf`, `quick-xml`, `ammonia`, `pulldown-cmark`, `chardetng`, `encoding_rs`). Never add C/C++ build-script dependencies (`cc`, `unrar`, `djvulibre`) so builds stay deterministic on Windows GNU (`x86_64-pc-windows-gnu`), MSVC, macOS, Linux, and Android Phase 6.
- `yomiri-storage`: Depends on `yomiri-models` + `rusqlite` (`bundled`, `backup`) + `zip`. Owns all SQLite schema migrations (`SCHEMA_VERSION = 5`), FTS5 sync updates (`books_fts`, `notes_fts`, `vocab_words_fts`, `ocr_pages_fts`), `vocab_repo`, `dicts_repo`, `obsidian` idempotent exporter, `ocr_repo`, `LocalVault` filesystem safety, 6-format annotation export/import, `.hdz` packaging, WAL-safe `VACUUM INTO` snapshots (including nested `dicts/` directories), and `sync_repo` delta change-log/watermark/tombstone tracking.
- `yomiri-sync`: Depends on `yomiri-models`, `yomiri-storage`, `yomiri-services`, `reqwest`, `hmac`/`sha2` (SigV4), `quick-xml` (WebDAV `PROPFIND`), and `tokio`. Implements Gateway B2 transfers and `RemoteObjectStore` (`WebDavStore`, `S3Store`, `LocalFolderStore`) and two-phase `DeltaSyncEngine` (Push -> Pull -> Binary E-Book Sync -> Advance Cursor -> Reindex FTS5). Never embeds vendor-specific auth SDKs.
- `yomiri-services`: Client-side HTTP adapters pointing at `yomiri-server` (unwrapping `ApiEnvelope<T>` + automatic single-flight token refresh), online book metadata lookup (Open Library + Google Books + validated cover downloader), Personal SMTP Kindle sender (`lettre`), **Native Offline OCR** (`crates/yomiri-services/src/ocr.rs`: Windows in-process WinRT `OcrEngine` via `windows = "0.62"` + cross-platform `tesseract` CLI `stdin -> TSV`), **OPDS 1.2/2.0** client (`opds.rs`), **KOReader `kosync` v1** client (`koreader.rs`), **AnkiConnect** JSON-RPC v6 client (`anki.rs`), **Argon2id App Lock** (`app_lock.rs`), and read-only **GitHub Releases** semver checker (`updater.rs`).
- `yomiri-server`: Standalone Clean Architecture server binary (`api`) and library crate. Never imported by `apps/desktop`.

---

## 4. Backend Clean Architecture (`crates/yomiri-server`)

`crates/yomiri-server` implements **Clean Architecture + Hexagonal Ports & Adapters** with 7 vertical feature slices:

```text
crates/yomiri-server/
├── src/
│   ├── bin/api.rs                  # Binary entrypoint: dotenvy, JSON tracing, graceful Ctrl+C/SIGTERM shutdown
│   ├── lib.rs                      # AppState + build_router() with CORS, Trace, CatchPanic, CorrelationId
│   ├── config/mod.rs               # Typed AppConfig with secrecy::SecretString
│   ├── domain/                     # Pure entities & camelCase DTOs (auth, books, mail, media, storage, sync, system)
│   ├── modules/                    # Vertical feature slices: auth, books, mail, media, storage, sync, system
│   │   └── <feature>/
│   │       ├── mod.rs
│   │       ├── ports.rs            # Persistence/service port traits
│   │       ├── handler/            # Thin Axum HTTP routers & extractors (calls usecase/ only)
│   │       ├── usecase/            # Pure business orchestration (unit-testable with mock ports)
│   │       └── repository/         # PostgreSQL / upstream HTTP adapters implementing ports.rs
│   └── pkg/                        # Shared infrastructure primitives
│       ├── cache/                  # CachePort + HybridCache (Moka L1 + Upstash Redis REST L2)
│       ├── constants/              # Timeouts, rate-limit caps, headers, defaults
│       ├── database/               # PostgreSQL PgPool setup + connection config
│       ├── error/                  # AppError, AppResult, ResponseCode, SuccessReason, ErrorReason, FieldViolation
│       ├── mailer/                 # MailerPort + AppMailer (Gmail SMTP lettre / Console dev adapter)
│       ├── middleware/             # correlation_id (tokio::task_local! UUIDv7) + auth_guard (Bearer JWT)
│       ├── response/               # Unified ApiResponse<T> envelope + IntoResponse for ApiResponse & AppError
│       ├── security/               # Argon2id password hashing, HS256 JWT, 6-digit OTP + SHA-256
│       └── storage/                # CoverStoragePort (Cloudinary) & ObjectStoragePort (Backblaze B2 regional SigV4 presigner)
└── tests/
    └── architecture_boundaries.rs  # Automated static layer-violation scanner + HTTP envelope contract tests
```

### Enforced Layer Boundary Rules

1. `domain/` must **NEVER** import `axum`, `tower`, `hyper`, `http::`, `sqlx`, `redis`, `reqwest`, or `crate::modules`.
2. `pkg/error/` must **NEVER** import `axum`, `sqlx`, or `redis` (`IntoResponse` lives exclusively in `pkg/response/`).
3. `modules/*/usecase/` must **NEVER** import `axum`, `tower`, `hyper`, `http::`, `sqlx`, `redis`, or `::handler`.
4. `modules/*/handler/` must **NEVER** import `sqlx`, `redis`, or `::repository` (must call `usecase/`).
5. `modules/*/repository/` must **NEVER** import `axum`, `tower`, `hyper`, `::handler`, or `::usecase`.

### Unified HTTP Envelope & Tracing Contract

Every JSON response from `yomiri-server` uses camelCase `ApiResponse<T>` and echoes `X-Correlation-ID` (sanitized inbound or newly generated `Uuid::now_v7()`):

```json
{
  "success": true,
  "code": 200,
  "status": "OK",
  "message": "Layanan yomiri aktif",
  "correlationId": "0195...",
  "data": { "...": "..." },
  "meta": null,
  "errors": null
}
```

### Rust Coding Standards

- Begin every module with a concise `//!` doc comment explaining its boundary and purpose.
- Annotate pure constructors and getters with `#[must_use]`.
- Wrap all secrets (`DATABASE_URL`, JWT secrets, SMTP password, Upstash token, Cloudinary API secret and URL, B2 secret access key) in `secrecy::SecretString`.
- Use `Uuid::now_v7()` for time-ordered primary IDs and correlation IDs.
- Never serialize `AppError::internal_source` to HTTP clients; log it server-side with `correlation_id`.

---

## 5. Book Format, Rendering & Annotation Pipeline

### 5.1 Unified `BookDocument` Contract (`crates/yomiri-formats/src/lib.rs`)

Every supported format implements `BookDocument: Send + Sync`:

- **Format Detection** (`detector.rs`): Always inspect file magic bytes first (`%PDF-`, `AT&TFORM`, `ITSF`, `0xDE9A9B89`, `{\rtf`, `Rar!`, `7z`, OLE2 CFB `D0 CF 11 E0 A1 B1 1A E1`, `BOOKMOBI`/`TEXtREAd`), then inspect container contents/extension for ZIP-container (`epub`, `cbz`, `docx`, `xps`, `oxps`, `ofd`, `pptx`, `hdz`), CFB (`doc`, `ppt`), and text formats (`txt`, `md`, `html`, `mhtml`, `fb2`).
- **Two Rendering Paths**:
  1. **Reflowable (`LayoutMode::Reflowable`)**: Supports `EPUB`, `MOBI`/`PRC`/`AZW`/`AZW3` (KF8), `DOCX`, `DOC` (Word 6/95 & 97–2007), `RTF`, `UMD` (Text/Mixed), `CHM`, `TXT`, `MD`, `HTML`/`MHTML`, `FB2`, and **PDF Reflow Mode**. Rust extracts, normalizes, and sanitizes section XHTML/HTML (`ammonia` preserving inline SVG elements/geometry & `<a href>` chapter links), rewrites relative `src`/`xlink:href`/`<image href>` paths to `<protocol_origin>/book/<book_id>/asset/<path>`, and extracts + scopes linked/inline CSS under `.hr-book-scope` (rewriting CSS `url(...)` fonts/images while keeping `@font-face`). The WebView lays out content via true horizontal CSS multi-column pagination (`single`, `double` with odd-column tail spacer & RTL support), vertical scroll (`scroll`), or `writing-mode: vertical-rl`, tracking precision structural XPath/CFI & chapter byte-weighted progress (`apps/ui/src/lib/readerEngine.ts`).
  2. **Fixed-Layout (`LayoutMode::Fixed`)**:
     - **PDF**: Streams raw binary via `/book/<book_id>/raw` (with automatic binary IPC `read_book_raw_bytes` fallback) into a shared ref-counted `PDFDocumentProxy` cache (`apps/ui/src/lib/pdfDocumentCache.ts`) for high-DPI vector canvas + aligned `TextLayer` (with Adaptive Gap-Bridging) + zoom-invariant PDF highlights (z:1 visual, z:4 note badges) + normalized Vector Ink Canvas (z:10, active on all PDFs, DPR-sharp, Stylus auto-switch, Command-Pattern Undo/Redo) + selectable `OcrTextLayerOverlay` + zero-reload **`Asli | Reflow`** toggle.
     - **Vector Fixed-Layout (`XPS`/`OXPS`, `OFD`, `PPTX`, `PPT`)**: Streams crisp page-scoped inline SVG via `/book/<book_id>/page/<index>` into `FixedDocumentViewer.tsx` with native selectable `<text>`, per-page dimensions (`get_fixed_page_meta`), `Single`/`Spread`/`Scroll` modes, and collapsible **Catatan Pembicara** speaker-notes drawer (`section_notes()`).
     - **Raster Fixed-Layout (`CBZ`/`CBR`/`CBT`/`CB7`, `DJVU`, Fixed-Layout `UMD`/`MOBI`/`KF8`)**: Streams individual PNG/JPEG/WebP pages via `/book/<book_id>/page/<index>` (`ComicViewer.tsx` / `FixedDocumentViewer.tsx`), with `DJVU` native `TXTa`/`TXTz` spans (`fixed_page_text_overlay`) and Local Offline OCR overlay (`OcrTextLayerOverlay`).

### 5.2 Custom Protocol `yomiri://`, Windows WebView2 CSP & Byte-Range Streaming Invariants (`apps/desktop/src/protocol.rs`, `session.rs`, `tauri.conf.json`)

- **Windows WebView2 Origin Mapping & CSP Rule**:
  - On Windows WebView2, Tauri v2 maps `register_uri_scheme_protocol("yomiri", ...)` to **`http://yomiri.localhost/...`** (whereas macOS/Linux use `yomiri://localhost/...`).
  - Chromium/WebView2 treats `http://yomiri.localhost` as a **cross-origin host** relative to `http://tauri.localhost` (production) and `http://127.0.0.1:1420` (dev), and `http://localhost:*` in CSP does **NOT** match `http://yomiri.localhost`.
  - `apps/desktop/tauri.conf.json` `csp` **MUST** explicitly permit `http://yomiri.localhost https://yomiri.localhost yomiri:` across `default-src`, `img-src`, `style-src`, `font-src`, `media-src`, and `connect-src`, and include `worker-src 'self' blob:` so `pdf.worker.min.mjs` and all cover/font/EPUB-asset streams never fail CSP checks.
- **CORS Preflight, `HEAD`, & HTTP 206 Partial Content Invariant (`protocol.rs`)**:
  - Every response from `handle_yomiri_protocol` **MUST** include `Access-Control-Allow-Origin: *`, `Access-Control-Allow-Methods: GET, HEAD, OPTIONS`, `Access-Control-Allow-Headers: Range, Content-Type, Accept, Origin`, `Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges`, and an explicit `Content-Length`.
  - `OPTIONS` preflight requests must immediately return `204 No Content` with those CORS headers.
  - `/book/<book_id>/raw` must advertise `Accept-Ranges: bytes`, support `HEAD`, and fulfill `Range: bytes=<start>-<end>` requests with `206 Partial Content` + `Content-Range: bytes start-end/total` using `File::seek` + bounded `Read::take` (never reading an entire multi-hundred-MB file into memory for a small chunk).
  - `read_book_raw_bytes` (`tauri::ipc::Response` zero-JSON binary IPC) must remain wired as a guaranteed fallback whenever a sandboxed Web Worker cannot reach custom-scheme `fetch`.
- **Authoritative SQLite Metadata Overlay Invariant (`session.rs`)**:
  - Because `LocalVault` stores imported book binaries as `<vault>/books/<book_uuid>.<ext>`, opening a format without embedded `/Title` metadata (such as many PDFs or plain text files) from the vault path would fall back to `<book_uuid>` as `file_stem()`.
  - `open_book_session` **MUST** overlay `book.title`, `book.author`, `book.description`, `book.publisher`, `book.language`, and `book.isbn` from the SQLite `books` record onto `OpenedBookSession.metadata` so internal vault UUIDs never leak to reader tabs or headers.
- **Active Route Namespace**:
  - `/book/<book_id>/section/<index>` — Normalized, sanitized HTML payload for reflowable chapter
  - `/book/<book_id>/asset/<relative_path>` — Streaming images, fonts, stylesheets
  - `/book/<book_id>/page/<index>?scale=<f32>` — Fixed-layout rendered page image
  - `/book/<book_id>/raw` — Byte-range (`200` / `206`) raw PDF stream
  - `/cover/<book_id>` — Local cached cover thumbnail
  - `/font/<file_name>` — Validated user-installed local font stream (`.ttf`, `.otf`, `.woff`, `.woff2`)
  - `/dict/<dict_id>/asset/<asset_key>` — Streaming local dictionary media/stylesheet asset from `.mdd` or StarDict `res/` via `DictSessionPool`

### 5.3 Highlighting, Reading Aids & Anti-Drift Invariant

When modifying reader highlights, search hits, notes, text replacement rules, semantic text coloring, or Bionic Reading in `apps/ui`:

- **Never insert synthetic characters into document `TextNode`s and never call `splitText()` or wrap user highlights or Read Aloud sentences in `<span>`.**
- All user highlights (`background`, `underline`, `strikethrough`, `wavy`), search hits, and active **Read Aloud** sentences render via the **CSS Custom Highlight API** (`CSS.highlights` + `::highlight(hr-hl-*)` / `::highlight(hr-search-hit)` / `::highlight(hr-read-aloud)`), anchored to `#yomiri-prose-root` with Triple-Selector `TextAnchor` (`cfi_range`, UTF-16 `text_position`, and W3C `TextQuoteSelector` auto-healing).
- **Mandatory Pipeline Execution Order (`apps/ui/src/lib/readingAids.ts`)**:
  1. Revert previous visual wrappers (`revertReadingAidsPipeline` + `root.normalize()`)
  2. Stage 1: Chinese `S2T`/`T2S` (text-node-only with `WeakMap` original-text restore)
  3. Stage 2: Global & Per-Book `TextRules` (original text preserved inside `font-size: 0` spans; replacement shown via CSS `::after`)
  4. Stage 3: Semantic `TextColor` (Unicode `codePointAt`, Latin-dominant >= 90% auto-disable)
  5. Stage 4: `BionicReading` (non-CJK alphabetic words only; instant unwrap revert)
  6. Stage 5: `applyChapterHighlights()` via `CSS.highlights` — **ALWAYS runs LAST** on the stabilized `TextNode`s so `replaceChild` from earlier visual stages never collapses live `Range` objects, while UTF-16 character offsets stay 100% invariant.
- Decorative note badges, Reading Ruler, RSVP Speed Reading, and Return Banner mount strictly in **out-of-flow sibling host overlays** outside `#yomiri-prose-root`.

### 5.4 Pure-Rust Format, PDF Reflow & Native Offline OCR Invariants

- **Windows WinRT MTA Pinning (`crates/yomiri-services/src/ocr.rs`)**: `windows-core` caches WinRT activation factory pointers inside process-wide `OnceLock` statics. **NEVER** pair per-call `CoInitializeEx(COINIT_MULTITHREADED)` with `CoUninitialize()` — tearing down the MTA when refcount reaches 0 invalidates cached factory pointers and triggers `0xc0000005 STATUS_ACCESS_VIOLATION` on subsequent worker threads. Always call **`CoIncrementMTAUsage()`** once inside a process-wide `OnceLock` so the MTA stays alive cleanly for the process lifetime.
- **Native Offline OCR Hygiene (`crates/yomiri-services/src/ocr.rs`)**:
  - Enforce a 20 MiB upper payload cap and validate PNG/JPEG/WebP/BMP/GIF magic bytes before passing image buffers to WinRT or `tesseract`.
  - Cap concurrent OCR executions via `tokio::sync::Semaphore::new(2)` and pass raw PNG bytes to `ocr_pdf_page_bytes` over binary `tauri::ipc::Request` (zero Base64 bloat).
  - CJK post-processing strips horizontal spaces (`' '`/`'\t'`) between CJK code points only — **never** strip `\n` line breaks.
  - Persist results in SQLite v4 (`ocr_pages` + `ocr_pages_fts`), merge OCR FTS5 matches directly into `search_open_book` (`Ctrl+F`), and remove OCR rows + FTS entries cleanly during `purge_book`.
- **PDF Reflow Zero-Reload & Shared Document Cache (`apps/ui/src/lib/pdfDocumentCache.ts`, `pdfReflowEngine.ts`)**:
  - Both `PdfCanvasViewer` (`Asli`) and `ReaderWorkspace` (`Reflow`) share a single ref-counted `PDFDocumentProxy` cache so toggling `Asli | Reflow` never reloads the PDF or drops page position.
  - `pdfReflowEngine.ts` runs a 6-stage spatial XY-cut multi-column pipeline (font histogram, top/bottom 9% running header/footer filter, rotation projection, recursive XY-cut, multi-signal paragraph/heading/list reconstruction, smart de-hyphenation + strict HTML escaping) with automatic per-page scanned-PDF detection & cached OCR fallback.
- **Pure-Rust Binary Decoder Guardrails (`crates/yomiri-formats`)**:
  - Always check encryption flags early (`MOBI` `palmdoc.encryption != 0`, `DOC` `fEncrypted`, `PPT` encrypted `Current User`) and return `YomiriError::EncryptedBook`.
  - Keep `DJVU` grayscale luminance polarity `128 + y`, `BGjp`/`FGjp` top-down without vertical flip, `Jb2Bitmap::ensure_border` row stride `(y + 1) * stride`, `DOC` `PapxInFkp` body length `2 * cb - 1`, and `UMD` UTF-16LE chapter byte slicing **before** CRLF normalization.
  - Keep `MDict` header Adler32 (`u32LE`) vs key/record block Adler32 (`u32BE`), `encrypt & 2` RIPEMD-128 decryption, `@@@LINK=` max depth 6, `StarDict` `stardict_strcmp` ASCII-only folding, and `sanitize_dictionary_html` stripping scripts/inline handlers while rewriting `entry://`/`bword://` to `data-dict-entry` and media assets to `/dict/<id>/asset/...`.
- **Phase 5 Ecosystem Security & Reliability Invariants**:
  - **OPDS SSRF & Cross-Origin Auth Guard (`crates/yomiri-services/src/opds.rs`)**: Always reject cloud metadata / link-local IPs (`169.254.0.0/16`, `fe80::/10`), reject private/loopback IPs unless the catalog explicitly enables `allow_local_network`, and **never** forward `Authorization` headers across redirect/download origin changes.
  - **App Lock (`crates/yomiri-services/src/app_lock.rs`)**: Hash PINs/passwords with **Argon2id** + 16-byte CSPRNG salt (`getrandom`), verify constant-time, and store the PHC hash exclusively in OS Keyring (`app_lock_secret_hash`).
  - **Offline Read Aloud (`apps/ui/src/lib/speechController.ts`)**: Maintain a monotonic `sessionToken`, `40ms` post-`cancel()` flush delay, anti-GC `activeUtterance` reference, and stall watchdog so WebView2 speech synthesis never double-plays or hangs silently.

---

## 6. Adding IPC Commands & Sync Event Contracts (`apps/desktop` ↔ `apps/ui`)

Every new IPC command requires synchronized updates in **all three places**:

1. **Rust handler** in `apps/desktop/src/lib.rs` (annotated with `#[tauri::command]`) AND registered inside `tauri::generate_handler![...]` (currently **126 commands** covering library, shelves, reading sessions, fixed page metadata/speaker notes, binary raw book fallback, search, notes/highlights, bookmarks, PDF ink, per-book style overrides, text rules, custom fonts, reading stats heartbeats, 6-format export/import, Quote Card binary save, `.hdz` packages, WAL-safe snapshots, full vault backup/restore, Gateway auth/OTP/devices, dual-mode cloud sync, online metadata lookup/edit, Send-to-Kindle, Native Local Offline OCR, Native OS Speech Synthesis, local dictionaries & vocabulary, OPDS catalogs, KOReader sync, Obsidian/Anki integrations, Argon2id App Lock, and GitHub Releases update checking).
   - Validate all user-supplied IDs, queries, and paths before invoking storage/format/sync engines.
   - Return `Result<T, String>` (or `Result<tauri::ipc::Response, String>` for binary streams), mapping `YomiriError` to clean user-facing error messages; never panic on untrusted book files or network failures.
2. **Capabilities** in `apps/desktop/capabilities/default.json` if the command requires additional Tauri plugin permissions.
3. **Typed TypeScript wrapper** in `apps/ui/src/lib/tauri.ts` with a safe browser-preview fallback (`isTauriRuntime()`).

### Phase 3 Client Sync Orchestrator & Wire Invariants

- **`apps/desktop/src/sync_manager.rs`**: Singleflight-guarded `SyncManager` (`tokio::sync::Mutex` + `AtomicBool`) managing startup sync, periodic background sync loop, manual `sync_now`, `test_sync_connection`, auth token refresh/persistence, and emitting `yomiri://sync-updated` and `yomiri://auth-updated` Tauri events to update Zustand live without polling.
- **Exact `serde` Wire Shapes (`crates/yomiri-models`)**:
  - `AuthUser` & `AuthSessionStatus`: `#[serde(rename_all = "camelCase")]` (`displayName`, `emailVerifiedAt`, `needsReauth`, `deviceId`, `gatewayUrl`).
  - `SyncProviderKind`: `#[serde(rename_all = "snake_case")]` -> `"none" | "yomiri_cloud" | "web_dav" | "s3_r2" | "local_folder"` (keep `"s3_r2"` for compatibility with existing S3 settings, including Backblaze B2).
  - `ConflictStrategy`: `#[serde(rename_all = "lowercase")]` -> `"lastwritewins" | "preferlocal" | "prefercloud"`.
  - `SendToKindleMode`: `#[serde(rename_all = "snake_case")]` -> `"gateway" | "personal_smtp"`.
- **Send-to-Kindle Boundary**: Enforces an explicit **50 MB** (`52_428_800` bytes) file limit and recipient `@kindle.com` / `@free.kindle.com` validation in both Rust (`yomiri-server`, `yomiri-services`, `apps/desktop`) and `SendToKindleModal.tsx`.

---

## 7. Visual Design System (**Quiet Ivory**), Bookshelf UX & Frontend State Laws (`apps/ui`)

> **Canonical Specification**: Read [`docs/QUIET_IVORY_DESIGN_SYSTEM.md`](docs/QUIET_IVORY_DESIGN_SYSTEM.md) before designing or modifying any UI component, menu, popover, drawer, modal, or reader screen.

### 7.1 Visual Craftsmanship & Anti-Synthetic UI Law (Mandatory)

1. **Zero Blue/Indigo UI Chrome**:
   - Workspace themes (`obsidian_dark`, `paper_light`, `warm_sepia`) **MUST NEVER** use saturated blue, indigo, or neon accent hues (`#5c78e2`, `#74ade8`, `bg-blue-*`, `text-blue-*`, `border-blue-*`, `ring-blue-*`, glowing blue borders, blue-tinted slates, or browser-default blue range inputs) anywhere in application chrome, buttons, active tabs, sidebars, Cloud forms, modals, or sliders.
   - All themes use **true neutral carbon/charcoal and warm editorial paper monochrome** so book covers and book typography remain the sole chromatic focal points, allowing comfortable multi-hour reading sessions without eye fatigue:
     - `obsidian_dark`: True neutral carbon (`--hr-bg: #18181a`, `--hr-surface: #202023`, `--hr-elevated: #28282c`, `--hr-tab-bar: #141416`, `--hr-border: #2e2e33`, `--hr-text: #ececef`, `--hr-text-muted: #9a9aa2`, `--hr-accent: #e4e4e7`, `--hr-accent-fg: #141416`, `--hr-selected: rgba(255, 255, 255, 0.08)`).
     - `paper_light`: Warm editorial paper (`--hr-bg: #f6f6f4`, `--hr-surface: #eeeeea`, `--hr-elevated: #ffffff`, `--hr-tab-bar: #eaeae5`, `--hr-border: #e1e1db`, `--hr-text: #1c1c1e`, `--hr-text-muted: #68686f`, `--hr-accent: #2c2c30`, `--hr-accent-fg: #ffffff`, `--hr-selected: rgba(0, 0, 0, 0.065)`).
     - `warm_sepia`: Archival book paper (`--hr-bg: #f3ede2`, `--hr-surface: #eae2d3`, `--hr-elevated: #faf6ee`, `--hr-tab-bar: #e4dbc9`, `--hr-border: #d8cebc`, `--hr-text: #2c241d`, `--hr-text-muted: #6e6052`, `--hr-accent: #4a3b2c`, `--hr-accent-fg: #faf6ee`, `--hr-selected: rgba(74, 59, 44, 0.09)`).
2. **Cover-First Bookshelf Architecture**:
   - Never wrap book items in boxy bordered cards with duplicate metadata or rows of tiny clutter icons.
   - In **Cover Grid** mode (default), the physical book cover (`aspect-[2/3.05]`, crisp `rounded-[4px]`, subtle left book-spine crease + soft realistic elevation shadow, gentle hover lift) sits directly on the `--hr-bg` canvas.
   - Beneath the cover: clean 1–2 line title + a quiet meta row (`4.3%` / `Baru` / `Selesai` on the left and a single **`•••` context menu trigger** on the right, exposing `Edit Metadata & Sampul`, `Kirim ke Kindle`, shelves, `.hdz`, and trash actions).
   - Books without an embedded cover image must render an editorial typographic book cover (`EmptyCover`) — never overlapping badges or wireframe boxes — and PDF books without covers must automatically extract and persist a crisp Page 1 JPEG cover thumbnail in the background.
3. **Human-Centric Chrome (No Developer Debug Jargon)**:
   - Never expose internal implementation strings (`Local SQLite FTS5`, `Vault: C:\Users\...`, `Tabs: 0`, `(SQLite FTS5)`, `WAL-Safe`) in the main header, search bar, Cloud Sync UI, modals, or bookshelf footer. Keep diagnostic paths exclusively inside Settings.
   - Top bar uses a clean unified layout: sidebar toggle + brand wordmark + pill search bar on the left, subtle open-book pills in the middle, and header sync indicator + sort/theme/settings + monochrome pill **Impor** button on the right.
   - Left navigation rail uses generous spacing, rounded-right pill active indicators, collapsible `Rak Buku` section, `Cloud & Sinkronisasi`, and bottom-anchored `Statistik Baca`.
   - Bottom bookshelf bar provides a `Statistik Baca` shortcut on the left, and a **Cover Size Zoom Slider** (`120px`–`220px`), `Total X buku`, status filter (`Semua` / `Belum Dibaca` / `Sedang Dibaca` / `Selesai`), and 3 view-mode toggles (**Cover Grid**, **Detailed Card**, **Compact List**) on the right.
4. **Typography Restraint & Quiet Ivory Components**:
   - Restrict `.font-mono-hr` strictly to CSS code `<textarea>` inputs (`custom_app_css`, `custom_book_css`, per-book CSS); use `tabular-nums` for numerical readouts (latencies, counters, timestamps, progress percentages).
   - Cloud workspace (`CloudSyncWorkspace.tsx`) and modals (`BookMetadataModal.tsx`, `SendToKindleModal.tsx`) must strictly compose `.hr-card`, `.hr-card-inset`, `.hr-segment`, `.hr-input`, `.hr-btn`, `.hr-btn-primary`, and `--hr-*` semantic tokens.
5. **Single-Active TOC Invariant**:
   - `TocTree` must highlight **at most one** active `TocNode.id` at any time. For single-spine EPUBs where multiple chapters share `section_index` with `#fragment` anchors, resolve the active node from the last navigated TOC anchor and live viewport heading/anchor position rather than comparing `node.section_index === activeSection` blindly.

### 7.2 State & Performance Conventions

- **Design Tokens (`apps/ui/src/styles/yomiri-theme.css`)**:
  - Always reference `var(--hr-bg)`, `var(--hr-surface)`, `var(--hr-elevated)`, `var(--hr-border)`, `var(--hr-text)`, `var(--hr-text-muted)`, `var(--hr-accent)`, `var(--hr-accent-fg)`, etc. Never hardcode hex colors inside components except for user-customizable highlight/ink/quote-card/paper palettes.
- **Zustand Store (`apps/ui/src/store/useYomiriStore.ts`)**:
  - Use granular field selectors in components (e.g., `const books = useYomiriStore((s) => s.books);`) to avoid unnecessary re-renders during reading/scrolling.
  - Keep non-UI business logic (parsing, hashing, encryption, SQL queries, stats aggregation, export serialization, `.hdz` packaging, delta sync, full-book search) in Rust, not in Zustand actions.
- **TypeScript Strictness**:
  - `strict: true`, `noUnusedLocals: true`, `noUnusedParameters: true`. Avoid `any`; define explicit interfaces mirroring Rust Serde models in `yomiri-models`.
- **Event Throttling & Persistence Safety**:
  - High-frequency reader DOM events (`scroll`, `wheel`, `mousemove`, `resize`, `selectionchange`) must be throttled/debounced and guarded with refs so progress saves and viewport measurements do not trigger redundant React renders or SQLite writes.
  - Debounced writers (progress, PDF ink, reading heartbeats) must flush pending dirty state cleanly on unmount or page/tab switch.

---

## 8. Database, Manual Auth & Free-Tier Cloud Boundaries

| Layer                     | Implementation                                                                                                                   | Location                                                                                                            |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **Local DB**              | Single SQLite file (`yomiri.db`, WAL mode, schema v4) + FTS5 (`books_fts`, `notes_fts`, `ocr_pages_fts`) + `sync_state`          | `crates/yomiri-storage/src/migrations.rs`                                                                           |
| **Cloud DB**              | Standard PostgreSQL schema (`users`, `auth_sessions`, `auth_otps`, `user_devices`, library, annotations, styles, rules, stats)   | `database/migrations/001_initial_schema.sql`, `002_phase2_annotations_and_styles.sql`, `003_phase3_sync_parity.sql` |
| **Authentication**        | Manual Argon2id password hashing + HS256 JWT + 6-digit email OTP + singleflight refresh                                          | `crates/yomiri-server/src/pkg/security/` & `src/modules/auth/`                                                      |
| **Email & Kindle**        | Gmail SMTP via `lettre` (`MailerPort` + `ConsoleMailer` dev adapter) in Gateway + Personal SMTP in `yomiri-services` (50 MB cap) | `crates/yomiri-server/src/modules/mail/` & `crates/yomiri-services/src/lib.rs`                                      |
| **Cache & Rate Limit**    | Two-tier `HybridCache` (`moka` L1 + Upstash Redis REST L2)                                                                       | `crates/yomiri-server/src/pkg/cache/`                                                                               |
| **Cover / Media Storage** | Cloudinary (SHA-256 deterministic signed uploads & constant-time verify)                                                         | `crates/yomiri-server/src/pkg/storage/cloudinary.rs` & `src/modules/media/`                                         |
| **Book Binary & Delta**   | Local Vault (default) + Dual-Mode Sync: Gateway + Backblaze B2 (SigV4 presigned), BYO WebDAV, BYO S3/B2, Local Folder Mirror    | `crates/yomiri-sync/src/lib.rs` & `crates/yomiri-server/src/modules/{storage,sync}/`                                |

### Sync Schema Invariant

Every synced entity table (SQLite and PostgreSQL) must carry:

- `id` (UUID string)
- `updated_at` (RFC 3339 / `TIMESTAMPTZ` UTC)
- `deleted_at` (nullable tombstone for soft-delete delta propagation)

When altering any synced column in `crates/yomiri-storage/src/migrations.rs`, update `database/migrations/`, `crates/yomiri-models`, `crates/yomiri-server/src/domain/sync.rs`, and `crates/yomiri-storage/src/sync_repo.rs` in the same change.

---

## 9. Logging, Privacy & Security Hygiene

- Never log passwords, JWTs, refresh tokens, SMTP app passwords, API keys, WebDAV/S3 credentials, or full user filesystem paths at `info` level.
- Sanitize all HTML & CSS extracted from untrusted EPUB/HTML/MHTML/CHM/FB2 books and Markdown/HTML notes before rendering inside reader views (`ammonia` + `.hr-book-scope` CSS scoping, strip `<script>`/`@import`/`expression(`).
- Validate every ZIP archive entry (`.hdz`, full vault backups, snapshots) against path traversal (`..`, leading `/`/`\`) and magic headers (`SQLite format 3\0`) before mutating local state.
- Reject external metadata cover URLs unless `https://` and non-private-network; cap cover downloads (5 MB) and validate magic image bytes before writing into `LocalVault`.
- Verify SHA-256 checksums (`script_sha256`) before executing any user-installed plugin inside an isolated sandbox.
