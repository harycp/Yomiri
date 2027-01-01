//! Phase 5 ecosystem domain models: Local Dictionaries, Vocabulary queries,
//! OPDS Catalogs, KOReader Sync, Obsidian/Anki integrations, App Lock, and Update Checker.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::VocabWord;

// ============================================================================
// Local Dictionaries & Vocabulary
// ============================================================================

/// Registered local offline dictionary stored under `vault/dicts/<dir_name>/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDictionary {
    pub id: String,
    pub name: String,
    /// `"mdx"` | `"stardict"`.
    pub format: String,
    /// Subdirectory name inside `vault/dicts/`.
    pub dir_name: String,
    /// Entry filename inside `dir_name` (`.mdx` or `.ifo`).
    pub entry_file: String,
    /// Companion files (`.mdd`, `.css`, `.idx`, `.dict`, `.dict.dz`, `.syn`).
    #[serde(default)]
    pub companion_files: Vec<String>,
    pub entry_count: i64,
    pub enabled: bool,
    pub priority: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Single sanitized definition returned by one local dictionary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub dictionary_id: String,
    pub dictionary_name: String,
    pub headword: String,
    /// Strictly sanitized HTML ready for scoped rendering inside `.hr-dict-scope`.
    pub html: String,
    /// Clean plain-text excerpt for saving into `vocab_words.definition`.
    pub plain_text: String,
    /// Optional scoped stylesheet (from companion `.css` files).
    #[serde(default)]
    pub scoped_css: Vec<String>,
}

/// Aggregated result across all enabled local dictionaries for a queried word.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictionaryLookupResult {
    pub query: String,
    pub entries: Vec<DictionaryEntry>,
    pub suggestions: Vec<String>,
}

/// Vocabulary entry enriched with its source book title & author for the Vocabulary Notebook.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VocabWordWithBook {
    #[serde(flatten)]
    pub vocab: VocabWord,
    pub book_title: String,
    pub book_author: String,
}

/// Query filter for listing / searching saved vocabulary words.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VocabQuery {
    pub book_id: Option<String>,
    pub search: Option<String>,
    pub limit: Option<usize>,
}

// ============================================================================
// OPDS Catalog Client (OPDS 1.2 Atom XML & OPDS 2.0 JSON)
// ============================================================================

/// Non-secret OPDS catalog configuration persisted in SQLite (`kv_settings`).
/// Any password is stored exclusively in OS Keyring (`"yomiri.vault"` under `opds_password:<id>`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpdsCatalog {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub allow_local_network: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// UI-safe projection of an OPDS catalog indicating whether a password exists in OS Keyring.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpdsCatalogView {
    #[serde(flatten)]
    pub catalog: OpdsCatalog,
    pub has_password: bool,
}

/// Recent successful catalog imports. No request URLs, credentials or paths.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogDownload {
    pub book_id: String,
    pub title: String,
    pub source: String,
    pub downloaded_at: String,
}

/// Normalized link inside an OPDS feed or entry.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpdsLink {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub access: String,
    pub bytes: Option<u64>,
    pub href: String,
    pub rel: String,
    pub mime_type: String,
    pub title: Option<String>,
    /// Inferred ebook format extension (e.g. `"epub"`, `"pdf"`, `"cbz"`) for acquisition links.
    pub format_ext: Option<String>,
}

/// Normalized OPDS entry (either a sub-catalog navigation item or a downloadable publication).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogDetails {
    pub translator: Option<String>,
    pub rights: Option<String>,
    pub identifier: Option<String>,
    pub group: String,
    pub key: String,
    pub token: String,
    pub page: Option<String>,
    pub local: Vec<String>,
    pub possible: Vec<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpdsEntry {
    #[serde(default)]
    pub discovery: CatalogDetails,
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub summary: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub cover_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub is_navigation: bool,
    pub navigation_href: Option<String>,
    pub acquisitions: Vec<OpdsLink>,
}

/// Parsed OPDS 1.2 or 2.0 catalog feed page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpdsFeed {
    pub title: String,
    pub url: String,
    pub search_url: Option<String>,
    pub next_url: Option<String>,
    pub prev_url: Option<String>,
    pub entries: Vec<OpdsEntry>,
}

// ============================================================================
// KOReader Progress Sync (`kosync` v1)
// ============================================================================

