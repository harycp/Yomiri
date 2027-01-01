//! Small per-book reader records, independent of synced preferences.
use crate::StorageEngine;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use yomiri_models::{TextAnchor, YomiriError, YomiriResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListeningPosition {
    pub chapter: u32,
    pub index: u32,
    pub excerpt: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Example {
    pub chapter: u32,
    pub anchor: Option<TextAnchor>,
    pub sentence: String,
}
#[derive(Serialize, Deserialize, Default)]
pub struct ReaderState {
    pub history: Vec<String>,
    #[serde(default)]
    pub searches: Vec<String>,
    pub listening: Option<ListeningPosition>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReaderChange {
    Lookup { word: String },
    ClearHistory,
    Search { query: String },
    ClearSearches,
    Listen { position: ListeningPosition },
    Finish,
}
fn db(err: rusqlite::Error) -> YomiriError {
    YomiriError::StorageError(err.to_string())
}
fn bad() -> YomiriError {
    YomiriError::ValidationError("Data pembaca tidak valid".into())
}
fn fetch<T: serde::de::DeserializeOwned + Default>(
    conn: &Connection,
    key: &str,
) -> YomiriResult<T> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM kv_settings WHERE key=?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(db)?;
    match raw {
        Some(raw) => Ok(serde_json::from_str(&raw)?),
        None => Ok(T::default()),
    }
}
fn save(conn: &Connection, key: &str, value: &impl Serialize) -> YomiriResult<()> {
    conn.execute(
        "INSERT INTO kv_settings(key,value_json,updated_at) VALUES(?1,?2,?3)
    ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json,updated_at=excluded.updated_at",
        params![
            key,
            serde_json::to_string(value)?,
            chrono::Utc::now().to_rfc3339()
        ],
    )
    .map_err(db)?;
    Ok(())
}
impl StorageEngine {
    pub fn reader_state(
        &self,
        book: &str,
        change: Option<ReaderChange>,
    ) -> YomiriResult<ReaderState> {
        let conn = self.lock_conn()?;
        if !conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM books WHERE id=?1)",
                [book],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db)?
        {
            return Err(bad());
        }
        let key = format!("reader:{book}");
        let mut state: ReaderState = fetch(&conn, &key)?;
        match change {
            None => return Ok(state),
            Some(ReaderChange::Lookup { word }) => {
                if word.len() > 512 || word.chars().any(|c| c.is_control() && !c.is_whitespace()) {
                    return Err(bad());
                }
                let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
                if word.is_empty() {
                    return Err(bad());
                }
                let key = word.to_lowercase();
                state.history.retain(|x| x.to_lowercase() != key);
                state.history.insert(0, word);
                state.history.truncate(20);
            }
            Some(ReaderChange::Search { query }) => {
                let query = query.trim();
                if query.is_empty() || query.len() > 1024 || query.chars().any(char::is_control) {
                    return Err(bad());
                }
                state.searches.retain(|s| !s.eq_ignore_ascii_case(query));
                state.searches.insert(0, query.to_string());
                state.searches.truncate(20);
            }
            Some(ReaderChange::ClearSearches) => state.searches.clear(),
            Some(ReaderChange::ClearHistory) => state.history.clear(),
            Some(ReaderChange::Listen { position }) => {
                if position.index > 1_000_000
                    || position.chapter > 1_000_000
                    || position.excerpt.trim().is_empty()
                    || position.excerpt.len() > 1024
                {
                    return Err(bad());
                }
                state.listening = Some(position);
            }
            Some(ReaderChange::Finish) => state.listening = None,
        }
        save(&conn, &key, &state)?;
        Ok(state)
    }

    pub fn vocab_examples(&self, vocab: &str) -> YomiriResult<Vec<Example>> {
        let conn = self.lock_conn()?;
        fetch(&conn, &format!("examples:{vocab}"))
    }
    pub fn translation_pack(&self, change: Option<&str>) -> YomiriResult<Vec<(String, String)>> {
        let key = "translation_en_id";
        let Some(data) = change else {
            let conn = self.lock_conn()?;
            return fetch(&conn, key);
        };
        if data.is_empty() {
            self.lock_conn()?
                .execute("DELETE FROM kv_settings WHERE key=?1", [key])
                .map_err(db)?;
            return Ok(vec![]);
        }
        if data.len() > 2_097_152 {
            return Err(bad());
        }
        let mut entries = Vec::new();
        for line in data
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|s| !s.trim().is_empty())
        {
            let (en, id) = line.split_once('\t').ok_or_else(bad)?;
            // Validate the raw field boundaries before trim can hide extra tabs.
            if en.chars().chain(id.chars()).any(char::is_control) {
                return Err(bad());
            }
            let (en, id) = (en.trim(), id.trim());
            if entries.len() >= 30000 || [en, id].iter().any(|s| s.is_empty() || s.len() > 512) {
                return Err(bad());
            }
            entries.push((en.to_owned(), id.to_owned()));
        }
        if entries.is_empty() {
            return Err(bad());
        }
        let conn = self.lock_conn()?;
        save(&conn, key, &entries)?;
        Ok(entries)
    }
}

