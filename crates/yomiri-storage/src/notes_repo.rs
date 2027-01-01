//! Notes, Highlights, FTS5 Search, Tags, and PDF Vector Ink repository on `StorageEngine`.

use std::collections::BTreeSet;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
use yomiri_models::{
    HighlightStyle, Note, NoteContentFormat, NoteFilter, PdfInkPage, YomiriError, YomiriResult,
};

use crate::{StorageEngine, parse_dt};

impl StorageEngine {
    /// Creates or updates a highlight/note and keeps `notes_fts` strictly synchronized.
    pub fn upsert_note(&self, input: &Note) -> YomiriResult<Note> {
        let conn = self.lock_conn()?;
        let now = Utc::now();
        let mut note = input.clone();
        if note.id.trim().is_empty() {
            note.id = Uuid::new_v4().to_string();
            note.created_at = now;
        }
        note.updated_at = now;

        let tags_json = serde_json::to_string(&note.tags)?;

        conn.execute(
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

        refresh_note_fts(&conn, &note)?;
        Ok(note)
    }

    pub fn get_note(&self, note_id: &str) -> YomiriResult<Option<Note>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM notes WHERE id = ?1",
            params![note_id],
            map_note_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    /// Soft-deletes a highlight/note and purges it from `notes_fts`.
    pub fn delete_note(&self, note_id: &str) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE notes SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, note_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.execute("DELETE FROM notes_fts WHERE note_id = ?1", params![note_id])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Lists highlights and notes with rich filtering (book, chapter, kind, tags AND, style, color, FTS5 search, sort).
    pub fn list_notes(&self, filter: &NoteFilter) -> YomiriResult<Vec<Note>> {
        let conn = self.lock_conn()?;

        let order_clause = match filter.sort_by.as_deref() {
            Some("date_asc") => "n.created_at ASC",
            Some("progress_asc") => "n.chapter_index ASC, n.percentage ASC, n.created_at ASC",
            Some("progress_desc") => "n.chapter_index DESC, n.percentage DESC, n.created_at DESC",
            _ => "n.updated_at DESC, n.created_at DESC",
        };

        let mut sql = String::from(
            "SELECT n.* FROM notes n \
             INNER JOIN books b ON b.id = n.book_id \
             WHERE n.deleted_at IS NULL \
               AND b.deleted_at IS NULL \
               AND n.content_format != 'ink_svg'",
        );

        let mut bind_values: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref book_id) = filter.book_id {
            bind_values.push(book_id.clone().into());
            sql.push_str(&format!(" AND n.book_id = ?{}", bind_values.len()));
        }

        if let Some(ch) = filter.chapter_index {
            bind_values.push(i64::from(ch).into());
            sql.push_str(&format!(" AND n.chapter_index = ?{}", bind_values.len()));
        }

        match filter.kind.as_deref() {
            Some("notes") => {
                sql.push_str(" AND trim(n.note_content) != ''");
            }
            Some("highlights") => {
                sql.push_str(" AND trim(n.note_content) = ''");
            }
            _ => {}
        }

        if let Some(style) = filter.highlight_style {
            bind_values.push(style.as_str().to_string().into());
            sql.push_str(&format!(" AND n.highlight_style = ?{}", bind_values.len()));
        }

        if let Some(ref color) = filter.color_hex {
            let trimmed = color.trim();
            if !trimmed.is_empty() {
                bind_values.push(trimmed.to_ascii_lowercase().into());
                sql.push_str(&format!(" AND lower(n.color_hex) = ?{}", bind_values.len()));
            }
        }

        let query_trimmed = filter.query.as_deref().map(str::trim).unwrap_or("");
        if !query_trimmed.is_empty() {
            let fts_query = build_fts_query(query_trimmed);
            let like_pat = format!("%{}%", query_trimmed.to_lowercase());
            if !fts_query.is_empty() {
                bind_values.push(fts_query.into());
                let fts_idx = bind_values.len();
                bind_values.push(like_pat.into());
                let like_idx = bind_values.len();
                sql.push_str(&format!(
                    " AND (n.id IN (SELECT note_id FROM notes_fts WHERE notes_fts MATCH ?{fts_idx}) \
                       OR lower(n.quote_text) LIKE ?{like_idx} \
                       OR lower(n.note_content) LIKE ?{like_idx} \
                       OR lower(n.chapter_title) LIKE ?{like_idx})"
                ));
            } else {
                bind_values.push(like_pat.into());
                let like_idx = bind_values.len();
                sql.push_str(&format!(
                    " AND (lower(n.quote_text) LIKE ?{like_idx} \
                       OR lower(n.note_content) LIKE ?{like_idx} \
                       OR lower(n.chapter_title) LIKE ?{like_idx})"
                ));
            }
        }

        sql.push_str(" ORDER BY ");
        sql.push_str(order_clause);

        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_values), map_note_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut results = Vec::new();
        for row in rows {
            let note = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
            if !filter.tags.is_empty() {
                let matches_all = filter.tags.iter().all(|wanted| {
                    note.tags
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(wanted.trim()))
                });
                if !matches_all {
                    continue;
                }
            }
            results.push(note);
        }

        Ok(results)
    }

    /// Returns all active distinct note tags sorted alphabetically.
    pub fn list_note_tags(&self) -> YomiriResult<Vec<String>> {
        let settings = self.get_settings().unwrap_or_default();
        let mut tags: BTreeSet<String> = settings
            .note_tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();

        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT tags_json FROM notes \
                 WHERE deleted_at IS NULL AND content_format != 'ink_svg'",
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        for row in rows {
            let raw = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                for tag in list {
                    let clean = tag.trim();
                    if !clean.is_empty() {
                        tags.insert(clean.to_string());
                    }
                }
            }
        }

        Ok(tags.into_iter().collect())
    }

    /// Loads normalized vector ink annotations for a specific PDF page.
    pub fn get_pdf_ink_page(&self, book_id: &str, page_index: u32) -> YomiriResult<PdfInkPage> {
        let conn = self.lock_conn()?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT range_json, updated_at FROM notes \
                 WHERE book_id = ?1 AND chapter_index = ?2 \
                   AND content_format = 'ink_svg' AND deleted_at IS NULL \
                 ORDER BY updated_at DESC LIMIT 1",
                params![book_id, i64::from(page_index)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        match row {
            Some((json, updated)) => decode_ink_page(book_id, page_index, &json, updated),
            None => Ok(PdfInkPage {
                book_id: book_id.to_string(),
                page_index,
                items: Vec::new(),
                updated_at: None,
            }),
        }
    }

    /// Saves (upserts) normalized vector ink annotations for a single PDF page.
    pub fn save_pdf_ink_page(&self, page: &PdfInkPage) -> YomiriResult<PdfInkPage> {
        let conn = self.lock_conn()?;
        let now = Utc::now();
        let mut saved = page.clone();
        saved.updated_at = Some(now);

        let existing_id: Option<String> = conn
            .query_row(
                "SELECT id FROM notes \
                 WHERE book_id = ?1 AND chapter_index = ?2 \
                   AND content_format = 'ink_svg' AND deleted_at IS NULL \
                 LIMIT 1",
                params![page.book_id, i64::from(page.page_index)],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        if saved.items.is_empty() {
            if let Some(id) = existing_id {
                let now_str = now.to_rfc3339();
                conn.execute(
                    "UPDATE notes SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                    params![now_str, id],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            }
            return Ok(saved);
        }

        let id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let range_json = serde_json::to_string(&saved)?;
        let now_str = now.to_rfc3339();

        conn.execute(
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
                id,
                saved.book_id,
                format!("Halaman {}", saved.page_index + 1),
                i64::from(saved.page_index),
                range_json,
                now_str,
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        Ok(saved)
    }

    /// Clears all vector ink objects on a PDF page (soft-deletes the ink record).
    pub fn clear_pdf_ink_page(&self, book_id: &str, page_index: u32) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE notes SET deleted_at = ?1, updated_at = ?1 \
             WHERE book_id = ?2 AND chapter_index = ?3 AND content_format = 'ink_svg' AND deleted_at IS NULL",
            params![now, book_id, i64::from(page_index)],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Lists all non-empty PDF ink pages for a book (used by `.hdz` portable export).
    pub fn list_pdf_ink_pages_for_book(&self, book_id: &str) -> YomiriResult<Vec<PdfInkPage>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT chapter_index, range_json, updated_at FROM notes \
                 WHERE book_id = ?1 AND content_format = 'ink_svg' AND deleted_at IS NULL \
                 ORDER BY chapter_index ASC",
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let rows = stmt
            .query_map(params![book_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut pages = Vec::new();
        for row in rows {
            let (ch_idx, json, updated) =
                row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let index = u32::try_from(ch_idx).map_err(|_| {
                YomiriError::StorageError("Nomor halaman tinta tidak valid.".into())
            })?;
            let page = decode_ink_page(book_id, index, &json, updated)?;
            // Clearing a page creates a tombstone. An active row without
            // ink may be incomplete, and duplicate pages would overwrite
            // each other during the portable import.
            if page.items.is_empty()
                || pages
                    .last()
                    .is_some_and(|p: &PdfInkPage| p.page_index == index)
            {
                return Err(YomiriError::StorageError(format!(
                    "Data tinta pada halaman {} kosong atau ganda.",
                    u64::from(index) + 1
                )));
            }
            pages.push(page);
        }
        Ok(pages)
    }
}

// Reading and exporting must agree on corruption. A partial HDZ would
// otherwise look successful even though a page of annotations was lost.
fn decode_ink_page(
    book_id: &str,
    index: u32,
    json: &str,
    updated: String,
) -> YomiriResult<PdfInkPage> {
    let mut page: PdfInkPage = serde_json::from_str(json).map_err(|_| {
        YomiriError::StorageError(format!(
            "Data tinta pada halaman {} tidak dapat dibaca.",
            u64::from(index) + 1
        ))
    })?;
    page.book_id = book_id.to_owned();
    page.page_index = index;
    page.updated_at = Some(parse_dt(updated));
    Ok(page)
}

fn refresh_note_fts(conn: &Connection, note: &Note) -> YomiriResult<()> {
    conn.execute("DELETE FROM notes_fts WHERE note_id = ?1", params![note.id])
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

    if note.deleted_at.is_none() && note.content_format != NoteContentFormat::InkSvg {
        conn.execute(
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
    }
    Ok(())
}

fn map_note_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    let format_str: String = row.get("content_format")?;
    let style_str: String = row.get("highlight_style")?;
    let tags_raw: String = row.get("tags_json")?;
    let created_str: String = row.get("created_at")?;
    let updated_str: String = row.get("updated_at")?;
    let deleted_str: Option<String> = row.get("deleted_at")?;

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
        created_at: parse_dt(created_str),
        updated_at: parse_dt(updated_str),
        deleted_at: deleted_str.map(parse_dt),
    })
}

fn build_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter_map(|token| {
            let clean: String = token
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if clean.is_empty() {
                None
            } else {
                Some(format!("\"{clean}\"*"))
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat, InkLineStyle, InkObject, InkToolKind};

    use super::*;

    #[test]
    fn manages_notes_fts_tags_and_pdf_ink() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Clean Code", "Robert Martin", "md5-cc", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();

        let note = Note {
            id: String::new(),
            book_id: book.id.clone(),
            user_id: None,
            chapter_title: "Meaningful Names".to_string(),
            chapter_index: 1,
            quote_text: "Use intention-revealing names everywhere".to_string(),
            cfi: Some("epubcfi(/6/4!/4/2,/1:0,/1:40)".to_string()),
            range_json: "{}".to_string(),
            note_content: "Prinsip inti penamaan variabel".to_string(),
            content_format: NoteContentFormat::Markdown,
            percentage: 14.5,
            highlight_style: HighlightStyle::Underline,
            color_hex: "#60a5fa".to_string(),
            tags: vec!["Arsitektur".to_string(), "Penting".to_string()],
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: None,
        };
        let saved = storage.upsert_note(&note).unwrap();
        let draft = crate::reading_memory::NoteDraft {
            note_content: "Unpublished".into(),
            content_format: saved.content_format,
            highlight_style: saved.highlight_style,
            color_hex: saved.color_hex.clone(),
            tags: vec![],
        };
        storage.set_note_draft(&saved.id, Some(&draft)).unwrap();
        assert_eq!(
            storage.note_draft(&saved.id).unwrap().unwrap().note_content,
            draft.note_content
        );
        assert_eq!(
            storage.get_note(&saved.id).unwrap().unwrap().note_content,
            note.note_content
        );
        storage.set_note_draft(&saved.id, None).unwrap();
        assert!(storage.note_draft(&saved.id).unwrap().is_none());
        assert!(!saved.id.is_empty());

        let found = storage
            .list_notes(&NoteFilter {
                query: Some("intention".to_string()),
                tags: vec!["Arsitektur".to_string()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, saved.id);

        let tags = storage.list_note_tags().unwrap();
        assert!(tags.iter().any(|t| t == "Arsitektur"));

        // PDF ink upsert & retrieve (must NOT appear in normal list_notes)
        let ink_page = PdfInkPage {
            book_id: book.id.clone(),
            page_index: 2,
            items: vec![InkObject::Stroke {
                id: "s1".to_string(),
                tool: InkToolKind::Pen,
                color: "#e53131".to_string(),
                opacity: 1.0,
                width_norm: 0.004,
                dash: InkLineStyle::Solid,
                points: vec![[0.1, 0.2, 0.5], [0.3, 0.4, 0.6]],
            }],
            updated_at: None,
        };
        storage.save_pdf_ink_page(&ink_page).unwrap();

        let loaded_ink = storage.get_pdf_ink_page(&book.id, 2).unwrap();
        assert_eq!(loaded_ink.items.len(), 1);
        storage
            .lock_conn()
            .unwrap()
            .execute(
                "UPDATE notes SET range_json='{' WHERE content_format='ink_svg'",
                [],
            )
            .unwrap();
        // Never present corrupt data as a blank, writable page.
        assert!(storage.get_pdf_ink_page(&book.id, 2).is_err());
        storage.save_pdf_ink_page(&ink_page).unwrap();
        storage.clear_pdf_ink_page(&book.id, 2).unwrap();
        assert!(
            storage
                .get_pdf_ink_page(&book.id, 2)
                .unwrap()
                .items
                .is_empty()
        );

        let all_notes = storage.list_notes(&NoteFilter::default()).unwrap();
        assert_eq!(all_notes.len(), 1);

        storage.delete_note(&saved.id).unwrap();
        assert!(
            storage
                .list_notes(&NoteFilter::default())
                .unwrap()
                .is_empty()
        );
    }
}
