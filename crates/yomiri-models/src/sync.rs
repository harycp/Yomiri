use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    Book, BookStyleOverride, Bookmark, Collection, CollectionBookLink, Note, PluginRecord,
    ReadingProgress, ReadingSession, Shelf, ShelfBookLink, TextRule, UserSettings, VocabWord,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConflictStrategy {
    #[default]
    LastWriteWins,
    PreferLocal,
    PreferCloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncProviderKind {
    #[default]
    None,
    YomiriCloud,
    WebDav,
    // Keep the existing serialized provider ID for saved settings and IPC.
    #[serde(rename = "s3_r2")]
    S3Compatible,
    LocalFolder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncCursor {
    pub table_name: String,
    pub last_pulled_at: Option<DateTime<Utc>>,
    pub last_pushed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncReport {
    pub pushed_records: usize,
    pub pulled_records: usize,
    pub conflicts_resolved: usize,
    #[serde(default)]
    pub uploaded_files: usize,
    #[serde(default)]
    pub downloaded_files: usize,
    pub synced_at: Option<DateTime<Utc>>,
    pub status_message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDevice {
    pub id: String,
    pub user_id: String,
    pub device_name: String,
    pub platform: String,
    pub app_version: String,
    pub last_seen_at: DateTime<Utc>,
    #[serde(default)]
    pub is_current: bool,
}

/// Non-secret sync configuration persisted in local `kv_settings`.
/// Sensitive secrets (passwords, S3 secret key, SMTP app password, JWT tokens)
/// are stored exclusively in OS Keyring via `yomiri.vault`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    pub provider: SyncProviderKind,
    #[serde(default = "default_gateway_url")]
    pub gateway_url: String,
    #[serde(default)]
    pub conflict_strategy: ConflictStrategy,
    #[serde(default = "default_true")]
    pub auto_sync_on_startup: bool,
    #[serde(default = "default_true")]
    pub auto_sync_on_book_close: bool,
    #[serde(default)]
    pub auto_sync_interval_minutes: u32,
    #[serde(default = "default_true")]
    pub auto_upload_books: bool,
    #[serde(default)]
    pub auto_download_books: bool,
    #[serde(default = "default_true")]
    pub auto_upload_covers: bool,
    // WebDAV
    #[serde(default)]
    pub webdav_url: String,
    #[serde(default)]
    pub webdav_username: String,
    #[serde(default = "default_webdav_root")]
    pub webdav_root_path: String,
    // S3 / Backblaze B2 / MinIO
    #[serde(default)]
    pub s3_endpoint: String,
    #[serde(default = "default_s3_region")]
    pub s3_region: String,
    #[serde(default)]
    pub s3_bucket: String,
    #[serde(default)]
    pub s3_access_key_id: String,
    #[serde(default = "default_s3_prefix")]
    pub s3_prefix: String,
    #[serde(default = "default_true")]
    pub s3_force_path_style: bool,
    // Local Folder / Mounted Cloud Drive
    #[serde(default)]
    pub local_folder_path: String,
    // Personal SMTP Sender address (non-secret; password lives in OS Keyring)
    #[serde(default)]
    pub smtp_email: String,
    // Runtime status flags
    #[serde(default)]
    pub needs_reauth: bool,
    #[serde(default)]
    pub last_sync_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_sync_status: String,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            provider: SyncProviderKind::None,
            gateway_url: default_gateway_url(),
            conflict_strategy: ConflictStrategy::LastWriteWins,
            auto_sync_on_startup: true,
            auto_sync_on_book_close: true,
            auto_sync_interval_minutes: 0,
            auto_upload_books: true,
            auto_download_books: false,
            auto_upload_covers: true,
            webdav_url: String::new(),
            webdav_username: String::new(),
            webdav_root_path: default_webdav_root(),
            s3_endpoint: String::new(),
            s3_region: default_s3_region(),
            s3_bucket: String::new(),
            s3_access_key_id: String::new(),
            s3_prefix: default_s3_prefix(),
            s3_force_path_style: true,
            local_folder_path: String::new(),
            smtp_email: String::new(),
            needs_reauth: false,
            last_sync_at: None,
            last_sync_status: String::new(),
            last_error: None,
        }
    }
}

fn default_gateway_url() -> String {
    "http://127.0.0.1:8787".to_string()
}

fn default_webdav_root() -> String {
    "/yomiri-sync".to_string()
}

fn default_s3_region() -> String {
    "auto".to_string()
}

fn default_s3_prefix() -> String {
    "yomiri-sync".to_string()
}

const fn default_true() -> bool {
    true
}

/// Safe UI-facing snapshot of sync configuration without ever leaking secrets.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncConfigView {
    pub config: SyncConfig,
    pub device_id: String,
    pub has_webdav_password: bool,
    pub has_s3_secret_key: bool,
    pub has_smtp_password: bool,
}

