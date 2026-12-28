//! Local reading plans and per-book history. No estimated sessions for legacy days.
use crate::{StorageEngine, reading_activity::db};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use yomiri_models::{
    BookJourney, GoalStatus, JourneyEntry, ReadingGoals, UserSettings, YomiriError, YomiriResult,
};

pub(crate) fn day(value: &str) -> YomiriResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .filter(|d| (1..=9999).contains(&d.year()) && d.to_string() == value)
        .ok_or_else(|| YomiriError::ParseError("Tanggal tidak valid.".into()))
}

pub(crate) fn annotations(
    c: &Connection,
    book: Option<&str>,
    a: &str,
    b: &str,
) -> YomiriResult<(u32, u32, u32)> {
    c.query_row("SELECT count(*) FILTER(WHERE trim(note_content)!=''),count(*) FILTER(WHERE trim(quote_text)!=''),
          (SELECT count(*) FROM bookmarks m JOIN books b ON m.book_id=b.id
           WHERE b.deleted_at IS NULL AND m.deleted_at IS NULL AND (?1 IS NULL OR b.id=?1)
           AND date(m.created_at,'localtime') BETWEEN ?2 AND ?3)
          FROM notes n JOIN books b ON n.book_id=b.id
          WHERE n.deleted_at IS NULL AND b.deleted_at IS NULL AND n.content_format!='ink_svg'
          AND (?1 IS NULL OR b.id=?1) AND date(n.created_at,'localtime') BETWEEN ?2 AND ?3",
          params![book,a,b],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db)
}

pub(crate) fn completions(
    c: &Connection,
    book: Option<&str>,
    a: &str,
    b: &str,
) -> YomiriResult<u32> {
    c.query_row(
        "SELECT count(DISTINCT x.book_id) FROM book_reading_cycles x JOIN books b ON b.id=x.book_id
        WHERE b.deleted_at IS NULL AND x.finished_at IS NOT NULL AND (?1 IS NULL OR x.book_id=?1)
        AND date(x.finished_at,'localtime') BETWEEN ?2 AND ?3",
        params![book, a, b],
        |r| r.get(0),
    )
    .map_err(db)
}

fn goals(c: &Connection) -> YomiriResult<ReadingGoals> {
    Ok(c.query_row("SELECT weekly_minutes,weekly_days,monthly_books,yearly_books,challenge_start,challenge_days
        FROM reading_goal_history ORDER BY seq DESC LIMIT 1",[],|r|Ok(ReadingGoals{
            weekly_minutes:r.get(0)?,weekly_days:r.get(1)?,monthly_books:r.get(2)?,yearly_books:r.get(3)?,
            challenge_start:r.get(4)?,challenge_days:r.get(5)?
        })).optional().map_err(db)?.unwrap_or_default())
}

