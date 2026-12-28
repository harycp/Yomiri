//! Real reading time tracking (atomic heartbeat upserts), streaks, adaptive bucketing charts,
//! 52-week activity heatmap (with books read per day), custom date ranges, and top books leaderboard.

use std::collections::BTreeMap;

use crate::{
    journey::{annotations, completions, day},
    reading_activity::db,
};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
use yomiri_models::{
    BookReadingStat, HeatmapDay, ReadingSession, ReadingStatsSummary, StatBucketPoint, YomiriError,
    YomiriResult,
};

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

    /// Calendar periods are inclusive, in local time. Historical daily totals
    /// contribute to reading time but cannot tell us how many sessions occurred.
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
        let today = day(today_ymd)?;
        let (start, end) = match (custom_start_ymd, custom_end_ymd) {
            (Some(a), Some(b)) => (day(a)?, day(b)?),
            (None, None) => (
                today - Duration::days(i64::from(range_days.clamp(1, 1095) - 1)),
                today,
            ),
            _ => {
                return Err(YomiriError::ParseError(
                    "Rentang tanggal tidak lengkap.".into(),
                ));
            }
        };
        if end > today || start > end || (end - start).num_days() >= 1095 {
            return Err(YomiriError::ParseError(
                "Rentang tanggal tidak valid.".into(),
            ));
        }
        let previous = start - Duration::days((end - start).num_days() + 1);
        let conn = self.lock_conn()?;
        let a = start.to_string();
        let b = end.to_string();
        let id = book_id_filter;
        let filter = params![id, a, b];
        let (total_notes, total_highlights, total_bookmarks) = annotations(&conn, id, &a, &b)?;
        let books_finished = completions(&conn, id, &a, &b)?;
        let mut daily_map = BTreeMap::new();
        let mut titles = BTreeMap::<NaiveDate, Vec<String>>::new();
        let mut formats = BTreeMap::new();
        let mut books = BTreeMap::new();
        let mut in_progress = std::collections::BTreeSet::new();
        let mut stmt=conn.prepare(
            "SELECT d.date_ymd,b.id,b.title,b.author,b.cover_hash,coalesce(p.percentage,0),
                b.format,sum(d.duration_seconds) AS seconds,p.book_id IS NOT NULL AND p.finished_at IS NULL
             FROM reading_daily d JOIN books b ON d.book_id=b.id
             LEFT JOIN reading_state p ON p.book_id=b.id AND p.deleted_at IS NULL
             WHERE (?1 IS NULL OR b.id=?1) AND d.date_ymd BETWEEN ?2 AND ?3
                AND b.deleted_at IS NULL AND d.deleted_at IS NULL
             GROUP BY d.date_ymd,b.id HAVING seconds>0 ORDER BY seconds DESC,b.id").map_err(db)?;
        let mut rows = stmt.query(filter).map_err(db)?;
        while let Some(row) = rows.next().map_err(db)? {
            let date = day(&row.get::<_, String>(0).map_err(db)?)?;
            let book_id: String = row.get(1).map_err(db)?;
            let title: String = row.get(2).map_err(db)?;
            let seconds: i64 = row.get(7).map_err(db)?;
            *daily_map.entry(date).or_default() += seconds;
            *formats
                .entry(row.get::<_, String>(6).map_err(db)?)
                .or_default() += seconds;
            titles.entry(date).or_default().push(title.clone());
            if row.get::<_, bool>(8).map_err(db)? {
                in_progress.insert(book_id.clone());
            }
            books
                .entry(book_id.clone())
                .or_insert(BookReadingStat {
                    book_id,
                    title,
                    author: row.get(3).map_err(db)?,
                    cover_hash: row.get(4).map_err(db)?,
                    percentage: row.get(5).map_err(db)?,
                    total_seconds: 0,
                })
                .total_seconds += seconds;
        }
        let books_total = books.len() as u64;
        let mut top_books = books.into_values().collect::<Vec<_>>();
        top_books.sort_by_key(|book| std::cmp::Reverse(book.total_seconds));
        top_books.truncate(10);
        let total_seconds = daily_map.values().sum::<i64>();
        let active_days = daily_map.len() as u32;
        let (bucket_granularity, chart_points) = build_chart_buckets(&daily_map, start, end);
        let heatmap = start
            .iter_days()
            .take_while(|date| *date <= end)
            .map(|date| {
                let seconds = daily_map.get(&date).copied().unwrap_or(0);
                HeatmapDay {
                    date_ymd: date.to_string(),
                    duration_seconds: seconds,
                    level: match seconds {
                        0 => 0,
                        1..=299 => 1,
                        300..=899 => 2,
                        900..=1799 => 3,
                        _ => 4,
                    },
                    books_read: titles.remove(&date).unwrap_or_default(),
                }
            })
            .collect();
        let previous_seconds=conn.query_row(
            "SELECT coalesce(sum(d.duration_seconds),0) FROM reading_daily d JOIN books b ON b.id=d.book_id
             WHERE (?1 IS NULL OR b.id=?1) AND d.date_ymd>=?2 AND d.date_ymd<?3
             AND b.deleted_at IS NULL AND d.deleted_at IS NULL",params![id,previous.to_string(),a],|r|r.get(0)).map_err(db)?;
        let (session_count, session_average_seconds, listening_seconds, study_seconds) = conn
            .query_row(
                "SELECT count(*) FILTER(WHERE reading_ms>0),
              CAST(coalesce(avg(NULLIF(reading_ms,0)),0)/1000 AS INTEGER),
              coalesce(sum(listening_ms),0)/1000,coalesce(sum(study_ms),0)/1000
             FROM reading_session_events e JOIN books b ON b.id=e.book_id
             WHERE (?1 IS NULL OR b.id=?1) AND date_ymd BETWEEN ?2 AND ?3 AND b.deleted_at IS NULL",
                filter,
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(db)?;
        let peak_hour = if session_count >= 3 {
            conn.query_row(
                "SELECT CAST(strftime('%H',started_at,'localtime') AS INTEGER) AS hour
               FROM reading_session_events e JOIN books b ON b.id=e.book_id
               WHERE (?1 IS NULL OR b.id=?1) AND date_ymd BETWEEN ?2 AND ?3
               AND b.deleted_at IS NULL AND reading_ms>=30000
               GROUP BY hour HAVING count(*)>=3 AND count(DISTINCT date_ymd)>=2
               ORDER BY sum(reading_ms) DESC,hour LIMIT 1",
                filter,
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?
        } else {
            None
        };
        let (idle_book_id, idle_days) = idle_book(&conn, id, &a, &b, end)?;
        Ok(ReadingStatsSummary {
            session_count,
            session_average_seconds,
            listening_seconds,
            study_seconds,
            peak_hour,
            peak_weekday: peak_weekday(&daily_map),
            previous_seconds,
            formats,
            idle_book_id,
            idle_days,
            books_finished: books_finished.into(),
            books_in_progress: in_progress.len() as u64,
            books_total,
            total_seconds,
            today_seconds: daily_map.get(&today).copied().unwrap_or(0),
            last_7_days_seconds: daily_map
                .range((end - Duration::days(6))..=end)
                .map(|(_, s)| *s)
                .sum(),
            current_streak_days: compute_current_streak(&daily_map, end),
            longest_streak_days: compute_longest_streak(&daily_map),
            active_days,
            daily_average_seconds: total_seconds / i64::from(active_days.max(1)),
            total_notes: total_notes.into(),
            total_highlights: total_highlights.into(),
            total_bookmarks: total_bookmarks.into(),
            bucket_granularity,
            chart_points,
            heatmap,
            top_books,
        })
    }
}

fn peak_weekday(days: &BTreeMap<NaiveDate, i64>) -> Option<u32> {
    let mut totals = BTreeMap::new();
    for (date, seconds) in days {
        let value = totals
            .entry(date.weekday().num_days_from_monday())
            .or_insert((0, 0));
        value.0 += seconds;
        value.1 += 1;
    }
    totals
        .into_iter()
        .filter(|(_, (_, n))| *n >= 3)
        .max_by_key(|(_, (s, _))| *s)
        .map(|(day, _)| day)
}

fn idle_book(
    conn: &Connection,
    id: Option<&str>,
    a: &str,
    b: &str,
    end: NaiveDate,
) -> YomiriResult<(Option<String>, i64)> {
    let found = conn
        .query_row(
            "SELECT d.book_id,max(d.date_ymd) AS last_day FROM reading_daily d
         JOIN reading_state p ON p.book_id=d.book_id JOIN books b ON b.id=d.book_id
         WHERE (?1 IS NULL OR b.id=?1) AND d.date_ymd BETWEEN ?2 AND ?3 AND d.duration_seconds>0
         AND b.deleted_at IS NULL AND d.deleted_at IS NULL AND p.finished_at IS NULL
         AND p.deleted_at IS NULL AND p.percentage>0
         GROUP BY d.book_id ORDER BY last_day,d.book_id LIMIT 1",
            params![id, a, b],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(db)?;
    if let Some((book, last)) = found {
        let days = (end - day(&last)?).num_days();
        if days >= 7 {
            return Ok((Some(book), days));
        }
    }
    Ok((None, 0))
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
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat};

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
        assert_eq!(stats.longest_streak_days, 2);
        assert_eq!(stats.today_seconds, 520);
        assert_eq!(stats.total_seconds, 720);
        assert_eq!(stats.bucket_granularity, "daily");
        assert_eq!(stats.chart_points.len(), 30);
        assert_eq!(stats.heatmap.len(), 30);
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
        assert_eq!(stats.previous_seconds, 1200);
        assert_eq!(stats.session_count, 0);
        assert_eq!(custom.longest_streak_days, 4);
        assert_eq!(custom.total_seconds, 1200);
        assert_eq!(custom.top_books[0].total_seconds, 1200);
        assert_eq!(custom.chart_points.len(), 5);
        assert_eq!(custom.chart_points[0].start_ymd, "2026-11-01");
        assert_eq!(custom.chart_points[0].duration_seconds, 300);
    }
}
