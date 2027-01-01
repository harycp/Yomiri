//! Local SQLite + FTS5 cache repository for per-page offline OCR results.

use rusqlite::{OptionalExtension, params};
use yomiri_models::{OcrLine, OcrPageResult, YomiriError, YomiriResult};

use crate::{StorageEngine, parse_dt};

#[derive(Debug, Clone)]
pub struct OcrSearchHit {
    pub page_index: u32,
    pub snippet: String,
}

impl StorageEngine {
    pub fn get_ocr_page(
        &self,
        book_id: &str,
        page_index: u32,
    ) -> YomiriResult<Option<OcrPageResult>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            r#"
            SELECT book_id, page_index, engine, lang, width, height, plain_text, lines_json, updated_at
            FROM ocr_pages
            WHERE book_id = ?1 AND page_index = ?2
            "#,
            params![book_id, i64::from(page_index)],
            |row| {
                let lines_json: String = row.get(7)?;
                let lines: Vec<OcrLine> = serde_json::from_str(&lines_json).unwrap_or_default();
                let updated_str: String = row.get(8)?;
                Ok(OcrPageResult {
                    book_id: row.get(0)?,
                    page_index: u32::try_from(row.get::<_, i64>(1)?.max(0)).unwrap_or(0),
                    engine: row.get(2)?,
                    lang: row.get(3)?,
                    width: u32::try_from(row.get::<_, i64>(4)?.max(0)).unwrap_or(0),
                    height: u32::try_from(row.get::<_, i64>(5)?.max(0)).unwrap_or(0),
                    plain_text: row.get(6)?,
                    lines,
                    updated_at: parse_dt(updated_str),
                })
            },
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    /// An automatic scan may only fill an empty slot. Replacing a result requires
    /// the exact revision displayed when the user confirmed the rescan.
    pub fn save_ocr_scan(
        &self,
        page: &mut OcrPageResult,
        expected: Option<chrono::DateTime<chrono::Utc>>,
    ) -> YomiriResult<()> {
        if let Some(stamp) = expected {
            let next = stamp
                .checked_add_signed(chrono::Duration::microseconds(1))
                .ok_or_else(|| YomiriError::ParseError("Invalid scan revision".into()))?;
            page.updated_at = page.updated_at.max(next);
        }
        self.write_ocr(page, expected)
    }

    /// A stale editor may not replace a newer scan or resurrect a cleared page.
    pub fn correct_ocr_line(
        &self,
        book_id: &str,
        page_index: u32,
        line_index: usize,
        text: &str,
        expected: chrono::DateTime<chrono::Utc>,
    ) -> YomiriResult<OcrPageResult> {
        let text = text.trim();
        if text.is_empty() || text.len() > 4096 || text.chars().any(char::is_control) {
            return Err(YomiriError::ParseError("Invalid correction".into()));
        }
        let mut page = self
            .get_ocr_page(book_id, page_index)?
            .ok_or_else(|| YomiriError::StorageError("Missing page".into()))?;
        let line = page
            .lines
            .get_mut(line_index)
            .ok_or_else(|| YomiriError::ParseError("Invalid line".into()))?;
        // Legacy pages can include text without word boxes. Preserve that
        // content and refuse ambiguous replacements instead of dropping it.
        if line.text.is_empty() {
            return Err(YomiriError::ParseError("Empty OCR line".into()));
        }
        let mut offset = 0;
        let mut target = None;
        for (i, original) in page.plain_text.split_inclusive('\n').enumerate() {
            if i == line_index {
                let mut matches = original.match_indices(&line.text);
                if let Some((at, _)) = matches.next()
                    && matches.next().is_none()
                {
                    target = Some(offset + at);
                }
                break;
            }
            offset += original.len();
        }
        let start = target.ok_or_else(|| YomiriError::StorageError("Ambiguous OCR line".into()))?;
        page.plain_text
            .replace_range(start..start + line.text.len(), text);
        line.text = text.into();
        line.words.clear();
        page.updated_at = chrono::Utc::now();
        self.save_ocr_scan(&mut page, Some(expected))?;
        Ok(page)
    }

