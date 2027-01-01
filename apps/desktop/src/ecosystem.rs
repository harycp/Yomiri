//! Phase 5 desktop orchestration helpers: KOReader Sync, OPDS catalog management & downloads,
//! Obsidian/Anki note & vocab exports, App Lock secret lifecycle, and GitHub Releases updates.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use uuid::Uuid;
use yomiri_formats::compute_partial_md5;
use yomiri_models::{
    AnkiExportReport, AppLockConfig, AppLockMode, AppLockStatus, Book, IntegrationsConfig,
    IntegrationsConfigView, KoreaderConfig, KoreaderConfigView, KoreaderSyncReport, NoteFilter,
    ObsidianExportReport, OpdsCatalog, OpdsCatalogView, OpdsFeed, ReadingProgress,
    UpdateCheckResult, VocabQuery, YomiriError, YomiriResult,
};
use yomiri_services::{
    anki, app_lock, koreader,
    opds::{self, OpdsAuth},
    updater,
};
use yomiri_storage::StorageEngine;

use crate::{
    keyring_vault,
    session::{BookSessionPool, import_with_status, resolve_book_vault_path},
};

/// Returns all configured OPDS catalogs with Keyring `has_password` status (never exposing passwords).
pub fn list_opds_catalog_views(storage: &StorageEngine) -> YomiriResult<Vec<OpdsCatalogView>> {
    let list = storage.list_opds_catalogs()?;
    Ok(list
        .into_iter()
        .map(|catalog| {
            let has_password = keyring_vault::has_opds_password(&catalog.id);
            OpdsCatalogView {
                catalog,
                has_password,
            }
        })
        .collect())
}

/// Adds or updates an OPDS catalog, validating its URL and saving any password solely in OS Keyring.
pub fn save_opds_catalog_entry(
    storage: &StorageEngine,
    id: Option<String>,
    name: String,
    url: String,
    username: String,
    password: Option<String>,
    allow_local_network: bool,
) -> YomiriResult<OpdsCatalogView> {
    let clean_name = name.trim().to_string();
    let clean_url = url.trim().to_string();
    if clean_name.is_empty() || clean_url.is_empty() {
        return Err(YomiriError::ValidationError(
            "Nama dan alamat katalog wajib diisi.".to_string(),
        ));
    }
    let effective_local = allow_local_network;
    opds::validate_opds_url(&clean_url, effective_local)?;

    let mut list = storage.list_opds_catalogs()?;
    let now = Utc::now();
    let cat_id = id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let updated = if let Some(existing) = list.iter_mut().find(|c| c.id == cat_id) {
        if (existing.url != clean_url || existing.username != username.trim())
            && password.is_none()
            && keyring_vault::has_opds_password(&cat_id)
        {
            return Err(YomiriError::ValidationError(
                "Alamat atau akun berubah. Masukkan ulang sandi katalog.".into(),
            ));
        }
        existing.name = clean_name;
        existing.url = clean_url;
        existing.username = username.trim().to_string();
        existing.allow_local_network = effective_local;
        existing.updated_at = now;
        existing.clone()
    } else {
        let entry = OpdsCatalog {
            id: cat_id.clone(),
            name: clean_name,
            url: clean_url,
            username: username.trim().to_string(),
            allow_local_network: effective_local,
            created_at: now,
            updated_at: now,
        };
        list.push(entry.clone());
        entry
    };

    storage.save_opds_catalogs(&list)?;
    if let Some(pw) = password {
        let trimmed = pw.trim();
        if trimmed.is_empty() {
            keyring_vault::save_opds_password(&cat_id, None)?;
        } else {
            keyring_vault::save_opds_password(&cat_id, Some(&pw))?;
        }
    }

    Ok(OpdsCatalogView {
        has_password: keyring_vault::has_opds_password(&cat_id),
        catalog: updated,
    })
}

