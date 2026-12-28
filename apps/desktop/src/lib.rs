//! Tauri v2 desktop host registering the `yomiri://` streaming protocol and Phase 1–5 IPC commands.

mod dict_session;
mod ecosystem;
mod keyring_vault;
mod permissions;
mod protocol;
use permissions::{Feature, Permissions};
mod session;
mod sync_manager;
mod updates;

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use base64::Engine as _;
use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_fs::{FsExt, OpenOptions as FsOpenOptions};
use uuid::Uuid;
use yomiri_formats::{BookSearchMatch, SectionPayload, md5_bytes_hex, render_note_content_safe};
use yomiri_models::{
    AnkiExportReport, AppLockMode, AppLockStatus, Book, BookStyleOverride, Bookmark,
    ConnectionTestResult, CustomFont, DictionaryLookupResult, HdzInspectReport, ImportReport,
    IntegrationsConfig, IntegrationsConfigView, KoreaderConfig, KoreaderConfigView,
    KoreaderSyncReport, LocalDictionary, MetadataCandidate, MetadataSearchQuery, Note,
    NoteContentFormat, NoteFilter, ObsidianExportReport, OcrCapabilities, OcrPageResult,
    OpdsCatalogView, OpdsFeed, PdfInkPage, ReadingProgress, ReadingStatsSummary,
    SendToKindlePayload, SendToKindleResult, Shelf, SnapshotInfo, SyncConfig, SyncConfigView,
    SyncProviderKind, SyncReport, TextRule, UpdateCheckResult, UserSettings, VocabQuery, VocabWord,
    VocabWordWithBook,
};
use yomiri_services::{download_verified_cover_bytes, ocr as local_ocr, search_metadata_direct};
use yomiri_storage::{HdzConflictPolicy, StorageEngine};

use crate::{
    dict_session::{DictSessionPool, import_local_dictionary, lookup_across_dictionaries},
    session::{
        BookSessionPool, FixedPageMeta, OpenedBookSession, default_protocol_origin,
        get_fixed_page_meta as load_fixed_page_meta, import_book_into_vault,
        load_rewritten_section, open_book_session, resolve_book_vault_path,
        save_book_cover_from_data_url, search_open_book, sniff_book_extension,
    },
    sync_manager::SyncManager,
};

mod discovery;
use discovery::*;

pub struct AppState {
    pub storage: Arc<StorageEngine>,
    pub pool: Arc<BookSessionPool>,
    pub dict_pool: Arc<DictSessionPool>,
    pub vault_dir: PathBuf,
    pub sync_manager: Arc<SyncManager>,
}

#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub vault_path: String,
    pub protocol_origin: String,
    pub engine: String,
}

#[derive(Serialize)]
struct StorageReport {
    available: Option<u64>,
    sizes: std::collections::BTreeMap<&'static str, u64>,
    total: usize,
    missing: Vec<String>,
}

