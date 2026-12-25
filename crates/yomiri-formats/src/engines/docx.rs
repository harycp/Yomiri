//! Native pure-Rust OOXML WordprocessingML (`.docx`) document engine backed by `zip` & `quick-xml`.
//!
//! Key guarantees:
//! - Extracts `docProps/core.xml` metadata and `docProps/thumbnail.*` cover.
//! - Resolves `_rels/.rels` dynamically and matches `local_name()` (Transitional & Strict OOXML).
//! - Resolves `styles.xml` (`basedOn` inheritance + `w:outlineLvl` + localized headings like `标题 1`).
//! - Supports `numbering.xml` lists, `footnotes.xml`/`endnotes.xml`, `mc:AlternateContent` guard,
//!   DrawingML + legacy VML images streamed via `load_asset()`, `w:ruby`, hyperlinks, bookmarks,
//!   and tables with `colspan`/`rowspan`/`thead`.
//! - Splits chapters by heading hierarchy and builds a clean nested TOC.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    sync::Mutex,
};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use zip::ZipArchive;

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    media_util::sniff_image_mime,
    sanitize::{
        decode_text_auto, escape_html, guess_mime_type, resolve_relative_path, sanitize_book_html,
        strip_html_to_plain_text,
    },
};

#[derive(Debug, Clone)]
struct DocxRel {
    target: String,
    external: bool,
}

#[derive(Debug, Clone, Default)]
struct DocxStyle {
    name: String,
    based_on: Option<String>,
    outline_lvl: Option<u8>,
    bold: Option<bool>,
    italic: Option<bool>,
    jc: Option<String>,
}

#[derive(Debug, Clone)]
struct HeadingMark {
    level: u8,
    id: String,
    label: String,
}

#[derive(Debug, Clone)]
struct HtmlBlock {
    html: String,
    heading: Option<HeadingMark>,
    page_break: bool,
    footnotes: Vec<i64>,
}

pub struct DocxDocument {
    archive: Mutex<ZipArchive<File>>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
    cover_entry: Option<String>,
}

impl DocxDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip DOCX tidak valid: {e}")))?;

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled DOCX")
            .to_string();

        // 1. Discover main parts from `_rels/.rels`
        let root_rels = read_zip_str(&mut archive, "_rels/.rels")
            .map(|xml| parse_rels_with_types(&xml, ""))
            .unwrap_or_default();

        let doc_path = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/officeDocument"))
            .map(|(_, _, target)| target.clone())
            .unwrap_or_else(|| "word/document.xml".to_string());
        let core_path = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/core-properties"))
            .map(|(_, _, target)| target.clone())
            .unwrap_or_else(|| "docProps/core.xml".to_string());
        let thumb_path = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/thumbnail"))
            .map(|(_, _, target)| target.clone())
            .or_else(|| find_zip_entry_ci(&mut archive, "docProps/thumbnail.jpeg"))
            .or_else(|| find_zip_entry_ci(&mut archive, "docProps/thumbnail.jpg"))
            .or_else(|| find_zip_entry_ci(&mut archive, "docProps/thumbnail.png"));

        let mut metadata = BookMetadata {
            title: fallback_title,
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };
        if let Ok(core_xml) = read_zip_str(&mut archive, &core_path) {
            parse_core_properties(&core_xml, &mut metadata);
        }

        // 2. Parse document relationships, styles, numbering, footnotes, endnotes
        let doc_dir = parent_dir(&doc_path);
        let doc_file = doc_path.rsplit('/').next().unwrap_or("document.xml");
        let doc_rels_path = if doc_dir.is_empty() {
            format!("_rels/{doc_file}.rels")
        } else {
            format!("{doc_dir}/_rels/{doc_file}.rels")
        };
        let rels = read_zip_str(&mut archive, &doc_rels_path)
            .map(|xml| parse_rels_map(&xml, &doc_dir))
            .unwrap_or_default();

        let styles = read_zip_str(&mut archive, &resolve_relative_path(&doc_dir, "styles.xml"))
            .map(|xml| parse_styles(&xml))
            .unwrap_or_default();
        let numbering = read_zip_str(
            &mut archive,
            &resolve_relative_path(&doc_dir, "numbering.xml"),
        )
        .map(|xml| parse_numbering(&xml))
        .unwrap_or_default();

        let footnotes = read_zip_str(
            &mut archive,
            &resolve_relative_path(&doc_dir, "footnotes.xml"),
        )
        .map(|xml| parse_notes_xml(&xml, "footnote"))
        .unwrap_or_default();
        let endnotes = read_zip_str(
            &mut archive,
            &resolve_relative_path(&doc_dir, "endnotes.xml"),
        )
        .map(|xml| parse_notes_xml(&xml, "endnote"))
        .unwrap_or_default();

        // 3. Parse main `word/document.xml` into semantic blocks
        let doc_xml = read_zip_str(&mut archive, &doc_path).map_err(|_| {
            YomiriError::ParseError(format!("Bagian utama DOCX tidak ditemukan: {doc_path}"))
        })?;

        let (blocks, first_media_image) =
            parse_document_blocks(&doc_xml, &rels, &styles, &numbering);

        // 4. Split blocks into chapters & build nested TOC
        let (sections, section_htmls, toc) =
            split_blocks_into_chapters(&blocks, &footnotes, &endnotes);

        metadata.page_count = u32::try_from(sections.len()).unwrap_or(0);
        let cover_entry = thumb_path.or(first_media_image);

        Ok(Self {
            archive: Mutex::new(archive),
            metadata,
            toc,
            sections,
            section_htmls,
            cover_entry,
        })
    }
}