pub fn delete_opds_catalog_entry(storage: &StorageEngine, catalog_id: &str) -> YomiriResult<()> {
    let mut list = storage.list_opds_catalogs()?;
    list.retain(|c| c.id != catalog_id);
    storage.save_opds_catalogs(&list)?;
    let _ = keyring_vault::save_opds_password(catalog_id, None);
    Ok(())
}

pub(crate) fn find_catalog(storage: &StorageEngine, catalog_id: &str) -> YomiriResult<OpdsCatalog> {
    if catalog_id == crate::discovery::BRIN {
        return Ok(OpdsCatalog {
            id: catalog_id.into(),
            name: "Penerbit BRIN".into(),
            url: "https://penerbit.brin.go.id/press/catalog".into(),
            username: String::new(),
            allow_local_network: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        });
    }
    storage
        .list_opds_catalogs()?
        .into_iter()
        .find(|c| c.id == catalog_id)
        .ok_or_else(|| YomiriError::NotFound("Katalog tidak ditemukan.".to_string()))
}

pub async fn browse_opds_catalog_feed(
    storage: &StorageEngine,
    catalog_id: &str,
    feed_url: Option<String>,
) -> YomiriResult<OpdsFeed> {
    if catalog_id == crate::discovery::BRIN {
        return Err(YomiriError::ValidationError(
            "Gunakan daftar pilihan penerbit.".into(),
        ));
    }
    let cat = find_catalog(storage, catalog_id)?;
    let pw = keyring_vault::load_opds_password(&cat.id);
    let target = feed_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cat.url);
    let auth = OpdsAuth {
        catalog_root_url: &cat.url,
        username: &cat.username,
        password: pw.as_deref(),
        allow_local_network: cat.allow_local_network,
    };
    opds::fetch_opds_feed(target, &auth).await
}

pub async fn search_opds_catalog_feed(
    storage: &StorageEngine,
    catalog_id: &str,
    search_url: &str,
    query: &str,
) -> YomiriResult<OpdsFeed> {
    if catalog_id == crate::discovery::BRIN {
        return Err(YomiriError::ValidationError(
            "Gunakan daftar pilihan penerbit.".into(),
        ));
    }
    let cat = find_catalog(storage, catalog_id)?;
    let pw = keyring_vault::load_opds_password(&cat.id);
    let auth = OpdsAuth {
        catalog_root_url: &cat.url,
        username: &cat.username,
        password: pw.as_deref(),
        allow_local_network: cat.allow_local_network,
    };
    opds::search_opds_catalog(search_url, query, &auth).await
}

pub async fn download_and_import_opds_book(
    storage: &StorageEngine,
    offer: &crate::discovery::Offer,
    progress: impl Fn(u64, Option<u64>),
) -> YomiriResult<(Book, bool)> {
    let cat = find_catalog(storage, &offer.source)?;
    let pw = if cat.username.is_empty() {
        None
    } else {
        keyring_vault::load_opds_password(&cat.id)
    };
    let auth = OpdsAuth {
        catalog_root_url: &cat.url,
        username: &cat.username,
        password: pw.as_deref(),
        allow_local_network: cat.allow_local_network,
    };

    let safe_ext = &offer.ext;
    let title_hint = &offer.item.title;
    let acquisition_url = &offer.href;
    if cat.url != offer.root {
        return Err(YomiriError::ValidationError(
            "Katalog telah berubah.".into(),
        ));
    }
    let tmp_name = format!("opds-{}.{safe_ext}", Uuid::new_v4());
    let cache = storage
        .vault()
        .validate_child_path(&storage.vault().cache_dir())?;
    // Also clean partial downloads when the session grant is revoked mid-stream.
    let temp = crate::TempPickedFile {
        path: cache.join(tmp_name),
        delete_on_drop: true,
    };
    // Temporary download and permanent library copy briefly coexist.
    let budget = yomiri_storage::space::available(&cache)
        .map(|bytes| bytes.saturating_sub(yomiri_storage::space::RESERVE) / 2);
    let written =
        opds::download_opds_book_to_path(acquisition_url, &auth, &temp.path, budget, progress)
            .await?;
    if offer.bytes.is_some_and(|n| n != written)
        || (matches!(safe_ext.as_str(), "pdf" | "epub")
            && crate::session::sniff_book_extension(&temp.path) != Some(safe_ext.as_str()))
    {
        return Err(YomiriError::ValidationError(
            "Berkas tidak sesuai dengan edisi yang dipilih.".into(),
        ));
    }
    yomiri_storage::space::ensure(&cache, written)?;
    let (mut book, duplicate) = import_with_status(storage, &temp.path)?;
    if !duplicate
        && (book.title.starts_with("opds-") || offer.source == crate::discovery::BRIN)
        && !title_hint.trim().is_empty()
    {
        book.title = title_hint.trim().to_string();
        if offer.source == crate::discovery::BRIN {
            book.publisher = Some(cat.name.clone());
            book.author = offer.item.author.clone();
            book.language = Some("id".into());
            book.rights = Some("CC BY-NC-SA 4.0".into());
        }
        book.updated_at = Utc::now();
        storage.upsert_book(&book)?;
    }
    if !duplicate {
        let _ = storage.record_download(&book.id, &cat.name);
    }
    Ok((book, duplicate))
}

