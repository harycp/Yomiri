use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HighlightStyle {
    #[default]
    Background,
    Underline,
    Strikethrough,
    Wavy,
}

impl HighlightStyle {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Underline => "underline",
            Self::Strikethrough => "strikethrough",
            Self::Wavy => "wavy",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "underline" => Self::Underline,
            "strikethrough" => Self::Strikethrough,
            "wavy" => Self::Wavy,
            _ => Self::Background,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteContentFormat {
    #[default]
    Text,
    Markdown,
    Html,
    InkSvg,
}

impl NoteContentFormat {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::InkSvg => "ink_svg",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "markdown" => Self::Markdown,
            "html" => Self::Html,
            "ink_svg" => Self::InkSvg,
            _ => Self::Text,
        }
    }
}

/// Secondary UTF-16 offset selector relative to canonical prose root.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextPositionSelector {
    pub start: u32,
    pub end: u32,
}

/// Self-healing W3C TextQuoteSelector fallback when DOM offsets shift.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextQuoteSelector {
    pub exact: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
}

/// Triple-selector anti-drift anchor for reflowable highlights & notes.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextAnchor {
    pub spine_index: usize,
    #[serde(default)]
    pub cfi_range: Option<String>,
    pub text_position: TextPositionSelector,
    pub text_quote: TextQuoteSelector,
}

