CREATE TABLE reader_sections(
    id INTEGER PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    chapter INTEGER NOT NULL CHECK(chapter >= 0),
    body TEXT NOT NULL,
    bytes INTEGER NOT NULL CHECK(bytes >= 0),
    UNIQUE(book_id,chapter)
);
CREATE VIRTUAL TABLE reader_sections_fts USING fts5(
    body,content='reader_sections',content_rowid='id',tokenize='trigram'
);
CREATE TRIGGER reader_index_add AFTER INSERT ON reader_sections BEGIN
    INSERT INTO reader_sections_fts(rowid,body) VALUES(new.id,new.body);
END;
CREATE TRIGGER reader_index_drop AFTER DELETE ON reader_sections BEGIN
    INSERT INTO reader_sections_fts(reader_sections_fts,rowid,body) VALUES('delete',old.id,old.body);
END;
CREATE TABLE reader_model(id INTEGER PRIMARY KEY CHECK(id=1), digest TEXT NOT NULL CHECK(length(digest)=64),data BLOB NOT NULL CHECK(length(data)<=16777216));
INSERT INTO schema_migrations VALUES(10,datetime('now'));
