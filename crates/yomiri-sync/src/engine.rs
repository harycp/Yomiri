//! Dual-mode Delta Sync Engine (`yomiri Cloud` Gateway <-> PostgreSQL/B2 AND portable BYO
//! `WebDAV` / `S3/B2` / `LocalFolder` with advisory lock, two-phase cursor commit, & binary sync).

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use chrono::{DateTime, Duration, Utc};
use yomiri_models::{
    Book, BookStyleOverride, Bookmark, Collection, CollectionBookLink, ConflictStrategy,
    ConnectionTestResult, YomiriError, YomiriResult, Note, PluginRecord, ReadingProgress,
    ReadingSession, Shelf, ShelfBookLink, SyncConfig, SyncCursor, SyncDeltaBundle,
    SyncProviderKind, SyncPullRequest, SyncPushRequest, SyncReport, SyncSecrets, TextRule,
    VocabWord,
};
use yomiri_services::{ApiGatewayConfig, YomiriApiClient, download_verified_cover_bytes};
use yomiri_storage::StorageEngine;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::drivers::{LocalFolderStore, RemoteObjectStore, S3Store, WebDavStore, gateway_b2};

const MANIFEST_KEY: &str = "manifest.json";
const LOCK_KEY: &str = "yomiri.lock";
const LOCK_LEASE_MINUTES: i64 = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PortableLock {
    device_id: String,
    acquired_at: DateTime<Utc>,
}

/// Resolves a record-level conflict between a local timestamp and remote timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictWinner {
    Local,
    Remote,
}

#[must_use]
pub fn resolve_timestamp_conflict(
    local_updated_at: DateTime<Utc>,
    remote_updated_at: DateTime<Utc>,
    strategy: ConflictStrategy,
) -> ConflictWinner {
    match strategy {
        ConflictStrategy::PreferLocal => ConflictWinner::Local,
        ConflictStrategy::PreferCloud => ConflictWinner::Remote,
        ConflictStrategy::LastWriteWins => {
            if local_updated_at >= remote_updated_at {
                ConflictWinner::Local
            } else {
                ConflictWinner::Remote
            }
        }
    }
}

/// Builds the concrete BYO `RemoteObjectStore` driver for `WebDav`, `S3Compatible`, or `LocalFolder`.
pub fn build_byo_store(
    config: &SyncConfig,
    secrets: &SyncSecrets,
) -> YomiriResult<Arc<dyn RemoteObjectStore>> {
    match config.provider {
        SyncProviderKind::LocalFolder => {
            let store = LocalFolderStore::new(&config.local_folder_path)?;
            Ok(Arc::new(store))
        }
        SyncProviderKind::WebDav => {
            let password = secrets.webdav_password.as_deref().unwrap_or("");
            let store = WebDavStore::new(
                &config.webdav_url,
                &config.webdav_username,
                password,
                &config.webdav_root_path,
            )?;
            Ok(Arc::new(store))
        }
        SyncProviderKind::S3Compatible => {
            let secret_key = secrets.s3_secret_key.as_deref().unwrap_or("");
            let store = S3Store::new(
                &config.s3_endpoint,
                &config.s3_region,
                &config.s3_bucket,
                &config.s3_access_key_id,
                secret_key,
                &config.s3_prefix,
                config.s3_force_path_style,
            )?;
            Ok(Arc::new(store))
        }
        SyncProviderKind::None | SyncProviderKind::YomiriCloud => {
            Err(YomiriError::ValidationError(
                "Provider ini tidak memakai BYO object store langsung".to_string(),
            ))
        }
    }
}

/// Tests connectivity against the configured sync target without corrupting user data.
pub async fn test_sync_connection(
    config: &SyncConfig,
    secrets: &SyncSecrets,
    device_id: &str,
) -> YomiriResult<ConnectionTestResult> {
    let started = Instant::now();
    match config.provider {
        SyncProviderKind::None => Ok(ConnectionTestResult {
            ok: false,
            provider: SyncProviderKind::None,
            latency_ms: 0,
            message: "Mode sinkronisasi belum diaktifkan (Lokal saja)".to_string(),
        }),
        SyncProviderKind::YomiriCloud => {
            let token = secrets.access_token.as_deref().unwrap_or("");
            if token.trim().is_empty() {
                return Err(YomiriError::Unauthorized(
                    "Silakan masuk ke akun Yomiri terlebih dahulu".to_string(),
                ));
            }
            let api = YomiriApiClient::new(ApiGatewayConfig {
                api_base_url: config.gateway_url.clone(),
            });
            let user = api.get_me(token, device_id).await?;
            Ok(ConnectionTestResult {
                ok: true,
                provider: SyncProviderKind::YomiriCloud,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                message: format!("Terhubung ke Yomiri Cloud sebagai {}", user.email),
            })
        }
        SyncProviderKind::WebDav | SyncProviderKind::S3Compatible | SyncProviderKind::LocalFolder => {
            let store = build_byo_store(config, secrets)?;
            let message = store.verify_connection().await?;
            Ok(ConnectionTestResult {
                ok: true,
                provider: config.provider,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                message,
            })
        }
    }
}

