//! Unified `BookDocument` trait, magic-byte detector, fingerprinting, HTML/CSS sanitization,
//! canonical EPUB CFI 1.1 engine, safe note preview renderer, streaming in-book search,
//! and native pure-Rust Tier 1–3 format engines
//! (`EPUB`, `PDF`, `CBZ/CBR/CBT/CB7`, `TXT`, `MD`, `HTML/MHTML`, `FB2`,
//! `MOBI/AZW/AZW3`, `DOCX`, `RTF`, `UMD`, `CHM`, `XPS/OXPS`, `DJVU`, `DOC`, `OFD`, `PPTX/PPT`).

pub mod cfi;
pub mod detector;
pub mod dictionary;
pub mod engines;
pub mod hash;
pub mod markdown_render;
pub mod media_util;
pub mod sanitize;
pub mod search;
pub mod study;

use serde::{Deserialize, Serialize};
use yomiri_models::{BookFormat, BookMetadata, LayoutMode, SectionInfo, TocNode, YomiriResult};

/// A raw stylesheet extracted from an EPUB/HTML section together with its archive base directory
/// so relative `url(...)` references (fonts, backgrounds) can be rewritten to `yomiri://`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionStylesheet {
    pub base_path: String,
    pub css: String,
}

/// Normalized payload returned by a reflowable section for WebView rendering via `yomiri://`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionPayload {
    pub index: usize,
    pub href: String,
    pub html: String,
    pub base_path: String,
    /// Raw extracted stylesheets (rewritten & scoped into `scoped_css` when served to WebView).
    #[serde(default)]
    pub stylesheets: Vec<SectionStylesheet>,
    /// Sanitized, URL-rewritten, `.hr-book-scope`-isolated CSS ready to inject in the reader.
    #[serde(default)]
    pub scoped_css: Vec<String>,
}

/// Binary asset payload served over custom protocol `yomiri://book/<id>/asset/<path>`.
#[derive(Debug, Clone)]
pub struct AssetBytes {
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// Fixed-layout rendered page payload (PDF, Comic, DJVU, XPS, OFD, PPTX, PPT).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedPage {
    pub page_index: usize,
    pub width: u32,
    pub height: u32,
    pub mime_type: String,
    /// Raw image/SVG bytes served via `yomiri://`.
    pub image_bytes: Vec<u8>,
}

/// Normalized `[0.0..1.0]` selectable text span on a fixed-layout page (DJVU text layer, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixedTextSpan {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Unified trait implemented by every book format engine in `yomiri-formats`.
pub trait BookDocument: Send + Sync {
    fn format(&self) -> BookFormat;
    fn metadata(&self) -> &BookMetadata;
    fn layout_mode(&self) -> LayoutMode;
    fn toc(&self) -> &[TocNode];
    fn sections(&self) -> &[SectionInfo];
    fn load_section_html(&self, index: usize) -> YomiriResult<SectionPayload>;
    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes>;
    fn render_fixed_page(&self, page: usize, scale: f32) -> YomiriResult<RenderedPage>;
    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>>;
    fn extract_plain_text(&self, section: usize) -> YomiriResult<String>;

    /// Per-page intrinsic `(width, height)` hints for fixed-layout virtualization & aspect ratios.
    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        Vec::new()
    }

    /// Optional speaker notes or companion annotations for a slide/section (PPTX/PPT).
    fn section_notes(&self, _index: usize) -> Option<String> {
        None
    }

    /// Optional pre-extracted normalized `[0..1]` selectable text overlay for raster fixed pages (DJVU).
    fn fixed_page_text_overlay(&self, _page: usize) -> Option<Vec<FixedTextSpan>> {
        None
    }
}

pub use cfi::{CfiPath, CfiStep, EpubCfi, compare_cfi_strings};
pub use detector::detect_format;
pub use dictionary::{LocalDictionaryHandle, build_lookup_candidates};
pub use engines::open_book;
pub use hash::{FileFingerprint, compute_file_fingerprint, compute_partial_md5, md5_bytes_hex};
pub use markdown_render::{render_note_content_safe, sanitize_note_html};
pub use sanitize::{
    guess_image_extension, guess_mime_type, rewrite_html_asset_urls, sanitize_and_scope_book_css,
    sanitize_dictionary_html, strip_html_to_plain_text,
};
pub use search::{BookSearchMatch, search_document};
