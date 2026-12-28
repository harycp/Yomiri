//! Per-pass progress and idempotent, cumulative foreground activity segments.
use chrono::{NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
use yomiri_models::{ReadingActivity, ReadingCycle, ReadingProgress, YomiriError, YomiriResult};

use crate::{StorageEngine, map_progress_row, parse_dt};

pub(crate) fn db(e: rusqlite::Error) -> YomiriError {
    YomiriError::StorageError(e.to_string())
}

pub(crate) fn map_cycle(r: &rusqlite::Row<'_>) -> rusqlite::Result<ReadingCycle> {
    Ok(ReadingCycle {
        book_id: r.get("book_id")?,
        id: r.get("cycle_id")?,
        started_at: r.get::<_, Option<String>>("started_at")?.map(parse_dt),
        finished_at: r.get::<_, Option<String>>("finished_at")?.map(parse_dt),
        furthest_percentage: r.get("furthest_percentage")?,
        updated_at: parse_dt(r.get("cycle_updated")?),
    })
}

pub(crate) fn merge_cycle(conn: &Connection, c: &ReadingCycle) -> YomiriResult<()> {
    if !(0.0..=100.0).contains(&c.furthest_percentage) || c.id.is_empty() || c.id.len() > 128 {
        return Err(YomiriError::ParseError("Progres tidak valid.".into()));
    }
    conn.execute("INSERT INTO book_reading_cycles
        (book_id,id,started_at,finished_at,furthest_percentage,updated_at)
        VALUES (?1,?2,?3,?4,?5,?6)
        ON CONFLICT(book_id,id) DO UPDATE SET
        started_at=CASE WHEN started_at IS NULL OR excluded.started_at IS NULL THEN NULL
                        ELSE min(started_at,excluded.started_at) END,
        finished_at=coalesce(min(finished_at,excluded.finished_at),finished_at,excluded.finished_at),
        furthest_percentage=max(furthest_percentage,excluded.furthest_percentage),
        updated_at=max(updated_at,excluded.updated_at)",
        params![
            c.book_id,
            c.id,
            c.started_at.map(|v|v.to_rfc3339()),
            c.finished_at.map(|v|v.to_rfc3339()),
            c.furthest_percentage,
            c.updated_at.to_rfc3339(),
        ],
    ).map_err(db)?;
    Ok(())
}

fn put_position(conn: &Connection, progress: &ReadingProgress, cycle_id: &str) -> YomiriResult<()> {
    if !(0.0..=100.0).contains(&progress.percentage)
        || progress.chapter_index < 0
        || progress.page < 0
    {
        return Err(YomiriError::ParseError("Posisi tidak valid.".into()));
    }
    conn.execute(
            r#"
            INSERT INTO reading_progress (
                book_id, user_id, cfi, xpath, chapter_index, chapter_href,
                chapter_title, percentage, page, snippet_text, device_id, updated_at, deleted_at, cycle_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            ON CONFLICT(book_id) DO UPDATE SET
                cycle_id = excluded.cycle_id,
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
                cycle_id,
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    Ok(())
}

pub(crate) fn import_position(conn: &Connection, p: &ReadingProgress) -> YomiriResult<()> {
    let mut cycle = p.cycle.clone().unwrap_or_else(|| ReadingCycle {
        book_id: p.book_id.clone(),
        id: "first".into(),
        started_at: None,
        finished_at: (p.percentage >= 99.5).then_some(p.updated_at),
        furthest_percentage: p.percentage,
        updated_at: p.updated_at,
    });
    cycle.book_id.clone_from(&p.book_id);
    if p.deleted_at.is_none() {
        merge_cycle(conn, &cycle)?;
    }
    put_position(conn, p, &cycle.id)
}

impl StorageEngine {
    /// Read and advance the current cycle under the same lock as the resume pointer.
    pub fn save_reading_progress(&self, progress: &ReadingProgress) -> YomiriResult<()> {
        self.write_progress(progress, false)
    }

    fn write_progress(&self, p: &ReadingProgress, finish: bool) -> YomiriResult<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db)?;
        let old = tx
            .query_row(
                "SELECT * FROM reading_state WHERE book_id=?1",
                [&p.book_id],
                map_progress_row,
            )
            .optional()
            .map_err(db)?;
        let mut current = if finish {
            old.clone()
                .filter(|v| v.deleted_at.is_none())
                .unwrap_or_else(|| p.clone())
        } else {
            p.clone()
        };
        current.updated_at = p.updated_at;
        let mut cycle = old
            .as_ref()
            .filter(|v| v.deleted_at.is_none())
            .and_then(|v| v.cycle.clone())
            .unwrap_or_else(|| ReadingCycle {
                id: if old.is_none() {
                    "first".into()
                } else {
                    Uuid::new_v4().to_string()
                },
                book_id: p.book_id.clone(),
                started_at: Some(p.updated_at),
                finished_at: None,
                furthest_percentage: 0.0,
                updated_at: p.updated_at,
            });
        if finish && cycle.finished_at.is_none() {
            cycle.finished_at = Some(p.updated_at);
        }
        cycle.furthest_percentage = cycle.furthest_percentage.max(current.percentage);
        cycle.updated_at = p.updated_at;
        merge_cycle(&tx, &cycle)?;
        put_position(&tx, &current, &cycle.id)?;
        if !finish
            && old.as_ref().is_none_or(|v| {
                v.deleted_at.is_some()
                    || v.chapter_index != p.chapter_index
                    || v.page != p.page
                    || v.percentage.floor() != p.percentage.floor()
            })
        {
            tx.execute("INSERT INTO reading_progress_history(book_id,cycle_id,chapter_index,page,percentage,recorded_at)
                VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    p.book_id,
                    cycle.id,
                    p.chapter_index,
                    p.page,
                    p.percentage,
                    p.updated_at.to_rfc3339(),
                ],
            ).map_err(db)?;
            tx.execute("DELETE FROM reading_progress_history WHERE book_id=?1 AND seq <=
                (SELECT seq FROM reading_progress_history WHERE book_id=?1 ORDER BY seq DESC LIMIT 1 OFFSET 512)",[&p.book_id]).map_err(db)?;
        }
        tx.commit().map_err(db)
    }

    pub fn mark_book_status(&self, book_id: &str, status: &str) -> YomiriResult<()> {
        match status {
            "finished" => self.write_progress(
                &ReadingProgress {
                    book_id: book_id.into(),
                    cycle: None,
                    user_id: None,
                    cfi: None,
                    xpath: None,
                    chapter_index: 0,
                    chapter_href: None,
                    chapter_title: None,
                    percentage: 0.0,
                    page: 0,
                    snippet_text: None,
                    device_id: Some(self.get_or_create_device_id()?),
                    updated_at: Utc::now(),
                    deleted_at: None,
                },
                true,
            ),
            "unread" | "reread" => {
                self.lock_conn()?
                    .execute(
                        "UPDATE reading_progress SET deleted_at=?2,updated_at=?2 WHERE book_id=?1",
                        params![book_id, Utc::now().to_rfc3339()],
                    )
                    .map_err(db)?;
                Ok(())
            }
            _ => Err(YomiriError::ParseError("Status buku tidak valid.".into())),
        }
    }
}

pub(crate) fn merge_activity(conn: &Connection, a: &ReadingActivity) -> YomiriResult<()> {
    if Uuid::parse_str(&a.id).is_err()
        || a.device_id.is_empty()
        || a.device_id.len() > 128
        || a.platform.len() > 32
        || a.date_ymd.len() != 10
        || NaiveDate::parse_from_str(&a.date_ymd, "%Y-%m-%d").is_err()
        || a.updated_at < a.started_at
        || (a.updated_at - a.started_at).num_hours() > 26
        || ![a.reading_ms, a.study_ms, a.listening_ms]
            .iter()
            .all(|v| (0..=93_600_000).contains(v))
        || a.reading_ms + a.study_ms + a.listening_ms
            > (a.updated_at - a.started_at).num_milliseconds() + 1
        || !(0.0..=100.0).contains(&a.start_percentage)
        || !(0.0..=100.0).contains(&a.end_percentage)
    {
        return Err(YomiriError::ParseError("Sesi baca tidak valid.".into()));
    }
    conn.execute(
        "INSERT INTO reading_session_events
        (book_id,id,date_ymd,started_at,updated_at,reading_ms,listening_ms,study_ms,
         start_percentage,end_percentage,device_id,platform)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
        ON CONFLICT(book_id,id) DO UPDATE SET
        updated_at=excluded.updated_at,reading_ms=excluded.reading_ms,
        listening_ms=excluded.listening_ms,study_ms=excluded.study_ms,
        end_percentage=excluded.end_percentage
        WHERE excluded.reading_ms>=reading_ms AND excluded.study_ms>=study_ms
        AND excluded.listening_ms>=listening_ms AND excluded.started_at=started_at
        AND excluded.device_id=device_id AND excluded.date_ymd=date_ymd",
        params![
            a.book_id,
            a.id,
            a.date_ymd,
            a.started_at.to_rfc3339(),
            a.updated_at.to_rfc3339(),
            a.reading_ms,
            a.listening_ms,
            a.study_ms,
            a.start_percentage,
            a.end_percentage,
            a.device_id,
            a.platform
        ],
    )
    .map_err(db)?;
    Ok(())
}

impl StorageEngine {
    /// Only use sustained, forward, unassisted sessions. A median limits the effect
    /// of a short skip or a long page, and old daily totals are never sampled.
    pub fn recent_reading_pace(&self, book_id: &str) -> YomiriResult<Option<f64>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT (end_percentage-start_percentage)*1000.0/reading_ms
             FROM reading_session_events
             WHERE book_id=?1 AND reading_ms>=30000 AND listening_ms=0 AND study_ms=0
               AND end_percentage-start_percentage BETWEEN 0.05 AND 20
             ORDER BY updated_at DESC LIMIT 15",
            )
            .map_err(db)?;
        let mut speeds = stmt
            .query_map([book_id], |r| r.get::<_, f64>(0))
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        if speeds.len() < 3 {
            return Ok(None);
        }
        speeds.sort_by(f64::total_cmp);
        let mid = speeds.len() / 2;
        Ok(Some((speeds[mid] + speeds[(speeds.len() - 1) / 2]) / 2.0))
    }

    pub fn record_reading_activity(&self, a: ReadingActivity) -> YomiriResult<()> {
        self.record_layout_activity(a, None)
    }
    pub fn record_layout_activity(
        &self,
        mut a: ReadingActivity,
        layout: Option<String>,
    ) -> YomiriResult<()> {
        a.device_id = self.get_or_create_device_id()?;
        a.platform = std::env::consts::OS.to_string();
        let conn = self.lock_conn()?;
        merge_activity(&conn, &a)?;
        if let Some(layout) = layout.filter(|s| s.len() <= 128) {
            conn.execute("INSERT INTO discovery_layout VALUES(?,?,?) ON CONFLICT(book_id,event) DO UPDATE SET layout='' WHERE layout<>excluded.layout",params![a.book_id,a.id,layout]).map_err(db)?;
        }
        Ok(())
    }
}