pub(crate) fn add_example(conn: &Connection, vocab: &str, example: Example) -> YomiriResult<()> {
    if example.chapter > 1_000_000
        || example.sentence.len() > 8192
        || example.sentence.trim().is_empty()
        || example.anchor.as_ref().is_some_and(|a| {
            a.spine_index != example.chapter as usize
                || a.text_position.start >= a.text_position.end
                || a.text_quote.exact.trim().is_empty()
                || a.text_quote.exact.encode_utf16().count()
                    != (a.text_position.end - a.text_position.start) as usize
        })
        || serde_json::to_vec(&example)?.len() > 16384
    {
        return Err(bad());
    }
    let key = format!("examples:{vocab}");
    let mut examples: Vec<Example> = fetch(conn, &key)?;
    examples.retain(|old| {
        old.chapter != example.chapter
            || old.sentence != example.sentence
            || old.anchor.as_ref().map(|a| a.text_position.start)
                != example.anchor.as_ref().map(|a| a.text_position.start)
    });
    examples.insert(0, example);
    examples.truncate(20);
    save(conn, &key, &examples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yomiri_models::{Book, BookFormat};
    #[test]
    fn reader_changes_are_scoped_and_examples_survive_definition_edits() {
        let dir = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("Test", "Reader", "md5", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();
        let id = &book.id;
        storage
            .reader_state(
                id,
                Some(ReaderChange::Listen {
                    position: ListeningPosition {
                        chapter: 3,
                        index: 5,
                        excerpt: "Test".into(),
                    },
                }),
            )
            .unwrap();
        for i in 0..22 {
            storage
                .reader_state(
                    id,
                    Some(ReaderChange::Lookup {
                        word: i.to_string(),
                    }),
                )
                .unwrap();
        }
        for i in 0..22 {
            storage
                .reader_state(
                    id,
                    Some(ReaderChange::Search {
                        query: format!("query {i}"),
                    }),
                )
                .unwrap();
        }
        let state = storage
            .reader_state(
                id,
                Some(ReaderChange::Search {
                    query: "Query 19".into(),
                }),
            )
            .unwrap();
        assert_eq!(state.searches.len(), 20);
        assert_eq!(state.searches[0], "Query 19");
        assert!(!state.searches.contains(&"query 19".to_owned()));
        assert!(
            storage
                .reader_state(id, Some(ReaderChange::ClearSearches))
                .unwrap()
                .searches
                .is_empty()
        );
        let old: ReaderState =
            serde_json::from_str(r#"{"history":["sea"],"listening":null}"#).unwrap();
        assert!(old.searches.is_empty());
        assert_eq!(storage.reader_state(id, None).unwrap().history.len(), 20);
        assert_eq!(
            storage
                .reader_state(id, Some(ReaderChange::ClearHistory))
                .unwrap()
                .listening
                .unwrap()
                .index,
            5
        );
        let mut vid = String::new();
        for chapter in [1, 1, 2] {
            vid = storage
                .save_vocab_example(
                    id,
                    "read",
                    Some("baca"),
                    None,
                    Example {
                        chapter,
                        anchor: None,
                        sentence: "We read".into(),
                    },
                )
                .unwrap()
                .id;
        }
        storage
            .upsert_vocab_word(Some(&vid), id, "read", None, Some("membaca"), None)
            .unwrap();
        assert_eq!(storage.vocab_examples(&vid).unwrap().len(), 2);
        assert!(
            storage
                .save_vocab_example(
                    id,
                    "read",
                    None,
                    None,
                    Example {
                        chapter: 1,
                        anchor: None,
                        sentence: "".into()
                    }
                )
                .is_err()
        );
        assert_eq!(storage.vocab_examples(&vid).unwrap().len(), 2);
        storage.delete_vocab_word(&vid).unwrap();
        assert!(storage.vocab_examples(&vid).unwrap().is_empty());
        storage.purge_book(id).unwrap();
        storage.upsert_book(&book).unwrap();
        assert!(storage.reader_state(id, None).unwrap().listening.is_none());
        storage.translation_pack(Some("hello\thalo")).unwrap();
        assert!(storage.translation_pack(Some("bad")).is_err());
        assert_eq!(storage.translation_pack(None).unwrap().len(), 1);
        assert!(storage.translation_pack(Some("")).unwrap().is_empty());
    }

    #[test]
    fn malformed_pack_never_replaces_a_working_pack() {
        let dir = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let valid = storage
            .translation_pack(Some("\u{feff}red fox\trubah merah\r\n"))
            .unwrap();
        for bad in [
            "\tfox\trubah",
            "fox\t\trubah",
            "fox\trubah\t",
            "a\tb\nz\tc\td",
            "x\t\0y",
            " ",
            "a\tb\nbroken",
        ] {
            assert!(storage.translation_pack(Some(bad)).is_err(), "{bad:?}");
            assert_eq!(storage.translation_pack(None).unwrap(), valid);
        }
        assert!(
            storage
                .translation_pack(Some(&"a\tb\n".repeat(30001)))
                .is_err()
        );
        assert!(
            storage
                .translation_pack(Some(&format!("{}\tb", "é".repeat(257))))
                .is_err()
        );
        assert!(
            storage
                .translation_pack(Some(&"a".repeat(2_097_153)))
                .is_err()
        );
        assert_eq!(storage.translation_pack(None).unwrap(), valid);
    }

    #[test]
    fn history_deduplicates_unicode_and_preserves_other_books() {
        let dir = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("A", "Reader", "md1", BookFormat::Epub);
        let other = Book::new("B", "Reader", "md2", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();
        storage.upsert_book(&other).unwrap();
        for word in ["École   du matin", "école du matin"] {
            storage
                .reader_state(&book.id, Some(ReaderChange::Lookup { word: word.into() }))
                .unwrap();
        }
        assert_eq!(
            storage.reader_state(&book.id, None).unwrap().history,
            ["école du matin"]
        );
        assert!(
            storage
                .reader_state(&other.id, None)
                .unwrap()
                .history
                .is_empty()
        );
        assert!(
            storage
                .reader_state(
                    &book.id,
                    Some(ReaderChange::Lookup {
                        word: "a\0b".into()
                    })
                )
                .is_err()
        );
    }

    #[test]
    fn anchors_use_utf16_and_invalid_examples_roll_back_word_and_search() {
        use yomiri_models::VocabQuery;
        let dir = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("A", "Reader", "md1", BookFormat::Epub);
        storage.upsert_book(&book).unwrap();
        let mut anchor = TextAnchor::default();
        anchor.text_quote.exact = "📚".into();
        anchor.text_position.end = 2;
        let mut example = Example {
            chapter: 0,
            anchor: Some(anchor),
            sentence: "A 📚".into(),
        };
        let mut id = String::new();
        for chapter in 0..22 {
            example.chapter = chapter;
            example.anchor.as_mut().unwrap().spine_index = chapter as usize;
            id = storage
                .save_vocab_example(&book.id, "books", Some("buku"), None, example.clone())
                .unwrap()
                .id;
        }
        let rows = storage.vocab_examples(&id).unwrap();
        assert_eq!(rows.len(), 20);
        assert_eq!((rows[0].chapter, rows[19].chapter), (21, 2));
        example.anchor.as_mut().unwrap().text_position.end = 1;
        assert!(
            storage
                .save_vocab_example(&book.id, "books", Some("wrong"), None, example)
                .is_err()
        );
        let items = storage
            .list_vocab_words(&VocabQuery {
                search: Some("buku".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(items[0].vocab.definition.as_deref(), Some("buku"));
        assert_eq!(storage.vocab_examples(&id).unwrap().len(), 20);
    }

    #[test]
    fn listening_position_survives_reopen_and_finish_only_clears_its_book() {
        let dir = tempfile::tempdir().unwrap();
        let first = Book::new("A", "Reader", "a", BookFormat::Epub);
        let second = Book::new("B", "Reader", "b", BookFormat::Epub);
        let save = |index, excerpt: &str| {
            Some(ReaderChange::Listen {
                position: ListeningPosition {
                    chapter: 7,
                    index,
                    excerpt: excerpt.to_string(),
                },
            })
        };
        {
            let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
            for book in [&first, &second] {
                storage.upsert_book(book).unwrap();
                storage
                    .reader_state(&book.id, save(12001, "Buku 📚"))
                    .unwrap();
            }
            storage
                .reader_state(
                    &first.id,
                    Some(ReaderChange::Lookup {
                        word: "laut".into(),
                    }),
                )
                .unwrap();
            assert!(storage.reader_state(&first.id, save(0, "  ")).is_err());
            assert!(
                storage
                    .reader_state(&first.id, save(1_000_001, "invalid"))
                    .is_err()
            );
        }
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let cursor = storage
            .reader_state(&first.id, None)
            .unwrap()
            .listening
            .unwrap();
        assert_eq!(
            (cursor.chapter, cursor.index, cursor.excerpt.as_str()),
            (7, 12001, "Buku 📚")
        );
        let state = storage
            .reader_state(&first.id, Some(ReaderChange::Finish))
            .unwrap();
        assert!(state.listening.is_none());
        assert_eq!(state.history, ["laut"]);
        assert!(
            storage
                .reader_state(&second.id, None)
                .unwrap()
                .listening
                .is_some()
        );
    }
}
