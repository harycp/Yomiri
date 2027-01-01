//! Open book session pool, in-book search, cover storage, and LocalVault import pipeline.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;
use yomiri_formats::{
    BookDocument, BookSearchMatch, FixedTextSpan, SectionPayload, compute_file_fingerprint,
    guess_image_extension, md5_bytes_hex, open_book, rewrite_html_asset_urls,
    sanitize_and_scope_book_css, search_document,
};
use yomiri_models::{
    Book, BookMetadata, LayoutMode, ReadingProgress, SectionInfo, TocNode, YomiriError,
    YomiriResult,
};
use yomiri_storage::StorageEngine;

const MAX_COVER_BYTES: usize = 2 * 1024 * 1024; // 2 MiB ceiling for generated cover thumbnails

/// Payload returned to the frontend when opening a book in the reader workspace.
#[derive(Debug, Clone, Serialize)]
pub struct OpenedBookSession {
    pub book: Book,
    pub metadata: BookMetadata,
    pub layout: LayoutMode,
    pub toc: Vec<TocNode>,
    pub sections: Vec<SectionInfo>,
    pub progress: Option<ReadingProgress>,
    pub reading_pace: Option<f64>,
    pub page_dimensions: Vec<(u32, u32)>,
}

/// Per-page metadata for fixed-layout documents (dimensions, speaker notes, native hidden text overlay).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedPageMeta {
    pub page_index: usize,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub notes: Option<String>,
    pub text_overlay: Vec<FixedTextSpan>,
}

/// Thread-safe in-memory cache of opened `BookDocument` handles for instant `yomiri://` streaming.
#[derive(Default)]
pub struct BookSessionPool {
    open_docs: Mutex<HashMap<String, Arc<dyn BookDocument>>>,
}

impl BookSessionPool {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, book_id: &str) -> Option<Arc<dyn BookDocument>> {
        self.open_docs
            .lock()
            .ok()
            .and_then(|map| map.get(book_id).cloned())
    }

    pub fn insert(&self, book_id: String, doc: Arc<dyn BookDocument>) {
        if let Ok(mut map) = self.open_docs.lock() {
            map.insert(book_id, doc);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.open_docs.lock().is_ok_and(|books| books.is_empty())
    }

    pub fn remove(&self, book_id: &str) {
        if let Ok(mut map) = self.open_docs.lock() {
            map.remove(book_id);
        }
    }

    /// Returns an already-open document or lazily opens it from `StorageEngine` + `LocalVault`.
    pub fn get_or_open(
        &self,
        storage: &StorageEngine,
        book_id: &str,
    ) -> YomiriResult<Arc<dyn BookDocument>> {
        if let Some(existing) = self.get(book_id) {
            return Ok(existing);
        }

        let book = storage
            .get_book(book_id)?
            .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;
        let local_path = book.local_path.as_deref().ok_or_else(|| {
            YomiriError::NotFound("Berkas lokal buku tidak tersedia di vault".to_string())
        })?;
        let safe_path = storage.vault().validate_child_path(Path::new(local_path))?;
        let doc: Arc<dyn BookDocument> = Arc::from(yomiri_formats::engines::open_book_with_title(
            &safe_path,
            Some(book.format),
            Some(&book.title),
        )?);
        self.insert(book_id.to_string(), Arc::clone(&doc));
        Ok(doc)
    }
}

/// Imports a book file into `LocalVault`, computes MD5/partial-MD5 deduplication hashes,
/// parses metadata + cover via `yomiri-formats`, and persists it to SQLite FTS5.
pub fn import_book_into_vault(storage: &StorageEngine, source_path: &Path) -> YomiriResult<Book> {
    import_with_status(storage, source_path).map(|(book, _)| book)
}

