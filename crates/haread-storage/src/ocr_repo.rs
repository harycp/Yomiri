//! Local SQLite + FTS5 cache repository for per-page offline OCR results.

use haread_models::{HareadError, HareadResult, OcrLine, OcrPageResult};
use rusqlite::{OptionalExtension, params};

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
    ) -> HareadResult<Option<OcrPageResult>> {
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
        .map_err(|e| HareadError::StorageError(e.to_string()))
    }

    pub fn upsert_ocr_page(&self, page: &OcrPageResult) -> HareadResult<()> {
        let lines_json = serde_json::to_string(&page.lines)?;
        let updated_at = page.updated_at.to_rfc3339();
        let conn = self.lock_conn()?;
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
        .map_err(|e| HareadError::StorageError(e.to_string()))?;

        conn.execute(
            "DELETE FROM ocr_pages_fts WHERE book_id = ?1 AND page_index = ?2",
            params![page.book_id, i64::from(page.page_index)],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;

        if !page.plain_text.trim().is_empty() {
            conn.execute(
                "INSERT INTO ocr_pages_fts (book_id, page_index, plain_text) VALUES (?1, ?2, ?3)",
                params![page.book_id, i64::from(page.page_index), page.plain_text],
            )
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        }
        Ok(())
    }

    pub fn list_ocr_page_indices(&self, book_id: &str) -> HareadResult<Vec<u32>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT page_index FROM ocr_pages WHERE book_id = ?1 ORDER BY page_index ASC")
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![book_id], |r| r.get::<_, i64>(0))
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let idx = r.map_err(|e| HareadError::StorageError(e.to_string()))?;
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
    ) -> HareadResult<Vec<OcrSearchHit>> {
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
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![book_id], |row| {
                    Ok((
                        u32::try_from(row.get::<_, i64>(0)?.max(0)).unwrap_or(0),
                        row.get::<_, String>(1)?,
                    ))
                })
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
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

    pub fn clear_book_ocr(&self, book_id: &str) -> HareadResult<usize> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM ocr_pages_fts WHERE book_id = ?1",
            params![book_id],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        let deleted = conn
            .execute("DELETE FROM ocr_pages WHERE book_id = ?1", params![book_id])
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(deleted)
    }
}

fn build_snippet(text: &str, needle_lower: &str) -> String {
    let lower = text.to_lowercase();
    let Some(byte_pos) = lower.find(needle_lower) else {
        return text.chars().take(120).collect();
    };
    let chars: Vec<char> = text.chars().collect();
    let prefix_chars = lower[..byte_pos].chars().count();
    let match_chars = needle_lower.chars().count();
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
    use haread_models::{Book, BookFormat, OcrLine, OcrPageResult, OcrWord};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn stores_searches_clears_and_purges_ocr_pages() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Scan Manual", "Tim", "ocr-md5-1", BookFormat::Pdf);
        storage.upsert_book(&book).unwrap();

        let page = OcrPageResult {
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
        storage.upsert_ocr_page(&page).unwrap();

        let loaded = storage.get_ocr_page(&book.id, 2).unwrap().unwrap();
        assert_eq!(loaded.plain_text, page.plain_text);
        assert_eq!(loaded.lines.len(), 1);
        assert_eq!(storage.list_ocr_page_indices(&book.id).unwrap(), vec![2]);

        let hits = storage.search_ocr_pages(&book.id, "pembaca", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 2);
        assert!(hits[0].snippet.contains("pembaca"));

        assert_eq!(storage.clear_book_ocr(&book.id).unwrap(), 1);
        assert!(storage.get_ocr_page(&book.id, 2).unwrap().is_none());

        // Re-insert and verify purge_book cleans FTS5 too
        storage.upsert_ocr_page(&page).unwrap();
        storage.purge_book(&book.id).unwrap();
        assert!(
            storage
                .search_ocr_pages(&book.id, "pembaca", 10)
                .unwrap()
                .is_empty()
        );
    }
}