impl BookDocument for DocxDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Docx
    }

    fn metadata(&self) -> &BookMetadata {
        &self.metadata
    }

    fn layout_mode(&self) -> LayoutMode {
        LayoutMode::Reflowable
    }

    fn toc(&self) -> &[TocNode] {
        &self.toc
    }

    fn sections(&self) -> &[SectionInfo] {
        &self.sections
    }

    fn load_section_html(&self, index: usize) -> YomiriResult<SectionPayload> {
        let html = self
            .section_htmls
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {index} out of bounds")))?;
        let href = self
            .sections
            .get(index)
            .map(|s| s.href.clone())
            .unwrap_or_else(|| format!("sec-{index:05}.html"));
        Ok(SectionPayload {
            index,
            href,
            html: html.clone(),
            base_path: String::new(),
            stylesheets: Vec::new(),
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let norm = path.trim_start_matches('/');
        let mut guard = self
            .archive
            .lock()
            .map_err(|_| YomiriError::IoError("DOCX archive mutex poisoned".into()))?;
        let data = read_zip_bytes_ci(&mut guard, norm)?;
        let mime = sniff_image_mime(&data)
            .unwrap_or_else(|| guess_mime_type(norm))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data,
        })
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "DOCX adalah dokumen reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(ref entry) = self.cover_entry else {
            return Ok(None);
        };
        let mut guard = self
            .archive
            .lock()
            .map_err(|_| YomiriError::IoError("DOCX archive mutex poisoned".into()))?;
        match read_zip_bytes_ci(&mut guard, entry) {
            Ok(data) if !data.is_empty() => {
                let mime = sniff_image_mime(&data)
                    .unwrap_or_else(|| guess_mime_type(entry))
                    .to_string();
                Ok(Some(AssetBytes {
                    mime_type: mime,
                    data,
                }))
            }
            _ => Ok(None),
        }
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let html = self
            .section_htmls
            .get(section)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {section} out of bounds")))?;
        Ok(strip_html_to_plain_text(html))
    }
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

fn find_zip_entry_ci(archive: &mut ZipArchive<File>, target: &str) -> Option<String> {
    let want = target.trim_start_matches('/').to_ascii_lowercase();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i)
            && entry.name().trim_start_matches('/').to_ascii_lowercase() == want
        {
            return Some(entry.name().to_string());
        }
    }
    None
}

fn read_zip_bytes_ci(archive: &mut ZipArchive<File>, path: &str) -> YomiriResult<Vec<u8>> {
    if let Ok(mut entry) = archive.by_name(path) {
        let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
        entry.read_to_end(&mut buf)?;
        return Ok(buf);
    }
    if let Some(real_name) = find_zip_entry_ci(archive, path) {
        let mut entry = archive
            .by_name(&real_name)
            .map_err(|e| YomiriError::NotFound(e.to_string()))?;
        let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
        entry.read_to_end(&mut buf)?;
        return Ok(buf);
    }
    Err(YomiriError::NotFound(format!(
        "Entri DOCX tidak ditemukan: {path}"
    )))
}

fn read_zip_str(archive: &mut ZipArchive<File>, path: &str) -> YomiriResult<String> {
    let bytes = read_zip_bytes_ci(archive, path)?;
    Ok(decode_text_auto(&bytes).0)
}

fn attr_local(e: &BytesStart<'_>, wanted: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        let local = attr.key.local_name();
        if local.as_ref().eq_ignore_ascii_case(wanted.as_bytes())
            && let Ok(val) = attr.unescape_value()
        {
            return Some(val.into_owned());
        }
    }
    None
}

fn parse_rels_with_types(xml: &str, base_dir: &str) -> Vec<(String, String, String)> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                let id = attr_local(&e, "Id").unwrap_or_default();
                let ty = attr_local(&e, "Type").unwrap_or_default();
                let target = attr_local(&e, "Target").unwrap_or_default();
                let mode = attr_local(&e, "TargetMode").unwrap_or_default();
                let resolved = if mode.eq_ignore_ascii_case("External") {
                    target
                } else {
                    resolve_relative_path(base_dir, &target)
                };
                out.push((id, ty, resolved));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn parse_rels_map(xml: &str, base_dir: &str) -> HashMap<String, DocxRel> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut map = HashMap::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                if let (Some(id), Some(target)) = (attr_local(&e, "Id"), attr_local(&e, "Target")) {
                    let external = attr_local(&e, "TargetMode")
                        .is_some_and(|m| m.eq_ignore_ascii_case("External"));
                    let resolved = if external {
                        target
                    } else {
                        resolve_relative_path(base_dir, &target)
                    };
                    map.insert(
                        id,
                        DocxRel {
                            target: resolved,
                            external,
                        },
                    );
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    map
}