pub fn import_with_status(
    storage: &StorageEngine,
    source_path: &Path,
) -> YomiriResult<(Book, bool)> {
    if !source_path.is_file() {
        return Err(YomiriError::NotFound(format!(
            "Berkas tidak ditemukan: {}",
            source_path.display()
        )));
    }

    let fingerprint = compute_file_fingerprint(source_path)?;

    // Deduplicate by MD5 if already present in library
    if let Some(mut existing) = storage.find_book_by_md5(&fingerprint.md5)? {
        if existing
            .local_path
            .as_deref()
            .and_then(|p| storage.vault().validate_child_path(Path::new(p)).ok())
            .is_some_and(|p| p.is_file())
        {
            return Ok((existing, true));
        }
        let restored = storage.vault().import_book_file(
            &existing.id,
            existing.format.as_str(),
            source_path,
        )?;
        storage.attach_downloaded_book_path(&existing.id, &restored.to_string_lossy())?;
        existing.local_path = Some(restored.to_string_lossy().into_owned());
        return Ok((existing, false));
    }

    let doc = open_book(source_path, None)?;
    let format = doc.format();
    let meta = doc.metadata();

    let book_id = Uuid::now_v7().to_string();
    let imported_path = storage
        .vault()
        .import_book_file(&book_id, format.as_str(), source_path)?;

    let mut cover_hash: Option<String> = None;
    if let Ok(Some(cover)) = doc.extract_cover()
        && !cover.data.is_empty()
    {
        let ext = guess_image_extension(&cover.mime_type, &cover.data);
        if storage
            .vault()
            .save_cover_bytes(&book_id, ext, &cover.data)
            .is_ok()
        {
            cover_hash = Some(md5_bytes_hex(&cover.data));
        }
    }

    let now = Utc::now();
    let book = Book {
        id: book_id,
        user_id: None,
        title: meta.title.clone(),
        author: meta.author.clone(),
        description: meta.description.clone(),
        md5: fingerprint.md5,
        partial_md5: Some(fingerprint.partial_md5),
        format,
        publisher: meta.publisher.clone(),
        file_size: fingerprint.file_size,
        page_count: i32::try_from(meta.page_count).unwrap_or(0),
        local_path: Some(imported_path.to_string_lossy().to_string()),
        remote_object_key: None,
        cover_hash,
        cover_url: None,
        cover_public_id: None,
        charset: meta.charset.clone(),
        published_at: meta.published_at.clone(),
        identifier: meta.identifier.clone(),
        language: meta.language.clone(),
        subject: meta.subject.clone(),
        rights: meta.rights.clone(),
        isbn: meta.isbn.clone(),
        layout: doc.layout_mode(),
        is_favorite: false,
        is_pinned: false,
        added_at: now,
        last_opened_at: None,
        updated_at: now,
        deleted_at: None,
    };

    if let Err(e) = storage.upsert_book(&book) {
        let _ = storage
            .vault()
            .remove_book_files(&book.id, book.local_path.as_deref());
        return Err(e);
    }
    Ok((book, false))
}

/// Opens a book in the pool, updates `last_opened_at`, and returns full reader session state
/// with authoritative SQLite `Book` metadata overlaid so internal vault UUID filenames never leak.
pub fn open_book_session(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
) -> YomiriResult<OpenedBookSession> {
    session_details(storage, pool, book_id, true)
}

/// Reading a reference must not change recents, progress, or resume history.
pub fn reference_session(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
) -> YomiriResult<OpenedBookSession> {
    // Check the current library record even when the parser is still pooled.
    let book = storage
        .get_book(book_id)?
        .filter(|b| b.deleted_at.is_none() && b.local_path.is_some())
        .ok_or_else(|| YomiriError::NotFound("Buku referensi tidak tersedia".into()))?;
    session_details(storage, pool, &book.id, false)
}

fn session_details(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    mark_opened: bool,
) -> YomiriResult<OpenedBookSession> {
    let doc = pool.get_or_open(storage, book_id)?;
    if mark_opened {
        storage.touch_book_opened(book_id)?;
    }
    let book = storage
        .get_book(book_id)?
        .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;
    let progress = storage.get_reading_progress(book_id)?;

    let mut metadata = doc.metadata().clone();
    if !book.title.trim().is_empty() {
        metadata.title.clone_from(&book.title);
    }
    if !book.author.trim().is_empty() {
        metadata.author.clone_from(&book.author);
    }
    if book.description.is_some() {
        metadata.description.clone_from(&book.description);
    }
    if book.publisher.is_some() {
        metadata.publisher.clone_from(&book.publisher);
    }
    if book.language.is_some() {
        metadata.language.clone_from(&book.language);
    }
    if book.isbn.is_some() {
        metadata.isbn.clone_from(&book.isbn);
    }

    Ok(OpenedBookSession {
        book,
        metadata,
        layout: doc.layout_mode(),
        toc: doc.toc().to_vec(),
        sections: doc.sections().to_vec(),
        progress,
        reading_pace: storage.recent_reading_pace(book_id)?,
        page_dimensions: doc.page_dimensions(),
    })
}

