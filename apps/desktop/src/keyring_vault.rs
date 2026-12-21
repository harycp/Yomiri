//! OS Keyring vault (`haread.vault`) isolating JWT tokens, WebDAV passwords,
//! S3/R2 secret keys, and SMTP app passwords strictly outside SQLite.

use chrono::Utc;
use haread_models::{AuthTokens, AuthUser, HareadError, HareadResult, SyncSecrets};
use keyring::Entry;

const KEYRING_SERVICE: &str = "haread.vault";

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

fn entry_for(account: &str) -> HareadResult<Entry> {
    Entry::new(KEYRING_SERVICE, account)
        .map_err(|e| HareadError::Unauthorized(format!("Gagal mengakses OS Keyring: {e}")))
}

fn get_optional(account: &str) -> Option<String> {
    let entry = entry_for(account).ok()?;
    match entry.get_password() {
        Ok(val) if !val.is_empty() => Some(val),
        _ => None,
    }
}

fn set_optional(account: &str, value: Option<&str>) -> HareadResult<()> {
    let entry = entry_for(account)?;
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(secret) => entry
            .set_password(secret)
            .map_err(|e| HareadError::IoError(format!("Gagal menyimpan rahasia ke keyring: {e}"))),
        None => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(HareadError::IoError(format!(
                "Gagal menghapus entri keyring: {e}"
            ))),
        },
    }
}

pub fn save_auth_tokens(tokens: &AuthTokens) -> HareadResult<()> {
    let expires_at = Utc::now().timestamp() + tokens.expires_in_seconds;
    let user_json = serde_json::to_string(&tokens.user)?;
    set_optional(KEY_ACCESS_TOKEN, Some(&tokens.access_token))?;
    set_optional(KEY_REFRESH_TOKEN, Some(&tokens.refresh_token))?;
    set_optional(KEY_EXPIRES_AT, Some(&expires_at.to_string()))?;
    set_optional(KEY_AUTH_USER, Some(&user_json))?;
    Ok(())
}

pub fn update_cached_user(user: &AuthUser) -> HareadResult<()> {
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

pub fn save_webdav_password(password: Option<&str>) -> HareadResult<()> {
    set_optional(KEY_WEBDAV_PASSWORD, password)
}

pub fn save_s3_secret_key(secret_key: Option<&str>) -> HareadResult<()> {
    set_optional(KEY_S3_SECRET_KEY, secret_key)
}

pub fn save_smtp_app_password(password: Option<&str>) -> HareadResult<()> {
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

pub fn save_app_lock_hash(hash: Option<&str>) -> HareadResult<()> {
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

pub fn save_kosync_auth_key(auth_key: Option<&str>) -> HareadResult<()> {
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

pub fn save_anki_api_key(api_key: Option<&str>) -> HareadResult<()> {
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

pub fn save_opds_password(catalog_id: &str, password: Option<&str>) -> HareadResult<()> {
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
