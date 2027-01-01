//! Portable `.hdz` (`yomiri` Book Archive) export and transactional import.
//!
//! Unlike legacy packages that omit bookmarks, PDF ink, reading progress, reading time,
//! vocabulary words, and per-book style overrides, `.hdz` bundles the complete book
//! knowledge graph cleanly and imports atomically inside a single SQLite transaction.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use yomiri_models::{
    Book, BookFormat, BookStyleOverride, Bookmark, HdzInspectReport, ImportReport, LayoutMode,
    Note, NoteFilter, PdfInkPage, ReadingProgress, ReadingSession, VocabWord, YomiriError,
    YomiriResult,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{StorageEngine, migrations::deterministic_ink_uuid, parse_dt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HdzConflictPolicy {
    #[default]
    Merge,
    Skip,
}

impl HdzConflictPolicy {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "skip" => Self::Skip,
            _ => Self::Merge,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HdzManifest {
    pub format_version: u32,
    pub app: String,
    pub exported_at: String,
    pub book_file_entry: String,
    pub cover_file_entry: Option<String>,
    pub book: Book,
}

impl StorageEngine {
    /// Lists non-deleted vocabulary words for a book (used by `.hdz` export).
    pub fn list_vocab_words_for_book(&self, book_id: &str) -> YomiriResult<Vec<VocabWord>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, book_id, user_id, word, sentence, definition, chapter_title, \
                        created_at, updated_at, deleted_at \
                 FROM vocab_words WHERE book_id = ?1 AND deleted_at IS NULL \
                 ORDER BY created_at ASC",
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![book_id], |row| {
                let created: String = row.get(7)?;
                let updated: String = row.get(8)?;
                let deleted: Option<String> = row.get(9)?;
                Ok(VocabWord {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    user_id: row.get(2)?,
                    word: row.get(3)?,
                    sentence: row.get(4)?,
                    definition: row.get(5)?,
                    chapter_title: row.get(6)?,
                    created_at: parse_dt(created),
                    updated_at: parse_dt(updated),
                    deleted_at: deleted.map(parse_dt),
                })
            })
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    /// Exports a book together with its cover, notes, highlights, PDF ink, bookmarks,
    /// vocabulary words, reading progress, reading sessions, and per-book style overrides
    /// into a portable `.hdz` archive.
    pub fn export_book_hdz(&self, book_id: &str, dest_path: &Path) -> YomiriResult<()> {
        let book = self
            .get_book(book_id)?
            .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;

        let book_path = book
            .local_path
            .as_deref()
            .map(Path::new)
            .filter(|p| p.is_file())
            .ok_or_else(|| {
                YomiriError::NotFound(
                    "Berkas biner buku tidak ditemukan di vault lokal".to_string(),
                )
            })?;
        let safe_book_path = self.vault().validate_child_path(book_path)?;

        let ext = safe_book_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(book.format.as_str());
        let clean_title: String = book
            .title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(64)
            .collect();
        let book_entry = format!(
            "book/{}.{}",
            if clean_title.is_empty() {
                "book"
            } else {
                &clean_title
            },
            ext
        );

        let cover_file = self.vault().find_cover_file(book_id);
        let cover_entry = cover_file.as_ref().and_then(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|cext| format!("cover.{cext}"))
        });

        let notes = self.list_notes(&NoteFilter {
            book_id: Some(book_id.to_string()),
            ..Default::default()
        })?;
        let ink_pages = self.list_pdf_ink_pages_for_book(book_id)?;
        let bookmarks = self.list_bookmarks(Some(book_id))?;
        let vocab_words = self.list_vocab_words_for_book(book_id)?;
        let progress = self.get_reading_progress(book_id)?;
        let sessions = self.list_reading_sessions_for_book(book_id)?;
        let (events, cycles) = {
            let conn = self.lock_conn()?;
            crate::reading_activity::export_activity(&conn, Some(book_id), None)?
        };
        let style_override = self.get_book_style_override(book_id)?;

        let manifest = HdzManifest {
            format_version: 1,
            app: "yomiri".to_string(),
            exported_at: Utc::now().to_rfc3339(),
            book_file_entry: book_entry.clone(),
            cover_file_entry: cover_entry.clone(),
            book,
        };

        crate::vault::publish_archive(self.vault(), dest_path, |zip| {
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            let mut budget = 2 * JSON_LIMIT;
            write_zip_json(&mut budget, zip, "manifest.json", &manifest, options)?;
            write_zip_json(&mut budget, zip, "notes.json", &notes, options)?;
            write_zip_json(&mut budget, zip, "ink_pages.json", &ink_pages, options)?;
            write_zip_json(&mut budget, zip, "bookmarks.json", &bookmarks, options)?;
            write_zip_json(&mut budget, zip, "vocab.json", &vocab_words, options)?;
            if let Some(ref p) = progress {
                write_zip_json(&mut budget, zip, "progress.json", p, options)?;
            }
            write_zip_json(&mut budget, zip, "sessions.json", &sessions, options)?;
            write_zip_json(&mut budget, zip, "activities.json", &events, options)?;
            write_zip_json(&mut budget, zip, "cycles.json", &cycles, options)?;
            if let Some(ref s) = style_override {
                write_zip_json(&mut budget, zip, "style_override.json", s, options)?;
            }

            write_zip_file(zip, &book_entry, &safe_book_path, options)?;
            if let (Some(cpath), Some(centry)) = (cover_file, cover_entry) {
                write_zip_file(zip, &centry, &cpath, options)?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Pre-flight inspects a `.hdz` archive (validating safety & checking MD5 collision)
    /// without mutating SQLite or vault files.
    pub fn inspect_book_hdz(&self, source_path: &Path) -> YomiriResult<HdzInspectReport> {
        let file = File::open(source_path)?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip .hdz tidak valid: {e}")))?;

        validate_package(&mut archive)?;

        let manifest = read_manifest(&mut archive)?;
        let notes: Vec<Note> =
            read_zip_json_optional(&mut archive, "notes.json")?.unwrap_or_default();
        let bookmarks: Vec<Bookmark> =
            read_zip_json_optional(&mut archive, "bookmarks.json")?.unwrap_or_default();
        let vocab: Vec<VocabWord> =
            read_zip_json_optional(&mut archive, "vocab.json")?.unwrap_or_default();

        let existing = self.find_book_by_md5(&manifest.book.md5)?;

        Ok(HdzInspectReport {
            source_path: source_path.to_string_lossy().to_string(),
            book_title: manifest.book.title,
            book_author: manifest.book.author,
            md5: manifest.book.md5,
            existing_book_id: existing.as_ref().map(|b| b.id.clone()),
            existing_book_title: existing.map(|b| b.title),
            notes_count: notes.len(),
            bookmarks_count: bookmarks.len(),
            vocab_count: vocab.len(),
        })
    }

    /// Pre-validates and imports a `.hdz` archive with default `Merge` policy.
    pub fn import_book_hdz(&self, source_path: &Path) -> YomiriResult<ImportReport> {
        self.import_book_hdz_with_policy(source_path, HdzConflictPolicy::Merge)
    }

    /// Pre-validates and imports a `.hdz` archive atomically inside a **single SQLite transaction**.
    /// - If `policy == HdzConflictPolicy::Skip` and a book with the same MD5 already exists,
    ///   returns `skipped_book = true` without mutating anything.
    /// - If any SQLite write fails partway through, rolls back the entire transaction and
    ///   cleans up any newly written vault book/cover files cleanly.
    pub fn import_book_hdz_with_policy(
        &self,
        source_path: &Path,
        policy: HdzConflictPolicy,
    ) -> YomiriResult<ImportReport> {
        let file = File::open(source_path)?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip .hdz tidak valid: {e}")))?;

        // 1. Pre-validate all entries for path traversal and JSON integrity BEFORE any DB/FS write.
        validate_package(&mut archive)?;

        let manifest = read_manifest(&mut archive)?;
        let notes: Vec<Note> =
            read_zip_json_optional(&mut archive, "notes.json")?.unwrap_or_default();
        let ink_pages: Vec<PdfInkPage> =
            read_zip_json_optional(&mut archive, "ink_pages.json")?.unwrap_or_default();
        let bookmarks: Vec<Bookmark> =
            read_zip_json_optional(&mut archive, "bookmarks.json")?.unwrap_or_default();
        let vocab_words: Vec<VocabWord> =
            read_zip_json_optional(&mut archive, "vocab.json")?.unwrap_or_default();
        let progress: Option<ReadingProgress> =
            read_zip_json_optional(&mut archive, "progress.json")?;
        let events: Vec<yomiri_models::ReadingActivity> =
            read_zip_json_optional(&mut archive, "activities.json")?.unwrap_or_default();
        let cycles: Vec<yomiri_models::ReadingCycle> =
            read_zip_json_optional(&mut archive, "cycles.json")?.unwrap_or_default();
        let sessions: Vec<ReadingSession> =
            read_zip_json_optional(&mut archive, "sessions.json")?.unwrap_or_default();
        let style_override: Option<BookStyleOverride> =
            read_zip_json_optional(&mut archive, "style_override.json")?;

        // 2. Check existing book by MD5 and honor conflict policy
        let existing_book = self.find_book_by_md5(&manifest.book.md5)?;
        if let Some(ref existing) = existing_book
            && policy == HdzConflictPolicy::Skip
        {
            return Ok(ImportReport {
                book_id: Some(existing.id.clone()),
                skipped_book: true,
                ..Default::default()
            });
        }

        // Prepare new vault files BEFORE starting DB transaction; track for rollback cleanup
        let mut created_vault_files: Vec<PathBuf> = Vec::new();
        let mut staged = Vec::new();
        let new_book_opt: Option<Book> = if existing_book.is_some() {
            // Merging metadata still requires an intact source document.
            let entry = archive
                .by_name(&manifest.book_file_entry)
                .map_err(|e| YomiriError::ParseError(e.to_string()))?;
            let size = entry.size();
            copy_exact(entry, &mut std::io::sink(), size, BOOK_LIMIT)?;
            None
        } else {
            let mut new_book = manifest.book.clone();
            new_book.id = Uuid::new_v4().to_string();
            new_book.added_at = Utc::now();
            new_book.updated_at = Utc::now();
            new_book.deleted_at = None;

            let ext = Path::new(&manifest.book_file_entry)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or(new_book.format.as_str());
            if let Some(fmt) = BookFormat::from_extension(ext) {
                new_book.format = fmt;
                if matches!(
                    fmt,
                    BookFormat::Pdf | BookFormat::Cbz | BookFormat::Cbt | BookFormat::Cb7
                ) {
                    new_book.layout = LayoutMode::Fixed;
                }
            }

            let dir = self
                .vault()
                .validate_child_path(&self.vault().books_dir())?;
            let (temp, size) =
                stage_entry(&mut archive, &manifest.book_file_entry, &dir, BOOK_LIMIT)?;
            let target = dir.join(format!(
                "{}.{}",
                new_book.id,
                crate::vault::sanitize_ext(ext)
            ));
            new_book.local_path = Some(target.to_string_lossy().to_string());
            new_book.file_size = size as i64;
            staged.push((temp, target));
            if let Some(name) = &manifest.cover_file_entry {
                let dir = self
                    .vault()
                    .validate_child_path(&self.vault().covers_dir())?;
                let ext = Path::new(name)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("jpg");
                let (cover, _) = stage_entry(&mut archive, name, &dir, COVER_LIMIT)?;
                staged.push((
                    cover,
                    dir.join(format!(
                        "{}.{}",
                        new_book.id,
                        crate::vault::sanitize_ext(ext)
                    )),
                ));
            }
            Some(new_book)
        };

        let target_book_id = match (&existing_book, &new_book_opt) {
            (Some(ex), _) => ex.id.clone(),
            (None, Some(nb)) => nb.id.clone(),
            _ => unreachable!(),
        };

        // 3. Execute ALL SQLite mutations inside a single atomic transaction
        let tx_result: YomiriResult<ImportReport> = (|| {
            let mut conn = self.lock_conn()?;
            let tx = conn
                .transaction()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            if let Some(ref book) = new_book_opt {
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

                tx.execute(
                    "INSERT INTO books_fts (book_id, title, author, description, publisher, isbn) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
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

            let mut report = ImportReport {
                book_id: Some(target_book_id.clone()),
                ..Default::default()
            };

            // Load existing notes fingerprints inside transaction for dedup
            let mut existing_note_fps: Vec<(i32, String, String)> = Vec::new();
            {
                let mut stmt = tx
                    .prepare(
                        "SELECT chapter_index, quote_text, note_content FROM notes \
                         WHERE book_id = ?1 AND deleted_at IS NULL AND content_format != 'ink_svg'",
                    )
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                let rows = stmt
                    .query_map(params![&target_book_id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                for row in rows {
                    existing_note_fps
                        .push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
                }
            }

            let now_iso = Utc::now().to_rfc3339();

            for mut note in notes {
                let is_dup = existing_note_fps.iter().any(|(ci, q, c)| {
                    *ci == note.chapter_index && *q == note.quote_text && *c == note.note_content
                });
                if is_dup {
                    report.skipped_duplicates += 1;
                    continue;
                }
                note.id = Uuid::new_v4().to_string();
                note.book_id = target_book_id.clone();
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
                        ?12, ?13, ?14, ?15, ?16, NULL
                    )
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
                        now_iso,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

                tx.execute(
                    "INSERT INTO notes_fts (note_id, book_id, quote_text, note_content, chapter_title) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        note.id,
                        note.book_id,
                        note.quote_text,
                        note.note_content,
                        note.chapter_title,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

                existing_note_fps.push((note.chapter_index, note.quote_text, note.note_content));
                report.imported_notes += 1;
            }

            // PDF ink pages (deterministic UUIDv5 + soft-delete tombstones)
            for mut ink in ink_pages {
                ink.book_id = target_book_id.clone();
                let ink_id = deterministic_ink_uuid(&ink.book_id, ink.page_index);
                if ink.items.is_empty() {
                    tx.execute(
                        "UPDATE notes SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                        params![now_iso, ink_id],
                    )
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                } else {
                    let payload = serde_json::to_string(&ink)?;
                    let ch_idx = i32::try_from(ink.page_index).unwrap_or(0);
                    tx.execute(
                        r#"
                        INSERT INTO notes (
                            id, book_id, user_id, chapter_title, chapter_index, quote_text,
                            cfi, range_json, note_content, content_format, percentage,
                            highlight_style, color_hex, tags_json, created_at, updated_at, deleted_at
                        ) VALUES (
                            ?1, ?2, NULL, ?3, ?4, '',
                            NULL, ?5, '', 'ink_svg', 0.0,
                            'background', '#e06c75', '[]', ?6, ?6, NULL
                        )
                        ON CONFLICT(id) DO UPDATE SET
                            range_json = excluded.range_json,
                            updated_at = excluded.updated_at,
                            deleted_at = NULL
                        "#,
                        params![
                            ink_id,
                            ink.book_id,
                            format!("Halaman {}", ink.page_index + 1),
                            ch_idx,
                            payload,
                            now_iso,
                        ],
                    )
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                }
            }

            // Bookmarks (deduplicated by chapter_index + page + label)
            for mut bm in bookmarks {
                let exists: Option<String> = tx
                    .query_row(
                        "SELECT id FROM bookmarks WHERE book_id = ?1 AND chapter_index = ?2 \
                         AND page = ?3 AND label = ?4 AND deleted_at IS NULL LIMIT 1",
                        params![&target_book_id, bm.chapter_index, bm.page, bm.label],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if exists.is_some() {
                    report.skipped_duplicates += 1;
                    continue;
                }
                bm.id = Uuid::new_v4().to_string();
                bm.book_id = target_book_id.clone();
                tx.execute(
                    r#"
                    INSERT INTO bookmarks (
                        id, book_id, user_id, cfi, xpath, label, chapter_title,
                        chapter_index, page, percentage, created_at, updated_at, deleted_at
                    ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                        ?8, ?9, ?10, ?11, ?12, NULL
                    )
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
                        now_iso,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                report.imported_bookmarks += 1;
            }

            // Vocab words (deduplicated by word per book)
            for mut vw in vocab_words {
                let exists: Option<String> = tx
                    .query_row(
                        "SELECT id FROM vocab_words WHERE book_id = ?1 AND lower(word) = lower(?2) \
                         AND deleted_at IS NULL LIMIT 1",
                        params![&target_book_id, vw.word],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if exists.is_some() {
                    report.skipped_duplicates += 1;
                    continue;
                }
                vw.id = Uuid::new_v4().to_string();
                vw.book_id = target_book_id.clone();
                tx.execute(
                    r#"
                    INSERT INTO vocab_words (
                        id, book_id, user_id, word, sentence, definition, chapter_title,
                        created_at, updated_at, deleted_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)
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
                        now_iso,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                report.imported_vocab += 1;
            }

            // Reading progress (insert or resurrect if soft-deleted when no active progress exists)
            if let Some(mut prog) = progress {
                let has_prog: Option<String> = tx
                    .query_row(
                        "SELECT book_id FROM reading_progress WHERE book_id = ?1 AND deleted_at IS NULL",
                        params![&target_book_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                if has_prog.is_none() {
                    prog.book_id = target_book_id.clone();
                    crate::reading_activity::import_position(&tx, &prog)?;
                }
            }
            for mut event in events {
                event.book_id.clone_from(&target_book_id);
                crate::reading_activity::merge_activity(&tx, &event)?;
            }
            for mut cycle in cycles {
                cycle.book_id.clone_from(&target_book_id);
                crate::reading_activity::merge_cycle(&tx, &cycle)?;
            }

            // Reading sessions (idempotent MAX duration clamped to 86,400s/day)
            for sess in sessions {
                let clamped = sess.duration_seconds.clamp(0, 86_400);
                if clamped == 0
                    || chrono::NaiveDate::parse_from_str(&sess.date_ymd, "%Y-%m-%d").is_err()
                {
                    continue;
                }
                let sid = Uuid::new_v4().to_string();
                tx.execute(
                    r#"
                    INSERT INTO reading_sessions (id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at)
                    VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, NULL)
                    ON CONFLICT(book_id, date_ymd) DO UPDATE SET
                        duration_seconds = MAX(reading_sessions.duration_seconds, excluded.duration_seconds),
                        device_id = COALESCE(excluded.device_id, reading_sessions.device_id),
                        updated_at = excluded.updated_at,
                        deleted_at = NULL
                    "#,
                    params![
                        sid,
                        &target_book_id,
                        sess.date_ymd,
                        clamped,
                        sess.device_id,
                        now_iso,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            }

            // Per-book style override
            if let Some(style) = style_override {
                let style_json = serde_json::to_string(&style.style_patch)?;
                tx.execute(
                    r#"
                    INSERT INTO book_style_overrides (book_id, enabled, style_json, custom_css, updated_at, deleted_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, NULL)
                    ON CONFLICT(book_id) DO UPDATE SET
                        enabled = excluded.enabled,
                        style_json = excluded.style_json,
                        custom_css = excluded.custom_css,
                        updated_at = excluded.updated_at,
                        deleted_at = NULL
                    "#,
                    params![
                        &target_book_id,
                        i32::from(style.enabled),
                        style_json,
                        style.custom_css,
                        now_iso,
                    ],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            }

            for (temp, path) in staged {
                temp.persist_noclobber(&path)
                    .map_err(|e| YomiriError::IoError(e.error.to_string()))?;
                created_vault_files.push(path);
            }
            tx.commit()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            Ok(report)
        })();

        // Roll back newly created vault files if DB transaction failed
        if tx_result.is_err() {
            for fpath in created_vault_files {
                let _ = fs::remove_file(fpath);
            }
        }

        tx_result
    }
}

fn write_zip_file(
    zip: &mut ZipWriter<File>,
    name: &str,
    path: &Path,
    options: SimpleFileOptions,
) -> YomiriResult<()> {
    let mut source = File::open(path)?;
    let size = source.metadata()?.len();
    let limit = if name.starts_with("book/") {
        BOOK_LIMIT
    } else {
        COVER_LIMIT
    };
    if size == 0 || size > limit {
        return Err(invalid_size());
    }
    zip.start_file(name, options.large_file(size >= u32::MAX as u64))
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    if std::io::copy(&mut Read::by_ref(&mut source).take(size + 1), zip)? != size {
        return Err(YomiriError::StorageError(
            "Ukuran berkas berubah saat ekspor. Coba lagi.".into(),
        ));
    }
    Ok(())
}

fn write_zip_json<T: Serialize>(
    budget: &mut u64,
    zip: &mut ZipWriter<File>,
    name: &str,
    value: &T,
    options: SimpleFileOptions,
) -> YomiriResult<()> {
    let json = serde_json::to_string_pretty(value)?;
    let size = json.len() as u64;
    if size > JSON_LIMIT || size > *budget {
        return Err(invalid_size());
    }
    *budget -= size;
    zip.start_file(name, options)
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    zip.write_all(json.as_bytes())?;
    Ok(())
}

fn read_zip_json<T: for<'de> Deserialize<'de>>(
    archive: &mut ZipArchive<File>,
    name: &str,
) -> YomiriResult<T> {
    let entry = archive
        .by_name(name)
        .map_err(|e| YomiriError::ParseError(e.to_string()))?;
    let size = entry.size();
    let mut buf = Vec::new();
    copy_exact(entry, &mut buf, size, JSON_LIMIT)?;
    Ok(serde_json::from_slice(&buf)?)
}

fn read_zip_json_optional<T: for<'de> Deserialize<'de>>(
    archive: &mut ZipArchive<File>,
    name: &str,
) -> YomiriResult<Option<T>> {
    if archive.index_for_name(name).is_none() {
        return Ok(None);
    }
    read_zip_json(archive, name).map(Some)
}

const JSON_LIMIT: u64 = 16 * 1024 * 1024;
const COVER_LIMIT: u64 = 16 * 1024 * 1024;
const BOOK_LIMIT: u64 = 4 * 1024 * 1024 * 1024;

fn invalid_size() -> YomiriError {
    YomiriError::ValidationError("Ukuran atau jumlah entri HDZ tidak didukung.".into())
}

fn read_manifest(archive: &mut ZipArchive<File>) -> YomiriResult<HdzManifest> {
    let manifest: HdzManifest = read_zip_json(archive, "manifest.json")?;
    for (name, limit) in std::iter::once((&manifest.book_file_entry, BOOK_LIMIT)).chain(
        manifest
            .cover_file_entry
            .iter()
            .map(|name| (name, COVER_LIMIT)),
    ) {
        let entry = archive
            .by_name(name)
            .map_err(|e| YomiriError::ParseError(e.to_string()))?;
        if entry.is_dir() || entry.size() == 0 || entry.size() > limit || name.ends_with(".json") {
            return Err(invalid_size());
        }
    }
    Ok(manifest)
}

fn validate_package(archive: &mut ZipArchive<File>) -> YomiriResult<()> {
    if archive.len() > 64 {
        return Err(invalid_size());
    }
    crate::vault::validate_archive_entries(archive)?;
    let mut metadata = 0;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| YomiriError::ParseError(e.to_string()))?;
        if entry
            .name()
            .map_err(|e| YomiriError::ParseError(e.to_string()))?
            .ends_with(".json")
        {
            if entry.size() > JSON_LIMIT {
                return Err(invalid_size());
            }
            metadata += entry.size();
            if metadata > 2 * JSON_LIMIT {
                return Err(invalid_size());
            }
        }
    }
    Ok(())
}

fn copy_exact(
    input: impl Read,
    output: &mut impl Write,
    size: u64,
    limit: u64,
) -> YomiriResult<()> {
    if size > limit {
        return Err(invalid_size());
    }
    if std::io::copy(&mut input.take(size + 1), output)? != size {
        return Err(invalid_size());
    }
    Ok(())
}

fn stage_entry(
    archive: &mut ZipArchive<File>,
    name: &str,
    dir: &Path,
    limit: u64,
) -> YomiriResult<(tempfile::NamedTempFile, u64)> {
    let entry = archive
        .by_name(name)
        .map_err(|e| YomiriError::ParseError(e.to_string()))?;
    let size = entry.size();
    if size == 0 || size > limit || entry.is_dir() {
        return Err(invalid_size());
    }
    crate::space::ensure(dir, size)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    copy_exact(entry, file.as_file_mut(), size, limit)?;
    file.as_file().sync_all()?;
    Ok((file, size))
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;
    use yomiri_models::{HighlightStyle, NoteContentFormat};

    use super::*;

    #[test]
    fn bounded_copy_detects_short_long_and_failed_writes() {
        assert!(copy_exact(&b"123"[..], &mut Vec::new(), 2, 5).is_err());
        assert!(copy_exact(&b"123"[..], &mut Vec::new(), 4, 5).is_err());
        assert!(copy_exact(std::io::repeat(1), &mut std::io::sink(), 6, 5).is_err());
        let mut tiny = [0u8; 1];
        assert!(copy_exact(&b"123"[..], &mut tiny.as_mut_slice(), 3, 5).is_err());
    }

    #[test]
    fn roundtrips_complete_hdz_archive_with_notes_bookmarks_vocab_progress_and_styles() {
        let dir1 = tempdir().unwrap();
        let storage1 = StorageEngine::open_in_vault(dir1.path()).unwrap();

        let src_txt = dir1.path().join("sample.txt");
        fs::write(&src_txt, "Bab 1\nIni adalah isi buku portabel yomiri.").unwrap();

        let mut book = Book::new("Buku Portabel", "Penulis Uji", "md5-hdz-1", BookFormat::Txt);
        let vault_path = storage1
            .vault()
            .import_book_file(&book.id, "txt", &src_txt)
            .unwrap();
        book.local_path = Some(vault_path.to_string_lossy().to_string());
        storage1.upsert_book(&book).unwrap();

        storage1
            .upsert_note(&Note {
                id: String::new(),
                book_id: book.id.clone(),
                user_id: None,
                chapter_title: "Bab 1".to_string(),
                chapter_index: 0,
                quote_text: "buku portabel yomiri".to_string(),
                cfi: None,
                range_json: "{}".to_string(),
                note_content: "Catatan tersimpan di .hdz".to_string(),
                content_format: NoteContentFormat::Text,
                percentage: 25.0,
                highlight_style: HighlightStyle::Background,
                color_hex: "#fef3cd".to_string(),
                tags: vec!["Portabel".to_string()],
                created_at: Utc::now(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        storage1
            .create_bookmark(&Bookmark {
                id: String::new(),
                book_id: book.id.clone(),
                user_id: None,
                cfi: None,
                xpath: Some("/root/p[1]".to_string()),
                label: "Awal".to_string(),
                chapter_title: "Bab 1".to_string(),
                chapter_index: 0,
                page: 0,
                percentage: 5.0,
                created_at: Utc::now(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        // Insert a vocabulary word directly
        {
            let conn = storage1.lock_conn().unwrap();
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO vocab_words (id, book_id, word, sentence, definition, chapter_title, created_at, updated_at) \
                 VALUES ('v1', ?1, 'ephemeral', 'An ephemeral moment.', 'Lasting for a very short time.', 'Bab 1', ?2, ?2)",
                params![book.id, now],
            )
            .unwrap();
        }

        storage1
            .save_book_style_override(&BookStyleOverride {
                book_id: book.id.clone(),
                enabled: true,
                style_patch: serde_json::json!({ "font_size_px": 22, "pdf_adaptive": true }),
                custom_css: "p { letter-spacing: 0.02em; }".to_string(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        storage1.mark_book_status(&book.id, "finished").unwrap();
        storage1
            .record_reading_activity(crate::reading_activity::sample_activity(&book.id))
            .unwrap();
        let hdz_path = dir1.path().join("buku.hdz");
        storage1.export_book_hdz(&book.id, &hdz_path).unwrap();

        // Import into a brand new vault
        let dir2 = tempdir().unwrap();
        let storage2 = StorageEngine::open_in_vault(dir2.path()).unwrap();

        let inspected = storage2.inspect_book_hdz(&hdz_path).unwrap();
        assert_eq!(inspected.book_title, "Buku Portabel");
        assert!(inspected.existing_book_id.is_none());
        assert_eq!(inspected.notes_count, 1);
        assert_eq!(inspected.bookmarks_count, 1);
        assert_eq!(inspected.vocab_count, 1);

        let report = storage2.import_book_hdz(&hdz_path).unwrap();
        assert_eq!(report.imported_notes, 1);
        assert_eq!(report.imported_bookmarks, 1);
        assert_eq!(report.imported_vocab, 1);
        assert!(!report.skipped_book);
        let new_id = report.book_id.unwrap();
        assert_eq!(storage2.list_books(false).unwrap().len(), 1);
        let style = storage2.get_book_style_override(&new_id).unwrap().unwrap();
        assert_eq!(style.style_patch["pdf_adaptive"], true);
        assert_eq!(style.style_patch["font_size_px"], 22);
        assert_eq!(
            storage2.list_vocab_words_for_book(&new_id).unwrap().len(),
            1
        );

        // Re-inspect detects MD5 collision
        let inspected2 = storage2.inspect_book_hdz(&hdz_path).unwrap();
        assert_eq!(
            inspected2.existing_book_id.as_deref(),
            Some(new_id.as_str())
        );

        // Skip policy leaves everything untouched
        let skip_report = storage2
            .import_book_hdz_with_policy(&hdz_path, HdzConflictPolicy::Skip)
            .unwrap();
        assert!(skip_report.skipped_book);
        assert_eq!(skip_report.imported_notes, 0);

        // Merge policy deduplicates notes, bookmarks, and vocab cleanly
        let merge_report = storage2
            .import_book_hdz_with_policy(&hdz_path, HdzConflictPolicy::Merge)
            .unwrap();
        assert!(!merge_report.skipped_book);
        assert_eq!(merge_report.imported_notes, 0);
        assert_eq!(merge_report.imported_bookmarks, 0);
        assert_eq!(merge_report.imported_vocab, 0);
        assert_eq!(merge_report.skipped_duplicates, 3);
        let stats = storage2.get_reading_stats("2026-12-28", 7, None).unwrap();
        assert_eq!(stats.today_seconds, 30);

        // Completion uses the real local date. Fixture activity uses a fixed historical day.
        let completed = storage2
            .get_reading_stats(&chrono::Local::now().date_naive().to_string(), 7, None)
            .unwrap();
        assert_eq!(completed.books_finished, 1);
    }
}
