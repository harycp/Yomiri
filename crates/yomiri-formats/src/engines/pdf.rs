//! Pure-Rust PDF metadata, outline bookmarks, cached text extraction, and zero-copy raw file streaming engine.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};
use lopdf::{Document, Object, ObjectId};

use crate::{AssetBytes, BookDocument, RenderedPage, SectionPayload};

pub struct PdfDocument {
    source_path: PathBuf,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cached_doc: Mutex<Option<Document>>,
}

impl PdfDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let doc = Document::load(path)
            .map_err(|e| YomiriError::ParseError(format!("Gagal memuat PDF: {e}")))?;

        let pages = doc.get_pages();
        let page_count = pages.len();
        let page_id_to_index: HashMap<ObjectId, usize> = pages
            .iter()
            .map(|(&page_num, &obj_id)| (obj_id, (page_num as usize).saturating_sub(1)))
            .collect();

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled PDF")
            .to_string();

        let mut title = fallback_title;
        let mut author = String::new();
        let mut subject = None;
        let mut publisher = None;

        if let Ok(info_ref) = doc.trailer.get(b"Info")
            && let Ok(Object::Dictionary(info)) = doc.dereference(info_ref).map(|(_, obj)| obj)
        {
            if let Some(t) = read_pdf_info_str(info, b"Title") {
                title = t;
            }
            if let Some(a) = read_pdf_info_str(info, b"Author") {
                author = a;
            }
            subject = read_pdf_info_str(info, b"Subject");
            publisher = read_pdf_info_str(info, b"Producer")
                .or_else(|| read_pdf_info_str(info, b"Creator"));
        }

        let sections: Vec<SectionInfo> = (0..page_count)
            .map(|idx| SectionInfo {
                index: idx,
                id: format!("pdf-page-{}", idx + 1),
                href: format!("page-{}", idx + 1),
                title: Some(format!("Halaman {}", idx + 1)),
                byte_size: 0,
            })
            .collect();

        let mut toc = extract_pdf_outline(&doc, &page_id_to_index);
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|sec| TocNode {
                    id: sec.id.clone(),
                    label: sec
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Halaman {}", sec.index + 1)),
                    href: sec.href.clone(),
                    section_index: Some(sec.index),
                    children: Vec::new(),
                })
                .collect();
        }

        let metadata = BookMetadata {
            title,
            author,
            subject,
            publisher,
            page_count: u32::try_from(page_count).unwrap_or(0),
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };

        Ok(Self {
            source_path: path.to_path_buf(),
            metadata,
            toc,
            sections,
            cached_doc: Mutex::new(Some(doc)),
        })
    }
}

impl BookDocument for PdfDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Pdf
    }

    fn metadata(&self) -> &BookMetadata {
        &self.metadata
    }

    fn layout_mode(&self) -> LayoutMode {
        LayoutMode::Fixed
    }

    fn toc(&self) -> &[TocNode] {
        &self.toc
    }

    fn sections(&self) -> &[SectionInfo] {
        &self.sections
    }

    fn load_section_html(&self, _index: usize) -> YomiriResult<SectionPayload> {
        Err(YomiriError::UnsupportedFormat(
            "PDF fixed-layout menggunakan streaming raw via yomiri://book/<id>/raw".to_string(),
        ))
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        if path == "__raw__.pdf" || path == "raw" {
            let data =
                fs::read(&self.source_path).map_err(|e| YomiriError::IoError(e.to_string()))?;
            return Ok(AssetBytes {
                mime_type: "application/pdf".to_string(),
                data,
            });
        }
        Err(YomiriError::NotFound(format!(
            "Aset PDF tidak ditemukan: {path}"
        )))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "PDF dirender di canvas vector melalui yomiri://book/<id>/raw".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let mut guard = self
            .cached_doc
            .lock()
            .map_err(|_| YomiriError::IoError("Kunci cache PDF terganggu".to_string()))?;
        if guard.is_none() {
            let loaded = Document::load(&self.source_path)
                .map_err(|e| YomiriError::ParseError(format!("Gagal memuat PDF: {e}")))?;
            *guard = Some(loaded);
        }
        let doc = guard.as_ref().expect("cached_doc initialized");
        let page_num = u32::try_from(section + 1).unwrap_or(1);
        Ok(doc.extract_text(&[page_num]).unwrap_or_default())
    }
}

