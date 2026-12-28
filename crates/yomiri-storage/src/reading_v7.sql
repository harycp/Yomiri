-- Legacy daily rows remain untouched. Only v7 sessions have reliable time-of-day data.
CREATE TABLE book_reading_cycles (
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    furthest_percentage REAL NOT NULL CHECK(furthest_percentage BETWEEN 0 AND 100),
    updated_at TEXT NOT NULL,
    PRIMARY KEY(book_id,id)
);
ALTER TABLE reading_progress ADD COLUMN cycle_id TEXT NOT NULL DEFAULT 'first';
INSERT INTO book_reading_cycles
SELECT book_id, 'first', NULL, CASE WHEN percentage >= 99.5 THEN updated_at END,
       min(100,max(0,percentage)), updated_at
FROM reading_progress WHERE deleted_at IS NULL;

CREATE VIEW reading_state AS
SELECT p.*, c.started_at, c.finished_at, c.furthest_percentage, c.updated_at AS cycle_updated
FROM reading_progress p LEFT JOIN book_reading_cycles c
ON p.book_id=c.book_id AND p.cycle_id=c.id;

-- Compact checkpoints are local to this library. Keep detailed anchors in resume_history.
CREATE TABLE reading_progress_history (
    seq INTEGER PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    cycle_id TEXT NOT NULL,
    chapter_index INTEGER NOT NULL,
    page INTEGER NOT NULL,
    percentage REAL NOT NULL,
    recorded_at TEXT NOT NULL
);
CREATE INDEX progress_history_book ON reading_progress_history(book_id,seq);

CREATE TABLE reading_session_events (
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    date_ymd TEXT NOT NULL,
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    reading_ms INTEGER NOT NULL,
    listening_ms INTEGER NOT NULL,
    study_ms INTEGER NOT NULL,
    start_percentage REAL NOT NULL,
    end_percentage REAL NOT NULL,
    device_id TEXT NOT NULL,
    platform TEXT NOT NULL,
    PRIMARY KEY(book_id,id)
);
CREATE INDEX reading_events_date ON reading_session_events(date_ymd,book_id);
CREATE INDEX reading_events_updated ON reading_session_events(updated_at);

CREATE VIEW reading_daily AS
SELECT book_id,date_ymd,duration_seconds,deleted_at FROM reading_sessions
UNION ALL
SELECT book_id,date_ymd,sum(reading_ms)/1000,NULL FROM reading_session_events
WHERE reading_ms>0 GROUP BY book_id,date_ymd;

INSERT INTO schema_migrations VALUES (7, datetime('now'));
