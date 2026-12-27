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

Snapshots and full ZIP exports stream data through temporary files. Restore prepares the database and files before replacement and attempts rollback on I/O failure. The file system and SQLite do not share a crash-atomic transaction. See the [validation checklist](PHASE_4.md) before release.

[Reader and backup guide](OFFLINE_GUIDE.md) · [Permissions](../PRIVACY.md) · [CI](CI_CD.md)
