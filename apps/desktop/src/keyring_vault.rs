//! Credential vault (`yomiri.vault`) isolating JWT tokens, WebDAV passwords,
//! S3/B2 secret keys, SMTP app passwords, App Lock hashes, KOReader keys, and OPDS passwords
//! strictly outside SQLite.
//!
//! - Desktop (Windows / macOS / Linux): native OS Keyring via `keyring` crate.
//! - Android: app-private sandboxed file (`<app_local_data_dir>/.private_secrets.json`, `0o600`,
//!   stored outside `vault/` so it is never synced, snapshotted, or backed up).

use chrono::Utc;
#[cfg(not(target_os = "android"))]
use yomiri_models::YomiriError;
use yomiri_models::{AuthTokens, AuthUser, YomiriResult, SyncSecrets};

#[cfg(not(target_os = "android"))]
use keyring::Entry;

#[cfg(not(target_os = "android"))]
const KEYRING_SERVICE: &str = "yomiri.vault";

const KEY_ACCESS_TOKEN: &str = "auth_access_token";
const KEY_REFRESH_TOKEN: &str = "auth_refresh_token";
const KEY_EXPIRES_AT: &str = "auth_expires_at";
const KEY_AUTH_USER: &str = "auth_user_json";
const KEY_WEBDAV_PASSWORD: &str = "webdav_password";
const KEY_S3_SECRET_KEY: &str = "s3_secret_key";
const KEY_SMTP_APP_PASSWORD: &str = "smtp_app_password";
const KEY_APP_LOCK_HASH: &str = "app_lock_secret_hash";
const KEY_KOSYNC_AUTH_KEY: &str = "kosync_auth_key";
const KEY_ANKI_API_KEY: &str = "anki_connect_api_key";

#[derive(Debug, Clone)]
pub struct StoredAuthSession {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_unix: i64,
    pub user: AuthUser,
}

#[cfg(target_os = "android")]
mod mobile_store {
    use std::{
        collections::BTreeMap,
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        sync::{Mutex, OnceLock},
    };

    use yomiri_models::{YomiriError, YomiriResult};

    static SECRETS_FILE: OnceLock<PathBuf> = OnceLock::new();
    static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    fn lock() -> &'static Mutex<()> {
        STORE_LOCK.get_or_init(|| Mutex::new(()))
    }

    pub fn init(app_data_dir: &Path) {
        let _ = fs::create_dir_all(app_data_dir);
        let _ = SECRETS_FILE.set(app_data_dir.join(".private_secrets.json"));
    }

    fn path() -> Option<&'static PathBuf> {
        SECRETS_FILE.get()
    }

    fn read_map(p: &Path) -> BTreeMap<String, String> {
        fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str::<BTreeMap<String, String>>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn get(account: &str) -> Option<String> {
        let _guard = lock().lock().ok()?;
        let p = path()?;
        read_map(p).remove(account).filter(|s| !s.is_empty())
    }

    pub fn set(account: &str, value: Option<&str>) -> YomiriResult<()> {
        let _guard = lock().lock().map_err(|_| {
            YomiriError::IoError("Kunci penyimpanan kredensial terganggu".to_string())
        })?;
        let p = path().ok_or_else(|| {
            YomiriError::Unauthorized("Penyimpanan kredensial belum siap".to_string())
        })?;
        let mut map = read_map(p);
        match value.map(str::trim).filter(|s| !s.is_empty()) {
            Some(secret) => {
                map.insert(account.to_string(), secret.to_string());
            }
            None => {
                map.remove(account);
            }
        }
        let json = serde_json::to_vec(&map)?;
        let tmp = p.with_extension("json.tmp");
        fs::write(&tmp, json)
            .map_err(|e| YomiriError::IoError(format!("Gagal menyimpan kredensial lokal: {e}")))?;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        fs::rename(&tmp, p).map_err(|e| {
            YomiriError::IoError(format!("Gagal memperbarui kredensial lokal: {e}"))
        })?;
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o600));
        Ok(())
    }
}

/// Initializes the app-private sandboxed credential file on Android (no-op on desktop).
pub fn init_mobile_secrets_dir(app_data_dir: &std::path::Path) {
    #[cfg(target_os = "android")]
    mobile_store::init(app_data_dir);
    #[cfg(not(target_os = "android"))]
    let _ = app_data_dir;
}

#[cfg(not(target_os = "android"))]
fn entry_for(account: &str) -> YomiriResult<Entry> {
    Entry::new(KEYRING_SERVICE, account)
        .map_err(|e| YomiriError::Unauthorized(format!("Gagal mengakses OS Keyring: {e}")))
}

fn get_optional(account: &str) -> Option<String> {
    #[cfg(target_os = "android")]
    {
        mobile_store::get(account)
    }
    #[cfg(not(target_os = "android"))]
    {
        let entry = entry_for(account).ok()?;
        match entry.get_password() {
            Ok(val) if !val.is_empty() => Some(val),
            _ => None,
        }
    }
}

