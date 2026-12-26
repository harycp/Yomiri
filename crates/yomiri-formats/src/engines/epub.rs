//! Native Rust EPUB 2 & EPUB 3 document engine backed by `zip` and `quick-xml`.

use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

use yomiri_models::{
    BookFormat, BookMetadata, LayoutMode, SectionInfo, TocNode, YomiriError, YomiriResult,
};
use yomiri_xml::{Reader, events::Event};
use zip::ZipArchive;

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload, SectionStylesheet,
    sanitize::{
        decode_text_auto, extract_body_inner, extract_inline_styles,
        extract_linked_stylesheet_hrefs, guess_mime_type, resolve_relative_path,
        sanitize_book_html, strip_html_to_plain_text,
    },
};

#[derive(Debug, Clone)]
struct ManifestItem {
    href: String,
    media_type: String,
    properties: String,
}

pub struct EpubDocument {
    archive: Mutex<ZipArchive<File>>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cover_href: Option<String>,
    mime_by_path: HashMap<String, String>,
    #[allow(dead_code)]
    source_path: PathBuf,
}

impl EpubDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("EPUB archive invalid: {e}")))?;

        let opf_path = parse_container_opf_path(&mut archive)?;
        let opf_dir = parent_dir(&opf_path);
        let opf_xml = read_zip_string(&mut archive, &opf_path)?;

        let parsed = parse_opf(&opf_xml, &opf_dir, path)?;

        let mut sections = Vec::with_capacity(parsed.spine_ids.len());
        let mut section_index_by_href: HashMap<String, usize> = HashMap::new();

        for idref in &parsed.spine_ids {
            if let Some(item) = parsed.manifest.get(idref) {
                let idx = sections.len();
                let byte_size = archive.by_name(&item.href).map(|f| f.size()).unwrap_or(0);
                section_index_by_href.insert(item.href.clone(), idx);
                sections.push(SectionInfo {
                    index: idx,
                    id: idref.clone(),
                    href: item.href.clone(),
                    title: None,
                    byte_size,
                });
            }
        }

        // Parse TOC: prefer EPUB 3 nav document, fall back to EPUB 2 NCX
        let mut toc = Vec::new();
        if let Some(nav_href) = &parsed.nav_href
            && let Ok(nav_html) = read_zip_string(&mut archive, nav_href)
        {
            toc = parse_epub3_nav(&nav_html, &parent_dir(nav_href), &section_index_by_href);
        }
        if toc.is_empty()
            && let Some(ncx_href) = &parsed.ncx_href
            && let Ok(ncx_xml) = read_zip_string(&mut archive, ncx_href)
        {
            toc = parse_ncx(&ncx_xml, &parent_dir(ncx_href), &section_index_by_href);
        }

        // Populate section titles from TOC when available
        let mut title_by_section: HashMap<usize, String> = HashMap::new();
        collect_toc_titles(&toc, &mut title_by_section);
        for sec in &mut sections {
            if let Some(t) = title_by_section.get(&sec.index) {
                sec.title = Some(t.clone());
            }
        }

        // Fallback TOC from spine if neither nav nor ncx was found
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|sec| TocNode {
                    id: format!("sec-{}", sec.index),
                    label: sec
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Chapter {}", sec.index + 1)),
                    href: sec.href.clone(),
                    section_index: Some(sec.index),
                    children: Vec::new(),
                })
                .collect();
        }

        let mut metadata = parsed.metadata;
        metadata.page_count = u32::try_from(sections.len()).unwrap_or(0);

        let mime_by_path = parsed
            .manifest
            .values()
            .map(|item| (item.href.clone(), item.media_type.clone()))
            .collect();

        Ok(Self {
            archive: Mutex::new(archive),
            metadata,
            toc,
            sections,
            cover_href: parsed.cover_href,
            mime_by_path,
            source_path: path.to_path_buf(),
        })
    }

    fn read_entry_bytes(&self, archive_path: &str) -> YomiriResult<Vec<u8>> {
        let mut guard = self
            .archive
            .lock()
            .map_err(|_| YomiriError::ParseError("EPUB archive mutex poisoned".to_string()))?;

        let normalized = archive_path.trim_start_matches('/');
        if let Ok(mut entry) = guard.by_name(normalized) {
            let mut buf = Vec::with_capacity(entry.size().min(64 * 1024) as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| YomiriError::IoError(e.to_string()))?;
            return Ok(buf);
        }

        // Case-insensitive fallback for malformed EPUBs
        let target_lower = normalized.to_ascii_lowercase();
        let matched_name = (0..guard.len()).find_map(|i| {
            let name = guard.by_index(i).ok()?.name().ok()?.into_owned();
            if name.to_ascii_lowercase() == target_lower {
                Some(name)
            } else {
                None
            }
        });

        if let Some(real_name) = matched_name {
            let mut entry = guard
                .by_name(&real_name)
                .map_err(|e| YomiriError::NotFound(e.to_string()))?;
            let mut buf = Vec::with_capacity(entry.size().min(64 * 1024) as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| YomiriError::IoError(e.to_string()))?;
            return Ok(buf);
        }

        Err(YomiriError::NotFound(format!(
            "Aset EPUB tidak ditemukan: {normalized}"
        )))
    }
}