/// Executes a full incremental delta sync cycle with Two-Phase Cursor Commit.
pub async fn run_sync_cycle(
    storage: &StorageEngine,
    config: &SyncConfig,
    secrets: &SyncSecrets,
) -> YomiriResult<SyncReport> {
    match config.provider {
        SyncProviderKind::None => Ok(SyncReport {
            synced_at: None,
            status_message: "Sinkronisasi tidak aktif (mode lokal)".to_string(),
            ..Default::default()
        }),
        SyncProviderKind::YomiriCloud => run_gateway_sync(storage, config, secrets).await,
        SyncProviderKind::WebDav | SyncProviderKind::S3Compatible | SyncProviderKind::LocalFolder => {
            let store = build_byo_store(config, secrets)?;
            run_byo_store_sync(storage, store.as_ref(), config).await
        }
    }
}

async fn run_gateway_sync(
    storage: &StorageEngine,
    config: &SyncConfig,
    secrets: &SyncSecrets,
) -> YomiriResult<SyncReport> {
    let access_token = secrets
        .access_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| YomiriError::Unauthorized("Token sesi yomiri tidak tersedia".to_string()))?;

    let api = YomiriApiClient::new(ApiGatewayConfig {
        api_base_url: config.gateway_url.clone(),
    });
    let device_id = storage.get_or_create_device_id()?;
    let mut cursor = storage.get_global_sync_cursor()?;

    // Phase 1: Pull remote delta first & apply atomically to local SQLite
    let pull_resp = api
        .pull_sync_delta(
            access_token,
            &SyncPullRequest {
                since: cursor.last_pulled_at,
                device_id: device_id.clone(),
            },
        )
        .await?;

    let (applied_pulled, conflicts) =
        storage.apply_remote_sync_delta(&pull_resp.bundle, config.conflict_strategy)?;

    // Optional Phase 1b: Download missing book files & covers referenced remotely
    let mut downloaded_files = 0usize;
    if config.auto_download_books {
        let books = storage.list_books(false)?;
        for book in &books {
            let needs_binary = !has_valid_local_file(book.local_path.as_deref());
            if needs_binary && book.remote_object_key.is_some() {
                let target_path = storage.vault().books_dir().join(format!(
                    "{}.{}",
                    book.id,
                    book.format.as_str()
                ));
                if gateway_b2::download_book_via_gateway(
                    &api,
                    access_token,
                    &book.id,
                    book.remote_object_key.as_deref(),
                    Some(book.format.as_str()),
                    &target_path,
                )
                .await
                .is_ok()
                {
                    let _ = storage
                        .attach_downloaded_book_path(&book.id, &target_path.to_string_lossy());
                    downloaded_files += 1;
                }
            }

            if storage.vault().find_cover_file(&book.id).is_none()
                && let Some(ref cover_url) = book.cover_url
                && let Ok((ext, bytes)) = download_verified_cover_bytes(cover_url).await
            {
                let _ = storage.vault().save_cover_bytes(&book.id, &ext, &bytes);
            }
        }
    }

    // Phase 2: Upload missing book binaries & covers before pushing DB delta so remote_object_key
    // & cover_url are captured in the outgoing SQLite delta.
    let mut uploaded_files = 0usize;
    if config.auto_upload_books || config.auto_upload_covers {
        let books = storage.list_books(false)?;
        for book in &books {
            if config.auto_upload_books
                && book.remote_object_key.is_none()
                && let Some(ref lp) = book.local_path
                && Path::new(lp).is_file()
            {
                match gateway_b2::upload_book_via_gateway(
                    &api,
                    access_token,
                    &book.id,
                    book.format.as_str(),
                    Path::new(lp),
                )
                .await
                {
                    Ok(object_key) => {
                        storage.update_book_remote_refs(&book.id, Some(&object_key), None, None)?;
                        uploaded_files += 1;
                    }
                    Err(YomiriError::Unauthorized(msg)) => {
                        return Err(YomiriError::Unauthorized(msg));
                    }
                    Err(_) => {
                        // Server B2 may be unconfigured on free-tier self-host; preserve local integrity
                        // and continue metadata sync cleanly without advancing false references.
                    }
                }
            }

            if config.auto_upload_covers
                && book.cover_url.is_none()
                && let Some(cover_path) = storage.vault().find_cover_file(&book.id)
            {
                match gateway_b2::upload_cover_via_cloudinary(
                    &api,
                    access_token,
                    &book.id,
                    &cover_path,
                )
                .await
                {
                    Ok((secure_url, public_id)) => {
                        let _ = api
                            .commit_cover_metadata(access_token, &book.id, &secure_url, &public_id)
                            .await;
                        storage.update_book_remote_refs(
                            &book.id,
                            None,
                            Some(&secure_url),
                            Some(&public_id),
                        )?;
                        uploaded_files += 1;
                    }
                    Err(YomiriError::Unauthorized(msg)) => {
                        return Err(YomiriError::Unauthorized(msg));
                    }
                    Err(_) => {}
                }
            }
        }
    }

    // Phase 3: Export dirty local delta & push to Gateway PostgreSQL
    let local_delta = storage.export_sync_delta_since(cursor.last_pushed_at)?;
    let outgoing_count = local_delta.record_count();
    let push_server_time = if outgoing_count > 0 {
        let push_resp = api
            .push_sync_delta(
                access_token,
                &SyncPushRequest {
                    device_id,
                    bundle: local_delta,
                },
            )
            .await?;
        push_resp.server_time
    } else {
        pull_resp.server_time
    };

    // Two-Phase Cursor Commit: ONLY committed after pull + binary sync + push all succeed!
    cursor.last_pulled_at = Some(pull_resp.server_time);
    cursor.last_pushed_at = Some(push_server_time);
    storage.save_sync_cursor(&cursor)?;

    Ok(SyncReport {
        pushed_records: outgoing_count,
        pulled_records: applied_pulled,
        conflicts_resolved: conflicts,
        uploaded_files,
        downloaded_files,
        synced_at: Some(push_server_time),
        status_message: format!(
            "Sinkronisasi selesai ({outgoing_count} dikirim, {applied_pulled} diterima)"
        ),
    })
}