fn set_optional(account: &str, value: Option<&str>) -> YomiriResult<()> {
    #[cfg(target_os = "android")]
    {
        mobile_store::set(account, value)
    }
    #[cfg(not(target_os = "android"))]
    {
        let entry = entry_for(account)?;
        match value.map(str::trim).filter(|s| !s.is_empty()) {
            Some(secret) => entry.set_password(secret).map_err(|e| {
                YomiriError::IoError(format!("Gagal menyimpan rahasia ke keyring: {e}"))
            }),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(YomiriError::IoError(format!(
                    "Gagal menghapus entri keyring: {e}"
                ))),
            },
        }
    }
}

pub fn save_auth_tokens(tokens: &AuthTokens) -> YomiriResult<()> {
    let expires_at = Utc::now().timestamp() + tokens.expires_in_seconds;
    let user_json = serde_json::to_string(&tokens.user)?;
    set_optional(KEY_ACCESS_TOKEN, Some(&tokens.access_token))?;
    set_optional(KEY_REFRESH_TOKEN, Some(&tokens.refresh_token))?;
    set_optional(KEY_EXPIRES_AT, Some(&expires_at.to_string()))?;
    set_optional(KEY_AUTH_USER, Some(&user_json))?;
    Ok(())
}

pub fn update_cached_user(user: &AuthUser) -> YomiriResult<()> {
    let user_json = serde_json::to_string(user)?;
    set_optional(KEY_AUTH_USER, Some(&user_json))
}

#[must_use]
pub fn load_auth_session() -> Option<StoredAuthSession> {
    let access_token = get_optional(KEY_ACCESS_TOKEN)?;
    let refresh_token = get_optional(KEY_REFRESH_TOKEN)?;
    let expires_at_unix = get_optional(KEY_EXPIRES_AT)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let user_json = get_optional(KEY_AUTH_USER)?;
    let user: AuthUser = serde_json::from_str(&user_json).ok()?;
    Some(StoredAuthSession {
        access_token,
        refresh_token,
        expires_at_unix,
        user,
    })
}

pub fn clear_auth_tokens() {
    let _ = set_optional(KEY_ACCESS_TOKEN, None);
    let _ = set_optional(KEY_REFRESH_TOKEN, None);
    let _ = set_optional(KEY_EXPIRES_AT, None);
    let _ = set_optional(KEY_AUTH_USER, None);
}

#[must_use]
pub fn load_sync_secrets() -> SyncSecrets {
    SyncSecrets {
        access_token: get_optional(KEY_ACCESS_TOKEN),
        refresh_token: get_optional(KEY_REFRESH_TOKEN),
        webdav_password: get_optional(KEY_WEBDAV_PASSWORD),
        s3_secret_key: get_optional(KEY_S3_SECRET_KEY),
        smtp_app_password: get_optional(KEY_SMTP_APP_PASSWORD),
    }
}

pub fn save_webdav_password(password: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_WEBDAV_PASSWORD, password)
}

pub fn save_s3_secret_key(secret_key: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_S3_SECRET_KEY, secret_key)
}

pub fn save_smtp_app_password(password: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_SMTP_APP_PASSWORD, password)
}

#[must_use]
pub fn has_webdav_password() -> bool {
    get_optional(KEY_WEBDAV_PASSWORD).is_some()
}

#[must_use]
pub fn has_s3_secret_key() -> bool {
    get_optional(KEY_S3_SECRET_KEY).is_some()
}

#[must_use]
pub fn has_smtp_app_password() -> bool {
    get_optional(KEY_SMTP_APP_PASSWORD).is_some()
}

pub fn save_app_lock_hash(hash: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_APP_LOCK_HASH, hash)
}

#[must_use]
pub fn load_app_lock_hash() -> Option<String> {
    get_optional(KEY_APP_LOCK_HASH)
}

#[must_use]
pub fn has_app_lock_hash() -> bool {
    get_optional(KEY_APP_LOCK_HASH).is_some()
}

pub fn save_kosync_auth_key(auth_key: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_KOSYNC_AUTH_KEY, auth_key)
}

#[must_use]
pub fn load_kosync_auth_key() -> Option<String> {
    get_optional(KEY_KOSYNC_AUTH_KEY)
}

#[must_use]
pub fn has_kosync_auth_key() -> bool {
    get_optional(KEY_KOSYNC_AUTH_KEY).is_some()
}

pub fn save_anki_api_key(api_key: Option<&str>) -> YomiriResult<()> {
    set_optional(KEY_ANKI_API_KEY, api_key)
}

#[must_use]
pub fn load_anki_api_key() -> Option<String> {
    get_optional(KEY_ANKI_API_KEY)
}

#[must_use]
pub fn has_anki_api_key() -> bool {
    get_optional(KEY_ANKI_API_KEY).is_some()
}

fn opds_account_key(catalog_id: &str) -> String {
    format!("opds_password:{catalog_id}")
}

pub fn save_opds_password(catalog_id: &str, password: Option<&str>) -> YomiriResult<()> {
    set_optional(&opds_account_key(catalog_id), password)
}

#[must_use]
pub fn load_opds_password(catalog_id: &str) -> Option<String> {
    get_optional(&opds_account_key(catalog_id))
}

#[must_use]
pub fn has_opds_password(catalog_id: &str) -> bool {
    get_optional(&opds_account_key(catalog_id)).is_some()
}