/// Non-secret KOReader sync configuration persisted locally in `kv_settings`.
/// Auth key (`md5(password)`) lives exclusively in OS Keyring (`"yomiri.vault"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KoreaderConfig {
    pub enabled: bool,
    pub server_url: String,
    pub username: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub last_synced_at: Option<DateTime<Utc>>,
}

impl Default for KoreaderConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            server_url: "https://sync.koreader.rocks".to_string(),
            username: String::new(),
            auto_sync: false,
            last_synced_at: None,
        }
    }
}

/// UI-safe KOReader config view exposing only whether an auth key is stored in OS Keyring.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KoreaderConfigView {
    #[serde(flatten)]
    pub config: KoreaderConfig,
    pub has_password: bool,
}

/// Summary report returned after syncing one or all books with a KOReader sync server.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KoreaderSyncReport {
    pub checked_books: usize,
    pub pushed: usize,
    pub pulled: usize,
    pub unchanged: usize,
    pub errors: Vec<String>,
    pub synced_at: Option<DateTime<Utc>>,
}

// ============================================================================
// Local Integrations (Obsidian / Markdown Folder & AnkiConnect)
// ============================================================================

/// Machine-local integration config persisted in `kv_settings` (`integrations_config`).
/// Optional AnkiConnect API key lives strictly in OS Keyring (`"yomiri.vault"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationsConfig {
    #[serde(default)]
    pub obsidian_enabled: bool,
    #[serde(default)]
    pub obsidian_folder: String,
    #[serde(default)]
    pub obsidian_auto_sync: bool,
    #[serde(default = "default_true")]
    pub obsidian_include_frontmatter: bool,
    #[serde(default)]
    pub anki_enabled: bool,
    #[serde(default = "default_anki_url")]
    pub anki_url: String,
    #[serde(default = "default_anki_deck")]
    pub anki_deck_name: String,
    #[serde(default = "default_anki_vocab_deck")]
    pub anki_vocab_deck_name: String,
}

const fn default_true() -> bool {
    true
}

fn default_anki_url() -> String {
    "http://127.0.0.1:8765".to_string()
}

fn default_anki_deck() -> String {
    "Yomiri Catatan".to_string()
}

fn default_anki_vocab_deck() -> String {
    "Yomiri Kosakata".to_string()
}

impl Default for IntegrationsConfig {
    fn default() -> Self {
        Self {
            obsidian_enabled: false,
            obsidian_folder: String::new(),
            obsidian_auto_sync: false,
            obsidian_include_frontmatter: true,
            anki_enabled: false,
            anki_url: default_anki_url(),
            anki_deck_name: default_anki_deck(),
            anki_vocab_deck_name: default_anki_vocab_deck(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationsConfigView {
    #[serde(flatten)]
    pub config: IntegrationsConfig,
    pub has_anki_api_key: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObsidianExportReport {
    pub files_written: usize,
    pub notes_exported: usize,
    pub folder: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnkiExportReport {
    pub added: usize,
    pub skipped_duplicates: usize,
    pub failed: usize,
    pub deck_name: String,
}

// ============================================================================
// App Lock (Local PIN / Password, Argon2id Hash in OS Keyring)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppLockMode {
    #[default]
    Pin,
    Password,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppLockConfig {
    // An absent settings row uses Default. A partial row must not silently disable locking.
    pub enabled: bool,
    #[serde(default)]
    pub mode: AppLockMode,
    #[serde(default = "default_true")]
    pub lock_on_startup: bool,
    /// `0` = disabled; otherwise minutes of inactivity before auto-locking.
    #[serde(default)]
    pub idle_timeout_minutes: u32,
}

impl Default for AppLockConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: AppLockMode::Pin,
            lock_on_startup: true,
            idle_timeout_minutes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppLockStatus {
    #[serde(flatten)]
    pub config: AppLockConfig,
    pub has_secret: bool,
}

// ============================================================================
// GitHub Releases Update Checker
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    #[serde(default)]
    pub downloads: Vec<String>,
    #[serde(default)]
    pub download_sizes: std::collections::BTreeMap<String, u64>,
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub published_at: Option<String>,
    pub is_prerelease: bool,
}

// ============================================================================
// Native OS Read Aloud Voices (Windows WinRT OneCore / System Speech)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemVoiceInfo {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub gender: String,
    pub is_default: bool,
}