pub(crate) fn export_activity(
    conn: &Connection,
    book: Option<&str>,
    since: Option<chrono::DateTime<Utc>>,
) -> YomiriResult<(Vec<ReadingActivity>, Vec<ReadingCycle>)> {
    let mut events = vec![];
    let mut cycles = vec![];
    let cutoff = since.map(|t| t.to_rfc3339());
    let mut stmt = conn
        .prepare(
            "SELECT * FROM reading_session_events WHERE (?1 IS NULL OR book_id=?1)
        AND (?2 IS NULL OR updated_at>=substr(?2,1,19))",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map(params![book, cutoff], |r| {
            Ok(ReadingActivity {
                book_id: r.get("book_id")?,
                id: r.get("id")?,
                date_ymd: r.get("date_ymd")?,
                started_at: parse_dt(r.get("started_at")?),
                updated_at: parse_dt(r.get("updated_at")?),
                reading_ms: r.get("reading_ms")?,
                listening_ms: r.get("listening_ms")?,
                study_ms: r.get("study_ms")?,
                start_percentage: r.get("start_percentage")?,
                end_percentage: r.get("end_percentage")?,
                device_id: r.get("device_id")?,
                platform: r.get("platform")?,
            })
        })
        .map_err(db)?;
    for row in rows {
        let a = row.map_err(db)?;
        if since.is_none_or(|t| a.updated_at > t) {
            events.push(a);
        }
    }
    let mut stmt = conn
        .prepare(
            "SELECT *,id AS cycle_id,updated_at AS cycle_updated FROM book_reading_cycles
        WHERE (?1 IS NULL OR book_id=?1)",
        )
        .map_err(db)?;
    for row in stmt.query_map([book], map_cycle).map_err(db)? {
        let c = row.map_err(db)?;
        if since.is_none_or(|t| c.updated_at > t) {
            cycles.push(c);
        }
    }
    Ok((events, cycles))
}

