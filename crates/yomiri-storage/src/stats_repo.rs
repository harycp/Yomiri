//! Real reading time tracking (atomic heartbeat upserts), streaks, adaptive bucketing charts,
//! 52-week activity heatmap (with books read per day), custom date ranges, and top books leaderboard.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, Utc};
use yomiri_models::{
    BookReadingStat, YomiriError, YomiriResult, HeatmapDay, ReadingProgress, ReadingSession,
    ReadingStatsSummary, StatBucketPoint,
};
use rusqlite::params;
use uuid::Uuid;

use crate::{StorageEngine, parse_dt};

impl StorageEngine {
    /// Atomically increments daily reading duration for `(book_id, date_ymd)`.
    /// Rejects non-positive deltas or absurd single-heartbeat spikes (> 600s).
    pub fn record_reading_heartbeat(
        &self,
        book_id: &str,
        date_ymd: &str,
        delta_seconds: i64,
        device_id: Option<&str>,
    ) -> YomiriResult<i64> {
        let clamped = delta_seconds.clamp(0, 600);
        if clamped == 0 {
            return Ok(0);
        }
        // Validate YYYY-MM-DD date string
        if NaiveDate::parse_from_str(date_ymd, "%Y-%m-%d").is_err() {
            return Err(YomiriError::ParseError(format!(
                "Format tanggal sesi tidak valid: {date_ymd}"
            )));
        }

        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        let new_id = Uuid::new_v4().to_string();

        conn.execute(
            r#"
            INSERT INTO reading_sessions (id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at)
            VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, NULL)
            ON CONFLICT(book_id, date_ymd) DO UPDATE SET
                duration_seconds = CASE
                    WHEN reading_sessions.deleted_at IS NOT NULL THEN excluded.duration_seconds
                    ELSE reading_sessions.duration_seconds + excluded.duration_seconds
                END,
                device_id = COALESCE(excluded.device_id, reading_sessions.device_id),
                updated_at = excluded.updated_at,
                deleted_at = NULL
            "#,
            params![new_id, book_id, date_ymd, clamped, device_id, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let total_today: i64 = conn
            .query_row(
                "SELECT duration_seconds FROM reading_sessions WHERE book_id = ?1 AND date_ymd = ?2 AND deleted_at IS NULL",
                params![book_id, date_ymd],
                |r| r.get(0),
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        Ok(total_today)
    }

    /// Restores or merges a historical daily reading session (e.g. from .hdz import),
    /// clamping to 86,400 seconds/day and keeping the maximum duration idempotently.
    pub fn import_reading_session_seconds(
        &self,
        book_id: &str,
        date_ymd: &str,
        duration_seconds: i64,
        device_id: Option<&str>,
    ) -> YomiriResult<()> {
        let clamped = duration_seconds.clamp(0, 86_400);
        if clamped == 0 || NaiveDate::parse_from_str(date_ymd, "%Y-%m-%d").is_err() {
            return Ok(());
        }
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        let new_id = Uuid::new_v4().to_string();
        conn.execute(
            r#"
            INSERT INTO reading_sessions (id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at)
            VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, NULL)
            ON CONFLICT(book_id, date_ymd) DO UPDATE SET
                duration_seconds = MAX(reading_sessions.duration_seconds, excluded.duration_seconds),
                device_id = COALESCE(excluded.device_id, reading_sessions.device_id),
                updated_at = excluded.updated_at,
                deleted_at = NULL
            "#,
            params![new_id, book_id, date_ymd, clamped, device_id, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    /// Lists all active reading sessions for a single book (used by `.hdz` export).
    pub fn list_reading_sessions_for_book(
        &self,
        book_id: &str,
    ) -> YomiriResult<Vec<ReadingSession>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, book_id, user_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at \
                 FROM reading_sessions WHERE book_id = ?1 AND deleted_at IS NULL ORDER BY date_ymd ASC",
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map(params![book_id], |row| {
                let updated: String = row.get(6)?;
                let deleted: Option<String> = row.get(7)?;
                Ok(ReadingSession {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    user_id: row.get(2)?,
                    date_ymd: row.get(3)?,
                    duration_seconds: row.get(4)?,
                    device_id: row.get(5)?,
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

    /// Marks a book explicitly as `"finished"` (`100%`) or `"unread"` (soft-deletes progress tombstone).
    pub fn mark_book_status(&self, book_id: &str, status: &str) -> YomiriResult<()> {
        match status.trim().to_ascii_lowercase().as_str() {
            "finished" => {
                let existing = self.get_reading_progress(book_id)?;
                let mut prog = existing.unwrap_or_else(|| ReadingProgress {
                    book_id: book_id.to_string(),
                    user_id: None,
                    cfi: None,
                    xpath: None,
                    chapter_index: 0,
                    chapter_href: None,
                    chapter_title: None,
                    percentage: 100.0,
                    page: 0,
                    snippet_text: None,
                    device_id: Some("desktop".to_string()),
                    updated_at: Utc::now(),
                    deleted_at: None,
                });
                prog.percentage = 100.0;
                prog.deleted_at = None;
                prog.updated_at = Utc::now();
                self.save_reading_progress(&prog)
            }
            "unread" => {
                let conn = self.lock_conn()?;
                let now = Utc::now().to_rfc3339();
                conn.execute(
                    "UPDATE reading_progress \
                     SET deleted_at = ?1, updated_at = ?1 \
                     WHERE book_id = ?2",
                    params![now, book_id],
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                Ok(())
            }
            other => Err(YomiriError::ParseError(format!(
                "Status buku tidak dikenal: {other}"
            ))),
        }
    }

    /// Computes complete reading statistics: KPIs, distinct current & longest streak,
    /// adaptive-bucketed chart points (preset `range_days` OR explicit custom start/end dates),
    /// 52-week heatmap with books read per day, and top books leaderboard.
    pub fn get_reading_stats(
        &self,
        today_ymd: &str,
        range_days: u32,
        book_id_filter: Option<&str>,
    ) -> YomiriResult<ReadingStatsSummary> {
        self.get_reading_stats_with_range(today_ymd, range_days, None, None, book_id_filter)
    }

    pub fn get_reading_stats_with_range(
        &self,
        today_ymd: &str,
        range_days: u32,
        custom_start_ymd: Option<&str>,
        custom_end_ymd: Option<&str>,
        book_id_filter: Option<&str>,
    ) -> YomiriResult<ReadingStatsSummary> {
        let today = NaiveDate::parse_from_str(today_ymd, "%Y-%m-%d")
            .unwrap_or_else(|_| Utc::now().date_naive());
        let conn = self.lock_conn()?;

        // 1. Book completion counts (strict finished >= 99.5 vs in-progress > 0)
        let books_total: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM books WHERE deleted_at IS NULL",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let books_finished: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM reading_progress rp \
                 INNER JOIN books b ON b.id = rp.book_id \
                 WHERE b.deleted_at IS NULL AND rp.deleted_at IS NULL AND rp.percentage >= 99.5",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let books_in_progress: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM reading_progress rp \
                 INNER JOIN books b ON b.id = rp.book_id \
                 WHERE b.deleted_at IS NULL AND rp.deleted_at IS NULL AND rp.percentage > 0.0 AND rp.percentage < 99.5",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        // 2. Annotation counters
        let total_notes: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM notes n INNER JOIN books b ON b.id = n.book_id \
                 WHERE n.deleted_at IS NULL AND b.deleted_at IS NULL \
                   AND n.content_format != 'ink_svg' AND trim(n.note_content) != ''",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let total_highlights: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM notes n INNER JOIN books b ON b.id = n.book_id \
                 WHERE n.deleted_at IS NULL AND b.deleted_at IS NULL \
                   AND n.content_format != 'ink_svg'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        let total_bookmarks: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM bookmarks bm INNER JOIN books b ON b.id = bm.book_id \
                 WHERE bm.deleted_at IS NULL AND b.deleted_at IS NULL",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v.max(0)).unwrap_or(0))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

        // 3. Aggregate daily totals AND per-day books read (all-time, optionally filtered by book_id)
        let mut daily_map: BTreeMap<NaiveDate, i64> = BTreeMap::new();
        let mut daily_books_map: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
        {
            let mut stmt = if book_id_filter.is_some() {
                conn.prepare(
                    "SELECT rs.date_ymd, b.title, SUM(rs.duration_seconds) AS dur \
                     FROM reading_sessions rs \
                     INNER JOIN books b ON b.id = rs.book_id \
                     WHERE b.deleted_at IS NULL AND rs.deleted_at IS NULL AND rs.book_id = ?1 \
                     GROUP BY rs.date_ymd, b.id \
                     ORDER BY rs.date_ymd ASC, dur DESC",
                )
            } else {
                conn.prepare(
                    "SELECT rs.date_ymd, b.title, SUM(rs.duration_seconds) AS dur \
                     FROM reading_sessions rs \
                     INNER JOIN books b ON b.id = rs.book_id \
                     WHERE b.deleted_at IS NULL AND rs.deleted_at IS NULL \
                     GROUP BY rs.date_ymd, b.id \
                     ORDER BY rs.date_ymd ASC, dur DESC",
                )
            }
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;

            let mut collect_row = |date_str: String, title: String, secs: i64| {
                if let Ok(d) = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
                    && secs > 0
                {
                    *daily_map.entry(d).or_insert(0) += secs;
                    let titles = daily_books_map.entry(d).or_default();
                    if titles.len() < 5 && !titles.contains(&title) {
                        titles.push(title);
                    }
                }
            };

            if let Some(bid) = book_id_filter {
                let rows = stmt
                    .query_map(params![bid], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    })
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                for row in rows {
                    let (d, t, s) = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                    collect_row(d, t, s);
                }
            } else {
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    })
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                for row in rows {
                    let (d, t, s) = row.map_err(|e| YomiriError::StorageError(e.to_string()))?;
                    collect_row(d, t, s);
                }
            }
        }

        let total_seconds: i64 = daily_map.values().sum();
        let today_seconds = daily_map.get(&today).copied().unwrap_or(0);
        let seven_days_ago = today - Duration::days(6);
        let last_7_days_seconds: i64 = daily_map
            .range(seven_days_ago..=today)
            .map(|(_, s)| *s)
            .sum();

        let active_days = u32::try_from(daily_map.len()).unwrap_or(0);
        let daily_average_seconds = if active_days > 0 {
            total_seconds / i64::from(active_days)
        } else {
            0
        };

        // 4. Separate Current Streak vs Longest Streak
        let current_streak_days = compute_current_streak(&daily_map, today);
        let longest_streak_days = compute_longest_streak(&daily_map);

        // 5. Adaptive chart bucketing (custom range OR preset range_days)
        let (start_date, end_date) = match (
            custom_start_ymd.and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
            custom_end_ymd.and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
        ) {
            (Some(cs), Some(ce)) if cs <= ce => {
                // Clamp max custom span to 3 years (1095 days)
                let clamped_start = if (ce - cs).num_days() > 1095 {
                    ce - Duration::days(1095)
                } else {
                    cs
                };
                (clamped_start, ce)
            }
            _ => {
                let clamped_days = range_days.clamp(7, 1095);
                (today - Duration::days(i64::from(clamped_days - 1)), today)
            }
        };
        let (bucket_granularity, chart_points) =
            build_chart_buckets(&daily_map, start_date, end_date);

        // 6. 52-Week Activity Heatmap (364 days ending today) with per-day book titles
        let heatmap_start = today - Duration::days(363);
        let mut heatmap = Vec::with_capacity(364);
        let mut cursor = heatmap_start;
        while cursor <= today {
            let secs = daily_map.get(&cursor).copied().unwrap_or(0);
            let level = match secs {
                0 => 0,
                1..=299 => 1,
                300..=899 => 2,
                900..=1799 => 3,
                _ => 4,
            };
            heatmap.push(HeatmapDay {
                date_ymd: cursor.format("%Y-%m-%d").to_string(),
                duration_seconds: secs,
                level,
                books_read: daily_books_map.get(&cursor).cloned().unwrap_or_default(),
            });
            cursor += Duration::days(1);
        }

        // 7. Top 10 books leaderboard
        let mut top_books = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT b.id, b.title, b.author, b.cover_hash, \
                            COALESCE(rp.percentage, 0.0), SUM(rs.duration_seconds) AS total_s \
                     FROM reading_sessions rs \
                     INNER JOIN books b ON b.id = rs.book_id \
                     LEFT JOIN reading_progress rp ON rp.book_id = b.id AND rp.deleted_at IS NULL \
                     WHERE b.deleted_at IS NULL AND rs.deleted_at IS NULL \
                     GROUP BY b.id \
                     ORDER BY total_s DESC \
                     LIMIT 10",
                )
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(BookReadingStat {
                        book_id: row.get(0)?,
                        title: row.get(1)?,
                        author: row.get(2)?,
                        cover_hash: row.get(3)?,
                        percentage: row.get(4)?,
                        total_seconds: row.get(5)?,
                    })
                })
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            for row in rows {
                top_books.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
            }
        }

        Ok(ReadingStatsSummary {
            books_finished,
            books_in_progress,
            books_total,
            total_seconds,
            today_seconds,
            last_7_days_seconds,
            current_streak_days,
            longest_streak_days,
            active_days,
            daily_average_seconds,
            total_notes,
            total_highlights,
            total_bookmarks,
            bucket_granularity,
            chart_points,
            heatmap,
            top_books,
        })
    }
}