/// Portable BYO sync against any `RemoteObjectStore` (`WebDavStore`, `S3Store`, `LocalFolderStore`).
pub async fn run_byo_store_sync(
    storage: &StorageEngine,
    store: &dyn RemoteObjectStore,
    config: &SyncConfig,
) -> YomiriResult<SyncReport> {
    let device_id = storage.get_or_create_device_id()?;
    let mut cursor = storage.get_global_sync_cursor()?;

    // Acquire advisory portable lock with 5-minute stale lease protection
    if let Some(lock_bytes) = store.get_object_optional(LOCK_KEY).await?
        && let Ok(existing_lock) = serde_json::from_slice::<PortableLock>(&lock_bytes)
        && existing_lock.device_id != device_id
        && Utc::now() - existing_lock.acquired_at < Duration::minutes(LOCK_LEASE_MINUTES)
    {
        return Err(YomiriError::SyncError(
            "Sinkronisasi sedang berjalan di perangkat lain. Coba lagi sebentar.".to_string(),
        ));
    }

    let our_lock = PortableLock {
        device_id: device_id.clone(),
        acquired_at: Utc::now(),
    };
    let lock_bytes = serde_json::to_vec_pretty(&our_lock)?;
    store
        .put_object(LOCK_KEY, lock_bytes, "application/json")
        .await?;

    let sync_result = execute_byo_sync_inner(storage, store, config, &device_id, &mut cursor).await;

    // Always release our advisory lock
    let _ = store.delete_object(LOCK_KEY).await;

    sync_result
}

