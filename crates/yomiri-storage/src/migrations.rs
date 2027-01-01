use rusqlite::Connection;
use uuid::Uuid;
use yomiri_models::{YomiriError, YomiriResult};

const INITIAL_SCHEMA_SQL: &str = r#"
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS books (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    title TEXT NOT NULL,
    author TEXT NOT NULL DEFAULT '',
    description TEXT,
    md5 TEXT NOT NULL,
    partial_md5 TEXT,
    format TEXT NOT NULL,
    publisher TEXT,
    file_size INTEGER NOT NULL DEFAULT 0,
    page_count INTEGER NOT NULL DEFAULT 0,
    local_path TEXT,
    remote_object_key TEXT,
    cover_hash TEXT,
    cover_url TEXT,
    cover_public_id TEXT,
    charset TEXT,
    published_at TEXT,
    identifier TEXT,
    language TEXT,
    subject TEXT,
    rights TEXT,
    isbn TEXT,
    layout TEXT NOT NULL DEFAULT 'reflowable',
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    added_at TEXT NOT NULL,
    last_opened_at TEXT,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_books_md5 ON books(md5);
CREATE INDEX IF NOT EXISTS idx_books_updated_at ON books(updated_at);
CREATE INDEX IF NOT EXISTS idx_books_deleted_at ON books(deleted_at);

CREATE TABLE IF NOT EXISTS shelves (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    name TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS shelf_books (
    shelf_id TEXT NOT NULL,
    book_id TEXT NOT NULL,
    book_order INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    PRIMARY KEY (shelf_id, book_id),
    FOREIGN KEY (shelf_id) REFERENCES shelves(id) ON DELETE CASCADE,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS collections (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    name TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS collection_books (
    collection_id TEXT NOT NULL,
    book_id TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    PRIMARY KEY (collection_id, book_id),
    FOREIGN KEY (collection_id) REFERENCES collections(id) ON DELETE CASCADE,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS reading_progress (
    book_id TEXT PRIMARY KEY,
    user_id TEXT,
    cfi TEXT,
    xpath TEXT,
    chapter_index INTEGER NOT NULL DEFAULT 0,
    chapter_href TEXT,
    chapter_title TEXT,
    percentage REAL NOT NULL DEFAULT 0.0,
    page INTEGER NOT NULL DEFAULT 0,
    snippet_text TEXT,
    device_id TEXT,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL,
    user_id TEXT,
    chapter_title TEXT NOT NULL DEFAULT '',
    chapter_index INTEGER NOT NULL DEFAULT 0,
    quote_text TEXT NOT NULL DEFAULT '',
    cfi TEXT,
    range_json TEXT NOT NULL DEFAULT '{}',
    note_content TEXT NOT NULL DEFAULT '',
    content_format TEXT NOT NULL DEFAULT 'text',
    percentage REAL NOT NULL DEFAULT 0.0,
    highlight_style TEXT NOT NULL DEFAULT 'background',
    color_hex TEXT NOT NULL DEFAULT '#e5c07b',
    tags_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_notes_book_id ON notes(book_id);
CREATE INDEX IF NOT EXISTS idx_notes_updated_at ON notes(updated_at);

CREATE TABLE IF NOT EXISTS bookmarks (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL,
    user_id TEXT,
    cfi TEXT,
    xpath TEXT,
    label TEXT NOT NULL DEFAULT '',
    chapter_title TEXT NOT NULL DEFAULT '',
    percentage REAL NOT NULL DEFAULT 0.0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_bookmarks_book_id ON bookmarks(book_id);

CREATE TABLE IF NOT EXISTS vocab_words (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL,
    user_id TEXT,
    word TEXT NOT NULL,
    sentence TEXT,
    definition TEXT,
    chapter_title TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS reading_sessions (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL,
    user_id TEXT,
    date_ymd TEXT NOT NULL,
    duration_seconds INTEGER NOT NULL DEFAULT 0,
    device_id TEXT,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_reading_sessions_date ON reading_sessions(date_ymd);

CREATE TABLE IF NOT EXISTS plugins (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    plugin_type TEXT NOT NULL,
    display_name TEXT NOT NULL,
    icon TEXT,
    version TEXT NOT NULL,
    config_json TEXT NOT NULL DEFAULT '{}',
    script_sha256 TEXT NOT NULL,
    script_body TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS kv_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_state (
    table_name TEXT PRIMARY KEY,
    last_pulled_at TEXT,
    last_pushed_at TEXT
);

-- Full-Text Search (FTS5) virtual tables for instant library & notes search
CREATE VIRTUAL TABLE IF NOT EXISTS books_fts USING fts5(
    book_id UNINDEXED,
    title,
    author,
    description,
    publisher,
    isbn
);

CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    note_id UNINDEXED,
    book_id UNINDEXED,
    quote_text,
    note_content,
    chapter_title
);
"#;

const MIGRATION_V2_TABLES_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS book_style_overrides (
    book_id TEXT PRIMARY KEY,
    user_id TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    style_json TEXT NOT NULL DEFAULT '{}',
    custom_css TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS text_rules (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    book_id TEXT,
    name TEXT NOT NULL DEFAULT '',
    pattern TEXT NOT NULL,
    replacement TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT 'replace',
    is_regex INTEGER NOT NULL DEFAULT 0,
    case_sensitive INTEGER NOT NULL DEFAULT 0,
    highlight_color TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_text_rules_book_id ON text_rules(book_id);
CREATE INDEX IF NOT EXISTS idx_text_rules_enabled ON text_rules(enabled);

CREATE TABLE IF NOT EXISTS custom_fonts (
    id TEXT PRIMARY KEY,
    family_name TEXT NOT NULL,
    file_name TEXT NOT NULL UNIQUE,
    format TEXT NOT NULL,
    file_size INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_notes_book_chapter ON notes(book_id, chapter_index);
CREATE INDEX IF NOT EXISTS idx_notes_content_format ON notes(content_format);
CREATE UNIQUE INDEX IF NOT EXISTS idx_reading_sessions_book_date
    ON reading_sessions(book_id, date_ymd);
"#;

const MIGRATION_V3_INDEXES_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS idx_shelves_updated_at ON shelves(updated_at);
CREATE INDEX IF NOT EXISTS idx_shelf_books_updated_at ON shelf_books(updated_at);
CREATE INDEX IF NOT EXISTS idx_collections_updated_at ON collections(updated_at);
CREATE INDEX IF NOT EXISTS idx_collection_books_updated_at ON collection_books(updated_at);
CREATE INDEX IF NOT EXISTS idx_reading_progress_updated_at ON reading_progress(updated_at);
CREATE INDEX IF NOT EXISTS idx_bookmarks_updated_at ON bookmarks(updated_at);
CREATE INDEX IF NOT EXISTS idx_vocab_words_updated_at ON vocab_words(updated_at);
CREATE INDEX IF NOT EXISTS idx_reading_sessions_updated_at ON reading_sessions(updated_at);
CREATE INDEX IF NOT EXISTS idx_book_style_overrides_updated_at ON book_style_overrides(updated_at);
CREATE INDEX IF NOT EXISTS idx_text_rules_updated_at ON text_rules(updated_at);
CREATE INDEX IF NOT EXISTS idx_plugins_updated_at ON plugins(updated_at);
"#;

const MIGRATION_V4_OCR_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS ocr_pages (
    book_id TEXT NOT NULL,
    page_index INTEGER NOT NULL,
    engine TEXT NOT NULL,
    lang TEXT NOT NULL,
    width INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0,
    plain_text TEXT NOT NULL DEFAULT '',
    lines_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (book_id, page_index),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_ocr_pages_book_id ON ocr_pages(book_id);

CREATE VIRTUAL TABLE IF NOT EXISTS ocr_pages_fts USING fts5(
    book_id UNINDEXED,
    page_index UNINDEXED,
    plain_text
);
"#;

const MIGRATION_V5_ECOSYSTEM_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS local_dictionaries (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    format TEXT NOT NULL,
    dir_name TEXT NOT NULL,
    entry_file TEXT NOT NULL,
    companion_files_json TEXT NOT NULL DEFAULT '[]',
    entry_count INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1,
    priority INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_books_partial_md5 ON books(partial_md5);
CREATE INDEX IF NOT EXISTS idx_vocab_words_book_id ON vocab_words(book_id);

CREATE VIRTUAL TABLE IF NOT EXISTS vocab_words_fts USING fts5(
    vocab_id UNINDEXED,
    book_id UNINDEXED,
    word,
    sentence,
    definition,
    tokenize='unicode61'
);

INSERT INTO vocab_words_fts (vocab_id, book_id, word, sentence, definition)
SELECT id, book_id, word, COALESCE(sentence, ''), COALESCE(definition, '')
FROM vocab_words
WHERE deleted_at IS NULL;
"#;

#[must_use]
pub fn deterministic_ink_uuid(book_id: &str, page_index: u32) -> String {
    let key = format!("yomiri:ink:{book_id}:{page_index}");
    Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes()).to_string()
}

pub fn run_migrations(conn: &Connection) -> YomiriResult<()> {
    migrate_through_v6(conn)?;
    if !is_migration_applied(conn, 7)? {
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        tx.execute_batch(include_str!("reading_v7.sql"))
            .and_then(|()| tx.commit())
            .map_err(|e| YomiriError::StorageError(format!("Migration v7 failed: {e}")))?;
    }

    if !is_migration_applied(conn, 8)? {
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        tx.execute_batch(include_str!("reading_v8.sql"))
            .and_then(|()| tx.commit())
            .map_err(|e| YomiriError::StorageError(format!("Migration v8 failed: {e}")))?;
    }
    if !is_migration_applied(conn, 9)? {
        let tx = conn
            .unchecked_transaction()
            .map_err(crate::reading_activity::db)?;
        tx.execute_batch(include_str!("discovery_v9.sql"))
            .and_then(|()| tx.commit())
            .map_err(crate::reading_activity::db)?;
    }
    if !is_migration_applied(conn, 10)? {
        let tx = conn
            .unchecked_transaction()
            .map_err(crate::reading_activity::db)?;
        tx.execute_batch(include_str!("reader_v10.sql"))
            .and_then(|()| tx.commit())
            .map_err(crate::reading_activity::db)?;
    }
    Ok(())
}

fn migrate_through_v6(conn: &Connection) -> YomiriResult<()> {
    conn.execute_batch(INITIAL_SCHEMA_SQL)
        .map_err(|e| YomiriError::StorageError(format!("Migration v1 failed: {e}")))?;

    if !is_migration_applied(conn, 1)? {
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, datetime('now'))",
            [],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    if !is_migration_applied(conn, 2)? {
        ensure_column_exists(
            conn,
            "bookmarks",
            "chapter_index",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column_exists(conn, "bookmarks", "page", "INTEGER NOT NULL DEFAULT 0")?;

        // Consolidate any duplicate (book_id, date_ymd) rows before adding the unique index.
        conn.execute_batch(
            r#"
            DELETE FROM reading_sessions
            WHERE rowid NOT IN (
                SELECT MIN(rowid) FROM reading_sessions GROUP BY book_id, date_ymd
            );
            "#,
        )
        .map_err(|e| YomiriError::StorageError(format!("Migration v2 dedup failed: {e}")))?;

        conn.execute_batch(MIGRATION_V2_TABLES_SQL)
            .map_err(|e| YomiriError::StorageError(format!("Migration v2 failed: {e}")))?;

        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (2, datetime('now'))",
            [],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    if !is_migration_applied(conn, 3)? {
        ensure_column_exists(conn, "shelf_books", "deleted_at", "TEXT")?;
        ensure_column_exists(conn, "collection_books", "deleted_at", "TEXT")?;
        ensure_column_exists(conn, "reading_progress", "deleted_at", "TEXT")?;
        ensure_column_exists(conn, "reading_sessions", "deleted_at", "TEXT")?;
        ensure_column_exists(conn, "book_style_overrides", "deleted_at", "TEXT")?;

        conn.execute_batch(MIGRATION_V3_INDEXES_SQL)
            .map_err(|e| YomiriError::StorageError(format!("Migration v3 indexes failed: {e}")))?;

        // Convert legacy non-UUID `ink:<book_id>:<page_index>` IDs to deterministic UUIDv5
        // for strict PostgreSQL UUID compatibility during delta sync.
        migrate_legacy_ink_note_ids(conn)?;

        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (3, datetime('now'))",
            [],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    if !is_migration_applied(conn, 4)? {
        conn.execute_batch(MIGRATION_V4_OCR_SQL)
            .map_err(|e| YomiriError::StorageError(format!("Migration v4 OCR failed: {e}")))?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (4, datetime('now'))",
            [],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    if !is_migration_applied(conn, 5)? {
        conn.execute_batch(MIGRATION_V5_ECOSYSTEM_SQL)
            .map_err(|e| {
                YomiriError::StorageError(format!("Migration v5 ecosystem failed: {e}"))
            })?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (5, datetime('now'))",
            [],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    if !is_migration_applied(conn, 6)? {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS note_drafts (
                note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
                payload TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS resume_history (
                seq INTEGER PRIMARY KEY,
                book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
                location TEXT NOT NULL,
                payload TEXT NOT NULL,
                UNIQUE(book_id,location)
             );
             CREATE INDEX IF NOT EXISTS history_by_book ON resume_history(book_id,seq);
             INSERT INTO schema_migrations VALUES (6, datetime('now'));
             COMMIT;",
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }

    Ok(())
}

fn migrate_legacy_ink_note_ids(conn: &Connection) -> YomiriResult<()> {
    let mut legacy_rows: Vec<(String, String, i64)> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, book_id, chapter_index FROM notes WHERE id LIKE 'ink:%'")
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        for row in rows {
            legacy_rows.push(row.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
    }

    for (old_id, book_id, chapter_index) in legacy_rows {
        let page_idx = u32::try_from(chapter_index.max(0)).unwrap_or(0);
        let new_id = deterministic_ink_uuid(&book_id, page_idx);
        let existing_target: i64 = conn
            .query_row("SELECT COUNT(*) FROM notes WHERE id = ?1", [&new_id], |r| {
                r.get(0)
            })
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        if existing_target > 0 {
            conn.execute("DELETE FROM notes WHERE id = ?1", [&old_id])
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        } else {
            conn.execute("UPDATE notes SET id = ?1 WHERE id = ?2", [&new_id, &old_id])
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        }
        conn.execute(
            "UPDATE notes_fts SET note_id = ?1 WHERE note_id = ?2",
            [&new_id, &old_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    }
    Ok(())
}

fn is_migration_applied(conn: &Connection, version: i64) -> YomiriResult<bool> {
    let applied: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
            [version],
            |row| row.get(0),
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    Ok(applied > 0)
}

fn ensure_column_exists(
    conn: &Connection,
    table: &str,
    column: &str,
    col_def: &str,
) -> YomiriResult<()> {
    let pragma = format!("PRAGMA table_info({table})");
    let mut stmt = conn
        .prepare(&pragma)
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| YomiriError::StorageError(e.to_string()))?
    {
        let name: String = row
            .get(1)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        if name.eq_ignore_ascii_case(column) {
            return Ok(());
        }
    }
    let alter = format!("ALTER TABLE {table} ADD COLUMN {column} {col_def}");
    conn.execute(&alter, [])
        .map_err(|e| YomiriError::StorageError(format!("ALTER TABLE failed: {e}")))?;
    Ok(())
}

#[test]
fn upgrade_preserves_v6_anchors_daily_totals_and_tombstones() {
    let conn = Connection::open_in_memory().unwrap();
    migrate_through_v6(&conn).unwrap();
    conn.execute_batch("
        INSERT INTO books(id,title,md5,format,added_at,updated_at)
        VALUES ('a','A','one','pdf','2026-01-01','2026-01-01'),('b','B','two','pdf','2026-01-01','2026-01-01');
        INSERT INTO reading_progress(book_id,page,percentage,xpath,updated_at,deleted_at)
        VALUES ('a',49,99.5,'/p','2026-12-12T05:00:00Z',NULL),
               ('b',9,100,NULL,'2026-12-11T04:00:00Z','2026-12-11T04:00:00Z');
        INSERT INTO reading_sessions(id,book_id,date_ymd,duration_seconds,updated_at)
        VALUES ('test','a','2026-12-12',600,'2026-12-12T05:00:00Z');
        CREATE TABLE reading_session_events (test TEXT);
    ").unwrap();
    // Force a mid-migration collision. Reopening after the failure must be safe.
    assert!(run_migrations(&conn).is_err());
    assert!(!is_migration_applied(&conn, 7).unwrap());
    conn.execute_batch("DROP TABLE reading_session_events")
        .unwrap();
    conn.execute_batch("CREATE TABLE book_deadlines(test TEXT)")
        .unwrap();
    assert!(run_migrations(&conn).is_err());
    assert!(is_migration_applied(&conn, 7).unwrap());
    assert!(!is_migration_applied(&conn, 8).unwrap());
    conn.execute_batch("DROP TABLE book_deadlines").unwrap();
    run_migrations(&conn).unwrap();
    run_migrations(&conn).unwrap();
    assert!(is_migration_applied(&conn, 8).unwrap());
    let row = conn
        .query_row(
            "SELECT * FROM reading_state WHERE book_id='a'",
            [],
            crate::map_progress_row,
        )
        .unwrap();
    assert_eq!((row.page, row.xpath.as_deref()), (49, Some("/p")));
    let c = row.cycle.unwrap();
    assert!(c.started_at.is_none());
    assert_eq!(c.finished_at, Some(row.updated_at));
    for (sql, expected) in [
        ("SELECT count(*) FROM book_reading_cycles", 1),
        ("SELECT duration_seconds FROM reading_daily", 600),
        ("SELECT count(*) FROM reading_session_events", 0),
        (
            "SELECT count(*) FROM reading_state WHERE deleted_at IS NOT NULL",
            1,
        ),
    ] {
        assert_eq!(
            conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(),
            expected
        );
    }
}

#[test]
fn discovery_migrates_an_existing_v8_library_atomically() {
    let db = Connection::open_in_memory().unwrap();
    migrate_through_v6(&db).unwrap();
    db.execute_batch(include_str!("reading_v7.sql")).unwrap();
    db.execute_batch(include_str!("reading_v8.sql")).unwrap();
    db.execute_batch("INSERT INTO books(id,title,md5,format,added_at,updated_at) VALUES('a','Laut','m','pdf','date','date');
      INSERT INTO shelves(id,name,created_at,updated_at) VALUES('r','Shelf','date','date');
      INSERT INTO shelf_books(shelf_id,book_id,updated_at) VALUES('r','a','date');
      INSERT INTO notes(id,book_id,quote_text,created_at,updated_at) VALUES('n','a','text','date','date');
      INSERT INTO reading_progress(book_id,page,updated_at) VALUES('a',49,'date');
      CREATE TABLE discovery_series(conflict TEXT);").unwrap();
    assert!(run_migrations(&db).is_err());
    assert!(!is_migration_applied(&db, 9).unwrap());
    db.execute_batch("DROP TABLE discovery_series; CREATE TABLE reader_model(conflict TEXT)")
        .unwrap();
    assert!(run_migrations(&db).is_err());
    assert!(is_migration_applied(&db, 9).unwrap());
    assert!(!is_migration_applied(&db, 10).unwrap());
    assert!(db.prepare("SELECT * FROM reader_sections").is_err());
    db.execute_batch("DROP TABLE reader_model").unwrap();
    run_migrations(&db).unwrap();
    run_migrations(&db).unwrap();
    assert!(is_migration_applied(&db, 10).unwrap());
    assert_eq!(db.query_row("SELECT page FROM reading_state p JOIN notes n ON p.book_id=n.book_id JOIN shelf_books sb ON sb.book_id=n.book_id WHERE n.quote_text='text' AND sb.shelf_id='r'",[],|r|r.get::<_,i64>(0)).unwrap(),49);
}

#[test]
fn upgrades_v9_on_disk_and_restores_v10_without_changing_reading_data() {
    use crate::StorageEngine;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    let vault = crate::LocalVault::open(&root).unwrap();
    let db = Connection::open(vault.database_path()).unwrap();
    migrate_through_v6(&db).unwrap();
    for sql in [
        include_str!("reading_v7.sql"),
        include_str!("reading_v8.sql"),
        include_str!("discovery_v9.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    let stamp = "2026-12-28T08:09:10Z";
    db.execute_batch(r#"
        INSERT INTO books(id,title,md5,format,added_at,updated_at) VALUES('a','Buku','one','pdf','2026-12-28T08:09:10Z','2026-12-28T08:09:10Z');
        INSERT INTO reading_progress(book_id,chapter_index,page,percentage,xpath,snippet_text,updated_at)
        VALUES('a',48,49,51.5,'/root/p[2]','Pesan','2026-12-28T08:09:10Z');
        INSERT INTO notes(id,book_id,quote_text,range_json,created_at,updated_at,deleted_at)
        VALUES ('n','a','Pesan','{"offset":49}','2026-12-28T08:09:10Z','2026-12-28T08:09:10Z',NULL),
        ('old','a','Dihapus','{}','2026-12-28T08:09:10Z','2026-12-28T08:09:10Z','2026-12-28T08:09:10Z');
        INSERT INTO bookmarks(id,book_id,label,xpath,created_at,updated_at)
        VALUES('b','a','Tujuan','/root/p[2]','2026-12-28T08:09:10Z','2026-12-28T08:09:10Z');
        INSERT INTO ocr_pages(book_id,page_index,engine,lang,plain_text,updated_at)
        VALUES('a',48,'local','ind','Koreksi','2026-12-28T08:09:10Z');
        INSERT INTO ocr_pages_fts(book_id,page_index,plain_text) VALUES('a',48,'Koreksi');
    "#).unwrap();
    assert!(is_migration_applied(&db, 9).unwrap() && !is_migration_applied(&db, 10).unwrap());
    drop(db);
    let verify = |store: &StorageEngine| {
        let position = store.get_reading_progress("a").unwrap().unwrap();
        assert_eq!(
            (
                position.page,
                position.chapter_index,
                position.xpath.as_deref()
            ),
            (49, 48, Some("/root/p[2]"))
        );
        assert_eq!(position.snippet_text.as_deref(), Some("Pesan"));
        assert_eq!(
            store.get_note("n").unwrap().unwrap().range_json,
            r#"{"offset":49}"#
        );
        assert_eq!(
            store.get_ocr_page("a", 48).unwrap().unwrap().plain_text,
            "Koreksi"
        );
        let conn = store.lock_conn().unwrap();
        assert!(is_migration_applied(&conn, 10).unwrap());
        assert_eq!(
            conn.query_row("SELECT deleted_at FROM notes WHERE id='old'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            stamp
        );
        assert_eq!(
            conn.query_row(
                "SELECT updated_at FROM bookmarks WHERE id='b' AND xpath='/root/p[2]'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            stamp
        );
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM ocr_pages_fts WHERE ocr_pages_fts MATCH 'Koreksi'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        assert!(
            !conn
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
    };
    let store = StorageEngine::open_in_vault(&root).unwrap();
    verify(&store);
    store.index_sections("a", &[(48, "Pesan".into())]).unwrap();
    let snapshot = store.create_snapshot(2).unwrap();
    store.remove_reader_index("a").unwrap();
    store.restore_snapshot(&snapshot.file_name).unwrap();
    verify(&store);
    assert_eq!(store.phrase_candidates("a", 48, 48, "Pesan").unwrap(), [48]);
    drop(store);
    verify(&StorageEngine::open_in_vault(&root).unwrap());
}

#[cfg(test)]
#[path = "upgrade_fixture.rs"]
mod upgrade_fixture;
