//! Staged official updates. Only Rust chooses a file, platform, release and installer.
//! A download never opens an installer. Installation requires a separate user action.
use crate::{AppState, Feature, Permissions, validate_record_id};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::io::{Read, Seek};
use std::{fs, io::Write, path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, watch};
use yomiri_services::updater;

const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct UpdateManager {
    staged: Mutex<Option<Package>>,
    cancel: watch::Sender<u64>,
}

struct Package {
    file: NamedTempFile,
    version: String,
    digest: [u8; 32],
    #[cfg(windows)]
    update: tauri_plugin_updater::Update,
}

#[derive(Serialize, Deserialize)]
pub struct UpdateContext {
    extension: String,
    version: String,
    books: Vec<String>,
    active_book: Option<String>,
    notes: String,
}

fn platform_extension() -> &'static str {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        use tauri::utils::{config::BundleType, platform::bundle_type};
        match bundle_type() {
            Some(BundleType::Msi) => "msi",
            Some(BundleType::Nsis) => "exe",
            _ => "",
        }
    }
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    {
        "apk"
    }
    #[cfg(not(any(
        all(windows, target_arch = "x86_64"),
        all(target_os = "android", target_arch = "aarch64")
    )))]
    {
        ""
    }
}

fn cache(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|_| "cache")?
        .join("app-updates");
    fs::create_dir_all(&dir).map_err(|_| "cache")?;
    if fs::symlink_metadata(&dir)
        .map_err(|_| "cache")?
        .file_type()
        .is_symlink()
    {
        return Err("cache".into());
    }
    Ok(dir)
}

pub fn clean_cache(app: &AppHandle) {
    let Ok(dir) = cache(app) else { return };
    if let Ok(files) = fs::read_dir(dir) {
        for entry in files.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("yomiri-")
                && (name.ends_with(".part") || name.ends_with(".apk"))
                && entry.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn valid_books(books: &[String]) -> bool {
    books.len() <= 32 && books.iter().all(|id| validate_record_id(id).is_ok())
}

fn consume_receipt(path: &std::path::Path) -> Option<UpdateContext> {
    let metadata = fs::symlink_metadata(path).ok()?;
    let result = if metadata.is_file() && metadata.len() <= 65536 {
        fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice::<UpdateContext>(&data).ok())
    } else {
        None
    };
    let _ = fs::remove_file(path);
    result.filter(|r| r.version == CURRENT && valid_books(&r.books))
}

/// Preferences stay on this device. Library restore and sync cannot enable downloads.
#[derive(Default, Serialize, Deserialize)]
pub struct Preferences {
    check_on_settings: bool,
    download: bool,
    wifi_only: bool,
}

#[tauri::command]
pub fn update_preferences(
    app: AppHandle,
    value: Option<Preferences>,
) -> Result<Preferences, String> {
    let dir = app.path().app_local_data_dir().map_err(|_| "cache")?;
    let path = dir.join("update-preferences.json");
    if let Some(pref) = value {
        let mut tmp = NamedTempFile::new_in(dir).map_err(|_| "cache")?;
        serde_json::to_writer(tmp.as_file_mut(), &pref).map_err(|_| "cache")?;
        tmp.persist(path).map_err(|_| "cache")?;
        return Ok(pref);
    }
    Ok(fs::read(path)
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default())
}

#[tauri::command]
pub fn update_context(app: AppHandle) -> Result<UpdateContext, String> {
    let receipt = consume_receipt(&cache(&app)?.join("restart.json"));
    Ok(UpdateContext {
        extension: platform_extension().to_owned(),
        version: CURRENT.to_owned(),
        books: receipt
            .as_ref()
            .map(|r| r.books.clone())
            .unwrap_or_default(),
        active_book: receipt.as_ref().and_then(|r| r.active_book.clone()),
        notes: receipt.map(|r| r.notes).unwrap_or_default(),
    })
}

#[cfg(target_os = "android")]
async fn android(app: &AppHandle, p: &Package, action: &str) -> Result<String, String> {
    use base64::Engine;
    let file = p
        .file
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("cache")?;
    let response = app
        .state::<crate::ReaderActions>()
        .0
        .run_mobile_plugin_async::<serde_json::Value>(
            "updatePackage",
            serde_json::json!({"action":action, "name":file, "version":p.version,
            "digest":base64::engine::general_purpose::STANDARD.encode(p.digest)}),
        )
        .await
        .map_err(|_| {
            if action == "verify" {
                "signature_invalid"
            } else {
                "install_failed"
            }
        })?;
    response["status"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "install_failed".into())
}

async fn on_wifi(_app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        windows::Networking::Connectivity::NetworkInformation::GetInternetConnectionProfile()
            .and_then(|p| p.IsWlanConnectionProfile())
            .unwrap_or(false)
    }
    #[cfg(target_os = "android")]
    {
        _app.state::<crate::ReaderActions>()
            .0
            .run_mobile_plugin_async::<serde_json::Value>("updateWifi", serde_json::json!({}))
            .await
            .is_ok_and(|r| r["wifi"] == true)
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        false
    }
}