fn compute_current_streak(daily_map: &BTreeMap<NaiveDate, i64>, today: NaiveDate) -> u32 {
    let mut cursor = if daily_map.get(&today).copied().unwrap_or(0) > 0 {
        today
    } else if daily_map
        .get(&(today - Duration::days(1)))
        .copied()
        .unwrap_or(0)
        > 0
    {
        today - Duration::days(1)
    } else {
        return 0;
    };

    let mut streak = 0u32;
    while daily_map.get(&cursor).copied().unwrap_or(0) > 0 {
        streak += 1;
        cursor -= Duration::days(1);
    }
    streak
}

fn compute_longest_streak(daily_map: &BTreeMap<NaiveDate, i64>) -> u32 {
    let mut best = 0u32;
    let mut run = 0u32;
    let mut prev: Option<NaiveDate> = None;

    for (&day, &secs) in daily_map {
        if secs <= 0 {
            continue;
        }
        if let Some(p) = prev
            && day == p + Duration::days(1)
        {
            run += 1;
        } else {
            run = 1;
        }
        best = best.max(run);
        prev = Some(day);
    }
    best
}

fn build_chart_buckets(
    daily_map: &BTreeMap<NaiveDate, i64>,
    start: NaiveDate,
    end: NaiveDate,
) -> (String, Vec<StatBucketPoint>) {
    let span_days = (end - start).num_days() + 1;

    if span_days <= 35 {
        let mut points = Vec::new();
        let mut cur = start;
        while cur <= end {
            let secs = daily_map.get(&cur).copied().unwrap_or(0);
            let ymd = cur.format("%Y-%m-%d").to_string();
            points.push(StatBucketPoint {
                label: cur.format("%d/%m").to_string(),
                start_ymd: ymd.clone(),
                end_ymd: ymd,
                duration_seconds: secs,
            });
            cur += Duration::days(1);
        }
        return ("daily".to_string(), points);
    }

    if span_days <= 180 {
        let mut points = Vec::new();
        let mut cur = start;
        while cur <= end {
            let bucket_end = (cur + Duration::days(6)).min(end);
            let sum: i64 = daily_map.range(cur..=bucket_end).map(|(_, s)| *s).sum();
            points.push(StatBucketPoint {
                label: cur.format("%d/%m").to_string(),
                start_ymd: cur.format("%Y-%m-%d").to_string(),
                end_ymd: bucket_end.format("%Y-%m-%d").to_string(),
                duration_seconds: sum,
            });
            cur = bucket_end + Duration::days(1);
        }
        return ("weekly".to_string(), points);
    }

    // Monthly bucketing
    let mut month_map: BTreeMap<(i32, u32), (NaiveDate, NaiveDate, i64)> = BTreeMap::new();
    let mut cur = start;
    while cur <= end {
        let key = (cur.year(), cur.month());
        let secs = daily_map.get(&cur).copied().unwrap_or(0);
        month_map
            .entry(key)
            .and_modify(|e| {
                e.1 = cur;
                e.2 += secs;
            })
            .or_insert((cur, cur, secs));
        cur += Duration::days(1);
    }

    let points = month_map
        .into_iter()
        .map(|((y, m), (s, e, sum))| StatBucketPoint {
            label: format!("{m:02}/{y}"),
            start_ymd: s.format("%Y-%m-%d").to_string(),
            end_ymd: e.format("%Y-%m-%d").to_string(),
            duration_seconds: sum,
        })
        .collect();

    ("monthly".to_string(), points)
}

