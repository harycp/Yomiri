//! Native pure-Rust legacy binary PowerPoint (`.ppt`, MS-PPT / MS-CFB / MS-ODRAW) engine.
//!
//! Powered by pure-Rust `cfb` crate & shared `slide_svg.rs`:
//! - Detects encrypted `.ppt` (`CurrentUserAtom.headerToken == 0xF3D1C4DF` -> `EncryptedBook`).
//! - Walks incremental-save `UserEditAtom` (`0x0FF5`) -> `PersistDirectoryAtom` (`0x1772`) newest-first
//!   to build the authoritative `persist_id -> stream_offset` directory (avoiding stale edits).
//! - Parses `DocumentContainer` (`0x03E8`), `DocumentAtom` (`0x03E9`: master units `px = val / 6.0`),
//!   `SlideListWithTextContainer` (`0x0FF0`), `SlideContainer` (`0x03EE`), `NotesContainer` (`0x03F0`),
//!   OfficeArt shapes (`0xF004`, anchors `0xF010`, textboxes `0xF00D` with `TextCharsAtom` `0x0FA0` &
//!   `TextBytesAtom` `0x0FA8`), `Pictures` BLIP stream (`JPEG`/`PNG`/`DIB`), and `\x05SummaryInformation`.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Cursor, Read},
    path::Path,
};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    engines::slide_svg::{
        SlideAlign, SlideData, SlideElement, SlideParagraph, SlideShapeKind, SlideTextRun,
        extract_slide_plain_text, render_slide_svg,
    },
    media_util::{dib_to_bmp, sniff_image_mime},
};

const MASTER_UNITS_PER_PX: f32 = 6.0; // 576 master units/inch / 96 px/inch

const RT_DOCUMENT: u16 = 0x03E8;
const RT_DOCUMENT_ATOM: u16 = 0x03E9;
const RT_SLIDE: u16 = 0x03EE;
const RT_SLIDE_ATOM: u16 = 0x03EF;
const RT_NOTES: u16 = 0x03F0;
const RT_SLIDE_PERSIST_ATOM: u16 = 0x03F3;
const RT_PP_DRAWING: u16 = 0x040C;
const RT_TEXT_CHARS_ATOM: u16 = 0x0FA0;
const RT_TEXT_BYTES_ATOM: u16 = 0x0FA8;
const RT_SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
const RT_USER_EDIT_ATOM: u16 = 0x0FF5;
const RT_CURRENT_USER_ATOM: u16 = 0x0FF6;
const RT_PERSIST_DIR_ATOM: u16 = 0x1772;

// OfficeArt (Escher)
const OA_BSTORE_CONTAINER: u16 = 0xF001;
const OA_DG_CONTAINER: u16 = 0xF002;
const OA_SPGR_CONTAINER: u16 = 0xF003;
const OA_SP_CONTAINER: u16 = 0xF004;
const OA_FBSE: u16 = 0xF007;
const OA_FOPT: u16 = 0xF00B;
const OA_CLIENT_TEXTBOX: u16 = 0xF00D;
const OA_CLIENT_ANCHOR: u16 = 0xF010;

pub struct PptDocument {
    width_px: f32,
    height_px: f32,
    slides: Vec<SlideData>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
}