fn extract_pdf_outline(
    doc: &Document,
    page_id_to_index: &HashMap<ObjectId, usize>,
) -> Vec<TocNode> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(outlines_ref) = catalog.get(b"Outlines") else {
        return Vec::new();
    };
    let Ok((_, Object::Dictionary(outlines_dict))) = doc.dereference(outlines_ref) else {
        return Vec::new();
    };
    let Ok(first_ref) = outlines_dict.get(b"First") else {
        return Vec::new();
    };
    let mut visited = HashSet::new();
    let mut seq = 0usize;
    walk_outline_siblings(doc, first_ref, page_id_to_index, &mut visited, &mut seq, 0)
}

fn walk_outline_siblings(
    doc: &Document,
    first_ref: &Object,
    page_id_to_index: &HashMap<ObjectId, usize>,
    visited: &mut HashSet<ObjectId>,
    seq: &mut usize,
    depth: usize,
) -> Vec<TocNode> {
    if depth > 12 {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    let mut cur_id = first_ref.as_reference().ok();
    while let Some(obj_id) = cur_id {
        if !visited.insert(obj_id) || nodes.len() >= 2000 {
            break;
        }
        let Ok(Object::Dictionary(dict)) = doc.get_object(obj_id) else {
            break;
        };
        let label = read_pdf_info_str(dict, b"Title").unwrap_or_default();
        let page_index = resolve_outline_dest(doc, dict, page_id_to_index);
        let children = dict
            .get(b"First")
            .ok()
            .map(|child_ref| {
                walk_outline_siblings(doc, child_ref, page_id_to_index, visited, seq, depth + 1)
            })
            .unwrap_or_default();

        if !label.is_empty() {
            *seq += 1;
            nodes.push(TocNode {
                id: format!("pdf-toc-{}", *seq),
                label,
                href: page_index
                    .map(|p| format!("page-{}", p + 1))
                    .unwrap_or_else(|| format!("toc-{}", *seq)),
                section_index: page_index,
                children,
            });
        } else {
            nodes.extend(children);
        }

        cur_id = dict.get(b"Next").ok().and_then(|o| o.as_reference().ok());
    }
    nodes
}

fn resolve_outline_dest(
    doc: &Document,
    dict: &lopdf::Dictionary,
    page_id_to_index: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    if let Ok(dest) = dict.get(b"Dest")
        && let Some(idx) = resolve_dest_object(doc, dest, page_id_to_index)
    {
        return Some(idx);
    }
    if let Ok(action_obj) = dict.get(b"A")
        && let Ok((_, Object::Dictionary(action))) = doc.dereference(action_obj)
        && let Ok(dest) = action.get(b"D")
    {
        return resolve_dest_object(doc, dest, page_id_to_index);
    }
    None
}

fn resolve_dest_object(
    doc: &Document,
    obj: &Object,
    page_id_to_index: &HashMap<ObjectId, usize>,
) -> Option<usize> {
    let resolved = match doc.dereference(obj) {
        Ok((_, o)) => o,
        Err(_) => obj,
    };
    if let Object::Array(arr) = resolved
        && let Some(first) = arr.first()
        && let Ok(page_id) = first.as_reference()
    {
        return page_id_to_index.get(&page_id).copied();
    }
    None
}

fn read_pdf_info_str(dict: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    let obj = dict.get(key).ok()?;
    let bytes = match obj {
        Object::String(b, _) => b.as_slice(),
        _ => return None,
    };
    let text = if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).to_string()
    };
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}