/// Ephemeral secrets resolved from OS Keyring only; never persisted to SQLite.
#[derive(Debug, Clone, Default)]
pub struct SyncSecrets {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub webdav_password: Option<String>,
    pub s3_secret_key: Option<String>,
    pub smtp_app_password: Option<String>,
}

/// Full row-level delta bundle exchanged between SQLite, `yomiri-server`, and BYO drivers.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncDeltaBundle {
    pub device_id: String,
    #[serde(default = "Utc::now")]
    pub generated_at: DateTime<Utc>,
    #[serde(default)]
    pub books: Vec<Book>,
    #[serde(default)]
    pub shelves: Vec<Shelf>,
    #[serde(default)]
    pub shelf_books: Vec<ShelfBookLink>,
    #[serde(default)]
    pub collections: Vec<Collection>,
    #[serde(default)]
    pub collection_books: Vec<CollectionBookLink>,
    #[serde(default)]
    pub reading_progress: Vec<ReadingProgress>,
    #[serde(default)]
    pub notes: Vec<Note>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    #[serde(default)]
    pub vocab_words: Vec<VocabWord>,
    #[serde(default)]
    pub reading_sessions: Vec<ReadingSession>,
    #[serde(default)]
    pub user_settings: Option<UserSettings>,
    #[serde(default)]
    pub book_style_overrides: Vec<BookStyleOverride>,
    #[serde(default)]
    pub text_rules: Vec<TextRule>,
    #[serde(default)]
    pub plugins: Vec<PluginRecord>,
}

impl SyncDeltaBundle {
    #[must_use]
    pub fn record_count(&self) -> usize {
        self.books.len()
            + self.shelves.len()
            + self.shelf_books.len()
            + self.collections.len()
            + self.collection_books.len()
            + self.reading_progress.len()
            + self.notes.len()
            + self.bookmarks.len()
            + self.vocab_words.len()
            + self.reading_sessions.len()
            + usize::from(self.user_settings.is_some())
            + self.book_style_overrides.len()
            + self.text_rules.len()
            + self.plugins.len()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPushRequest {
    pub device_id: String,
    pub bundle: SyncDeltaBundle,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncPushResponse {
    pub server_time: DateTime<Utc>,
    pub accepted_records: usize,
    pub skipped_conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPullRequest {
    pub since: Option<DateTime<Utc>>,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPullResponse {
    pub server_time: DateTime<Utc>,
    pub bundle: SyncDeltaBundle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub provider: SyncProviderKind,
    pub latency_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MetadataSearchQuery {
    #[serde(default)]
    pub isbn: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub limit: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataCandidate {
    pub source: String,
    pub title: String,
    pub author: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published_at: Option<String>,
    pub isbn: Option<String>,
    pub language: Option<String>,
    pub subject: Option<String>,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SendToKindleMode {
    #[default]
    Gateway,
    PersonalSmtp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendToKindlePayload {
    pub book_id: String,
    pub recipient_email: String,
    #[serde(default)]
    pub mode: SendToKindleMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendToKindleResult {
    pub ok: bool,
    pub recipient_email: String,
    pub message: String,
}
