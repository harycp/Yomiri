use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    ObsidianDark,
    PaperLight,
    WarmSepia,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReaderViewMode {
    #[default]
    Single,
    Double,
    Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WritingDirection {
    #[default]
    Ltr,
    Rtl,
    VerticalRl,
}

/// Custom syntax-coloring word group for `TextColorConfig`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextColorWordGroup {
    pub id: String,
    pub label: String,
    pub words: Vec<String>,
    pub color_hex: String,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 6-category Unicode/delimiter text coloring + custom word groups.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextColorConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub quoted: bool,
    #[serde(default)]
    pub bracketed: bool,
    #[serde(default)]
    pub punctuation: bool,
    #[serde(default)]
    pub symbol: bool,
    #[serde(default)]
    pub number: bool,
    #[serde(default)]
    pub latin: bool,
    #[serde(default)]
    pub word_groups: Vec<TextColorWordGroup>,
}

const fn default_true() -> bool {
    true
}

const fn default_brightness() -> f32 {
    1.0
}

const fn default_page_gap() -> f32 {
    56.0
}

const fn default_ruler_opacity() -> f32 {
    0.45
}

const fn default_rsvp_wpm() -> u32 {
    320
}

const fn default_auto_scroll_speed() -> f32 {
    42.0
}

const fn default_daily_goal_minutes() -> u32 {
    30
}

const fn default_sound_volume() -> f32 {
    0.55
}

fn default_page_turn_mode() -> String {
    "curl".to_string()
}

fn default_ruler_mode() -> String {
    "stepped".to_string()
}

fn default_zh_convert() -> String {
    "none".to_string()
}

fn default_select_action() -> String {
    "popover".to_string()
}

fn default_web_search_url() -> String {
    "https://www.google.com/search?q={query}".to_string()
}

fn default_update_channel() -> String {
    "stable".to_string()
}