#[cfg(test)]
pub(crate) fn sample_activity(book: &str) -> ReadingActivity {
    let start = Utc::now() - chrono::Duration::seconds(60);
    ReadingActivity {
        book_id: book.into(),
        id: Uuid::new_v4().to_string(),
        date_ymd: "2026-12-28".into(),
        started_at: start,
        updated_at: start + chrono::Duration::seconds(50),
        reading_ms: 30_000,
        listening_ms: 10_000,
        study_ms: 10_000,
        start_percentage: 1.5,
        end_percentage: 5.0,
        device_id: "desktop".into(),
        platform: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat, ConflictStrategy};

    #[test]
    fn positions_do_not_complete_a_book_and_reread_retains_the_completed_pass() {
        let dir = tempdir().unwrap();
        let store = StorageEngine::open_in_vault(dir.path()).unwrap();
        let b = Book::new("Book", "Author", "one", BookFormat::Pdf);
        store.upsert_book(&b).unwrap();
        let mut p = ReadingProgress {
            book_id: b.id.clone(),
            cycle: None,
            user_id: None,
            cfi: None,
            xpath: None,
            chapter_index: 119,
            chapter_href: None,
            chapter_title: None,
            percentage: 100.0,
            page: 120,
            snippet_text: None,
            device_id: None,
            updated_at: Utc::now(),
            deleted_at: None,
        };
        store.save_reading_progress(&p).unwrap();
        assert_eq!(
            store
                .get_reading_stats(&chrono::Local::now().date_naive().to_string(), 7, None)
                .unwrap()
                .books_finished,
            0
        );
        p.page = 30;
        p.chapter_index = 29;
        p.percentage = 25.0;
        store.save_reading_progress(&p).unwrap();
        store.mark_book_status(&b.id, "finished").unwrap();
        let saved = store.get_reading_progress(&b.id).unwrap().unwrap();
        assert_eq!(saved.page, 30);
        assert!((saved.percentage - 25.0).abs() < 0.001);
        let cycle = saved.cycle.unwrap();
        assert!((cycle.furthest_percentage - 100.0).abs() < 0.001);
        assert!(cycle.finished_at.is_some());
        assert_eq!(
            store
                .get_reading_stats(&chrono::Local::now().date_naive().to_string(), 7, None)
                .unwrap()
                .books_finished,
            1
        );
        store.mark_book_status(&b.id, "reread").unwrap();
        assert!(store.get_reading_progress(&b.id).unwrap().is_none());
        store.save_reading_progress(&p).unwrap();
        let reopened = StorageEngine::open_in_vault(dir.path()).unwrap();
        let next = reopened
            .get_reading_progress(&b.id)
            .unwrap()
            .unwrap()
            .cycle
            .unwrap();
        assert_ne!(cycle.id, next.id);
        assert!(next.finished_at.is_none());
        assert!((next.furthest_percentage - 25.0).abs() < 0.001);
        let passes = reopened
            .export_sync_delta_since(None)
            .unwrap()
            .reading_cycles;
        assert_eq!(passes.len(), 2);
        assert!(passes.contains(&cycle));
        let other_dir = tempdir().unwrap();
        let other = StorageEngine::open_in_vault(other_dir.path()).unwrap();
        let delta = reopened.export_sync_delta_since(None).unwrap();
        for _ in 0..2 {
            other
                .apply_remote_sync_delta(&delta, ConflictStrategy::LastWriteWins)
                .unwrap();
        }
        assert_eq!(
            other.get_reading_progress(&b.id).unwrap().unwrap().cycle,
            Some(next)
        );
        assert_eq!(
            other
                .export_sync_delta_since(None)
                .unwrap()
                .reading_cycles
                .len(),
            2
        );
    }

    #[test]
    fn pace_requires_three_sustained_samples_and_ignores_outliers() {
        let dir = tempdir().unwrap();
        let store = StorageEngine::open_in_vault(dir.path()).unwrap();
        let b = Book::new("Book", "Author", "one", BookFormat::Pdf);
        store.upsert_book(&b).unwrap();
        for delta in [1.0, 19.0, 1.5] {
            assert!(store.recent_reading_pace(&b.id).unwrap().is_none());
            let mut row = sample_activity(&b.id);
            row.listening_ms = 0;
            row.study_ms = 0;
            row.end_percentage = row.start_percentage + delta;
            store.record_reading_activity(row).unwrap();
        }
        assert!((store.recent_reading_pace(&b.id).unwrap().unwrap() - 0.05).abs() < 0.00001);
    }

    #[test]
    fn duplicate_snapshots_and_independent_devices_do_not_distort_reading_time() {
        let one = tempdir().unwrap();
        let two = tempdir().unwrap();
        let a = StorageEngine::open_in_vault(one.path()).unwrap();
        let b = StorageEngine::open_in_vault(two.path()).unwrap();
        let book = Book::new("Book", "Author", "one", BookFormat::Pdf);
        let id = &book.id;
        for db in [&a, &b] {
            db.upsert_book(&book).unwrap();
            let row = sample_activity(id);
            db.record_reading_activity(row.clone()).unwrap();
            db.record_reading_activity(row.clone()).unwrap();
            let mut stale = row.clone();
            stale.reading_ms = 100;
            db.record_reading_activity(stale).unwrap();
            let mut invalid = row;
            invalid.listening_ms = 70_000;
            assert!(db.record_reading_activity(invalid).is_err());
        }
        a.record_reading_heartbeat(id, "2026-12-28", 25, None)
            .unwrap();
        let delta = b.export_sync_delta_since(None).unwrap();
        for _ in 0..2 {
            a.apply_remote_sync_delta(&delta, ConflictStrategy::LastWriteWins)
                .unwrap();
        }
        let rows = a.export_sync_delta_since(None).unwrap().reading_activities;
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].device_id, rows[1].device_id);
        assert_eq!(rows[0].platform, std::env::consts::OS);
        assert_eq!(
            a.get_reading_stats("2026-12-28", 7, None)
                .unwrap()
                .today_seconds,
            85
        );
        let snapshot = a.create_snapshot(3).unwrap();
        a.record_reading_activity(sample_activity(id)).unwrap();
        a.restore_snapshot(&snapshot.file_name).unwrap();
        assert_eq!(
            a.get_reading_stats("2026-12-28", 7, None)
                .unwrap()
                .today_seconds,
            85
        );
    }
}