// ============================================================================
// KOReader Progress Sync (`kosync` v1)
// ============================================================================

pub fn get_koreader_config_view(storage: &StorageEngine) -> YomiriResult<KoreaderConfigView> {
    let config = storage.get_koreader_config()?;
    Ok(KoreaderConfigView {
        config,
        has_password: keyring_vault::has_kosync_auth_key(),
    })
}

pub fn save_koreader_config_entry(
    storage: &StorageEngine,
    mut config: KoreaderConfig,
    password: Option<String>,
) -> YomiriResult<KoreaderConfigView> {
    config.server_url = koreader::normalize_kosync_server(&config.server_url)?;
    config.username = config.username.trim().to_string();
    storage.save_koreader_config(&config)?;

    if let Some(pw) = password {
        if pw.is_empty() {
            keyring_vault::save_kosync_auth_key(None)?;
        } else {
            let auth_key = koreader::hash_kosync_password(&pw);
            keyring_vault::save_kosync_auth_key(Some(&auth_key))?;
        }
    }

    Ok(KoreaderConfigView {
        config,
        has_password: keyring_vault::has_kosync_auth_key(),
    })
}

pub async fn register_koreader_account_entry(
    storage: &StorageEngine,
    server_url: &str,
    username: &str,
    password: &str,
) -> YomiriResult<KoreaderConfigView> {
    if password.is_empty() {
        return Err(YomiriError::ValidationError(
            "Kata sandi wajib diisi.".to_string(),
        ));
    }
    let clean_server = koreader::normalize_kosync_server(server_url)?;
    let auth_key = koreader::hash_kosync_password(password);
    koreader::kosync_register(&clean_server, username, &auth_key).await?;

    let mut cfg = storage.get_koreader_config()?;
    cfg.enabled = true;
    cfg.server_url = clean_server;
    cfg.username = username.trim().to_string();
    storage.save_koreader_config(&cfg)?;
    keyring_vault::save_kosync_auth_key(Some(&auth_key))?;

    Ok(KoreaderConfigView {
        config: cfg,
        has_password: true,
    })
}

pub async fn test_koreader_connection_entry(storage: &StorageEngine) -> YomiriResult<()> {
    let cfg = storage.get_koreader_config()?;
    let auth_key = keyring_vault::load_kosync_auth_key().ok_or_else(|| {
        YomiriError::Unauthorized("Masukkan kata sandi KOReader terlebih dahulu.".to_string())
    })?;
    koreader::kosync_verify_auth(&cfg.server_url, &cfg.username, &auth_key).await
}

