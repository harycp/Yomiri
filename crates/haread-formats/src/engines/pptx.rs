//! Native pure-Rust OOXML PowerPoint (`.pptx`, ECMA-376) presentation engine.
//!
//! Key guarantees:
//! - Extracts `docProps/core.xml` metadata and `docProps/thumbnail.*` cover.
//! - Follows canonical `<p:sldIdLst>` slide ordering (never alphabetical filename sort).
//! - Resolves Theme color scheme (`theme1.xml`) and SlideLayout placeholder geometry inheritance.
//! - Supports shapes, fills/strokes, images (`<p:pic>`), tables (`<a:tbl>`), bullets, alignment,
//!   `<mc:AlternateContent>` fallback guard, and **Speaker Notes** (`notesSlides/notesSlideN.xml`).
//! - Builds TOC from actual slide titles (not synthetic `"Slide 1..N"`), renders crisp selectable
//!   SVG slides via shared `slide_svg.rs`, and indexes slide + notes text for search.

use std::{collections::HashMap, fs::File, io::Read, path::Path, sync::Mutex};

use haread_models::{
    BookFormat, BookMetadata, HareadError, HareadResult, LayoutMode, SectionInfo, TocNode,
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use zip::ZipArchive;

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    engines::slide_svg::{
        SlideAlign, SlideData, SlideElement, SlideParagraph, SlideShapeKind, SlideTableCell,
        SlideTextRun, extract_slide_plain_text, render_slide_svg,
    },
    media_util::sniff_image_mime,
    sanitize::{decode_text_auto, guess_mime_type, resolve_relative_path},
};

const EMU_PER_PX: f32 = 9525.0; // 914400 EMU / 96 px

#[derive(Debug, Clone)]
struct SlideRef {
    slide_path: String,
    notes_path: Option<String>,
    layout_path: Option<String>,
}

pub struct PptxDocument {
    archive: Mutex<ZipArchive<File>>,
    width_px: f32,
    height_px: f32,
    slide_refs: Vec<SlideRef>,
    theme_colors: HashMap<String, String>,
    slides_cache: Mutex<HashMap<usize, SlideData>>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cover_entry: Option<String>,
}

impl PptxDocument {
    pub fn open(path: &Path) -> HareadResult<Self> {
        let file = File::open(path).map_err(|e| HareadError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| HareadError::ParseError(format!("Arsip PPTX tidak valid: {e}")))?;

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Presentation")
            .to_string();

        let root_rels = read_zip_str_ci(&mut archive, "_rels/.rels")
            .map(|xml| parse_rels(&xml, ""))
            .unwrap_or_default();

        let pres_path = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/officeDocument"))
            .map(|(_, _, t)| t.clone())
            .unwrap_or_else(|| "ppt/presentation.xml".to_string());
        let core_path = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/core-properties"))
            .map(|(_, _, t)| t.clone())
            .unwrap_or_else(|| "docProps/core.xml".to_string());
        let cover_entry = root_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/thumbnail"))
            .map(|(_, _, t)| t.clone())
            .or_else(|| find_entry_ci(&mut archive, "docProps/thumbnail.jpeg"))
            .or_else(|| find_entry_ci(&mut archive, "docProps/thumbnail.png"));

        let mut metadata = BookMetadata {
            title: fallback_title,
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };
        if let Ok(core_xml) = read_zip_str_ci(&mut archive, &core_path) {
            parse_pptx_core_props(&core_xml, &mut metadata);
        }

        let pres_xml = read_zip_str_ci(&mut archive, &pres_path)?;
        let pres_dir = parent_dir(&pres_path);
        let pres_file = pres_path.rsplit('/').next().unwrap_or("presentation.xml");
        let pres_rels_path = if pres_dir.is_empty() {
            format!("_rels/{pres_file}.rels")
        } else {
            format!("{pres_dir}/_rels/{pres_file}.rels")
        };
        let pres_rels = read_zip_str_ci(&mut archive, &pres_rels_path)
            .map(|xml| parse_rels(&xml, &pres_dir))
            .unwrap_or_default();
        let pres_rel_map: HashMap<String, String> = pres_rels
            .iter()
            .map(|(id, _, target)| (id.clone(), target.clone()))
            .collect();

        // Parse theme colors (first theme found)
        let theme_colors = pres_rels
            .iter()
            .find(|(_, ty, _)| ty.ends_with("/theme"))
            .map(|(_, _, t)| t.clone())
            .or_else(|| find_entry_ci(&mut archive, "ppt/theme/theme1.xml"))
            .and_then(|p| read_zip_str_ci(&mut archive, &p).ok())
            .map(|xml| parse_theme_colors(&xml))
            .unwrap_or_default();

        let (width_px, height_px, slide_rids) = parse_presentation_xml(&pres_xml);
        let mut slide_refs: Vec<SlideRef> = Vec::new();
        for rid in slide_rids {
            if let Some(slide_path) = pres_rel_map.get(&rid) {
                let s_dir = parent_dir(slide_path);
                let s_file = slide_path.rsplit('/').next().unwrap_or("");
                let s_rels_path = if s_dir.is_empty() {
                    format!("_rels/{s_file}.rels")
                } else {
                    format!("{s_dir}/_rels/{s_file}.rels")
                };
                let s_rels = read_zip_str_ci(&mut archive, &s_rels_path)
                    .map(|xml| parse_rels(&xml, &s_dir))
                    .unwrap_or_default();
                let notes_path = s_rels
                    .iter()
                    .find(|(_, ty, _)| ty.ends_with("/notesSlide"))
                    .map(|(_, _, t)| t.clone());
                let layout_path = s_rels
                    .iter()
                    .find(|(_, ty, _)| ty.ends_with("/slideLayout"))
                    .map(|(_, _, t)| t.clone());
                slide_refs.push(SlideRef {
                    slide_path: slide_path.clone(),
                    notes_path,
                    layout_path,
                });
            }
        }

        if slide_refs.is_empty() {
            return Err(HareadError::ParseError(
                "Tidak ada slide ditemukan di dalam PPTX".to_string(),
            ));
        }

        // Quick scan of slide titles for TOC
        let mut sections = Vec::with_capacity(slide_refs.len());
        let mut toc = Vec::with_capacity(slide_refs.len());
        for (idx, sref) in slide_refs.iter().enumerate() {
            let title = read_zip_str_ci(&mut archive, &sref.slide_path)
                .ok()
                .and_then(|xml| sniff_slide_title(&xml))
                .unwrap_or_else(|| format!("Slide {}", idx + 1));
            sections.push(SectionInfo {
                index: idx,
                id: format!("pptx-slide-{idx}"),
                href: sref.slide_path.clone(),
                title: Some(title.clone()),
                byte_size: 0,
            });
            toc.push(TocNode {
                id: format!("pptx-toc-{idx}"),
                label: title,
                href: sref.slide_path.clone(),
                section_index: Some(idx),
                children: Vec::new(),
            });
        }

        metadata.page_count = u32::try_from(slide_refs.len()).unwrap_or(0);

        Ok(Self {
            archive: Mutex::new(archive),
            width_px,
            height_px,
            slide_refs,
            theme_colors,
            slides_cache: Mutex::new(HashMap::new()),
            metadata,
            toc,
            sections,
            cover_entry,
        })
    }

