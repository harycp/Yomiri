//! Vocabulary (`vocab_words`) repository with full Delta Sync compliance
//! (strict UUIDv4 IDs, soft-delete tombstones, FTS5 search, and CSV/TSV export).

use chrono::Utc;
use haread_models::{HareadError, HareadResult, VocabQuery, VocabWord, VocabWordWithBook};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::{StorageEngine, parse_dt};

impl StorageEngine {
    /// Creates or updates a vocabulary entry (deduplicating active entries by `(book_id, lower(word))`
    /// when `id` is empty). Always ensures a valid UUIDv4 for PostgreSQL delta-sync compatibility.
    pub fn upsert_vocab_word(
        &self,
        id: Option<&str>,
        book_id: &str,
        word: &str,
        sentence: Option<&str>,
        definition: Option<&str>,
        chapter_title: Option<&str>,
    ) -> HareadResult<VocabWord> {
        let clean_word = word.trim();
        if clean_word.is_empty() {
            return Err(HareadError::ValidationError(
                "Kata tidak boleh kosong".to_string(),
            ));
        }

        let conn = self.lock_conn()?;
        let now = Utc::now();

        let existing_id: Option<(String, String)> = if let Some(raw_id) =
            id.map(str::trim).filter(|s| !s.is_empty())
        {
            conn.query_row(
                "SELECT id, created_at FROM vocab_words WHERE id = ?1",
                params![raw_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| HareadError::StorageError(e.to_string()))?
        } else {
            conn.query_row(
                "SELECT id, created_at FROM vocab_words WHERE book_id = ?1 AND lower(word) = lower(?2) AND deleted_at IS NULL LIMIT 1",
                params![book_id, clean_word],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| HareadError::StorageError(e.to_string()))?
        };

        let (final_id, created_at) = match existing_id {
            Some((eid, created_str)) => (eid, parse_dt(created_str)),
            None => {
                let candidate = id
                    .map(str::trim)
                    .filter(|s| Uuid::parse_str(s).is_ok())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                (candidate, now)
            }
        };

        let vocab = VocabWord {
            id: final_id,
            book_id: book_id.to_string(),
            user_id: None,
            word: clean_word.to_string(),
            sentence: sentence
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            definition: definition
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            chapter_title: chapter_title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            created_at,
            updated_at: now,
            deleted_at: None,
        };

        conn.execute(
            r#"
            INSERT INTO vocab_words (
                id, book_id, user_id, word, sentence, definition, chapter_title,
                created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)
            ON CONFLICT(id) DO UPDATE SET
                word = excluded.word,
                sentence = excluded.sentence,
                definition = excluded.definition,
                chapter_title = excluded.chapter_title,
                updated_at = excluded.updated_at,
                deleted_at = NULL
            "#,
            params![
                vocab.id,
                vocab.book_id,
                vocab.user_id,
                vocab.word,
                vocab.sentence,
                vocab.definition,
                vocab.chapter_title,
                vocab.created_at.to_rfc3339(),
                vocab.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;

        refresh_vocab_fts(&conn, &vocab)?;
        Ok(vocab)
    }

    /// Lists active vocabulary words enriched with source book title/author, supporting
    /// optional book filter and SQLite FTS5 prefix search.
    pub fn list_vocab_words(&self, query: &VocabQuery) -> HareadResult<Vec<VocabWordWithBook>> {
        let conn = self.lock_conn()?;
        let limit = i64::try_from(query.limit.unwrap_or(500).clamp(1, 2000)).unwrap_or(500);
        let search_trimmed = query.search.as_deref().map(str::trim).unwrap_or("");

        let mut out = Vec::new();
        if !search_trimmed.is_empty() {
            let fts_q = search_trimmed
                .split_whitespace()
                .map(|t| format!("\"{}\"*", t.replace('"', "")))
                .collect::<Vec<_>>()
                .join(" ");
            let sql = if query.book_id.is_some() {
                r#"
                SELECT v.id, v.book_id, v.user_id, v.word, v.sentence, v.definition,
                       v.chapter_title, v.created_at, v.updated_at, v.deleted_at,
                       COALESCE(b.title, 'Tanpa Judul'), COALESCE(b.author, '')
                FROM vocab_words v
                INNER JOIN vocab_words_fts f ON f.vocab_id = v.id
                LEFT JOIN books b ON b.id = v.book_id
                WHERE vocab_words_fts MATCH ?1 AND v.deleted_at IS NULL AND v.book_id = ?2
                ORDER BY bm25(vocab_words_fts), v.updated_at DESC
                LIMIT ?3
                "#
            } else {
                r#"
                SELECT v.id, v.book_id, v.user_id, v.word, v.sentence, v.definition,
                       v.chapter_title, v.created_at, v.updated_at, v.deleted_at,
                       COALESCE(b.title, 'Tanpa Judul'), COALESCE(b.author, '')
                FROM vocab_words v
                INNER JOIN vocab_words_fts f ON f.vocab_id = v.id
                LEFT JOIN books b ON b.id = v.book_id
                WHERE vocab_words_fts MATCH ?1 AND v.deleted_at IS NULL
                ORDER BY bm25(vocab_words_fts), v.updated_at DESC
                LIMIT ?2
                "#
            };
            let mut stmt = conn
                .prepare(sql)
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            let rows = if let Some(bid) = query.book_id.as_deref() {
                stmt.query_map(params![fts_q, bid, limit], map_vocab_with_book_row)
            } else {
                stmt.query_map(params![fts_q, limit], map_vocab_with_book_row)
            }
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| HareadError::StorageError(e.to_string()))?);
            }
        } else if let Some(bid) = query.book_id.as_deref() {
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT v.id, v.book_id, v.user_id, v.word, v.sentence, v.definition,
                           v.chapter_title, v.created_at, v.updated_at, v.deleted_at,
                           COALESCE(b.title, 'Tanpa Judul'), COALESCE(b.author, '')
                    FROM vocab_words v
                    LEFT JOIN books b ON b.id = v.book_id
                    WHERE v.deleted_at IS NULL AND v.book_id = ?1
                    ORDER BY v.updated_at DESC
                    LIMIT ?2
                    "#,
                )
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![bid, limit], map_vocab_with_book_row)
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| HareadError::StorageError(e.to_string()))?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT v.id, v.book_id, v.user_id, v.word, v.sentence, v.definition,
                           v.chapter_title, v.created_at, v.updated_at, v.deleted_at,
                           COALESCE(b.title, 'Tanpa Judul'), COALESCE(b.author, '')
                    FROM vocab_words v
                    LEFT JOIN books b ON b.id = v.book_id
                    WHERE v.deleted_at IS NULL
                    ORDER BY v.updated_at DESC
                    LIMIT ?1
                    "#,
                )
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map(params![limit], map_vocab_with_book_row)
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| HareadError::StorageError(e.to_string()))?);
            }
        }

        Ok(out)
    }

    /// Soft-deletes a vocabulary word (preserving tombstone `deleted_at` for Delta Sync).
    pub fn delete_vocab_word(&self, vocab_id: &str) -> HareadResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE vocab_words SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, vocab_id],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        conn.execute(
            "DELETE FROM vocab_words_fts WHERE vocab_id = ?1",
            params![vocab_id],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(())
    }
}