impl StorageEngine {
    /// Save the existing daily preference and the new local plan together.
    pub fn save_reading_goals(&self, g: &ReadingGoals, daily_minutes: u32) -> YomiriResult<()> {
        if daily_minutes > 1440
            || g.weekly_minutes > 10080
            || g.weekly_days > 7
            || g.monthly_books > 1000
            || g.yearly_books > 12000
            || !matches!(
                (&g.challenge_start, g.challenge_days),
                (None, 0) | (Some(_), 7 | 30)
            )
        {
            return Err(YomiriError::ParseError("Target tidak valid.".into()));
        }
        if let Some(start) = &g.challenge_start {
            day(start)?;
        }
        let mut c = self.lock_conn()?;
        let tx = c.transaction().map_err(db)?;
        let json: Option<String> = tx
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key='user_settings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        let mut settings: UserSettings = json
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default();
        settings.daily_goal_minutes = daily_minutes;
        settings.updated_at = Utc::now();
        let now = settings.updated_at.to_rfc3339();
        tx.execute("INSERT INTO kv_settings(key,value_json,updated_at) VALUES('user_settings',?1,?2)
           ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json,updated_at=excluded.updated_at",
           params![serde_json::to_string(&settings)?,now]).map_err(db)?;
        tx.execute("INSERT INTO reading_goal_history(updated_at,weekly_minutes,weekly_days,monthly_books,yearly_books,challenge_start,challenge_days)
            VALUES(?1,?2,?3,?4,?5,?6,?7)",params![now,g.weekly_minutes,g.weekly_days,g.monthly_books,g.yearly_books,g.challenge_start,g.challenge_days]).map_err(db)?;
        tx.commit().map_err(db)
    }

    pub fn reading_goals(&self, today: &str) -> YomiriResult<GoalStatus> {
        let d = day(today)?;
        let c = self.lock_conn()?;
        let goals = goals(&c)?;
        let week = d - Duration::days(i64::from(d.weekday().num_days_from_monday()));
        let challenge_end = goals
            .challenge_start
            .as_deref()
            .map(day)
            .transpose()?
            .map(|s| (s + Duration::days(i64::from(goals.challenge_days) - 1)).to_string());
        let (today_seconds, week_seconds, week_days, challenge_count) = c
            .query_row(
                "SELECT coalesce(sum(duration_seconds) FILTER(WHERE date_ymd=?1),0),
                coalesce(sum(duration_seconds) FILTER(WHERE date_ymd>=?2),0),
                count(DISTINCT date_ymd) FILTER(WHERE date_ymd>=?2),
                count(DISTINCT date_ymd) FILTER(WHERE date_ymd BETWEEN ?3 AND ?4)
             FROM reading_daily d JOIN books b ON b.id=d.book_id
             WHERE d.deleted_at IS NULL AND b.deleted_at IS NULL AND d.duration_seconds>0
             AND d.date_ymd<=?1 AND (d.date_ymd>=?2 OR d.date_ymd BETWEEN ?3 AND ?4)",
                params![
                    today,
                    week.to_string(),
                    goals.challenge_start,
                    challenge_end
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(db)?;
        Ok(GoalStatus {
            goals,
            challenge_end,
            challenge_count,
            today_seconds,
            week_seconds,
            week_days,
            month_finished: completions(&c, None, &d.format("%Y-%m-01").to_string(), today)?,
            year_finished: completions(&c, None, &d.format("%Y-01-01").to_string(), today)?,
        })
    }

    pub fn set_book_deadline(&self, id: &str, due: Option<&str>) -> YomiriResult<()> {
        let c = self.lock_conn()?;
        if let Some(date) = due {
            day(date)?;
            let written = c
                .execute(
                    "INSERT INTO book_deadlines(book_id,due_day)
                SELECT id,?2 FROM books WHERE id=?1 AND deleted_at IS NULL
                ON CONFLICT(book_id) DO UPDATE SET due_day=excluded.due_day",
                    params![id, date],
                )
                .map_err(db)?;
            if written == 0 {
                return Err(YomiriError::ParseError("Buku tidak ditemukan.".into()));
            }
        } else {
            c.execute("DELETE FROM book_deadlines WHERE book_id=?1", [id])
                .map_err(db)?;
        }
        Ok(())
    }

    pub fn book_journey(&self, id: &str, today: &str, offset: u32) -> YomiriResult<BookJourney> {
        let now = day(today)?;
        let pace = self.recent_reading_pace(id)?;
        let c = self.lock_conn()?;
        let (percentage, finished, pages, due_day): (f64, bool, i64, Option<String>) = c
            .query_row(
                "SELECT coalesce(p.percentage,0),p.finished_at IS NOT NULL,
                CASE WHEN b.layout='fixed' OR b.format='pdf' THEN b.page_count ELSE 0 END,d.due_day
             FROM books b LEFT JOIN reading_state p ON b.id=p.book_id AND p.deleted_at IS NULL
             LEFT JOIN book_deadlines d ON b.id=d.book_id WHERE b.id=?1 AND b.deleted_at IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(db)?;
        let (first_day, last_day, total_seconds) = c
            .query_row(
                "SELECT min(date_ymd),max(date_ymd),coalesce(sum(duration_seconds),0)
             FROM reading_daily WHERE book_id=?1 AND deleted_at IS NULL AND duration_seconds>0",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(db)?;
        let (notes, highlights, bookmarks) = annotations(&c, Some(id), "0001-01-01", "9999-12-31")?;
        let since = now - Duration::days(27);
        let (session_count,typical,recent_days,recent_seconds):(u32,Option<f64>,i64,i64)=c.query_row(
            "SELECT count(*),avg(reading_ms/1000.0) FILTER(WHERE reading_ms>=30000 AND listening_ms=0 AND study_ms=0
             AND end_percentage-start_percentage BETWEEN 0.05 AND 20),
             count(DISTINCT date_ymd) FILTER(WHERE date_ymd BETWEEN ?2 AND ?3),
             coalesce(sum(reading_ms) FILTER(WHERE date_ymd BETWEEN ?2 AND ?3),0)/1000
             FROM reading_session_events WHERE book_id=?1 AND reading_ms>0",
             params![id,since.to_string(),today],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(db)?;
        let remaining = (100.0 - percentage).clamp(0.0, 100.0);
        let remaining_seconds = pace
            .filter(|_| !finished && remaining > 0.0)
            .map(|v| (remaining / v).ceil() as i64);
        let remaining_sessions = remaining_seconds
            .zip(typical)
            .map(|(s, t)| (s as f64 / t).ceil() as i64);
        let estimated_finish = remaining_seconds
            .filter(|_| recent_days >= 3 && recent_seconds > 0)
            .map(|s| (s as f64 * 28.0 / recent_seconds as f64).ceil() as i64)
            .filter(|n| *n <= 1095)
            .map(|n| (now + Duration::days(n)).to_string());
        let days = due_day
            .as_deref()
            .map(day)
            .transpose()?
            .map(|d| (d - now).num_days() + 1)
            .filter(|n| *n > 0 && !finished && remaining > 0.0);
        let daily_minutes = days
            .zip(remaining_seconds)
            .map(|(n, s)| (s + 60 * n - 1) / (60 * n));
        let daily_pages = days
            .filter(|_| pages > 0)
            .map(|n| (pages as f64 * remaining / (100.0 * n as f64)).ceil() as i64);
        let mut timeline = timeline(&c, id, offset)?;
        let has_more = timeline.len() > 30;
        timeline.truncate(30);
        Ok(BookJourney {
            percentage,
            finished,
            first_day,
            last_day,
            total_seconds,
            session_count,
            notes,
            highlights,
            bookmarks,
            pace_per_hour: pace.map(|p| p * 3600.0),
            remaining_seconds,
            remaining_sessions,
            estimated_finish,
            due_day,
            daily_minutes,
            daily_pages,
            timeline,
            has_more,
        })
    }
}

// Limit IPC payloads. Date-only legacy totals are displayed without inventing
// a time or reading position. Never send private note contents for the timeline.
fn timeline(c: &Connection, id: &str, offset: u32) -> YomiriResult<Vec<JourneyEntry>> {
    let mut stmt=c.prepare(
        "SELECT * FROM (
           SELECT started_at AS stamp,'session' AS kind,reading_ms/1000,listening_ms/1000,study_ms/1000,
              start_percentage,end_percentage,id FROM reading_session_events WHERE book_id=?1
           UNION ALL SELECT date_ymd,'daily',duration_seconds,0,0,NULL,NULL,id FROM reading_sessions
              WHERE book_id=?1 AND deleted_at IS NULL AND duration_seconds>0
           UNION ALL SELECT created_at,CASE WHEN trim(note_content)='' THEN 'highlight' ELSE 'note' END,
              0,0,0,NULL,percentage,id FROM notes WHERE book_id=?1 AND deleted_at IS NULL AND content_format!='ink_svg'
           UNION ALL SELECT created_at,'bookmark',0,0,0,NULL,percentage,id FROM bookmarks WHERE book_id=?1 AND deleted_at IS NULL
           UNION ALL SELECT finished_at,'finish',0,0,0,NULL,NULL,id FROM book_reading_cycles
              WHERE book_id=?1 AND finished_at IS NOT NULL AND started_at IS NOT NULL
         ) ORDER BY julianday(stamp) DESC,kind,id LIMIT 31 OFFSET ?2").map_err(db)?;
    stmt.query_map(params![id, offset], |r| {
        Ok(JourneyEntry {
            at: r.get(0)?,
            kind: r.get(1)?,
            reading_seconds: r.get(2)?,
            listening_seconds: r.get(3)?,
            study_seconds: r.get(4)?,
            start_percentage: r.get(5)?,
            end_percentage: r.get(6)?,
        })
    })
    .map_err(db)?
    .collect::<rusqlite::Result<_>>()
    .map_err(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading_activity::sample_activity;
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat};

    #[test]
    fn plans_survive_reopen_and_respect_calendar_boundaries() {
        let dir = tempdir().unwrap();
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("A", "A", "a", BookFormat::Pdf);
        db.upsert_book(&book).unwrap();
        let mut plan = ReadingGoals {
            weekly_minutes: 180,
            weekly_days: 4,
            monthly_books: 1,
            yearly_books: 12,
            challenge_start: Some("2026-12-27".into()),
            challenge_days: 7,
        };
        db.save_reading_goals(&plan, 22).unwrap();
        plan.weekly_days = 8;
        assert!(db.save_reading_goals(&plan, 0).is_err());
        for d in ["2026-12-27", "2026-12-28", "2026-12-29", "2027-01-03"] {
            db.record_reading_heartbeat(&book.id, d, 100, None).unwrap();
        }
        db.set_book_deadline(&book.id, Some("2027-01-08")).unwrap();
        assert!(db.set_book_deadline(&book.id, Some("2026-02-29")).is_err());
        drop(db);
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let report = db.reading_goals("2026-12-29").unwrap();
        assert_eq!(report.goals.weekly_days, 4);
        assert_eq!(db.get_settings().unwrap().daily_goal_minutes, 22);
        assert_eq!(report.today_seconds, 100);
        assert_eq!(report.week_seconds, 200);
        assert_eq!(report.week_days, 2);
        assert_eq!(report.challenge_count, 3);
        assert_eq!(report.challenge_end.as_deref(), Some("2027-01-02"));
        assert_eq!(db.reading_goals("2027-01-03").unwrap().challenge_count, 3);
        let j = db.book_journey(&book.id, "2027-01-03", 0).unwrap();
        assert_eq!(j.due_day.as_deref(), Some("2027-01-08"));
        assert_eq!(j.session_count, 0);
        assert_eq!(j.timeline.len(), 4);
        assert!(j.remaining_seconds.is_none());
        db.set_book_deadline(&book.id, None).unwrap();
        assert!(
            db.book_journey(&book.id, "2027-01-03", 0)
                .unwrap()
                .due_day
                .is_none()
        );
    }

    #[test]
    fn stats_filter_activity_annotations_and_completed_rereads() {
        let dir = tempdir().unwrap();
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("A", "A", "a", BookFormat::Pdf);
        let other = Book::new("B", "B", "b", BookFormat::Epub);
        for b in [&book, &other] {
            db.upsert_book(b).unwrap();
            db.record_reading_heartbeat(&b.id, "2026-12-28", 100, None)
                .unwrap();
            let c = db.lock_conn().unwrap();
            c.execute(
                "INSERT INTO notes(id,book_id,quote_text,note_content,created_at,updated_at)
              VALUES(?1,?1,'text','note','2026-12-27T12:00:00Z','2026-12-27T12:00:00Z')",
                [&b.id],
            )
            .unwrap();
            c.execute(
                "INSERT INTO bookmarks(id,book_id,created_at,updated_at)
              VALUES(?1,?1,'2026-12-27T12:00:00Z','2026-12-27T12:00:00Z')",
                [&b.id],
            )
            .unwrap();
            for key in ["first", "second"] {
                c.execute("INSERT INTO book_reading_cycles VALUES(?1,?2,'2026-12-26','2026-12-27T12:00:00Z',100,'2026-12-27')",params![b.id,key]).unwrap();
            }
        }
        db.record_reading_activity(sample_activity(&book.id))
            .unwrap();
        let s = db
            .get_reading_stats("2026-12-29", 7, Some(&book.id))
            .unwrap();
        assert_eq!(
            (s.total_seconds, s.books_total, s.books_finished),
            (130, 1, 1)
        );
        assert_eq!(
            (s.total_notes, s.total_highlights, s.total_bookmarks),
            (1, 1, 1)
        );
        assert_eq!(
            (
                s.session_count,
                s.session_average_seconds,
                s.listening_seconds,
                s.study_seconds
            ),
            (1, 30, 10, 10)
        );
        assert_eq!(s.formats.len(), 1);
        assert!(s.peak_hour.is_none());
        assert_eq!(s.top_books.len(), 1);
        assert_eq!(db.reading_goals("2026-12-29").unwrap().month_finished, 2);
        let s = db.get_reading_stats("2026-12-30", 1, None).unwrap();
        assert_eq!(
            (
                s.total_seconds,
                s.books_finished,
                s.total_highlights,
                s.total_bookmarks
            ),
            (0, 0, 0, 0)
        );
        assert!(
            db.get_reading_stats_with_range(
                "2026-12-29",
                7,
                Some("2026-12-28"),
                Some("2026-12-25"),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn pace_uses_real_samples_and_timeline_is_paged() {
        let dir = tempdir().unwrap();
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let mut book = Book::new("A", "A", "a", BookFormat::Pdf);
        book.page_count = 200;
        db.upsert_book(&book).unwrap();
        db.set_book_deadline(&book.id, Some("2027-01-01")).unwrap();
        for i in 0..31 {
            let mut row = sample_activity(&book.id);
            row.listening_ms = 0;
            row.study_ms = 0;
            row.date_ymd = format!("2026-12-{}", 26 + i % 3);
            db.record_reading_activity(row).unwrap();
            if i == 1 {
                assert!(
                    db.book_journey(&book.id, "2026-12-28", 0)
                        .unwrap()
                        .remaining_seconds
                        .is_none()
                );
            }
        }
        let j = db.book_journey(&book.id, "2026-12-28", 0).unwrap();
        assert!(j.has_more);
        assert_eq!(j.timeline.len(), 30);
        assert_eq!(j.daily_pages, Some(40));
        assert!(j.daily_minutes.is_some());
        assert!(j.estimated_finish.is_some());
        assert_eq!(
            db.book_journey(&book.id, "2026-12-28", 30)
                .unwrap()
                .timeline
                .len(),
            1
        );
        assert!(
            db.book_journey(&book.id, "2027-01-02", 0)
                .unwrap()
                .daily_minutes
                .is_none()
        );
    }
}