#[cfg(test)]
mod tests {
    use yomiri_models::{Book, BookFormat};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn tracks_heartbeats_distinguishes_current_and_longest_streak_and_buckets() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new("Atomic Habits", "James Clear", "md5-ah", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();

        // Older 4-day streak (longest)
        for day in ["2026-11-01", "2026-11-02", "2026-11-03", "2026-11-04"] {
            storage
                .record_reading_heartbeat(&book.id, day, 300, Some("desktop"))
                .unwrap();
        }
        // Current 2-day streak ending 2026-12-11
        storage
            .record_reading_heartbeat(&book.id, "2026-12-10", 200, Some("desktop"))
            .unwrap();
        storage
            .record_reading_heartbeat(&book.id, "2026-12-11", 400, Some("desktop"))
            .unwrap();
        // Atomic accumulation on same day
        let today_total = storage
            .record_reading_heartbeat(&book.id, "2026-12-11", 120, Some("desktop"))
            .unwrap();
        assert_eq!(today_total, 520);

        let stats = storage.get_reading_stats("2026-12-11", 30, None).unwrap();
        assert_eq!(stats.current_streak_days, 2);
        assert_eq!(stats.longest_streak_days, 4);
        assert_eq!(stats.today_seconds, 520);
        assert_eq!(stats.total_seconds, 1920);
        assert_eq!(stats.bucket_granularity, "daily");
        assert_eq!(stats.chart_points.len(), 30);
        assert_eq!(stats.heatmap.len(), 364);
        assert_eq!(stats.top_books.len(), 1);
        let today_cell = stats.heatmap.last().unwrap();
        assert_eq!(today_cell.date_ymd, "2026-12-11");
        assert_eq!(today_cell.books_read, vec!["Atomic Habits".to_string()]);

        // Custom date range test
        let custom = storage
            .get_reading_stats_with_range(
                "2026-12-11",
                30,
                Some("2026-11-01"),
                Some("2026-11-05"),
                None,
            )
            .unwrap();
        assert_eq!(custom.chart_points.len(), 5);
        assert_eq!(custom.chart_points[0].start_ymd, "2026-11-01");
        assert_eq!(custom.chart_points[0].duration_seconds, 300);
    }
}