fn parse_core_properties(xml: &str, metadata: &mut BookMetadata) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut tag = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                tag = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
            }
            Ok(Event::End(_)) => tag.clear(),
            Ok(Event::Text(t)) => {
                let v = t
                    .unescape()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if v.is_empty() {
                    continue;
                }
                match tag.as_str() {
                    "title" => metadata.title = v,
                    "creator" => metadata.author = v,
                    "description" => metadata.description = Some(v),
                    "subject" => metadata.subject = Some(v),
                    "language" => metadata.language = Some(v),
                    "created" | "modified" if metadata.published_at.is_none() => {
                        metadata.published_at = Some(v);
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn parse_styles(xml: &str) -> HashMap<String, DocxStyle> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut styles = HashMap::new();
    let mut cur_id: Option<String> = None;
    let mut cur = DocxStyle::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"style" {
                    cur_id = attr_local(&e, "styleId");
                    cur = DocxStyle::default();
                }
            }
            Ok(Event::Empty(e)) if cur_id.is_some() => match e.local_name().as_ref() {
                b"name" => {
                    if let Some(v) = attr_local(&e, "val") {
                        cur.name = v;
                    }
                }
                b"basedOn" => cur.based_on = attr_local(&e, "val"),
                b"outlineLvl" => {
                    if let Some(v) = attr_local(&e, "val").and_then(|s| s.parse::<u8>().ok())
                        && v <= 5
                    {
                        cur.outline_lvl = Some(v + 1);
                    }
                }
                b"b" => cur.bold = Some(parse_ooxml_bool(&e)),
                b"i" => cur.italic = Some(parse_ooxml_bool(&e)),
                b"jc" => cur.jc = attr_local(&e, "val"),
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == b"style" => {
                if let Some(id) = cur_id.take() {
                    styles.insert(id, std::mem::take(&mut cur));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    styles
}

fn parse_ooxml_bool(e: &BytesStart<'_>) -> bool {
    match attr_local(e, "val") {
        None => true,
        Some(v) => !matches!(
            v.to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "none"
        ),
    }
}

/// Maps `numId` -> map of `ilvl` -> `is_ordered`.
fn parse_numbering(xml: &str) -> HashMap<String, HashMap<u8, bool>> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut abs_levels: HashMap<String, HashMap<u8, bool>> = HashMap::new();
    let mut num_to_abs: HashMap<String, String> = HashMap::new();

    let mut cur_abs: Option<String> = None;
    let mut cur_lvl: Option<u8> = None;
    let mut cur_num: Option<String> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"abstractNum" => cur_abs = attr_local(&e, "abstractNumId"),
                b"lvl" => cur_lvl = attr_local(&e, "ilvl").and_then(|s| s.parse::<u8>().ok()),
                b"num" => cur_num = attr_local(&e, "numId"),
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"numFmt" => {
                    if let (Some(abs_id), Some(lvl), Some(fmt)) =
                        (&cur_abs, cur_lvl, attr_local(&e, "val"))
                    {
                        let ordered = !fmt.eq_ignore_ascii_case("bullet")
                            && !fmt.eq_ignore_ascii_case("none");
                        abs_levels
                            .entry(abs_id.clone())
                            .or_default()
                            .insert(lvl, ordered);
                    }
                }
                b"abstractNumId" => {
                    if let (Some(num_id), Some(abs_id)) = (&cur_num, attr_local(&e, "val")) {
                        num_to_abs.insert(num_id.clone(), abs_id);
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"abstractNum" => cur_abs = None,
                b"lvl" => cur_lvl = None,
                b"num" => cur_num = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    let mut out = HashMap::new();
    for (num_id, abs_id) in num_to_abs {
        if let Some(lvls) = abs_levels.get(&abs_id) {
            out.insert(num_id, lvls.clone());
        }
    }
    out
}

fn parse_notes_xml(xml: &str, elem_name: &str) -> HashMap<i64, String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = HashMap::new();
    let mut cur_id: Option<i64> = None;
    let mut cur_text = String::new();
    let mut in_text = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                if local.as_ref() == elem_name.as_bytes() {
                    let kind = attr_local(&e, "type").unwrap_or_default();
                    let id = attr_local(&e, "id").and_then(|s| s.parse::<i64>().ok());
                    if kind.is_empty() && id.is_some_and(|v| v > 0) {
                        cur_id = id;
                        cur_text.clear();
                    }
                } else if cur_id.is_some() && local.as_ref() == b"t" {
                    in_text = true;
                }
            }
            Ok(Event::Text(t)) if in_text && cur_id.is_some() => {
                if let Ok(s) = t.unescape() {
                    cur_text.push_str(&s);
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                if local.as_ref() == b"t" {
                    in_text = false;
                } else if local.as_ref() == b"p" && cur_id.is_some() && !cur_text.ends_with(' ') {
                    cur_text.push(' ');
                } else if local.as_ref() == elem_name.as_bytes()
                    && let Some(id) = cur_id.take()
                {
                    let cleaned = cur_text.trim().to_string();
                    if !cleaned.is_empty() {
                        out.insert(id, escape_html(&cleaned));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn resolve_heading_level(
    style_id: Option<&str>,
    direct_outline: Option<u8>,
    styles: &HashMap<String, DocxStyle>,
) -> Option<u8> {
    if let Some(lvl) = direct_outline {
        return Some(lvl.clamp(1, 6));
    }
    let mut cur = style_id;
    let mut seen = HashSet::new();
    while let Some(id) = cur {
        if !seen.insert(id) {
            break;
        }
        if let Some(lvl) = heading_level_from_name(id) {
            return Some(lvl);
        }
        let Some(st) = styles.get(id) else {
            break;
        };
        if let Some(lvl) = st.outline_lvl {
            return Some(lvl.clamp(1, 6));
        }
        if let Some(lvl) = heading_level_from_name(&st.name) {
            return Some(lvl);
        }
        cur = st.based_on.as_deref();
    }
    None
}

pub(crate) fn heading_level_from_name_pub(name: &str) -> Option<u8> {
    heading_level_from_name(name)
}

fn heading_level_from_name(name: &str) -> Option<u8> {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "title" || trimmed == "标题" {
        return Some(1);
    }
    if lower == "subtitle" || trimmed == "副标题" {
        return Some(2);
    }
    for prefix in ["heading ", "heading", "标题 ", "标题", "judul ", "judul"] {
        if let Some(rest) = lower
            .strip_prefix(prefix)
            .or_else(|| trimmed.strip_prefix(prefix))
            && let Ok(n) = rest.trim().parse::<u8>()
            && (1..=6).contains(&n)
        {
            return Some(n);
        }
    }
    None
}

#[derive(Default)]
struct RunProps {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    vert_align: Option<String>,
}

#[derive(Default)]
struct ParaState {
    style_id: Option<String>,
    outline_lvl: Option<u8>,
    jc: Option<String>,
    num_id: Option<String>,
    ilvl: Option<u8>,
    page_break_before: bool,
    inner_html: String,
    plain_text: String,
    footnotes: Vec<i64>,
}

#[derive(Default)]
struct TableCellData {
    html: String,
    colspan: usize,
    vmerge: Option<String>, // "restart" | "continue"
    is_header: bool,
}

#[derive(Default)]
struct TableRowData {
    cells: Vec<TableCellData>,
    is_header_row: bool,
}

fn parse_document_blocks(
    xml: &str,
    rels: &HashMap<String, DocxRel>,
    styles: &HashMap<String, DocxStyle>,
    numbering: &HashMap<String, HashMap<u8, bool>>,
) -> (Vec<HtmlBlock>, Option<String>) {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut blocks: Vec<HtmlBlock> = Vec::new();
    let mut first_image: Option<String> = None;

    // `mc:AlternateContent` stack: tracks depth of skipped Fallback/Choice
    let mut alt_stack: Vec<bool> = Vec::new(); // true if Choice was seen in current AlternateContent
    let mut skip_depth = 0usize;

    let mut heading_counter = 0usize;
    let mut open_list: Option<(String, bool)> = None; // (num_id, is_ordered)

    // Table state (supports top-level tables cleanly)
    let mut in_table = false;
    let mut table_rows: Vec<TableRowData> = Vec::new();
    let mut cur_row: Option<TableRowData> = None;
    let mut cur_cell: Option<TableCellData> = None;

    // Paragraph & run state
    let mut para: Option<ParaState> = None;
    let mut in_ppr = false;
    let mut in_rpr = false;
    let mut in_run = false;
    let mut run_props = RunProps::default();
    let mut run_buf = String::new();
    let mut in_text = false;
    let mut in_hyperlink = false;
    let mut in_ruby_rt = false;
    let mut in_ruby_base = false;
    let mut ruby_rt_buf = String::new();
    let mut ruby_base_buf = String::new();
    let mut in_ruby = false;
    let mut in_instr = false;

    let close_open_list = |open_list: &mut Option<(String, bool)>, blocks: &mut Vec<HtmlBlock>| {
        if let Some((_, ordered)) = open_list.take() {
            blocks.push(HtmlBlock {
                html: if ordered { "</ol>" } else { "</ul>" }.to_string(),
                heading: None,
                page_break: false,
                footnotes: Vec::new(),
            });
        }
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                if skip_depth > 0 {
                    skip_depth += 1;
                    buf.clear();
                    continue;
                }
                match local.as_ref() {
                    b"AlternateContent" => alt_stack.push(false),
                    b"Choice" if !alt_stack.is_empty() => {
                        if let Some(last) = alt_stack.last_mut() {
                            *last = true;
                        }
                    }
                    b"Fallback" if alt_stack.last().copied().unwrap_or(false) => {
                        skip_depth = 1;
                    }
                    b"tbl" if !in_table => {
                        close_open_list(&mut open_list, &mut blocks);
                        in_table = true;
                        table_rows.clear();
                    }
                    b"tr" if in_table => {
                        cur_row = Some(TableRowData::default());
                    }
                    b"tc" if cur_row.is_some() => {
                        cur_cell = Some(TableCellData {
                            colspan: 1,
                            ..TableCellData::default()
                        });
                    }
                    b"p" => {
                        para = Some(ParaState::default());
                    }
                    b"pPr" if para.is_some() => in_ppr = true,
                    b"r" if para.is_some() => {
                        in_run = true;
                        run_props = RunProps::default();
                        run_buf.clear();
                    }
                    b"rPr" if in_run => in_rpr = true,
                    b"t" if in_run => in_text = true,
                    b"instrText" => in_instr = true,
                    b"hyperlink" if para.is_some() => {
                        let href = attr_local(&e, "id")
                            .and_then(|rid| rels.get(&rid))
                            .filter(|r| r.external)
                            .map(|r| r.target.clone())
                            .or_else(|| attr_local(&e, "anchor").map(|a| format!("#{a}")));
                        if let (Some(p), Some(h)) = (para.as_mut(), href) {
                            p.inner_html
                                .push_str(&format!(r#"<a href="{}">"#, escape_html(&h)));
                            in_hyperlink = true;
                        }
                    }
                    b"ruby" if para.is_some() => {
                        in_ruby = true;
                        ruby_rt_buf.clear();
                        ruby_base_buf.clear();
                    }
                    b"rt" if in_ruby => in_ruby_rt = true,
                    b"rubyBase" if in_ruby => in_ruby_base = true,
                    b"bookmarkStart" if para.is_some() => {
                        if let Some(name) = attr_local(&e, "name")
                            && !name.starts_with('_')
                            && let Some(p) = para.as_mut()
                        {
                            p.inner_html
                                .push_str(&format!(r#"<span id="{}"></span>"#, escape_html(&name)));
                        }
                    }
                    b"blip" | b"imagedata" if para.is_some() => {
                        let rid = attr_local(&e, "embed")
                            .or_else(|| attr_local(&e, "id"))
                            .or_else(|| attr_local(&e, "link"));
                        if let Some(rid) = rid
                            && let Some(rel) = rels.get(&rid)
                            && !rel.external
                        {
                            if first_image.is_none() {
                                first_image = Some(rel.target.clone());
                            }
                            let img =
                                format!(r#"<img src="{}" alt="" />"#, escape_html(&rel.target));
                            if in_run {
                                run_buf.push_str(&img);
                            } else if let Some(p) = para.as_mut() {
                                p.inner_html.push_str(&img);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if skip_depth > 0 {
                    buf.clear();
                    continue;
                }
                let local = e.local_name();
                match local.as_ref() {
                    b"pStyle" if in_ppr => {
                        if let Some(p) = para.as_mut() {
                            p.style_id = attr_local(&e, "val");
                        }
                    }
                    b"outlineLvl" if in_ppr => {
                        if let (Some(p), Some(v)) = (
                            para.as_mut(),
                            attr_local(&e, "val").and_then(|s| s.parse::<u8>().ok()),
                        ) && v <= 5
                        {
                            p.outline_lvl = Some(v + 1);
                        }
                    }
                    b"jc" if in_ppr => {
                        if let Some(p) = para.as_mut() {
                            p.jc = attr_local(&e, "val");
                        }
                    }
                    b"numId" if in_ppr => {
                        if let Some(p) = para.as_mut() {
                            p.num_id = attr_local(&e, "val").filter(|v| v != "0");
                        }
                    }
                    b"ilvl" if in_ppr => {
                        if let Some(p) = para.as_mut() {
                            p.ilvl = attr_local(&e, "val").and_then(|v| v.parse::<u8>().ok());
                        }
                    }
                    b"pageBreakBefore" if in_ppr => {
                        if let Some(p) = para.as_mut() {
                            p.page_break_before = parse_ooxml_bool(&e);
                        }
                    }
                    b"tblHeader" => {
                        if let Some(r) = cur_row.as_mut() {
                            r.is_header_row = true;
                        }
                    }
                    b"gridSpan" => {
                        if let (Some(c), Some(n)) = (
                            cur_cell.as_mut(),
                            attr_local(&e, "val").and_then(|v| v.parse::<usize>().ok()),
                        ) {
                            c.colspan = n.max(1);
                        }
                    }
                    b"vMerge" => {
                        if let Some(c) = cur_cell.as_mut() {
                            c.vmerge = Some(
                                attr_local(&e, "val").unwrap_or_else(|| "continue".to_string()),
                            );
                        }
                    }
                    b"b" if in_rpr => run_props.bold = parse_ooxml_bool(&e),
                    b"i" if in_rpr => run_props.italic = parse_ooxml_bool(&e),
                    b"u" if in_rpr => run_props.underline = parse_ooxml_bool(&e),
                    b"strike" | b"dstrike" if in_rpr => run_props.strike = parse_ooxml_bool(&e),
                    b"vertAlign" if in_rpr => run_props.vert_align = attr_local(&e, "val"),
                    b"br" | b"cr" if in_run => {
                        let ty = attr_local(&e, "type").unwrap_or_default();
                        if ty.eq_ignore_ascii_case("page") {
                            if let Some(p) = para.as_mut() {
                                p.page_break_before = true;
                            }
                        } else {
                            run_buf.push_str("<br />");
                        }
                    }
                    b"tab" if in_run => {
                        run_buf.push_str("&#9;");
                        if let Some(p) = para.as_mut() {
                            p.plain_text.push(' ');
                        }
                    }
                    b"noBreakHyphen" if in_run => run_buf.push('\u{2011}'),
                    b"softHyphen" if in_run => run_buf.push('\u{00AD}'),
                    b"footnoteReference" | b"endnoteReference" if para.is_some() => {
                        if let Some(id) = attr_local(&e, "id").and_then(|v| v.parse::<i64>().ok())
                            && id > 0
                        {
                            run_buf.push_str(&format!(
                                r##"<sup><a href="#docx-fn-{id}" role="doc-noteref">[{id}]</a></sup>"##
                            ));
                            if let Some(p) = para.as_mut()
                                && !p.footnotes.contains(&id)
                            {
                                p.footnotes.push(id);
                            }
                        }
                    }
                    b"bookmarkStart" if para.is_some() => {
                        if let Some(name) = attr_local(&e, "name")
                            && !name.starts_with('_')
                            && let Some(p) = para.as_mut()
                        {
                            p.inner_html
                                .push_str(&format!(r#"<span id="{}"></span>"#, escape_html(&name)));
                        }
                    }
                    b"blip" | b"imagedata" if para.is_some() => {
                        let rid = attr_local(&e, "embed")
                            .or_else(|| attr_local(&e, "id"))
                            .or_else(|| attr_local(&e, "link"));
                        if let Some(rid) = rid
                            && let Some(rel) = rels.get(&rid)
                            && !rel.external
                        {
                            if first_image.is_none() {
                                first_image = Some(rel.target.clone());
                            }
                            let img =
                                format!(r#"<img src="{}" alt="" />"#, escape_html(&rel.target));
                            if in_run {
                                run_buf.push_str(&img);
                            } else if let Some(p) = para.as_mut() {
                                p.inner_html.push_str(&img);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if skip_depth == 0 && !in_instr && in_text => {
                if let Ok(s) = t.unescape() {
                    if in_ruby_rt {
                        ruby_rt_buf.push_str(&s);
                    } else if in_ruby_base {
                        ruby_base_buf.push_str(&s);
                        if let Some(p) = para.as_mut() {
                            p.plain_text.push_str(&s);
                        }
                    } else {
                        run_buf.push_str(&escape_html(&s));
                        if let Some(p) = para.as_mut() {
                            p.plain_text.push_str(&s);
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                if skip_depth > 0 {
                    skip_depth -= 1;
                    buf.clear();
                    continue;
                }
                match local.as_ref() {
                    b"AlternateContent" => {
                        alt_stack.pop();
                    }
                    b"pPr" => in_ppr = false,
                    b"rPr" => in_rpr = false,
                    b"t" => in_text = false,
                    b"instrText" => in_instr = false,
                    b"rt" => in_ruby_rt = false,
                    b"rubyBase" => in_ruby_base = false,
                    b"ruby" if in_ruby => {
                        in_ruby = false;
                        if let Some(p) = para.as_mut() {
                            p.inner_html.push_str(&format!(
                                "<ruby>{}<rt>{}</rt></ruby>",
                                escape_html(&ruby_base_buf),
                                escape_html(&ruby_rt_buf)
                            ));
                        }
                    }
                    b"hyperlink" if in_hyperlink => {
                        in_hyperlink = false;
                        if let Some(p) = para.as_mut() {
                            p.inner_html.push_str("</a>");
                        }
                    }
                    b"r" if in_run => {
                        in_run = false;
                        if !run_buf.is_empty()
                            && let Some(p) = para.as_mut()
                        {
                            let mut wrapped = std::mem::take(&mut run_buf);
                            if run_props.bold {
                                wrapped = format!("<strong>{wrapped}</strong>");
                            }
                            if run_props.italic {
                                wrapped = format!("<em>{wrapped}</em>");
                            }
                            if run_props.underline {
                                wrapped = format!("<u>{wrapped}</u>");
                            }
                            if run_props.strike {
                                wrapped = format!("<del>{wrapped}</del>");
                            }
                            match run_props.vert_align.as_deref() {
                                Some("superscript") => wrapped = format!("<sup>{wrapped}</sup>"),
                                Some("subscript") => wrapped = format!("<sub>{wrapped}</sub>"),
                                _ => {}
                            }
                            p.inner_html.push_str(&wrapped);
                        }
                    }
                    b"p" => {
                        if let Some(p) = para.take() {
                            let content = p.inner_html.trim().to_string();
                            if in_table {
                                if let Some(c) = cur_cell.as_mut()
                                    && !content.is_empty()
                                {
                                    c.html.push_str(&format!("<p>{content}</p>"));
                                }
                            } else if !content.is_empty() {
                                let heading_lvl = resolve_heading_level(
                                    p.style_id.as_deref(),
                                    p.outline_lvl,
                                    styles,
                                );
                                if let Some(lvl) = heading_lvl {
                                    close_open_list(&mut open_list, &mut blocks);
                                    heading_counter += 1;
                                    let id = format!("docx-h-{heading_counter}");
                                    let label = p.plain_text.trim().to_string();
                                    blocks.push(HtmlBlock {
                                        html: format!(r#"<h{lvl} id="{id}">{content}</h{lvl}>"#),
                                        heading: (!label.is_empty()).then_some(HeadingMark {
                                            level: lvl,
                                            id,
                                            label,
                                        }),
                                        page_break: p.page_break_before,
                                        footnotes: p.footnotes,
                                    });
                                } else if let Some(num_id) = p.num_id {
                                    let ilvl = p.ilvl.unwrap_or(0);
                                    let ordered = numbering
                                        .get(&num_id)
                                        .and_then(|m| m.get(&ilvl).copied())
                                        .unwrap_or(false);
                                    let need_new = open_list
                                        .as_ref()
                                        .is_none_or(|(id, ord)| id != &num_id || *ord != ordered);
                                    if need_new {
                                        close_open_list(&mut open_list, &mut blocks);
                                        blocks.push(HtmlBlock {
                                            html: if ordered { "<ol>" } else { "<ul>" }.to_string(),
                                            heading: None,
                                            page_break: p.page_break_before,
                                            footnotes: Vec::new(),
                                        });
                                        open_list = Some((num_id, ordered));
                                    }
                                    blocks.push(HtmlBlock {
                                        html: format!("<li>{content}</li>"),
                                        heading: None,
                                        page_break: false,
                                        footnotes: p.footnotes,
                                    });
                                } else {
                                    close_open_list(&mut open_list, &mut blocks);
                                    blocks.push(HtmlBlock {
                                        html: format!("<p>{content}</p>"),
                                        heading: None,
                                        page_break: p.page_break_before,
                                        footnotes: p.footnotes,
                                    });
                                }
                            }
                        }
                    }
                    b"tc" if in_table => {
                        if let (Some(row), Some(mut cell)) = (cur_row.as_mut(), cur_cell.take()) {
                            cell.is_header = row.is_header_row;
                            row.cells.push(cell);
                        }
                    }
                    b"tr" if in_table => {
                        if let Some(row) = cur_row.take()
                            && !row.cells.is_empty()
                        {
                            table_rows.push(row);
                        }
                    }
                    b"tbl" if in_table => {
                        in_table = false;
                        if !table_rows.is_empty() {
                            let html = render_docx_table(&table_rows);
                            blocks.push(HtmlBlock {
                                html,
                                heading: None,
                                page_break: false,
                                footnotes: Vec::new(),
                            });
                            table_rows.clear();
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    close_open_list(&mut open_list, &mut blocks);
    (blocks, first_image)
}

fn render_docx_table(rows: &[TableRowData]) -> String {
    let row_count = rows.len();
    let max_cols = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let mut rowspans = vec![vec![1usize; max_cols]; row_count];
    let mut skip = vec![vec![false; max_cols]; row_count];

    for c in 0..max_cols {
        let mut r = 0usize;
        while r < row_count {
            if let Some(cell) = rows[r].cells.get(c)
                && cell.vmerge.as_deref() == Some("restart")
            {
                let mut span = 1usize;
                while r + span < row_count {
                    if let Some(next_c) = rows[r + span].cells.get(c)
                        && next_c.vmerge.as_deref() == Some("continue")
                    {
                        skip[r + span][c] = true;
                        span += 1;
                    } else {
                        break;
                    }
                }
                rowspans[r][c] = span;
                r += span;
                continue;
            }
            r += 1;
        }
    }

    let mut html = String::from("<table><tbody>");
    for (r_idx, row) in rows.iter().enumerate() {
        html.push_str("<tr>");
        for (c_idx, cell) in row.cells.iter().enumerate() {
            if skip[r_idx][c_idx] {
                continue;
            }
            let tag = if cell.is_header { "th" } else { "td" };
            html.push('<');
            html.push_str(tag);
            if cell.colspan > 1 {
                html.push_str(&format!(r#" colspan="{}""#, cell.colspan));
            }
            if rowspans[r_idx][c_idx] > 1 {
                html.push_str(&format!(r#" rowspan="{}""#, rowspans[r_idx][c_idx]));
            }
            html.push('>');
            html.push_str(&cell.html);
            html.push_str("</");
            html.push_str(tag);
            html.push('>');
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html
}

fn split_blocks_into_chapters(
    blocks: &[HtmlBlock],
    footnotes: &HashMap<i64, String>,
    endnotes: &HashMap<i64, String>,
) -> (Vec<SectionInfo>, Vec<String>, Vec<TocNode>) {
    let min_heading = blocks
        .iter()
        .filter_map(|b| b.heading.as_ref().map(|h| h.level))
        .min();

    let mut sections: Vec<SectionInfo> = Vec::new();
    let mut section_htmls: Vec<String> = Vec::new();
    let mut heading_locations: Vec<(HeadingMark, usize)> = Vec::new();

    let mut cur_html = String::new();
    let mut cur_title: Option<String> = None;
    let mut cur_fns: Vec<i64> = Vec::new();

    let flush = |sections: &mut Vec<SectionInfo>,
                 section_htmls: &mut Vec<String>,
                 cur_html: &mut String,
                 cur_title: &mut Option<String>,
                 cur_fns: &mut Vec<i64>| {
        if cur_html.trim().is_empty() {
            return;
        }
        if !cur_fns.is_empty() {
            cur_html.push_str(r#"<section class="hr-footnotes"><hr /><ol>"#);
            for fn_id in cur_fns.drain(..) {
                if let Some(txt) = footnotes.get(&fn_id).or_else(|| endnotes.get(&fn_id)) {
                    cur_html.push_str(&format!(
                        r#"<li id="docx-fn-{fn_id}" role="doc-footnote">{txt}</li>"#
                    ));
                }
            }
            cur_html.push_str("</ol></section>");
        }
        let idx = sections.len();
        let clean = sanitize_book_html(cur_html);
        sections.push(SectionInfo {
            index: idx,
            id: format!("docx-sec-{idx}"),
            href: format!("sec-{idx:05}.html"),
            title: cur_title
                .take()
                .or_else(|| Some(format!("Bagian {}", idx + 1))),
            byte_size: clean.len() as u64,
        });
        section_htmls.push(clean);
        cur_html.clear();
    };

    const CHUNK_LIMIT: usize = 36_000;

    for blk in blocks {
        let should_split_heading = min_heading.is_some_and(|min_lvl| {
            blk.heading
                .as_ref()
                .is_some_and(|h| h.level == min_lvl && !cur_html.trim().is_empty())
        });
        let should_split_size = min_heading.is_none() && cur_html.len() >= CHUNK_LIMIT;
        if should_split_heading || (blk.page_break && cur_html.len() > 4000) || should_split_size {
            flush(
                &mut sections,
                &mut section_htmls,
                &mut cur_html,
                &mut cur_title,
                &mut cur_fns,
            );
        }

        let sec_idx = sections.len();
        if let Some(ref h) = blk.heading {
            if cur_title.is_none() {
                cur_title = Some(h.label.clone());
            }
            heading_locations.push((h.clone(), sec_idx));
        }
        cur_html.push_str(&blk.html);
        cur_html.push('\n');
        for &fn_id in &blk.footnotes {
            if !cur_fns.contains(&fn_id) {
                cur_fns.push(fn_id);
            }
        }
    }

    flush(
        &mut sections,
        &mut section_htmls,
        &mut cur_html,
        &mut cur_title,
        &mut cur_fns,
    );

    if sections.is_empty() {
        sections.push(SectionInfo {
            index: 0,
            id: "docx-sec-0".to_string(),
            href: "sec-00000.html".to_string(),
            title: Some("Dokumen".to_string()),
            byte_size: 7,
        });
        section_htmls.push("<p></p>".to_string());
    }

    // Build nested TOC from headings
    let toc = if heading_locations.is_empty() {
        sections
            .iter()
            .map(|s| TocNode {
                id: s.id.clone(),
                label: s
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Bagian {}", s.index + 1)),
                href: s.href.clone(),
                section_index: Some(s.index),
                children: Vec::new(),
            })
            .collect()
    } else {
        build_nested_toc(&heading_locations)
    };

    (sections, section_htmls, toc)
}

fn build_nested_toc(items: &[(HeadingMark, usize)]) -> Vec<TocNode> {
    let mut roots: Vec<TocNode> = Vec::new();
    let mut stack: Vec<(u8, TocNode)> = Vec::new();

    for (h, sec_idx) in items {
        let node = TocNode {
            id: h.id.clone(),
            label: h.label.clone(),
            href: format!("sec-{sec_idx:05}.html#{}", h.id),
            section_index: Some(*sec_idx),
            children: Vec::new(),
        };
        while let Some((top_lvl, _)) = stack.last() {
            if *top_lvl >= h.level {
                let (_, finished) = stack.pop().unwrap();
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    roots.push(finished);
                }
            } else {
                break;
            }
        }
        stack.push((h.level, node));
    }

    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn parses_docx_metadata_headings_tables_and_footnotes() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut zip = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("_rels/.rels", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
                <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
                </Relationships>"#,
            )
            .unwrap();
            zip.start_file("docProps/core.xml", opts).unwrap();
            zip.write_all(
                br#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
                <dc:title>Laporan Riset</dc:title><dc:creator>Andi</dc:creator></cp:coreProperties>"#,
            )
            .unwrap();
            zip.start_file("word/footnotes.xml", opts).unwrap();
            zip.write_all(
                br#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
                <w:footnote w:id="1"><w:p><w:r><w:t>Catatan kaki uji.</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", opts).unwrap();
            zip.write_all(
                br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
                <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Bab Pertama</w:t></w:r></w:p>
                <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Teks tebal</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>
                <w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Bab Kedua</w:t></w:r></w:p>
                <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Sel A</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
                </w:body></w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = DocxDocument::open(tmp.path()).expect("open docx");
        assert_eq!(doc.metadata().title, "Laporan Riset");
        assert_eq!(doc.metadata().author, "Andi");
        assert_eq!(doc.sections().len(), 2);
        assert_eq!(doc.toc().len(), 2);
        let s0 = doc.load_section_html(0).unwrap().html;
        assert!(s0.contains("<strong>Teks tebal</strong>"));
        assert!(s0.contains("Catatan kaki uji."));
        let s1 = doc.load_section_html(1).unwrap().html;
        assert!(s1.contains("<table>") && s1.contains("Sel A"));
    }
}