pub(crate) fn refresh_vocab_fts(conn: &Connection, vocab: &VocabWord) -> HareadResult<()> {
    conn.execute(
        "DELETE FROM vocab_words_fts WHERE vocab_id = ?1",
        params![vocab.id],
    )
    .map_err(|e| HareadError::StorageError(e.to_string()))?;
    if vocab.deleted_at.is_none() {
        conn.execute(
            "INSERT INTO vocab_words_fts (vocab_id, book_id, word, sentence, definition) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                vocab.id,
                vocab.book_id,
                vocab.word,
                vocab.sentence.as_deref().unwrap_or(""),
                vocab.definition.as_deref().unwrap_or(""),
            ],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
    }
    Ok(())
}

fn map_vocab_with_book_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VocabWordWithBook> {
    let vocab = VocabWord {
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
    };
    Ok(VocabWordWithBook {
        vocab,
        book_title: row.get(10)?,
        book_author: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use haread_models::{Book, BookFormat};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn creates_searches_and_soft_deletes_vocab_words_with_fts5() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Bumi Manusia", "Pramoedya", "md5-bm", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();

        let w1 = storage
            .upsert_vocab_word(
                None,
                &book.id,
                "serendipitas",
                Some("Sebuah serendipitas yang indah."),
                Some("Keberuntungan yang ditemukan secara tidak sengaja."),
                Some("Bab 1"),
            )
            .unwrap();
        assert!(Uuid::parse_str(&w1.id).is_ok());

        let found = storage
            .list_vocab_words(&VocabQuery {
                search: Some("keberuntungan".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].vocab.word, "serendipitas");
        assert_eq!(found[0].book_title, "Bumi Manusia");

        storage.delete_vocab_word(&w1.id).unwrap();
        let after = storage.list_vocab_words(&VocabQuery::default()).unwrap();
        assert!(after.is_empty());
    }
}
