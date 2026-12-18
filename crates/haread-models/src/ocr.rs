use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A single recognized word with page-normalized (`0.0..=1.0`) bounding box coordinates.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub confidence: f32,
}

/// A recognized horizontal/vertical line composed of ordered `OcrWord` tokens.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub words: Vec<OcrWord>,
}

/// Cached local OCR result for a single fixed-layout page (scanned PDF, Comic, or DjVu).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageResult {
    pub book_id: String,
    pub page_index: u32,
    pub engine: String,
    pub lang: String,
    pub width: u32,
    pub height: u32,
    pub plain_text: String,
    pub lines: Vec<OcrLine>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrLangOption {
    pub code: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrEngineInfo {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub offline: bool,
    pub languages: Vec<OcrLangOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrCapabilities {
    pub engines: Vec<OcrEngineInfo>,
    pub default_engine: Option<String>,
    pub default_lang: String,
}