impl BookDocument for EpubDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Epub
    }

    fn metadata(&self) -> &BookMetadata {
        &self.metadata
    }

    fn layout_mode(&self) -> LayoutMode {
        self.metadata.layout
    }

    fn toc(&self) -> &[TocNode] {
        &self.toc
    }

    fn sections(&self) -> &[SectionInfo] {
        &self.sections
    }

    fn load_section_html(&self, index: usize) -> YomiriResult<SectionPayload> {
        let sec = self
            .sections
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {index} out of bounds")))?;
        let raw_bytes = self.read_entry_bytes(&sec.href)?;
        let (decoded, _) = decode_text_auto(&raw_bytes);
        let section_dir = parent_dir(&sec.href);

        // Extract linked `<link rel="stylesheet">` and inline `<style>` blocks for scoped rendering
        let mut stylesheets = Vec::new();
        for rel_href in extract_linked_stylesheet_hrefs(&decoded) {
            let resolved_css_path = resolve_relative_path(&section_dir, &rel_href);
            if let Ok(css_bytes) = self.read_entry_bytes(&resolved_css_path) {
                let (css_text, _) = decode_text_auto(&css_bytes);
                if !css_text.trim().is_empty() {
                    stylesheets.push(SectionStylesheet {
                        base_path: parent_dir(&resolved_css_path),
                        css: css_text,
                    });
                }
            }
        }
        for inline_css in extract_inline_styles(&decoded) {
            stylesheets.push(SectionStylesheet {
                base_path: section_dir.clone(),
                css: inline_css,
            });
        }

        let body = extract_body_inner(&decoded);
        let clean_html = sanitize_book_html(body);
        Ok(SectionPayload {
            index,
            href: sec.href.clone(),
            html: clean_html,
            base_path: section_dir,
            stylesheets,
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let normalized = path.trim_start_matches('/');
        let data = self.read_entry_bytes(normalized)?;
        let mime_type = self
            .mime_by_path
            .get(normalized)
            .cloned()
            .unwrap_or_else(|| guess_mime_type(normalized).to_string());
        Ok(AssetBytes { mime_type, data })
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "EPUB reflowable menggunakan load_section_html, bukan render_fixed_page".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(href) = &self.cover_href else {
            return Ok(None);
        };
        match self.load_asset(href) {
            Ok(asset) => Ok(Some(asset)),
            Err(_) => Ok(None),
        }
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let payload = self.load_section_html(section)?;
        Ok(strip_html_to_plain_text(&payload.html))
    }
}

struct ParsedOpf {
    metadata: BookMetadata,
    manifest: HashMap<String, ManifestItem>,
    spine_ids: Vec<String>,
    cover_href: Option<String>,
    nav_href: Option<String>,
    ncx_href: Option<String>,
}

fn parse_container_opf_path(archive: &mut ZipArchive<File>) -> YomiriResult<String> {
    if let Ok(xml) = read_zip_string(archive, "META-INF/container.xml") {
        let mut reader = Reader::new(&xml);
        loop {
            match reader.read_event() {
                Ok(Event::Empty(e) | Event::Start(e))
                    if local_name(e.name().as_ref()).eq_ignore_ascii_case("rootfile") =>
                {
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("full-path")
                            && let Ok(val) =
                                attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                        {
                            return Ok(val.trim().to_string());
                        }
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
        }
    }

    // Fallback: search for first `.opf` file in archive
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            let name = entry
                .name()
                .map_err(|e| YomiriError::ParseError(e.to_string()))?
                .into_owned();
            if name.to_ascii_lowercase().ends_with(".opf") {
                return Ok(name);
            }
        }
    }

    Err(YomiriError::ParseError(
        "File OPF tidak ditemukan di dalam arsip EPUB".to_string(),
    ))
}

fn parse_opf(opf_xml: &str, opf_dir: &str, path: &Path) -> YomiriResult<ParsedOpf> {
    let mut reader = Reader::new(opf_xml);

    let mut metadata = BookMetadata {
        charset: Some("utf-8".to_string()),
        layout: LayoutMode::Reflowable,
        ..BookMetadata::default()
    };
    let mut manifest: HashMap<String, ManifestItem> = HashMap::new();
    let mut spine_ids: Vec<String> = Vec::new();
    let mut cover_meta_id: Option<String> = None;
    let mut ncx_id: Option<String> = None;
    let mut current_tag: Option<String> = None;
    let mut current_meta_property: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "spine" {
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("toc")
                            && let Ok(v) =
                                attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                        {
                            ncx_id = Some(v.to_string());
                        }
                    }
                } else if tag == "meta" {
                    let mut prop = None;
                    let mut name_attr = None;
                    let mut content_attr = None;
                    for attr in e.attributes().flatten() {
                        let k = local_name(attr.key.as_ref()).to_ascii_lowercase();
                        if let Ok(v) = attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0) {
                            match k.as_str() {
                                "property" => prop = Some(v.to_string()),
                                "name" => name_attr = Some(v.to_string()),
                                "content" => content_attr = Some(v.to_string()),
                                _ => {}
                            }
                        }
                    }
                    if name_attr.as_deref() == Some("cover") {
                        cover_meta_id = content_attr;
                    }
                    current_meta_property = prop;
                } else if tag == "item" {
                    insert_manifest_item(&e, opf_dir, &mut manifest);
                } else if tag == "itemref" {
                    insert_spine_ref(&e, &mut spine_ids);
                }
                current_tag = Some(tag);
            }
            Ok(Event::Empty(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "meta" {
                    let mut name_attr = None;
                    let mut content_attr = None;
                    for attr in e.attributes().flatten() {
                        let k = local_name(attr.key.as_ref()).to_ascii_lowercase();
                        if let Ok(v) = attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0) {
                            if k == "name" {
                                name_attr = Some(v.to_string());
                            } else if k == "content" {
                                content_attr = Some(v.to_string());
                            }
                        }
                    }
                    if name_attr.as_deref() == Some("cover") {
                        cover_meta_id = content_attr;
                    }
                } else if tag == "item" {
                    insert_manifest_item(&e, opf_dir, &mut manifest);
                } else if tag == "itemref" {
                    insert_spine_ref(&e, &mut spine_ids);
                }
            }
            Ok(Event::Text(e)) => {
                if let Ok(text) = yomiri_xml::unescape(&e) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        match current_tag.as_deref() {
                            Some("title") if metadata.title.is_empty() => {
                                metadata.title = trimmed.to_string();
                            }
                            Some("creator") => {
                                if metadata.author.is_empty() {
                                    metadata.author = trimmed.to_string();
                                } else {
                                    metadata.author.push_str(", ");
                                    metadata.author.push_str(trimmed);
                                }
                            }
                            Some("description") if metadata.description.is_none() => {
                                metadata.description = Some(strip_html_to_plain_text(trimmed));
                            }
                            Some("publisher") if metadata.publisher.is_none() => {
                                metadata.publisher = Some(trimmed.to_string());
                            }
                            Some("language") if metadata.language.is_none() => {
                                metadata.language = Some(trimmed.to_string());
                            }
                            Some("identifier") => {
                                if metadata.identifier.is_none() {
                                    metadata.identifier = Some(trimmed.to_string());
                                }
                                let lower = trimmed.to_ascii_lowercase();
                                if metadata.isbn.is_none()
                                    && (lower.contains("isbn")
                                        || trimmed.chars().filter(char::is_ascii_digit).count()
                                            == 13)
                                {
                                    metadata.isbn = Some(trimmed.to_string());
                                }
                            }
                            Some("date") if metadata.published_at.is_none() => {
                                metadata.published_at = Some(trimmed.to_string());
                            }
                            Some("subject") if metadata.subject.is_none() => {
                                metadata.subject = Some(trimmed.to_string());
                            }
                            Some("rights") if metadata.rights.is_none() => {
                                metadata.rights = Some(trimmed.to_string());
                            }
                            Some("meta")
                                if current_meta_property.as_deref() == Some("rendition:layout")
                                    && trimmed.eq_ignore_ascii_case("pre-paginated") =>
                            {
                                metadata.layout = LayoutMode::Fixed;
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                current_tag = None;
                current_meta_property = None;
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(YomiriError::ParseError(format!("OPF XML error: {err}")));
            }
            _ => {}
        }
    }

    if metadata.title.is_empty() {
        metadata.title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled EPUB")
            .to_string();
    }

    let nav_href = manifest
        .values()
        .find(|item| item.properties.split_whitespace().any(|p| p == "nav"))
        .map(|item| item.href.clone());

    let ncx_href = ncx_id
        .as_deref()
        .and_then(|id| manifest.get(id))
        .or_else(|| {
            manifest
                .values()
                .find(|item| item.media_type.contains("dtbncx"))
        })
        .map(|item| item.href.clone());

    let cover_href = manifest
        .values()
        .find(|item| {
            item.properties
                .split_whitespace()
                .any(|p| p == "cover-image")
        })
        .or_else(|| {
            cover_meta_id
                .as_deref()
                .and_then(|id| manifest.get(id))
                .filter(|item| item.media_type.starts_with("image/"))
        })
        .or_else(|| {
            manifest.values().find(|item| {
                item.media_type.starts_with("image/")
                    && item.href.to_ascii_lowercase().contains("cover")
            })
        })
        .map(|item| item.href.clone());

    Ok(ParsedOpf {
        metadata,
        manifest,
        spine_ids,
        cover_href,
        nav_href,
        ncx_href,
    })
}