async fn execute_byo_sync_inner(
    storage: &StorageEngine,
    store: &dyn RemoteObjectStore,
    config: &SyncConfig,
    device_id: &str,
    cursor: &mut SyncCursor,
) -> YomiriResult<SyncReport> {
    // 1. Download existing remote manifest (if present) and apply locally
    let remote_manifest: Option<SyncDeltaBundle> =
        match store.get_object_optional(MANIFEST_KEY).await? {
            Some(bytes) if !bytes.is_empty() => Some(serde_json::from_slice(&bytes)?),
            _ => None,
        };

    let (pulled_records, conflicts) = if let Some(ref remote_bundle) = remote_manifest {
        storage.apply_remote_sync_delta(remote_bundle, config.conflict_strategy)?
    } else {
        (0, 0)
    };

    // Index existing remote book/cover keys once to make incremental syncs O(N) without redundant PUTs
    let remote_book_keys: HashSet<String> = store
        .list_prefix("books")
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();
    let remote_cover_keys: HashSet<String> = store
        .list_prefix("covers")
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut uploaded_files = 0usize;
    let mut downloaded_files = 0usize;

    let books = storage.list_books(false)?;
    for book in &books {
        let book_key = format!("books/{}.{}", book.id, book.format.as_str());

        // Upload missing local binary to BYO store
        if config.auto_upload_books
            && !remote_book_keys.contains(&book_key)
            && let Some(ref lp) = book.local_path
            && Path::new(lp).is_file()
        {
            store
                .put_file(&book_key, Path::new(lp), "application/octet-stream")
                .await?;
            storage.update_book_remote_refs(&book.id, Some(&book_key), None, None)?;
            uploaded_files += 1;
        }

        // Download missing book binary from BYO store
        if config.auto_download_books && !has_valid_local_file(book.local_path.as_deref()) {
            let candidate_key = book
                .remote_object_key
                .clone()
                .filter(|k| remote_book_keys.contains(k))
                .or_else(|| {
                    if remote_book_keys.contains(&book_key) {
                        Some(book_key.clone())
                    } else {
                        None
                    }
                });
            if let Some(key) = candidate_key {
                let target_path = storage.vault().books_dir().join(format!(
                    "{}.{}",
                    book.id,
                    book.format.as_str()
                ));
                store.get_file(&key, &target_path).await?;
                storage.attach_downloaded_book_path(&book.id, &target_path.to_string_lossy())?;
                downloaded_files += 1;
            }
        }

        // Upload cover if missing remotely
        if config.auto_upload_covers
            && let Some(cover_path) = storage.vault().find_cover_file(&book.id)
        {
            let ext = cover_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jpg")
                .to_ascii_lowercase();
            let cover_key = format!("covers/{}.{}", book.id, ext);
            if !remote_cover_keys.contains(&cover_key) {
                store
                    .put_file(&cover_key, &cover_path, "application/octet-stream")
                    .await?;
                uploaded_files += 1;
            }
        }

        // Download missing cover locally
        if storage.vault().find_cover_file(&book.id).is_none() {
            let prefix_dot = format!("covers/{}.", book.id);
            if let Some(cover_key) = remote_cover_keys
                .iter()
                .find(|k| k.starts_with(&prefix_dot))
            {
                let ext = Path::new(cover_key)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("jpg");
                let target_cover = storage
                    .vault()
                    .covers_dir()
                    .join(format!("{}.{ext}", book.id));
                if store.get_file(cover_key, &target_cover).await.is_ok() {
                    downloaded_files += 1;
                }
            }
        }
    }

    // 3. Build authoritative portable snapshot manifest (merging full local snapshot + remote manifest)
    let dirty_count = storage
        .export_sync_delta_since(cursor.last_pushed_at)?
        .record_count();
    let local_full = storage.export_sync_delta_since(None)?;
    let merged_manifest = match remote_manifest {
        Some(ref remote) => {
            merge_delta_bundles(device_id, &local_full, remote, config.conflict_strategy)
        }
        None => local_full,
    };

    // Upload portable manifest ONLY after binaries & covers finished cleanly
    let manifest_bytes = serde_json::to_vec_pretty(&merged_manifest)?;
    store
        .put_object(MANIFEST_KEY, manifest_bytes, "application/json")
        .await?;

    // Two-Phase Cursor Commit: advance ONLY after manifest.json upload succeeded!
    let now = Utc::now();
    cursor.last_pulled_at = Some(now);
    cursor.last_pushed_at = Some(now);
    storage.save_sync_cursor(cursor)?;

    Ok(SyncReport {
        pushed_records: dirty_count,
        pulled_records,
        conflicts_resolved: conflicts,
        uploaded_files,
        downloaded_files,
        synced_at: Some(now),
        status_message: format!(
            "Sinkronisasi selesai ({dirty_count} baris diselaraskan, {uploaded_files} diunggah, {downloaded_files} diunduh)"
        ),
    })
}

fn has_valid_local_file(local_path: Option<&str>) -> bool {
    local_path.is_some_and(|p| Path::new(p).is_file())
}