impl PptDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let raw = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled PowerPoint")
            .to_string();
        Self::from_bytes(&raw, fallback_title)
    }

    pub fn from_bytes(raw: &[u8], fallback_title: String) -> YomiriResult<Self> {
        let mut comp = cfb::CompoundFile::open(Cursor::new(raw))
            .map_err(|e| YomiriError::ParseError(format!("Kontainer CFB PPT tidak valid: {e}")))?;

        // Check `Current User` for encryption + offset to latest UserEditAtom
        let current_user = read_cfb_stream_ci(&mut comp, "Current User");
        let mut latest_edit_offset: Option<usize> = None;
        if let Some(cu_bytes) = current_user
            && cu_bytes.len() >= 24
        {
            let rec_type = u16::from_le_bytes([cu_bytes[2], cu_bytes[3]]);
            if rec_type == RT_CURRENT_USER_ATOM {
                let header_token =
                    u32::from_le_bytes([cu_bytes[12], cu_bytes[13], cu_bytes[14], cu_bytes[15]]);
                if header_token == 0xF3D1_C4DF {
                    return Err(YomiriError::EncryptedBook(
                        "Berkas PowerPoint (.ppt) terkunci password".to_string(),
                    ));
                }
                latest_edit_offset = Some(u32::from_le_bytes([
                    cu_bytes[16],
                    cu_bytes[17],
                    cu_bytes[18],
                    cu_bytes[19],
                ]) as usize);
            }
        }

        let ppt_stream = read_cfb_stream_ci(&mut comp, "PowerPoint Document").ok_or_else(|| {
            YomiriError::ParseError("Stream 'PowerPoint Document' tidak ditemukan".to_string())
        })?;
        let pictures_stream = read_cfb_stream_ci(&mut comp, "Pictures").unwrap_or_default();

        // Parse optional SummaryInformation metadata
        let mut metadata = BookMetadata {
            title: fallback_title,
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };
        if let Some(sum_bytes) = read_cfb_stream_ci(&mut comp, "\x05SummaryInformation") {
            parse_ole_summary_info(&sum_bytes, &mut metadata);
        }

        // Build authoritative PersistDirectory by walking UserEditAtom chain newest-first
        let mut persist_dir: HashMap<u32, usize> = HashMap::new();
        let mut doc_persist_id: Option<u32> = None;

        if let Some(mut edit_off) = latest_edit_offset {
            let mut visited = HashSet::new();
            while edit_off + 8 <= ppt_stream.len() && visited.insert(edit_off) {
                let (_, rec_type, rec_len) = read_ppt_hdr(&ppt_stream, edit_off);
                if rec_type != RT_USER_EDIT_ATOM || edit_off + 8 + 20 > ppt_stream.len() {
                    break;
                }
                let payload =
                    &ppt_stream[edit_off + 8..(edit_off + 8 + rec_len).min(ppt_stream.len())];
                let offset_last_edit = read_u32_le(payload, 8).unwrap_or(0) as usize;
                let offset_persist_dir = read_u32_le(payload, 12).unwrap_or(0) as usize;
                if doc_persist_id.is_none() {
                    doc_persist_id = read_u32_le(payload, 16);
                }
                parse_persist_dir_at(&ppt_stream, offset_persist_dir, &mut persist_dir);
                if offset_last_edit == 0 {
                    break;
                }
                edit_off = offset_last_edit;
            }
        }

        // Locate DocumentContainer (via PersistDirectory or scan fallback)
        let doc_slice = doc_persist_id
            .and_then(|id| persist_dir.get(&id).copied())
            .and_then(|off| slice_record_payload(&ppt_stream, off, RT_DOCUMENT))
            .or_else(|| find_first_record_payload(&ppt_stream, RT_DOCUMENT));

        let mut width_px = 960.0f32;
        let mut height_px = 720.0f32;
        let mut picture_offsets: Vec<usize> = Vec::new(); // 1-based pib -> offset in Pictures stream
        let mut slide_entries: Vec<(u32, Vec<String>)> = Vec::new(); // (persist_id, fallback_texts)
        let mut notes_by_id: HashMap<u32, String> = HashMap::new();

        if let Some(doc_payload) = doc_slice {
            parse_document_container(
                doc_payload,
                &mut width_px,
                &mut height_px,
                &mut picture_offsets,
                &mut slide_entries,
            );
        }

        // Extract NotesContainer text indexed by persist ID
        for (&pid, &off) in &persist_dir {
            if let Some(notes_payload) = slice_record_payload(&ppt_stream, off, RT_NOTES) {
                let mut texts = Vec::new();
                collect_all_text_atoms(notes_payload, &mut texts);
                let joined = texts.join("\n").trim().to_string();
                if !joined.is_empty() {
                    notes_by_id.insert(pid, joined);
                }
            }
        }

        // Build SlideData per slide
        let mut slides: Vec<SlideData> = Vec::new();
        for (persist_id, fallback_texts) in &slide_entries {
            let mut slide = SlideData::default();
            if let Some(&off) = persist_dir.get(persist_id)
                && let Some(slide_payload) = slice_record_payload(&ppt_stream, off, RT_SLIDE)
            {
                let mut notes_ref = 0u32;
                parse_slide_container(
                    slide_payload,
                    &pictures_stream,
                    &picture_offsets,
                    width_px,
                    height_px,
                    &mut slide,
                    &mut notes_ref,
                );
                if notes_ref != 0
                    && let Some(n) = notes_by_id.get(&notes_ref)
                {
                    slide.notes = Some(n.clone());
                }
            }

            // If SlideContainer had no embedded OfficeArt textbox text, fall back to SlideListWithText atoms!
            let has_text = slide.elements.iter().any(
                |e| matches!(e, SlideElement::Shape { paragraphs, .. } if !paragraphs.is_empty()),
            );
            if !has_text && !fallback_texts.is_empty() {
                for (i, text) in fallback_texts.iter().enumerate() {
                    let is_title = i == 0;
                    let y = if is_title {
                        height_px * 0.08
                    } else {
                        height_px * 0.26 + ((i - 1) as f32) * (height_px * 0.18)
                    };
                    let h = if is_title {
                        height_px * 0.16
                    } else {
                        height_px * 0.55
                    };
                    if is_title && slide.title.is_none() {
                        slide.title = Some(text.lines().next().unwrap_or(text).trim().to_string());
                    }
                    let paras =
                        text_to_paragraphs(text, if is_title { 32.0 } else { 18.0 }, is_title);
                    slide.elements.push(SlideElement::Shape {
                        x: width_px * 0.06,
                        y,
                        w: width_px * 0.88,
                        h,
                        kind: SlideShapeKind::Rect,
                        fill: None,
                        stroke: None,
                        rotation_deg: 0.0,
                        paragraphs: paras,
                    });
                }
            }

            if slide.title.is_none()
                && let Some(first_line) = fallback_texts
                    .first()
                    .and_then(|s| s.lines().next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                slide.title = Some(first_line.to_string());
            }

            slides.push(slide);
        }

        // Ultimate fallback if SlideListWithText was missing: scan top-level text atoms
        if slides.is_empty() {
            let mut texts = Vec::new();
            collect_all_text_atoms(&ppt_stream, &mut texts);
            if texts.is_empty() {
                return Err(YomiriError::ParseError(
                    "Tidak ada slide atau teks ditemukan di dalam berkas PPT".to_string(),
                ));
            }
            let mut slide = SlideData {
                title: Some(
                    texts[0]
                        .lines()
                        .next()
                        .unwrap_or("Slide 1")
                        .trim()
                        .to_string(),
                ),
                ..SlideData::default()
            };
            let joined = texts.join("\n\n");
            slide.elements.push(SlideElement::Shape {
                x: width_px * 0.06,
                y: height_px * 0.08,
                w: width_px * 0.88,
                h: height_px * 0.84,
                kind: SlideShapeKind::Rect,
                fill: None,
                stroke: None,
                rotation_deg: 0.0,
                paragraphs: text_to_paragraphs(&joined, 18.0, false),
            });
            slides.push(slide);
        }

        let sections: Vec<SectionInfo> = slides
            .iter()
            .enumerate()
            .map(|(idx, s)| SectionInfo {
                index: idx,
                id: format!("ppt-slide-{idx}"),
                href: format!("slide-{idx}"),
                title: Some(
                    s.title
                        .clone()
                        .unwrap_or_else(|| format!("Slide {}", idx + 1)),
                ),
                byte_size: 0,
            })
            .collect();
        let toc: Vec<TocNode> = sections
            .iter()
            .map(|sec| TocNode {
                id: format!("ppt-toc-{}", sec.index),
                label: sec
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Slide {}", sec.index + 1)),
                href: sec.href.clone(),
                section_index: Some(sec.index),
                children: Vec::new(),
            })
            .collect();

        metadata.page_count = u32::try_from(slides.len()).unwrap_or(0);

        Ok(Self {
            width_px,
            height_px,
            slides,
            metadata,
            toc,
            sections,
        })
    }
}