pub async fn sync_koreader_books(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: Option<&str>,
) -> YomiriResult<KoreaderSyncReport> {
    let mut cfg = storage.get_koreader_config()?;
    let auth_key = keyring_vault::load_kosync_auth_key().ok_or_else(|| {
        YomiriError::Unauthorized("Masukkan kata sandi KOReader terlebih dahulu.".to_string())
    })?;
    if cfg.username.trim().is_empty() {
        return Err(YomiriError::ValidationError(
            "Nama pengguna KOReader belum diisi.".to_string(),
        ));
    }

    let device_id = storage.get_or_create_device_id()?;
    let device_name = format!("Yomiri Desktop ({})", std::env::consts::OS);

    let books: Vec<Book> = match book_id {
        Some(bid) => storage.get_book(bid)?.into_iter().collect(),
        None => storage.list_books(false)?,
    };

    let mut report = KoreaderSyncReport::default();

    for mut book in books {
        // Lazily backfill partial_md5 for legacy books if missing
        let partial_md5 = match book.partial_md5.clone().filter(|s| s.len() == 32) {
            Some(h) => h,
            None => {
                if let Ok(path) = resolve_book_vault_path(storage, &book.id)
                    && let Ok(computed) = compute_partial_md5(&path)
                {
                    let _ = storage.update_book_partial_md5(&book.id, &computed);
                    book.partial_md5 = Some(computed.clone());
                    computed
                } else {
                    continue;
                }
            }
        };

        report.checked_books += 1;
        let local_prog = storage.get_reading_progress(&book.id)?;
        let remote_res =
            koreader::kosync_pull_progress(&cfg.server_url, &cfg.username, &auth_key, &partial_md5)
                .await;

        let remote_prog = match remote_res {
            Ok(p) => p,
            Err(err) => {
                report.errors.push(format!("{}: {err}", book.title));
                continue;
            }
        };

        match (local_prog, remote_prog) {
            (None, None) => {
                report.unchanged += 1;
            }
            (Some(local), None) => {
                // Push local progress if user has read past 0%
                if local.percentage > 0.0 || local.page > 1 || local.chapter_index > 0 {
                    let payload = koreader::KosyncProgress {
                        document: partial_md5,
                        percentage: koreader::yomiri_pct_to_kosync(local.percentage),
                        progress: koreader::format_kosync_progress_pointer(
                            book.layout,
                            local.chapter_index,
                            local.page,
                            local.xpath.as_deref(),
                        ),
                        device: device_name.clone(),
                        device_id: device_id.clone(),
                        timestamp: local.updated_at.timestamp(),
                    };
                    match koreader::kosync_push_progress(
                        &cfg.server_url,
                        &cfg.username,
                        &auth_key,
                        &payload,
                    )
                    .await
                    {
                        Ok(_) => report.pushed += 1,
                        Err(e) => report.errors.push(format!("{}: {e}", book.title)),
                    }
                } else {
                    report.unchanged += 1;
                }
            }
            (None, Some(remote)) => {
                // Pull remote progress onto an unread book!
                let pct = koreader::kosync_pct_to_yomiri(remote.percentage);
                let total_sections = pool
                    .get_or_open(storage, &book.id)
                    .map(|d| d.sections().len())
                    .unwrap_or(book.page_count.max(1) as usize);
                let (ch, page, xpath) = koreader::parse_kosync_progress_pointer(
                    book.layout,
                    &remote.progress,
                    pct,
                    total_sections,
                );
                let ts = DateTime::from_timestamp(remote.timestamp, 0).unwrap_or_else(Utc::now);
                let next = ReadingProgress {
                    cycle: None,
                    book_id: book.id.clone(),
                    user_id: book.user_id.clone(),
                    cfi: None,
                    xpath,
                    chapter_index: ch,
                    chapter_href: None,
                    chapter_title: None,
                    percentage: pct,
                    page,
                    snippet_text: Some(format!("Disinkronkan dari {}", remote.device)),
                    device_id: Some(remote.device_id),
                    updated_at: ts,
                    deleted_at: None,
                };
                storage.save_reading_progress(&next)?;
                report.pulled += 1;
            }
            (Some(mut local), Some(remote)) => {
                let local_ts = local.updated_at.timestamp();
                let remote_pct = koreader::kosync_pct_to_yomiri(remote.percentage);
                if (local.percentage - remote_pct).abs() < 0.05
                    && (local_ts - remote.timestamp).abs() <= 2
                {
                    report.unchanged += 1;
                } else if remote.timestamp > local_ts + 1 {
                    let total_sections = pool
                        .get_or_open(storage, &book.id)
                        .map(|d| d.sections().len())
                        .unwrap_or(book.page_count.max(1) as usize);
                    let (ch, page, xpath) = koreader::parse_kosync_progress_pointer(
                        book.layout,
                        &remote.progress,
                        remote_pct,
                        total_sections,
                    );
                    local.chapter_index = ch;
                    local.page = page;
                    local.xpath = xpath;
                    local.percentage = remote_pct;
                    local.updated_at =
                        DateTime::from_timestamp(remote.timestamp, 0).unwrap_or_else(Utc::now);
                    storage.save_reading_progress(&local)?;
                    report.pulled += 1;
                } else if local_ts > remote.timestamp + 1 {
                    let payload = koreader::KosyncProgress {
                        document: partial_md5,
                        percentage: koreader::yomiri_pct_to_kosync(local.percentage),
                        progress: koreader::format_kosync_progress_pointer(
                            book.layout,
                            local.chapter_index,
                            local.page,
                            local.xpath.as_deref(),
                        ),
                        device: device_name.clone(),
                        device_id: device_id.clone(),
                        timestamp: local_ts,
                    };
                    match koreader::kosync_push_progress(
                        &cfg.server_url,
                        &cfg.username,
                        &auth_key,
                        &payload,
                    )
                    .await
                    {
                        Ok(_) => report.pushed += 1,
                        Err(e) => report.errors.push(format!("{}: {e}", book.title)),
                    }
                } else {
                    report.unchanged += 1;
                }
            }
        }
    }

    let now = Utc::now();
    cfg.last_synced_at = Some(now);
    let _ = storage.save_koreader_config(&cfg);
    report.synced_at = Some(now);
    Ok(report)
}