/// Ensures missing book file check is async-friendly where needed without extra allocations.
#[allow(dead_code)]
async fn async_file_exists(path: &PathBuf) -> bool {
    fs::try_exists(path).await.unwrap_or(false)
}

fn merge_delta_bundles(
    device_id: &str,
    local: &SyncDeltaBundle,
    remote: &SyncDeltaBundle,
    strategy: ConflictStrategy,
) -> SyncDeltaBundle {
    let user_settings = match (&local.user_settings, &remote.user_settings) {
        (Some(l), Some(r)) => {
            match resolve_timestamp_conflict(l.updated_at, r.updated_at, strategy) {
                ConflictWinner::Local => Some(l.clone()),
                ConflictWinner::Remote => Some(r.clone()),
            }
        }
        (Some(l), None) => Some(l.clone()),
        (None, Some(r)) => Some(r.clone()),
        (None, None) => None,
    };

    SyncDeltaBundle {
        device_id: device_id.to_string(),
        generated_at: Utc::now(),
        books: merge_list_by_key(
            &local.books,
            &remote.books,
            |b: &Book| b.id.clone(),
            |b| b.updated_at,
            strategy,
        ),
        shelves: merge_list_by_key(
            &local.shelves,
            &remote.shelves,
            |s: &Shelf| s.id.clone(),
            |s| s.updated_at,
            strategy,
        ),
        shelf_books: merge_list_by_key(
            &local.shelf_books,
            &remote.shelf_books,
            |s: &ShelfBookLink| format!("{}::{}", s.shelf_id, s.book_id),
            |s| s.updated_at,
            strategy,
        ),
        collections: merge_list_by_key(
            &local.collections,
            &remote.collections,
            |c: &Collection| c.id.clone(),
            |c| c.updated_at,
            strategy,
        ),
        collection_books: merge_list_by_key(
            &local.collection_books,
            &remote.collection_books,
            |c: &CollectionBookLink| format!("{}::{}", c.collection_id, c.book_id),
            |c| c.updated_at,
            strategy,
        ),
        reading_progress: merge_list_by_key(
            &local.reading_progress,
            &remote.reading_progress,
            |p: &ReadingProgress| p.book_id.clone(),
            |p| p.updated_at,
            strategy,
        ),
        notes: merge_list_by_key(
            &local.notes,
            &remote.notes,
            |n: &Note| n.id.clone(),
            |n| n.updated_at,
            strategy,
        ),
        bookmarks: merge_list_by_key(
            &local.bookmarks,
            &remote.bookmarks,
            |b: &Bookmark| b.id.clone(),
            |b| b.updated_at,
            strategy,
        ),
        vocab_words: merge_list_by_key(
            &local.vocab_words,
            &remote.vocab_words,
            |v: &VocabWord| v.id.clone(),
            |v| v.updated_at,
            strategy,
        ),
        reading_sessions: merge_list_by_key(
            &local.reading_sessions,
            &remote.reading_sessions,
            |s: &ReadingSession| format!("{}::{}", s.book_id, s.date_ymd),
            |s| s.updated_at,
            strategy,
        ),
        user_settings,
        book_style_overrides: merge_list_by_key(
            &local.book_style_overrides,
            &remote.book_style_overrides,
            |o: &BookStyleOverride| o.book_id.clone(),
            |o| o.updated_at,
            strategy,
        ),
        text_rules: merge_list_by_key(
            &local.text_rules,
            &remote.text_rules,
            |r: &TextRule| r.id.clone(),
            |r| r.updated_at,
            strategy,
        ),
        plugins: merge_list_by_key(
            &local.plugins,
            &remote.plugins,
            |p: &PluginRecord| p.id.clone(),
            |p| p.updated_at,
            strategy,
        ),
    }
}

fn merge_list_by_key<T: Clone, FKey, FTime>(
    local: &[T],
    remote: &[T],
    key_fn: FKey,
    time_fn: FTime,
    strategy: ConflictStrategy,
) -> Vec<T>
where
    FKey: Fn(&T) -> String,
    FTime: Fn(&T) -> DateTime<Utc>,
{
    let mut map: HashMap<String, T> = HashMap::new();
    for item in remote {
        map.insert(key_fn(item), item.clone());
    }
    for item in local {
        let key = key_fn(item);
        match map.get(&key) {
            None => {
                map.insert(key, item.clone());
            }
            Some(rem) => {
                if resolve_timestamp_conflict(time_fn(item), time_fn(rem), strategy)
                    == ConflictWinner::Local
                {
                    map.insert(key, item.clone());
                }
            }
        }
    }
    map.into_values().collect()
}