impl BookDocument for PptDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Ppt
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
            "PPT menggunakan render_fixed_page (vector SVG)".to_string(),
        ))
    }

    fn load_asset(&self, _path: &str) -> YomiriResult<AssetBytes> {
        Err(YomiriError::NotFound(
            "Slide PPT menyematkan aset langsung ke SVG".to_string(),
        ))
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        let slide = self
            .slides
            .get(page)
            .ok_or_else(|| YomiriError::NotFound(format!("Slide PPT {page} di luar batas")))?;
        let svg = render_slide_svg(slide, page, self.width_px, self.height_px);
        Ok(RenderedPage {
            page_index: page,
            width: self.width_px.round() as u32,
            height: self.height_px.round() as u32,
            mime_type: "image/svg+xml".to_string(),
            image_bytes: svg.into_bytes(),
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        if let Ok(slide0) = self.render_fixed_page(0, 1.0) {
            return Ok(Some(AssetBytes {
                mime_type: slide0.mime_type,
                data: slide0.image_bytes,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let slide = self
            .slides
            .get(section)
            .ok_or_else(|| YomiriError::NotFound(format!("Slide PPT {section} di luar batas")))?;
        Ok(extract_slide_plain_text(slide))
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        vec![
            (
                self.width_px.round().max(1.0) as u32,
                self.height_px.round().max(1.0) as u32,
            );
            self.slides.len()
        ]
    }

    fn section_notes(&self, index: usize) -> Option<String> {
        self.slides.get(index).and_then(|s| s.notes.clone())
    }
}

fn read_cfb_stream_ci(comp: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let want = name.to_ascii_lowercase();
    let matched_path: Option<String> = comp
        .walk()
        .find(|e| e.is_stream() && e.name().to_ascii_lowercase() == want)
        .map(|e| e.path().to_string_lossy().to_string());
    let path = matched_path?;
    let mut stream = comp.open_stream(&path).ok()?;
    let mut out = Vec::new();
    stream.read_to_end(&mut out).ok()?;
    Some(out)
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

fn read_ppt_hdr(stream: &[u8], off: usize) -> (u16, u16, usize) {
    let ver_inst = u16::from_le_bytes([stream[off], stream[off + 1]]);
    let rec_type = u16::from_le_bytes([stream[off + 2], stream[off + 3]]);
    let rec_len = u32::from_le_bytes([
        stream[off + 4],
        stream[off + 5],
        stream[off + 6],
        stream[off + 7],
    ]) as usize;
    (ver_inst, rec_type, rec_len)
}

fn slice_record_payload(stream: &[u8], off: usize, expected_type: u16) -> Option<&[u8]> {
    if off + 8 > stream.len() {
        return None;
    }
    let (_, rec_type, rec_len) = read_ppt_hdr(stream, off);
    if rec_type != expected_type {
        return None;
    }
    let end = off
        .saturating_add(8)
        .saturating_add(rec_len)
        .min(stream.len());
    Some(&stream[off + 8..end])
}

fn find_first_record_payload(stream: &[u8], target_type: u16) -> Option<&[u8]> {
    let mut pos = 0usize;
    while pos + 8 <= stream.len() {
        let (_, rec_type, rec_len) = read_ppt_hdr(stream, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(stream.len());
        if rec_type == target_type {
            return Some(&stream[pos + 8..end]);
        }
        pos = end.max(pos + 8);
    }
    None
}

fn parse_persist_dir_at(stream: &[u8], off: usize, dir: &mut HashMap<u32, usize>) {
    let Some(payload) = slice_record_payload(stream, off, RT_PERSIST_DIR_ATOM) else {
        return;
    };
    let mut pos = 0usize;
    while pos + 4 <= payload.len() {
        let header = read_u32_le(payload, pos).unwrap_or(0);
        pos += 4;
        let first_id = header & 0x000F_FFFF;
        let count = (header >> 20) as usize;
        for i in 0..count {
            let Some(rec_off) = read_u32_le(payload, pos) else {
                break;
            };
            pos += 4;
            // Newest-first walk: keep first seen offset for each persistId
            dir.entry(first_id + i as u32).or_insert(rec_off as usize);
        }
    }
}

fn parse_document_container(
    payload: &[u8],
    width_px: &mut f32,
    height_px: &mut f32,
    picture_offsets: &mut Vec<usize>,
    slide_entries: &mut Vec<(u32, Vec<String>)>,
) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (ver_inst, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        let rec_inst = ver_inst >> 4;
        let is_container = (ver_inst & 0x0F) == 0x0F;

        match rec_type {
            RT_DOCUMENT_ATOM if body.len() >= 8 => {
                let w_mu = read_u32_le(body, 0).unwrap_or(5760) as f32;
                let h_mu = read_u32_le(body, 4).unwrap_or(4320) as f32;
                if w_mu > 100.0 && h_mu > 100.0 {
                    *width_px = w_mu / MASTER_UNITS_PER_PX;
                    *height_px = h_mu / MASTER_UNITS_PER_PX;
                }
            }
            RT_SLIDE_LIST_WITH_TEXT if rec_inst == 0 => {
                parse_slide_list_with_text(body, slide_entries);
            }
            OA_BSTORE_CONTAINER => {
                parse_bstore_container(body, picture_offsets);
            }
            _ if is_container => {
                parse_document_container(body, width_px, height_px, picture_offsets, slide_entries);
            }
            _ => {}
        }
        pos = end.max(pos + 8);
    }
}

fn parse_bstore_container(payload: &[u8], picture_offsets: &mut Vec<usize>) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (_, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        if rec_type == OA_FBSE && body.len() >= 32 {
            let fo_delay = read_u32_le(body, 28).unwrap_or(u32::MAX) as usize;
            picture_offsets.push(fo_delay);
        }
        pos = end.max(pos + 8);
    }
}

fn parse_slide_list_with_text(payload: &[u8], out: &mut Vec<(u32, Vec<String>)>) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (_, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        match rec_type {
            RT_SLIDE_PERSIST_ATOM if body.len() >= 4 => {
                let pid = read_u32_le(body, 0).unwrap_or(0);
                out.push((pid, Vec::new()));
            }
            RT_TEXT_CHARS_ATOM => {
                let s = decode_ppt_utf16le(body);
                if !s.trim().is_empty()
                    && let Some((_, texts)) = out.last_mut()
                {
                    texts.push(s);
                }
            }
            RT_TEXT_BYTES_ATOM => {
                let s = encoding_rs::WINDOWS_1252
                    .decode_without_bom_handling(body)
                    .0
                    .replace('\r', "\n");
                if !s.trim().is_empty()
                    && let Some((_, texts)) = out.last_mut()
                {
                    texts.push(s);
                }
            }
            _ => {}
        }
        pos = end.max(pos + 8);
    }
}

fn parse_slide_container(
    payload: &[u8],
    pictures_stream: &[u8],
    picture_offsets: &[usize],
    slide_w: f32,
    slide_h: f32,
    slide: &mut SlideData,
    notes_ref: &mut u32,
) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (_, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        match rec_type {
            RT_SLIDE_ATOM if body.len() >= 20 => {
                *notes_ref = read_u32_le(body, 16).unwrap_or(0);
            }
            RT_PP_DRAWING => {
                parse_escher_tree(
                    body,
                    pictures_stream,
                    picture_offsets,
                    slide_w,
                    slide_h,
                    slide,
                );
            }
            _ => {}
        }
        pos = end.max(pos + 8);
    }
}

fn parse_escher_tree(
    payload: &[u8],
    pictures_stream: &[u8],
    picture_offsets: &[usize],
    slide_w: f32,
    slide_h: f32,
    slide: &mut SlideData,
) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (ver_inst, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        let is_container = (ver_inst & 0x0F) == 0x0F;
        match rec_type {
            OA_SP_CONTAINER => {
                parse_escher_shape(
                    body,
                    pictures_stream,
                    picture_offsets,
                    slide_w,
                    slide_h,
                    slide,
                );
            }
            OA_DG_CONTAINER | OA_SPGR_CONTAINER => {
                parse_escher_tree(
                    body,
                    pictures_stream,
                    picture_offsets,
                    slide_w,
                    slide_h,
                    slide,
                );
            }
            _ if is_container => {
                parse_escher_tree(
                    body,
                    pictures_stream,
                    picture_offsets,
                    slide_w,
                    slide_h,
                    slide,
                );
            }
            _ => {}
        }
        pos = end.max(pos + 8);
    }
}

fn parse_escher_shape(
    payload: &[u8],
    pictures_stream: &[u8],
    picture_offsets: &[usize],
    slide_w: f32,
    slide_h: f32,
    slide: &mut SlideData,
) {
    let mut anchor: Option<(f32, f32, f32, f32)> = None;
    let mut pib: Option<usize> = None;
    let mut fill: Option<String> = None;
    let mut texts: Vec<String> = Vec::new();

    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (ver_inst, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];

        match rec_type {
            OA_CLIENT_ANCHOR => {
                if body.len() == 8 {
                    let top = i16::from_le_bytes([body[0], body[1]]) as f32 / MASTER_UNITS_PER_PX;
                    let left = i16::from_le_bytes([body[2], body[3]]) as f32 / MASTER_UNITS_PER_PX;
                    let bottom =
                        i16::from_le_bytes([body[4], body[5]]) as f32 / MASTER_UNITS_PER_PX;
                    let right = i16::from_le_bytes([body[6], body[7]]) as f32 / MASTER_UNITS_PER_PX;
                    anchor = Some((left, top, (right - left).max(1.0), (bottom - top).max(1.0)));
                } else if body.len() >= 16 {
                    let left = i32::from_le_bytes(body[0..4].try_into().unwrap()) as f32
                        / MASTER_UNITS_PER_PX;
                    let top = i32::from_le_bytes(body[4..8].try_into().unwrap()) as f32
                        / MASTER_UNITS_PER_PX;
                    let right = i32::from_le_bytes(body[8..12].try_into().unwrap()) as f32
                        / MASTER_UNITS_PER_PX;
                    let bottom = i32::from_le_bytes(body[12..16].try_into().unwrap()) as f32
                        / MASTER_UNITS_PER_PX;
                    anchor = Some((left, top, (right - left).max(1.0), (bottom - top).max(1.0)));
                }
            }
            OA_FOPT => {
                let count = usize::from(ver_inst >> 4);
                for i in 0..count {
                    let off = i * 6;
                    if off + 6 > body.len() {
                        break;
                    }
                    let prop_id = u16::from_le_bytes([body[off], body[off + 1]]) & 0x3FFF;
                    let val = read_u32_le(body, off + 2).unwrap_or(0);
                    match prop_id {
                        0x0104 if val >= 1 => pib = Some(val as usize),
                        0x0181 => {
                            let r = (val & 0xFF) as u8;
                            let g = ((val >> 8) & 0xFF) as u8;
                            let b = ((val >> 16) & 0xFF) as u8;
                            if (val >> 24) == 0 {
                                fill = Some(format!("#{r:02x}{g:02x}{b:02x}"));
                            }
                        }
                        _ => {}
                    }
                }
            }
            OA_CLIENT_TEXTBOX => {
                collect_all_text_atoms(body, &mut texts);
            }
            _ => {}
        }
        pos = end.max(pos + 8);
    }

    let (x, y, w, h) = anchor.unwrap_or((
        slide_w * 0.06,
        slide_h * 0.08,
        slide_w * 0.88,
        slide_h * 0.25,
    ));

    if let Some(pib_1) = pib
        && let Some(&pic_off) = picture_offsets.get(pib_1 - 1)
        && let Some((mime, data)) = extract_picture_blip(pictures_stream, pic_off)
    {
        slide.elements.push(SlideElement::Image {
            x,
            y,
            w,
            h,
            mime,
            data,
            rotation_deg: 0.0,
        });
        return;
    }

    if !texts.is_empty() {
        let joined = texts.join("\n");
        let is_title = slide.title.is_none() && y < slide_h * 0.25;
        if is_title {
            slide.title = Some(joined.lines().next().unwrap_or(&joined).trim().to_string());
        }
        slide.elements.push(SlideElement::Shape {
            x,
            y,
            w,
            h,
            kind: SlideShapeKind::Rect,
            fill,
            stroke: None,
            rotation_deg: 0.0,
            paragraphs: text_to_paragraphs(&joined, if is_title { 30.0 } else { 18.0 }, is_title),
        });
    }
}

fn extract_picture_blip(stream: &[u8], off: usize) -> Option<(String, Vec<u8>)> {
    if off + 8 > stream.len() {
        return None;
    }
    let (ver_inst, rec_type, rec_len) = read_ppt_hdr(stream, off);
    let end = off
        .saturating_add(8)
        .saturating_add(rec_len)
        .min(stream.len());
    let body = &stream[off + 8..end];
    let rec_inst = ver_inst >> 4;
    let uid_skip = match rec_type {
        0xF01D => {
            if rec_inst == 0x46B || rec_inst == 0x6E3 {
                33
            } else {
                17
            }
        }
        0xF01E => {
            if rec_inst == 0x6E1 {
                33
            } else {
                17
            }
        }
        0xF01F => {
            if rec_inst == 0x7A9 {
                33
            } else {
                17
            }
        }
        _ => return None,
    };
    if uid_skip >= body.len() {
        return None;
    }
    let raw = &body[uid_skip..];
    match rec_type {
        0xF01D => Some(("image/jpeg".to_string(), raw.to_vec())),
        0xF01E => Some(("image/png".to_string(), raw.to_vec())),
        0xF01F => dib_to_bmp(raw).map(|bmp| ("image/bmp".to_string(), bmp)),
        _ => sniff_image_mime(raw).map(|m| (m.to_string(), raw.to_vec())),
    }
}

fn collect_all_text_atoms(payload: &[u8], out: &mut Vec<String>) {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let (ver_inst, rec_type, rec_len) = read_ppt_hdr(payload, pos);
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(payload.len());
        let body = &payload[pos + 8..end];
        let is_container = (ver_inst & 0x0F) == 0x0F;
        match rec_type {
            RT_TEXT_CHARS_ATOM => {
                let s = decode_ppt_utf16le(body);
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
            RT_TEXT_BYTES_ATOM => {
                let s = encoding_rs::WINDOWS_1252
                    .decode_without_bom_handling(body)
                    .0
                    .replace('\r', "\n");
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
            _ if is_container => collect_all_text_atoms(body, out),
            _ => {}
        }
        pos = end.max(pos + 8);
    }
}

fn decode_ppt_utf16le(bytes: &[u8]) -> String {
    let even = bytes.len() & !1;
    encoding_rs::UTF_16LE
        .decode_without_bom_handling(&bytes[..even])
        .0
        .replace('\r', "\n")
}

fn text_to_paragraphs(text: &str, font_size: f32, bold: bool) -> Vec<SlideParagraph> {
    text.split('\n')
        .map(|line| SlideParagraph {
            align: SlideAlign::Left,
            bullet: None,
            runs: vec![SlideTextRun {
                text: line.to_string(),
                font_size_px: font_size,
                bold,
                color: "#1c1c1e".to_string(),
                ..SlideTextRun::default()
            }],
        })
        .collect()
}

pub(crate) fn parse_ole_summary_info(bytes: &[u8], metadata: &mut BookMetadata) {
    if bytes.len() < 48 {
        return;
    }
    let sec_off = read_u32_le(bytes, 44).unwrap_or(0) as usize;
    if sec_off + 8 > bytes.len() {
        return;
    }
    let prop_count = read_u32_le(bytes, sec_off + 4).unwrap_or(0).min(64) as usize;
    for i in 0..prop_count {
        let entry_off = sec_off + 8 + i * 8;
        let Some(prop_id) = read_u32_le(bytes, entry_off) else {
            break;
        };
        let Some(rel_off) = read_u32_le(bytes, entry_off + 4).map(|v| v as usize) else {
            break;
        };
        let val_off = sec_off.saturating_add(rel_off);
        if val_off + 8 > bytes.len() {
            continue;
        }
        let vt = read_u32_le(bytes, val_off).unwrap_or(0);
        let len = read_u32_le(bytes, val_off + 4).unwrap_or(0) as usize;
        let s = if vt == 30 && val_off + 8 + len <= bytes.len() {
            let raw = &bytes[val_off + 8..val_off + 8 + len];
            let trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
            encoding_rs::WINDOWS_1252
                .decode_without_bom_handling(trimmed)
                .0
                .trim()
                .to_string()
        } else if vt == 31 && val_off + 8 + len * 2 <= bytes.len() {
            let raw = &bytes[val_off + 8..val_off + 8 + len * 2];
            encoding_rs::UTF_16LE
                .decode_without_bom_handling(raw)
                .0
                .trim_matches('\0')
                .trim()
                .to_string()
        } else {
            continue;
        };
        if s.is_empty() {
            continue;
        }
        match prop_id {
            2 => metadata.title = s,
            3 => metadata.subject = Some(s),
            4 => metadata.author = s,
            6 => metadata.description = Some(s),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn push_rec(out: &mut Vec<u8>, ver_inst: u16, rec_type: u16, body: &[u8]) {
        out.extend_from_slice(&ver_inst.to_le_bytes());
        out.extend_from_slice(&rec_type.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
    }

    #[test]
    fn opens_synthetic_cfb_ppt_and_renders_svg_slide() {
        let mut ppt_stream = Vec::new();
        // Build DocumentContainer at offset 0
        let mut slwt = Vec::new();
        let mut spa = vec![0u8; 20];
        spa[0..4].copy_from_slice(&2u32.to_le_bytes());
        push_rec(&mut slwt, 0x0000, RT_SLIDE_PERSIST_ATOM, &spa);
        let text_utf16: Vec<u8> = "Judul Presentasi PPT"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        push_rec(&mut slwt, 0x0000, RT_TEXT_CHARS_ATOM, &text_utf16);

        let mut doc_body = Vec::new();
        let mut doc_atom = vec![0u8; 40];
        doc_atom[0..4].copy_from_slice(&5760u32.to_le_bytes());
        doc_atom[4..8].copy_from_slice(&4320u32.to_le_bytes());
        push_rec(&mut doc_body, 0x0001, RT_DOCUMENT_ATOM, &doc_atom);
        push_rec(&mut doc_body, 0x000F, RT_SLIDE_LIST_WITH_TEXT, &slwt);
        push_rec(&mut ppt_stream, 0x000F, RT_DOCUMENT, &doc_body);

        let mut cfb_buf = Cursor::new(Vec::new());
        {
            let mut comp = cfb::CompoundFile::create(&mut cfb_buf).unwrap();
            let mut s = comp.create_stream("/PowerPoint Document").unwrap();
            s.write_all(&ppt_stream).unwrap();
        }

        let doc = PptDocument::from_bytes(cfb_buf.get_ref(), "Fallback PPT".into())
            .expect("open synthetic ppt");
        assert_eq!(doc.sections().len(), 1);
        assert_eq!(doc.toc()[0].label, "Judul Presentasi PPT");
        let page = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(page.width, 960);
        assert_eq!(page.height, 720);
        let svg = String::from_utf8(page.image_bytes).unwrap();
        assert!(svg.contains("Judul Presentasi PPT"));
    }
}