#[cfg(windows)]
fn read_package(file: &mut NamedTempFile, digest: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let f = file.as_file_mut();
    f.rewind().map_err(|_| "cache")?;
    f.take(96 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "cache")?;
    if bytes.is_empty() || bytes.len() > 96 * 1024 * 1024 || Sha256::digest(&bytes)[..] != *digest {
        return Err("signature_invalid".into());
    }
    Ok(bytes)
}

async fn prepare(app: &AppHandle, version: String, pre: bool) -> Result<Package, String> {
    let ext = platform_extension();
    if ext.is_empty() {
        return Err("unsupported".into());
    }
    let dir = cache(app)?;
    let mut file = tempfile::Builder::new()
        .prefix("yomiri-")
        .suffix(if ext == "apk" { ".apk" } else { ".part" })
        .tempfile_in(&dir)
        .map_err(|_| "cache")?;
    let budget = yomiri_storage::space::available(&dir)
        .map(|n| n.saturating_sub(yomiri_storage::space::RESERVE) / 2);
    let verified = updater::download(
        CURRENT,
        &version,
        ext,
        pre,
        file.as_file_mut(),
        budget,
        |percent| {
            let _ = app.emit("yomiri://stage-progress", percent);
        },
    )
    .await?;
    file.as_file().sync_all().map_err(|_| "cache")?;
    #[cfg(windows)]
    let update = {
        use tauri_plugin_updater::UpdaterExt;
        let manifest = updater::windows_manifest(CURRENT, &version, ext, pre).await?;
        let url = manifest["url"]
            .as_str()
            .ok_or("signature_invalid")?
            .parse()
            .map_err(|_| "signature_invalid")?;
        app.updater_builder()
            .endpoints(vec![url])
            .and_then(|b| b.build())
            .and_then(|u| u.restore_update(manifest))
            .map_err(|_| "signature_invalid")?
            .ok_or("release_changed")?
    };
    #[cfg(windows)]
    update
        .verify(&read_package(&mut file, &verified.digest)?)
        .map_err(|_| "signature_invalid")?;
    // Android streams the APK in the native verifier, including at handoff.
    let package = Package {
        file,
        version,
        digest: verified.digest,
        #[cfg(windows)]
        update,
    };
    #[cfg(target_os = "android")]
    android(app, &package, "verify").await?;
    Ok(package)
}

#[tauri::command]
pub async fn stage_update(
    app: AppHandle,
    manager: State<'_, UpdateManager>,
    policy: State<'_, Permissions>,
    version: String,
    include_prerelease: bool,
    wifi_only: bool,
) -> Result<(), String> {
    let mut cancel = manager.cancel.subscribe();
    let mut staged = manager.staged.try_lock().map_err(|_| "busy")?;
    if staged.is_some() {
        return Err("busy".into());
    }
    policy
        .run(Feature::Updates, async {
            if wifi_only && !on_wifi(&app).await {
                return Err("wifi".into());
            }
            let task = prepare(&app, version, include_prerelease);
            tokio::pin!(task);
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.changed() => return Err("cancelled".into()),
                    res = &mut task => {
                        *staged = Some(res?);
                        return Ok(());
                    }
                    _ = tokio::time::sleep(Duration::from_secs(2)), if wifi_only => {
                        if !on_wifi(&app).await {
                            return Err("wifi".into());
                        }
                    }
                }
            }
        })
        .await
}