    fn load_slide_data(&self, index: usize) -> HareadResult<SlideData> {
        if let Ok(guard) = self.slides_cache.lock()
            && let Some(cached) = guard.get(&index)
        {
            return Ok(cached.clone());
        }

        let sref = self
            .slide_refs
            .get(index)
            .ok_or_else(|| HareadError::NotFound(format!("Slide {index} di luar batas")))?;

        let mut arch = self
            .archive
            .lock()
            .map_err(|_| HareadError::IoError("PPTX archive mutex poisoned".into()))?;

        let slide_xml = read_zip_str_ci(&mut arch, &sref.slide_path)?;
        let s_dir = parent_dir(&sref.slide_path);
        let s_file = sref.slide_path.rsplit('/').next().unwrap_or("");
        let s_rels_path = if s_dir.is_empty() {
            format!("_rels/{s_file}.rels")
        } else {
            format!("{s_dir}/_rels/{s_file}.rels")
        };
        let s_rels: HashMap<String, String> = read_zip_str_ci(&mut arch, &s_rels_path)
            .map(|xml| {
                parse_rels(&xml, &s_dir)
                    .into_iter()
                    .map(|(id, _, t)| (id, t))
                    .collect()
            })
            .unwrap_or_default();

        // Parse placeholder geometries from SlideLayout if available
        let layout_phs: HashMap<String, (f32, f32, f32, f32)> = sref
            .layout_path
            .as_deref()
            .and_then(|p| read_zip_str_ci(&mut arch, p).ok())
            .map(|xml| parse_layout_placeholders(&xml))
            .unwrap_or_default();

        let notes = sref
            .notes_path
            .as_deref()
            .and_then(|p| read_zip_str_ci(&mut arch, p).ok())
            .and_then(|xml| extract_notes_slide_text(&xml));

        let mut slide = parse_slide_xml(
            &slide_xml,
            &s_rels,
            &layout_phs,
            &self.theme_colors,
            self.width_px,
            self.height_px,
            &mut arch,
        );
        slide.notes = notes;

        drop(arch);
        if let Ok(mut guard) = self.slides_cache.lock() {
            guard.insert(index, slide.clone());
        }
        Ok(slide)
    }
}