/// Returns per-page fixed-layout dimensions, speaker notes (PPTX/PPT), and hidden text spans (DjVu).
pub fn get_fixed_page_meta(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    page_index: usize,
) -> YomiriResult<FixedPageMeta> {
    let doc = pool.get_or_open(storage, book_id)?;
    let dims = doc.page_dimensions().get(page_index).copied();
    let notes = doc.section_notes(page_index);
    let text_overlay = doc.fixed_page_text_overlay(page_index).unwrap_or_default();
    Ok(FixedPageMeta {
        page_index,
        width: dims.map(|(w, _)| w),
        height: dims.map(|(_, h)| h),
        notes,
        text_overlay,
    })
}

/// Loads a reflowable section, rewrites relative image/SVG asset paths to `yomiri://` URLs,
/// and produces `.hr-book-scope`-isolated stylesheets with rewritten font/image `url(...)`.
pub fn load_rewritten_section(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    section_index: usize,
    protocol_origin: &str,
) -> YomiriResult<SectionPayload> {
    let doc = pool.get_or_open(storage, book_id)?;
    let mut payload = doc.load_section_html(section_index)?;
    let asset_prefix = format!(
        "{}/book/{}/asset",
        protocol_origin.trim_end_matches('/'),
        book_id
    );
    payload.html = rewrite_html_asset_urls(&payload.html, &payload.base_path, &asset_prefix);
    payload.scoped_css = payload
        .stylesheets
        .iter()
        .map(|sheet| {
            sanitize_and_scope_book_css(
                &sheet.css,
                &sheet.base_path,
                &asset_prefix,
                ".hr-book-scope",
            )
        })
        .filter(|css| !css.trim().is_empty())
        .collect();
    payload.stylesheets.clear();
    Ok(payload)
}

/// Runs streaming full-text search across all sections of an open book, seamlessly
/// merging local SQLite FTS5 OCR results for scanned PDFs, Comics, and DjVu pages.
pub fn search_open_book(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    query: &str,
    max_results: usize,
) -> YomiriResult<Vec<BookSearchMatch>> {
    let limit = max_results.clamp(1, 200);
    let doc = pool.get_or_open(storage, book_id)?;
    let mut matches = search_document(&*doc, query, limit);

    if matches.len() < limit
        && let Ok(ocr_hits) = storage.search_ocr_pages(book_id, query, limit - matches.len())
    {
        let existing_pages: std::collections::HashSet<usize> =
            matches.iter().map(|m| m.section_index).collect();
        let needle = query.trim().to_string();
        for hit in ocr_hits {
            let page_idx = hit.page_index as usize;
            if existing_pages.contains(&page_idx) {
                continue;
            }
            let title = doc
                .sections()
                .get(page_idx)
                .and_then(|s| s.title.clone())
                .unwrap_or_else(|| format!("Halaman {}", page_idx + 1));
            matches.push(BookSearchMatch {
                section_index: page_idx,
                section_title: format!("{title} · Teks gambar"),
                snippet: hit.snippet,
                match_text: needle.clone(),
                occurrence_in_section: 0,
            });
            if matches.len() >= limit {
                break;
            }
        }
        matches.sort_by_key(|m| (m.section_index, m.occurrence_in_section));
    }

    Ok(matches)
}

