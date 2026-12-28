//! Private shelf rules, ranked discovery and reading suggestions. No network access.
use crate::{StorageEngine, reading_activity::db};
use rusqlite::{Connection, Row, params};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};
use yomiri_models::{YomiriError, YomiriResult, discovery::*};

fn invalid() -> YomiriError {
    YomiriError::ValidationError("Periksa kembali pilihan pustaka.".into())
}
fn valid(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 800 && !s.contains(char::is_control)
}
fn check(f: &Filters) -> YomiriResult<()> {
    if f.query.chars().count() > 200
        || [
            &f.language,
            &f.format,
            &f.status,
            &f.shelf,
            &f.author,
            &f.series,
        ]
        .iter()
        .any(|s| s.len() > 800)
    {
        return Err(invalid());
    }
    Ok(())
}
fn rows<T>(
    c: &Connection,
    sql: &str,
    mapper: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> YomiriResult<Vec<T>> {
    c.prepare(sql)
        .map_err(db)?
        .query_map([], mapper)
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)
}
fn pattern(q: &str) -> String {
    q.split_whitespace()
        .take(24)
        .filter(|t| t.chars().any(char::is_alphanumeric))
        .map(|x| format!("\"{}\"*", x.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}
fn matches(
    c: &Connection,
    sql: &str,
    q: &str,
    ids: &HashSet<String>,
    limit: usize,
) -> YomiriResult<Vec<Hit>> {
    let mut s = c.prepare(sql).map_err(db)?;
    let mut found = s.query([q]).map_err(db)?;
    let mut out = Vec::new();
    while let Some(r) = found.next().map_err(db)? {
        let book = r.get(0).map_err(db)?;
        if !ids.contains(&book) {
            continue;
        }
        out.push(Hit {
            book,
            label: r.get(1).map_err(db)?,
            note: r.get(2).map_err(db)?,
            chapter: r.get(3).map_err(db)?,
            page: r.get(4).map_err(db)?,
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}
impl StorageEngine {
    pub fn discovery_options(&self) -> YomiriResult<LibraryOptions> {
        let c = self.lock_conn()?;
        let mut data = LibraryOptions {
            rules: Vec::new(),
            series: rows(
                &c,
                "SELECT book_id,name,volume FROM discovery_series JOIN books ON books.id=book_id WHERE books.deleted_at IS NULL ORDER BY name,volume",
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?,
            excluded: rows(&c, "SELECT book_id FROM discovery_exclusions", |r| r.get(0))?,
            distinct: rows(&c, "SELECT book_id,other FROM discovery_distinct", |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?,
            hidden: c
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM discovery_options WHERE hidden=1)",
                    [],
                    |r| r.get(0),
                )
                .map_err(db)?,
            saved: Vec::new(),
        };
        for (n, s) in rows(
            &c,
            "SELECT name,filters FROM discovery_rules ORDER BY name",
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?)),
        )? {
            data.rules.push((n, serde_json::from_str(&s)?));
        }
        for (s, w, p) in rows(
            &c,
            "SELECT details,wanted,pending FROM discovery_saved ORDER BY checked DESC",
            |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)),
        )? {
            let mut value: Saved = serde_json::from_str(&s)?;
            value.wanted = w;
            value.pending = p;
            data.saved.push(value);
        }
        Ok(data)
    }
    pub fn change_library(&self, change: Change) -> YomiriResult<()> {
        let c = self.lock_conn()?;
        match change {
            Change::Rule { name, filters } if valid(&name) => {
                if let Some(f) = filters {
                    check(&f)?;
                    c.execute(
                        "INSERT OR REPLACE INTO discovery_rules VALUES(?,?)",
                        params![name.trim(), serde_json::to_string(&f)?],
                    )
                } else {
                    c.execute("DELETE FROM discovery_rules WHERE name=?", [name.trim()])
                }
            }
            Change::Series { book, name, volume } if valid(&book) => {
                if name.trim().is_empty() {
                    c.execute("DELETE FROM discovery_series WHERE book_id=?", [book])
                } else if valid(&name) && (1..=99999).contains(&volume) {
                    c.execute(
                        "INSERT OR REPLACE INTO discovery_series VALUES(?,?,?)",
                        params![book, name.trim(), volume],
                    )
                } else {
                    return Err(invalid());
                }
            }
            Change::Distinct { book, other } if valid(&book) && valid(&other) && book != other => c
                .execute(
                    "INSERT OR IGNORE INTO discovery_distinct VALUES(?,?)",
                    [book, other],
                ),
            Change::Exclude { book } if valid(&book) => c.execute(
                "INSERT OR IGNORE INTO discovery_exclusions VALUES(?)",
                [book],
            ),
            Change::Hide { hidden } => c.execute(
                "INSERT OR REPLACE INTO discovery_options VALUES(1,?)",
                [hidden],
            ),
            Change::Reset => c
                .execute_batch("DELETE FROM discovery_options;DELETE FROM discovery_exclusions;")
                .map(|_| 0),
            _ => return Err(invalid()),
        }
        .map_err(db)?;
        Ok(())
    }
    pub fn save_reference(&self, value: &Saved) -> YomiriResult<()> {
        let c = self.lock_conn()?;
        if !value.wanted && value.pending.is_none() {
            c.execute("DELETE FROM discovery_saved WHERE key=?", [&value.key])
                .map_err(db)?;
        } else {
            c.execute(
                "INSERT OR REPLACE INTO discovery_saved VALUES(?,?,?,?,?)",
                params![
                    value.key,
                    serde_json::to_string(value)?,
                    value.wanted,
                    value.pending,
                    value.checked
                ],
            )
            .map_err(db)?;
        }
        Ok(())
    }
    pub fn link_origin(&self, key: &str, id: &str) -> YomiriResult<()> {
        self.lock_conn()?
            .execute(
                "INSERT OR IGNORE INTO discovery_origins VALUES(?,?)",
                [key, id],
            )
            .map_err(db)?;
        Ok(())
    }
    pub fn origins(&self) -> YomiriResult<Vec<(String, String)>> {
        let c = self.lock_conn()?;
        rows(&c, "SELECT key,book_id FROM discovery_origins", |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
    }
    pub fn available_book(&self, path: Option<&str>) -> bool {
        path.and_then(|p| self.vault().validate_child_path(Path::new(p)).ok())
            .is_some_and(|p| p.is_file())
    }
    pub fn discover(&self, input: Search) -> YomiriResult<Matches> {
        let f = input.filters;
        check(&f)?;
        let limit = input.limit.clamp(12, 10000);
        let c = self.lock_conn()?;
        let q = f.query.trim().to_lowercase();
        let fts = pattern(&q);
        let code = edition(&q);
        let work_id = work(f.query.trim());
        let mut ranked = Vec::new();
        let mut ids = HashSet::new();
        let mut authors = BTreeSet::new();
        let mut series = BTreeSet::new();
        let mut found = HashSet::<String>::new();
        if !fts.is_empty() {
            let mut stmt = c
                .prepare("SELECT book_id FROM books_fts WHERE books_fts MATCH ?")
                .map_err(db)?;
            for id in stmt.query_map([&fts], |r| r.get(0)).map_err(db)? {
                found.insert(id.map_err(db)?);
            }
        }
        let mut stmt=c.prepare("SELECT b.id,b.title,b.author,b.language,b.format,b.local_path,b.isbn,b.identifier, s.name,
 CASE WHEN p.finished_at IS NOT NULL THEN 'finished' WHEN p.percentage>0 OR p.started_at IS NOT NULL THEN 'reading' ELSE 'unread' END,
 julianday('now')-julianday(coalesce(p.updated_at,b.last_opened_at))>=30,
 CASE WHEN ?1<>'' THEN EXISTS(SELECT 1 FROM shelf_books a JOIN shelves h ON h.id=a.shelf_id WHERE a.shelf_id=?1 AND a.book_id=b.id AND a.deleted_at IS NULL AND h.deleted_at IS NULL) ELSE 0 END,b.is_favorite
 FROM books b LEFT JOIN reading_state p ON b.id=p.book_id AND p.deleted_at IS NULL LEFT JOIN discovery_series s ON b.id=s.book_id
 WHERE b.deleted_at IS NULL ORDER BY s.volume,b.title COLLATE NOCASE,b.id").map_err(db)?;
        let mut active = stmt.query([&f.shelf]).map_err(db)?;
        while let Some(r) = active.next().map_err(db)? {
            let id: String = r.get(0).map_err(db)?;
            let string = |i: usize| {
                r.get::<_, Option<String>>(i)
                    .map(|s| s.unwrap_or_default())
                    .map_err(db)
            };
            let author = string(2)?;
            let name = string(8)?;
            let status = string(9)?;
            let mut tests = [
                (!f.author.is_empty()).then(|| author == f.author),
                (!f.series.is_empty()).then(|| name == f.series),
                (!f.status.is_empty()).then(|| status == f.status),
                (!f.language.is_empty()).then_some(string(3)?.eq_ignore_ascii_case(&f.language)),
                (!f.format.is_empty()).then_some(string(4)?.eq_ignore_ascii_case(&f.format)),
                (!f.shelf.is_empty()).then_some(r.get::<_, bool>(11).map_err(db)?),
                f.favorite.then_some(r.get::<_, bool>(12).map_err(db)?),
                f.stalled.then_some(
                    status == "reading"
                        && r.get::<_, Option<bool>>(10).map_err(db)?.unwrap_or(false),
                ),
            ]
            .into_iter()
            .flatten()
            .peekable();
            let any = f.any && (tests.peek().is_some() || f.available);
            let pass = if any {
                tests.any(|x| x)
            } else {
                tests.all(|x| x)
            };
            if pass != any && f.available {
                if !self.available_book(Some(&string(5)?)) {
                    continue;
                }
            } else if !pass {
                continue;
            }
            let title = string(1)?.to_lowercase();
            let by = !author.is_empty() && author.to_lowercase().contains(&q);
            let seq = !name.is_empty() && name.to_lowercase().contains(&q);
            let rank = if q.is_empty() {
                0
            } else if (work_id.is_some() && work(&string(7)?) == work_id)
                || (code.is_some()
                    && (edition(&string(6)?) == code || edition(&string(7)?) == code))
            {
                1
            } else if title == q {
                2
            } else if title.starts_with(&q) {
                3
            } else if found.contains(&id) || title.contains(&q) || by || seq {
                4
            } else {
                5
            };
            if by {
                authors.insert(author);
            }
            if seq {
                series.insert(name);
            }
            ids.insert(id.clone());
            if rank < 5 {
                ranked.push((rank, id));
            }
        }
        ranked.sort_by_key(|x| x.0);
        let mut out = Matches {
            total: ranked.len(),
            books: ranked.into_iter().take(limit).map(|(_, id)| id).collect(),
            authors: authors.into_iter().take(limit).collect(),
            series: series.into_iter().take(limit).collect(),
            ..Default::default()
        };
        if !fts.is_empty() {
            out.notes = matches(
                &c,
                "SELECT n.book_id,snippet(notes_fts,-1,'','','…',18),n.id,n.chapter_index,NULL FROM notes_fts JOIN notes n ON n.id=note_id AND n.book_id=notes_fts.book_id WHERE notes_fts MATCH ? AND n.deleted_at IS NULL AND n.content_format!='ink_svg' ORDER BY rank",
                &fts,
                &ids,
                limit,
            )?;
            out.words = matches(
                &c,
                "SELECT v.book_id,substr(v.word||' · '||coalesce(v.definition,v.sentence,''),1,240),NULL,0,NULL FROM vocab_words_fts JOIN vocab_words v ON v.id=vocab_id AND v.book_id=vocab_words_fts.book_id WHERE vocab_words_fts MATCH ? AND v.deleted_at IS NULL ORDER BY rank",
                &fts,
                &ids,
                limit,
            )?;
            if input.pages {
                out.pages = matches(
                    &c,
                    "SELECT book_id,snippet(ocr_pages_fts,2,'','','…',18),NULL,page_index,page_index FROM ocr_pages_fts WHERE ocr_pages_fts MATCH ? ORDER BY rank",
                    &fts,
                    &ids,
                    limit,
                )?;
            }
        }
        Ok(out)
    }

    pub fn picks(&self, intent: &str, minutes: u32, skip: Vec<String>) -> YomiriResult<Vec<Pick>> {
        if !matches!(intent, "resume" | "finish" | "new")
            || !matches!(minutes, 0 | 5 | 15 | 30)
            || skip.len() > 10000
        {
            return Err(invalid());
        }
        let skip: HashSet<_> = skip.into_iter().collect();
        let mut candidates = Vec::new();
        let c = self.lock_conn()?;
        let mut stmt=c.prepare("SELECT b.id,b.author,b.isbn,b.identifier,b.local_path,coalesce(p.percentage,0),s.name,s.volume,b.subject,b.title,
 coalesce(p.updated_at,b.last_opened_at,b.added_at),p.finished_at IS NOT NULL,coalesce(p.furthest_percentage,0)
 FROM books b LEFT JOIN reading_state p ON p.book_id=b.id AND p.deleted_at IS NULL LEFT JOIN discovery_series s ON b.id=s.book_id
 WHERE b.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM discovery_exclusions e WHERE e.book_id=b.id)
 ORDER BY 11 DESC,b.id").map_err(db)?;
        let mut result = stmt.query([]).map_err(db)?;
        let mut completed = HashSet::new();
        let mut interests = HashSet::new();
        let mut cache = HashMap::new();
        let mut rates=c.prepare("SELECT (end_percentage-start_percentage)*60000.0/reading_ms
 FROM reading_session_events e JOIN discovery_layout l ON l.book_id=e.book_id AND l.event=e.id
 WHERE e.book_id=?1 AND l.layout=(SELECT layout FROM discovery_layout WHERE book_id=?1 ORDER BY rowid DESC LIMIT 1)
 AND l.layout<>'' AND reading_ms>=30000 AND listening_ms=0 AND study_ms=0 AND end_percentage-start_percentage BETWEEN 0.05 AND 10
 ORDER BY started_at DESC LIMIT 12").map_err(db)?;
        while let Some(r) = result.next().map_err(db)? {
            let txt = |i: usize| {
                r.get::<_, Option<String>>(i)
                    .map(|s| s.unwrap_or_default())
                    .map_err(db)
            };
            let book = txt(0)?;
            let name = txt(6)?;
            let vol = r.get::<_, Option<i64>>(7).map_err(db)?.unwrap_or_default();
            let pct: f64 = r.get(5).map_err(db)?;
            let subject = txt(8)?;
            let done: bool = r.get(11).map_err(db)?;
            if (done || pct > 0.) && !subject.is_empty() {
                interests.insert(subject.clone());
            }
            if done {
                completed.insert((name, vol));
                continue;
            }
            if skip.contains(&book) || txt(4)?.is_empty() {
                continue;
            }
            let author = txt(1)?.to_lowercase();
            let raw = txt(3)?;
            let key = work(&raw)
                .or_else(|| edition(&txt(2).ok()?))
                .or_else(|| edition(&raw))
                .unwrap_or_else(|| {
                    format!("{}|{}", author, txt(9).unwrap_or_default().to_lowercase())
                });
            let mut span = None;
            if pct > 0. && pct >= r.get::<_, f64>(12).map_err(db)? - 0.1 {
                let mut speeds = rates
                    .query_map([&book], |r| r.get::<_, f64>(0))
                    .map_err(db)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(db)?;
                speeds.sort_by(f64::total_cmp);
                if speeds.len() >= 3 {
                    let fast = speeds[speeds.len() * 3 / 4];
                    let slow = speeds[speeds.len() / 4];
                    if fast <= slow * 3.0 {
                        let time = |v: f64| (((100. - pct) / v).ceil() as u32).max(1);
                        span = Some((time(fast), time(slow)));
                    }
                }
            }
            let fit = span.is_some_and(|(_, high)| minutes > 0 && high <= minutes);
            let base = match intent {
                "new" => {
                    if pct == 0. {
                        2000
                    } else {
                        0
                    }
                }
                "finish" => (pct * 10.) as i32,
                _ => {
                    if pct > 0. {
                        2000
                    } else {
                        0
                    }
                }
            };
            cache.insert(book.clone(), (name, vol, subject, txt(4)?));
            candidates.push((
                base + if fit { 500 } else { 0 },
                author,
                key,
                Pick {
                    book,
                    minutes: span,
                    reason: if fit {
                        "fits"
                    } else if pct >= 80. {
                        "near"
                    } else if pct > 0. {
                        "resume"
                    } else {
                        "new"
                    }
                    .into(),
                },
            ));
        }
        for (score, _, _, pick) in &mut candidates {
            let Some((name, vol, sub, _)) = cache.get(&pick.book) else {
                continue;
            };
            if *vol > 1 && completed.contains(&(name.clone(), vol - 1)) {
                *score += 100;
                if pick.reason == "new" {
                    pick.reason = "next".into();
                }
            } else if pick.reason == "new" && interests.contains(sub) {
                *score += 50;
                pick.reason = "subject".into();
            }
        }
        candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut works = HashSet::new();
        let mut writers = HashSet::new();
        let mut out = Vec::new();
        let mut rest = Vec::new();
        for (_, author, key, pick) in candidates {
            if works.contains(&key)
                || !cache
                    .get(&pick.book)
                    .is_some_and(|(_, _, _, path)| self.available_book(Some(path)))
            {
                continue;
            }
            works.insert(key);
            if author.is_empty() || writers.insert(author) {
                out.push(pick);
            } else {
                rest.push(pick);
            }
            if out.len() == 3 {
                break;
            }
        }
        out.extend(rest.into_iter().take(3 - out.len()));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yomiri_models::{Book, BookFormat};

    #[test]
    fn smart_rules_picks_and_backup_are_local() {
        let dir = tempfile::tempdir().unwrap();
        let s = StorageEngine::open_in_vault(dir.path()).unwrap();
        let mut book = Book::new("Laut", "A", "a", BookFormat::Txt);
        let source = dir.path().join("sample.txt");
        std::fs::write(&source, "Reading").unwrap();
        book.local_path = Some(
            s.vault()
                .import_book_file(&book.id, "txt", &source)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        book.language = Some("id".into());
        s.upsert_book(&book).unwrap();
        let filter = |lang: &str, any: bool| Filters {
            available: true,
            language: lang.into(),
            any,
            ..Default::default()
        };
        let count = |filters| {
            s.discover(Search {
                filters,
                ..Default::default()
            })
            .unwrap()
            .total
        };
        assert_eq!(count(filter("en", false)), 0);
        assert_eq!(count(filter("id", false)), 1);
        assert_eq!(count(filter("en", true)), 1);
        let picks = || s.picks("finish", 15, vec![]).unwrap();
        assert!(picks()[0].minutes.is_none());
        {
            let c = s.lock_conn().unwrap();
            c.execute("INSERT INTO reading_progress(book_id,percentage,updated_at)VALUES(?,90,'2020-01-01')",[&book.id]).unwrap();
            for id in 1..=3 {
                c.execute("INSERT INTO reading_session_events VALUES(?1,?2,'d','a','b',60000,0,0,89,90,'d','windows')",params![book.id,id]).unwrap();
                c.execute(
                    "INSERT INTO discovery_layout VALUES(?1,?2,'same')",
                    params![book.id, id],
                )
                .unwrap();
            }
        }
        assert_eq!(picks()[0].minutes, Some((10, 10)));
        s.change_library(Change::Exclude {
            book: book.id.clone(),
        })
        .unwrap();
        assert!(picks().is_empty());
        s.change_library(Change::Reset).unwrap();
        assert_eq!(picks().len(), 1);
        s.change_library(Change::Series {
            book: book.id.clone(),
            name: "Air".into(),
            volume: 1,
        })
        .unwrap();
        s.change_library(Change::Rule {
            name: "My rule".into(),
            filters: Some(filter("id", false)),
        })
        .unwrap();
        s.save_reference(&Saved {
            key: "a".into(),
            wanted: true,
            pending: Some("pdf".into()),
            ..Default::default()
        })
        .unwrap();
        s.save_reference(&Saved {
            key: "b".into(),
            pending: Some("pdf".into()),
            ..Default::default()
        })
        .unwrap();
        let snap = s.create_snapshot(3).unwrap();
        assert_eq!(s.discovery_options().unwrap().saved.len(), 2);
        s.restore_snapshot(&snap.file_name).unwrap();
        let options = s.discovery_options().unwrap();
        assert_eq!(options.saved.len(), 1);
        assert!(options.saved[0].pending.is_none());
        assert_eq!(options.series[0].0, book.id);
        assert_eq!(options.rules[0].0, "My rule");
    }

    #[test]
    fn local_search_preserves_scope_and_anchors() {
        let dir = tempfile::tempdir().unwrap();
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let mut b = Book::new("Café Laut", "Ani", "a", BookFormat::Pdf);
        b.isbn = Some("0306406152".into());
        b.language = Some("id".into());
        db.upsert_book(&b).unwrap();
        let other = Book::new("Café Laut", "Ali", "b", BookFormat::Epub);
        db.upsert_book(&other).unwrap();
        let find = |q: &str, pages| {
            db.discover(Search {
                filters: Filters {
                    query: q.into(),
                    ..Default::default()
                },
                pages,
                limit: 20,
            })
            .unwrap()
        };
        assert_eq!(find("978-0-306-40615-7", false).books, [b.id.as_str()]);
        assert_eq!(find("cafe", false).total, 2);
        assert!(find("\"* OR (", true).books.is_empty());
        db.change_library(Change::Series {
            book: b.id.clone(),
            name: "Samudra".into(),
            volume: 2,
        })
        .unwrap();
        assert_eq!(find("samudra", false).books, [b.id.as_str()]);
        db.change_library(Change::Rule {
            name: "laut".into(),
            filters: Some(Filters {
                language: "id".into(),
                ..Default::default()
            }),
        })
        .unwrap();
        let filters = db.discovery_options().unwrap().rules[0].1.clone();
        assert_eq!(
            db.discover(Search {
                filters,
                ..Default::default()
            })
            .unwrap()
            .books,
            [b.id.as_str()]
        );
        {
            let c = db.lock_conn().unwrap();
            c.execute("INSERT INTO notes(id,book_id,quote_text,chapter_index,created_at,updated_at) VALUES('n',?,'karang',7,'x','x')",[b.id.as_str()]).unwrap();
            c.execute(
                "INSERT INTO notes_fts(note_id,book_id,quote_text) VALUES('n',?,'karang')",
                [b.id.as_str()],
            )
            .unwrap();
            c.execute("INSERT INTO vocab_words(id,book_id,word,created_at,updated_at)VALUES('w',?,'karang','x','x')",[b.id.as_str()]).unwrap();
            c.execute(
                "INSERT INTO vocab_words_fts(vocab_id,book_id,word) VALUES('w',?,'karang')",
                [b.id.as_str()],
            )
            .unwrap();
            c.execute(
                "INSERT INTO ocr_pages_fts VALUES(?,0,'karang 海洋')",
                [b.id.as_str()],
            )
            .unwrap();
        }
        assert!(find("karang", false).pages.is_empty());
        assert_eq!(find("海洋", true).pages.len(), 1);
        let all = find("karang", true);
        assert_eq!(all.notes[0].chapter, 7);
        assert_eq!(all.words.len(), 1);
        db.soft_delete_book(&b.id).unwrap();
        let all = find("karang", true);
        assert!(all.notes.is_empty() && all.words.is_empty() && all.pages.is_empty());
        db.restore_book(&b.id).unwrap();
        assert_eq!(find("karang", true).notes.len(), 1);
        assert_eq!(find("cafe", false).total, 2);
    }
    #[test]
    #[ignore = "manual 10k/50k warm search benchmark"]
    fn benchmark_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let db = StorageEngine::open_in_vault(dir.path()).unwrap();
        let now = std::time::Instant::now();
        {
            let c = db.lock_conn().unwrap();
            c.execute_batch("BEGIN;
 WITH RECURSIVE x(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<10000)
 INSERT INTO books(id,title,format,md5,added_at,updated_at) SELECT n,'Laut '||n,'pdf',n,'x','x' FROM x;
 INSERT INTO books_fts(book_id,title) SELECT id,title FROM books;
 WITH RECURSIVE x(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<50000)
 INSERT INTO notes(id,book_id,quote_text,created_at,updated_at) SELECT n,(n%10000)+1,'karang '||n,'x','x' FROM x;
 INSERT INTO notes_fts(note_id,book_id,quote_text) SELECT id,book_id,quote_text FROM notes; COMMIT;").unwrap();
        }
        println!(
            "setup {:?}, {} bytes",
            now.elapsed(),
            db.lock_conn()
                .unwrap()
                .query_row(
                    "SELECT page_count*page_size FROM pragma_page_count(),pragma_page_size()",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap()
        );
        let mut values = vec![];
        for n in 0..105 {
            let t = std::time::Instant::now();
            let query = if n % 2 == 0 {
                format!("laut {n}")
            } else {
                format!("karang {n}")
            };
            db.discover(Search {
                filters: Filters {
                    query,
                    ..Default::default()
                },
                pages: false,
                limit: 18,
            })
            .unwrap();
            if n >= 5 {
                values.push(t.elapsed())
            }
        }
        values.sort();
        println!("p95 {:?}", values[94]);
    }
}
