//! Optional full-text index of the original digital text. OCR and annotations
//! are read separately from their authoritative tables, including after edits.
use crate::{StorageEngine, reading_activity::db, space};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use yomiri_models::{YomiriError, YomiriResult};

pub const MAX_SECTION: usize = 4 * 1024 * 1024;
pub const MAX_BOOK: u64 = 64 * 1024 * 1024;
#[derive(Serialize, Default)]
pub struct IndexUsage {
    pub sections: u32,
    pub bytes: i64,
    pub ocr_bytes: i64,
}
#[derive(Serialize)]
pub struct PackageUsage {
    pub id: String,
    pub title: String,
    pub usage: IndexUsage,
}
#[derive(Default)]
pub struct ChapterSource {
    pub digital: Option<String>,
    pub ocr: Option<String>,
    pub annotations: Vec<(String, String, String)>,
}

impl StorageEngine {
    pub fn index_usage(&self, book: &str) -> YomiriResult<IndexUsage> {
        let conn = self.lock_conn()?;
        conn.query_row("SELECT count(*),coalesce(sum(bytes),0),
     (SELECT coalesce(sum(length(cast(plain_text AS blob))+length(cast(lines_json AS blob))),0) FROM ocr_pages WHERE book_id=?1)
     FROM reader_sections WHERE book_id=?1",[book],|r|Ok(IndexUsage{sections:r.get(0)?,bytes:r.get(1)?,ocr_bytes:r.get(2)?})).map_err(db)
    }

    pub fn reader_packages(&self) -> YomiriResult<Vec<PackageUsage>> {
        let conn = self.lock_conn()?;
        let mut stmt=conn.prepare("WITH idx AS (SELECT book_id,count(*) n,sum(bytes) size FROM reader_sections GROUP BY book_id),
   ocr AS (SELECT book_id,sum(length(cast(plain_text AS blob))+length(cast(lines_json AS blob))) size FROM ocr_pages GROUP BY book_id)
   SELECT b.id,b.title,coalesce(idx.n,0),coalesce(idx.size,0),coalesce(ocr.size,0) FROM books b LEFT JOIN idx ON b.id=idx.book_id LEFT JOIN ocr ON b.id=ocr.book_id
   WHERE idx.n>0 OR ocr.size>0 ORDER BY b.title COLLATE NOCASE").map_err(db)?;
        stmt.query_map([], |r| {
            Ok(PackageUsage {
                id: r.get(0)?,
                title: r.get(1)?,
                usage: IndexUsage {
                    sections: r.get(2)?,
                    bytes: r.get(3)?,
                    ocr_bytes: r.get(4)?,
                },
            })
        })
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)
    }

    pub fn remove_reader_index(&self, book: &str) -> YomiriResult<()> {
        self.lock_conn()?
            .execute("DELETE FROM reader_sections WHERE book_id=?1", [book])
            .map_err(db)?;
        Ok(())
    }

    /// Commit complete batches only. A cancelled build can resume without rewriting earlier pages.
    pub fn index_sections(&self, book: &str, rows: &[(u32, String)]) -> YomiriResult<()> {
        let bytes = rows.iter().map(|(_, s)| s.len() as u64).sum::<u64>();
        if rows.len() > 64 || rows.iter().any(|(_, s)| s.len() > MAX_SECTION) || bytes > MAX_BOOK {
            return Err(YomiriError::ValidationError("Bagian terlalu besar".into()));
        }
        space::ensure(
            self.vault().root(),
            bytes.saturating_mul(12).saturating_add(1024 * 1024),
        )?;
        let mut guard = self.lock_conn()?;
        let tx = guard.transaction().map_err(db)?;
        let used: i64 = tx
            .query_row(
                "SELECT coalesce(sum(bytes),0) FROM reader_sections WHERE book_id=?1",
                [book],
                |r| r.get(0),
            )
            .map_err(db)?;
        if used.unsigned_abs().saturating_add(bytes) > MAX_BOOK {
            return Err(YomiriError::ValidationError(
                "Batas indeks buku tercapai".into(),
            ));
        }
        for (i, text) in rows {
            tx.execute("INSERT OR IGNORE INTO reader_sections(book_id,chapter,body,bytes) VALUES(?1,?2,?3,?4)",params![book,i,text,text.len() as i64]).map_err(db)?;
        }
        tx.commit().map_err(db)
    }

    pub fn indexed_chapters(&self, book: &str, start: u32, end: u32) -> YomiriResult<Vec<u32>> {
        let conn = self.lock_conn()?;
        let mut stmt=conn.prepare("SELECT chapter FROM reader_sections WHERE book_id=?1 AND chapter BETWEEN ?2 AND ?3 ORDER BY chapter").map_err(db)?;
        stmt.query_map(params![book, start, end], |r| r.get(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
    }

    /// Query the presence of OCR once per batch, including only eligible pages.
    pub fn recognized_range(&self, book: &str, start: u32, end: u32) -> YomiriResult<Vec<u32>> {
        let conn = self.lock_conn()?;
        let mut stmt=conn.prepare_cached("SELECT page_index FROM ocr_pages WHERE book_id=?1 AND page_index BETWEEN ?2 AND ?3 ORDER BY page_index").map_err(db)?;
        stmt.query_map(params![book, start, end], |row| row.get(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
    }

    /// For literal phrases, use FTS only to skip impossible matches. The final
    /// matcher always checks the actual text, just like the unindexed path.
    pub fn phrase_candidates(
        &self,
        book: &str,
        start: u32,
        end: u32,
        phrase: &str,
    ) -> YomiriResult<Vec<u32>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT s.chapter FROM reader_sections_fts f CROSS JOIN reader_sections s ON f.rowid=s.id
     WHERE reader_sections_fts MATCH ?1 AND s.book_id=?2 AND s.chapter BETWEEN ?3 AND ?4",
            )
            .map_err(db)?;
        let literal = format!("\"{}\"", phrase.replace('"', "\"\""));
        stmt.query_map(params![literal, book, start, end], |r| r.get(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
    }

    pub fn chapter_source(
        &self,
        book: &str,
        index: u32,
        digital: bool,
        ocr: bool,
        annotations: bool,
    ) -> YomiriResult<ChapterSource> {
        let conn = self.lock_conn()?;
        let mut source = ChapterSource::default();
        if digital {
            source.digital = conn
                .query_row(
                    "SELECT body FROM reader_sections WHERE book_id=?1 AND chapter=?2",
                    params![book, index],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?;
        }
        if ocr {
            source.ocr = conn
                .query_row(
                    "SELECT plain_text FROM ocr_pages WHERE book_id=?1 AND page_index=?2",
                    params![book, index],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?;
        }
        if annotations {
            let mut stmt=conn.prepare("SELECT id,quote_text,note_content FROM notes WHERE book_id=?1 AND chapter_index=?2 AND deleted_at IS NULL AND content_format!='ink_svg' ORDER BY updated_at DESC").map_err(db)?;
            source.annotations = stmt
                .query_map(params![book, index], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .map_err(db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db)?;
        }
        Ok(source)
    }
}

impl StorageEngine {
    pub fn word_model(&self) -> YomiriResult<Option<(String, Vec<u8>)>> {
        self.lock_conn()?
            .query_row(
                "SELECT digest,data FROM reader_model WHERE id=1 AND length(data)<=16777216",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(db)
    }
    pub fn word_model_size(&self) -> YomiriResult<i64> {
        self.lock_conn()?
            .query_row(
                "SELECT coalesce(max(length(data)),0) FROM reader_model",
                [],
                |row| row.get(0),
            )
            .map_err(db)
    }
    pub fn set_word_model(&self, model: Option<(&str, &[u8])>) -> YomiriResult<()> {
        if let Some((hash, data)) = model {
            space::ensure(self.vault().root(), data.len() as u64 * 3)?;
            self.lock_conn()?.execute("INSERT INTO reader_model(id,digest,data) VALUES(1,?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data,digest=excluded.digest",params![hash,data]).map_err(db)?;
        } else {
            self.lock_conn()?
                .execute("DELETE FROM reader_model", [])
                .map_err(db)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yomiri_models::{Book, BookFormat};
    #[test]
    fn failed_replacement_preserves_the_installed_package() {
        let tmp = tempfile::tempdir().unwrap();
        let db = StorageEngine::open_in_vault(tmp.path()).unwrap();
        let original = "a".repeat(64);
        db.set_word_model(Some((&original, b"original"))).unwrap();
        assert!(db.set_word_model(Some(("short", b"bad"))).is_err());
        assert_eq!(
            db.word_model().unwrap(),
            Some((original, b"original".to_vec()))
        );
        let updated = "b".repeat(64);
        db.set_word_model(Some((&updated, b"new"))).unwrap();
        assert_eq!(db.word_model_size().unwrap(), 3);
        assert_eq!(db.word_model().unwrap(), Some((updated, b"new".to_vec())));
        db.set_word_model(None).unwrap();
        assert!(db.word_model().unwrap().is_none());
        assert_eq!(db.word_model_size().unwrap(), 0);
    }
    #[test]
    fn index_is_optional_isolated_and_disposable() {
        let tmp = tempfile::tempdir().unwrap();
        let db = StorageEngine::open_in_vault(tmp.path()).unwrap();
        let a = Book::new("A", "A", "aaa", BookFormat::Epub);
        let b = Book::new("B", "B", "bbb", BookFormat::Epub);
        for book in [&a, &b] {
            db.upsert_book(book).unwrap();
            db.index_sections(
                &book.id,
                &[(0, "One \"quote\"".into()), (1, "Later".into())],
            )
            .unwrap();
        }
        assert_eq!(db.phrase_candidates(&a.id, 0, 1, "\"quote\"").unwrap(), [0]);
        assert!(
            db.phrase_candidates(&a.id, 0, 0, "later")
                .unwrap()
                .is_empty()
        );
        assert!(
            db.index_sections(&a.id, &[(2, "ok".into()), (3, "x".repeat(MAX_SECTION + 1))])
                .is_err()
        );
        assert_eq!(db.index_usage(&a.id).unwrap().sections, 2);
        db.remove_reader_index(&a.id).unwrap();
        assert!(db.get_book(&a.id).unwrap().is_some());
        assert_eq!(db.reader_packages().unwrap().len(), 1);
        assert_eq!(db.phrase_candidates(&b.id, 0, 1, "later").unwrap(), [1]);
        db.purge_book(&b.id).unwrap();
        assert_eq!(db.index_usage(&b.id).unwrap().sections, 0);
        assert!(db.reader_packages().unwrap().is_empty());
    }
}
