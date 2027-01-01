//! Typed offline vocabulary, playback and phrase pack commands.
use super::{AppState, dialog_text, pick_file_async, validate_record_id};
use std::io::Read;
use tauri::{AppHandle, State};
use tauri_plugin_fs::{FsExt, OpenOptions};
use yomiri_models::VocabWord;
use yomiri_storage::reader_state::{Example, ReaderChange, ReaderState};

#[tauri::command]
pub async fn reader_state(
    state: State<'_, AppState>,
    book_id: String,
    change: Option<ReaderChange>,
) -> Result<ReaderState, String> {
    validate_record_id(&book_id)?;
    // An Android sentence may still be waiting for SQLite. A subsequent
    // resume, manual seek or finish must observe every preceding write.
    #[cfg(target_os = "android")]
    if let Some(tx) = PROGRESS_WRITES.get() {
        let (done, wait) = tokio::sync::oneshot::channel();
        tx.send(ProgressWrite::Flush(done))
            .await
            .map_err(|_| "Data pembaca tidak tersedia")?;
        wait.await.map_err(|_| "Data pembaca tidak tersedia")?;
    }
    let storage = std::sync::Arc::clone(&state.storage);
    tauri::async_runtime::spawn_blocking(move || storage.reader_state(&book_id, change))
        .await
        .map_err(|_| "Data pembaca tidak tersedia")?
        .map_err(|_| "Data pembaca tidak tersedia".into())
}
#[tauri::command]
pub fn save_vocab_example(
    state: State<'_, AppState>,
    book_id: String,
    word: String,
    definition: Option<String>,
    chapter_title: Option<String>,
    example: Example,
) -> Result<VocabWord, String> {
    validate_record_id(&book_id)?;
    if word.len() > 1024
        || definition.as_ref().is_some_and(|s| s.len() > 4096)
        || chapter_title.as_ref().is_some_and(|s| s.len() > 2048)
    {
        return Err("Entri terlalu panjang".into());
    }
    state
        .storage
        .save_vocab_example(
            &book_id,
            &word,
            definition.as_deref(),
            chapter_title.as_deref(),
            example,
        )
        .map_err(|_| "Contoh belum tersimpan".into())
}
#[tauri::command]
pub fn vocab_examples(
    state: State<'_, AppState>,
    vocab_id: String,
) -> Result<Vec<Example>, String> {
    validate_record_id(&vocab_id)?;
    state
        .storage
        .vocab_examples(&vocab_id)
        .map_err(|_| "Contoh tidak tersedia".into())
}
#[tauri::command]
pub async fn translation_pack(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<Vec<(String, String)>, String> {
    let mut data = String::new();
    let change = match action.as_str() {
        "read" => None,
        "remove" => Some(""),
        "install" => {
            if let Some(file) = pick_file_async(
                &app,
                dialog_text(
                    &app,
                    ("Pilih paket frasa", "Paket frasa"),
                    ("Choose phrase pack", "Phrase pack"),
                ),
                &["tsv", "txt"],
            )
            .await
            {
                app.fs()
                    .open(file, OpenOptions::new().read(true).clone())
                    .map_err(|_| "Berkas tidak tersedia")?
                    .take(2_097_153)
                    .read_to_string(&mut data)
                    .map_err(|_| "Berkas tidak terbaca")?;
                if data.is_empty() {
                    return Err("Paket kosong".into());
                }
                Some(data.as_str())
            } else {
                None
            }
        }
        _ => return Err("Pilihan tidak valid".into()),
    };
    state
        .storage
        .translation_pack(change)
        .map_err(|_| "Paket frasa tidak valid".into())
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    text: String,
    #[serde(default)]
    excerpt: String,
    lang: String,
    pause: u16,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    action: String,
    token: String,
    index: u32,
    #[serde(default)]
    offset: u32,
    rate: f32,
    deadline: i64,
    unplug: bool,
    voice: String,
    clips: Vec<Clip>,
    #[serde(default)]
    book_id: String,
    #[serde(default)]
    chapter: u32,
    #[cfg(target_os = "android")]
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    progress: Option<tauri::ipc::Channel<serde_json::Value>>,
}
#[tauri::command]
pub async fn reader_audio(_app: AppHandle, request: Playback) -> Result<serde_json::Value, String> {
    if !request.book_id.is_empty() {
        validate_record_id(&request.book_id)?;
    }
    if !matches!(
        request.action.as_str(),
        "start" | "stop" | "status" | "timer" | "voices" | "pause" | "play"
    ) || (request.action != "voices" && request.token.trim().is_empty())
        || request.token.len() > 80
        || request.token.contains(char::is_control)
        || request.deadline < 0
        || request.chapter > 1_000_000
        || request.offset as u64 + request.clips.len() as u64 > 1_000_001
        || (request.action != "start" && !request.clips.is_empty())
        || request.voice.len() > 256
        || !(0.5..=2.5).contains(&request.rate)
        || request.clips.len() > 12000
        || request.clips.iter().any(|c| {
            c.excerpt.len() > 1024
                || (!request.book_id.is_empty() && c.excerpt.trim().is_empty())
                || c.text.trim().is_empty()
                || c.text.len() > 4096
                || c.lang.len() > 32
                || c.pause > 3000
        })
        || request.clips.iter().map(|c| c.text.len()).sum::<usize>() > 2_000_000
        || (request.action == "start" && request.index as usize >= request.clips.len())
    {
        return Err("Data suara tidak valid".into());
    }
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let mut request = request;
        if request.action == "start" && !request.book_id.is_empty() {
            request.progress = Some(progress_channel(&_app));
        }
        _app.state::<super::ReaderActions>()
            .0
            .run_mobile_plugin_async::<serde_json::Value>("readerAudio", request)
            .await
            .map_err(|_| "Suara lokal tidak tersedia".into())
    }
    #[cfg(not(target_os = "android"))]
    Err("Fitur khusus Android".into())
}