#[tauri::command]
pub async fn discard_update(manager: State<'_, UpdateManager>) -> Result<(), String> {
    cancel_staging(&manager).await;
    Ok(())
}

async fn cancel_staging(manager: &UpdateManager) {
    manager.cancel.send_modify(|n| *n = n.wrapping_add(1));
    manager.staged.lock().await.take();
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    manager: State<'_, UpdateManager>,
    state: State<'_, AppState>,
    version: String,
    books: Vec<String>,
    notes: String,
    active_book: Option<String>,
) -> Result<String, String> {
    if active_book.as_ref().is_some_and(|id| !books.contains(id))
        || !valid_books(&books)
        || notes.len() > 16384
    {
        return Err("invalid_session".into());
    }
    let mut staged = manager.staged.try_lock().map_err(|_| "busy")?;
    let p = staged
        .as_mut()
        .filter(|p| p.version == version)
        .ok_or("not_ready")?;
    #[cfg(target_os = "android")]
    if android(&app, p, "permission").await? != "allowed" {
        return Ok("permission".into());
    }
    #[cfg(windows)]
    let bytes = read_package(&mut p.file, &p.digest)?;
    let storage = state.storage.clone();
    let dir = cache(&app)?;
    let target = dir.join("restart.json");
    let receipt = UpdateContext {
        version,
        books,
        active_book,
        notes,
        extension: String::new(),
    };
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        // An upgrade must never rotate away existing recovery points.
        storage.create_snapshot(u32::MAX).map_err(|_| "snapshot")?;
        let mut tmp = NamedTempFile::new_in(&dir).map_err(|_| "cache")?;
        let data = serde_json::to_vec(&receipt).map_err(|_| "cache")?;
        tmp.write_all(&data).map_err(|_| "cache")?;
        tmp.as_file().sync_all().map_err(|_| "cache")?;
        tmp.persist(dir.join("restart.json")).map_err(|_| "cache")?;
        Ok(())
    })
    .await
    .map_err(|_| "snapshot")??;
    #[cfg(windows)]
    let result = p
        .update
        .install(bytes)
        .map(|_| "ok".to_string())
        .map_err(|_| "install_failed".to_string());
    #[cfg(target_os = "android")]
    let result = android(&app, p, "install").await;
    #[cfg(not(any(windows, target_os = "android")))]
    let result: Result<String, String> = Err("unsupported".into());
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn staging_rechecks_download_digest_before_install() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"original").unwrap();
        let digest = Sha256::digest(b"original").into();
        assert_eq!(read_package(&mut tmp, &digest).unwrap(), b"original");
        tmp.write_all(b"changed").unwrap();
        assert!(read_package(&mut tmp, &digest).is_err());
    }

    #[test]
    fn cancelling_a_transfer_releases_the_slot_and_does_not_cancel_the_next_one() {
        tauri::async_runtime::block_on(async {
            let manager = UpdateManager::default();
            let mut signal = manager.cancel.subscribe();
            let transfer = manager.staged.lock().await;
            let observe = async {
                signal.changed().await.unwrap();
                drop(transfer);
            };
            tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(cancel_staging(&manager), observe);
            })
            .await
            .unwrap();
            assert!(manager.staged.try_lock().unwrap().is_none());
            assert!(!manager.cancel.subscribe().has_changed().unwrap());
        });
    }

    #[test]
    fn handoff_is_one_time_and_bound_to_installed_version() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("restart.json");
        for version in ["0.0.1", CURRENT] {
            let data = serde_json::json!({"version":version,"extension":"exe","books":["abc"],"active_book":"abc","notes":"release"});
            fs::write(&path, data.to_string()).unwrap();
            let receipt = consume_receipt(&path);
            assert_eq!(receipt.is_some(), version == CURRENT);
            if let Some(restored) = receipt {
                assert_eq!(restored.active_book.as_deref(), Some("abc"));
            }
            assert!(consume_receipt(&path).is_none());
        }
        assert!(!valid_books(&["bad\nid".to_string()]));
        assert!(!valid_books(&vec!["id".into(); 33]));
    }
}