// ============================================================================
// Obsidian / Markdown Folder & AnkiConnect Integrations
// ============================================================================

pub fn get_integrations_config_view(
    storage: &StorageEngine,
) -> YomiriResult<IntegrationsConfigView> {
    let config = storage.get_integrations_config()?;
    Ok(IntegrationsConfigView {
        config,
        has_anki_api_key: keyring_vault::has_anki_api_key(),
    })
}

pub fn save_integrations_config_entry(
    storage: &StorageEngine,
    config: IntegrationsConfig,
    anki_api_key: Option<String>,
) -> YomiriResult<IntegrationsConfigView> {
    storage.save_integrations_config(&config)?;
    if let Some(key) = anki_api_key {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            keyring_vault::save_anki_api_key(None)?;
        } else {
            keyring_vault::save_anki_api_key(Some(trimmed))?;
        }
    }
    Ok(IntegrationsConfigView {
        config,
        has_anki_api_key: keyring_vault::has_anki_api_key(),
    })
}

pub fn sync_obsidian_folder_now(
    storage: &StorageEngine,
    book_id: Option<&str>,
) -> YomiriResult<ObsidianExportReport> {
    let cfg = storage.get_integrations_config()?;
    let folder = cfg.obsidian_folder.trim();
    if folder.is_empty() {
        return Err(YomiriError::ValidationError(
            "Pilih folder catatan Markdown / Obsidian terlebih dahulu.".to_string(),
        ));
    }
    storage.export_notes_to_obsidian_folder(
        &PathBuf::from(folder),
        book_id,
        cfg.obsidian_include_frontmatter,
    )
}

/// Non-fatal helper invoked after `upsert_note` / `delete_note` when auto-sync is enabled.
pub fn maybe_auto_sync_obsidian_book(storage: &StorageEngine, book_id: &str) {
    if let Ok(cfg) = storage.get_integrations_config()
        && cfg.obsidian_enabled
        && cfg.obsidian_auto_sync
        && !cfg.obsidian_folder.trim().is_empty()
    {
        let _ = storage.export_notes_to_obsidian_folder(
            &PathBuf::from(cfg.obsidian_folder.trim()),
            Some(book_id),
            cfg.obsidian_include_frontmatter,
        );
    }
}

