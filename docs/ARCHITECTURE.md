# Yomiri architecture

React and Zustand call typed Tauri commands. The desktop host also serves Android. Rust owns storage, document access and network integrations.

| Component | Role |
| --- | --- |
| yomiri-models | Portable records, legacy deserialization and IPC shapes |
| yomiri-xml and yomiri-formats | XML and document parsing, sanitization and layout data |
| yomiri-storage | SQLite WAL, FTS5, local vault, snapshot ZIP, full backup and HDZ |
| yomiri-services | OCR, speech, App Lock and external adapters |
| yomiri-sync | Personal folder, WebDAV and S3 object stores with delta merge |
| apps/desktop | Session grants, validated IPC, file dialogs, keyring, protocol and manual sync |
| apps/ui | Library, reader, storage, catalog directory and privacy controls |

Network grants live only in a process-local watch channel. Catalog, metadata, cover, web and update commands start enabled. Private transfers require a session grant. Restore clears all grants. Only visible and nearby catalog or metadata results request previews through the host. Commands wrap asynchronous work in Permissions::run. Revocation interrupts pending futures. The internal document and IPC origins remain allowed by CSP. External URLs are handled by native adapters. Imported documents must never become a permission source.

The stable serialized identifiers web_dav, s3_r2 and local_folder remain supported. Legacy yomiri_cloud is read as none. The previous application and server are recoverable from tag v0.1.1. The active workspace has no server, database provisioning or image publication job.

Catalog metadata comes from OPDS feeds and an Indonesian Wikisource adapter. Permission checks occur in the host. The UI groups results per selected provider. Each book download sends byte counts through its own IPC channel. History stays in the library database and is excluded from personal sync.

### Reading history in SQLite v7

- The current position in `reading_progress` points to a pass in `book_reading_cycles`. A transaction advances the furthest percentage and saves the latest anchor independently. An explicit finish preserves that anchor. Resetting creates a tombstone and the next save starts another pass.
- `reading_session_events` stores cumulative millisecond counters per interval UUID. A retry updates that row only when counters have not decreased. Distinct intervals from different devices add together. The `reading_daily` view combines reading time with the v6 daily ledger without manufacturing historical sessions. The local day changes at midnight.
- Full ZIPs and snapshots retain the entire database. HDZ and personal library sync carry cycles and intervals. The 512 local checkpoints in `reading_progress_history` and 20 automatic return points in `resume_history` serve separate purposes. Neither list participates in manual sync.

Snapshots and full ZIP exports stream data through temporary files. Restore prepares the database and files before replacement and attempts rollback on I/O failure. The file system and SQLite do not share a crash-atomic transaction. See the [validation checklist](PHASE_4.md) before release.

[Reader and backup guide](OFFLINE_GUIDE.md) · [Permissions](../PRIVACY.md) · [CI](CI_CD.md)

### Statistics and local plans in SQLite v8

- Period statistics use an inclusive local date range of up to 1,095 days and one optional book ID. The comparison period ends the day before the selected range and has the same length. Active days, per-format totals, the calendar and rankings share the same reading ledger. Completed books count distinct book IDs across passes. The in-progress count uses the current status of books read during the period.
- Reading dates come from the recording device. The current device converts timestamps for annotations, completion events and session start hours to local time. Daily totals from older versions have no session start time.
- The latest row of reading_goal_history controls weekly minutes, reading days, monthly and annual completions, and the optional challenge. The daily preference remains in user settings. One transaction updates both. A book deadline belongs to the local book ID and is removed on permanent deletion. Snapshot and full ZIP restores include local plans.
- The journey query returns up to 30 activity entries at a time, omitting private note text. Recent pace requires at least three forward reading intervals of 30 seconds or more. A projected finish date also requires three active days in the past 28 days. Predictions never change progress or mark a book finished.
- Focus uses the existing foreground reading clock. Tab switches retain a timer in memory. Ending a timer does not create a second activity record.

### Recap cards and loading

- The library ranks saved positions from the existing progress index. The show_continue_reading preference defaults to true for older libraries. No additional background job or history table is required.
- Recaps request the existing inclusive calendar range on demand. The card studio receives a snapshot of the chosen totals and optional featured book. The same SVG renderer and PNG, sharing and archive paths serve quote and recap cards. A single image is validated before opening the picker and staged in the destination directory. Android document providers receive a copy from a temporary file in the validated vault cache.
- Secondary workspaces, the PDF viewer and the two script conversion directions load separately. Conversion tables ship locally and are prepared before the synchronous reading aids and highlight pipeline runs.

## Saving and recovery in 0.6.0

- `StartupAccessGate` checks App Lock before mounting the library. The library owns the mounted session and registers `useLibraryLifecycle` for blur, backgrounding and Windows close.
- `useReadingProgress` measures the primary viewport and preserves the last settled text anchor. It sends a snapshot callback to the per-book queue in `readingProgress.ts`. Keep capture synchronous on teardown and leave temporary jumps out of the queue.
- `useYomiriStore` registers writers with `coordinateSaves`. Each writer defines its strict save, optional pending check and optional background flush. Background saves never prompt. Close, update and restore share the strict barrier. A late edit or failed writer blocks replacement.
- `restoreLibrary` checks the UI state. `librarySession` provides exclusive replacement, holds off window close and keeps the old view sealed after success. Only the typed Tauri wrapper issues the replacement command.
- `apps/desktop/src/archives.rs` owns the HDZ, full backup and snapshot handlers. The Rust host holds the sync guard, checks open sessions and revokes session grants before replacement. SQLite transactions and file recovery remain in `yomiri-storage`. A temporary Android HDZ preview is retained until successful import, the next preview or session disposal. A desktop source remains user-owned.
- Regression checks live in `librarySaves.test.mjs`, `librarySession.test.mjs`, `readingProgress.test.mjs` and `resources.browser.mjs`. Run the host and storage tests separately to cover command wiring and real SQLite recovery.

## Reading and references in 0.6.0

The primary reader owns progress, listening, highlights and reading sessions. The reference panel uses a read-only session request and a separate navigation stack. The host reuses the bounded document interfaces and never touches book recency for a preview. Closing a reference releases its PDF lease. An explicit pin creates an ordinary bookmark. The original book remains active until a reader explicitly opens the referenced location.

Schema 10 adds an optional digital text index with FTS5 triggers and one optional local word vector model. OCR and annotations remain authoritative in their existing tables. Protected requests limit extraction to earlier sections and the submitted prefix from the visible section. The assistant returns source passages. No external inference endpoint is used.