/// Zoom-invariant PDF highlight rectangle payload (PDF user-space coordinates).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PdfHighlightRange {
    /// 0-based PDF page index.
    pub page: u32,
    /// `[x1, y1, x2, y2]` tuples in PDF point space.
    pub coords: Vec<[f64; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InkToolKind {
    #[default]
    Pen,
    Highlighter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InkLineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InkShapeKind {
    #[default]
    Rect,
    Circle,
    Ellipse,
    Line,
    Arrow,
}

/// Normalized `[0.0 .. 1.0]` page-space vector ink object for PDF annotations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InkObject {
    Stroke {
        id: String,
        tool: InkToolKind,
        color: String,
        opacity: f32,
        /// Stroke width normalized as fraction of page width (`width_px / page_width_px`).
        width_norm: f32,
        dash: InkLineStyle,
        /// `[x_norm, y_norm, pressure]` points in `[0.0 .. 1.0]`.
        points: Vec<[f32; 3]>,
    },
    Shape {
        id: String,
        shape: InkShapeKind,
        color: String,
        opacity: f32,
        width_norm: f32,
        dash: InkLineStyle,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    FreeText {
        id: String,
        x: f32,
        y: f32,
        font_size_norm: f32,
        font_family: String,
        color: String,
        text: String,
    },
}

/// All vector ink objects stored for a single PDF page.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PdfInkPage {
    pub book_id: String,
    /// 0-based page index.
    pub page_index: u32,
    #[serde(default)]
    pub items: Vec<InkObject>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

/// Highlight, Note, Digest, or PDF Ink Annotation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub book_id: String,
    pub user_id: Option<String>,
    pub chapter_title: String,
    pub chapter_index: i32,
    pub quote_text: String,
    pub cfi: Option<String>,
    /// Serialized `TextAnchor`, `PdfHighlightRange`, or `PdfInkPage` JSON.
    pub range_json: String,
    pub note_content: String,
    pub content_format: NoteContentFormat,
    pub percentage: f64,
    pub highlight_style: HighlightStyle,
    pub color_hex: String,
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Filter criteria for querying notes & highlights across the library or within a book.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NoteFilter {
    #[serde(default)]
    pub book_id: Option<String>,
    #[serde(default)]
    pub chapter_index: Option<i32>,
    /// `"all"` | `"notes"` (non-empty `note_content`) | `"highlights"` (empty `note_content`).
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub highlight_style: Option<HighlightStyle>,
    #[serde(default)]
    pub color_hex: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    /// `"date_desc"` | `"date_asc"` | `"progress_asc"` | `"progress_desc"`.
    #[serde(default)]
    pub sort_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub book_id: String,
    pub user_id: Option<String>,
    pub cfi: Option<String>,
    pub xpath: Option<String>,
    pub label: String,
    pub chapter_title: String,
    #[serde(default)]
    pub chapter_index: i32,
    #[serde(default)]
    pub page: i32,
    pub percentage: f64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VocabWord {
    pub id: String,
    pub book_id: String,
    pub user_id: Option<String>,
    pub word: String,
    pub sentence: Option<String>,
    pub definition: Option<String>,
    pub chapter_title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Unified location & progress record (compatible with EPUB CFI, XPath, KOReader, PDF page).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingProgress {
    #[serde(default)]
    pub cycle: Option<ReadingCycle>,
    pub book_id: String,
    pub user_id: Option<String>,
    pub cfi: Option<String>,
    pub xpath: Option<String>,
    pub chapter_index: i32,
    pub chapter_href: Option<String>,
    pub chapter_title: Option<String>,
    pub percentage: f64,
    pub page: i32,
    pub snippet_text: Option<String>,
    pub device_id: Option<String>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Daily reading time ledger for statistics & streaks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingSession {
    pub id: String,
    pub book_id: String,
    pub user_id: Option<String>,
    /// YYYY-MM-DD in local user timezone.
    pub date_ymd: String,
    pub duration_seconds: i64,
    pub device_id: Option<String>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Bucketed reading chart data point.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatBucketPoint {
    pub label: String,
    pub start_ymd: String,
    pub end_ymd: String,
    pub duration_seconds: i64,
}

/// Per-day cell for the selected reading activity heatmap.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapDay {
    pub date_ymd: String,
    pub duration_seconds: i64,
    /// Intensity bucket 0..=4.
    pub level: u8,
    /// Titles of books read on this day (sorted by duration desc).
    #[serde(default)]
    pub books_read: Vec<String>,
}

/// Leaderboard entry for top read books.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookReadingStat {
    pub book_id: String,
    pub title: String,
    pub author: String,
    pub cover_hash: Option<String>,
    pub percentage: f64,
    pub total_seconds: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReadingGoals {
    pub weekly_minutes: u32,
    pub weekly_days: u32,
    pub monthly_books: u32,
    pub yearly_books: u32,
    pub challenge_start: Option<String>,
    pub challenge_days: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GoalStatus {
    pub goals: ReadingGoals,
    pub today_seconds: i64,
    pub week_seconds: i64,
    pub week_days: u32,
    pub month_finished: u32,
    pub year_finished: u32,
    pub challenge_count: u32,
    pub challenge_end: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JourneyEntry {
    pub at: String,
    pub kind: String,
    pub reading_seconds: i64,
    pub listening_seconds: i64,
    pub study_seconds: i64,
    pub start_percentage: Option<f64>,
    pub end_percentage: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BookJourney {
    pub percentage: f64,
    pub finished: bool,
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    pub total_seconds: i64,
    pub session_count: u32,
    pub notes: u32,
    pub highlights: u32,
    pub bookmarks: u32,
    pub pace_per_hour: Option<f64>,
    pub remaining_seconds: Option<i64>,
    pub remaining_sessions: Option<i64>,
    pub estimated_finish: Option<String>,
    pub due_day: Option<String>,
    pub daily_minutes: Option<i64>,
    pub daily_pages: Option<i64>,
    pub timeline: Vec<JourneyEntry>,
    pub has_more: bool,
}

/// Complete reading statistics summary calculated natively in Rust.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingStatsSummary {
    pub session_count: u32,
    pub session_average_seconds: i64,
    pub listening_seconds: i64,
    pub study_seconds: i64,
    pub previous_seconds: i64,
    pub peak_hour: Option<u32>,
    pub peak_weekday: Option<u32>,
    pub formats: std::collections::BTreeMap<String, i64>,
    pub idle_book_id: Option<String>,
    pub idle_days: i64,
    pub books_finished: u64,
    pub books_in_progress: u64,
    pub books_total: u64,
    pub total_seconds: i64,
    pub today_seconds: i64,
    pub last_7_days_seconds: i64,
    pub current_streak_days: u32,
    pub longest_streak_days: u32,
    pub active_days: u32,
    pub daily_average_seconds: i64,
    pub total_notes: u64,
    pub total_highlights: u64,
    pub total_bookmarks: u64,
    pub bucket_granularity: String,
    pub chart_points: Vec<StatBucketPoint>,
    pub heatmap: Vec<HeatmapDay>,
    pub top_books: Vec<BookReadingStat>,
}

/// Pre-flight inspection report for a `.hdz` portable book package.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HdzInspectReport {
    pub source_path: String,
    pub book_title: String,
    pub book_author: String,
    pub md5: String,
    pub existing_book_id: Option<String>,
    pub existing_book_title: Option<String>,
    pub notes_count: usize,
    pub bookmarks_count: usize,
    pub vocab_count: usize,
}

/// Summary report returned after importing JSON/CSV annotations or a `.hdz` package.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportReport {
    pub imported_notes: usize,
    pub imported_bookmarks: usize,
    #[serde(default)]
    pub imported_vocab: usize,
    pub skipped_duplicates: usize,
    #[serde(default)]
    pub skipped_book: bool,
    pub unmatched_books: Vec<String>,
    pub book_id: Option<String>,
}

/// Metadata for a local WAL-safe SQLite snapshot archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub file_name: String,
    pub created_at: String,
    pub size_bytes: u64,
}

/// Each pass through a book is independent of its latest resume anchor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReadingCycle {
    pub book_id: String,
    pub id: String,
    /// Unknown for positions migrated from the old daily ledger.
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub furthest_percentage: f64,
    pub updated_at: DateTime<Utc>,
}

/// Cumulative snapshot of a foreground interval. Retries share the same UUID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingActivity {
    pub id: String,
    pub book_id: String,
    pub date_ymd: String,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub reading_ms: i64,
    pub listening_ms: i64,
    pub study_ms: i64,
    pub start_percentage: f64,
    pub end_percentage: f64,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub platform: String,
}
