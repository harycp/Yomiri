//! Bounded reader work. The caller requests the next batch only while its panel
//! is active. A protected request never extracts the current or a future section.
use crate::AppState;
use serde::{Deserialize, Serialize};
use tauri::State;
use yomiri_formats::study::{
    Batch, MAX_RELATED, MatchMode, Matcher, Recap, is_related_term, normalize, recap,
};
use yomiri_storage::reader_index::{IndexUsage, MAX_SECTION, PackageUsage};

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    All,
    Text,
    Ocr,
    Notes,
    Highlights,
}

#[derive(Deserialize)]
pub struct StudyRequest {
    pub start: u32,
    pub through: u32,
    pub fence: Option<u32>,
    pub prefix: String,
    pub source: Source,
    pub mode: MatchMode,
    pub query: String,
    #[serde(default)]
    pub related: Vec<String>,
    pub build: bool,
}

fn safe_limit(req: &StudyRequest, total: u32) -> Result<u32, String> {
    if total == 0
        || req.start > req.through
        || req.through >= total
        || req.fence.is_some_and(|f| f >= total)
        || req.query.len() > 1024
        || req.prefix.len() > MAX_SECTION
        || req.related.len() > MAX_RELATED
        || req.related.iter().any(|s| !is_related_term(s))
        || (req.mode != MatchMode::Related && !req.related.is_empty())
        || (req.mode == MatchMode::Related
            && (req.fence.is_none()
                || req.build
                || !matches!(req.source, Source::All | Source::Text | Source::Ocr)))
        || (!req.build && req.query.trim().is_empty())
        || (req.build && req.fence.is_some())
    {
        return Err("Periksa rentang atau pencarian".into());
    }
    Ok(req
        .through
        .min(req.fence.unwrap_or(req.through))
        .min(req.start.saturating_add(31)))
}

fn scan(
    storage: &yomiri_storage::StorageEngine,
    doc: &dyn yomiri_formats::BookDocument,
    book: &str,
    req: StudyRequest,
) -> Result<Batch, String> {
    let total = u32::try_from(doc.sections().len()).map_err(|_| "Terlalu banyak bagian")?;
    let mut end = safe_limit(&req, total)?;
    let mut result = Batch {
        next: req.start,
        ..Default::default()
    };
    if end < req.start {
        return Ok(result);
    }
    let mut matcher = Matcher::new(&req.query, req.mode);
    matcher.expand(req.related);
    let digital = matches!(req.source, Source::All | Source::Text);
    let annotations = matches!(req.source, Source::Notes | Source::Highlights);
    let ocr = matches!(req.source, Source::All | Source::Ocr);
    // Fast phrase path for a contiguous indexed range. Keep the protected
    // prefix in its own normal batch so the caller never has to send it early.
    let before_fence = |last: u32| {
        if req.fence == Some(last) {
            last.checked_sub(1)
        } else {
            Some(last)
        }
    };
    let phrase = matcher.phrase().filter(|_| digital && !req.build);
    let probe_end = if phrase.is_some() {
        req.through
            .min(req.fence.unwrap_or(req.through))
            .min(req.start.saturating_add(1023))
    } else {
        end
    };
    let mut indexed = Vec::new();
    if let Some(limit) =
        before_fence(probe_end).filter(|i| *i >= req.start && (digital || req.build))
    {
        indexed = storage
            .indexed_chapters(book, req.start, limit)
            .map_err(|e| e.to_string())?;
        if limit > end && indexed.len() == (limit - req.start + 1) as usize {
            end = limit;
        }
    }
    let mut recognized = Vec::new();
    let mut candidates = None;
    if let Some(last) = before_fence(end).filter(|i| *i >= req.start && !req.build) {
        if ocr {
            recognized = storage
                .recognized_range(book, req.start, last)
                .map_err(|e| e.to_string())?;
        }
        if !indexed.is_empty()
            && let Some(query) = phrase
        {
            // If FTS is unavailable, match the stored text directly.
            candidates = storage.phrase_candidates(book, req.start, last, query).ok();
        }
    }
    let mut rows = Vec::new();
    let mut visited = 0;
    for i in req.start..=end {
        result.next = i + 1;
        if req.fence == Some(i) {
            if digital {
                matcher.scan(&mut result, i, "text", None, &normalize(&req.prefix))
            }
            break;
        }
        let cached = indexed.binary_search(&i).is_ok();
        if req.build {
            if cached {
                continue;
            }
            match doc.extract_plain_text(i as usize) {
                Ok(text) if text.len() <= MAX_SECTION => {
                    visited += text.len();
                    rows.push((i, normalize(&text)));
                }
                _ => result.skipped += 1,
            }
        } else {
            let fetch_text =
                digital && cached && candidates.as_ref().is_none_or(|ids| ids.contains(&i));
            let fetch_ocr = recognized.binary_search(&i).is_ok();
            if !fetch_text && !fetch_ocr && !annotations && (!digital || cached) {
                continue;
            }
            let mut layer = storage
                .chapter_source(book, i, fetch_text, fetch_ocr, annotations)
                .map_err(|e| e.to_string())?;
            if digital && !cached {
                match doc.extract_plain_text(i as usize) {
                    Ok(text) if text.len() <= MAX_SECTION => layer.digital = Some(normalize(&text)),
                    _ => result.skipped += 1,
                }
            }
            let text = layer.digital.as_deref().unwrap_or("");
            visited += text.len();
            let before = result.counts.get(&i).copied().unwrap_or(0);
            matcher.scan(&mut result, i, "text", None, text);
            if let Some(scan) = layer.ocr
                && (req.mode == MatchMode::Related
                    || result.counts.get(&i).copied().unwrap_or(0) == before)
            {
                visited += scan.len();
                matcher.scan(&mut result, i, "ocr", None, &normalize(&scan));
            }
            for (id, quote, body) in layer.annotations {
                let (kind, value) = if req.source == Source::Notes {
                    ("notes", body)
                } else {
                    ("highlights", quote)
                };
                visited += value.len();
                matcher.scan(&mut result, i, kind, Some(&id), &normalize(&value));
            }
        }
        if visited >= 2 * 1024 * 1024 {
            break;
        }
    }
    if !rows.is_empty() {
        storage
            .index_sections(book, &rows)
            .map_err(|e| e.to_string())?
    }
    if req.mode == MatchMode::Related {
        result.hits.sort_by_key(|p| std::cmp::Reverse(p.score));
        result.hits.truncate(40);
    }
    Ok(result)
}