/// Saves a generated cover image (e.g. from PDF page 1 canvas) into `LocalVault` and updates SQLite.
pub fn save_book_cover_from_data_url(
    storage: &StorageEngine,
    book_id: &str,
    data_url: &str,
) -> YomiriResult<String> {
    let (mime, b64_part) = if let Some(rest) = data_url.strip_prefix("data:") {
        let Some((header, payload)) = rest.split_once(',') else {
            return Err(YomiriError::ParseError(
                "Format data URL cover tidak valid".to_string(),
            ));
        };
        let mime = header.split(';').next().unwrap_or("image/jpeg");
        (mime, payload)
    } else {
        ("image/jpeg", data_url)
    };

    let bytes = BASE64_STANDARD
        .decode(b64_part.trim())
        .map_err(|e| YomiriError::ParseError(format!("Base64 cover tidak valid: {e}")))?;

    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return Err(YomiriError::ParseError(
            "Ukuran gambar cover melebihi batas 2 MiB atau kosong".to_string(),
        ));
    }

    let ext = guess_image_extension(mime, &bytes);
    storage.vault().save_cover_bytes(book_id, ext, &bytes)?;
    let hash = md5_bytes_hex(&bytes);
    storage.update_book_cover_hash(book_id, &hash)?;
    Ok(hash)
}

/// Resolves the canonical protocol origin used by WebView
/// (`http://yomiri.localhost` on Windows WebView2 & Android WebView).
#[must_use]
pub fn default_protocol_origin() -> &'static str {
    #[cfg(any(target_os = "windows", target_os = "android"))]
    {
        "http://yomiri.localhost"
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        "yomiri://localhost"
    }
}

/// Infers a safe book/archive file extension from magic bytes and ZIP container entries
/// when an Android SAF `content://` URI omits or obscures the filename extension.
#[must_use]
pub fn sniff_book_extension(path: &Path) -> Option<&'static str> {
    use std::io::Read;
    let mut header = [0u8; 128];
    let n = std::fs::File::open(path).ok()?.read(&mut header).ok()?;
    let bytes = &header[..n];

    if bytes.starts_with(b"%PDF-") {
        return Some("pdf");
    }
    if bytes.starts_with(b"AT&TFORM") {
        return Some("djvu");
    }
    if bytes.starts_with(b"ITSF") {
        return Some("chm");
    }
    if bytes.starts_with(&[0x89, 0x9B, 0x9A, 0xDE]) {
        return Some("umd");
    }
    if bytes.starts_with(b"{\\rtf") {
        return Some("rtf");
    }
    if bytes.starts_with(b"Rar!\x1a\x07") {
        return Some("cbr");
    }
    if bytes.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some("cb7");
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return Some("doc");
    }
    if bytes.len() >= 68 {
        let sig = &bytes[60..68];
        if sig == b"BOOKMOBI" || sig == b"TEXtREAd" {
            return Some("mobi");
        }
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let f = std::fs::File::open(path).ok()?;
        let mut archive = zip::ZipArchive::new(f).ok()?;
        let mut has_image = false;
        for i in 0..archive.len().min(64) {
            let Ok(entry) = archive.by_index_raw(i) else {
                continue;
            };
            let Ok(name) = entry.name() else { continue };
            let name = name.to_ascii_lowercase();
            if name == "manifest.json" {
                return Some("hdz");
            }
            if name == "mimetype" || name == "meta-inf/container.xml" || name.ends_with(".opf") {
                return Some("epub");
            }
            if name == "word/document.xml" {
                return Some("docx");
            }
            if name == "ppt/presentation.xml" {
                return Some("pptx");
            }
            if name == "ofd.xml" {
                return Some("ofd");
            }
            if name == "fixeddocseq.fdseq" || name.ends_with(".fpage") {
                return Some("xps");
            }
            if name.ends_with(".jpg")
                || name.ends_with(".jpeg")
                || name.ends_with(".png")
                || name.ends_with(".webp")
            {
                has_image = true;
            }
        }
        if has_image {
            return Some("cbz");
        }
    }
    let text_sample = String::from_utf8_lossy(bytes);
    if text_sample.contains("<FictionBook") {
        return Some("fb2");
    }
    if text_sample.contains("<!DOCTYPE html") || text_sample.contains("<html") {
        return Some("html");
    }
    None
}