#[tauri::command]
fn clear_stale_transfers(state: State<'_, AppState>) -> Result<u64, String> {
    state
        .storage
        .vault()
        .clean_stale_transfers()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn storage_report(state: State<'_, AppState>) -> Result<StorageReport, String> {
    let storage = Arc::clone(&state.storage);
    tauri::async_runtime::spawn_blocking(move || {
        let vault = storage.vault();
        let mut sizes = std::collections::BTreeMap::new();
        for (name, dir) in [
            ("Buku", vault.books_dir()),
            ("Sampul", vault.covers_dir()),
            ("Kamus", vault.dicts_dir()),
            ("Font", vault.fonts_dir()),
            ("Snapshot", vault.snapshots_dir()),
            ("Cache", vault.cache_dir()),
            ("Database", vault.database_path()),
        ] {
            let mut pending = vec![dir];
            let mut visited = std::collections::HashSet::new();
            let mut size = 0u64;
            while let Some(p) = pending.pop() {
                let Ok(meta) = fs::symlink_metadata(&p) else {
                    continue;
                };
                let Ok(canonical) = vault.validate_child_path(&p) else {
                    continue;
                };
                if meta.is_symlink() || !visited.insert(canonical) {
                    continue;
                }
                if meta.is_dir() {
                    if let Ok(entries) = fs::read_dir(p) {
                        pending.extend(entries.flatten().map(|e| e.path()));
                    }
                } else {
                    size = size.saturating_add(meta.len());
                }
            }
            sizes.insert(name, size);
        }
        let books = storage.list_books(false).map_err(|e| e.to_string())?;
        let total = books.len();
        let missing = books
            .into_iter()
            .filter(|book| {
                !book.local_path.as_deref().is_some_and(|raw| {
                    vault
                        .validate_child_path(std::path::Path::new(raw))
                        .is_ok_and(|p| p.is_file())
                })
            })
            .map(|b| b.title)
            .collect();
        Ok(StorageReport {
            available: yomiri_storage::space::available(vault.root()),
            sizes,
            total,
            missing,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        name: "Yomiri".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
        vault_path: state.vault_dir.to_string_lossy().to_string(),
        protocol_origin: default_protocol_origin().to_string(),
        engine: "Rust + Tauri v2 + SQLite FTS5".to_string(),
    }
}

#[tauri::command]
fn list_books(
    state: State<'_, AppState>,
    include_deleted: Option<bool>,
) -> Result<Vec<Book>, String> {
    state
        .storage
        .list_books(include_deleted.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_deleted_books(state: State<'_, AppState>) -> Result<Vec<Book>, String> {
    state
        .storage
        .list_deleted_books()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn search_books(state: State<'_, AppState>, query: String) -> Result<Vec<Book>, String> {
    state
        .storage
        .search_books_fts(&query)
        .map_err(|e| e.to_string())
}

fn import_path_or_hdz(
    storage: &StorageEngine,
    path: &std::path::Path,
) -> yomiri_models::YomiriResult<Book> {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("hdz"))
    {
        let report = storage.import_book_hdz(path)?;
        if let Some(book_id) = report.book_id
            && let Some(book) = storage.get_book(&book_id)?
        {
            return Ok(book);
        }
        return Err(yomiri_models::YomiriError::StorageError(
            "Gagal memuat buku hasil impor .hdz".to_string(),
        ));
    }
    import_book_into_vault(storage, path)
}

#[tauri::command]
fn import_book_paths(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<Book>, String> {
    let mut imported = Vec::new();
    let mut errors = Vec::new();
    for raw in paths {
        let p = PathBuf::from(&raw);
        match import_path_or_hdz(&state.storage, &p) {
            Ok(book) => imported.push(book),
            Err(err) => errors.push(format!("{}: {err}", p.display())),
        }
    }
    if imported.is_empty() && !errors.is_empty() {
        return Err(errors.join(" | "));
    }
    Ok(imported)
}

struct TempPickedFile {
    path: PathBuf,
    delete_on_drop: bool,
}

impl Drop for TempPickedFile {
    fn drop(&mut self) {
        if self.delete_on_drop {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Copies an Android SAF `content://` URI into `vault/cache/` (or uses the real path directly on desktop).
fn materialize_picked_file(
    app: &AppHandle,
    storage: &StorageEngine,
    fp: FilePath,
    default_ext: Option<&str>,
) -> Result<TempPickedFile, String> {
    if let Some(real) = fp.as_path() {
        return Ok(TempPickedFile {
            path: real.to_path_buf(),
            delete_on_drop: false,
        });
    }

    let mut reader = app
        .fs()
        .open(fp.clone(), FsOpenOptions::new().read(true).clone())
        .map_err(|e| format!("Gagal membuka berkas yang dipilih: {e}"))?;

    let cache_dir = storage
        .vault()
        .validate_child_path(&storage.vault().cache_dir())
        .map_err(|e| e.to_string())?;
    let id = Uuid::now_v7();
    let raw_tmp = cache_dir.join(format!("saf-{id}.bin"));
    let mut out = fs::File::create_new(&raw_tmp)
        .map_err(|e| format!("Gagal menyiapkan salinan sementara berkas: {e}"))?;
    let mut temp = TempPickedFile {
        path: raw_tmp.clone(),
        delete_on_drop: true,
    };
    // SAF streams need not expose a length. Keep the reserve even on unknown-size imports.
    let copied = (|| -> Result<(), String> {
        loop {
            let mut chunk = std::io::Read::take(&mut reader, 4 * 1024 * 1024);
            yomiri_storage::space::ensure(&cache_dir, 4 * 1024 * 1024)
                .map_err(|e| e.to_string())?;
            if std::io::copy(&mut chunk, &mut out)
                .map_err(|e| format!("Gagal membaca isi berkas: {e}"))?
                == 0
            {
                break;
            }
        }
        Ok(())
    })();
    drop(out);
    copied?;

    let url_ext = match &fp {
        FilePath::Url(url) => url
            .path()
            .rsplit('/')
            .next()
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .filter(|ext| !ext.is_empty() && ext.len() <= 8),
        FilePath::Path(p) => p
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase),
    };

    let detected_ext = sniff_book_extension(&raw_tmp)
        .map(str::to_string)
        .or(url_ext)
        .or_else(|| default_ext.map(str::to_string));

    let final_path = if let Some(ext) = detected_ext {
        let renamed = cache_dir.join(format!("saf-{id}.{ext}"));
        if fs::rename(&raw_tmp, &renamed).is_ok() {
            renamed
        } else {
            raw_tmp
        }
    } else {
        raw_tmp
    };

    temp.path = final_path;
    Ok(temp)
}

// Resolve native dialog labels from the same saved preference as the WebView.
fn dialog_text<T>(app: &AppHandle, indonesian: T, english: T) -> T {
    let use_english = app
        .state::<AppState>()
        .storage
        .get_settings()
        .is_ok_and(|settings| {
            settings
                .locale
                .split(['-', '_'])
                .next()
                .is_some_and(|lang| lang.eq_ignore_ascii_case("en"))
        });
    if use_english { english } else { indonesian }
}

async fn pick_files_async(
    app: &AppHandle,
    (title, filter_name): (&str, &str),
    extensions: &[&str],
) -> Option<Vec<FilePath>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut builder = app.dialog().file().set_title(title);
    #[cfg(not(target_os = "android"))]
    {
        builder = builder.add_filter(filter_name, extensions);
    }
    #[cfg(target_os = "android")]
    let _ = (filter_name, extensions);

    builder.pick_files(move |res| {
        let _ = tx.send(res);
    });
    rx.await.ok().flatten()
}

async fn pick_file_async(
    app: &AppHandle,
    (title, filter_name): (&str, &str),
    extensions: &[&str],
) -> Option<FilePath> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut builder = app.dialog().file().set_title(title);
    #[cfg(not(target_os = "android"))]
    {
        builder = builder.add_filter(filter_name, extensions);
    }
    #[cfg(target_os = "android")]
    let _ = (filter_name, extensions);

    builder.pick_file(move |res| {
        let _ = tx.send(res);
    });
    rx.await.ok().flatten()
}

async fn save_file_async(
    app: &AppHandle,
    (title, filter_name): (&str, &str),
    default_name: &str,
    extensions: &[&str],
) -> Option<FilePath> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut builder = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(default_name);
    #[cfg(not(target_os = "android"))]
    {
        builder = builder.add_filter(filter_name, extensions);
    }
    #[cfg(target_os = "android")]
    let _ = (filter_name, extensions);

    builder.save_file(move |res| {
        let _ = tx.send(res);
    });
    rx.await.ok().flatten()
}

fn export_to_picked_dest<T, F>(
    app: &AppHandle,
    storage: &StorageEngine,
    dest: FilePath,
    temp_ext: &str,
    writer_fn: F,
) -> Result<T, String>
where
    F: FnOnce(&std::path::Path) -> Result<T, String>,
{
    if let Some(real_path) = dest.as_path() {
        return writer_fn(real_path);
    }

    let cache = storage
        .vault()
        .validate_child_path(&storage.vault().cache_dir())
        .map_err(|e| e.to_string())?;
    let temp = TempPickedFile {
        path: cache.join(format!("export-{}.{temp_ext}", Uuid::now_v7())),
        delete_on_drop: true,
    };
    let tmp_path = temp.path.clone();
    let result = writer_fn(&tmp_path)?;
    let write_res = (|| -> Result<(), String> {
        let mut src = fs::File::open(&tmp_path)
            .map_err(|e| format!("Gagal membuka berkas hasil ekspor: {e}"))?;
        let mut out = app
            .fs()
            .open(
                dest,
                FsOpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .clone(),
            )
            .map_err(|e| format!("Gagal membuka tujuan penyimpanan: {e}"))?;
        std::io::copy(&mut src, &mut out)
            .map_err(|e| format!("Gagal menulis berkas ekspor: {e}"))?;
        Ok(())
    })();
    write_res?;
    Ok(result)
}

#[tauri::command]
async fn pick_and_import_books(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<Book>, String> {
    let picked = pick_files_async(
        &app,
        dialog_text(
            &app,
            ("Impor buku ke Yomiri", "Buku, dokumen & komik"),
            ("Import books into Yomiri", "Books, documents & comics"),
        ),
        &[
            "epub", "pdf", "mobi", "prc", "azw", "azw3", "kf8", "docx", "doc", "rtf", "umd", "chm",
            "xps", "oxps", "djvu", "djv", "ofd", "pptx", "ppt", "cbz", "cbr", "cbt", "cb7", "txt",
            "md", "markdown", "html", "htm", "xhtml", "mhtml", "mht", "fb2", "hdz",
        ],
    )
    .await;

    let Some(file_paths) = picked else {
        return Ok(Vec::new());
    };

    let mut imported = Vec::new();
    let mut errors = Vec::new();
    for fp in file_paths {
        match materialize_picked_file(&app, &state.storage, fp, None) {
            Ok(temp_file) => match import_path_or_hdz(&state.storage, &temp_file.path) {
                Ok(book) => imported.push(book),
                Err(err) => errors.push(format!("{}: {err}", temp_file.path.display())),
            },
            Err(err) => errors.push(err),
        }
    }
    if imported.is_empty() && !errors.is_empty() {
        return Err(errors.join(" | "));
    }
    Ok(imported)
}

#[tauri::command]
fn open_book(state: State<'_, AppState>, book_id: String) -> Result<OpenedBookSession, String> {
    let session =
        open_book_session(&state.storage, &state.pool, &book_id).map_err(|e| e.to_string())?;
    if let Some(saved) = &session.progress {
        // A full disk must never prevent opening an existing book.
        let _ = state.storage.remember_position(saved);
    }
    Ok(session)
}

#[tauri::command]
fn close_book(state: State<'_, AppState>, book_id: String) {
    state.pool.remove(&book_id);
}

#[tauri::command]
async fn read_book_raw_bytes(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<tauri::ipc::Response, String> {
    let storage = Arc::clone(&state.storage);
    let bytes = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let path = resolve_book_vault_path(&storage, &book_id).map_err(|e| e.to_string())?;
        fs::read(&path).map_err(|e| format!("Gagal membaca berkas buku: {e}"))
    })
    .await
    .map_err(|e| format!("Task baca berkas gagal: {e}"))??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn get_book_section(
    state: State<'_, AppState>,
    book_id: String,
    section_index: usize,
) -> Result<SectionPayload, String> {
    load_rewritten_section(
        &state.storage,
        &state.pool,
        &book_id,
        section_index,
        default_protocol_origin(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_in_book(
    state: State<'_, AppState>,
    book_id: String,
    query: String,
    max_results: Option<usize>,
) -> Result<Vec<BookSearchMatch>, String> {
    let storage = Arc::clone(&state.storage);
    let pool = Arc::clone(&state.pool);
    let limit = max_results.unwrap_or(80);
    tauri::async_runtime::spawn_blocking(move || {
        search_open_book(&storage, &pool, &book_id, &query, limit)
    })
    .await
    .map_err(|e| format!("Task pencarian gagal: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_book_cover(
    state: State<'_, AppState>,
    book_id: String,
    data_url: String,
) -> Result<String, String> {
    save_book_cover_from_data_url(&state.storage, &book_id, &data_url).map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_book_favorite(
    state: State<'_, AppState>,
    book_id: String,
    is_favorite: bool,
) -> Result<Book, String> {
    state
        .storage
        .update_book_flags(&book_id, Some(is_favorite), None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_book_pinned(
    state: State<'_, AppState>,
    book_id: String,
    is_pinned: bool,
) -> Result<Book, String> {
    state
        .storage
        .update_book_flags(&book_id, None, Some(is_pinned))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_book(
    state: State<'_, AppState>,
    book_id: String,
    permanent: Option<bool>,
) -> Result<(), String> {
    state.pool.remove(&book_id);
    if permanent.unwrap_or(false) {
        state
            .storage
            .purge_book(&book_id)
            .map_err(|e| e.to_string())
    } else {
        state
            .storage
            .soft_delete_book(&book_id)
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn restore_book(state: State<'_, AppState>, book_id: String) -> Result<(), String> {
    state
        .storage
        .restore_book(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_shelves(state: State<'_, AppState>) -> Result<Vec<Shelf>, String> {
    state.storage.list_shelves().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_shelf(state: State<'_, AppState>, name: String) -> Result<Shelf, String> {
    state.storage.create_shelf(&name).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_shelf(state: State<'_, AppState>, shelf_id: String) -> Result<(), String> {
    state
        .storage
        .delete_shelf(&shelf_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn assign_book_to_shelf(
    state: State<'_, AppState>,
    shelf_id: String,
    book_id: String,
) -> Result<(), String> {
    state
        .storage
        .assign_book_to_shelf(&shelf_id, &book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_book_from_shelf(
    state: State<'_, AppState>,
    shelf_id: String,
    book_id: String,
) -> Result<(), String> {
    state
        .storage
        .remove_book_from_shelf(&shelf_id, &book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_shelf_books(state: State<'_, AppState>, shelf_id: String) -> Result<Vec<Book>, String> {
    state
        .storage
        .list_shelf_books(&shelf_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_reading_progress(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Option<ReadingProgress>, String> {
    state
        .storage
        .get_reading_progress(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_all_progress(state: State<'_, AppState>) -> Result<Vec<ReadingProgress>, String> {
    state.storage.list_all_progress().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_reading_progress(
    state: State<'_, AppState>,
    mut progress: ReadingProgress,
) -> Result<Option<yomiri_models::ReadingCycle>, String> {
    validate_record_id(&progress.book_id)?;
    progress.device_id = Some(
        state
            .storage
            .get_or_create_device_id()
            .map_err(|e| e.to_string())?,
    );
    progress.deleted_at = None;
    state
        .storage
        .save_reading_progress(&progress)
        .map_err(|e| e.to_string())?;
    state
        .storage
        .get_reading_progress(&progress.book_id)
        .map(|p| p.and_then(|v| v.cycle))
        .map_err(|e| e.to_string())
}

use yomiri_storage::reading_memory::NoteDraft;

fn validate_record_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 128 || id.contains(char::is_control) {
        return Err("ID tidak valid.".into());
    }
    Ok(())
}

#[tauri::command]
fn list_resume_points(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<ReadingProgress>, String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .resume_points(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn read_note_draft(
    state: State<'_, AppState>,
    note_id: String,
) -> Result<Option<NoteDraft>, String> {
    validate_record_id(&note_id)?;
    state
        .storage
        .note_draft(&note_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn write_note_draft(
    state: State<'_, AppState>,
    note_id: String,
    draft: Option<NoteDraft>,
) -> Result<(), String> {
    validate_record_id(&note_id)?;
    state
        .storage
        .set_note_draft(&note_id, draft.as_ref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<UserSettings, String> {
    state.storage.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: UserSettings) -> Result<(), String> {
    state
        .storage
        .save_settings(&settings)
        .map_err(|e| e.to_string())
}

// =============================================================================
// Phase 2 IPC Commands: Notes, Highlights, Bookmarks, PDF Ink, Styles, Rules,
// Custom Fonts, Reading Stats, Multi-Format Export/Import, .hdz & Snapshots
// =============================================================================

#[tauri::command]
fn list_notes(state: State<'_, AppState>, filter: Option<NoteFilter>) -> Result<Vec<Note>, String> {
    state
        .storage
        .list_notes(&filter.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_note(state: State<'_, AppState>, note: Note) -> Result<Note, String> {
    let saved = state
        .storage
        .upsert_note(&note)
        .map_err(|e| e.to_string())?;
    ecosystem::maybe_auto_sync_obsidian_book(&state.storage, &saved.book_id);
    Ok(saved)
}

#[tauri::command]
fn delete_note(state: State<'_, AppState>, note_id: String) -> Result<(), String> {
    let book_id_opt = state
        .storage
        .list_notes(&NoteFilter::default())
        .ok()
        .and_then(|all| all.into_iter().find(|n| n.id == note_id).map(|n| n.book_id));
    state
        .storage
        .delete_note(&note_id)
        .map_err(|e| e.to_string())?;
    if let Some(bid) = book_id_opt {
        ecosystem::maybe_auto_sync_obsidian_book(&state.storage, &bid);
    }
    Ok(())
}

#[tauri::command]
fn list_note_tags(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.storage.list_note_tags().map_err(|e| e.to_string())
}

#[tauri::command]
fn render_note_preview(content: String, format: NoteContentFormat) -> String {
    render_note_content_safe(&content, format)
}

#[tauri::command]
fn list_bookmarks(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<Vec<Bookmark>, String> {
    state
        .storage
        .list_bookmarks(book_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_bookmark(state: State<'_, AppState>, bookmark: Bookmark) -> Result<Bookmark, String> {
    state
        .storage
        .create_bookmark(&bookmark)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_bookmark(state: State<'_, AppState>, bookmark_id: String) -> Result<(), String> {
    state
        .storage
        .delete_bookmark(&bookmark_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_pdf_ink_page(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
) -> Result<PdfInkPage, String> {
    state
        .storage
        .get_pdf_ink_page(&book_id, page_index)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_pdf_ink_page(state: State<'_, AppState>, page: PdfInkPage) -> Result<PdfInkPage, String> {
    state
        .storage
        .save_pdf_ink_page(&page)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_pdf_ink_page(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
) -> Result<(), String> {
    state
        .storage
        .clear_pdf_ink_page(&book_id, page_index)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_book_style_override(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Option<BookStyleOverride>, String> {
    state
        .storage
        .get_book_style_override(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_book_style_override(
    state: State<'_, AppState>,
    override_cfg: BookStyleOverride,
) -> Result<BookStyleOverride, String> {
    state
        .storage
        .save_book_style_override(&override_cfg)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_book_style_override(state: State<'_, AppState>, book_id: String) -> Result<(), String> {
    state
        .storage
        .delete_book_style_override(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_text_rules(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<Vec<TextRule>, String> {
    state
        .storage
        .list_text_rules(book_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_text_rule(state: State<'_, AppState>, rule: TextRule) -> Result<TextRule, String> {
    state
        .storage
        .upsert_text_rule(&rule)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_text_rule(state: State<'_, AppState>, rule_id: String) -> Result<(), String> {
    state
        .storage
        .delete_text_rule(&rule_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_custom_fonts(state: State<'_, AppState>) -> Result<Vec<CustomFont>, String> {
    state.storage.list_custom_fonts().map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_and_import_font(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<CustomFont>, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            (
                "Impor font kustom (.ttf, .otf, .woff, .woff2)",
                "Berkas font",
            ),
            ("Import custom font (.ttf, .otf, .woff, .woff2)", "Fonts"),
        ),
        &["ttf", "otf", "woff", "woff2"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("ttf"))?;

    state
        .storage
        .import_custom_font(&temp.path)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_custom_font(state: State<'_, AppState>, font_id: String) -> Result<(), String> {
    state
        .storage
        .delete_custom_font(&font_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn record_reading_activity(
    state: State<'_, AppState>,
    activity: yomiri_models::ReadingActivity,
    layout: Option<String>,
) -> Result<(), String> {
    validate_record_id(&activity.book_id)?;
    state
        .storage
        .record_layout_activity(activity, layout)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_reading_stats(
    state: State<'_, AppState>,
    today_ymd: String,
    range_days: Option<u32>,
    book_id: Option<String>,
    custom_start_ymd: Option<String>,
    custom_end_ymd: Option<String>,
) -> Result<ReadingStatsSummary, String> {
    if let Some(id) = &book_id {
        validate_record_id(id)?;
    }
    state
        .storage
        .get_reading_stats_with_range(
            &today_ymd,
            range_days.unwrap_or(30),
            custom_start_ymd.as_deref(),
            custom_end_ymd.as_deref(),
            book_id.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_reading_goals(
    state: State<'_, AppState>,
    today_ymd: String,
) -> Result<yomiri_models::GoalStatus, String> {
    state
        .storage
        .reading_goals(&today_ymd)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_reading_goals(
    state: State<'_, AppState>,
    goals: yomiri_models::ReadingGoals,
    daily_minutes: u32,
) -> Result<(), String> {
    state
        .storage
        .save_reading_goals(&goals, daily_minutes)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_book_journey(
    state: State<'_, AppState>,
    book_id: String,
    today_ymd: String,
    offset: u32,
) -> Result<yomiri_models::BookJourney, String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .book_journey(&book_id, &today_ymd, offset)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_book_deadline(
    state: State<'_, AppState>,
    book_id: String,
    due_day: Option<String>,
) -> Result<(), String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .set_book_deadline(&book_id, due_day.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn mark_book_status(
    state: State<'_, AppState>,
    book_id: String,
    status: String,
) -> Result<(), String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .mark_book_status(&book_id, &status)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_annotations(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: Option<String>,
    format: String,
    bundle_zip: Option<bool>,
) -> Result<Option<usize>, String> {
    let fmt = format.trim().to_ascii_lowercase();
    let ext = if bundle_zip.unwrap_or(false) {
        "zip".to_string()
    } else {
        fmt.clone()
    };
    let stamp = Utc::now().format("%Y%m%d");
    let default_name = format!("yomiri-notes-{stamp}.{ext}");

    let dest = save_file_async(
        &app,
        dialog_text(
            &app,
            ("Ekspor catatan & sorotan", "Berkas ekspor"),
            ("Export notes & highlights", "Export file"),
        ),
        &default_name,
        &[ext.as_str()],
    )
    .await;

    let Some(fp) = dest else {
        return Ok(None);
    };

    export_to_picked_dest(&app, &state.storage, fp, &ext, |path| {
        state
            .storage
            .export_annotations(book_id.as_deref(), &fmt, path)
            .map_err(|e| e.to_string())
    })
    .map(Some)
}

#[tauri::command]
async fn pick_and_import_annotations(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<ImportReport>, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Impor catatan & sorotan (.json / .csv)", "Anotasi"),
            ("Import notes & highlights (.json / .csv)", "Annotations"),
        ),
        &["json", "csv"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("json"))?;

    state
        .storage
        .import_annotations_from_file(&temp.path)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
struct ReaderActions(tauri::plugin::PluginHandle<tauri::Wry>);

fn decode_quote_png(data: &str) -> Result<Vec<u8>, String> {
    if data.len() > 16 * 1024 * 1024 {
        return Err("PNG terlalu besar.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "PNG tidak valid.")?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("PNG tidak valid.".into());
    }
    Ok(bytes)
}

#[tauri::command]
async fn bookmark_feedback(app: AppHandle) {
    #[cfg(target_os = "android")]
    let _ = app
        .state::<ReaderActions>()
        .0
        .run_mobile_plugin_async::<serde_json::Value>("bookmarkFeedback", ())
        .await;
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

#[tauri::command]
async fn share_quote_png(app: AppHandle, data: String) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let bytes = decode_quote_png(&data)?;
        let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
        yomiri_storage::space::ensure(&cache, bytes.len() as u64).map_err(|e| e.to_string())?;
        let directory = cache.join("quote-shares");
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let name = format!("yomiri-{}.png", Uuid::new_v4());
        let path = directory.join(&name);
        let mut temp = TempPickedFile {
            path,
            delete_on_drop: true,
        };
        fs::write(&temp.path, bytes).map_err(|e| e.to_string())?;
        app.state::<ReaderActions>()
            .0
            .run_mobile_plugin_async::<serde_json::Value>("share", serde_json::json!({"name":name}))
            .await
            .map_err(|e| e.to_string())?;
        // The recipient opens the content URI asynchronously. Android prunes it later.
        temp.delete_on_drop = false;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, data);
        Err("Berbagi langsung tersedia di Android.".into())
    }
}

fn write_quote_archive(path: &std::path::Path, slides: &[String]) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("Folder tidak ditemukan.")?;
    let size = slides.iter().map(|slide| slide.len() as u64).sum();
    yomiri_storage::space::ensure(dir, size).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipWriter::new(temp.as_file_mut());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (index, data) in slides.iter().enumerate() {
        let bytes = decode_quote_png(data)?;
        archive
            .start_file(format!("Yomiri-{:03}.png", index + 1), options)
            .map_err(|e| e.to_string())?;
        archive.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    archive.finish().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn save_quote_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    slides: Vec<String>,
) -> Result<bool, String> {
    if slides.is_empty()
        || slides.len() > 100
        || slides.iter().map(String::len).sum::<usize>() > 32 * 1024 * 1024
    {
        return Err("Ukuran arsip tidak valid.".into());
    }
    let dest = save_file_async(
        &app,
        dialog_text(
            &app,
            ("Simpan semua slide", "Arsip"),
            ("Save all slides", "Archive"),
        ),
        "Yomiri.zip",
        &["zip"],
    )
    .await;
    let Some(dest) = dest else { return Ok(false) };
    export_to_picked_dest(&app, &state.storage, dest, "zip", |path| {
        write_quote_archive(path, &slides)
    })?;
    Ok(true)
}

fn card_bytes(name: &str, extension: &str, data: &str) -> Result<Vec<u8>, String> {
    if name.len() > 128
        || !name.ends_with(&format!(".{extension}"))
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        || name.starts_with('.')
        || !matches!(extension, "png" | "svg")
        || data.len() > 32 * 1024 * 1024
    {
        return Err("Berkas kartu tidak valid.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "Gambar tidak valid.")?;
    let valid = match extension {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "svg" => bytes.starts_with(b"<svg ") && bytes.ends_with(b"</svg>"),
        _ => false,
    };
    valid
        .then_some(bytes)
        .ok_or_else(|| "Gambar tidak valid.".into())
}

fn write_card(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("Folder tidak ditemukan.")?;
    yomiri_storage::space::ensure(dir, bytes.len() as u64).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    temp.write_all(bytes).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
#[test]
fn card_export_validates_before_replacing_a_file() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("Yomiri_recap.png");
    fs::write(&file, b"previous").unwrap();
    let save = |name, extension, payload| {
        let bytes = card_bytes(name, extension, payload)?;
        write_card(&file, &bytes)
    };
    let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n");
    assert!(save("../invalid.png", "png", &png).is_err());
    assert!(save("bad.svg", "svg", &png).is_err());
    assert!(save("bad.png", "png", "not base64").is_err());
    assert_eq!(fs::read(&file).unwrap(), b"previous");
    save("Yomiri_recap.png", "png", &png).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"\x89PNG\r\n\x1a\n");
}

#[tauri::command]
async fn save_binary_export(
    app: AppHandle,
    state: State<'_, AppState>,
    default_name: String,
    extension: String,
    data_base64: String,
) -> Result<bool, String> {
    let bytes = card_bytes(&default_name, &extension, &data_base64)?;
    drop(data_base64);
    let dest = save_file_async(
        &app,
        dialog_text(&app, ("Simpan kartu", "Gambar"), ("Save card", "Image")),
        &default_name,
        &[extension.as_str()],
    )
    .await;

    let Some(fp) = dest else {
        return Ok(false);
    };

    export_to_picked_dest(&app, &state.storage, fp, &extension, |path| {
        write_card(path, &bytes)
    })?;
    Ok(true)
}

#[tauri::command]
async fn export_book_hdz(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
) -> Result<bool, String> {
    let book_title = state
        .storage
        .get_book(&book_id)
        .ok()
        .flatten()
        .map(|b| b.title)
        .unwrap_or_else(|| "book".to_string());
    let safe_name: String = book_title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(56)
        .collect();
    let default_name = format!("{}.hdz", safe_name.trim());

    let dest = save_file_async(
        &app,
        dialog_text(
            &app,
            ("Ekspor paket portabel .hdz", "Paket buku Yomiri"),
            ("Export portable .hdz package", "Yomiri book package"),
        ),
        &default_name,
        &["hdz"],
    )
    .await;

    let Some(fp) = dest else {
        return Ok(false);
    };

    export_to_picked_dest(&app, &state.storage, fp, "hdz", |path| {
        state
            .storage
            .export_book_hdz(&book_id, path)
            .map_err(|e| e.to_string())
    })?;
    Ok(true)
}

#[tauri::command]
async fn pick_and_inspect_hdz(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<HdzInspectReport>, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Impor paket portabel .hdz", "Paket buku Yomiri"),
            ("Import portable .hdz package", "Yomiri book package"),
        ),
        &["hdz"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("hdz"))?;

    state
        .storage
        .inspect_book_hdz(&temp.path)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn inspect_book_hdz_path(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<HdzInspectReport, String> {
    state
        .storage
        .inspect_book_hdz(std::path::Path::new(&source_path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn import_book_hdz_path(
    state: State<'_, AppState>,
    source_path: String,
    conflict_policy: Option<String>,
) -> Result<ImportReport, String> {
    let policy = conflict_policy
        .as_deref()
        .map(HdzConflictPolicy::parse)
        .unwrap_or_default();
    state
        .storage
        .import_book_hdz_with_policy(std::path::Path::new(&source_path), policy)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_and_import_hdz(
    app: AppHandle,
    state: State<'_, AppState>,
    conflict_policy: Option<String>,
) -> Result<Option<ImportReport>, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Impor paket portabel .hdz", "Paket buku Yomiri"),
            ("Import portable .hdz package", "Yomiri book package"),
        ),
        &["hdz"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("hdz"))?;

    let policy = conflict_policy
        .as_deref()
        .map(HdzConflictPolicy::parse)
        .unwrap_or_default();
    state
        .storage
        .import_book_hdz_with_policy(&temp.path, policy)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_snapshots(state: State<'_, AppState>) -> Result<Vec<SnapshotInfo>, String> {
    state.storage.list_snapshots().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_snapshot(state: State<'_, AppState>) -> Result<SnapshotInfo, String> {
    let limit = state
        .storage
        .get_settings()
        .map(|s| s.auto_snapshot_limit)
        .unwrap_or(30);
    state
        .storage
        .create_snapshot(limit)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn restore_snapshot(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    file_name: String,
) -> Result<(), String> {
    let _guard = state.sync_manager.pause_for_restore()?;
    if !state.pool.is_empty() {
        return Err("Tutup semua tab buku sebelum memulihkan pustaka.".into());
    }
    state.dict_pool.clear();
    session.clear();
    policy.clear();
    state
        .storage
        .restore_snapshot(&file_name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_snapshot(state: State<'_, AppState>, file_name: String) -> Result<(), String> {
    state
        .storage
        .delete_snapshot(&file_name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_full_backup(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u64>, String> {
    let stamp = Utc::now().format("%Y%m%d");
    let dest = save_file_async(
        &app,
        dialog_text(
            &app,
            ("Cadangkan perpustakaan Yomiri", "Arsip cadangan"),
            ("Back up Yomiri library", "Backup archive"),
        ),
        &format!("yomiri-backup-{stamp}.zip"),
        &["zip"],
    )
    .await;

    let Some(fp) = dest else {
        return Ok(None);
    };

    export_to_picked_dest(&app, &state.storage, fp, "zip", |path| {
        state
            .storage
            .export_full_vault_backup(path)
            .map_err(|e| e.to_string())
    })
    .map(Some)
}

#[tauri::command]
async fn pick_and_restore_full_backup(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Pulihkan perpustakaan Yomiri", "Arsip cadangan"),
            ("Restore Yomiri library", "Backup archive"),
        ),
        &["zip"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(false);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("zip"))?;

    let _guard = state.sync_manager.pause_for_restore()?;
    if !state.pool.is_empty() {
        return Err("Tutup semua tab buku sebelum memulihkan pustaka.".into());
    }
    state.dict_pool.clear();
    session.clear();
    policy.clear();
    state
        .storage
        .restore_full_vault_backup(&temp.path)
        .map(|()| true)
        .map_err(|e| e.to_string())
}

// =============================================================================
// Personal storage and mail
fn build_sync_config_view(storage: &StorageEngine) -> Result<SyncConfigView, String> {
    let config = storage.get_sync_config().map_err(|e| e.to_string())?;
    let device_id = storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    Ok(SyncConfigView {
        config,
        device_id,
        has_webdav_password: keyring_vault::has_webdav_password(),
        has_s3_secret_key: keyring_vault::has_s3_secret_key(),
        has_smtp_password: keyring_vault::has_smtp_app_password(),
    })
}

#[tauri::command]
fn get_sync_config(state: State<'_, AppState>) -> Result<SyncConfigView, String> {
    build_sync_config_view(&state.storage)
}

#[tauri::command]
fn save_sync_config(
    state: State<'_, AppState>,
    config: SyncConfig,
    webdav_password: Option<String>,
    s3_secret_key: Option<String>,
    smtp_app_password: Option<String>,
) -> Result<SyncConfigView, String> {
    let existing = state.storage.get_sync_config().map_err(|e| e.to_string())?;
    // Never reuse a stored password with a different destination or identity.
    if (existing.webdav_url != config.webdav_url
        || existing.webdav_username != config.webdav_username)
        && webdav_password.is_none()
        && keyring_vault::has_webdav_password()
    {
        return Err(
            "Alamat atau akun WebDAV berubah. Masukkan ulang sandi atau hapus sandi tersimpan."
                .into(),
        );
    }
    if (existing.s3_endpoint != config.s3_endpoint
        || existing.s3_access_key_id != config.s3_access_key_id)
        && s3_secret_key.is_none()
        && keyring_vault::has_s3_secret_key()
    {
        return Err(
            "Tujuan atau akun S3 berubah. Masukkan ulang kunci atau hapus kunci tersimpan.".into(),
        );
    }
    if existing.smtp_email != config.smtp_email
        && smtp_app_password.is_none()
        && keyring_vault::has_smtp_app_password()
    {
        return Err(
            "Pengirim berubah. Masukkan ulang sandi aplikasi atau hapus sandi tersimpan.".into(),
        );
    }
    if let Some(pwd) = webdav_password {
        keyring_vault::save_webdav_password(Some(&pwd)).map_err(|e| e.to_string())?;
    }
    if let Some(sk) = s3_secret_key {
        keyring_vault::save_s3_secret_key(Some(&sk)).map_err(|e| e.to_string())?;
    }
    if let Some(smtp) = smtp_app_password {
        keyring_vault::save_smtp_app_password(Some(&smtp)).map_err(|e| e.to_string())?;
    }

    let mut to_save = config;
    to_save.auto_sync_on_startup = false;
    to_save.auto_sync_on_book_close = false;
    to_save.auto_sync_interval_minutes = 0;
    // Preserve operational runtime status unless provider explicitly changed
    if existing.provider == to_save.provider {
        if to_save.last_sync_at.is_none() {
            to_save.last_sync_at = existing.last_sync_at;
        }
        if to_save.last_sync_status.is_empty() {
            to_save.last_sync_status = existing.last_sync_status;
        }
    } else {
        to_save.needs_reauth = false;
        to_save.last_error = None;
    }

    state
        .storage
        .save_sync_config(&to_save)
        .map_err(|e| e.to_string())?;
    build_sync_config_view(&state.storage)
}

#[tauri::command]
async fn pick_sync_folder(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err("Sinkronisasi folder lokal hanya tersedia di komputer. Gunakan berkas HDZ, WebDAV, atau S3 di ponsel.".to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let picked = app
            .dialog()
            .file()
            .set_title(dialog_text(
                &app,
                "Pilih folder sinkronisasi",
                "Choose a sync folder",
            ))
            .blocking_pick_folder();
        Ok(picked.and_then(|fp| fp.as_path().map(|p| p.to_string_lossy().to_string())))
    }
}

#[tauri::command]
async fn test_sync_connection(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
) -> Result<ConnectionTestResult, String> {
    let cfg = state.storage.get_sync_config().map_err(|e| e.to_string())?;
    let secrets = keyring_vault::load_sync_secrets();
    let test = async {
        yomiri_sync::test_sync_connection(&cfg, &secrets)
            .await
            .map_err(|e| e.to_string())
    };
    if matches!(
        cfg.provider,
        SyncProviderKind::S3Compatible | SyncProviderKind::WebDav
    ) {
        policy.run(Feature::Sync, test).await
    } else {
        test.await
    }
}

#[tauri::command]
async fn sync_now(
    policy: State<'_, Permissions>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncReport, String> {
    state.sync_manager.trigger_sync(Some(&app), &policy).await
}

#[tauri::command]
fn reset_sync_state(state: State<'_, AppState>) -> Result<SyncConfigView, String> {
    state
        .storage
        .reset_sync_cursors()
        .map_err(|e| e.to_string())?;
    if let Ok(mut cfg) = state.storage.get_sync_config() {
        cfg.last_sync_at = None;
        cfg.last_sync_status = "Cursor sinkronisasi direset".to_string();
        cfg.last_error = None;
        let _ = state.storage.save_sync_config(&cfg);
    }
    build_sync_config_view(&state.storage)
}

#[derive(Debug, Clone, Deserialize)]
pub struct BookDetailsPatch {
    pub book_id: String,
    pub title: String,
    pub author: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub isbn: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
}

fn clean_opt(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[tauri::command]
fn update_book_details(
    state: State<'_, AppState>,
    patch: BookDetailsPatch,
) -> Result<Book, String> {
    let mut book = state
        .storage
        .get_book(&patch.book_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Buku tidak ditemukan".to_string())?;

    let clean_title = patch.title.trim();
    if clean_title.is_empty() {
        return Err("Judul buku tidak boleh kosong".to_string());
    }
    let clean_author = patch.author.trim();

    book.title = clean_title.to_string();
    book.author = if clean_author.is_empty() {
        "Penulis Tidak Diketahui".to_string()
    } else {
        clean_author.to_string()
    };
    book.description = clean_opt(patch.description);
    book.publisher = clean_opt(patch.publisher);
    book.published_at = clean_opt(patch.published_at);
    book.isbn = clean_opt(patch.isbn);
    book.language = clean_opt(patch.language);
    book.subject = clean_opt(patch.subject);
    if let Some(c) = clean_opt(patch.cover_url) {
        book.cover_url = Some(c);
    }
    book.updated_at = Utc::now();

    state
        .storage
        .upsert_book(&book)
        .map_err(|e| e.to_string())?;
    Ok(book)
}

#[tauri::command]
async fn lookup_book_metadata(
    policy: State<'_, Permissions>,
    query: MetadataSearchQuery,
) -> Result<Vec<MetadataCandidate>, String> {
    policy
        .run(Feature::Metadata, async {
            let limit = usize::from(query.limit.unwrap_or(6)).clamp(1, 15);
            search_metadata_direct(
                query.isbn.as_deref(),
                query.title.as_deref(),
                query.author.as_deref(),
                limit,
            )
            .await
            .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn preview_cover(policy: State<'_, Permissions>, url: String) -> Result<String, String> {
    policy
        .run(Feature::Cover, async {
            // A long catalog can expose many thumbnails at once on a tablet.
            static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            let _slot = SLOTS.acquire().await.map_err(|_| "Pratinjau dihentikan.")?;
            let (ext, bytes) = tokio::time::timeout(
                std::time::Duration::from_secs(12),
                download_verified_cover_bytes(&url),
            )
            .await
            .map_err(|_| "Sampul tidak merespons.".to_string())?
            .map_err(|_| "Sampul tidak dapat dimuat.".to_string())?;
            let mime = if ext == "jpg" { "jpeg" } else { &ext };
            Ok(format!(
                "data:image/{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ))
        })
        .await
}

#[tauri::command]
async fn apply_book_metadata(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    patch: BookDetailsPatch,
) -> Result<Book, String> {
    policy
        .run(Feature::Cover, async {
            let cover_url = clean_opt(patch.cover_url.clone());
            let image = match &cover_url {
                Some(url) => Some(
                    download_verified_cover_bytes(url)
                        .await
                        .map_err(|e| e.to_string())?,
                ),
                None => None,
            };
            let mut book = update_book_details(state.clone(), patch)?;
            if let (Some(url), Some((ext, bytes))) = (cover_url, image) {
                state
                    .storage
                    .vault()
                    .save_cover_bytes(&book.id, &ext, &bytes)
                    .map_err(|e| e.to_string())?;
                let hash = md5_bytes_hex(&bytes);
                book.cover_hash = Some(hash);
                book.cover_url = Some(url.clone());
                book.updated_at = Utc::now();
                state
                    .storage
                    .upsert_book(&book)
                    .map_err(|e| e.to_string())?;
            }

            Ok(book)
        })
        .await
}

#[tauri::command]
async fn send_to_kindle(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    payload: SendToKindlePayload,
    save_default_email: Option<bool>,
) -> Result<SendToKindleResult, String> {
    policy
        .run(Feature::Mail, async {
            state
                .sync_manager
                .send_to_kindle(payload, save_default_email.unwrap_or(true))
                .await
        })
        .await
}

// =============================================================================
// Phase 4 IPC Commands: Fixed-Layout Metadata & Native Local Offline OCR
// =============================================================================

#[tauri::command]
fn get_fixed_page_meta(
    state: State<'_, AppState>,
    book_id: String,
    page_index: usize,
) -> Result<FixedPageMeta, String> {
    load_fixed_page_meta(&state.storage, &state.pool, &book_id, page_index)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_ocr_capabilities() -> Result<OcrCapabilities, String> {
    tauri::async_runtime::spawn_blocking(local_ocr::detect_ocr_capabilities)
        .await
        .map_err(|e| format!("Gagal memeriksa fitur pengenalan teks: {e}"))
}

#[tauri::command]
fn get_ocr_page(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
) -> Result<Option<OcrPageResult>, String> {
    state
        .storage
        .get_ocr_page(&book_id, page_index)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_ocr_book_pages(state: State<'_, AppState>, book_id: String) -> Result<Vec<u32>, String> {
    state
        .storage
        .list_ocr_page_indices(&book_id)
        .map_err(|e| e.to_string())
}

/// The host owns book identity, geometry normalization, timestamps and the search index.
#[tauri::command]
async fn save_pdf_recognition(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
    lang: String,
    tsv: String,
) -> Result<OcrPageResult, String> {
    if Uuid::parse_str(&book_id).is_err()
        || !matches!(lang.as_str(), "ind" | "eng" | "ind+eng")
        || tsv.len() > 2 * 1024 * 1024
        || tsv.lines().count() > 24000
    {
        return Err("Data pengenalan teks tidak valid".into());
    }
    let book = state
        .storage
        .get_book(&book_id)
        .map_err(|e| e.to_string())?
        .ok_or("Buku tidak ditemukan")?;
    if book.format != yomiri_models::BookFormat::Pdf
        || book.deleted_at.is_some()
        || page_index >= book.page_count.max(0) as u32
    {
        return Err("Halaman PDF tidak valid".into());
    }
    let (width, height, lines) = local_ocr::parse_tesseract_tsv(&tsv);
    if !(1..=2400).contains(&width) || !(1..=2400).contains(&height) {
        return Err("Ukuran halaman tidak valid".into());
    }
    let result = OcrPageResult {
        book_id,
        page_index,
        engine: "local-pdf".into(),
        lang,
        width,
        height,
        plain_text: local_ocr::build_plain_text_from_lines(&lines),
        lines,
        updated_at: Utc::now(),
    };
    if !result.plain_text.is_empty() {
        state
            .storage
            .upsert_ocr_page(&result)
            .map_err(|e| e.to_string())?;
    }
    Ok(result)
}

#[tauri::command]
async fn ocr_pdf_page_bytes(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<OcrPageResult, String> {
    let headers = request.headers();
    let book_id = headers
        .get("x-book-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Header x-book-id tidak ditemukan".to_string())?
        .to_string();
    let page_index: u32 = headers
        .get("x-page-index")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Header x-page-index tidak valid".to_string())?;
    let engine = headers
        .get("x-ocr-engine")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let lang = headers
        .get("x-ocr-lang")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(raw) => raw.clone(),
        tauri::ipc::InvokeBody::Json(_) => {
            return Err("Data gambar halaman tidak valid".to_string());
        }
    };

    let result = local_ocr::recognize_page_local(book_id, page_index, bytes, engine, lang)
        .await
        .map_err(|e| e.to_string())?;

    state
        .storage
        .upsert_ocr_page(&result)
        .map_err(|e| e.to_string())?;

    Ok(result)
}

#[tauri::command]
async fn ocr_book_page(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
    engine: Option<String>,
    lang: Option<String>,
) -> Result<OcrPageResult, String> {
    let storage = Arc::clone(&state.storage);
    let pool = Arc::clone(&state.pool);
    let bid = book_id.clone();

    let image_bytes = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let doc = pool
            .get_or_open(&storage, &bid)
            .map_err(|e| e.to_string())?;
        let rendered = doc
            .render_fixed_page(page_index as usize, 1.0)
            .map_err(|e| e.to_string())?;
        Ok(rendered.image_bytes)
    })
    .await
    .map_err(|e| format!("Gagal menyiapkan gambar halaman: {e}"))??;

    let result = local_ocr::recognize_page_local(book_id, page_index, image_bytes, engine, lang)
        .await
        .map_err(|e| e.to_string())?;

    state
        .storage
        .upsert_ocr_page(&result)
        .map_err(|e| e.to_string())?;

    Ok(result)
}

#[tauri::command]
fn clear_book_ocr_cache(state: State<'_, AppState>, book_id: String) -> Result<usize, String> {
    state
        .storage
        .clear_book_ocr(&book_id)
        .map_err(|e| e.to_string())
}

// =============================================================================
// Phase 5 IPC Commands: Local Dictionaries, Vocabulary, OPDS Catalogs,
// KOReader Sync, Obsidian / Anki Export, App Lock & GitHub Releases Updates
// =============================================================================

#[tauri::command]
fn list_local_dictionaries(state: State<'_, AppState>) -> Result<Vec<LocalDictionary>, String> {
    state
        .storage
        .list_local_dictionaries()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_and_import_dictionary(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<LocalDictionary>, String> {
    let picked = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Pilih berkas kamus (.mdx atau .ifo)", "Kamus lokal"),
            (
                "Choose a dictionary file (.mdx or .ifo)",
                "Local dictionary",
            ),
        ),
        &["mdx", "ifo"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(None);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, None)?;
    let path = temp.path.clone();
    let storage = Arc::clone(&state.storage);
    let dict =
        tauri::async_runtime::spawn_blocking(move || import_local_dictionary(&storage, &path))
            .await
            .map_err(|e| format!("Gagal mengimpor kamus: {e}"))?
            .map_err(|e| e.to_string())?;
    drop(temp);
    Ok(Some(dict))
}

#[tauri::command]
fn toggle_local_dictionary(
    state: State<'_, AppState>,
    dict_id: String,
    enabled: bool,
) -> Result<(), String> {
    state
        .storage
        .set_local_dictionary_enabled(&dict_id, enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_local_dictionary(state: State<'_, AppState>, dict_id: String) -> Result<(), String> {
    state.dict_pool.evict(&dict_id);
    state
        .storage
        .delete_local_dictionary(&dict_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn lookup_dictionary_word(
    state: State<'_, AppState>,
    query: String,
) -> Result<DictionaryLookupResult, String> {
    let storage = Arc::clone(&state.storage);
    let dict_pool = Arc::clone(&state.dict_pool);
    tauri::async_runtime::spawn_blocking(move || {
        lookup_across_dictionaries(&storage, &dict_pool, &query, default_protocol_origin())
    })
    .await
    .map_err(|e| format!("Gagal mencari arti kata: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_vocab_words(
    state: State<'_, AppState>,
    query: Option<VocabQuery>,
) -> Result<Vec<VocabWordWithBook>, String> {
    state
        .storage
        .list_vocab_words(&query.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_vocab_word(
    state: State<'_, AppState>,
    id: Option<String>,
    book_id: String,
    word: String,
    sentence: Option<String>,
    definition: Option<String>,
    chapter_title: Option<String>,
) -> Result<VocabWord, String> {
    state
        .storage
        .upsert_vocab_word(
            id.as_deref(),
            &book_id,
            &word,
            sentence.as_deref(),
            definition.as_deref(),
            chapter_title.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_vocab_word(state: State<'_, AppState>, vocab_id: String) -> Result<(), String> {
    state
        .storage
        .delete_vocab_word(&vocab_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_opds_catalogs(state: State<'_, AppState>) -> Result<Vec<OpdsCatalogView>, String> {
    ecosystem::list_opds_catalog_views(&state.storage).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_opds_catalog(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    url: String,
    username: String,
    password: Option<String>,
    allow_local_network: bool,
) -> Result<OpdsCatalogView, String> {
    ecosystem::save_opds_catalog_entry(
        &state.storage,
        id,
        name,
        url,
        username,
        password,
        allow_local_network,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_opds_catalog(state: State<'_, AppState>, catalog_id: String) -> Result<(), String> {
    ecosystem::delete_opds_catalog_entry(&state.storage, &catalog_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn browse_opds_feed(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    catalog_id: String,
    feed_url: Option<String>,
) -> Result<OpdsFeed, String> {
    policy
        .run(Feature::Catalog, async {
            let feed = ecosystem::browse_opds_catalog_feed(&state.storage, &catalog_id, feed_url)
                .await
                .map_err(|e| e.to_string())?;
            session.prepare(&state.storage, &catalog_id, feed)
        })
        .await
}

#[tauri::command]
async fn search_opds_catalog(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    catalog_id: String,
    search_url: String,
    query: String,
) -> Result<OpdsFeed, String> {
    policy
        .run(Feature::Catalog, async {
            let feed = ecosystem::search_opds_catalog_feed(
                &state.storage,
                &catalog_id,
                &search_url,
                &query,
            )
            .await
            .map_err(|e| e.to_string())?;
            session.prepare(&state.storage, &catalog_id, feed)
        })
        .await
}

#[tauri::command]
fn catalog_download_history(
    state: State<'_, AppState>,
) -> Result<Vec<yomiri_models::CatalogDownload>, String> {
    state.storage.download_history().map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_catalog_download_history(state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .clear_download_history()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_opds_book(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    token: String,
    progress: tauri::ipc::Channel<(u64, Option<u64>)>,
) -> Result<(Book, bool), String> {
    policy
        .run(Feature::Catalog, async {
            session.transfer(&state.storage, token, progress).await
        })
        .await
}

#[tauri::command]
fn get_koreader_config(state: State<'_, AppState>) -> Result<KoreaderConfigView, String> {
    ecosystem::get_koreader_config_view(&state.storage).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_koreader_config(
    state: State<'_, AppState>,
    config: KoreaderConfig,
    password: Option<String>,
) -> Result<KoreaderConfigView, String> {
    ecosystem::save_koreader_config_entry(&state.storage, config, password)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn register_koreader_account(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<KoreaderConfigView, String> {
    policy
        .run(Feature::Progress, async {
            ecosystem::register_koreader_account_entry(
                &state.storage,
                &server_url,
                &username,
                &password,
            )
            .await
            .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn test_koreader_connection(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    policy
        .run(Feature::Progress, async {
            ecosystem::test_koreader_connection_entry(&state.storage)
                .await
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn sync_koreader_progress(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<KoreaderSyncReport, String> {
    policy
        .run(Feature::Progress, async {
            ecosystem::sync_koreader_books(&state.storage, &state.pool, book_id.as_deref())
                .await
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
fn get_integrations_config(state: State<'_, AppState>) -> Result<IntegrationsConfigView, String> {
    ecosystem::get_integrations_config_view(&state.storage).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_integrations_config(
    state: State<'_, AppState>,
    config: IntegrationsConfig,
    anki_api_key: Option<String>,
) -> Result<IntegrationsConfigView, String> {
    ecosystem::save_integrations_config_entry(&state.storage, config, anki_api_key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_obsidian_folder(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err("Ekspor folder catatan otomatis saat ini hanya tersedia di komputer.".to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let picked = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title(dialog_text(
                    &app,
                    "Pilih folder catatan Markdown / Obsidian",
                    "Choose a Markdown / Obsidian notes folder",
                ))
                .blocking_pick_folder()
        })
        .await
        .map_err(|e| format!("Gagal membuka dialog folder: {e}"))?;
        match picked {
            Some(fp) => {
                let path = fp
                    .into_path()
                    .map_err(|e| format!("Lokasi folder tidak valid: {e}"))?;
                Ok(Some(path.to_string_lossy().into_owned()))
            }
            None => Ok(None),
        }
    }
}

#[tauri::command]
fn sync_obsidian_now(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<ObsidianExportReport, String> {
    ecosystem::sync_obsidian_folder_now(&state.storage, book_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_anki_connection(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    policy
        .run(Feature::Anki, async {
            ecosystem::test_anki_connection_entry(&state.storage)
                .await
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn export_notes_to_anki(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    book_id: Option<String>,
    note_id: Option<String>,
) -> Result<AnkiExportReport, String> {
    policy
        .run(Feature::Anki, async {
            ecosystem::export_notes_to_anki_entry(
                &state.storage,
                book_id.as_deref(),
                note_id.as_deref(),
            )
            .await
            .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn export_vocab_to_anki(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<AnkiExportReport, String> {
    policy
        .run(Feature::Anki, async {
            ecosystem::export_vocab_to_anki_entry(&state.storage, book_id.as_deref())
                .await
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
fn get_app_lock_status(state: State<'_, AppState>) -> Result<AppLockStatus, String> {
    ecosystem::get_app_lock_status_entry(&state.storage).map_err(|e| e.to_string())
}

#[tauri::command]
fn configure_app_lock(
    state: State<'_, AppState>,
    mode: AppLockMode,
    new_secret: Option<String>,
    current_secret: Option<String>,
    lock_on_startup: bool,
    idle_timeout_minutes: u32,
) -> Result<AppLockStatus, String> {
    ecosystem::configure_app_lock_entry(
        &state.storage,
        mode,
        new_secret,
        current_secret,
        lock_on_startup,
        idle_timeout_minutes,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn verify_app_lock_secret(secret: String) -> bool {
    ecosystem::verify_app_lock_entry(&secret)
}

#[tauri::command]
fn disable_app_lock(
    state: State<'_, AppState>,
    current_secret: String,
) -> Result<AppLockStatus, String> {
    ecosystem::disable_app_lock_entry(&state.storage, &current_secret).map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_web_search(policy: State<'_, Permissions>, url: String) -> Result<(), String> {
    policy
        .run(Feature::Web, async {
            let parsed = tauri::Url::parse(&url).map_err(|_| "Alamat pencarian tidak valid")?;
            if parsed.scheme() != "https" || parsed.host().is_none() {
                return Err("Pencarian memerlukan alamat HTTPS.".into());
            }
            webbrowser::open(parsed.as_str()).map_err(|_| "Gagal membuka peramban.".to_string())
        })
        .await
}

#[tauri::command]
async fn download_update(
    app: AppHandle,
    state: State<'_, AppState>,
    policy: State<'_, Permissions>,
    version: String,
    extension: String,
    include_prerelease: bool,
) -> Result<Option<String>, String> {
    use yomiri_services::updater;
    policy
        .run(Feature::Updates, async {
            let name = updater::installer_name(&version, &extension)?;
            let Some(dest) = save_file_async(
                &app,
                dialog_text(
                    &app,
                    ("Simpan pembaruan Yomiri", "Pemasang"),
                    ("Save Yomiri update", "Installer"),
                ),
                &name,
                &[&extension],
            )
            .await
            else {
                return Ok(None);
            };
            if let Some(path) = dest.as_path()
                && path.extension().and_then(|s| s.to_str()) != Some(extension.as_str())
            {
                return Err("Ekstensi berkas harus sesuai dengan installer.".into());
            }
            let folder = if let Some(path) = dest.as_path() {
                if path.exists() {
                    return Err("Pilih nama berkas baru.".into());
                }
                path.parent().ok_or("Folder tidak ditemukan.")?.to_owned()
            } else {
                state
                    .storage
                    .vault()
                    .validate_child_path(&state.storage.vault().cache_dir())
                    .map_err(|e| e.to_string())?
            };
            let mut pending = tempfile::Builder::new()
                .prefix(".yomiri-")
                .suffix(".part")
                .tempfile_in(folder)
                .map_err(|_| "Pilih folder yang dapat ditulis.")?;
            let available = yomiri_storage::space::available(
                pending.path().parent().ok_or("Folder tidak ditemukan.")?,
            );
            updater::download(
                env!("CARGO_PKG_VERSION"),
                &version,
                &extension,
                include_prerelease,
                pending.as_file_mut(),
                available.map(|bytes| bytes.saturating_sub(yomiri_storage::space::RESERVE)),
                |percent| {
                    let _ = app.emit("yomiri://download-progress", percent);
                },
            )
            .await?;
            pending
                .as_file()
                .sync_all()
                .map_err(|_| "Gagal menyimpan unduhan. Periksa ruang kosong.")?;
            export_to_picked_dest(&app, &state.storage, dest, &extension, |path| {
                pending.persist_noclobber(path).map_err(|_| {
                    "Pilih nama berkas baru di folder yang dapat ditulis.".to_string()
                })?;
                Ok(())
            })?;
            let _ = app.emit("yomiri://download-progress", 100u64);
            Ok(Some(name))
        })
        .await
}

#[tauri::command]
async fn check_app_updates(
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    include_prerelease: Option<bool>,
) -> Result<UpdateCheckResult, String> {
    policy
        .run(Feature::Updates, async {
            ecosystem::check_updates_entry(&state.storage, include_prerelease)
                .await
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
async fn list_system_speech_voices() -> Result<Vec<yomiri_models::SystemVoiceInfo>, String> {
    tokio::task::spawn_blocking(yomiri_services::speech::list_system_voices)
        .await
        .map_err(|e| format!("Gagal membaca daftar suara perangkat: {e}"))
}

#[tauri::command]
async fn synthesize_system_speech(
    text: String,
    voice_id: Option<String>,
    rate: f64,
) -> Result<tauri::ipc::Response, String> {
    let bytes = tokio::task::spawn_blocking(move || {
        yomiri_services::speech::synthesize_speech_wav(&text, voice_id.as_deref(), rate)
    })
    .await
    .map_err(|e| format!("Gagal memproses suara perangkat: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn open_os_speech_settings() -> Result<(), String> {
    yomiri_services::speech::open_os_speech_settings().map_err(|e| e.to_string())
}

fn resolve_default_vault_dir(
    app: &AppHandle,
) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    if let Ok(app_data) = app.path().app_local_data_dir() {
        let _ = fs::create_dir_all(&app_data);
        return Ok((app_data.join("vault"), app_data));
    }
    if let Some(proj_dirs) = ProjectDirs::from("app", "yomiri", "yomiri") {
        let base = proj_dirs.data_local_dir().to_path_buf();
        return Ok((base.join("vault"), base));
    }
    Err("Folder penyimpanan permanen tidak tersedia.".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let protocol_state: Arc<OnceLock<AppState>> = Arc::new(OnceLock::new());
    let protocol_state_ref = Arc::clone(&protocol_state);

    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .manage(Permissions::default())
        .manage(CatalogSession::default())
        .manage(updates::UpdateManager::default())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("reader-actions")
                .setup(|_app, _api| {
                    #[cfg(target_os = "android")]
                    _app.manage(ReaderActions(_api.register_android_plugin(
                        "app.yomiri.reader",
                        "ReaderActionsPlugin",
                    )?));
                    Ok(())
                })
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .register_uri_scheme_protocol("yomiri", move |_ctx, request| {
            let Some(state) = protocol_state_ref.get() else {
                return tauri::http::Response::builder()
                    .status(tauri::http::StatusCode::SERVICE_UNAVAILABLE)
                    .body(b"Aplikasi sedang memuat".to_vec())
                    .expect("valid static response");
            };
            protocol::handle_yomiri_protocol(
                &state.storage,
                &state.pool,
                &state.dict_pool,
                &request,
            )
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let (vault_dir, app_data_dir) = resolve_default_vault_dir(&handle)?;
            updates::clean_cache(&handle);
            keyring_vault::init_mobile_secrets_dir(&app_data_dir);

            let storage = Arc::new(
                StorageEngine::open_in_vault(&vault_dir)
                    .expect("Gagal menginisialisasi local vault & SQLite FTS5 yomiri"),
            );

            // Automated startup WAL-safe snapshot (at most once per calendar day to keep startups fast)
            if let Ok(settings) = storage.get_settings()
                && settings.auto_snapshot_limit > 0
            {
                let today_prefix = format!("yomiri-snapshot-{}", Utc::now().format("%Y%m%d"));
                let has_today = storage
                    .list_snapshots()
                    .map(|list| list.iter().any(|s| s.file_name.starts_with(&today_prefix)))
                    .unwrap_or(false);
                if !has_today {
                    let _ = storage.create_snapshot(settings.auto_snapshot_limit);
                }
            }

            let pool = Arc::new(BookSessionPool::new());
            let dict_pool = Arc::new(DictSessionPool::new());
            let sync_manager = Arc::new(SyncManager::new(Arc::clone(&storage)));

            let managed_state = AppState {
                storage: Arc::clone(&storage),
                pool: Arc::clone(&pool),
                dict_pool: Arc::clone(&dict_pool),
                vault_dir: vault_dir.clone(),
                sync_manager: Arc::clone(&sync_manager),
            };
            let _ = protocol_state.set(AppState {
                storage,
                pool,
                dict_pool,
                vault_dir,
                sync_manager: Arc::clone(&sync_manager),
            });
            app.manage(managed_state);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            permissions::network_permissions,
            permissions::set_network_permission,
            open_web_search,
            get_app_info,
            storage_report,
            list_books,
            list_deleted_books,
            search_books,
            discover_library,
            library_options,
            change_library,
            choose_reading,
            curated_catalog,
            save_catalog_reference,
            cancel_catalog_transfer,
            clear_catalog_session,
            import_book_paths,
            pick_and_import_books,
            open_book,
            close_book,
            read_book_raw_bytes,
            get_book_section,
            search_in_book,
            save_book_cover,
            toggle_book_favorite,
            toggle_book_pinned,
            delete_book,
            restore_book,
            list_shelves,
            create_shelf,
            delete_shelf,
            assign_book_to_shelf,
            remove_book_from_shelf,
            list_shelf_books,
            get_reading_progress,
            list_all_progress,
            save_reading_progress,
            list_resume_points,
            read_note_draft,
            write_note_draft,
            get_settings,
            save_settings,
            // Phase 2 IPC Commands
            list_notes,
            upsert_note,
            delete_note,
            list_note_tags,
            render_note_preview,
            list_bookmarks,
            create_bookmark,
            delete_bookmark,
            get_pdf_ink_page,
            save_pdf_ink_page,
            clear_pdf_ink_page,
            get_book_style_override,
            save_book_style_override,
            delete_book_style_override,
            list_text_rules,
            upsert_text_rule,
            delete_text_rule,
            list_custom_fonts,
            pick_and_import_font,
            delete_custom_font,
            record_reading_activity,
            get_reading_stats,
            get_reading_goals,
            save_reading_goals,
            get_book_journey,
            set_book_deadline,
            mark_book_status,
            export_annotations,
            pick_and_import_annotations,
            save_binary_export,
            save_quote_archive,
            share_quote_png,
            bookmark_feedback,
            clear_stale_transfers,
            export_book_hdz,
            pick_and_inspect_hdz,
            inspect_book_hdz_path,
            import_book_hdz_path,
            pick_and_import_hdz,
            list_snapshots,
            create_snapshot,
            restore_snapshot,
            delete_snapshot,
            export_full_backup,
            pick_and_restore_full_backup,
            // Phase 3 IPC Commands
            get_sync_config,
            save_sync_config,
            pick_sync_folder,
            test_sync_connection,
            sync_now,
            reset_sync_state,
            update_book_details,
            lookup_book_metadata,
            apply_book_metadata,
            preview_cover,
            send_to_kindle,
            // Phase 4 IPC Commands
            get_fixed_page_meta,
            get_ocr_capabilities,
            get_ocr_page,
            list_ocr_book_pages,
            ocr_pdf_page_bytes,
            save_pdf_recognition,
            ocr_book_page,
            clear_book_ocr_cache,
            // Phase 5 IPC Commands (34 commands -> 126 total)
            list_local_dictionaries,
            pick_and_import_dictionary,
            toggle_local_dictionary,
            delete_local_dictionary,
            lookup_dictionary_word,
            list_vocab_words,
            upsert_vocab_word,
            delete_vocab_word,
            list_opds_catalogs,
            save_opds_catalog,
            delete_opds_catalog,
            browse_opds_feed,
            search_opds_catalog,
            download_opds_book,
            catalog_download_history,
            clear_catalog_download_history,
            get_koreader_config,
            save_koreader_config,
            register_koreader_account,
            test_koreader_connection,
            sync_koreader_progress,
            get_integrations_config,
            save_integrations_config,
            pick_obsidian_folder,
            sync_obsidian_now,
            test_anki_connection,
            export_notes_to_anki,
            export_vocab_to_anki,
            get_app_lock_status,
            configure_app_lock,
            verify_app_lock_secret,
            disable_app_lock,
            check_app_updates,
            updates::stage_update,
            updates::discard_update,
            updates::install_update,
            updates::update_context,
            updates::update_preferences,
            download_update,
            list_system_speech_voices,
            synthesize_system_speech,
            open_os_speech_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running yomiri desktop application");
}

#[cfg(test)]
mod card_tests {
    use super::*;

    #[test]
    fn ordered_archive_preserves_previous_file_if_a_slide_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cards.zip");
        let png =
            base64::engine::general_purpose::STANDARD.encode(include_bytes!("../icons/icon.png"));
        write_quote_archive(&file, &[png.clone(), png.clone()]).unwrap();
        let original = fs::read(&file).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&original)).unwrap();
        assert_eq!(archive.len(), 2);
        assert_eq!(
            archive.by_index(0).unwrap().name().unwrap(),
            "Yomiri-001.png"
        );
        assert_eq!(
            archive.by_index(1).unwrap().name().unwrap(),
            "Yomiri-002.png"
        );
        assert!(write_quote_archive(&file, &[png, "invalid".into()]).is_err());
        assert_eq!(fs::read(&file).unwrap(), original);
    }
}