fn insert_manifest_item(
    e: &yomiri_xml::events::BytesStart<'_>,
    opf_dir: &str,
    manifest: &mut HashMap<String, ManifestItem>,
) {
    let mut id = None;
    let mut href = None;
    let mut media_type = String::new();
    let mut properties = String::new();
    for attr in e.attributes().flatten() {
        let k = local_name(attr.key.as_ref()).to_ascii_lowercase();
        if let Ok(v) = attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0) {
            match k.as_str() {
                "id" => id = Some(v.to_string()),
                "href" => href = Some(resolve_relative_path(opf_dir, &v)),
                "media-type" => media_type = v.to_string(),
                "properties" => properties = v.to_string(),
                _ => {}
            }
        }
    }
    if let (Some(id), Some(href)) = (id, href) {
        manifest.insert(
            id,
            ManifestItem {
                href,
                media_type,
                properties,
            },
        );
    }
}

fn insert_spine_ref(e: &yomiri_xml::events::BytesStart<'_>, spine_ids: &mut Vec<String>) {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("idref")
            && let Ok(v) = attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
        {
            spine_ids.push(v.to_string());
        }
    }
}

/// Resolves a TOC href preserving `#fragment` while returning `(file_path_without_fragment, full_href_with_fragment)`.
fn resolve_toc_href(base_dir: &str, raw_href: &str) -> (String, String) {
    let (path_part, fragment) = match raw_href.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (raw_href, None),
    };
    let resolved_path = resolve_relative_path(base_dir, path_part);
    let full = match fragment {
        Some(f) if !f.is_empty() => format!("{resolved_path}#{f}"),
        _ => resolved_path.clone(),
    };
    (resolved_path, full)
}