    pub fn ocr_text_bytes(&self, book_id: &str) -> YomiriResult<i64> {
        self.lock_conn()?.query_row(
            "SELECT coalesce(sum(length(cast(plain_text AS blob))+length(cast(lines_json AS blob))),0)
             FROM ocr_pages WHERE book_id=?1", [book_id], |r| r.get(0)
        ).map_err(ocr_error)
    }

    fn write_ocr(
        &self,
        page: &OcrPageResult,
        expected: Option<chrono::DateTime<chrono::Utc>>,
    ) -> YomiriResult<()> {
        if page.plain_text.trim().is_empty() {
            return Ok(());
        }
        let lines_json = serde_json::to_string(&page.lines)?;
        let updated_at = page.updated_at.to_rfc3339();
        let mut guard = self.lock_conn()?;
        let conn = guard.transaction().map_err(ocr_error)?;
        let current: Option<(String,bool)> = conn
            .query_row(
                "SELECT updated_at, trim(plain_text)='' FROM ocr_pages WHERE book_id=?1 AND page_index=?2",
                params![page.book_id, page.page_index],
                |r| Ok((r.get(0)?,r.get(1)?)),
            )
            .optional()
            .map_err(ocr_error)?;
        let matches = match (expected, current) {
            (None, None | Some((_, true))) => true,
            (Some(stamp), Some((stored, _))) => {
                chrono::DateTime::parse_from_rfc3339(&stored).is_ok_and(|v| v == stamp)
            }
            _ => false,
        };
        if !matches {
            return Err(YomiriError::StorageError("Page changed".into()));
        }
        let active:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM books WHERE id=?1 AND deleted_at IS NULL AND (page_count=0 OR page_count>?2))",params![page.book_id,page.page_index],|r|r.get(0)).map_err(ocr_error)?;
        if !active {
            return Err(YomiriError::StorageError("Missing OCR page".into()));
        }
        conn.execute(
            r#"
            INSERT INTO ocr_pages (
                book_id, page_index, engine, lang, width, height, plain_text, lines_json, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(book_id, page_index) DO UPDATE SET
                engine = excluded.engine,
                lang = excluded.lang,
                width = excluded.width,
                height = excluded.height,
                plain_text = excluded.plain_text,
                lines_json = excluded.lines_json,
                updated_at = excluded.updated_at
            "#,
            params![
                page.book_id,
                i64::from(page.page_index),
                page.engine,
                page.lang,
                i64::from(page.width),
                i64::from(page.height),
                page.plain_text,
                lines_json,
                updated_at,
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        conn.execute(
            "DELETE FROM ocr_pages_fts WHERE book_id = ?1 AND page_index = ?2",
            params![page.book_id, i64::from(page.page_index)],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        if !page.plain_text.trim().is_empty() {
            conn.execute(
                "INSERT INTO ocr_pages_fts (book_id, page_index, plain_text) VALUES (?1, ?2, ?3)",
                params![page.book_id, i64::from(page.page_index), page.plain_text],
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        }
        conn.commit().map_err(ocr_error)
    }

    pub fn list_ocr_page_indices(&self, book_id: &str) -> YomiriResult<Vec<u32>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT page_index FROM ocr_pages WHERE book_id = ?1 AND trim(plain_text)<>'' ORDER BY page_index ASC")
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![book_id], |r| r.get::<_, i64>(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let idx = r.map_err(|e| YomiriError::StorageError(e.to_string()))?;
            if let Ok(v) = u32::try_from(idx) {
                out.push(v);
            }
        }
        Ok(out)
    }

    pub fn search_ocr_pages(
        &self,
        book_id: &str,
        query: &str,
        max_results: usize,
    ) -> YomiriResult<Vec<OcrSearchHit>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let limit = max_results.clamp(1, 200);
        let conn = self.lock_conn()?;

        // Primary FTS5 query (fast for Latin/Indonesian/English words), with direct substring fallback for CJK/punctuation.
        let fts_tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(|t| t.replace('"', ""))
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{t}\"*"))
            .collect();

        let mut pages: Vec<(u32, String)> = Vec::new();
        if !fts_tokens.is_empty() {
            let fts_q = fts_tokens.join(" ");
            if let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT page_index, plain_text
                FROM ocr_pages_fts
                WHERE book_id = ?1 AND ocr_pages_fts MATCH ?2
                ORDER BY page_index ASC
                LIMIT ?3
                "#,
            ) && let Ok(rows) = stmt.query_map(params![book_id, fts_q, limit as i64], |row| {
                Ok((
                    u32::try_from(row.get::<_, i64>(0)?.max(0)).unwrap_or(0),
                    row.get::<_, String>(1)?,
                ))
            }) {
                for r in rows.flatten() {
                    pages.push(r);
                }
            }
        }