pub async fn test_anki_connection_entry(storage: &StorageEngine) -> YomiriResult<Vec<String>> {
    let cfg = storage.get_integrations_config()?;
    let key = keyring_vault::load_anki_api_key();
    anki::test_anki_connection(&cfg.anki_url, key.as_deref()).await
}

pub async fn export_notes_to_anki_entry(
    storage: &StorageEngine,
    book_id: Option<&str>,
    note_id: Option<&str>,
) -> YomiriResult<AnkiExportReport> {
    let cfg = storage.get_integrations_config()?;
    let key = keyring_vault::load_anki_api_key();
    let books = storage.list_books(false)?;
    let book_map: std::collections::HashMap<String, (String, String)> = books
        .into_iter()
        .map(|b| (b.id, (b.title, b.author)))
        .collect();

    let notes = storage.list_notes(&NoteFilter {
        book_id: book_id.map(str::to_string),
        ..Default::default()
    })?;
    let filtered: Vec<_> = notes
        .into_iter()
        .filter(|n| note_id.is_none_or(|id| n.id == id))
        .map(|n| {
            let (title, author) = book_map
                .get(&n.book_id)
                .cloned()
                .unwrap_or_else(|| ("Tanpa Judul".to_string(), String::new()));
            (n, title, author)
        })
        .collect();

    anki::send_notes_to_anki(
        &cfg.anki_url,
        key.as_deref(),
        &cfg.anki_deck_name,
        &filtered,
    )
    .await
}

pub async fn export_vocab_to_anki_entry(
    storage: &StorageEngine,
    book_id: Option<&str>,
) -> YomiriResult<AnkiExportReport> {
    let cfg = storage.get_integrations_config()?;
    let key = keyring_vault::load_anki_api_key();
    let rows = storage.list_vocab_words(&VocabQuery {
        book_id: book_id.map(str::to_string),
        ..Default::default()
    })?;
    let items: Vec<_> = rows.into_iter().map(|r| (r.vocab, r.book_title)).collect();
    anki::send_vocab_to_anki(
        &cfg.anki_url,
        key.as_deref(),
        &cfg.anki_vocab_deck_name,
        &items,
    )
    .await
}

// ============================================================================
// App Lock (Argon2id in OS Keyring) & GitHub Releases Update Checker
// ============================================================================

fn required_lock_hash(value: YomiriResult<Option<String>>) -> YomiriResult<String> {
    value?
        .filter(|hash| app_lock::valid_lock_hash(hash))
        .ok_or_else(|| YomiriError::Unauthorized("Kunci aplikasi tidak tersedia.".into()))
}

fn lock_status(
    config: AppLockConfig,
    load: impl FnOnce() -> YomiriResult<Option<String>>,
) -> YomiriResult<AppLockStatus> {
    if config.enabled {
        required_lock_hash(load())?;
    }
    Ok(AppLockStatus {
        has_secret: config.enabled,
        config,
    })
}

pub fn get_app_lock_status_entry(storage: &StorageEngine) -> YomiriResult<AppLockStatus> {
    lock_status(
        storage.get_app_lock_config()?,
        keyring_vault::load_app_lock_hash,
    )
}

