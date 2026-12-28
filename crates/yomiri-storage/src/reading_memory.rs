//! Local editing state and bounded reading history, independent of sync and manual bookmarks.
use crate::StorageEngine;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use yomiri_models::{
    HighlightStyle, NoteContentFormat, ReadingProgress, YomiriError, YomiriResult,
};

#[derive(Serialize, Deserialize)]
pub struct NoteDraft {
    pub note_content: String,
    pub content_format: NoteContentFormat,
    pub highlight_style: HighlightStyle,
    pub color_hex: String,
    pub tags: Vec<String>,
}

fn storage_error(e: rusqlite::Error) -> YomiriError {
    YomiriError::StorageError(e.to_string())
}

impl StorageEngine {
    pub fn note_draft(&self, id: &str) -> YomiriResult<Option<NoteDraft>> {
        let payload: Option<String> = self.lock_conn()?.query_row(
            "SELECT payload FROM note_drafts JOIN notes ON notes.id=note_id WHERE note_id=? AND notes.deleted_at IS NULL",
            [id], |row| row.get(0),
        ).optional().map_err(storage_error)?;
        Ok(payload
            .map(|json| serde_json::from_str(&json))
            .transpose()?)
    }

    pub fn set_note_draft(&self, id: &str, draft: Option<&NoteDraft>) -> YomiriResult<()> {
        let conn = self.lock_conn()?;
        if let Some(draft) = draft {
            let json = serde_json::to_string(draft)?;
            if json.len() > 1024 * 1024 || draft.content_format == NoteContentFormat::InkSvg {
                return Err(YomiriError::ValidationError(
                    "Draf tidak valid atau melebihi 1 MB.".into(),
                ));
            }
            if conn.execute(
                "INSERT INTO note_drafts SELECT id, ?2 FROM notes WHERE id=?1 AND deleted_at IS NULL
                 ON CONFLICT(note_id) DO UPDATE SET payload=excluded.payload",
                params![id, json],
            ).map_err(storage_error)? == 0 {
                return Err(YomiriError::NotFound("Catatan tidak ditemukan.".into()));
            }
        } else {
            conn.execute("DELETE FROM note_drafts WHERE note_id=?", [id])
                .map_err(storage_error)?;
        }
        Ok(())
    }

    /// Record a session boundary, never a stream of scroll events.
    pub fn remember_position(&self, p: &ReadingProgress) -> YomiriResult<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(storage_error)?;
        let location =
            serde_json::to_string(&(p.chapter_index, p.page, &p.xpath, &p.snippet_text))?;
        tx.execute(
            "INSERT OR REPLACE INTO resume_history(book_id,location,payload) VALUES(?,?,?)",
            params![p.book_id, location, serde_json::to_string(p)?],
        )
        .map_err(storage_error)?;
        tx.execute(
            "DELETE FROM resume_history WHERE book_id=?1 AND seq NOT IN
            (SELECT seq FROM resume_history WHERE book_id=?1 ORDER BY seq DESC LIMIT 20)",
            [&p.book_id],
        )
        .map_err(storage_error)?;
        tx.commit().map_err(storage_error)
    }

    pub fn resume_points(&self, book: &str) -> YomiriResult<Vec<ReadingProgress>> {
        let conn = self.lock_conn()?;
        let mut query = conn
            .prepare(
                "SELECT payload FROM resume_history WHERE book_id=? ORDER BY seq DESC LIMIT 20",
            )
            .map_err(storage_error)?;
        let rows = query
            .query_map([book], |row| row.get::<_, String>(0))
            .map_err(storage_error)?;
        rows.map(|row| Ok(serde_json::from_str(&row.map_err(storage_error)?)?))
            .collect()
    }
}