        if pages.is_empty() {
            let mut stmt = conn
                .prepare(
                    "SELECT page_index, plain_text FROM ocr_pages WHERE book_id = ?1 ORDER BY page_index ASC",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![book_id], |row| {
                    Ok((
                        u32::try_from(row.get::<_, i64>(0)?.max(0)).unwrap_or(0),
                        row.get::<_, String>(1)?,
                    ))
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let needle_lower = trimmed.to_lowercase();
            for r in rows.flatten() {
                if r.1.to_lowercase().contains(&needle_lower) {
                    pages.push(r);
                    if pages.len() >= limit {
                        break;
                    }
                }
            }
        }

        let needle_lower = trimmed.to_lowercase();
        let mut hits = Vec::new();
        for (page_index, text) in pages {
            let snippet = build_snippet(&text, &needle_lower);
            hits.push(OcrSearchHit {
                page_index,
                snippet,
            });
            if hits.len() >= limit {
                break;
            }
        }
        Ok(hits)
    }

    pub fn clear_book_ocr(&self, book_id: &str) -> YomiriResult<usize> {
        let mut guard = self.lock_conn()?;
        let conn = guard.transaction().map_err(ocr_error)?;
        conn.execute(
            "DELETE FROM ocr_pages_fts WHERE book_id = ?1",
            params![book_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let deleted = conn
            .execute("DELETE FROM ocr_pages WHERE book_id = ?1", params![book_id])
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        conn.commit().map_err(ocr_error)?;
        Ok(deleted)
    }
}

fn ocr_error(error: rusqlite::Error) -> YomiriError {
    YomiriError::StorageError(error.to_string())
}

fn build_snippet(text: &str, needle_lower: &str) -> String {
    let lower = text.to_lowercase();
    let Some(byte_pos) = lower.find(needle_lower) else {
        return text.chars().take(120).collect();
    };
    let chars: Vec<char> = text.chars().collect();
    // Case mapping can change both the UTF-8 length and character count.
    let (mut prefix_chars, mut match_chars) = (0usize, 0usize);
    let mut bytes = 0;
    for ch in &chars {
        if bytes >= byte_pos + needle_lower.len() {
            break;
        }
        if bytes < byte_pos {
            prefix_chars += 1usize;
        } else {
            match_chars += 1usize;
        }
        bytes += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
    }
    let start = prefix_chars.saturating_sub(42);
    let end = (prefix_chars + match_chars + 42).min(chars.len());
    let mut s = String::new();
    if start > 0 {
        s.push('…');
    }
    let slice: String = chars[start..end].iter().collect();
    s.push_str(&slice.split_whitespace().collect::<Vec<_>>().join(" "));
    if end < chars.len() {
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat, OcrLine, OcrPageResult, OcrWord};

    use super::*;

    #[test]
    fn snippet_survives_expanding_unicode_case_mapping() {
        let text = "İ".repeat(160) + " target";
        assert!(build_snippet(&text, "target").contains("target"));
    }

    #[test]
    fn stores_searches_clears_and_purges_ocr_pages() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Scan Manual", "Tim", "ocr-md5-1", BookFormat::Pdf);
        storage.upsert_book(&book).unwrap();

        let mut page = OcrPageResult {
            book_id: book.id.clone(),
            page_index: 2,
            engine: "windows-ocr".to_string(),
            lang: "en-US".to_string(),
            width: 1200,
            height: 1600,
            plain_text: "Arsitektur pembaca buku lokal yang cepat dan nyaman".to_string(),
            lines: vec![OcrLine {
                text: "Arsitektur pembaca buku".to_string(),
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.04,
                words: vec![OcrWord {
                    text: "Arsitektur".to_string(),
                    x: 0.1,
                    y: 0.2,
                    w: 0.15,
                    h: 0.04,
                    confidence: 1.0,
                }],
            }],
            updated_at: Utc::now(),
        };
        storage.save_ocr_scan(&mut page, None).unwrap();

        let loaded = storage.get_ocr_page(&book.id, 2).unwrap().unwrap();
        assert_eq!(loaded.plain_text, page.plain_text);
        assert_eq!(loaded.lines.len(), 1);
        assert_eq!(storage.list_ocr_page_indices(&book.id).unwrap(), vec![2]);

        let hits = storage.search_ocr_pages(&book.id, "pembaca", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 2);
        assert!(hits[0].snippet.contains("pembaca"));

        let corrected = storage
            .correct_ocr_line(&book.id, 2, 0, "Laut tropis", loaded.updated_at)
            .unwrap();
        assert!(corrected.lines[0].words.is_empty());
        assert_eq!(
            corrected.plain_text,
            "Laut tropis lokal yang cepat dan nyaman"
        );
        assert!(
            storage
                .correct_ocr_line(&book.id, 2, 0, "stale", loaded.updated_at)
                .is_err()
        );
        assert!(
            storage
                .search_ocr_pages(&book.id, "pembaca", 5)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            storage
                .search_ocr_pages(&book.id, "tropis", 5)
                .unwrap()
                .len(),
            1
        );
        assert!(storage.ocr_text_bytes(&book.id).unwrap() > 0);
        assert!(storage.save_ocr_scan(&mut page, None).is_err());
        assert!(
            storage
                .save_ocr_scan(&mut page, Some(loaded.updated_at))
                .is_err()
        );
        assert_eq!(
            storage.get_ocr_page(&book.id, 2).unwrap().unwrap(),
            corrected
        );
        let mut blank = page.clone();
        blank.plain_text.clear();
        storage
            .save_ocr_scan(&mut blank, Some(corrected.updated_at))
            .unwrap();
        assert_eq!(
            storage.get_ocr_page(&book.id, 2).unwrap().unwrap(),
            corrected
        );
        storage.lock_conn().unwrap().execute_batch("CREATE TEMP TABLE ocr_pages_fts(book_id TEXT,page_index INTEGER,plain_text TEXT CHECK(0));").unwrap();
        assert!(
            storage
                .save_ocr_scan(&mut page, Some(corrected.updated_at))
                .is_err()
        );
        assert_eq!(
            storage.get_ocr_page(&book.id, 2).unwrap().unwrap(),
            corrected
        );
        storage
            .lock_conn()
            .unwrap()
            .execute_batch("DROP TABLE temp.ocr_pages_fts")
            .unwrap();
        storage
            .save_ocr_scan(&mut page, Some(corrected.updated_at))
            .unwrap();
        assert!(page.updated_at > corrected.updated_at);
        assert!(
            storage
                .search_ocr_pages(&book.id, "tropis", 5)
                .unwrap()
                .is_empty()
        );
        storage.lock_conn().unwrap().execute_batch("CREATE TEMP TRIGGER fail_clear BEFORE DELETE ON ocr_pages BEGIN SELECT RAISE(ABORT, 'interrupted'); END;").unwrap();
        assert!(storage.clear_book_ocr(&book.id).is_err());
        let count: i64 = storage
            .lock_conn()
            .unwrap()
            .query_row("SELECT count(*) FROM ocr_pages_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        storage
            .lock_conn()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_clear")
            .unwrap();
        assert_eq!(storage.clear_book_ocr(&book.id).unwrap(), 1);
        assert_eq!(storage.ocr_text_bytes(&book.id).unwrap(), 0);
        assert!(storage.get_ocr_page(&book.id, 2).unwrap().is_none());

        let stale = page.updated_at;
        assert!(storage.save_ocr_scan(&mut page, Some(stale)).is_err());
        // Re-insert and verify purge_book cleans FTS5 too
        storage.save_ocr_scan(&mut page, None).unwrap();
        storage.purge_book(&book.id).unwrap();
        assert!(
            storage
                .search_ocr_pages(&book.id, "pembaca", 10)
                .unwrap()
                .is_empty()
        );
    }
}
