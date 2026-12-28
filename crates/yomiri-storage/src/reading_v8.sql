-- Local plans. Only the latest plan applies, edits keep a history without
-- rewriting activity. The existing daily preference remains in user_settings.
CREATE TABLE reading_goal_history (
    seq INTEGER PRIMARY KEY,
    updated_at TEXT NOT NULL,
    weekly_minutes INTEGER NOT NULL,
    weekly_days INTEGER NOT NULL,
    monthly_books INTEGER NOT NULL,
    yearly_books INTEGER NOT NULL,
    challenge_start TEXT,
    challenge_days INTEGER NOT NULL
);
CREATE TABLE book_deadlines (
    book_id TEXT PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
    due_day TEXT NOT NULL
);
CREATE INDEX reading_events_book_time ON reading_session_events(book_id,started_at DESC);
CREATE INDEX reading_cycles_finish ON book_reading_cycles(finished_at) WHERE finished_at IS NOT NULL;
INSERT INTO schema_migrations VALUES (8, datetime('now'));