fn parse_ncx(
    ncx_xml: &str,
    ncx_dir: &str,
    section_index_by_href: &HashMap<String, usize>,
) -> Vec<TocNode> {
    let mut reader = Reader::new(ncx_xml);
    let mut stack: Vec<TocNode> = Vec::new();
    let mut roots: Vec<TocNode> = Vec::new();
    let mut in_text = false;
    let mut counter = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "navpoint" {
                    counter += 1;
                    let mut id = format!("ncx-{counter}");
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("id")
                            && let Ok(v) =
                                attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                        {
                            id = v.to_string();
                        }
                    }
                    stack.push(TocNode {
                        id,
                        label: String::new(),
                        href: String::new(),
                        section_index: None,
                        children: Vec::new(),
                    });
                } else if tag == "text" {
                    in_text = true;
                } else if tag == "content" {
                    apply_ncx_content(&e, ncx_dir, section_index_by_href, &mut stack);
                }
            }
            Ok(Event::Empty(e)) => {
                if local_name(e.name().as_ref()).eq_ignore_ascii_case("content") {
                    apply_ncx_content(&e, ncx_dir, section_index_by_href, &mut stack);
                }
            }
            Ok(Event::Text(e)) if in_text => {
                if let (Some(node), Ok(txt)) = (stack.last_mut(), yomiri_xml::unescape(&e)) {
                    node.label.push_str(txt.trim());
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "text" {
                    in_text = false;
                } else if tag == "navpoint"
                    && let Some(finished) = stack.pop()
                {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    roots
}

fn apply_ncx_content(
    e: &yomiri_xml::events::BytesStart<'_>,
    ncx_dir: &str,
    section_index_by_href: &HashMap<String, usize>,
    stack: &mut [TocNode],
) {
    let Some(node) = stack.last_mut() else {
        return;
    };
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("src")
            && let Ok(v) = attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
        {
            let (base_path, full_href) = resolve_toc_href(ncx_dir, &v);
            node.section_index = section_index_by_href.get(&base_path).copied();
            node.href = full_href;
        }
    }
}

fn parse_epub3_nav(
    nav_html: &str,
    nav_dir: &str,
    section_index_by_href: &HashMap<String, usize>,
) -> Vec<TocNode> {
    let mut reader = Reader::new(nav_html);
    let mut in_toc_nav = false;
    let mut in_anchor = false;
    let mut current_base_path = String::new();
    let mut current_full_href = String::new();
    let mut current_label = String::new();
    let mut nodes = Vec::new();
    let mut counter = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "nav" {
                    let is_toc = e.attributes().flatten().any(|a| {
                        local_name(a.key.as_ref()).eq_ignore_ascii_case("type")
                            && a.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                                .map(|v| v.contains("toc"))
                                .unwrap_or(false)
                    });
                    if is_toc || nodes.is_empty() {
                        in_toc_nav = true;
                    }
                } else if in_toc_nav && tag == "a" {
                    in_anchor = true;
                    current_label.clear();
                    current_base_path.clear();
                    current_full_href.clear();
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()).eq_ignore_ascii_case("href")
                            && let Ok(v) =
                                attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                        {
                            let (base, full) = resolve_toc_href(nav_dir, &v);
                            current_base_path = base;
                            current_full_href = full;
                        }
                    }
                }
            }
            Ok(Event::Text(e)) if in_anchor => {
                if let Ok(txt) = yomiri_xml::unescape(&e) {
                    if !current_label.is_empty() {
                        current_label.push(' ');
                    }
                    current_label.push_str(txt.trim());
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                if tag == "a" && in_anchor {
                    in_anchor = false;
                    let label = current_label.trim().to_string();
                    if !label.is_empty() && !current_full_href.is_empty() {
                        counter += 1;
                        nodes.push(TocNode {
                            id: format!("nav-{counter}"),
                            label,
                            section_index: section_index_by_href.get(&current_base_path).copied(),
                            href: current_full_href.clone(),
                            children: Vec::new(),
                        });
                    }
                } else if tag == "nav" && in_toc_nav && !nodes.is_empty() {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    nodes
}

fn collect_toc_titles(nodes: &[TocNode], out: &mut HashMap<usize, String>) {
    for node in nodes {
        if let Some(idx) = node.section_index
            && !node.label.trim().is_empty()
        {
            out.entry(idx).or_insert_with(|| node.label.clone());
        }
        collect_toc_titles(&node.children, out);
    }
}

fn read_zip_string(archive: &mut ZipArchive<File>, name: &str) -> YomiriResult<String> {
    let mut entry = archive
        .by_name(name)
        .map_err(|e| YomiriError::NotFound(format!("{name}: {e}")))?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| YomiriError::IoError(e.to_string()))?;
    Ok(decode_text_auto(&bytes).0)
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

fn local_name(raw: &[u8]) -> &str {
    let s = std::str::from_utf8(raw).unwrap_or_default();
    match s.rsplit_once(':') {
        Some((_, local)) => local,
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn parses_real_epub_metadata_toc_sections_assets_css_and_cover() {
        let tmp = NamedTempFile::new().expect("temp epub");
        {
            let mut zip = ZipWriter::new(tmp.reopen().expect("reopen"));
            let opts = SimpleFileOptions::default();

            zip.start_file("META-INF/container.xml", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0"?>
                <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
                  <rootfiles>
                    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
                  </rootfiles>
                </container>"#,
            )
            .unwrap();

            zip.start_file("OEBPS/content.opf", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0"?>
                <package xmlns="http://www.idpf.org/2007/opf" version="3.0">
                  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
                    <dc:title>Dune Chronicles</dc:title>
                    <dc:creator>Frank Herbert</dc:creator>
                    <dc:language>en</dc:language>
                  </metadata>
                  <manifest>
                    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
                    <item id="css" href="styles/main.css" media-type="text/css"/>
                    <item id="cover-img" href="images/cover.png" media-type="image/png" properties="cover-image"/>
                    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
                  </manifest>
                  <spine>
                    <itemref idref="ch1"/>
                  </spine>
                </package>"#,
            )
            .unwrap();

            zip.start_file("OEBPS/nav.xhtml", opts).unwrap();
            zip.write_all(
                br#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
                  <nav epub:type="toc"><ol><li><a href="text/ch1.xhtml#intro">Chapter 1: Arrakis</a></li></ol></nav>
                </body></html>"#,
            )
            .unwrap();

            zip.start_file("OEBPS/styles/main.css", opts).unwrap();
            zip.write_all(b"p.lead { font-style: italic; text-indent: 1.5em; }")
                .unwrap();

            zip.start_file("OEBPS/text/ch1.xhtml", opts).unwrap();
            zip.write_all(
                br#"<html><head><link rel="stylesheet" href="../styles/main.css"/></head><body><h1 id="intro">Arrakis</h1><p class="lead">Desert planet.</p><script>evil()</script><img src="../images/cover.png"/></body></html>"#,
            )
            .unwrap();

            zip.start_file("OEBPS/images/cover.png", opts).unwrap();
            zip.write_all(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
                .unwrap();

            zip.finish().unwrap();
        }

        let doc = EpubDocument::open(tmp.path()).expect("open epub");
        assert_eq!(doc.format(), BookFormat::Epub);
        assert_eq!(doc.metadata().title, "Dune Chronicles");
        assert_eq!(doc.metadata().author, "Frank Herbert");
        assert_eq!(doc.sections().len(), 1);
        assert_eq!(doc.toc().len(), 1);
        assert_eq!(doc.toc()[0].label, "Chapter 1: Arrakis");
        assert_eq!(doc.toc()[0].href, "OEBPS/text/ch1.xhtml#intro");
        assert_eq!(doc.toc()[0].section_index, Some(0));

        let sec = doc.load_section_html(0).expect("load ch1");
        assert!(sec.html.contains("Desert planet."));
        assert!(!sec.html.contains("<script"));
        assert_eq!(sec.base_path, "OEBPS/text");
        assert_eq!(sec.stylesheets.len(), 1);
        assert!(sec.stylesheets[0].css.contains("font-style: italic"));

        let cover = doc.extract_cover().expect("cover").expect("some cover");
        assert_eq!(cover.mime_type, "image/png");
        assert_eq!(cover.data.len(), 8);
    }
}