fn default_update_repo() -> String {
    "harycp/yomiri".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReaderTypography {
    /// Optional reader interaction settings and named profiles. Older settings omit these.
    #[serde(default)]
    pub reader_options: serde_json::Map<String, serde_json::Value>,
    pub font_family: String,
    #[serde(default)]
    pub sub_font_family: String,
    pub font_size_px: f32,
    pub line_height: f32,
    pub letter_spacing_px: f32,
    pub paragraph_spacing_px: f32,
    pub margin_horizontal_px: f32,
    pub margin_vertical_px: f32,
    #[serde(default = "default_page_gap")]
    pub page_gap_px: f32,
    pub text_align: String,
    pub view_mode: ReaderViewMode,
    pub direction: WritingDirection,
    #[serde(default)]
    pub paragraph_indent: bool,
    #[serde(default)]
    pub bold_text: bool,
    #[serde(default)]
    pub italic_text: bool,
    /// Optional paper preset id (e.g. `"cream"`, `"mint"`, `"night"`, or `""` for app theme default).
    #[serde(default)]
    pub preset_theme: String,
    #[serde(default)]
    pub custom_bg_hex: String,
    #[serde(default)]
    pub custom_fg_hex: String,
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    pub bionic_reading: bool,
    pub reading_ruler: bool,
    /// `"stepped"` | `"pointer"`.
    #[serde(default = "default_ruler_mode")]
    pub reading_ruler_mode: String,
    #[serde(default = "default_ruler_opacity")]
    pub reading_ruler_opacity: f32,
    #[serde(default)]
    pub paragraph_focus: bool,
    /// Optional Zen Card overlay mode when `paragraph_focus` is enabled.
    #[serde(default)]
    pub paragraph_focus_zen_card: bool,
    #[serde(default = "default_rsvp_wpm")]
    pub rsvp_wpm: u32,
    #[serde(default = "default_auto_scroll_speed")]
    pub auto_scroll_speed: f32,
    /// `"none"` | `"s2t"` | `"t2s"` | `"s2tw"` | `"s2twp"` | `"s2hk"`.
    #[serde(default = "default_zh_convert")]
    pub zh_convert: String,
    #[serde(default)]
    pub text_color: TextColorConfig,
    /// `"popover"` | `"highlight"` | `"note"` | `"copy"` | `"search"`.
    #[serde(default = "default_select_action")]
    pub select_action: String,
    /// `"curl"` | `"slide"` | `"fade"` | `"push"` | `"none"`.
    #[serde(default = "default_page_turn_mode")]
    pub page_turn_mode: String,
    #[serde(default)]
    pub paper_texture: bool,
    #[serde(default = "default_true")]
    pub page_turn_sound: bool,
    #[serde(default = "default_sound_volume")]
    pub page_turn_sound_volume: f32,
}

impl Default for ReaderTypography {
    fn default() -> Self {
        Self {
            font_family: "Literata, Georgia, Cambria, serif".to_string(),
            sub_font_family: String::new(),
            font_size_px: 19.0,
            line_height: 1.8,
            letter_spacing_px: 0.0,
            paragraph_spacing_px: 16.0,
            margin_horizontal_px: 72.0,
            margin_vertical_px: 44.0,
            page_gap_px: 56.0,
            text_align: "justify".to_string(),
            view_mode: ReaderViewMode::Single,
            direction: WritingDirection::Ltr,
            paragraph_indent: false,
            bold_text: false,
            italic_text: false,
            preset_theme: String::new(),
            custom_bg_hex: String::new(),
            custom_fg_hex: String::new(),
            brightness: 1.0,
            bionic_reading: false,
            reading_ruler: false,
            reading_ruler_mode: "stepped".to_string(),
            reading_ruler_opacity: 0.45,
            paragraph_focus: false,
            paragraph_focus_zen_card: false,
            rsvp_wpm: 320,
            auto_scroll_speed: 42.0,
            zh_convert: "none".to_string(),
            text_color: TextColorConfig::default(),
            select_action: "popover".to_string(),
            reader_options: Default::default(),
            page_turn_mode: "curl".to_string(),
            paper_texture: false,
            page_turn_sound: true,
            page_turn_sound_volume: 0.55,
        }
    }
}

/// Sparse per-book style override layered cleanly on top of global `ReaderTypography`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookStyleOverride {
    pub book_id: String,
    pub enabled: bool,
    /// Partial JSON object overriding individual keys of `ReaderTypography`.
    pub style_patch: serde_json::Value,
    #[serde(default)]
    pub custom_css: String,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Global or per-book anti-drift text transformation rule (`replace` | `delete` | `highlight`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextRule {
    pub id: String,
    pub book_id: Option<String>,
    pub name: String,
    pub pattern: String,
    pub replacement: String,
    /// `"replace"` | `"delete"` | `"highlight"`.
    pub action: String,
    pub is_regex: bool,
    pub case_sensitive: bool,
    pub highlight_color: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Registered local custom font file stored in `vault/fonts/` and streamed via `yomiri://font/<file_name>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomFont {
    pub id: String,
    pub family_name: String,
    pub file_name: String,
    pub format: String,
    pub file_size: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSettings {
    pub theme: AppTheme,
    pub locale: String,
    pub typography: ReaderTypography,
    pub auto_sync_enabled: bool,
    pub auto_snapshot_limit: u32,
    pub sidebar_collapsed: bool,
    #[serde(default = "default_daily_goal_minutes")]
    pub daily_goal_minutes: u32,
    #[serde(default = "default_true")]
    pub show_continue_reading: bool,
    #[serde(default)]
    pub custom_app_css: String,
    #[serde(default)]
    pub custom_book_css: String,
    #[serde(default)]
    pub note_tags: Vec<String>,
    /// URL template for external web search (uses `{query}` placeholder).
    #[serde(default = "default_web_search_url")]
    pub web_search_url: String,
    /// Remembered default `@kindle.com` recipient address (synced safely as non-secret).
    #[serde(default)]
    pub kindle_email: String,
    /// Custom keyboard shortcut bindings keyed by canonical action id (e.g. `"command_palette": ["Mod+K"]`).
    #[serde(default)]
    pub shortcuts: HashMap<String, Vec<String>>,
    /// Legacy value only. Startup never contacts the update service.
    #[serde(default)]
    pub auto_check_updates: bool,
    /// `"stable"` | `"prerelease"`.
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    /// Version tag skipped by the user (e.g. `"0.2.0"`).
    #[serde(default)]
    pub skipped_update_version: String,
    /// GitHub `<owner>/<repo>` slug checked for updates.
    #[serde(default = "default_update_repo")]
    pub update_repo: String,
    pub updated_at: DateTime<Utc>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            theme: AppTheme::ObsidianDark,
            locale: "id".to_string(),
            typography: ReaderTypography::default(),
            auto_sync_enabled: false,
            auto_snapshot_limit: 30,
            sidebar_collapsed: false,
            daily_goal_minutes: 30,
            show_continue_reading: true,
            custom_app_css: String::new(),
            custom_book_css: String::new(),
            note_tags: vec![
                "Penting".to_string(),
                "Kutipan".to_string(),
                "Ide".to_string(),
                "Riset".to_string(),
            ],
            web_search_url: default_web_search_url(),
            kindle_email: String::new(),
            shortcuts: HashMap::new(),
            auto_check_updates: false,
            update_channel: default_update_channel(),
            skipped_update_version: String::new(),
            update_repo: default_update_repo(),
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginType {
    Translation,
    Dictionary,
    Voice,
    Ocr,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRecord {
    pub id: String,
    pub user_id: Option<String>,
    pub plugin_type: PluginType,
    pub display_name: String,
    pub icon: Option<String>,
    pub version: String,
    pub config_json: String,
    pub script_sha256: String,
    pub script_body: String,
    pub enabled: bool,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[test]
fn continue_reading_is_visible_on_upgrade_and_preserves_opt_out() {
    let mut legacy = serde_json::to_value(UserSettings::default()).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("show_continue_reading");
    let mut settings: UserSettings = serde_json::from_value(legacy).unwrap();
    assert!(settings.show_continue_reading);
    settings.show_continue_reading = false;
    let stored = serde_json::to_string(&settings).unwrap();
    let restored: UserSettings = serde_json::from_str(&stored).unwrap();
    assert!(!restored.show_continue_reading);
}
