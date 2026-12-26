use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// All book & document formats targeted across Tier 1, Tier 2, and Tier 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookFormat {
    // Tier 1 (MVP)
    Epub,
    Pdf,
    Txt,
    Md,
    Html,
    Mhtml,
    Fb2,
    Cbz,
    Cbr,
    Cbt,
    Cb7,
    // Tier 2 (Extended)
    Mobi,
    Azw,
    Azw3,
    Docx,
    Rtf,
    Umd,
    Chm,
    Xps,
    Oxps,
    Djvu,
    // Tier 3 (Advanced / Archive Package)
    Doc,
    Ofd,
    Pptx,
    Ppt,
    Hdz, // yomiri portable book + annotations package
}

impl BookFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Epub => "epub",
            Self::Pdf => "pdf",
            Self::Txt => "txt",
            Self::Md => "md",
            Self::Html => "html",
            Self::Mhtml => "mhtml",
            Self::Fb2 => "fb2",
            Self::Cbz => "cbz",
            Self::Cbr => "cbr",
            Self::Cbt => "cbt",
            Self::Cb7 => "cb7",
            Self::Mobi => "mobi",
            Self::Azw => "azw",
            Self::Azw3 => "azw3",
            Self::Docx => "docx",
            Self::Rtf => "rtf",
            Self::Umd => "umd",
            Self::Chm => "chm",
            Self::Xps => "xps",
            Self::Oxps => "oxps",
            Self::Djvu => "djvu",
            Self::Doc => "doc",
            Self::Ofd => "ofd",
            Self::Pptx => "pptx",
            Self::Ppt => "ppt",
            Self::Hdz => "hdz",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "epub" => Some(Self::Epub),
            "pdf" => Some(Self::Pdf),
            "txt" => Some(Self::Txt),
            "md" | "markdown" => Some(Self::Md),
            "html" | "htm" | "xhtml" | "xml" => Some(Self::Html),
            "mhtml" | "mht" => Some(Self::Mhtml),
            "fb2" => Some(Self::Fb2),
            "cbz" => Some(Self::Cbz),
            "cbr" => Some(Self::Cbr),
            "cbt" => Some(Self::Cbt),
            "cb7" => Some(Self::Cb7),
            "mobi" | "prc" => Some(Self::Mobi),
            "azw" => Some(Self::Azw),
            "azw3" | "kf8" => Some(Self::Azw3),
            "docx" => Some(Self::Docx),
            "rtf" => Some(Self::Rtf),
            "umd" => Some(Self::Umd),
            "chm" => Some(Self::Chm),
            "xps" => Some(Self::Xps),
            "oxps" => Some(Self::Oxps),
            "djvu" | "djv" => Some(Self::Djvu),
            "doc" => Some(Self::Doc),
            "ofd" => Some(Self::Ofd),
            "pptx" => Some(Self::Pptx),
            "ppt" => Some(Self::Ppt),
            "hdz" | "kdz" => Some(Self::Hdz),
            _ => None,
        }
    }

    pub fn is_fixed_layout_default(&self) -> bool {
        matches!(
            self,
            Self::Pdf
                | Self::Cbz
                | Self::Cbr
                | Self::Cbt
                | Self::Cb7
                | Self::Xps
                | Self::Oxps
                | Self::Djvu
                | Self::Ofd
                | Self::Pptx
                | Self::Ppt
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LayoutMode {
    #[default]
    Reflowable,
    Fixed,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BookMetadata {
    pub title: String,
    pub author: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub isbn: Option<String>,
    pub identifier: Option<String>,
    pub subject: Option<String>,
    pub rights: Option<String>,
    pub published_at: Option<String>,
    pub charset: Option<String>,
    pub page_count: u32,
    pub layout: LayoutMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TocNode {
    pub id: String,
    pub label: String,
    pub href: String,
    pub section_index: Option<usize>,
    pub children: Vec<TocNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionInfo {
    pub index: usize,
    pub id: String,
    pub href: String,
    pub title: Option<String>,
    pub byte_size: u64,
}

/// Core Book entity persisted in SQLite and shared through optional personal sync.
/// Books and covers are stored locally. Keep historical remote identifiers for old archives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub user_id: Option<String>,
    pub title: String,
    pub author: String,
    pub description: Option<String>,
    pub md5: String,
    pub partial_md5: Option<String>,
    pub format: BookFormat,
    pub publisher: Option<String>,
    pub file_size: i64,
    pub page_count: i32,
    /// Local filesystem path inside vault or external reference (never synced to cloud).
    pub local_path: Option<String>,
    /// Remote object key on Backblaze B2 / S3 / WebDAV.
    pub remote_object_key: Option<String>,
    pub cover_hash: Option<String>,
    /// Original cover URL, never fetched on library display.
    pub cover_url: Option<String>,
    /// Legacy remote cover identifier.
    pub cover_public_id: Option<String>,
    pub charset: Option<String>,
    pub published_at: Option<String>,
    pub identifier: Option<String>,
    pub language: Option<String>,
    pub subject: Option<String>,
    pub rights: Option<String>,
    pub isbn: Option<String>,
    pub layout: LayoutMode,
    pub is_favorite: bool,
    pub is_pinned: bool,
    pub added_at: DateTime<Utc>,
    pub last_opened_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

impl Book {
    pub fn new(
        title: impl Into<String>,
        author: impl Into<String>,
        md5: impl Into<String>,
        format: BookFormat,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            user_id: None,
            title: title.into(),
            author: author.into(),
            description: None,
            md5: md5.into(),
            partial_md5: None,
            format,
            publisher: None,
            file_size: 0,
            page_count: 0,
            local_path: None,
            remote_object_key: None,
            cover_hash: None,
            cover_url: None,
            cover_public_id: None,
            charset: None,
            published_at: None,
            identifier: None,
            language: None,
            subject: None,
            rights: None,
            isbn: None,
            layout: if format.is_fixed_layout_default() {
                LayoutMode::Fixed
            } else {
                LayoutMode::Reflowable
            },
            is_favorite: false,
            is_pinned: false,
            added_at: now,
            last_opened_at: None,
            updated_at: now,
            deleted_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shelf {
    pub id: String,
    pub user_id: Option<String>,
    pub name: String,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfBookLink {
    pub shelf_id: String,
    pub book_id: String,
    pub book_order: i32,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub user_id: Option<String>,
    pub name: String,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionBookLink {
    pub collection_id: String,
    pub book_id: String,
    pub sort_order: i32,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Utc>>,
}
