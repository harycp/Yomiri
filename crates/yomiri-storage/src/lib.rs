//! Thread-safe unified local SQLite WAL + FTS5 storage engine and `LocalVault` filesystem manager.

pub mod bookmarks_repo;
pub mod dicts_repo;
pub mod exporter;
pub mod migrations;
pub mod notes_repo;
pub mod obsidian;
pub mod ocr_repo;
pub mod package_hdz;
pub mod reading_memory;
pub mod snapshot;
pub mod space;
pub mod stats_repo;
pub mod styles_repo;
pub mod sync_repo;
pub mod vault;
pub mod vocab_repo;

use std::{path::Path, sync::Mutex};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
use yomiri_models::{
    Book, BookFormat, Collection, LayoutMode, ReadingProgress, Shelf, UserSettings, YomiriError,
    YomiriResult,
};

pub use exporter::{ExportedAnnotationBundle, ExportedAnnotationRecord};
pub use package_hdz::{HdzConflictPolicy, HdzManifest};
pub use vault::LocalVault;

/// Thread-safe unified local SQLite + FTS5 storage handle.
pub struct StorageEngine {
    conn: Mutex<Connection>,
    vault: LocalVault,
}

impl StorageEngine {
    pub fn open_in_vault(vault_root: impl AsRef<Path>) -> YomiriResult<Self> {
        let vault = LocalVault::open(vault_root)?;
        let conn = Connection::open(vault.database_path())
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        migrations::run_migrations(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            vault,
        })
    }

    #[must_use]
    pub fn vault(&self) -> &LocalVault {
        &self.vault
    }

    pub(crate) fn lock_conn(&self) -> YomiriResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| YomiriError::StorageError("Database mutex poisoned".to_string()))
    }

    pub fn upsert_book(&self, book: &Book) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let layout_str = match book.layout {
            LayoutMode::Reflowable => "reflowable",
            LayoutMode::Fixed => "fixed",
        };
        conn.execute(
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
                local_path = COALESCE(excluded.local_path, books.local_path),
                remote_object_key = excluded.remote_object_key,
                cover_hash = excluded.cover_hash,
                cover_url = excluded.cover_url,
                cover_public_id = excluded.cover_public_id,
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
                book.local_path,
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

        refresh_book_fts(&conn, book)?;
        Ok(())
    }

    pub fn get_book(&self, book_id: &str) -> YomiriResult<Option<Book>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM books WHERE id = ?1",
            params![book_id],
            map_book_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn find_book_by_md5(&self, md5: &str) -> YomiriResult<Option<Book>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM books WHERE md5 = ?1 AND deleted_at IS NULL LIMIT 1",
            params![md5],
            map_book_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn find_book_by_partial_md5(&self, partial_md5: &str) -> YomiriResult<Option<Book>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM books WHERE partial_md5 = ?1 AND deleted_at IS NULL LIMIT 1",
            params![partial_md5],
            map_book_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn update_book_partial_md5(&self, book_id: &str, partial_md5: &str) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET partial_md5 = ?1 WHERE id = ?2",
            params![partial_md5, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn list_books(&self, include_deleted: bool) -> YomiriResult<Vec<Book>> {
        let conn = self.lock_conn()?;
        let sql = if include_deleted {
            "SELECT * FROM books ORDER BY is_pinned DESC, updated_at DESC"
        } else {
            "SELECT * FROM books WHERE deleted_at IS NULL ORDER BY is_pinned DESC, updated_at DESC"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], map_book_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_deleted_books(&self) -> YomiriResult<Vec<Book>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT * FROM books WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC")
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], map_book_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn update_book_flags(
        &self,
        book_id: &str,
        is_favorite: Option<bool>,
        is_pinned: Option<bool>,
    ) -> YomiriResult<Book> {
        let mut book = self
            .get_book(book_id)?
            .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;
        if let Some(fav) = is_favorite {
            book.is_favorite = fav;
        }
        if let Some(pin) = is_pinned {
            book.is_pinned = pin;
        }
        book.updated_at = Utc::now();
        self.upsert_book(&book)?;
        Ok(book)
    }

    pub fn touch_book_opened(&self, book_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET last_opened_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn update_book_cover_hash(&self, book_id: &str, cover_hash: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET cover_hash = ?1, updated_at = ?2 WHERE id = ?3",
            params![cover_hash, now, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn soft_delete_book(&self, book_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE books SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute("DELETE FROM books_fts WHERE book_id = ?1", params![book_id])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn restore_book(&self, book_id: &str) -> YomiriResult<()> {
        let mut book = self
            .get_book(book_id)?
            .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;
        book.deleted_at = None;
        book.updated_at = Utc::now();
        self.upsert_book(&book)?;
        Ok(())
    }

    pub fn purge_book(&self, book_id: &str) -> YomiriResult<()> {
        let existing = self.get_book(book_id)?;
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM books_fts WHERE book_id = ?1", params![book_id])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute(
            "DELETE FROM ocr_pages_fts WHERE book_id = ?1",
            params![book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute(
            "DELETE FROM vocab_words_fts WHERE book_id = ?1",
            params![book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute("DELETE FROM books WHERE id = ?1", params![book_id])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        drop(conn);

        if let Some(book) = existing {
            self.vault
                .remove_book_files(&book.id, book.local_path.as_deref())?;
        }
        Ok(())
    }

    pub fn search_books_fts(&self, query: &str) -> YomiriResult<Vec<Book>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_books(false);
        }
        let conn = self.lock_conn()?;
        let fts_query = trimmed
            .split_whitespace()
            .map(|token| format!("\"{}\"*", token.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");

        let mut stmt = conn
            .prepare(
                r#"
                SELECT b.* FROM books b
                INNER JOIN books_fts f ON b.id = f.book_id
                WHERE books_fts MATCH ?1 AND b.deleted_at IS NULL
                ORDER BY bm25(books_fts)
                LIMIT 100
                "#,
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![fts_query], map_book_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_shelves(&self) -> YomiriResult<Vec<Shelf>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT id, user_id, name, sort_order, created_at, updated_at, deleted_at FROM shelves WHERE deleted_at IS NULL ORDER BY sort_order ASC, name ASC")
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

        let mut shelves = Vec::new();
        for r in rows {
            shelves.push(r.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(shelves)
    }

    pub fn create_shelf(&self, name: &str) -> YomiriResult<Shelf> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(YomiriError::StorageError(
                "Nama rak tidak boleh kosong".to_string(),
            ));
        }
        let now = Utc::now();
        let shelf = Shelf {
            id: Uuid::now_v7().to_string(),
            user_id: None,
            name: trimmed.to_string(),
            sort_order: 0,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO shelves (id, user_id, name, sort_order, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                shelf.id,
                shelf.user_id,
                shelf.name,
                shelf.sort_order,
                shelf.created_at.to_rfc3339(),
                shelf.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(shelf)
    }

    pub fn delete_shelf(&self, shelf_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE shelves SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, shelf_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute(
            "UPDATE shelf_books SET deleted_at = ?1, updated_at = ?1 WHERE shelf_id = ?2 AND deleted_at IS NULL",
            params![now, shelf_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn assign_book_to_shelf(&self, shelf_id: &str, book_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO shelf_books (shelf_id, book_id, book_order, updated_at, deleted_at) \
             VALUES (?1, ?2, 0, ?3, NULL) \
             ON CONFLICT(shelf_id, book_id) DO UPDATE SET \
                updated_at = excluded.updated_at, \
                deleted_at = NULL",
            params![shelf_id, book_id, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn remove_book_from_shelf(&self, shelf_id: &str, book_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE shelf_books SET deleted_at = ?1, updated_at = ?1 WHERE shelf_id = ?2 AND book_id = ?3",
            params![now, shelf_id, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn list_shelf_books(&self, shelf_id: &str) -> YomiriResult<Vec<Book>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                r#"
                SELECT b.* FROM books b
                INNER JOIN shelf_books sb ON sb.book_id = b.id
                WHERE sb.shelf_id = ?1 AND sb.deleted_at IS NULL AND b.deleted_at IS NULL
                ORDER BY sb.book_order ASC, b.updated_at DESC
                "#,
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![shelf_id], map_book_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_collections(&self) -> YomiriResult<Vec<Collection>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT id, user_id, name, sort_order, created_at, updated_at, deleted_at FROM collections WHERE deleted_at IS NULL ORDER BY sort_order ASC, name ASC")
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

        let mut cols = Vec::new();
        for r in rows {
            cols.push(r.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(cols)
    }

    pub fn create_collection(&self, name: &str) -> YomiriResult<Collection> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(YomiriError::StorageError(
                "Nama koleksi tidak boleh kosong".to_string(),
            ));
        }
        let now = Utc::now();
        let col = Collection {
            id: Uuid::now_v7().to_string(),
            user_id: None,
            name: trimmed.to_string(),
            sort_order: 0,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO collections (id, user_id, name, sort_order, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                col.id,
                col.user_id,
                col.name,
                col.sort_order,
                col.created_at.to_rfc3339(),
                col.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(col)
    }

    pub fn delete_collection(&self, collection_id: &str) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE collections SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, collection_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute(
            "UPDATE collection_books SET deleted_at = ?1, updated_at = ?1 WHERE collection_id = ?2 AND deleted_at IS NULL",
            params![now, collection_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn assign_book_to_collection(
        &self,
        collection_id: &str,
        book_id: &str,
    ) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO collection_books (collection_id, book_id, sort_order, updated_at, deleted_at) \
             VALUES (?1, ?2, 0, ?3, NULL) \
             ON CONFLICT(collection_id, book_id) DO UPDATE SET \
                updated_at = excluded.updated_at, \
                deleted_at = NULL",
            params![collection_id, book_id, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn remove_book_from_collection(
        &self,
        collection_id: &str,
        book_id: &str,
    ) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE collection_books SET deleted_at = ?1, updated_at = ?1 WHERE collection_id = ?2 AND book_id = ?3",
            params![now, collection_id, book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn list_collection_books(&self, collection_id: &str) -> YomiriResult<Vec<Book>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                r#"
                SELECT b.* FROM books b
                INNER JOIN collection_books cb ON cb.book_id = b.id
                WHERE cb.collection_id = ?1 AND cb.deleted_at IS NULL AND b.deleted_at IS NULL
                ORDER BY cb.sort_order ASC, b.updated_at DESC
                "#,
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![collection_id], map_book_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_reading_progress(&self, book_id: &str) -> YomiriResult<Option<ReadingProgress>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM reading_progress WHERE book_id = ?1 AND deleted_at IS NULL",
            params![book_id],
            map_progress_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn list_all_progress(&self) -> YomiriResult<Vec<ReadingProgress>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT * FROM reading_progress WHERE deleted_at IS NULL")
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], map_progress_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn save_reading_progress(&self, progress: &ReadingProgress) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            r#"
            INSERT INTO reading_progress (
                book_id, user_id, cfi, xpath, chapter_index, chapter_href,
                chapter_title, percentage, page, snippet_text, device_id, updated_at, deleted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(book_id) DO UPDATE SET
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
                progress.book_id,
                progress.user_id,
                progress.cfi,
                progress.xpath,
                progress.chapter_index,
                progress.chapter_href,
                progress.chapter_title,
                progress.percentage,
                progress.page,
                progress.snippet_text,
                progress.device_id,
                progress.updated_at.to_rfc3339(),
                progress.deleted_at.map(|d| d.to_rfc3339()),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn get_settings(&self) -> YomiriResult<UserSettings> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key = 'user_settings'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(UserSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &UserSettings) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let json = serde_json::to_string(settings)?;
        conn.execute(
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
        Ok(())
    }
}

pub(crate) fn refresh_book_fts(conn: &Connection, book: &Book) -> YomiriResult<()> {
    conn.execute("DELETE FROM books_fts WHERE book_id = ?1", params![book.id])
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    if book.deleted_at.is_none() {
        conn.execute(
            "INSERT INTO books_fts (book_id, title, author, description, publisher, isbn) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                book.id,
                book.title,
                book.author,
                book.description.as_deref().unwrap_or(""),
                book.publisher.as_deref().unwrap_or(""),
                book.isbn.as_deref().unwrap_or(""),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }
    Ok(())
}

pub(crate) fn parse_dt(raw: String) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

pub(crate) fn map_book_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Book> {
    let format_str: String = row.get("format")?;
    let layout_str: String = row.get("layout")?;
    let added_at_str: String = row.get("added_at")?;
    let last_opened_str: Option<String> = row.get("last_opened_at")?;
    let updated_at_str: String = row.get("updated_at")?;
    let deleted_at_str: Option<String> = row.get("deleted_at")?;

    Ok(Book {
        id: row.get("id")?,
        user_id: row.get("user_id")?,
        title: row.get("title")?,
        author: row.get("author")?,
        description: row.get("description")?,
        md5: row.get("md5")?,
        partial_md5: row.get("partial_md5")?,
        format: BookFormat::from_extension(&format_str).unwrap_or(BookFormat::Epub),
        publisher: row.get("publisher")?,
        file_size: row.get("file_size")?,
        page_count: row.get("page_count")?,
        local_path: row.get("local_path")?,
        remote_object_key: row.get("remote_object_key")?,
        cover_hash: row.get("cover_hash")?,
        cover_url: row.get("cover_url")?,
        cover_public_id: row.get("cover_public_id")?,
        charset: row.get("charset")?,
        published_at: row.get("published_at")?,
        identifier: row.get("identifier")?,
        language: row.get("language")?,
        subject: row.get("subject")?,
        rights: row.get("rights")?,
        isbn: row.get("isbn")?,
        layout: if layout_str == "fixed" {
            LayoutMode::Fixed
        } else {
            LayoutMode::Reflowable
        },
        is_favorite: row.get::<_, i32>("is_favorite")? != 0,
        is_pinned: row.get::<_, i32>("is_pinned")? != 0,
        added_at: parse_dt(added_at_str),
        last_opened_at: last_opened_str.map(parse_dt),
        updated_at: parse_dt(updated_at_str),
        deleted_at: deleted_at_str.map(parse_dt),
    })
}

pub(crate) fn map_progress_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReadingProgress> {
    let updated_at_str: String = row.get("updated_at")?;
    let deleted_at_str: Option<String> = row.get("deleted_at")?;
    Ok(ReadingProgress {
        book_id: row.get("book_id")?,
        user_id: row.get("user_id")?,
        cfi: row.get("cfi")?,
        xpath: row.get("xpath")?,
        chapter_index: row.get("chapter_index")?,
        chapter_href: row.get("chapter_href")?,
        chapter_title: row.get("chapter_title")?,
        percentage: row.get("percentage")?,
        page: row.get("page")?,
        snippet_text: row.get("snippet_text")?,
        device_id: row.get("device_id")?,
        updated_at: parse_dt(updated_at_str),
        deleted_at: deleted_at_str.map(parse_dt),
    })
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn migrates_and_performs_fts5_book_search() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let mut book = Book::new(
            "The Rust Programming Language",
            "Steve Klabnik",
            "abc123",
            BookFormat::Epub,
        );
        book.description = Some("Official guide to systems programming in Rust".to_string());
        book.cover_url =
            Some("https://res.cloudinary.com/demo/image/upload/yomiri/sample.webp".to_string());
        storage.upsert_book(&book).unwrap();

        let all = storage.list_books(false).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "The Rust Programming Language");
        assert!(all[0].cover_url.is_some());

        let found = storage.search_books_fts("Rust systems").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, book.id);

        let missing = storage.search_books_fts("Haskell").unwrap();
        assert!(missing.is_empty());
    }

    #[test]
    fn persists_and_loads_user_settings() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let mut settings = UserSettings::default();
        assert_eq!(settings.locale, "id");
        settings.locale = "en".to_owned();
        settings.typography.font_size_px = 21.0;
        storage.save_settings(&settings).unwrap();

        let loaded = storage.get_settings().unwrap();
        assert_eq!(loaded.locale, "en");
        assert_eq!(loaded.typography.font_size_px, 21.0);
    }

    #[test]
    fn manages_shelves_soft_delete_restore_and_reading_progress() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Dune", "Frank Herbert", "md5-dune", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();

        let shelf = storage.create_shelf("Sci-Fi Classics").unwrap();
        storage.assign_book_to_shelf(&shelf.id, &book.id).unwrap();
        let shelf_books = storage.list_shelf_books(&shelf.id).unwrap();
        assert_eq!(shelf_books.len(), 1);
        assert_eq!(shelf_books[0].id, book.id);

        let progress = ReadingProgress {
            book_id: book.id.clone(),
            user_id: None,
            cfi: None,
            xpath: None,
            chapter_index: 3,
            chapter_href: Some("text/ch3.xhtml".to_string()),
            chapter_title: Some("Chapter 3".to_string()),
            percentage: 42.5,
            page: 3,
            snippet_text: Some("The spice must flow".to_string()),
            device_id: Some("desktop".to_string()),
            updated_at: Utc::now(),
            deleted_at: None,
        };
        storage.save_reading_progress(&progress).unwrap();
        let loaded_prog = storage.get_reading_progress(&book.id).unwrap().unwrap();
        assert_eq!(loaded_prog.chapter_index, 3);
        for page in 1..=25 {
            let point = ReadingProgress {
                page,
                ..progress.clone()
            };
            storage.remember_position(&point).unwrap();
            storage.remember_position(&point).unwrap();
        }
        let history = storage.resume_points(&book.id).unwrap();
        assert_eq!(history.len(), 20);
        assert_eq!((history[0].page, history[19].page), (25, 6));
        assert_eq!(
            storage
                .get_reading_progress(&book.id)
                .unwrap()
                .unwrap()
                .page,
            3
        );
        assert!((loaded_prog.percentage - 42.5).abs() < 0.01);

        storage
            .update_book_cover_hash(&book.id, "cover-md5-1")
            .unwrap();
        assert_eq!(
            storage
                .get_book(&book.id)
                .unwrap()
                .unwrap()
                .cover_hash
                .as_deref(),
            Some("cover-md5-1")
        );

        storage.soft_delete_book(&book.id).unwrap();
        assert!(storage.list_books(false).unwrap().is_empty());
        assert_eq!(storage.list_deleted_books().unwrap().len(), 1);

        storage.restore_book(&book.id).unwrap();
        assert_eq!(storage.list_books(false).unwrap().len(), 1);
    }
}
