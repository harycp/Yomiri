//! Tauri v2 desktop host registering the `yomiri://` streaming protocol and Phase 1–5 IPC commands.

mod dict_session;
mod ecosystem;
mod keyring_vault;
mod protocol;
mod session;
mod sync_manager;

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use base64::Engine as _;
use chrono::Utc;
use directories::ProjectDirs;
use yomiri_formats::{BookSearchMatch, SectionPayload, md5_bytes_hex, render_note_content_safe};
use yomiri_models::{
    AnkiExportReport, AppLockMode, AppLockStatus, AuthSessionStatus, Book, BookStyleOverride,
    Bookmark, ConnectionTestResult, CustomFont, DictionaryLookupResult, HdzInspectReport,
    ImportReport, IntegrationsConfig, IntegrationsConfigView, KoreaderConfig, KoreaderConfigView,
    KoreaderSyncReport, LocalDictionary, LoginPayload, LogoutPayload, MetadataCandidate,
    MetadataSearchQuery, Note, NoteContentFormat, NoteFilter, ObsidianExportReport,
    OcrCapabilities, OcrPageResult, OpdsCatalogView, OpdsFeed, PdfInkPage, ReadingProgress,
    ReadingStatsSummary, RegisterPayload, ResetPasswordPayload, SendOtpPayload,
    SendToKindlePayload, SendToKindleResult, Shelf, SnapshotInfo, SyncConfig, SyncConfigView,
    SyncProviderKind, SyncReport, TextRule, UpdateCheckResult, UserDevice, UserSettings,
    VerifyOtpPayload, VocabQuery, VocabWord, VocabWordWithBook,
};
use yomiri_services::{
    AiProviderPreset, ApiGatewayConfig, YomiriApiClient, MetadataLookupRequest,
    default_free_ai_presets, download_verified_cover_bytes, ocr as local_ocr,
    search_metadata_direct,
};
use yomiri_storage::{HdzConflictPolicy, StorageEngine};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_fs::{FsExt, OpenOptions as FsOpenOptions};
use uuid::Uuid;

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

    let cache_dir = storage.vault().cache_dir();
    let id = Uuid::now_v7();
    let raw_tmp = cache_dir.join(format!("saf-{id}.bin"));
    let mut out = fs::File::create(&raw_tmp)
        .map_err(|e| format!("Gagal menyiapkan salinan sementara berkas: {e}"))?;
    std::io::copy(&mut reader, &mut out).map_err(|e| format!("Gagal membaca isi berkas: {e}"))?;
    drop(out);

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

    Ok(TempPickedFile {
        path: final_path,
        delete_on_drop: true,
    })
}

