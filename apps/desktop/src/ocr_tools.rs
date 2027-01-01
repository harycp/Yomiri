//! OCR corrections, usage and user-selected offline PDF languages.
use super::{AppState, dialog_text, pick_file_async, validate_record_id};
use std::io::Read;
use tauri::{AppHandle, State};
use tauri_plugin_fs::{FsExt, OpenOptions};
use yomiri_models::OcrPageResult;
use yomiri_storage::ocr_languages::{MAX_BYTES, valid_code};

#[tauri::command]
pub async fn correct_ocr_line(
    state: State<'_, AppState>,
    book_id: String,
    page_index: u32,
    line_index: usize,
    text: String,
    expected: chrono::DateTime<chrono::Utc>,
) -> Result<OcrPageResult, String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .correct_ocr_line(&book_id, page_index, line_index, &text, expected)
        .map_err(|_| "Periksa kembali hasil teks".into())
}

#[tauri::command]
pub async fn ocr_text_bytes(state: State<'_, AppState>, book_id: String) -> Result<i64, String> {
    validate_record_id(&book_id)?;
    state
        .storage
        .ocr_text_bytes(&book_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_ocr_languages(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .storage
        .vault()
        .ocr_languages()
        .map_err(|_| "Paket bahasa tidak tersedia".into())
}

#[tauri::command]
pub async fn install_ocr_language(
    app: AppHandle,
    state: State<'_, AppState>,
    code: String,
) -> Result<bool, String> {
    if !valid_code(&code) {
        return Err("Kode bahasa tidak valid".into());
    }
    let Some(file) = pick_file_async(
        &app,
        dialog_text(
            &app,
            ("Pasang paket bahasa", "Paket bahasa"),
            ("Install language pack", "Language pack"),
        ),
        &["traineddata"],
    )
    .await
    else {
        return Ok(false);
    };
    let mut bytes = Vec::new();
    app.fs()
        .open(file, OpenOptions::new().read(true).clone())
        .map_err(|_| "Berkas tidak tersedia")?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Berkas tidak terbaca")?;
    state
        .storage
        .vault()
        .install_ocr_language(&code, &bytes)
        .map_err(|_| "Paket tidak dapat dipasang")?;
    Ok(true)
}

#[tauri::command]
pub async fn read_ocr_language(
    state: State<'_, AppState>,
    code: String,
) -> Result<tauri::ipc::Response, String> {
    state
        .storage
        .vault()
        .read_ocr_language(&code)
        .map(tauri::ipc::Response::new)
        .map_err(|_| "Paket tidak dapat dibaca".into())
}

#[tauri::command]
pub async fn remove_ocr_language(state: State<'_, AppState>, code: String) -> Result<(), String> {
    state
        .storage
        .vault()
        .remove_ocr_language(&code)
        .map_err(|_| "Paket tidak dapat dihapus".into())
}