#[tauri::command]
pub async fn study_book(
    state: State<'_, AppState>,
    book_id: String,
    request: StudyRequest,
) -> Result<Batch, String> {
    super::validate_record_id(&book_id)?;
    let storage = state.storage.clone();
    let pool = state.pool.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let doc = pool
            .get_or_open(&storage, &book_id)
            .map_err(|_| "Buku tidak tersedia")?;
        scan(&storage, &*doc, &book_id, request)
    })
    .await
    .map_err(|_| "Pencarian terhenti")?
}

#[derive(Serialize)]
pub struct Review {
    section: u32,
    source: &'static str,
    recap: Recap,
}

fn review_source(
    storage: &yomiri_storage::StorageEngine,
    doc: &dyn yomiri_formats::BookDocument,
    book_id: &str,
    chapter: u32,
    prefix: String,
) -> Result<Review, String> {
    if chapter as usize >= doc.sections().len() {
        return Err("Bagian tidak tersedia".to_string());
    }
    let mut section = chapter;
    let mut text = prefix;
    let mut source = "text";
    if text.trim().is_empty() && chapter > 0 {
        section -= 1;
        let layer = storage
            .chapter_source(book_id, section, true, true, false)
            .map_err(|e| e.to_string())?;
        text = layer
            .digital
            .or_else(|| doc.extract_plain_text(section as usize).ok())
            .unwrap_or_default();
        if text.trim().is_empty()
            && let Some(ocr) = layer.ocr
        {
            source = "ocr";
            text = ocr
        }
    }
    if text.len() > MAX_SECTION {
        return Err("Bagian terlalu panjang".into());
    }
    Ok(Review {
        section,
        source,
        recap: recap(&text),
    })
}

#[tauri::command]
pub async fn study_review(
    state: State<'_, AppState>,
    book_id: String,
    chapter: u32,
    prefix: String,
) -> Result<Review, String> {
    super::validate_record_id(&book_id)?;
    if prefix.len() > MAX_SECTION {
        return Err("Bagian terlalu panjang".into());
    }
    let storage = state.storage.clone();
    let pool = state.pool.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let doc = pool
            .get_or_open(&storage, &book_id)
            .map_err(|_| "Buku tidak tersedia")?;
        review_source(&storage, &*doc, &book_id, chapter, prefix)
    })
    .await
    .map_err(|_| "Tinjauan terhenti")?
}

