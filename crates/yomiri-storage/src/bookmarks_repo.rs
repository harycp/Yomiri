//! Bookmarks repository on `StorageEngine` with structural duplicate detection.

use chrono::Utc;
use yomiri_models::{Bookmark, YomiriError, YomiriResult};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::{StorageEngine, parse_dt};

impl StorageEngine {
    /// Creates a bookmark or updates an existing structural duplicate at the same location.
    pub fn create_bookmark(&self, input: &Bookmark) -> YomiriResult<Bookmark> {
        let conn = self.lock_conn()?;
        let now = Utc::now();

        // Structural duplicate check: same book + chapter_index AND (same non-empty xpath,
        // same non-zero page, or nearly identical percentage).
        let existing_id: Option<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, xpath, page, percentage FROM bookmarks \
                     WHERE book_id = ?1 AND chapter_index = ?2 AND deleted_at IS NULL",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![input.book_id, input.chapter_index], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i32>(2)?,
                        row.get::<_, f64>(3)?,
                    ))
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            let mut matched = None;
            for row in rows {
                let (id, xpath, page, pct) =
                    row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                let same_xpath =
                    matches!((&xpath, &input.xpath), (Some(a), Some(b)) if !a.is_empty() && a == b);
                let same_page = input.page > 0 && page == input.page;
                let near_pct = (pct - input.percentage).abs() < 0.05;
                if same_xpath || same_page || near_pct {
                    matched = Some(id);
                    break;
                }
            }
            matched
        };

        let mut bm = input.clone();
        if let Some(dup_id) = existing_id {
            bm.id = dup_id;
        } else if bm.id.trim().is_empty() {
            bm.id = Uuid::new_v4().to_string();
            bm.created_at = now;
        }
        bm.updated_at = now;
        bm.deleted_at = None;

        conn.execute(
            r#"
            INSERT INTO bookmarks (
                id, book_id, user_id, cfi, xpath, label, chapter_title,
                chapter_index, page, percentage, created_at, updated_at, deleted_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12, NULL
            )
            ON CONFLICT(id) DO UPDATE SET
                cfi = excluded.cfi,
                xpath = excluded.xpath,
                label = excluded.label,
                chapter_title = excluded.chapter_title,
                chapter_index = excluded.chapter_index,
                page = excluded.page,
                percentage = excluded.percentage,
                updated_at = excluded.updated_at,
                deleted_at = NULL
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
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        Ok(bm)
    }

    pub fn get_bookmark(&self, bookmark_id: &str) -> YomiriResult<Option<Bookmark>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT * FROM bookmarks WHERE id = ?1",
            params![bookmark_id],
            map_bookmark_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    /// Lists bookmarks either for a specific book (reading order) or globally across active books (newest first).
    pub fn list_bookmarks(&self, book_id: Option<&str>) -> YomiriResult<Vec<Bookmark>> {
        let conn = self.lock_conn()?;
        let (sql, param_val) = match book_id {
            Some(bid) => (
                "SELECT bm.* FROM bookmarks bm \
                 INNER JOIN books b ON b.id = bm.book_id \
                 WHERE bm.book_id = ?1 AND bm.deleted_at IS NULL AND b.deleted_at IS NULL \
                 ORDER BY bm.chapter_index ASC, bm.page ASC, bm.percentage ASC, bm.created_at DESC",
                Some(bid.to_string()),
            ),
            None => (
                "SELECT bm.* FROM bookmarks bm \
                 INNER JOIN books b ON b.id = bm.book_id \
                 WHERE bm.deleted_at IS NULL AND b.deleted_at IS NULL \
                 ORDER BY bm.created_at DESC",
                None,
            ),
        };

        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let mut out = Vec::new();
        if let Some(bid) = param_val {
            let rows = stmt
                .query_map(params![bid], map_bookmark_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
            }
        } else {
            let rows = stmt
                .query_map([], map_bookmark_row)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                out.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
            }
        }

        Ok(out)
    }

    pub fn delete_bookmark(&self, bookmark_id: &str) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE bookmarks SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, bookmark_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }
}

fn map_bookmark_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    let created_str: String = row.get("created_at")?;
    let updated_str: String = row.get("updated_at")?;
    let deleted_str: Option<String> = row.get("deleted_at")?;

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
        created_at: parse_dt(created_str),
        updated_at: parse_dt(updated_str),
        deleted_at: deleted_str.map(parse_dt),
    })
}

#[cfg(test)]
mod tests {
    use yomiri_models::{Book, BookFormat};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn creates_deduplicates_lists_and_deletes_bookmarks() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Sapiens", "Yuval Noah Harari", "md5-sap", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();

        let bm1 = storage
            .create_bookmark(&Bookmark {
                id: String::new(),
                book_id: book.id.clone(),
                user_id: None,
                cfi: Some("epubcfi(/6/6!/4/2)".to_string()),
                xpath: Some("/root/p[3]".to_string()),
                label: "Revolusi Kognitif".to_string(),
                chapter_title: "Bab 1".to_string(),
                chapter_index: 2,
                page: 0,
                percentage: 12.5,
                created_at: Utc::now(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        // Structural duplicate at same xpath should update rather than insert a second row.
        let bm2 = storage
            .create_bookmark(&Bookmark {
                id: String::new(),
                book_id: book.id.clone(),
                user_id: None,
                cfi: Some("epubcfi(/6/6!/4/2)".to_string()),
                xpath: Some("/root/p[3]".to_string()),
                label: "Revolusi Kognitif (Updated)".to_string(),
                chapter_title: "Bab 1".to_string(),
                chapter_index: 2,
                page: 0,
                percentage: 12.5,
                created_at: Utc::now(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        assert_eq!(bm1.id, bm2.id);
        let list = storage.list_bookmarks(Some(&book.id)).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].label, "Revolusi Kognitif (Updated)");

        storage.delete_bookmark(&bm1.id).unwrap();
        assert!(storage.list_bookmarks(None).unwrap().is_empty());
    }
}