async fn pick_files_async(
    app: &AppHandle,
    title: &str,
    filter_name: &str,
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
    title: &str,
    filter_name: &str,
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
    title: &str,
    default_name: &str,
    filter_name: &str,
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

    let tmp_path = storage
        .vault()
        .cache_dir()
        .join(format!("export-{}.{temp_ext}", Uuid::now_v7()));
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
    let _ = fs::remove_file(&tmp_path);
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
        "Import Buku ke Yomiri",
        "E-Books, Dokumen & Komik",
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
    open_book_session(&state.storage, &state.pool, &book_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn close_book(app: AppHandle, state: State<'_, AppState>, book_id: String) {
    state.pool.remove(&book_id);
    Arc::clone(&state.sync_manager).schedule_book_close_sync(app);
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
    progress: ReadingProgress,
) -> Result<(), String> {
    state
        .storage
        .save_reading_progress(&progress)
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

#[tauri::command]
fn list_free_ai_presets() -> Vec<AiProviderPreset> {
    default_free_ai_presets()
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
        "Import Font Kustom (.ttf, .otf, .woff, .woff2)",
        "Font Files",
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
fn record_reading_heartbeat(
    state: State<'_, AppState>,
    book_id: String,
    date_ymd: String,
    delta_seconds: i64,
    device_id: Option<String>,
) -> Result<i64, String> {
    state
        .storage
        .record_reading_heartbeat(&book_id, &date_ymd, delta_seconds, device_id.as_deref())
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
fn mark_book_status(
    state: State<'_, AppState>,
    book_id: String,
    status: String,
) -> Result<(), String> {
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
        "Ekspor Catatan & Sorotan",
        &default_name,
        "Export File",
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
        "Impor Catatan & Sorotan (.json / .csv)",
        "Annotations",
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

#[tauri::command]
async fn save_binary_export(
    app: AppHandle,
    state: State<'_, AppState>,
    default_name: String,
    extension: String,
    data_base64: String,
) -> Result<bool, String> {
    let dest = save_file_async(
        &app,
        "Simpan Kartu Kutipan",
        &default_name,
        "Image",
        &[extension.as_str()],
    )
    .await;

    let Some(fp) = dest else {
        return Ok(false);
    };

    let raw_b64 = data_base64
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(&data_base64);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_b64.trim())
        .map_err(|e| format!("Gagal decode gambar: {e}"))?;
    export_to_picked_dest(&app, &state.storage, fp, &extension, |path| {
        fs::write(path, bytes).map_err(|e| format!("Gagal menyimpan berkas: {e}"))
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
        "Ekspor Paket Portabel .hdz",
        &default_name,
        "Yomiri Book Archive",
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
        "Impor Paket Portabel .hdz",
        "Yomiri Book Archive",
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
        "Impor Paket Portabel .hdz",
        "Yomiri Book Archive",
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
fn restore_snapshot(state: State<'_, AppState>, file_name: String) -> Result<(), String> {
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
        "Ekspor Backup Lengkap Vault Yomiri",
        &format!("yomiri-backup-{stamp}.zip"),
        "Backup Archive",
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
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let picked = pick_file_async(
        &app,
        "Pulihkan Backup Lengkap Vault Yomiri",
        "Backup Archive",
        &["zip"],
    )
    .await;

    let Some(fp) = picked else {
        return Ok(false);
    };
    let temp = materialize_picked_file(&app, &state.storage, fp, Some("zip"))?;

    state
        .storage
        .restore_full_vault_backup(&temp.path)
        .map(|()| true)
        .map_err(|e| e.to_string())
}

// =============================================================================
// Phase 3 IPC Commands: Gateway Auth/OTP, Devices, Keyring Vault, Delta Sync,
// BYO Cloud (WebDAV/S3/R2/LocalFolder), Metadata Enrichment & Send-to-Kindle
// =============================================================================

fn current_device_name() -> String {
    #[cfg(target_os = "android")]
    {
        "Yomiri Android".to_string()
    }
    #[cfg(not(target_os = "android"))]
    {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Yomiri Desktop ({})", std::env::consts::OS))
    }
}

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

fn build_gateway_client(storage: &StorageEngine) -> YomiriApiClient {
    let cfg = storage.get_sync_config().unwrap_or_default();
    YomiriApiClient::new(ApiGatewayConfig {
        api_base_url: cfg.gateway_url,
    })
}

fn clear_reauth_flag_on_login(storage: &StorageEngine) {
    if let Ok(mut cfg) = storage.get_sync_config()
        && cfg.needs_reauth
    {
        cfg.needs_reauth = false;
        cfg.last_error = None;
        let _ = storage.save_sync_config(&cfg);
    }
}

#[tauri::command]
fn get_auth_status(state: State<'_, AppState>) -> Result<AuthSessionStatus, String> {
    state.sync_manager.current_auth_status()
}

#[tauri::command]
async fn auth_register(
    state: State<'_, AppState>,
    email: String,
    password: String,
    display_name: Option<String>,
) -> Result<AuthSessionStatus, String> {
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let api = build_gateway_client(&state.storage);
    let tokens = api
        .register(&RegisterPayload {
            email,
            password,
            display_name,
            device_id,
            device_name: current_device_name(),
            platform: "desktop".to_string(),
        })
        .await
        .map_err(|e| e.to_string())?;
    keyring_vault::save_auth_tokens(&tokens).map_err(|e| e.to_string())?;
    clear_reauth_flag_on_login(&state.storage);
    state.sync_manager.current_auth_status()
}

#[tauri::command]
async fn auth_login(
    state: State<'_, AppState>,
    email: String,
    password: String,
) -> Result<AuthSessionStatus, String> {
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let api = build_gateway_client(&state.storage);
    let tokens = api
        .login(&LoginPayload {
            email,
            password,
            device_id,
            device_name: current_device_name(),
            platform: "desktop".to_string(),
        })
        .await
        .map_err(|e| e.to_string())?;
    keyring_vault::save_auth_tokens(&tokens).map_err(|e| e.to_string())?;
    clear_reauth_flag_on_login(&state.storage);
    state.sync_manager.current_auth_status()
}

#[tauri::command]
async fn auth_send_otp(
    state: State<'_, AppState>,
    email: String,
    purpose: String,
) -> Result<(), String> {
    let api = build_gateway_client(&state.storage);
    api.send_otp(&SendOtpPayload { email, purpose })
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn auth_verify_otp(
    state: State<'_, AppState>,
    email: String,
    purpose: String,
    code: String,
) -> Result<AuthSessionStatus, String> {
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let api = build_gateway_client(&state.storage);
    let resp = api
        .verify_otp(&VerifyOtpPayload {
            email,
            purpose,
            code,
            device_id: Some(device_id),
            device_name: Some(current_device_name()),
            platform: Some("desktop".to_string()),
        })
        .await
        .map_err(|e| e.to_string())?;
    if let Some(tokens) = resp.tokens {
        keyring_vault::save_auth_tokens(&tokens).map_err(|e| e.to_string())?;
        clear_reauth_flag_on_login(&state.storage);
    } else if let Some(mut sess) = keyring_vault::load_auth_session() {
        sess.user.email_verified_at = Some(Utc::now());
        let _ = keyring_vault::update_cached_user(&sess.user);
    }
    state.sync_manager.current_auth_status()
}

#[tauri::command]
async fn auth_reset_password(
    state: State<'_, AppState>,
    email: String,
    code: String,
    new_password: String,
) -> Result<(), String> {
    let api = build_gateway_client(&state.storage);
    api.reset_password(&ResetPasswordPayload {
        email,
        code,
        new_password,
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn auth_logout(state: State<'_, AppState>) -> Result<AuthSessionStatus, String> {
    let device_id = state.storage.get_or_create_device_id().ok();
    let session = keyring_vault::load_auth_session();
    if let Some(sess) = session {
        let api = build_gateway_client(&state.storage);
        let _ = api
            .logout(
                Some(&sess.access_token),
                &LogoutPayload {
                    refresh_token: Some(sess.refresh_token),
                    device_id,
                },
            )
            .await;
    }
    keyring_vault::clear_auth_tokens();
    state.sync_manager.current_auth_status()
}

#[tauri::command]
async fn handle_auth_callback(
    state: State<'_, AppState>,
    raw_url: String,
) -> Result<AuthSessionStatus, String> {
    state.sync_manager.handle_auth_callback_url(&raw_url).await
}

#[tauri::command]
async fn list_devices(state: State<'_, AppState>) -> Result<Vec<UserDevice>, String> {
    let cfg = state.storage.get_sync_config().unwrap_or_default();
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let token = state
        .sync_manager
        .ensure_valid_gateway_token(&cfg.gateway_url)
        .await
        .map_err(|e| e.to_string())?;
    let api = YomiriApiClient::new(ApiGatewayConfig {
        api_base_url: cfg.gateway_url,
    });
    api.list_devices(&token, &device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn revoke_device(
    state: State<'_, AppState>,
    target_device_id: String,
) -> Result<Vec<UserDevice>, String> {
    let cfg = state.storage.get_sync_config().unwrap_or_default();
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let token = state
        .sync_manager
        .ensure_valid_gateway_token(&cfg.gateway_url)
        .await
        .map_err(|e| e.to_string())?;
    let api = YomiriApiClient::new(ApiGatewayConfig {
        api_base_url: cfg.gateway_url,
    });
    api.revoke_device(&token, &target_device_id)
        .await
        .map_err(|e| e.to_string())?;
    api.list_devices(&token, &device_id)
        .await
        .map_err(|e| e.to_string())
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
    if let Some(pwd) = webdav_password {
        keyring_vault::save_webdav_password(Some(&pwd)).map_err(|e| e.to_string())?;
    }
    if let Some(sk) = s3_secret_key {
        keyring_vault::save_s3_secret_key(Some(&sk)).map_err(|e| e.to_string())?;
    }
    if let Some(smtp) = smtp_app_password {
        keyring_vault::save_smtp_app_password(Some(&smtp)).map_err(|e| e.to_string())?;
    }

    let existing = state.storage.get_sync_config().unwrap_or_default();
    let mut to_save = config;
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
        Err("Sinkronisasi folder lokal hanya tersedia di komputer. Gunakan Yomiri Cloud, WebDAV, atau S3 di ponsel.".to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let picked = app
            .dialog()
            .file()
            .set_title("Pilih Folder Sinkronisasi Lokal / Cloud Drive")
            .blocking_pick_folder();
        Ok(picked.and_then(|fp| fp.as_path().map(|p| p.to_string_lossy().to_string())))
    }
}

#[tauri::command]
async fn test_sync_connection(state: State<'_, AppState>) -> Result<ConnectionTestResult, String> {
    let mut cfg = state.storage.get_sync_config().map_err(|e| e.to_string())?;
    let device_id = state
        .storage
        .get_or_create_device_id()
        .map_err(|e| e.to_string())?;
    let mut secrets = keyring_vault::load_sync_secrets();
    if cfg.provider == SyncProviderKind::YomiriCloud {
        let token = state
            .sync_manager
            .ensure_valid_gateway_token(&cfg.gateway_url)
            .await
            .map_err(|e| e.to_string())?;
        secrets.access_token = Some(token);
        cfg.needs_reauth = false;
        let _ = state.storage.save_sync_config(&cfg);
    }
    yomiri_sync::test_sync_connection(&cfg, &secrets, &device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_now(app: AppHandle, state: State<'_, AppState>) -> Result<SyncReport, String> {
    state.sync_manager.trigger_sync(Some(&app)).await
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
    state: State<'_, AppState>,
    query: MetadataSearchQuery,
) -> Result<Vec<MetadataCandidate>, String> {
    let limit = usize::from(query.limit.unwrap_or(6)).clamp(1, 15);
    let cfg = state.storage.get_sync_config().unwrap_or_default();

    // Prefer Gateway cached lookup if user has a valid yomiri Cloud session; fall back cleanly to
    // direct Rust OpenLibrary + Google Books lookup for offline/BYO accounts.
    if keyring_vault::load_auth_session().is_some()
        && let Ok(token) = state
            .sync_manager
            .ensure_valid_gateway_token(&cfg.gateway_url)
            .await
    {
        let api = YomiriApiClient::new(ApiGatewayConfig {
            api_base_url: cfg.gateway_url,
        });
        if let Ok(resp) = api
            .lookup_book_metadata(
                &token,
                &MetadataLookupRequest {
                    isbn: query.isbn.clone(),
                    title: query.title.clone(),
                    author: query.author.clone(),
                    limit: Some(limit as u8),
                },
            )
            .await
            && !resp.candidates.is_empty()
        {
            return Ok(resp.candidates.into_iter().map(Into::into).collect());
        }
    }

    search_metadata_direct(
        query.isbn.as_deref(),
        query.title.as_deref(),
        query.author.as_deref(),
        limit,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn apply_book_metadata(
    state: State<'_, AppState>,
    patch: BookDetailsPatch,
) -> Result<Book, String> {
    let cover_url = clean_opt(patch.cover_url.clone());
    let mut book = update_book_details(state.clone(), patch)?;

    if let Some(ref url) = cover_url {
        let (ext, bytes) = download_verified_cover_bytes(url)
            .await
            .map_err(|e| e.to_string())?;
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
}

#[tauri::command]
async fn send_to_kindle(
    state: State<'_, AppState>,
    payload: SendToKindlePayload,
    save_default_email: Option<bool>,
) -> Result<SendToKindleResult, String> {
    state
        .sync_manager
        .send_to_kindle(payload, save_default_email.unwrap_or(true))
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
        "Pilih Berkas Kamus (.mdx atau .ifo)",
        "Kamus Lokal",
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
    state: State<'_, AppState>,
    catalog_id: String,
    feed_url: Option<String>,
) -> Result<OpdsFeed, String> {
    ecosystem::browse_opds_catalog_feed(&state.storage, &catalog_id, feed_url)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn search_opds_catalog(
    state: State<'_, AppState>,
    catalog_id: String,
    search_url: String,
    query: String,
) -> Result<OpdsFeed, String> {
    ecosystem::search_opds_catalog_feed(&state.storage, &catalog_id, &search_url, &query)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn download_opds_book(
    state: State<'_, AppState>,
    catalog_id: String,
    acquisition_url: String,
    title_hint: String,
    format_ext: Option<String>,
) -> Result<Book, String> {
    ecosystem::download_and_import_opds_book(
        &state.storage,
        &catalog_id,
        &acquisition_url,
        &title_hint,
        format_ext.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())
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
    state: State<'_, AppState>,
    server_url: String,
    username: String,
    password: String,
) -> Result<KoreaderConfigView, String> {
    ecosystem::register_koreader_account_entry(&state.storage, &server_url, &username, &password)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_koreader_connection(state: State<'_, AppState>) -> Result<(), String> {
    ecosystem::test_koreader_connection_entry(&state.storage)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_koreader_progress(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<KoreaderSyncReport, String> {
    ecosystem::sync_koreader_books(&state.storage, &state.pool, book_id.as_deref())
        .await
        .map_err(|e| e.to_string())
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
                .set_title("Pilih Folder Catatan Markdown / Obsidian")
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
async fn test_anki_connection(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    ecosystem::test_anki_connection_entry(&state.storage)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_notes_to_anki(
    state: State<'_, AppState>,
    book_id: Option<String>,
    note_id: Option<String>,
) -> Result<AnkiExportReport, String> {
    ecosystem::export_notes_to_anki_entry(&state.storage, book_id.as_deref(), note_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_vocab_to_anki(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<AnkiExportReport, String> {
    ecosystem::export_vocab_to_anki_entry(&state.storage, book_id.as_deref())
        .await
        .map_err(|e| e.to_string())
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
async fn check_app_updates(
    state: State<'_, AppState>,
    include_prerelease: Option<bool>,
) -> Result<UpdateCheckResult, String> {
    ecosystem::check_updates_entry(&state.storage, include_prerelease)
        .await
        .map_err(|e| e.to_string())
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

fn resolve_default_vault_dir(app: &AppHandle) -> (PathBuf, PathBuf) {
    if let Ok(app_data) = app.path().app_local_data_dir() {
        let _ = fs::create_dir_all(&app_data);
        return (app_data.join("vault"), app_data);
    }
    if let Some(proj_dirs) = ProjectDirs::from("app", "yomiri", "yomiri") {
        let base = proj_dirs.data_local_dir().to_path_buf();
        return (base.join("vault"), base);
    }
    let fallback = std::env::temp_dir().join("yomiri");
    (fallback.join("vault"), fallback)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let protocol_state: Arc<OnceLock<AppState>> = Arc::new(OnceLock::new());
    let protocol_state_ref = Arc::clone(&protocol_state);
    let cli_callback_url = std::env::args().find(|arg| arg.starts_with("yomiri://auth/callback"));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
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
            let (vault_dir, app_data_dir) = resolve_default_vault_dir(&handle);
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

            if let Some(cb_url) = cli_callback_url.clone() {
                let cb_mgr = Arc::clone(&sync_manager);
                let cb_app = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(status) = cb_mgr.handle_auth_callback_url(&cb_url).await {
                        let _ = cb_app.emit("yomiri://auth-updated", status);
                    }
                });
            }

            Arc::clone(&sync_manager).schedule_startup_sync(handle.clone());
            sync_manager.spawn_periodic_loop(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            list_books,
            list_deleted_books,
            search_books,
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
            get_settings,
            save_settings,
            list_free_ai_presets,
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
            record_reading_heartbeat,
            get_reading_stats,
            mark_book_status,
            export_annotations,
            pick_and_import_annotations,
            save_binary_export,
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
            get_auth_status,
            auth_register,
            auth_login,
            auth_send_otp,
            auth_verify_otp,
            auth_reset_password,
            auth_logout,
            handle_auth_callback,
            list_devices,
            revoke_device,
            get_sync_config,
            save_sync_config,
            pick_sync_folder,
            test_sync_connection,
            sync_now,
            reset_sync_state,
            update_book_details,
            lookup_book_metadata,
            apply_book_metadata,
            send_to_kindle,
            // Phase 4 IPC Commands
            get_fixed_page_meta,
            get_ocr_capabilities,
            get_ocr_page,
            list_ocr_book_pages,
            ocr_pdf_page_bytes,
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
            list_system_speech_voices,
            synthesize_system_speech,
            open_os_speech_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running yomiri desktop application");
}
