-- Local library preferences are separate from synchronized reading rows.
CREATE TABLE discovery_rules(name TEXT PRIMARY KEY COLLATE NOCASE, filters TEXT NOT NULL);
CREATE TABLE discovery_series(book_id TEXT PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
 name TEXT NOT NULL, volume INTEGER NOT NULL CHECK(volume BETWEEN 1 AND 99999));
CREATE INDEX series_order ON discovery_series(name,volume);
CREATE TABLE discovery_exclusions(book_id TEXT PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE);
CREATE TABLE discovery_distinct(book_id TEXT REFERENCES books(id) ON DELETE CASCADE,
 other TEXT NOT NULL, PRIMARY KEY(book_id,other));
CREATE TABLE discovery_saved(key TEXT PRIMARY KEY, details TEXT NOT NULL, wanted INTEGER NOT NULL,
 pending TEXT, checked TEXT NOT NULL);
CREATE TABLE discovery_options(id INTEGER PRIMARY KEY CHECK(id=1), hidden INTEGER NOT NULL);
CREATE TABLE discovery_origins(key TEXT NOT NULL, book_id TEXT REFERENCES books(id) ON DELETE CASCADE,
 PRIMARY KEY(key,book_id));
CREATE TABLE discovery_layout(book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
 event TEXT NOT NULL, layout TEXT NOT NULL, UNIQUE(book_id,event));
CREATE INDEX discovery_layout_book ON discovery_layout(book_id);
INSERT INTO schema_migrations VALUES(9,datetime('now'));