pub fn configure_app_lock_entry(
    storage: &StorageEngine,
    mode: AppLockMode,
    new_secret: Option<String>,
    current_secret: Option<String>,
    lock_on_startup: bool,
    idle_timeout_minutes: u32,
) -> YomiriResult<AppLockStatus> {
    let existing_cfg = storage.get_app_lock_config()?;
    let existing_hash = if existing_cfg.enabled {
        Some(required_lock_hash(keyring_vault::load_app_lock_hash())?)
    } else {
        None
    };

    // Require verifying current PIN/password before changing an active lock
    if let Some(ref stored) = existing_hash {
        let provided = current_secret.as_deref().unwrap_or("");
        if !app_lock::verify_app_lock_secret(provided, stored) {
            return Err(YomiriError::Unauthorized(
                "Kode kunci saat ini tidak cocok.".to_string(),
            ));
        }
    }

    if let Some(secret) = new_secret.as_deref().filter(|s| !s.trim().is_empty()) {
        let hash = app_lock::hash_app_lock_secret(mode, secret)?;
        keyring_vault::save_app_lock_hash(Some(&hash))?;
    } else if existing_hash.is_none() {
        return Err(YomiriError::ValidationError(
            "Buat PIN atau kata sandi baru untuk mengaktifkan kunci aplikasi.".to_string(),
        ));
    }

    let next = AppLockConfig {
        enabled: true,
        mode,
        lock_on_startup,
        idle_timeout_minutes,
    };
    if let Err(error) = storage.save_app_lock_config(&next) {
        keyring_vault::save_app_lock_hash(existing_hash.as_deref())?;
        return Err(error);
    }
    Ok(AppLockStatus {
        config: next,
        has_secret: true,
    })
}

pub fn verify_app_lock_entry(secret: &str) -> YomiriResult<bool> {
    let hash = required_lock_hash(keyring_vault::load_app_lock_hash())?;
    Ok(app_lock::verify_app_lock_secret(secret, &hash))
}

pub fn disable_app_lock_entry(
    storage: &StorageEngine,
    current_secret: &str,
) -> YomiriResult<AppLockStatus> {
    let hash = required_lock_hash(keyring_vault::load_app_lock_hash())?;
    if !app_lock::verify_app_lock_secret(current_secret, &hash) {
        return Err(YomiriError::Unauthorized(
            "Kode kunci yang dimasukkan salah.".to_string(),
        ));
    }
    let cfg = AppLockConfig {
        enabled: false,
        ..storage.get_app_lock_config()?
    };
    keyring_vault::save_app_lock_hash(None)?;
    if let Err(error) = storage.save_app_lock_config(&cfg) {
        keyring_vault::save_app_lock_hash(Some(&hash))?;
        return Err(error);
    }
    Ok(AppLockStatus {
        config: cfg,
        has_secret: false,
    })
}

pub async fn check_updates_entry(
    storage: &StorageEngine,
    include_prerelease_override: Option<bool>,
) -> YomiriResult<UpdateCheckResult> {
    let settings = storage.get_settings()?;
    let include_pre = include_prerelease_override
        .unwrap_or_else(|| settings.update_channel.eq_ignore_ascii_case("prerelease"));
    updater::check_github_updates(env!("CARGO_PKG_VERSION"), include_pre)
        .await
        .map_err(YomiriError::ServiceError)
}

#[cfg(test)]
mod lock_status_tests {
    use super::*;

    #[test]
    fn incomplete_configuration_does_not_mean_disabled() {
        assert!(serde_json::from_str::<AppLockConfig>("{}").is_err());
    }

    #[test]
    fn disabled_does_not_require_the_platform_store() {
        let status = lock_status(AppLockConfig::default(), || {
            panic!("unexpected credential read")
        })
        .unwrap();
        assert!(!status.config.enabled && !status.has_secret);
    }

    #[test]
    fn enabled_requires_a_readable_hash_even_for_manual_locking() {
        let config = || AppLockConfig {
            enabled: true,
            lock_on_startup: false,
            ..Default::default()
        };
        assert!(lock_status(config(), || Ok(None)).is_err());
        assert!(lock_status(config(), || Ok(Some("invalid".into()))).is_err());
        assert!(
            lock_status(config(), || Err(YomiriError::Unauthorized(
                "offline".into()
            )))
            .is_err()
        );
        let hash = app_lock::hash_app_lock_secret(AppLockMode::Pin, "1234").unwrap();
        assert!(lock_status(config(), || Ok(Some(hash))).unwrap().has_secret);
    }
}