#[cfg(target_os = "android")]
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    book_id: String,
    position: yomiri_storage::reader_state::ListeningPosition,
}

#[cfg(target_os = "android")]
enum ProgressWrite {
    Position(ProgressEvent),
    Flush(tokio::sync::oneshot::Sender<()>),
}

#[cfg(target_os = "android")]
static PROGRESS_WRITES: std::sync::OnceLock<tokio::sync::mpsc::Sender<ProgressWrite>> =
    std::sync::OnceLock::new();

// One channel for the process. The service can advance the listening cursor
// even when Android suspends the WebView and its JavaScript timers.
#[cfg(target_os = "android")]
fn progress_channel(app: &AppHandle) -> tauri::ipc::Channel<serde_json::Value> {
    use tauri::{Manager, ipc::Channel};
    static PROGRESS: std::sync::OnceLock<Channel<serde_json::Value>> = std::sync::OnceLock::new();
    PROGRESS
        .get_or_init(|| {
            let storage = std::sync::Arc::clone(&app.state::<AppState>().storage);
            let (tx, mut rx) = tokio::sync::mpsc::channel::<ProgressWrite>(64);
            let _ = PROGRESS_WRITES.set(tx.clone());
            tauri::async_runtime::spawn(async move {
                while let Some(write) = rx.recv().await {
                    match write {
                        ProgressWrite::Flush(done) => {
                            let _ = done.send(());
                        }
                        ProgressWrite::Position(event) => {
                            let storage = std::sync::Arc::clone(&storage);
                            let saved = tauri::async_runtime::spawn_blocking(move || {
                                storage.reader_state(
                                    &event.book_id,
                                    Some(ReaderChange::Listen {
                                        position: event.position,
                                    }),
                                )
                            })
                            .await;
                            if !matches!(saved, Ok(Ok(_))) {
                                eprintln!("Listening position was not saved");
                            }
                        }
                    }
                }
            });
            Channel::new(move |body| {
                if let Ok(event) = body.deserialize::<ProgressEvent>()
                    && validate_record_id(&event.book_id).is_ok()
                    && tx.try_send(ProgressWrite::Position(event)).is_err()
                {
                    eprintln!("Listening position queue unavailable");
                }
                Ok(())
            })
        })
        .clone()
}
