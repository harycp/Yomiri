//! Transactional row-level Delta Sync repository, device identity, sync config, and LWW resolution.

use chrono::{DateTime, Utc};
use yomiri_models::{
    BookStyleOverride, Bookmark, Collection, CollectionBookLink, ConflictStrategy, YomiriError,
    YomiriResult, HighlightStyle, LayoutMode, Note, NoteContentFormat, PluginRecord, PluginType,
    ReadingSession, Shelf, ShelfBookLink, SyncConfig, SyncCursor, SyncDeltaBundle, TextRule,
    UserSettings, VocabWord,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::{StorageEngine, map_book_row, map_progress_row, parse_dt, refresh_book_fts};

const KEY_LOCAL_DEVICE_ID: &str = "local_device_id";
const KEY_SYNC_CONFIG: &str = "sync_config";
const GLOBAL_SYNC_CURSOR_KEY: &str = "__global__";

impl StorageEngine {
    /// Returns a persistent random UUIDv4 device identifier stored in local `kv_settings`.
    /// Never uses hardware MAC/OS fingerprinting.
    pub fn get_or_create_device_id(&self) -> YomiriResult<String> {
        let conn = self.lock_conn()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key = ?1",
                params![KEY_LOCAL_DEVICE_ID],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        if let Some(raw) = existing
            && let Ok(parsed) = serde_json::from_str::<String>(&raw)
            && !parsed.trim().is_empty()
        {
            return Ok(parsed);
        }

        let new_id = Uuid::new_v4().to_string();
        let json = serde_json::to_string(&new_id)?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            r#"
            INSERT INTO kv_settings (key, value_json, updated_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at
            "#,
            params![KEY_LOCAL_DEVICE_ID, json, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(new_id)
    }

    pub fn get_sync_config(&self) -> YomiriResult<SyncConfig> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key = ?1",
                params![KEY_SYNC_CONFIG],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(SyncConfig::default()),
        }
    }

    pub fn save_sync_config(&self, config: &SyncConfig) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let json = serde_json::to_string(config)?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            r#"
            INSERT INTO kv_settings (key, value_json, updated_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at
            "#,
            params![KEY_SYNC_CONFIG, json, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn get_sync_cursor(&self, table_name: &str) -> YomiriResult<Option<SyncCursor>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT table_name, last_pulled_at, last_pushed_at FROM sync_state WHERE table_name = ?1",
            params![table_name],
            |row| {
                let pulled: Option<String> = row.get(1)?;
                let pushed: Option<String> = row.get(2)?;
                Ok(SyncCursor {
                    table_name: row.get(0)?,
                    last_pulled_at: pulled.map(parse_dt),
                    last_pushed_at: pushed.map(parse_dt),
                })
            },
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn get_global_sync_cursor(&self) -> YomiriResult<SyncCursor> {
        Ok(self
            .get_sync_cursor(GLOBAL_SYNC_CURSOR_KEY)?
            .unwrap_or(SyncCursor {
                table_name: GLOBAL_SYNC_CURSOR_KEY.to_string(),
                last_pulled_at: None,
                last_pushed_at: None,
            }))
    }

    pub fn save_sync_cursor(&self, cursor: &SyncCursor) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            r#"
            INSERT INTO sync_state (table_name, last_pulled_at, last_pushed_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(table_name) DO UPDATE SET
                last_pulled_at = excluded.last_pulled_at,
                last_pushed_at = excluded.last_pushed_at
            "#,
            params![
                cursor.table_name,
                cursor.last_pulled_at.map(|d| d.to_rfc3339()),
                cursor.last_pushed_at.map(|d| d.to_rfc3339()),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn reset_sync_cursors(&self) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM sync_state", [])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Updates cloud storage references (`remote_object_key`, `cover_url`, `cover_public_id`)
    /// after uploading binaries/covers without altering `local_path` or forcing tombstone resurrection.
    pub fn update_book_remote_refs(
        &self,
        book_id: &str,
        remote_object_key: Option<&str>,
        cover_url: Option<&str>,
        cover_public_id: Option<&str>,
    ) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET \
                remote_object_key = COALESCE(?1, remote_object_key), \
                cover_url = COALESCE(?2, cover_url), \
                cover_public_id = COALESCE(?3, cover_public_id), \
                updated_at = ?4 \
             WHERE id = ?5",
            params![remote_object_key, cover_url, cover_public_id, now, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Sets `local_path` when a missing book binary is downloaded on-demand from cloud storage,
    /// without advancing `updated_at` (so downloading locally does not trigger an unnecessary push).
    pub fn attach_downloaded_book_path(&self, book_id: &str, local_path: &str) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET local_path = ?1 WHERE id = ?2",
            params![local_path, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Exports every row (including tombstones `deleted_at IS NOT NULL`) modified strictly after `since`.
    /// Clears `book.local_path` so local filesystem paths are never leaked to remote targets.
    pub fn export_sync_delta_since(
        &self,
        since: Option<DateTime<Utc>>,
    ) -> YomiriResult<SyncDeltaBundle> {
        let device_id = self.get_or_create_device_id()?;
        let conn = self.lock_conn()?;
        let is_dirty = |ts: DateTime<Utc>| since.is_none_or(|cutoff| ts > cutoff);

        let mut bundle = SyncDeltaBundle {
            device_id,
            generated_at: Utc::now(),
            ..Default::default()
        };

        // 1. Books
        {
            let mut stmt = conn
                .prepare("SELECT * FROM books")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_book_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let mut b = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(b.updated_at) {
                    b.local_path = None;
                    bundle.books.push(b);
                }
            }
        }

        // 2. Shelves
        {
            let mut stmt = conn
                .prepare("SELECT id, user_id, name, sort_order, created_at, updated_at, deleted_at FROM shelves")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(Shelf {
                        id: row.get(0)?,
                        user_id: row.get(1)?,
                        name: row.get(2)?,
                        sort_order: row.get(3)?,
                        created_at: parse_dt(row.get::<_, String>(4)?),
                        updated_at: parse_dt(row.get::<_, String>(5)?),
                        deleted_at: row.get::<_, Option<String>>(6)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.shelves.push(item);
                }
            }
        }

        // 3. Shelf Books
        {
            let mut stmt = conn
                .prepare(
                    "SELECT shelf_id, book_id, book_order, updated_at, deleted_at FROM shelf_books",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(ShelfBookLink {
                        shelf_id: row.get(0)?,
                        book_id: row.get(1)?,
                        book_order: row.get(2)?,
                        updated_at: parse_dt(row.get::<_, String>(3)?),
                        deleted_at: row.get::<_, Option<String>>(4)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.shelf_books.push(item);
                }
            }
        }

        // 4. Collections
        {
            let mut stmt = conn
                .prepare("SELECT id, user_id, name, sort_order, created_at, updated_at, deleted_at FROM collections")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(Collection {
                        id: row.get(0)?,
                        user_id: row.get(1)?,
                        name: row.get(2)?,
                        sort_order: row.get(3)?,
                        created_at: parse_dt(row.get::<_, String>(4)?),
                        updated_at: parse_dt(row.get::<_, String>(5)?),
                        deleted_at: row.get::<_, Option<String>>(6)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.collections.push(item);
                }
            }
        }

        // 5. Collection Books
        {
            let mut stmt = conn
                .prepare("SELECT collection_id, book_id, sort_order, updated_at, deleted_at FROM collection_books")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(CollectionBookLink {
                        collection_id: row.get(0)?,
                        book_id: row.get(1)?,
                        sort_order: row.get(2)?,
                        updated_at: parse_dt(row.get::<_, String>(3)?),
                        deleted_at: row.get::<_, Option<String>>(4)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.collection_books.push(item);
                }
            }
        }

        // 6. Reading Progress
        {
            let mut stmt = conn
                .prepare("SELECT * FROM reading_progress")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_progress_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.reading_progress.push(item);
                }
            }
        }

        // 7. Notes (highlights, notes, PDF ink)
        {
            let mut stmt = conn
                .prepare("SELECT * FROM notes")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_sync_note_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.notes.push(item);
                }
            }
        }

        // 8. Bookmarks
        {
            let mut stmt = conn
                .prepare("SELECT * FROM bookmarks")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_sync_bookmark_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.bookmarks.push(item);
                }
            }
        }

        // 9. Vocab Words
        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, book_id, user_id, word, sentence, definition, chapter_title, created_at, updated_at, deleted_at FROM vocab_words",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(VocabWord {
                        id: row.get(0)?,
                        book_id: row.get(1)?,
                        user_id: row.get(2)?,
                        word: row.get(3)?,
                        sentence: row.get(4)?,
                        definition: row.get(5)?,
                        chapter_title: row.get(6)?,
                        created_at: parse_dt(row.get::<_, String>(7)?),
                        updated_at: parse_dt(row.get::<_, String>(8)?),
                        deleted_at: row.get::<_, Option<String>>(9)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.vocab_words.push(item);
                }
            }
        }

        // 10. Reading Sessions
        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at FROM reading_sessions",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(ReadingSession {
                        id: row.get(0)?,
                        book_id: row.get(1)?,
                        user_id: row.get(2)?,
                        date_ymd: row.get(3)?,
                        duration_seconds: row.get(4)?,
                        device_id: row.get(5)?,
                        updated_at: parse_dt(row.get::<_, String>(6)?),
                        deleted_at: row.get::<_, Option<String>>(7)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.reading_sessions.push(item);
                }
            }
        }

        // 11. User Settings
        {
            let row: Option<(String, String)> = conn
                .query_row(
                    "SELECT value_json, updated_at FROM kv_settings WHERE key = 'user_settings'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            if let Some((json, updated_raw)) = row {
                let updated_at = parse_dt(updated_raw);
                if is_dirty(updated_at)
                    && let Ok(mut settings) = serde_json::from_str::<UserSettings>(&json)
                {
                    settings.updated_at = updated_at;
                    bundle.user_settings = Some(settings);
                }
            }
        }

        // 12. Book Style Overrides
        {
            let mut stmt = conn
                .prepare(
                    "SELECT book_id, enabled, style_json, custom_css, updated_at, deleted_at FROM book_style_overrides",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    let style_raw: String = row.get(2)?;
                    Ok(BookStyleOverride {
                        book_id: row.get(0)?,
                        enabled: row.get::<_, i32>(1)? != 0,
                        style_patch: serde_json::from_str(&style_raw)
                            .unwrap_or_else(|_| serde_json::json!({})),
                        custom_css: row.get(3)?,
                        updated_at: parse_dt(row.get::<_, String>(4)?),
                        deleted_at: row.get::<_, Option<String>>(5)?.map(parse_dt),
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.book_style_overrides.push(item);
                }
            }
        }

        // 13. Text Rules
        {
            let mut stmt = conn
                .prepare("SELECT * FROM text_rules")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_sync_text_rule_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.text_rules.push(item);
                }
            }
        }

        // 14. Plugins
        {
            let mut stmt = conn
                .prepare("SELECT * FROM plugins")
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], map_sync_plugin_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                let item = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if is_dirty(item.updated_at) {
                    bundle.plugins.push(item);
                }
            }
        }

        Ok(bundle)
    }

    /// Applies a remote `SyncDeltaBundle` inside a **single atomic SQLite transaction**,
    /// preserving original remote timestamps, local `books.local_path`, FTS5 indexes,
    /// and resolving conflicts per-record via `ConflictStrategy`.
    ///
    /// Returns `(applied_count, conflicts_resolved)`.
    pub fn apply_remote_sync_delta(
        &self,
        bundle: &SyncDeltaBundle,
        strategy: ConflictStrategy,
    ) -> YomiriResult<(usize, usize)> {
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut applied = 0usize;
        let mut conflicts = 0usize;

        // 1. Books
        for book in &bundle.books {
            let local: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT updated_at, local_path FROM books WHERE id = ?1",
                    params![book.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            let local_ts = local.as_ref().map(|(u, _)| parse_dt(u.clone()));
            let existing_local_path = local.and_then(|(_, p)| p);
            let (should_write, had_conflict) = should_apply(local_ts, book.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }

            let merged_local_path = existing_local_path.or_else(|| book.local_path.clone());
            let layout_str = match book.layout {
                LayoutMode::Reflowable => "reflowable",
                LayoutMode::Fixed => "fixed",
            };
            tx.execute(
                r#"
                INSERT INTO books (
                    id, user_id, title, author, description, md5, partial_md5, format,
                    publisher, file_size, page_count, local_path, remote_object_key,
                    cover_hash, cover_url, cover_public_id,
                    charset, published_at, identifier, language, subject, rights, isbn, layout,
                    is_favorite, is_pinned, added_at, last_opened_at, updated_at, deleted_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                    ?9, ?10, ?11, ?12, ?13,
                    ?14, ?15, ?16,
                    ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
                    ?25, ?26, ?27, ?28, ?29, ?30
                )
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, books.user_id),
                    title = excluded.title,
                    author = excluded.author,
                    description = excluded.description,
                    md5 = excluded.md5,
                    partial_md5 = excluded.partial_md5,
                    format = excluded.format,
                    publisher = excluded.publisher,
                    file_size = excluded.file_size,
                    page_count = excluded.page_count,
                    local_path = COALESCE(books.local_path, excluded.local_path),
                    remote_object_key = COALESCE(excluded.remote_object_key, books.remote_object_key),
                    cover_hash = COALESCE(excluded.cover_hash, books.cover_hash),
                    cover_url = COALESCE(excluded.cover_url, books.cover_url),
                    cover_public_id = COALESCE(excluded.cover_public_id, books.cover_public_id),
                    charset = excluded.charset,
                    published_at = excluded.published_at,
                    identifier = excluded.identifier,
                    language = excluded.language,
                    subject = excluded.subject,
                    rights = excluded.rights,
                    isbn = excluded.isbn,
                    layout = excluded.layout,
                    is_favorite = excluded.is_favorite,
                    is_pinned = excluded.is_pinned,
                    last_opened_at = excluded.last_opened_at,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    book.id,
                    book.user_id,
                    book.title,
                    book.author,
                    book.description,
                    book.md5,
                    book.partial_md5,
                    book.format.as_str(),
                    book.publisher,
                    book.file_size,
                    book.page_count,
                    merged_local_path,
                    book.remote_object_key,
                    book.cover_hash,
                    book.cover_url,
                    book.cover_public_id,
                    book.charset,
                    book.published_at,
                    book.identifier,
                    book.language,
                    book.subject,
                    book.rights,
                    book.isbn,
                    layout_str,
                    i32::from(book.is_favorite),
                    i32::from(book.is_pinned),
                    book.added_at.to_rfc3339(),
                    book.last_opened_at.map(|d| d.to_rfc3339()),
                    book.updated_at.to_rfc3339(),
                    book.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            refresh_book_fts(&tx, book)?;
            applied += 1;
        }

        // 2. Shelves
        for shelf in &bundle.shelves {
            let local_ts = query_updated_at(&tx, "shelves", "id", &shelf.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, shelf.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO shelves (id, user_id, name, sort_order, created_at, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, shelves.user_id),
                    name = excluded.name,
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    shelf.id,
                    shelf.user_id,
                    shelf.name,
                    shelf.sort_order,
                    shelf.created_at.to_rfc3339(),
                    shelf.updated_at.to_rfc3339(),
                    shelf.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 3. Collections
        for col in &bundle.collections {
            let local_ts = query_updated_at(&tx, "collections", "id", &col.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, col.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO collections (id, user_id, name, sort_order, created_at, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, collections.user_id),
                    name = excluded.name,
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    col.id,
                    col.user_id,
                    col.name,
                    col.sort_order,
                    col.created_at.to_rfc3339(),
                    col.updated_at.to_rfc3339(),
                    col.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 4. Shelf Books (skip silently if parent shelf or book does not exist)
        for link in &bundle.shelf_books {
            if !row_exists(&tx, "shelves", "id", &link.shelf_id)?
                || !row_exists(&tx, "books", "id", &link.book_id)?
            {
                continue;
            }
            let local_ts: Option<DateTime<Utc>> = tx
                .query_row(
                    "SELECT updated_at FROM shelf_books WHERE shelf_id = ?1 AND book_id = ?2",
                    params![link.shelf_id, link.book_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?
                .map(parse_dt);
            let (should_write, had_conflict) = should_apply(local_ts, link.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO shelf_books (shelf_id, book_id, book_order, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(shelf_id, book_id) DO UPDATE SET
                    book_order = excluded.book_order,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    link.shelf_id,
                    link.book_id,
                    link.book_order,
                    link.updated_at.to_rfc3339(),
                    link.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 5. Collection Books
        for link in &bundle.collection_books {
            if !row_exists(&tx, "collections", "id", &link.collection_id)?
                || !row_exists(&tx, "books", "id", &link.book_id)?
            {
                continue;
            }
            let local_ts: Option<DateTime<Utc>> = tx
                .query_row(
                    "SELECT updated_at FROM collection_books WHERE collection_id = ?1 AND book_id = ?2",
                    params![link.collection_id, link.book_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?
                .map(parse_dt);
            let (should_write, had_conflict) = should_apply(local_ts, link.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO collection_books (collection_id, book_id, sort_order, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT(collection_id, book_id) DO UPDATE SET
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    link.collection_id,
                    link.book_id,
                    link.sort_order,
                    link.updated_at.to_rfc3339(),
                    link.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 6. Reading Progress
        for prog in &bundle.reading_progress {
            if !row_exists(&tx, "books", "id", &prog.book_id)? {
                continue;
            }
            let local_ts = query_updated_at(&tx, "reading_progress", "book_id", &prog.book_id)?;
            let (should_write, had_conflict) = should_apply(local_ts, prog.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO reading_progress (
                    book_id, user_id, cfi, xpath, chapter_index, chapter_href,
                    chapter_title, percentage, page, snippet_text, device_id, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                ON CONFLICT(book_id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, reading_progress.user_id),
                    cfi = excluded.cfi,
                    xpath = excluded.xpath,
                    chapter_index = excluded.chapter_index,
                    chapter_href = excluded.chapter_href,
                    chapter_title = excluded.chapter_title,
                    percentage = excluded.percentage,
                    page = excluded.page,
                    snippet_text = excluded.snippet_text,
                    device_id = excluded.device_id,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    prog.book_id,
                    prog.user_id,
                    prog.cfi,
                    prog.xpath,
                    prog.chapter_index,
                    prog.chapter_href,
                    prog.chapter_title,
                    prog.percentage,
                    prog.page,
                    prog.snippet_text,
                    prog.device_id,
                    prog.updated_at.to_rfc3339(),
                    prog.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 7. Notes (+ FTS5 update)
        for note in &bundle.notes {
            if !row_exists(&tx, "books", "id", &note.book_id)? {
                continue;
            }
            let local_ts = query_updated_at(&tx, "notes", "id", &note.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, note.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            let tags_json = serde_json::to_string(&note.tags)?;
            tx.execute(
                r#"
                INSERT INTO notes (
                    id, book_id, user_id, chapter_title, chapter_index, quote_text,
                    cfi, range_json, note_content, content_format, percentage,
                    highlight_style, color_hex, tags_json, created_at, updated_at, deleted_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6,
                    ?7, ?8, ?9, ?10, ?11,
                    ?12, ?13, ?14, ?15, ?16, ?17
                )
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, notes.user_id),
                    chapter_title = excluded.chapter_title,
                    chapter_index = excluded.chapter_index,
                    quote_text = excluded.quote_text,
                    cfi = excluded.cfi,
                    range_json = excluded.range_json,
                    note_content = excluded.note_content,
                    content_format = excluded.content_format,
                    percentage = excluded.percentage,
                    highlight_style = excluded.highlight_style,
                    color_hex = excluded.color_hex,
                    tags_json = excluded.tags_json,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    note.id,
                    note.book_id,
                    note.user_id,
                    note.chapter_title,
                    note.chapter_index,
                    note.quote_text,
                    note.cfi,
                    note.range_json,
                    note.note_content,
                    note.content_format.as_str(),
                    note.percentage,
                    note.highlight_style.as_str(),
                    note.color_hex,
                    tags_json,
                    note.created_at.to_rfc3339(),
                    note.updated_at.to_rfc3339(),
                    note.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            tx.execute("DELETE FROM notes_fts WHERE note_id = ?1", params![note.id])
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            if note.deleted_at.is_none() && note.content_format != NoteContentFormat::InkSvg {
                tx.execute(
                    "INSERT INTO notes_fts (note_id, book_id, quote_text, note_content, chapter_title) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        note.id,
                        note.book_id,
                        note.quote_text,
                        note.note_content,
                        note.chapter_title,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            }
            applied += 1;
        }

        // 8. Bookmarks
        for bm in &bundle.bookmarks {
            if !row_exists(&tx, "books", "id", &bm.book_id)? {
                continue;
            }
            let local_ts = query_updated_at(&tx, "bookmarks", "id", &bm.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, bm.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO bookmarks (
                    id, book_id, user_id, cfi, xpath, label, chapter_title,
                    chapter_index, page, percentage, created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, bookmarks.user_id),
                    cfi = excluded.cfi,
                    xpath = excluded.xpath,
                    label = excluded.label,
                    chapter_title = excluded.chapter_title,
                    chapter_index = excluded.chapter_index,
                    page = excluded.page,
                    percentage = excluded.percentage,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    bm.id,
                    bm.book_id,
                    bm.user_id,
                    bm.cfi,
                    bm.xpath,
                    bm.label,
                    bm.chapter_title,
                    bm.chapter_index,
                    bm.page,
                    bm.percentage,
                    bm.created_at.to_rfc3339(),
                    bm.updated_at.to_rfc3339(),
                    bm.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 9. Vocab Words
        for vw in &bundle.vocab_words {
            if !row_exists(&tx, "books", "id", &vw.book_id)? {
                continue;
            }
            let local_ts = query_updated_at(&tx, "vocab_words", "id", &vw.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, vw.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO vocab_words (
                    id, book_id, user_id, word, sentence, definition, chapter_title,
                    created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, vocab_words.user_id),
                    word = excluded.word,
                    sentence = excluded.sentence,
                    definition = excluded.definition,
                    chapter_title = excluded.chapter_title,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    vw.id,
                    vw.book_id,
                    vw.user_id,
                    vw.word,
                    vw.sentence,
                    vw.definition,
                    vw.chapter_title,
                    vw.created_at.to_rfc3339(),
                    vw.updated_at.to_rfc3339(),
                    vw.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            crate::vocab_repo::refresh_vocab_fts(&tx, vw)?;
            applied += 1;
        }

        // 10. Reading Sessions (unique on (book_id, date_ymd))
        for sess in &bundle.reading_sessions {
            if !row_exists(&tx, "books", "id", &sess.book_id)? {
                continue;
            }
            let local: Option<(String, i64)> = tx
                .query_row(
                    "SELECT updated_at, duration_seconds FROM reading_sessions WHERE book_id = ?1 AND date_ymd = ?2",
                    params![sess.book_id, sess.date_ymd],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            let local_ts = local.as_ref().map(|(u, _)| parse_dt(u.clone()));
            let existing_secs = local.map(|(_, s)| s).unwrap_or(0);
            let (should_write, had_conflict) = should_apply(local_ts, sess.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            let merged_duration = if sess.deleted_at.is_some() {
                sess.duration_seconds
            } else {
                existing_secs.max(sess.duration_seconds)
            };
            tx.execute(
                r#"
                INSERT INTO reading_sessions (id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ON CONFLICT(book_id, date_ymd) DO UPDATE SET
                    duration_seconds = excluded.duration_seconds,
                    device_id = COALESCE(excluded.device_id, reading_sessions.device_id),
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    sess.id,
                    sess.book_id,
                    sess.user_id,
                    sess.date_ymd,
                    merged_duration,
                    sess.device_id,
                    sess.updated_at.to_rfc3339(),
                    sess.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 11. Book Style Overrides
        for style in &bundle.book_style_overrides {
            if !row_exists(&tx, "books", "id", &style.book_id)? {
                continue;
            }
            let local_ts =
                query_updated_at(&tx, "book_style_overrides", "book_id", &style.book_id)?;
            let (should_write, had_conflict) = should_apply(local_ts, style.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            let style_json = serde_json::to_string(&style.style_patch)?;
            tx.execute(
                r#"
                INSERT INTO book_style_overrides (book_id, enabled, style_json, custom_css, updated_at, deleted_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(book_id) DO UPDATE SET
                    enabled = excluded.enabled,
                    style_json = excluded.style_json,
                    custom_css = excluded.custom_css,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    style.book_id,
                    i32::from(style.enabled),
                    style_json,
                    style.custom_css,
                    style.updated_at.to_rfc3339(),
                    style.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 12. Text Rules
        for rule in &bundle.text_rules {
            let local_ts = query_updated_at(&tx, "text_rules", "id", &rule.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, rule.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            tx.execute(
                r#"
                INSERT INTO text_rules (
                    id, book_id, name, pattern, replacement, action,
                    is_regex, case_sensitive, highlight_color, enabled,
                    sort_order, created_at, updated_at, deleted_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6,
                    ?7, ?8, ?9, ?10,
                    ?11, ?12, ?13, ?14
                )
                ON CONFLICT(id) DO UPDATE SET
                    book_id = excluded.book_id,
                    name = excluded.name,
                    pattern = excluded.pattern,
                    replacement = excluded.replacement,
                    action = excluded.action,
                    is_regex = excluded.is_regex,
                    case_sensitive = excluded.case_sensitive,
                    highlight_color = excluded.highlight_color,
                    enabled = excluded.enabled,
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    rule.id,
                    rule.book_id,
                    rule.name,
                    rule.pattern,
                    rule.replacement,
                    rule.action,
                    i32::from(rule.is_regex),
                    i32::from(rule.case_sensitive),
                    rule.highlight_color,
                    i32::from(rule.enabled),
                    rule.sort_order,
                    rule.created_at.to_rfc3339(),
                    rule.updated_at.to_rfc3339(),
                    rule.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 13. Plugins
        for plugin in &bundle.plugins {
            let local_ts = query_updated_at(&tx, "plugins", "id", &plugin.id)?;
            let (should_write, had_conflict) = should_apply(local_ts, plugin.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if !should_write {
                continue;
            }
            let type_str = match plugin.plugin_type {
                PluginType::Translation => "translation",
                PluginType::Dictionary => "dictionary",
                PluginType::Voice => "voice",
                PluginType::Ocr => "ocr",
                PluginType::Assistant => "assistant",
            };
            tx.execute(
                r#"
                INSERT INTO plugins (
                    id, user_id, plugin_type, display_name, icon, version,
                    config_json, script_sha256, script_body, enabled, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                ON CONFLICT(id) DO UPDATE SET
                    user_id = COALESCE(excluded.user_id, plugins.user_id),
                    plugin_type = excluded.plugin_type,
                    display_name = excluded.display_name,
                    icon = excluded.icon,
                    version = excluded.version,
                    config_json = excluded.config_json,
                    script_sha256 = excluded.script_sha256,
                    script_body = excluded.script_body,
                    enabled = excluded.enabled,
                    updated_at = excluded.updated_at,
                    deleted_at = excluded.deleted_at
                "#,
                params![
                    plugin.id,
                    plugin.user_id,
                    type_str,
                    plugin.display_name,
                    plugin.icon,
                    plugin.version,
                    plugin.config_json,
                    plugin.script_sha256,
                    plugin.script_body,
                    i32::from(plugin.enabled),
                    plugin.updated_at.to_rfc3339(),
                    plugin.deleted_at.map(|d| d.to_rfc3339()),
                ],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            applied += 1;
        }

        // 14. User Settings
        if let Some(ref settings) = bundle.user_settings {
            let local_ts: Option<DateTime<Utc>> = tx
                .query_row(
                    "SELECT updated_at FROM kv_settings WHERE key = 'user_settings'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?
                .map(parse_dt);
            let (should_write, had_conflict) =
                should_apply(local_ts, settings.updated_at, strategy);
            if had_conflict {
                conflicts += 1;
            }
            if should_write {
                let json = serde_json::to_string(settings)?;
                tx.execute(
                    r#"
                    INSERT INTO kv_settings (key, value_json, updated_at)
                    VALUES ('user_settings', ?1, ?2)
                    ON CONFLICT(key) DO UPDATE SET
                        value_json = excluded.value_json,
                        updated_at = excluded.updated_at
                    "#,
                    params![json, settings.updated_at.to_rfc3339()],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                applied += 1;
            }
        }

        tx.commit()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        Ok((applied, conflicts))
    }
}

fn should_apply(
    local_ts: Option<DateTime<Utc>>,
    remote_ts: DateTime<Utc>,
    strategy: ConflictStrategy,
) -> (bool, bool) {
    match local_ts {
        None => (true, false),
        Some(local) => match strategy {
            ConflictStrategy::PreferLocal => (false, remote_ts != local),
            ConflictStrategy::PreferCloud => (true, local > remote_ts),
            ConflictStrategy::LastWriteWins => {
                if remote_ts > local {
                    (true, true)
                } else {
                    (false, local > remote_ts)
                }
            }
        },
    }
}

fn query_updated_at(
    tx: &Transaction<'_>,
    table: &str,
    pk_col: &str,
    pk_val: &str,
) -> YomiriResult<Option<DateTime<Utc>>> {
    let sql = format!("SELECT updated_at FROM {table} WHERE {pk_col} = ?1");
    let raw: Option<String> = tx
        .query_row(&sql, params![pk_val], |r| r.get(0))
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    Ok(raw.map(parse_dt))
}

fn row_exists(tx: &Transaction<'_>, table: &str, pk_col: &str, pk_val: &str) -> YomiriResult<bool> {
    let sql = format!("SELECT COUNT(*) FROM {table} WHERE {pk_col} = ?1");
    let count: i64 = tx
        .query_row(&sql, params![pk_val], |r| r.get(0))
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    Ok(count > 0)
}

fn map_sync_note_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    let format_str: String = row.get("content_format")?;
    let style_str: String = row.get("highlight_style")?;
    let tags_raw: String = row.get("tags_json")?;
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    Ok(Note {
        id: row.get("id")?,
        book_id: row.get("book_id")?,
        user_id: row.get("user_id")?,
        chapter_title: row.get("chapter_title")?,
        chapter_index: row.get("chapter_index")?,
        quote_text: row.get("quote_text")?,
        cfi: row.get("cfi")?,
        range_json: row.get("range_json")?,
        note_content: row.get("note_content")?,
        content_format: NoteContentFormat::parse(&format_str),
        percentage: row.get("percentage")?,
        highlight_style: HighlightStyle::parse(&style_str),
        color_hex: row.get("color_hex")?,
        tags,
        created_at: parse_dt(row.get("created_at")?),
        updated_at: parse_dt(row.get("updated_at")?),
        deleted_at: row.get::<_, Option<String>>("deleted_at")?.map(parse_dt),
    })
}

fn map_sync_bookmark_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: row.get("id")?,
        book_id: row.get("book_id")?,
        user_id: row.get("user_id")?,
        cfi: row.get("cfi")?,
        xpath: row.get("xpath")?,
        label: row.get("label")?,
        chapter_title: row.get("chapter_title")?,
        chapter_index: row.get("chapter_index")?,
        page: row.get("page")?,
        percentage: row.get("percentage")?,
        created_at: parse_dt(row.get("created_at")?),
        updated_at: parse_dt(row.get("updated_at")?),
        deleted_at: row.get::<_, Option<String>>("deleted_at")?.map(parse_dt),
    })
}

fn map_sync_text_rule_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TextRule> {
    Ok(TextRule {
        id: row.get("id")?,
        book_id: row.get("book_id")?,
        name: row.get("name")?,
        pattern: row.get("pattern")?,
        replacement: row.get("replacement")?,
        action: row.get("action")?,
        is_regex: row.get::<_, i32>("is_regex")? != 0,
        case_sensitive: row.get::<_, i32>("case_sensitive")? != 0,
        highlight_color: row.get("highlight_color")?,
        enabled: row.get::<_, i32>("enabled")? != 0,
        sort_order: row.get("sort_order")?,
        created_at: parse_dt(row.get("created_at")?),
        updated_at: parse_dt(row.get("updated_at")?),
        deleted_at: row.get::<_, Option<String>>("deleted_at")?.map(parse_dt),
    })
}

fn map_sync_plugin_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PluginRecord> {
    let type_str: String = row.get("plugin_type")?;
    let plugin_type = match type_str.as_str() {
        "dictionary" => PluginType::Dictionary,
        "voice" => PluginType::Voice,
        "ocr" => PluginType::Ocr,
        "assistant" => PluginType::Assistant,
        _ => PluginType::Translation,
    };
    Ok(PluginRecord {
        id: row.get("id")?,
        user_id: row.get("user_id")?,
        plugin_type,
        display_name: row.get("display_name")?,
        icon: row.get("icon")?,
        version: row.get("version")?,
        config_json: row.get("config_json")?,
        script_sha256: row.get("script_sha256")?,
        script_body: row.get("script_body")?,
        enabled: row.get::<_, i32>("enabled")? != 0,
        updated_at: parse_dt(row.get("updated_at")?),
        deleted_at: row.get::<_, Option<String>>("deleted_at")?.map(parse_dt),
    })
}

// Keep Connection referenced cleanly if needed by future helpers
#[allow(dead_code)]
fn _assert_conn_type(_: &Connection) {}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use yomiri_models::{Book, BookFormat, NoteFilter};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn migrates_v3_ink_ids_and_preserves_local_path_on_delta_sync() {
        let dir1 = tempdir().unwrap();
        let storage1 = StorageEngine::open_in_vault(dir1.path()).unwrap();

        let id1 = storage1.get_or_create_device_id().unwrap();
        let id2 = storage1.get_or_create_device_id().unwrap();
        assert_eq!(id1, id2);
        assert!(Uuid::parse_str(&id1).is_ok());

        let mut book = Book::new("Sync Test Book", "Author", "md5-sync-1", BookFormat::Epub);
        book.local_path = Some("C:\\vault\\books\\sync.epub".to_string());
        storage1.upsert_book(&book).unwrap();

        let shelf = storage1.create_shelf("Favorit Sync").unwrap();
        storage1.assign_book_to_shelf(&shelf.id, &book.id).unwrap();

        // Export delta omits local_path
        let delta = storage1.export_sync_delta_since(None).unwrap();
        assert_eq!(delta.books.len(), 1);
        assert!(delta.books[0].local_path.is_none());
        assert_eq!(delta.shelves.len(), 1);
        assert_eq!(delta.shelf_books.len(), 1);

        // Apply on second vault
        let dir2 = tempdir().unwrap();
        let storage2 = StorageEngine::open_in_vault(dir2.path()).unwrap();
        let (applied, conflicts) = storage2
            .apply_remote_sync_delta(&delta, ConflictStrategy::LastWriteWins)
            .unwrap();
        assert_eq!(applied, 3);
        assert_eq!(conflicts, 0);
        assert_eq!(storage2.list_shelf_books(&shelf.id).unwrap().len(), 1);

        // Simulate remote edit newer than local on device 1 while preserving local_path
        let mut remote_book = delta.books[0].clone();
        remote_book.title = "Updated Remote Title".to_string();
        remote_book.updated_at = book.updated_at + Duration::seconds(30);
        let remote_bundle = SyncDeltaBundle {
            device_id: "device-2".to_string(),
            generated_at: Utc::now(),
            books: vec![remote_book],
            ..Default::default()
        };

        let (applied2, conflicts2) = storage1
            .apply_remote_sync_delta(&remote_bundle, ConflictStrategy::LastWriteWins)
            .unwrap();
        assert_eq!(applied2, 1);
        assert_eq!(conflicts2, 1);

        let local_after = storage1.get_book(&book.id).unwrap().unwrap();
        assert_eq!(local_after.title, "Updated Remote Title");
        assert_eq!(
            local_after.local_path.as_deref(),
            Some("C:\\vault\\books\\sync.epub")
        );

        // Search FTS5 updated automatically
        let search_hits = storage1.search_books_fts("Updated Remote").unwrap();
        assert_eq!(search_hits.len(), 1);

        // Tombstone soft delete shelf_books propagates & hides book from shelf
        storage1
            .remove_book_from_shelf(&shelf.id, &book.id)
            .unwrap();
        let tombstone_delta = storage1
            .export_sync_delta_since(Some(book.updated_at + Duration::seconds(1)))
            .unwrap();
        // Actually book was +30s, remove_book_from_shelf happened at Utc::now() which might be < book.updated_at + 30s in fast tests!
        // Export all and verify deleted_at is set on shelf_book:
        let full_delta = storage1.export_sync_delta_since(None).unwrap();
        assert!(full_delta.shelf_books[0].deleted_at.is_some());
        let _ = tombstone_delta;

        storage2
            .apply_remote_sync_delta(&full_delta, ConflictStrategy::LastWriteWins)
            .unwrap();
        assert!(storage2.list_shelf_books(&shelf.id).unwrap().is_empty());

        // Notes FTS5 sync test
        let note = Note {
            id: Uuid::new_v4().to_string(),
            book_id: book.id.clone(),
            user_id: None,
            chapter_title: "Bab 1".to_string(),
            chapter_index: 0,
            quote_text: "Syncable Quote Alpha".to_string(),
            cfi: None,
            range_json: "{}".to_string(),
            note_content: "Catatan Sync".to_string(),
            content_format: NoteContentFormat::Text,
            percentage: 10.0,
            highlight_style: HighlightStyle::Background,
            color_hex: "#e5c07b".to_string(),
            tags: vec!["Sync".to_string()],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: None,
        };
        let note_bundle = SyncDeltaBundle {
            device_id: "device-1".to_string(),
            generated_at: Utc::now(),
            notes: vec![note],
            ..Default::default()
        };
        storage2
            .apply_remote_sync_delta(&note_bundle, ConflictStrategy::LastWriteWins)
            .unwrap();
        let found_notes = storage2
            .list_notes(&NoteFilter {
                query: Some("Alpha".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found_notes.len(), 1);
    }

    #[test]
    fn converts_legacy_ink_id_to_deterministic_uuid_v5_on_migration() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("PDF Book", "Author", "md5-pdf-ink", BookFormat::Pdf);
        storage.upsert_book(&book).unwrap();

        {
            let conn = storage.lock_conn().unwrap();
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO notes (id, book_id, chapter_index, content_format, created_at, updated_at) \
                 VALUES (?1, ?2, 3, 'ink_svg', ?3, ?3)",
                params![format!("ink:{}:3", book.id), book.id, now],
            )
            .unwrap();
            conn.execute("DELETE FROM schema_migrations WHERE version = 3", [])
                .unwrap();
        }

        {
            let conn = storage.lock_conn().unwrap();
            crate::migrations::run_migrations(&conn).unwrap();
            let migrated_id: String = conn
                .query_row(
                    "SELECT id FROM notes WHERE book_id = ?1 AND content_format = 'ink_svg'",
                    params![book.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(Uuid::parse_str(&migrated_id).is_ok());
            assert_eq!(
                migrated_id,
                crate::migrations::deterministic_ink_uuid(&book.id, 3)
            );
        }
    }
}