#[tauri::command]
pub async fn reader_packages(state: State<'_, AppState>) -> Result<Vec<PackageUsage>, String> {
    let storage = state.storage.clone();
    tauri::async_runtime::spawn_blocking(move || {
        storage.reader_packages().map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "Data belum tersedia")?
}
#[tauri::command]
pub async fn reader_index(
    state: State<'_, AppState>,
    book_id: String,
    remove: bool,
) -> Result<IndexUsage, String> {
    super::validate_record_id(&book_id)?;
    let storage = state.storage.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if remove {
            storage
                .remove_reader_index(&book_id)
                .map_err(|e| e.to_string())?;
        }
        storage.index_usage(&book_id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "Indeks tidak tersedia")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use yomiri_models::{Book, BookFormat};

    #[test]
    fn assistant_requires_a_fence_and_bounded_expansion() {
        let mut r = StudyRequest {
            start: 0,
            through: 1,
            fence: None,
            prefix: String::new(),
            source: Source::All,
            mode: MatchMode::Related,
            query: "laut".into(),
            related: vec![],
            build: false,
        };
        assert!(safe_limit(&r, 2).is_err());
        r.fence = Some(0);
        assert_eq!(safe_limit(&r, 2).unwrap(), 0);
        r.related = vec!["samudra".into(); 9];
        assert!(safe_limit(&r, 2).is_err());
        r.related = vec!["dua kata".into()];
        assert!(safe_limit(&r, 2).is_err());
    }

    #[test]
    fn indexed_thousand_section_search_keeps_accurate_counts_across_batches() {
        let tmp = tempfile::tempdir().unwrap();
        let storage = yomiri_storage::StorageEngine::open_in_vault(tmp.path()).unwrap();
        let book = Book::new("Reference", "Reader", "fixture", BookFormat::Txt);
        storage.upsert_book(&book).unwrap();
        let path = tmp.path().join("large.txt");
        let mut body = String::new();
        for i in 0..1000 {
            if i > 0 {
                body.push_str(&format!("\nChapter {i}\n"))
            }
            body.push_str(&"Buku tentang kehidupan laut. 海洋. حياة البحر. ".repeat(12));
            if i % 50 == 0 {
                body.push_str("Laut Flores.")
            }
        }
        std::fs::write(&path, body).unwrap();
        let doc = yomiri_formats::open_book(&path, Some(BookFormat::Txt)).unwrap();
        assert_eq!(doc.sections().len(), 1000);
        let run = |build| {
            let mut start = 0;
            let mut hits = 0;
            while start < 1000 {
                let batch = scan(
                    &storage,
                    &*doc,
                    &book.id,
                    StudyRequest {
                        start,
                        through: 999,
                        fence: None,
                        build,
                        prefix: String::new(),
                        query: "laut flores".into(),
                        source: Source::All,
                        mode: MatchMode::Phrase,
                        related: vec![],
                    },
                )
                .unwrap();
                assert!(batch.next > start && batch.next <= start + if build { 32 } else { 1024 });
                assert_eq!(batch.skipped, 0);
                start = batch.next;
                hits += batch.hits.len();
            }
            hits
        };
        assert_eq!(run(false), 20);
        run(true);
        assert_eq!(storage.index_usage(&book.id).unwrap().sections, 1000);
        // Chapter 500 contains a match on disk. The visible prefix does not.
        let safe = |start| {
            scan(
                &storage,
                &*doc,
                &book.id,
                StudyRequest {
                    start,
                    through: 999,
                    fence: Some(500),
                    build: false,
                    prefix: "Kehidupan laut".into(),
                    query: "laut flores".into(),
                    source: Source::All,
                    mode: MatchMode::Phrase,
                    related: vec![],
                },
            )
            .unwrap()
        };
        let before = safe(0);
        assert_eq!((before.next, before.hits.len()), (500, 10));
        let prefix = safe(before.next);
        assert_eq!((prefix.next, prefix.hits.len()), (501, 0));
        let mut samples = Vec::new();
        for _ in 0..20 {
            let t = std::time::Instant::now();
            assert_eq!(run(false), 20);
            samples.push(t.elapsed());
        }
        samples.sort();
        println!(
            "Indexed search p95 (1000 sections, 20 samples, Rust only): {:?}",
            samples[18]
        );
    }

    #[test]
    fn layered_review_uses_only_read_text_and_available_ocr() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("layered.txt");
        std::fs::write(
            &path,
            "Arthur travels.\n\nChapter 1\nArthur SPOILER.\n\nChapter 2\nArthur SPOILER.",
        )
        .unwrap();
        let storage = yomiri_storage::StorageEngine::open_in_vault(temp.path()).unwrap();
        let book = Book::new("Story", "Reader", "md5", BookFormat::Txt);
        storage.upsert_book(&book).unwrap();
        let doc = yomiri_formats::open_book(&path, Some(BookFormat::Txt)).unwrap();
        for (page_index, plain_text) in [
            "Arthur travels. Arthur reads.",
            "Arthur SPOILER.",
            "Arthur SPOILER.",
        ]
        .into_iter()
        .enumerate()
        {
            let mut page = yomiri_models::OcrPageResult {
                book_id: book.id.clone(),
                page_index: page_index as u32,
                engine: "local".into(),
                lang: "en".into(),
                width: 100,
                height: 100,
                plain_text: plain_text.into(),
                lines: vec![],
                updated_at: chrono::Utc::now(),
            };
            storage.save_ocr_scan(&mut page, None).unwrap();
        }
        let result = scan(
            &storage,
            &*doc,
            &book.id,
            StudyRequest {
                start: 0,
                through: 2,
                fence: Some(1),
                prefix: "Arthur waits.".into(),
                source: Source::All,
                mode: MatchMode::Related,
                query: "Arthur reads".into(),
                related: vec![],
                build: false,
            },
        )
        .unwrap();
        assert_eq!(result.hits.len(), 3);
        assert_eq!(result.hits[0].source, "ocr");
        assert!(result.hits.iter().all(|h| !h.snippet.contains("SPOILER")));
        storage
            .index_sections(&book.id, &[(0, String::new())])
            .unwrap();
        let review = |chapter, prefix: &str| {
            review_source(&storage, &*doc, &book.id, chapter, prefix.into())
        };
        assert!(review(0, "").unwrap().recap.sentences.is_empty());
        let older = review(1, "").unwrap();
        assert_eq!((older.section, older.source), (0, "ocr"));
        assert_eq!(older.recap.previous.unwrap().text, "Arthur reads.");
        let now = review(1, "Arthur waits.").unwrap();
        assert_eq!((now.section, now.source), (1, "text"));
        assert_eq!(now.recap.previous.unwrap().text, "Arthur waits.");
        assert!(review(3, "").is_err());
    }

    #[test]
    fn reading_fence_blocks_future_chapters_and_the_unread_tail_even_when_indexed() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("story.txt");
        std::fs::write(&path,"Arthur travels.\n\nChapter 1\nArthur lands. Arthur SPOILER.\n\nChapter 2\nArthur SPOILER.").unwrap();
        let storage = yomiri_storage::StorageEngine::open_in_vault(temp.path()).unwrap();
        let book = Book::new("Story", "Reader", "md5", BookFormat::Txt);
        storage.upsert_book(&book).unwrap();
        let doc = yomiri_formats::open_book(&path, Some(BookFormat::Txt)).unwrap();
        assert_eq!(doc.sections().len(), 3);
        let run = |fence, build, mode| {
            scan(
                &storage,
                &*doc,
                &book.id,
                StudyRequest {
                    start: 0,
                    through: 2,
                    fence,
                    build,
                    prefix: "Arthur lands.".into(),
                    query: "arthur".into(),
                    source: Source::All,
                    mode,
                    related: vec![],
                },
            )
        };
        assert!(run(Some(1), true, MatchMode::Phrase).is_err());
        assert_eq!(run(None, false, MatchMode::Phrase).unwrap().hits.len(), 4);
        for indexed in [false, true] {
            if indexed {
                run(None, true, MatchMode::Phrase).unwrap();
            }
            let assistant = run(Some(1), false, MatchMode::Related).unwrap();
            assert_eq!(assistant.hits.len(), 2);
            assert!(
                assistant
                    .hits
                    .iter()
                    .all(|h| !h.snippet.contains("SPOILER"))
            );
            let safe = run(Some(1), false, MatchMode::Phrase).unwrap();
            assert_eq!(safe.next, 2);
            assert_eq!(safe.hits.len(), 2);
            assert!(safe.hits.iter().all(|h| !h.snippet.contains("SPOILER")));
            assert_eq!(run(None, false, MatchMode::Phrase).unwrap().hits.len(), 4);
        }
        storage.remove_reader_index(&book.id).unwrap();
        assert_eq!(run(None, false, MatchMode::Phrase).unwrap().hits.len(), 4);
    }
}
