//! Portable book packages and local library recovery. Keep both replacement
//! paths behind one sync guard for the entire storage operation.
use chrono::Utc;
use tauri::{AppHandle, State};
use yomiri_models::{HdzInspectReport, ImportReport, SnapshotInfo, YomiriResult};
use yomiri_storage::{HdzConflictPolicy, StorageEngine};

use crate::{
    AppState, ExportKind, dialog_text, discovery::CatalogSession, export_to_picked_dest,
    materialize_picked_file, permissions::Permissions, pick_file_async, save_file_async,
};

/// An Android picker can hand us a temporary copy. Keep the most recent
/// preview alive across the separate inspection and conflict-resolution IPCs.
/// Desktop paths always remain owned by the user.
#[derive(Default)]
pub(crate) struct PendingArchive(std::sync::Mutex<Option<crate::TempPickedFile>>);

impl PendingArchive {
    fn remember(&self, file: crate::TempPickedFile) -> Result<(), String> {
        let mut slot = self.0.lock().map_err(|_| "Paket tidak tersedia.")?;
        *slot = file.delete_on_drop.then_some(file);
        Ok(())
    }

    fn import<T>(
        &self,
        path: &std::path::Path,
        run: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut slot = self.0.lock().map_err(|_| "Paket tidak tersedia.")?;
        let selected = slot.as_ref().is_some_and(|file| file.path == path);
        let result = run();
        if selected && result.is_ok() {
            *slot = None;
        }
        result
    }
}

fn replace_library(
    state: &AppState,
    session: &CatalogSession,
    policy: &Permissions,
    replace: impl FnOnce(&StorageEngine) -> YomiriResult<()>,
) -> Result<(), String> {
    let _guard = state.sync_manager.pause_for_restore()?;
    if !state.pool.is_empty() {
        return Err("Tutup semua tab buku sebelum memulihkan pustaka.".into());
    }
    state.dict_pool.clear();
    session.clear();
    policy.clear();
    replace(&state.storage).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn export_book_hdz(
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

    export_to_picked_dest(
        &app,
        &state.storage,
        fp,
        ExportKind::Backup("hdz"),
        |path| {
            state
                .storage
                .export_book_hdz(&book_id, path)
                .map_err(|e| e.to_string())
        },
    )?;
    Ok(true)
}

#[tauri::command]
pub(crate) async fn pick_and_inspect_hdz(
    pending: State<'_, PendingArchive>,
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

    let report = state
        .storage
        .inspect_book_hdz(&temp.path)
        .map_err(|e| e.to_string())?;
    pending.remember(temp)?;
    Ok(Some(report))
}

#[tauri::command]
pub(crate) fn inspect_book_hdz_path(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<HdzInspectReport, String> {
    state
        .storage
        .inspect_book_hdz(std::path::Path::new(&source_path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn import_book_hdz_path(
    pending: State<'_, PendingArchive>,
    state: State<'_, AppState>,
    source_path: String,
    conflict_policy: Option<String>,
) -> Result<ImportReport, String> {
    let policy = conflict_policy
        .as_deref()
        .map(HdzConflictPolicy::parse)
        .unwrap_or_default();
    let path = std::path::Path::new(&source_path);
    pending.import(path, || {
        state
            .storage
            .import_book_hdz_with_policy(path, policy)
            .map_err(|e| e.to_string())
    })
}

#[tauri::command]
pub(crate) async fn pick_and_import_hdz(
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
pub(crate) fn list_snapshots(state: State<'_, AppState>) -> Result<Vec<SnapshotInfo>, String> {
    state.storage.list_snapshots().map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn create_snapshot(state: State<'_, AppState>) -> Result<SnapshotInfo, String> {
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
pub(crate) fn restore_snapshot(
    session: State<'_, CatalogSession>,
    policy: State<'_, Permissions>,
    state: State<'_, AppState>,
    file_name: String,
) -> Result<(), String> {
    replace_library(&state, &session, &policy, |storage| {
        storage.restore_snapshot(&file_name)
    })
}

#[tauri::command]
pub(crate) fn delete_snapshot(state: State<'_, AppState>, file_name: String) -> Result<(), String> {
    state
        .storage
        .delete_snapshot(&file_name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn export_full_backup(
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

    export_to_picked_dest(
        &app,
        &state.storage,
        fp,
        ExportKind::Backup("zip"),
        |path| {
            state
                .storage
                .export_full_vault_backup(path)
                .map_err(|e| e.to_string())
        },
    )
    .map(Some)
}

#[tauri::command]
pub(crate) async fn pick_and_restore_full_backup(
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

    replace_library(&state, &session, &policy, |storage| {
        storage.restore_full_vault_backup(&temp.path)
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempPickedFile;

    #[test]
    fn temporary_preview_survives_inspection_and_failure_until_import() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picked.hdz");
        std::fs::write(&path, b"package").unwrap();
        let pending = PendingArchive::default();
        pending
            .remember(TempPickedFile {
                path: path.clone(),
                delete_on_drop: true,
            })
            .unwrap();
        assert!(
            pending
                .import(&path, || Err::<(), _>("failed".to_owned()))
                .is_err()
        );
        assert!(path.exists());
        pending
            .import(&path, || {
                assert!(path.exists());
                Ok(())
            })
            .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn replacing_or_dropping_preview_never_deletes_user_files() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.hdz");
        let copy = dir.path().join("copy.hdz");
        std::fs::write(&original, b"source").unwrap();
        std::fs::write(&copy, b"temporary").unwrap();
        let pending = PendingArchive::default();
        pending
            .remember(TempPickedFile {
                path: copy.clone(),
                delete_on_drop: true,
            })
            .unwrap();
        pending.import(&original, || Ok(())).unwrap();
        assert!(copy.exists());
        pending
            .remember(TempPickedFile {
                path: original.clone(),
                delete_on_drop: false,
            })
            .unwrap();
        assert!(!copy.exists());
        drop(pending);
        assert_eq!(std::fs::read(original).unwrap(), b"source");
    }
}