impl BookDocument for PptxDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Pptx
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

    fn load_section_html(&self, _index: usize) -> HareadResult<SectionPayload> {
        Err(HareadError::UnsupportedFormat(
            "PPTX menggunakan render_fixed_page (vector SVG)".to_string(),
        ))
    }

    fn load_asset(&self, path: &str) -> HareadResult<AssetBytes> {
        let mut guard = self
            .archive
            .lock()
            .map_err(|_| HareadError::IoError("PPTX archive mutex poisoned".into()))?;
        let data = read_zip_bytes_ci(&mut guard, path)?;
        let mime = sniff_image_mime(&data)
            .unwrap_or_else(|| guess_mime_type(path))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data,
        })
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> HareadResult<RenderedPage> {
        let slide = self.load_slide_data(page)?;
        let svg = render_slide_svg(&slide, page, self.width_px, self.height_px);
        Ok(RenderedPage {
            page_index: page,
            width: self.width_px.round() as u32,
            height: self.height_px.round() as u32,
            mime_type: "image/svg+xml".to_string(),
            image_bytes: svg.into_bytes(),
        })
    }

    fn extract_cover(&self) -> HareadResult<Option<AssetBytes>> {
        if let Some(ref c) = self.cover_entry
            && let Ok(asset) = self.load_asset(c)
        {
            return Ok(Some(asset));
        }
        if let Ok(slide0) = self.render_fixed_page(0, 1.0) {
            return Ok(Some(AssetBytes {
                mime_type: slide0.mime_type,
                data: slide0.image_bytes,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> HareadResult<String> {
        let slide = self.load_slide_data(section)?;
        Ok(extract_slide_plain_text(&slide))
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        vec![
            (
                self.width_px.round().max(1.0) as u32,
                self.height_px.round().max(1.0) as u32,
            );
            self.slide_refs.len()
        ]
    }

    fn section_notes(&self, index: usize) -> Option<String> {
        self.load_slide_data(index).ok().and_then(|s| s.notes)
    }
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => String::new(),
    }
}

fn find_entry_ci(archive: &mut ZipArchive<File>, target: &str) -> Option<String> {
    let want = target.trim_start_matches('/').to_ascii_lowercase();
    for i in 0..archive.len() {
        if let Ok(e) = archive.by_index(i)
            && e.name().trim_start_matches('/').to_ascii_lowercase() == want
        {
            return Some(e.name().to_string());
        }
    }
    None
}

fn read_zip_bytes_ci(archive: &mut ZipArchive<File>, path: &str) -> HareadResult<Vec<u8>> {
    let clean = path.trim_start_matches('/');
    if let Ok(mut e) = archive.by_name(clean) {
        let mut buf = Vec::with_capacity(usize::try_from(e.size()).unwrap_or(0));
        e.read_to_end(&mut buf)?;
        return Ok(buf);
    }
    let Some(real) = find_entry_ci(archive, clean) else {
        return Err(HareadError::NotFound(format!(
            "Entri PPTX tidak ditemukan: {path}"
        )));
    };
    let mut e = archive
        .by_name(&real)
        .map_err(|err| HareadError::NotFound(err.to_string()))?;
    let mut buf = Vec::with_capacity(usize::try_from(e.size()).unwrap_or(0));
    e.read_to_end(&mut buf)?;
    Ok(buf)
}

fn read_zip_str_ci(archive: &mut ZipArchive<File>, path: &str) -> HareadResult<String> {
    let bytes = read_zip_bytes_ci(archive, path)?;
    Ok(decode_text_auto(&bytes).0)
}

fn attr_local(e: &BytesStart<'_>, name: &str) -> Option<String> {
    for a in e.attributes().flatten() {
        if a.key
            .local_name()
            .as_ref()
            .eq_ignore_ascii_case(name.as_bytes())
            && let Ok(v) = a.unescape_value()
        {
            return Some(v.into_owned());
        }
    }
    None
}

fn parse_rels(xml: &str, base_dir: &str) -> Vec<(String, String, String)> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                let id = attr_local(&e, "Id").unwrap_or_default();
                let ty = attr_local(&e, "Type").unwrap_or_default();
                let target = attr_local(&e, "Target").unwrap_or_default();
                let ext = attr_local(&e, "TargetMode")
                    .is_some_and(|m| m.eq_ignore_ascii_case("External"));
                let resolved = if ext {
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

fn parse_pptx_core_props(xml: &str, meta: &mut BookMetadata) {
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
                    "title" => meta.title = v,
                    "creator" => meta.author = v,
                    "description" => meta.description = Some(v),
                    "subject" => meta.subject = Some(v),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn parse_presentation_xml(xml: &str) -> (f32, f32, Vec<String>) {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut w_px = 960.0f32;
    let mut h_px = 540.0f32;
    let mut rids = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                b"sldSz" => {
                    if let (Some(cx), Some(cy)) = (
                        attr_local(&e, "cx").and_then(|s| s.parse::<f32>().ok()),
                        attr_local(&e, "cy").and_then(|s| s.parse::<f32>().ok()),
                    ) && cx > 0.0
                        && cy > 0.0
                    {
                        w_px = cx / EMU_PER_PX;
                        h_px = cy / EMU_PER_PX;
                    }
                }
                b"sldId" => {
                    if let Some(rid) = attr_local(&e, "id")
                        && !rid.chars().all(|c| c.is_ascii_digit())
                    {
                        rids.push(rid);
                    } else {
                        for a in e.attributes().flatten() {
                            if a.key.as_ref().ends_with(b":id")
                                && let Ok(v) = a.unescape_value()
                            {
                                rids.push(v.into_owned());
                                break;
                            }
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    (w_px, h_px, rids)
}

fn parse_theme_colors(xml: &str) -> HashMap<String, String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut colors = HashMap::new();
    let mut in_scheme = false;
    let mut slot = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if local == "clrScheme" {
                    in_scheme = true;
                } else if in_scheme && slot.is_empty() {
                    slot = local;
                }
            }
            Ok(Event::Empty(e)) if in_scheme && !slot.is_empty() => {
                if let Some(val) = attr_local(&e, "lastClr").or_else(|| attr_local(&e, "val"))
                    && val.len() == 6
                    && val.chars().all(|c| c.is_ascii_hexdigit())
                {
                    colors.insert(slot.clone(), format!("#{val}"));
                }
            }
            Ok(Event::End(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if local == "clrScheme" {
                    in_scheme = false;
                } else if local == slot {
                    slot.clear();
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    // Common alias mappings
    if let Some(c) = colors.get("lt1").cloned() {
        colors.entry("bg1".into()).or_insert(c);
    }
    if let Some(c) = colors.get("dk1").cloned() {
        colors.entry("tx1".into()).or_insert(c);
    }
    if let Some(c) = colors.get("lt2").cloned() {
        colors.entry("bg2".into()).or_insert(c);
    }
    if let Some(c) = colors.get("dk2").cloned() {
        colors.entry("tx2".into()).or_insert(c);
    }
    colors
}

fn sniff_slide_title(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut in_sp = false;
    let mut is_title_ph = false;
    let mut in_t = false;
    let mut title = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"sp" => {
                    in_sp = true;
                    is_title_ph = false;
                    title.clear();
                }
                b"t" if in_sp && is_title_ph => in_t = true,
                _ => {}
            },
            Ok(Event::Empty(e)) if in_sp && e.local_name().as_ref() == b"ph" => {
                let ty = attr_local(&e, "type").unwrap_or_default();
                if matches!(ty.as_str(), "title" | "ctrTitle") {
                    is_title_ph = true;
                }
            }
            Ok(Event::Text(t)) if in_t => {
                if let Ok(s) = t.unescape() {
                    title.push_str(&s);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_t = false,
                b"sp" => {
                    if is_title_ph && !title.trim().is_empty() {
                        return Some(title.trim().to_string());
                    }
                    in_sp = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    None
}

fn parse_layout_placeholders(xml: &str) -> HashMap<String, (f32, f32, f32, f32)> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut map = HashMap::new();
    let mut in_sp = false;
    let mut ph_key: Option<String> = None;
    let mut off = (0.0f32, 0.0f32);
    let mut ext = (0.0f32, 0.0f32);

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"sp" => {
                in_sp = true;
                ph_key = None;
                off = (0.0, 0.0);
                ext = (0.0, 0.0);
            }
            Ok(Event::Empty(e)) if in_sp => match e.local_name().as_ref() {
                b"ph" => {
                    let ty = attr_local(&e, "type").unwrap_or_else(|| "body".to_string());
                    let idx = attr_local(&e, "idx").unwrap_or_default();
                    ph_key = Some(if idx.is_empty() {
                        ty
                    } else {
                        format!("{ty}:{idx}")
                    });
                }
                b"off" => {
                    off.0 = attr_local(&e, "x")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0)
                        / EMU_PER_PX;
                    off.1 = attr_local(&e, "y")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0)
                        / EMU_PER_PX;
                }
                b"ext" => {
                    ext.0 = attr_local(&e, "cx")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0)
                        / EMU_PER_PX;
                    ext.1 = attr_local(&e, "cy")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0)
                        / EMU_PER_PX;
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == b"sp" => {
                if let Some(k) = ph_key.take()
                    && ext.0 > 1.0
                    && ext.1 > 1.0
                {
                    map.insert(k, (off.0, off.1, ext.0, ext.1));
                }
                in_sp = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    map
}

fn extract_notes_slide_text(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut in_sp = false;
    let mut is_body_ph = false;
    let mut in_t = false;
    let mut lines: Vec<String> = Vec::new();
    let mut cur_line = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"sp" => {
                    in_sp = true;
                    is_body_ph = false;
                }
                b"p" if in_sp && is_body_ph => cur_line.clear(),
                b"t" if in_sp && is_body_ph => in_t = true,
                _ => {}
            },
            Ok(Event::Empty(e)) if in_sp && e.local_name().as_ref() == b"ph" => {
                if attr_local(&e, "type").as_deref() == Some("body") {
                    is_body_ph = true;
                }
            }
            Ok(Event::Text(t)) if in_t => {
                if let Ok(s) = t.unescape() {
                    cur_line.push_str(&s);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_t = false,
                b"p" if in_sp && is_body_ph => {
                    let trimmed = cur_line.trim();
                    if !trimmed.is_empty() {
                        lines.push(trimmed.to_string());
                    }
                    cur_line.clear();
                }
                b"sp" => {
                    in_sp = false;
                    is_body_ph = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

fn resolve_ooxml_color(
    tag_local: &[u8],
    e: &BytesStart<'_>,
    theme: &HashMap<String, String>,
) -> Option<String> {
    match tag_local {
        b"srgbClr" => attr_local(e, "val")
            .filter(|v| v.len() == 6)
            .map(|v| format!("#{v}")),
        b"schemeClr" => attr_local(e, "val").and_then(|v| theme.get(&v).cloned()),
        _ => None,
    }
}

#[derive(Default)]
struct ActiveShape {
    ph_type: Option<String>,
    ph_idx: Option<String>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    has_xfrm: bool,
    rot_deg: f32,
    kind: Option<SlideShapeKind>,
    fill: Option<String>,
    stroke_color: Option<String>,
    stroke_width: f32,
    paragraphs: Vec<SlideParagraph>,
}

fn parse_slide_xml(
    xml: &str,
    rels: &HashMap<String, String>,
    layout_phs: &HashMap<String, (f32, f32, f32, f32)>,
    theme: &HashMap<String, String>,
    slide_w: f32,
    slide_h: f32,
    archive: &mut ZipArchive<File>,
) -> SlideData {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut slide = SlideData::default();
    if let Some(bg) = theme.get("bg1") {
        slide.background_color = bg.clone();
    }

    let mut alt_stack: Vec<bool> = Vec::new();
    let mut skip_depth = 0usize;

    let mut in_bg = false;
    let mut cur_sp: Option<ActiveShape> = None;
    let mut in_sp_pr = false;
    let mut in_ln = false;
    let mut in_solid_fill = false;
    let mut in_tx_body = false;
    let mut cur_para: Option<SlideParagraph> = None;
    let mut cur_run: Option<SlideTextRun> = None;
    let mut in_rpr = false;
    let mut in_t = false;

    // Picture state
    let mut in_pic = false;
    let mut pic_rid: Option<String> = None;
    let mut pic_box = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);

    // Table state
    let mut in_tbl = false;
    let mut tbl_box = (40.0f32, 100.0f32, slide_w - 80.0, slide_h - 160.0);
    let mut tbl_rows: Vec<Vec<SlideTableCell>> = Vec::new();
    let mut cur_row: Vec<SlideTableCell> = Vec::new();
    let mut cur_tc: Option<SlideTableCell> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if skip_depth > 0 {
                    skip_depth += 1;
                    buf.clear();
                    continue;
                }
                let local = e.local_name();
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
                    b"bg" => in_bg = true,
                    b"sp" | b"cxnSp" if !in_tbl => {
                        cur_sp = Some(ActiveShape {
                            kind: Some(if local.as_ref() == b"cxnSp" {
                                SlideShapeKind::Line
                            } else {
                                SlideShapeKind::Rect
                            }),
                            stroke_width: 1.0,
                            ..ActiveShape::default()
                        });
                    }
                    b"pic" if !in_tbl => {
                        in_pic = true;
                        pic_rid = None;
                        pic_box = (0.0, 0.0, 0.0, 0.0, 0.0);
                    }
                    b"tbl" => {
                        in_tbl = true;
                        tbl_rows.clear();
                    }
                    b"tr" if in_tbl => cur_row.clear(),
                    b"tc" if in_tbl => {
                        cur_tc = Some(SlideTableCell {
                            colspan: attr_local(&e, "gridSpan")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1),
                            rowspan: attr_local(&e, "rowSpan")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1),
                            ..SlideTableCell::default()
                        });
                    }
                    b"spPr" if cur_sp.is_some() || in_pic => in_sp_pr = true,
                    b"ln" if in_sp_pr => {
                        in_ln = true;
                        if let Some(sp) = cur_sp.as_mut()
                            && let Some(w) = attr_local(&e, "w").and_then(|s| s.parse::<f32>().ok())
                        {
                            sp.stroke_width = (w / EMU_PER_PX).max(0.75);
                        }
                    }
                    b"solidFill" => in_solid_fill = true,
                    b"xfrm" => {
                        if let Some(rot) = attr_local(&e, "rot").and_then(|s| s.parse::<f32>().ok())
                        {
                            let deg = rot / 60000.0;
                            if let Some(sp) = cur_sp.as_mut() {
                                sp.rot_deg = deg;
                            } else if in_pic {
                                pic_box.4 = deg;
                            }
                        }
                    }
                    b"txBody" if cur_sp.is_some() => in_tx_body = true,
                    b"p" if in_tx_body => cur_para = Some(SlideParagraph::default()),
                    b"pPr" if cur_para.is_some() => {
                        if let Some(p) = cur_para.as_mut()
                            && let Some(algn) = attr_local(&e, "algn")
                        {
                            p.align = match algn.as_str() {
                                "ctr" => SlideAlign::Center,
                                "r" => SlideAlign::Right,
                                _ => SlideAlign::Left,
                            };
                        }
                    }
                    b"r" if cur_para.is_some() => {
                        let default_fs = cur_sp
                            .as_ref()
                            .and_then(|s| s.ph_type.as_deref())
                            .map(|t| match t {
                                "title" | "ctrTitle" => 34.0,
                                "subTitle" => 22.0,
                                _ => 18.0,
                            })
                            .unwrap_or(16.0);
                        cur_run = Some(SlideTextRun {
                            font_size_px: default_fs,
                            color: theme
                                .get("tx1")
                                .cloned()
                                .unwrap_or_else(|| "#1c1c1e".to_string()),
                            ..SlideTextRun::default()
                        });
                    }
                    b"rPr" if cur_run.is_some() => {
                        in_rpr = true;
                        apply_rpr_attrs(&e, cur_run.as_mut().unwrap());
                    }
                    b"t" if cur_run.is_some() || cur_tc.is_some() => in_t = true,
                    b"srgbClr" | b"schemeClr" => {
                        if let Some(col) = resolve_ooxml_color(local.as_ref(), &e, theme) {
                            apply_color_context(
                                &col,
                                in_bg,
                                in_rpr,
                                in_ln,
                                in_solid_fill,
                                &mut slide,
                                cur_sp.as_mut(),
                                cur_run.as_mut(),
                            );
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
                    b"ph" if cur_sp.is_some() => {
                        if let Some(sp) = cur_sp.as_mut() {
                            sp.ph_type = attr_local(&e, "type");
                            sp.ph_idx = attr_local(&e, "idx");
                        }
                    }
                    b"prstGeom" if in_sp_pr => {
                        if let (Some(sp), Some(prst)) = (cur_sp.as_mut(), attr_local(&e, "prst")) {
                            sp.kind = Some(match prst.as_str() {
                                "roundRect" => SlideShapeKind::RoundRect,
                                "ellipse" => SlideShapeKind::Ellipse,
                                "line" | "straightConnector1" => SlideShapeKind::Line,
                                _ => SlideShapeKind::Rect,
                            });
                        }
                    }
                    b"off" => {
                        let x = attr_local(&e, "x")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0)
                            / EMU_PER_PX;
                        let y = attr_local(&e, "y")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0)
                            / EMU_PER_PX;
                        if let Some(sp) = cur_sp.as_mut() {
                            sp.x = x;
                            sp.y = y;
                            sp.has_xfrm = true;
                        } else if in_pic {
                            pic_box.0 = x;
                            pic_box.1 = y;
                        } else if !in_tbl {
                            tbl_box.0 = x;
                            tbl_box.1 = y;
                        }
                    }
                    b"ext" => {
                        let w = attr_local(&e, "cx")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0)
                            / EMU_PER_PX;
                        let h = attr_local(&e, "cy")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0)
                            / EMU_PER_PX;
                        if let Some(sp) = cur_sp.as_mut() {
                            sp.w = w;
                            sp.h = h;
                        } else if in_pic {
                            pic_box.2 = w;
                            pic_box.3 = h;
                        } else if !in_tbl {
                            tbl_box.2 = w;
                            tbl_box.3 = h;
                        }
                    }
                    b"blip" => {
                        let rid = attr_local(&e, "embed").or_else(|| attr_local(&e, "link"));
                        if in_pic {
                            pic_rid = rid;
                        } else if in_bg
                            && let Some(r) = rid
                            && let Some(target) = rels.get(&r)
                            && let Ok(bytes) = read_zip_bytes_ci(archive, target)
                        {
                            let mime = sniff_image_mime(&bytes)
                                .unwrap_or_else(|| guess_mime_type(target))
                                .to_string();
                            slide.background_image = Some((mime, bytes));
                        }
                    }
                    b"buChar" if cur_para.is_some() => {
                        if let Some(p) = cur_para.as_mut() {
                            p.bullet = attr_local(&e, "char");
                        }
                    }
                    b"buAutoNum" if cur_para.is_some() => {
                        if let Some(p) = cur_para.as_mut() {
                            p.bullet = Some("•".to_string());
                        }
                    }
                    b"pPr" if cur_para.is_some() => {
                        if let Some(p) = cur_para.as_mut()
                            && let Some(algn) = attr_local(&e, "algn")
                        {
                            p.align = match algn.as_str() {
                                "ctr" => SlideAlign::Center,
                                "r" => SlideAlign::Right,
                                _ => SlideAlign::Left,
                            };
                        }
                    }
                    b"rPr" if cur_run.is_some() => {
                        apply_rpr_attrs(&e, cur_run.as_mut().unwrap());
                    }
                    b"br" if cur_para.is_some() => {
                        if let Some(p) = cur_para.as_mut() {
                            p.runs.push(SlideTextRun {
                                text: "\n".to_string(),
                                font_size_px: 14.0,
                                color: "#1c1c1e".to_string(),
                                ..SlideTextRun::default()
                            });
                        }
                    }
                    b"srgbClr" | b"schemeClr" => {
                        if let Some(col) = resolve_ooxml_color(local.as_ref(), &e, theme) {
                            apply_color_context(
                                &col,
                                in_bg,
                                in_rpr,
                                in_ln,
                                in_solid_fill,
                                &mut slide,
                                cur_sp.as_mut(),
                                cur_run.as_mut(),
                            );
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if skip_depth == 0 && in_t => {
                if let Ok(s) = t.unescape() {
                    if let Some(r) = cur_run.as_mut() {
                        r.text.push_str(&s);
                    } else if let Some(tc) = cur_tc.as_mut() {
                        tc.text.push_str(&s);
                    }
                }
            }
            Ok(Event::End(e)) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                    buf.clear();
                    continue;
                }
                match e.local_name().as_ref() {
                    b"AlternateContent" => {
                        alt_stack.pop();
                    }
                    b"bg" => in_bg = false,
                    b"spPr" => {
                        in_sp_pr = false;
                        in_ln = false;
                    }
                    b"ln" => in_ln = false,
                    b"solidFill" => in_solid_fill = false,
                    b"rPr" => in_rpr = false,
                    b"t" => in_t = false,
                    b"r" => {
                        if let (Some(p), Some(run)) = (cur_para.as_mut(), cur_run.take())
                            && !run.text.is_empty()
                        {
                            p.runs.push(run);
                        }
                    }
                    b"p" if in_tx_body => {
                        if let (Some(sp), Some(p)) = (cur_sp.as_mut(), cur_para.take()) {
                            sp.paragraphs.push(p);
                        }
                    }
                    b"txBody" => in_tx_body = false,
                    b"sp" | b"cxnSp" => {
                        if let Some(mut sp) = cur_sp.take() {
                            if !sp.has_xfrm || sp.w <= 1.0 || sp.h <= 1.0 {
                                // Inherit geometry from matching SlideLayout placeholder
                                let ty = sp.ph_type.clone().unwrap_or_else(|| "body".to_string());
                                let key_with_idx =
                                    sp.ph_idx.as_deref().map(|idx| format!("{ty}:{idx}"));
                                let inherited = key_with_idx
                                    .as_deref()
                                    .and_then(|k| layout_phs.get(k))
                                    .or_else(|| layout_phs.get(&ty));
                                if let Some(&(lx, ly, lw, lh)) = inherited {
                                    sp.x = lx;
                                    sp.y = ly;
                                    sp.w = lw;
                                    sp.h = lh;
                                } else {
                                    // Sensible fallback geometry for title vs body
                                    if matches!(sp.ph_type.as_deref(), Some("title" | "ctrTitle")) {
                                        sp.x = slide_w * 0.06;
                                        sp.y = slide_h * 0.06;
                                        sp.w = slide_w * 0.88;
                                        sp.h = slide_h * 0.18;
                                    } else {
                                        sp.x = slide_w * 0.06;
                                        sp.y = slide_h * 0.26;
                                        sp.w = slide_w * 0.88;
                                        sp.h = slide_h * 0.64;
                                    }
                                }
                            }
                            if matches!(sp.ph_type.as_deref(), Some("title" | "ctrTitle"))
                                && slide.title.is_none()
                            {
                                let t: String = sp
                                    .paragraphs
                                    .iter()
                                    .flat_map(|p| p.runs.iter().map(|r| r.text.as_str()))
                                    .collect();
                                if !t.trim().is_empty() {
                                    slide.title = Some(t.trim().to_string());
                                }
                            }
                            slide.elements.push(SlideElement::Shape {
                                x: sp.x,
                                y: sp.y,
                                w: sp.w,
                                h: sp.h,
                                kind: sp.kind.unwrap_or(SlideShapeKind::Rect),
                                fill: sp.fill,
                                stroke: sp.stroke_color.map(|c| (c, sp.stroke_width)),
                                rotation_deg: sp.rot_deg,
                                paragraphs: sp.paragraphs,
                            });
                        }
                    }
                    b"pic" if in_pic => {
                        in_pic = false;
                        if let Some(rid) = pic_rid.take()
                            && let Some(target) = rels.get(&rid)
                            && let Ok(bytes) = read_zip_bytes_ci(archive, target)
                        {
                            let mime = sniff_image_mime(&bytes)
                                .unwrap_or_else(|| guess_mime_type(target))
                                .to_string();
                            slide.elements.push(SlideElement::Image {
                                x: pic_box.0,
                                y: pic_box.1,
                                w: pic_box.2,
                                h: pic_box.3,
                                mime,
                                data: bytes,
                                rotation_deg: pic_box.4,
                            });
                        }
                    }
                    b"tc" if in_tbl => {
                        if let Some(tc) = cur_tc.take() {
                            cur_row.push(tc);
                        }
                    }
                    b"tr" if in_tbl => {
                        if !cur_row.is_empty() {
                            tbl_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    b"tbl" if in_tbl => {
                        in_tbl = false;
                        if !tbl_rows.is_empty() {
                            slide.elements.push(SlideElement::Table {
                                x: tbl_box.0,
                                y: tbl_box.1,
                                w: tbl_box.2.max(120.0),
                                h: tbl_box.3.max(80.0),
                                rows: std::mem::take(&mut tbl_rows),
                            });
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
    slide
}

fn apply_rpr_attrs(e: &BytesStart<'_>, run: &mut SlideTextRun) {
    if let Some(sz) = attr_local(e, "sz").and_then(|s| s.parse::<f32>().ok()) {
        run.font_size_px = sz / 75.0; // hundredths of pt -> 96 DPI px
    }
    if let Some(b) = attr_local(e, "b") {
        run.bold = b != "0" && !b.eq_ignore_ascii_case("false");
    }
    if let Some(i) = attr_local(e, "i") {
        run.italic = i != "0" && !i.eq_ignore_ascii_case("false");
    }
    if let Some(u) = attr_local(e, "u") {
        run.underline = !u.eq_ignore_ascii_case("none");
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_color_context(
    col: &str,
    in_bg: bool,
    in_rpr: bool,
    in_ln: bool,
    in_solid_fill: bool,
    slide: &mut SlideData,
    sp: Option<&mut ActiveShape>,
    run: Option<&mut SlideTextRun>,
) {
    if in_rpr {
        if let Some(r) = run {
            r.color = col.to_string();
        }
    } else if in_bg && in_solid_fill {
        slide.background_color = col.to_string();
    } else if in_ln && in_solid_fill {
        if let Some(s) = sp {
            s.stroke_color = Some(col.to_string());
        }
    } else if in_solid_fill && let Some(s) = sp {
        s.fill = Some(col.to_string());
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn opens_pptx_extracts_title_toc_notes_and_renders_svg() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut zip = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("_rels/.rels", opts).unwrap();
            zip.write_all(
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
                <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
                </Relationships>"#,
            )
            .unwrap();
            zip.start_file("docProps/core.xml", opts).unwrap();
            zip.write_all(
                br#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
                <dc:title>Deck Strategi</dc:title><dc:creator>Rina</dc:creator></cp:coreProperties>"#,
            )
            .unwrap();
            zip.start_file("ppt/presentation.xml", opts).unwrap();
            zip.write_all(
                br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
                <p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst>
                <p:sldSz cx="9144000" cy="5143500"/>
                </p:presentation>"#,
            )
            .unwrap();
            zip.start_file("ppt/_rels/presentation.xml.rels", opts)
                .unwrap();
            zip.write_all(
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
                </Relationships>"#,
            )
            .unwrap();
            zip.start_file("ppt/slides/_rels/slide1.xml.rels", opts)
                .unwrap();
            zip.write_all(
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="rN1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide1.xml"/>
                </Relationships>"#,
            )
            .unwrap();
            zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
            zip.write_all(
                br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
                <p:cSld><p:spTree>
                <p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="457200" y="274320"/><a:ext cx="8229600" cy="914400"/></a:xfrm></p:spPr>
                <p:txBody><a:p><a:r><a:rPr sz="3200" b="1"/><a:t>Ringkasan Eksekutif</a:t></a:r></a:p></p:txBody></p:sp>
                </p:spTree></p:cSld></p:sld>"#,
            )
            .unwrap();
            zip.start_file("ppt/notesSlides/notesSlide1.xml", opts)
                .unwrap();
            zip.write_all(
                br#"<p:notes xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
                <p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr>
                <p:txBody><a:p><a:r><a:t>Catatan pembicara penting.</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = PptxDocument::open(tmp.path()).expect("open pptx");
        assert_eq!(doc.metadata().title, "Deck Strategi");
        assert_eq!(doc.toc()[0].label, "Ringkasan Eksekutif");
        assert_eq!(
            doc.section_notes(0).as_deref(),
            Some("Catatan pembicara penting.")
        );
        let page = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(page.mime_type, "image/svg+xml");
        let svg = String::from_utf8(page.image_bytes).unwrap();
        assert!(svg.contains("Ringkasan Eksekutif"));
    }
}