/// Resolves the validated local file path for a book inside the vault.
pub fn resolve_book_vault_path(storage: &StorageEngine, book_id: &str) -> YomiriResult<PathBuf> {
    let book = storage
        .get_book(book_id)?
        .ok_or_else(|| YomiriError::NotFound(format!("Buku tidak ditemukan: {book_id}")))?;
    let raw = book.local_path.as_deref().ok_or_else(|| {
        YomiriError::NotFound("Berkas lokal buku tidak ditemukan di vault".to_string())
    })?;
    storage.vault().validate_child_path(Path::new(raw))
}

#[cfg(test)]
mod import_tests {
    use super::*;
    #[test]
    fn referencing_a_book_does_not_mark_it_open_or_write_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(tmp.path()).unwrap();
        let source = tmp.path().join("reference.txt");
        std::fs::write(&source, b"Opening paragraph.\nChapter 1\nSecond paragraph.").unwrap();
        let (book, _) = import_with_status(&storage, &source).unwrap();
        let pool = BookSessionPool::new();
        let session = reference_session(&storage, &pool, &book.id).unwrap();
        assert_eq!(session.metadata.title, book.title);
        assert_eq!(session.toc[0].label, book.title);
        assert_eq!(
            session.sections[0].title.as_deref(),
            Some(book.title.as_str())
        );
        assert_eq!(
            storage.get_book(&book.id).unwrap().unwrap().last_opened_at,
            book.last_opened_at
        );
        assert!(storage.get_reading_progress(&book.id).unwrap().is_none());
        assert!(reference_session(&storage, &pool, "missing").is_err());
        let mut removed = book;
        removed.deleted_at = Some(chrono::Utc::now());
        storage.upsert_book(&removed).unwrap();
        assert!(reference_session(&storage, &pool, &removed.id).is_err());
        assert!(storage.get_reading_progress(&removed.id).unwrap().is_none());
    }

    #[test]
    fn reimport_keeps_id_and_repairs_missing_binary() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let storage = StorageEngine::open_in_vault(root).unwrap();
        let source = root.join("sample.txt");
        std::fs::write(&source, b"Test document with some words.").unwrap();
        let (first, duplicate) = import_with_status(&storage, &source).unwrap();
        assert!(!duplicate);
        assert!(import_with_status(&storage, &source).unwrap().1);
        std::fs::remove_file(first.local_path.unwrap()).unwrap();
        let (second, duplicate) = import_with_status(&storage, &source).unwrap();
        assert!(!duplicate);
        assert_eq!(first.id, second.id);
        assert!(Path::new(&second.local_path.unwrap()).is_file());
        assert_eq!(storage.list_books(false).unwrap().len(), 1);
    }
    #[tokio::test]
    #[ignore = "queries Wikisumber and imports one EPUB into an isolated temporary library"]
    async fn live_indonesian_book() {
        use yomiri_services::opds::{OpdsAuth, download_opds_book_to_path, fetch_opds_feed};
        let url = "https://id.wikisource.org/w/api.php";
        let auth = OpdsAuth {
            catalog_root_url: url,
            username: "",
            password: None,
            allow_local_network: false,
        };
        let feed = fetch_opds_feed(url, &auth).await.unwrap();
        let link = &feed.entries[0].acquisitions[0].href;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("sample.epub");
        let last = std::sync::atomic::AtomicU64::new(0);
        let bytes = download_opds_book_to_path(link, &auth, &file, None, |n, _| {
            assert!(n >= last.swap(n, std::sync::atomic::Ordering::Relaxed));
        })
        .await
        .unwrap();
        assert_eq!(bytes, last.into_inner());
        let storage = StorageEngine::open_in_vault(temp.path().join("vault")).unwrap();
        let (book, duplicate) = import_with_status(&storage, &file).unwrap();
        assert!(!duplicate);
        assert_eq!(book.format.as_str(), "epub");
        let (same, duplicate) = import_with_status(&storage, &file).unwrap();
        assert!(duplicate);
        assert_eq!(same.id, book.id);
        let local = resolve_book_vault_path(&storage, &book.id).unwrap();
        assert!(open_book(&local, Some(book.format)).is_ok());
        println!("EPUB verified, {} bytes", bytes);
    }
}
