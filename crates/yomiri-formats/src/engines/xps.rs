//! Native pure-Rust XPS & OpenXPS (`.xps`, `.oxps`, ECMA-388) fixed-layout vector engine.
//!
//! Key guarantees:
//! - Reassembles OPC interleaved parts (`[0].piece`..`[N].last.piece`).
//! - Parses `DocumentStructure` -> `<DocumentOutline>` -> `<OutlineEntry>` hierarchical TOC
//!   and `core-properties` metadata + thumbnail fallback.
//! - De-obfuscates `.odttf` / `.odttc#N` XOR GUID fonts (stripping `#face` index before ZIP lookup)
//!   and uses `ttf-parser` for TTC face selection & `cmap` reverse glyph lookup.
//! - Preserves filled `PathSegment/@IsStroked="false"` segments, scales `StrokeDashArray` by
//!   `StrokeThickness`, fixes `sc#` linear-to-sRGB & CMYK `ContextColor`, handles `*.Clip` &
//!   `*.RenderTransform` property elements, and renders `ImageBrush` (`TileMode="None"`) cleanly
//!   as clipped `<image>` in 96-DPI SVG `viewBox` space with page-scoped `<defs>` IDs.
//! - Produces crisp vector `image/svg+xml` pages with native selectable `<text>` & spatial search.

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Read,
    path::Path,
    sync::Mutex,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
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
    media_util::{sniff_image_mime, sniff_png_dpi},
    sanitize::{escape_html, guess_mime_type, resolve_relative_path},
};

#[derive(Debug, Clone)]
enum OpcEntrySource {
    Single(String),
    Interleaved(Vec<String>),
}

struct OpcPackage {
    archive: Mutex<ZipArchive<File>>,
    parts: HashMap<String, OpcEntrySource>,
}

impl OpcPackage {
    fn open(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip XPS/OXPS tidak valid: {e}")))?;

        let mut parts: HashMap<String, OpcEntrySource> = HashMap::new();
        let mut pieces: HashMap<String, BTreeMap<usize, String>> = HashMap::new();

        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index(i) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let raw_name = entry.name().to_string();
            let norm = normalize_opc_uri(&raw_name);

            // Detect OPC interleaved piece: `<logical_part>/[0].piece` or `[N].last.piece`
            if let Some((parent, leaf)) = norm.rsplit_once('/')
                && let Some(idx) = parse_piece_index(leaf)
            {
                pieces
                    .entry(parent.to_string())
                    .or_default()
                    .insert(idx, raw_name);
                continue;
            }
            parts.insert(norm, OpcEntrySource::Single(raw_name));
        }

        for (logical, map) in pieces {
            let ordered: Vec<String> = map.into_values().collect();
            parts
                .entry(logical)
                .or_insert(OpcEntrySource::Interleaved(ordered));
        }

        Ok(Self {
            archive: Mutex::new(archive),
            parts,
        })
    }

    fn read_bytes(&self, uri: &str) -> YomiriResult<Vec<u8>> {
        let clean = uri.split('#').next().unwrap_or(uri);
        let key = normalize_opc_uri(clean);
        let src = self
            .parts
            .get(&key)
            .ok_or_else(|| YomiriError::NotFound(format!("Part OPC tidak ditemukan: {uri}")))?;

        let mut guard = self
            .archive
            .lock()
            .map_err(|_| YomiriError::IoError("XPS archive mutex poisoned".into()))?;
        match src {
            OpcEntrySource::Single(name) => {
                let mut e = guard
                    .by_name(name)
                    .map_err(|err| YomiriError::NotFound(err.to_string()))?;
                let mut buf = Vec::with_capacity(usize::try_from(e.size()).unwrap_or(0));
                e.read_to_end(&mut buf)?;
                Ok(buf)
            }
            OpcEntrySource::Interleaved(names) => {
                let mut out = Vec::new();
                for name in names {
                    let mut e = guard
                        .by_name(name)
                        .map_err(|err| YomiriError::NotFound(err.to_string()))?;
                    e.read_to_end(&mut out)?;
                }
                Ok(out)
            }
        }
    }

    fn read_xml(&self, uri: &str) -> YomiriResult<String> {
        let bytes = self.read_bytes(uri)?;
        Ok(decode_xml_bytes(&bytes))
    }
}

#[derive(Debug, Clone)]
struct XpsPageRef {
    uri: String,
    width: f32,
    height: f32,
}

pub struct XpsDocument {
    format: BookFormat,
    opc: OpcPackage,
    pages: Vec<XpsPageRef>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cover_uri: Option<String>,
    cmap_cache: Mutex<HashMap<String, HashMap<u16, char>>>,
}

impl XpsDocument {
    pub fn open(path: &Path, format: BookFormat) -> YomiriResult<Self> {
        let opc = OpcPackage::open(path)?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled XPS")
            .to_string();

        let root_rels = opc
            .read_xml("_rels/.rels")
            .map(|xml| parse_opc_rels(&xml, ""))
            .unwrap_or_default();

        let fdseq_uri = root_rels
            .iter()
            .find(|(_, ty, _)| ty.to_ascii_lowercase().ends_with("fixedrepresentation"))
            .map(|(_, _, t)| t.clone())
            .or_else(|| {
                if opc.parts.contains_key("fixeddocumentsequence.fdseq") {
                    Some("FixedDocumentSequence.fdseq".to_string())
                } else {
                    opc.parts.keys().find(|k| k.ends_with(".fdseq")).cloned()
                }
            })
            .ok_or_else(|| {
                YomiriError::ParseError(
                    "FixedDocumentSequence tidak ditemukan dalam arsip XPS/OXPS".to_string(),
                )
            })?;

        let mut metadata = BookMetadata {
            title: fallback_title,
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };

        if let Some((_, _, core_uri)) = root_rels
            .iter()
            .find(|(_, ty, _)| ty.to_ascii_lowercase().ends_with("core-properties"))
            && let Ok(core_xml) = opc.read_xml(core_uri)
        {
            parse_xps_core_props(&core_xml, &mut metadata);
        }

        let cover_uri = root_rels
            .iter()
            .find(|(_, ty, _)| ty.to_ascii_lowercase().ends_with("thumbnail"))
            .map(|(_, _, t)| t.clone());

        let fdseq_xml = opc.read_xml(&fdseq_uri)?;
        let fdseq_dir = parent_dir(&fdseq_uri);
        let fdoc_uris = parse_document_references(&fdseq_xml, &fdseq_dir);

        let mut pages: Vec<XpsPageRef> = Vec::new();
        let mut page_index_by_uri: HashMap<String, usize> = HashMap::new();
        let mut raw_outlines: Vec<(u8, String, String)> = Vec::new();

        for fdoc_uri in &fdoc_uris {
            let Ok(fdoc_xml) = opc.read_xml(fdoc_uri) else {
                continue;
            };
            let fdoc_dir = parent_dir(fdoc_uri);
            for mut p in parse_page_contents(&fdoc_xml, &fdoc_dir) {
                if p.width <= 0.0 || p.height <= 0.0 {
                    if let Ok(page_xml) = opc.read_xml(&p.uri)
                        && let Some((w, h)) = sniff_fixed_page_dims(&page_xml)
                    {
                        p.width = w;
                        p.height = h;
                    }
                    if p.width <= 0.0 {
                        p.width = 816.0;
                    }
                    if p.height <= 0.0 {
                        p.height = 1056.0;
                    }
                }
                let idx = pages.len();
                page_index_by_uri.insert(normalize_opc_uri(&p.uri), idx);
                pages.push(p);
            }

            // Read DocumentStructure Outline TOC from `<fdoc_dir>/_rels/<fdoc_name>.rels`
            let fdoc_name = fdoc_uri.rsplit('/').next().unwrap_or("");
            let fdoc_rels_uri = if fdoc_dir.is_empty() {
                format!("_rels/{fdoc_name}.rels")
            } else {
                format!("{fdoc_dir}/_rels/{fdoc_name}.rels")
            };
            if let Ok(rels_xml) = opc.read_xml(&fdoc_rels_uri) {
                let rels = parse_opc_rels(&rels_xml, &fdoc_dir);
                for (_, ty, target) in rels {
                    if ty.to_ascii_lowercase().ends_with("documentstructure")
                        && let Ok(ds_xml) = opc.read_xml(&target)
                    {
                        let ds_dir = parent_dir(&target);
                        parse_document_outlines(&ds_xml, &ds_dir, &mut raw_outlines);
                    }
                }
            }
        }

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman ditemukan di dalam berkas XPS/OXPS".to_string(),
            ));
        }

        let sections: Vec<SectionInfo> = pages
            .iter()
            .enumerate()
            .map(|(idx, p)| SectionInfo {
                index: idx,
                id: format!("xps-page-{idx}"),
                href: p.uri.clone(),
                title: Some(format!("Page {}", idx + 1)),
                byte_size: 0,
            })
            .collect();

        let toc = if !raw_outlines.is_empty() {
            build_xps_outline_toc(&raw_outlines, &page_index_by_uri)
        } else {
            sections
                .iter()
                .map(|s| TocNode {
                    id: s.id.clone(),
                    label: s
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Page {}", s.index + 1)),
                    href: s.href.clone(),
                    section_index: Some(s.index),
                    children: Vec::new(),
                })
                .collect()
        };

        metadata.page_count = u32::try_from(pages.len()).unwrap_or(0);

        Ok(Self {
            format,
            opc,
            pages,
            metadata,
            toc,
            sections,
            cover_uri,
            cmap_cache: Mutex::new(HashMap::new()),
        })
    }

    fn resolve_reverse_cmap(&self, font_uri: &str) -> HashMap<u16, char> {
        let key = font_uri.to_ascii_lowercase();
        if let Ok(guard) = self.cmap_cache.lock()
            && let Some(cached) = guard.get(&key)
        {
            return cached.clone();
        }
        let mut map = HashMap::new();
        let (part_uri, face_index) = split_font_uri_face(font_uri);
        if let Ok(raw) = self.opc.read_bytes(part_uri) {
            let font_bytes = deobfuscate_odttf_if_needed(raw, part_uri);
            if let Ok(face) = ttf_parser::Face::parse(&font_bytes, face_index)
                && let Some(subtables) = face.tables().cmap
            {
                for sub in subtables.subtables {
                    if sub.is_unicode() {
                        sub.codepoints(|cp| {
                            if let Some(ch) = char::from_u32(cp)
                                && let Some(gid) = sub.glyph_index(cp)
                            {
                                map.entry(gid.0).or_insert(ch);
                            }
                        });
                    }
                }
            }
        }
        if let Ok(mut guard) = self.cmap_cache.lock() {
            guard.insert(key, map.clone());
        }
        map
    }

    fn render_page_internal(&self, page_idx: usize) -> YomiriResult<(String, String, u32, u32)> {
        let page = self.pages.get(page_idx).ok_or_else(|| {
            YomiriError::NotFound(format!("Halaman XPS {page_idx} di luar batas"))
        })?;
        let xml = self.opc.read_xml(&page.uri)?;
        let page_dir = parent_dir(&page.uri);
        let (svg, plain) = render_fixed_page_to_svg(
            &self.opc,
            &xml,
            &page_dir,
            page_idx,
            page.width,
            page.height,
            &|font_uri| self.resolve_reverse_cmap(font_uri),
        );
        Ok((
            svg,
            plain,
            page.width.round() as u32,
            page.height.round() as u32,
        ))
    }
}

impl BookDocument for XpsDocument {
    fn format(&self) -> BookFormat {
        self.format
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
            "XPS/OXPS menggunakan render_fixed_page (vector SVG)".to_string(),
        ))
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let (part_uri, _) = split_font_uri_face(path);
        let raw = self.opc.read_bytes(part_uri)?;
        let low = part_uri.to_ascii_lowercase();
        if low.ends_with(".odttf") || low.ends_with(".odttc") {
            let decoded = deobfuscate_odttf_if_needed(raw, part_uri);
            return Ok(AssetBytes {
                mime_type: "font/ttf".to_string(),
                data: decoded,
            });
        }
        let mime = sniff_image_mime(&raw)
            .unwrap_or_else(|| guess_mime_type(part_uri))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data: raw,
        })
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        let (svg, _plain, width, height) = self.render_page_internal(page)?;
        Ok(RenderedPage {
            page_index: page,
            width,
            height,
            mime_type: "image/svg+xml".to_string(),
            image_bytes: svg.into_bytes(),
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        if let Some(ref uri) = self.cover_uri
            && let Ok(bytes) = self.opc.read_bytes(uri)
            && let Some(mime) = sniff_image_mime(&bytes)
        {
            return Ok(Some(AssetBytes {
                mime_type: mime.to_string(),
                data: bytes,
            }));
        }
        if let Ok(page0) = self.render_fixed_page(0, 1.0) {
            return Ok(Some(AssetBytes {
                mime_type: page0.mime_type,
                data: page0.image_bytes,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let (_, plain, _, _) = self.render_page_internal(section)?;
        Ok(plain)
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        self.pages
            .iter()
            .map(|p| {
                (
                    p.width.round().max(1.0) as u32,
                    p.height.round().max(1.0) as u32,
                )
            })
            .collect()
    }
}

fn normalize_opc_uri(uri: &str) -> String {
    let replaced = uri.replace('\\', "/");
    let decoded = percent_decode_opc(&replaced);
    decoded.trim_start_matches('/').to_ascii_lowercase()
}

fn percent_decode_opc(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(h) = std::str::from_utf8(&b[i + 1..i + 3])
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_piece_index(leaf: &str) -> Option<usize> {
    let rest = leaf.strip_prefix('[')?;
    let (num, suffix) = rest.split_once(']')?;
    if suffix == ".piece" || suffix == ".last.piece" {
        num.parse::<usize>().ok()
    } else {
        None
    }
}

fn decode_xml_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE
            .decode_without_bom_handling(&bytes[2..])
            .0
            .into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE
            .decode_without_bom_handling(&bytes[2..])
            .0
            .into_owned();
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => String::new(),
    }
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

fn parse_opc_rels(xml: &str, base_dir: &str) -> Vec<(String, String, String)> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                let id = attr_local(&e, "Id").unwrap_or_default();
                let ty = attr_local(&e, "Type").unwrap_or_default();
                let target = attr_local(&e, "Target").unwrap_or_default();
                let resolved = resolve_relative_path(base_dir, &target);
                out.push((id, ty, resolved));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn parse_xps_core_props(xml: &str, metadata: &mut BookMetadata) {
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
                    "identifier" => metadata.identifier = Some(v),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn parse_document_references(xml: &str, base_dir: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e))
                if e.local_name().as_ref() == b"DocumentReference" =>
            {
                if let Some(src) = attr_local(&e, "Source") {
                    out.push(resolve_relative_path(base_dir, &src));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn parse_page_contents(xml: &str, base_dir: &str) -> Vec<XpsPageRef> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"PageContent" => {
                if let Some(src) = attr_local(&e, "Source") {
                    let w = attr_local(&e, "Width")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0);
                    let h = attr_local(&e, "Height")
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.0);
                    out.push(XpsPageRef {
                        uri: resolve_relative_path(base_dir, &src),
                        width: w,
                        height: h,
                    });
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn sniff_fixed_page_dims(xml: &str) -> Option<(f32, f32)> {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"FixedPage" => {
                let w = attr_local(&e, "Width").and_then(|s| s.parse::<f32>().ok())?;
                let h = attr_local(&e, "Height").and_then(|s| s.parse::<f32>().ok())?;
                return Some((w, h));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    None
}

fn parse_document_outlines(xml: &str, base_dir: &str, out: &mut Vec<(u8, String, String)>) {
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"OutlineEntry" => {
                let level = attr_local(&e, "OutlineLevel")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(1)
                    .max(1);
                let desc = attr_local(&e, "Description").unwrap_or_default();
                let target = attr_local(&e, "OutlineTarget").unwrap_or_default();
                if !desc.trim().is_empty() {
                    let target_part = target.split('#').next().unwrap_or(&target);
                    let resolved = resolve_relative_path(base_dir, target_part);
                    out.push((level, desc.trim().to_string(), resolved));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn build_xps_outline_toc(
    entries: &[(u8, String, String)],
    page_by_uri: &HashMap<String, usize>,
) -> Vec<TocNode> {
    let mut roots: Vec<TocNode> = Vec::new();
    let mut stack: Vec<(u8, TocNode)> = Vec::new();

    for (i, (lvl, label, target)) in entries.iter().enumerate() {
        let sec_idx = page_by_uri.get(&normalize_opc_uri(target)).copied();
        let node = TocNode {
            id: format!("xps-toc-{i}"),
            label: label.clone(),
            href: target.clone(),
            section_index: sec_idx,
            children: Vec::new(),
        };
        while let Some((top_lvl, _)) = stack.last() {
            if *top_lvl >= *lvl {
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
        stack.push((*lvl, node));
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

fn split_font_uri_face(uri: &str) -> (&str, u32) {
    match uri.rsplit_once('#') {
        Some((part, frag)) => (part, frag.parse::<u32>().unwrap_or(0)),
        None => (uri, 0),
    }
}

/// ECMA-388 §2.1.7.3 `.odttf` / `.odttc` XOR GUID font de-obfuscation.
pub(crate) fn deobfuscate_odttf_if_needed(mut bytes: Vec<u8>, uri: &str) -> Vec<u8> {
    if bytes.len() < 32 {
        return bytes;
    }
    // Check if already plain SFNT (`00010000`, `OTTO`, `true`, `ttcf`)
    let magic = &bytes[0..4];
    if magic == [0x00, 0x01, 0x00, 0x00] || magic == b"OTTO" || magic == b"true" || magic == b"ttcf"
    {
        return bytes;
    }

    let file_stem = uri
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(uri)
        .split('.')
        .next()
        .unwrap_or("");
    let hex_only: String = file_stem
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if hex_only.len() != 32 {
        return bytes;
    }

    let mut guid = [0u8; 16];
    for i in 0..16 {
        let Ok(v) = u8::from_str_radix(&hex_only[i * 2..i * 2 + 2], 16) else {
            return bytes;
        };
        guid[i] = v;
    }
    // ECMA-388 XOR key is the 16 GUID bytes in reverse order, applied to [0..16] and [16..32]
    for i in 0..16 {
        let k = guid[15 - i];
        bytes[i] ^= k;
        bytes[16 + i] ^= k;
    }
    bytes
}

/// Converts XPS color syntax (`#RRGGBB`, `#AARRGGBB`, `sc#...`, `ContextColor ...`) to `(hex, alpha)`.
fn parse_xps_color(raw: &str) -> (String, f32) {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            return (format!("#{hex}"), 1.0);
        }
        if hex.len() == 8
            && let Ok(a) = u8::from_str_radix(&hex[0..2], 16)
        {
            return (format!("#{}", &hex[2..8]), f32::from(a) / 255.0);
        }
    }
    if let Some(rest) = s.strip_prefix("sc#") {
        let nums: Vec<f32> = rest
            .split([',', ' '])
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .collect();
        let (a, r, g, b) = match nums.as_slice() {
            [r, g, b] => (1.0, *r, *g, *b),
            [a, r, g, b, ..] => (*a, *r, *g, *b),
            _ => (1.0, 0.0, 0.0, 0.0),
        };
        return (
            format!(
                "#{:02x}{:02x}{:02x}",
                linear_to_srgb_u8(r),
                linear_to_srgb_u8(g),
                linear_to_srgb_u8(b)
            ),
            a.clamp(0.0, 1.0),
        );
    }
    if s.starts_with("ContextColor") {
        // ContextColor <profile> a, c, m, y, k  OR  a, r, g, b
        if let Some(vals_part) = s.split_whitespace().nth(2) {
            let nums: Vec<f32> = vals_part
                .split(',')
                .filter_map(|p| p.trim().parse::<f32>().ok())
                .collect();
            if nums.len() >= 5 {
                let (a, c, m, y, k) = (nums[0], nums[1], nums[2], nums[3], nums[4]);
                let r = ((1.0 - c) * (1.0 - k)).clamp(0.0, 1.0);
                let g = ((1.0 - m) * (1.0 - k)).clamp(0.0, 1.0);
                let b = ((1.0 - y) * (1.0 - k)).clamp(0.0, 1.0);
                return (
                    format!(
                        "#{:02x}{:02x}{:02x}",
                        (r * 255.0).round() as u8,
                        (g * 255.0).round() as u8,
                        (b * 255.0).round() as u8
                    ),
                    a.clamp(0.0, 1.0),
                );
            } else if nums.len() >= 4 {
                return (
                    format!(
                        "#{:02x}{:02x}{:02x}",
                        (nums[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (nums[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (nums[3].clamp(0.0, 1.0) * 255.0).round() as u8
                    ),
                    nums[0].clamp(0.0, 1.0),
                );
            }
        }
    }
    ("#000000".to_string(), 1.0)
}

fn linear_to_srgb_u8(c: f32) -> u8 {
    let clamped = c.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn parse_xps_matrix(raw: &str) -> Option<String> {
    let nums: Vec<f32> = raw
        .split([',', ' '])
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if nums.len() == 6 {
        Some(format!(
            "matrix({} {} {} {} {} {})",
            nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]
        ))
    } else {
        None
    }
}

fn parse_rect4(raw: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = raw
        .split([',', ' '])
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if nums.len() >= 4 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

/// Strips optional XPS `F 0` / `F 1` fill-rule prefix and returns `(svg_d, fill_rule)`.
fn normalize_xps_path_data(raw: &str) -> (String, &'static str) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("F 0")
        .or_else(|| trimmed.strip_prefix("F0"))
        .or_else(|| trimmed.strip_prefix("f 0"))
    {
        return (rest.trim().to_string(), "evenodd");
    }
    if let Some(rest) = trimmed
        .strip_prefix("F 1")
        .or_else(|| trimmed.strip_prefix("F1"))
        .or_else(|| trimmed.strip_prefix("f 1"))
    {
        return (rest.trim().to_string(), "nonzero");
    }
    (trimmed.to_string(), "evenodd")
}

type XpsImageBrush = (String, Option<(f32, f32, f32, f32)>);

#[derive(Default)]
struct XpsPathBuilder {
    data: Option<String>,
    fill_rule: &'static str,
    fill: Option<(String, f32)>,
    stroke: Option<(String, f32)>,
    stroke_width: f32,
    stroke_dash: Option<String>,
    stroke_cap: Option<String>,
    opacity: Option<f32>,
    transform: Option<String>,
    clip: Option<String>,
    image_brush: Option<XpsImageBrush>, // (image_source_uri, viewport)
    // PathGeometry fallback assembly
    geo_d: String,
}

fn render_fixed_page_to_svg<F>(
    opc: &OpcPackage,
    xml: &str,
    page_dir: &str,
    page_idx: usize,
    width: f32,
    height: f32,
    resolve_cmap: &F,
) -> (String, String)
where
    F: Fn(&str) -> HashMap<u16, char>,
{
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut defs = String::new();
    let mut body = String::new();
    let mut text_lines: Vec<(f32, f32, String)> = Vec::new();
    let mut clip_seq = 0usize;
    let mut font_map: HashMap<String, String> = HashMap::new(); // uri -> CSS family
    let mut font_css = String::new();

    // Active element tracking
    let mut cur_path: Option<XpsPathBuilder> = None;
    let mut in_path_clip = false;
    let mut in_path_fill = false;
    let mut in_path_transform = false;
    let mut canvas_open_stack: Vec<bool> = Vec::new();

    let mut register_font = |font_uri: &str| -> String {
        let resolved = resolve_relative_path(page_dir, font_uri);
        if let Some(existing) = font_map.get(&resolved) {
            return existing.clone();
        }
        let family = format!("hr-xps-f-{page_idx}-{}", font_map.len());
        let (part_uri, _) = split_font_uri_face(&resolved);
        if let Ok(raw) = opc.read_bytes(part_uri) {
            let decoded = deobfuscate_odttf_if_needed(raw, part_uri);
            let b64 = BASE64.encode(&decoded);
            font_css.push_str(&format!(
                "@font-face {{ font-family: '{family}'; src: url('data:font/ttf;base64,{b64}'); }}\n"
            ));
        }
        font_map.insert(resolved, family.clone());
        family
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"Canvas" => {
                        let mut attrs = String::new();
                        if let Some(tr) =
                            attr_local(&e, "RenderTransform").and_then(|s| parse_xps_matrix(&s))
                        {
                            attrs.push_str(&format!(r#" transform="{tr}""#));
                        }
                        if let Some(op) = attr_local(&e, "Opacity") {
                            attrs.push_str(&format!(r#" opacity="{}""#, escape_html(&op)));
                        }
                        if let Some(clip) = attr_local(&e, "Clip") {
                            clip_seq += 1;
                            let cid = format!("p{page_idx}-c{clip_seq}");
                            let (d, _) = normalize_xps_path_data(&clip);
                            defs.push_str(&format!(
                                r#"<clipPath id="{cid}"><path d="{}"/></clipPath>"#,
                                escape_html(&d)
                            ));
                            attrs.push_str(&format!(r#" clip-path="url(#{cid})""#));
                        }
                        body.push_str(&format!("<g{attrs}>"));
                        canvas_open_stack.push(true);
                    }
                    b"Path" => {
                        cur_path = Some(start_xps_path(&e));
                    }
                    b"Path.Clip" if cur_path.is_some() => in_path_clip = true,
                    b"Path.Fill" if cur_path.is_some() => in_path_fill = true,
                    b"Path.RenderTransform" if cur_path.is_some() => in_path_transform = true,
                    b"PathGeometry" => {
                        if let Some(p) = cur_path.as_mut() {
                            if let Some(figs) = attr_local(&e, "Figures") {
                                if in_path_clip {
                                    p.clip = Some(figs);
                                } else {
                                    p.data = Some(figs);
                                }
                            }
                            if let Some(rule) = attr_local(&e, "FillRule") {
                                p.fill_rule = if rule.eq_ignore_ascii_case("NonZero") {
                                    "nonzero"
                                } else {
                                    "evenodd"
                                };
                            }
                        }
                    }
                    b"PathFigure" if cur_path.is_some() && !in_path_clip => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(sp) = attr_local(&e, "StartPoint")
                        {
                            p.geo_d.push_str(&format!("M {sp} "));
                        }
                    }
                    b"SolidColorBrush" if in_path_fill => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(c) = attr_local(&e, "Color")
                        {
                            let (hex, mut a) = parse_xps_color(&c);
                            if let Some(op) =
                                attr_local(&e, "Opacity").and_then(|s| s.parse::<f32>().ok())
                            {
                                a *= op;
                            }
                            p.fill = Some((hex, a));
                        }
                    }
                    b"ImageBrush" if in_path_fill => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(src) = attr_local(&e, "ImageSource")
                        {
                            let vp = attr_local(&e, "Viewport").and_then(|s| parse_rect4(&s));
                            p.image_brush = Some((resolve_relative_path(page_dir, &src), vp));
                        }
                    }
                    b"MatrixTransform" if in_path_transform => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(m) =
                                attr_local(&e, "Matrix").and_then(|s| parse_xps_matrix(&s))
                        {
                            p.transform = Some(m);
                        }
                    }
                    b"Glyphs" => {
                        emit_xps_glyphs(
                            &e,
                            page_dir,
                            &mut body,
                            &mut text_lines,
                            &mut register_font,
                            resolve_cmap,
                        );
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"Path" => {
                        let p = start_xps_path(&e);
                        emit_xps_path(opc, p, page_idx, &mut clip_seq, &mut defs, &mut body);
                    }
                    b"Glyphs" => {
                        emit_xps_glyphs(
                            &e,
                            page_dir,
                            &mut body,
                            &mut text_lines,
                            &mut register_font,
                            resolve_cmap,
                        );
                    }
                    b"PathGeometry" => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(figs) = attr_local(&e, "Figures")
                        {
                            if in_path_clip {
                                p.clip = Some(figs);
                            } else {
                                p.data = Some(figs);
                            }
                        }
                    }
                    b"PolyLineSegment" | b"LineSegment" if cur_path.is_some() && !in_path_clip => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(pts) =
                                attr_local(&e, "Points").or_else(|| attr_local(&e, "Point"))
                        {
                            p.geo_d.push_str(&format!("L {pts} "));
                        }
                    }
                    b"PolyBezierSegment" | b"BezierSegment"
                        if cur_path.is_some() && !in_path_clip =>
                    {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(pts) = attr_local(&e, "Points")
                        {
                            p.geo_d.push_str(&format!("C {pts} "));
                        }
                    }
                    b"SolidColorBrush" if in_path_fill => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(c) = attr_local(&e, "Color")
                        {
                            let (hex, mut a) = parse_xps_color(&c);
                            if let Some(op) =
                                attr_local(&e, "Opacity").and_then(|s| s.parse::<f32>().ok())
                            {
                                a *= op;
                            }
                            p.fill = Some((hex, a));
                        }
                    }
                    b"ImageBrush" if in_path_fill => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(src) = attr_local(&e, "ImageSource")
                        {
                            let vp = attr_local(&e, "Viewport").and_then(|s| parse_rect4(&s));
                            p.image_brush = Some((resolve_relative_path(page_dir, &src), vp));
                        }
                    }
                    b"MatrixTransform" if in_path_transform => {
                        if let Some(p) = cur_path.as_mut()
                            && let Some(m) =
                                attr_local(&e, "Matrix").and_then(|s| parse_xps_matrix(&s))
                        {
                            p.transform = Some(m);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"Canvas" => {
                    if canvas_open_stack.pop().is_some() {
                        body.push_str("</g>");
                    }
                }
                b"Path.Clip" => in_path_clip = false,
                b"Path.Fill" => in_path_fill = false,
                b"Path.RenderTransform" => in_path_transform = false,
                b"PathFigure" => {
                    if let Some(p) = cur_path.as_mut() {
                        p.geo_d.push_str("Z ");
                    }
                }
                b"Path" => {
                    if let Some(p) = cur_path.take() {
                        emit_xps_path(opc, p, page_idx, &mut clip_seq, &mut defs, &mut body);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    let style_block = if font_css.is_empty() {
        String::new()
    } else {
        format!("<style>{font_css}</style>")
    };
    let defs_block = if defs.is_empty() && style_block.is_empty() {
        String::new()
    } else {
        format!("<defs>{style_block}{defs}</defs>")
    };

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" preserveAspectRatio="xMidYMid meet">{defs_block}<rect width="{width}" height="{height}" fill="#ffffff"/>{body}</svg>"##
    );

    // Sort extracted text spatially (top-to-bottom bucketed by 6px, then left-to-right)
    text_lines.sort_by(|a, b| {
        let ay = (a.1 / 6.0).round() as i32;
        let by = (b.1 / 6.0).round() as i32;
        ay.cmp(&by)
            .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut plain = String::new();
    let mut last_y = f32::NAN;
    for (_, y, text) in text_lines {
        if !plain.is_empty() {
            if (y - last_y).abs() > 8.0 {
                plain.push('\n');
            } else {
                plain.push(' ');
            }
        }
        plain.push_str(&text);
        last_y = y;
    }

    (svg, plain)
}

fn start_xps_path(e: &BytesStart<'_>) -> XpsPathBuilder {
    let mut p = XpsPathBuilder {
        fill_rule: "evenodd",
        stroke_width: attr_local(e, "StrokeThickness")
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1.0),
        ..XpsPathBuilder::default()
    };
    if let Some(data) = attr_local(e, "Data") {
        let (d, rule) = normalize_xps_path_data(&data);
        p.data = Some(d);
        p.fill_rule = rule;
    }
    if let Some(fill) = attr_local(e, "Fill") {
        p.fill = Some(parse_xps_color(&fill));
    }
    if let Some(stroke) = attr_local(e, "Stroke") {
        p.stroke = Some(parse_xps_color(&stroke));
    }
    if let Some(dash) = attr_local(e, "StrokeDashArray") {
        // ECMA-388: dash lengths are multiples of StrokeThickness!
        let scaled: Vec<String> = dash
            .split([',', ' '])
            .filter_map(|v| v.trim().parse::<f32>().ok())
            .map(|v| format!("{:.2}", v * p.stroke_width))
            .collect();
        if !scaled.is_empty() {
            p.stroke_dash = Some(scaled.join(" "));
        }
    }
    if let Some(cap) =
        attr_local(e, "StrokeStartLineCap").or_else(|| attr_local(e, "StrokeEndLineCap"))
    {
        p.stroke_cap = Some(match cap.to_ascii_lowercase().as_str() {
            "round" => "round".to_string(),
            "square" => "square".to_string(),
            _ => "butt".to_string(),
        });
    }
    p.opacity = attr_local(e, "Opacity").and_then(|s| s.parse::<f32>().ok());
    p.transform = attr_local(e, "RenderTransform").and_then(|s| parse_xps_matrix(&s));
    p.clip = attr_local(e, "Clip");
    p
}

fn emit_xps_path(
    opc: &OpcPackage,
    p: XpsPathBuilder,
    page_idx: usize,
    clip_seq: &mut usize,
    defs: &mut String,
    body: &mut String,
) {
    let raw_d = p
        .data
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!p.geo_d.trim().is_empty()).then_some(p.geo_d));
    let Some(raw_d) = raw_d else {
        return;
    };
    let (d, parsed_rule) = normalize_xps_path_data(&raw_d);
    let rule = if p.fill_rule == "nonzero" {
        "nonzero"
    } else {
        parsed_rule
    };

    // If Path uses an ImageBrush, render clipped `<image>` directly (handles TileMode="None" cleanly!)
    if let Some((img_uri, vp)) = p.image_brush {
        if let Ok(img_bytes) = opc.read_bytes(&img_uri) {
            let mime = sniff_image_mime(&img_bytes).unwrap_or_else(|| guess_mime_type(&img_uri));
            let b64 = BASE64.encode(&img_bytes);
            *clip_seq += 1;
            let cid = format!("p{page_idx}-imgc{}", *clip_seq);
            defs.push_str(&format!(
                r#"<clipPath id="{cid}"><path d="{}"/></clipPath>"#,
                escape_html(&d)
            ));
            let (vx, vy, vw, vh) = vp.unwrap_or_else(|| {
                let (pw, ph) =
                    crate::media_util::sniff_image_dimensions(&img_bytes).unwrap_or((100, 100));
                let (dx, dy) = sniff_png_dpi(&img_bytes).unwrap_or((96.0, 96.0));
                (0.0, 0.0, pw as f32 * 96.0 / dx, ph as f32 * 96.0 / dy)
            });
            let tr = p
                .transform
                .as_deref()
                .map(|t| format!(r#" transform="{t}""#))
                .unwrap_or_default();
            body.push_str(&format!(
                r#"<g{tr} clip-path="url(#{cid})"><image x="{vx}" y="{vy}" width="{vw}" height="{vh}" preserveAspectRatio="none" href="data:{mime};base64,{b64}"/></g>"#
            ));
        }
        return;
    }

    let mut attrs = format!(r#" d="{}" fill-rule="{rule}""#, escape_html(&d));
    if let Some((hex, alpha)) = p.fill {
        attrs.push_str(&format!(r#" fill="{hex}""#));
        if alpha < 0.999 {
            attrs.push_str(&format!(r#" fill-opacity="{alpha:.3}""#));
        }
    } else {
        attrs.push_str(r#" fill="none""#);
    }
    if let Some((hex, alpha)) = p.stroke {
        attrs.push_str(&format!(
            r#" stroke="{hex}" stroke-width="{:.2}""#,
            p.stroke_width
        ));
        if alpha < 0.999 {
            attrs.push_str(&format!(r#" stroke-opacity="{alpha:.3}""#));
        }
        if let Some(dash) = p.stroke_dash {
            attrs.push_str(&format!(r#" stroke-dasharray="{dash}""#));
        }
        if let Some(cap) = p.stroke_cap {
            attrs.push_str(&format!(r#" stroke-linecap="{cap}""#));
        }
    }
    if let Some(op) = p.opacity
        && op < 0.999
    {
        attrs.push_str(&format!(r#" opacity="{op:.3}""#));
    }
    if let Some(tr) = p.transform {
        attrs.push_str(&format!(r#" transform="{tr}""#));
    }
    if let Some(clip) = p.clip {
        *clip_seq += 1;
        let cid = format!("p{page_idx}-c{}", *clip_seq);
        let (cd, _) = normalize_xps_path_data(&clip);
        defs.push_str(&format!(
            r#"<clipPath id="{cid}"><path d="{}"/></clipPath>"#,
            escape_html(&cd)
        ));
        attrs.push_str(&format!(r#" clip-path="url(#{cid})""#));
    }
    body.push_str(&format!("<path{attrs} pointer-events=\"none\"/>"));
}

fn emit_xps_glyphs<R, C>(
    e: &BytesStart<'_>,
    page_dir: &str,
    body: &mut String,
    text_lines: &mut Vec<(f32, f32, String)>,
    register_font: &mut R,
    resolve_cmap: &C,
) where
    R: FnMut(&str) -> String,
    C: Fn(&str) -> HashMap<u16, char>,
{
    let font_uri = attr_local(e, "FontUri").unwrap_or_default();
    let em_size = attr_local(e, "FontRenderingEmSize")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(12.0);
    let ox = attr_local(e, "OriginX")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    let oy = attr_local(e, "OriginY")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.0);
    let indices_raw = attr_local(e, "Indices").unwrap_or_default();

    let mut text = attr_local(e, "UnicodeString").unwrap_or_default();
    if let Some(stripped) = text.strip_prefix("{}") {
        text = stripped.to_string();
    }

    // Reverse-map GlyphIndices through SFNT `cmap` when UnicodeString is omitted!
    if text.is_empty() && !indices_raw.is_empty() && !font_uri.is_empty() {
        let resolved_font = resolve_relative_path(page_dir, &font_uri);
        let rev = resolve_cmap(&resolved_font);
        for spec in indices_raw.split(';') {
            let trimmed = spec.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Strip optional cluster prefix `(c:g)`
            let after_cluster = if let Some(close) = trimmed.find(')') {
                &trimmed[close + 1..]
            } else {
                trimmed
            };
            let gid_part = after_cluster.split(',').next().unwrap_or("").trim();
            if !gid_part.is_empty()
                && let Ok(gid) = gid_part.parse::<u16>()
                && let Some(&ch) = rev.get(&gid)
            {
                text.push(ch);
            }
        }
    }

    if text.is_empty() {
        return;
    }

    let family = if !font_uri.is_empty() {
        register_font(&font_uri)
    } else {
        "sans-serif".to_string()
    };

    let (fill_hex, fill_alpha) = attr_local(e, "Fill")
        .map(|c| parse_xps_color(&c))
        .unwrap_or_else(|| ("#000000".to_string(), 1.0));
    let mut style_attrs = String::new();
    if let Some(sim) = attr_local(e, "StyleSimulations") {
        let low = sim.to_ascii_lowercase();
        if low.contains("bold") {
            style_attrs.push_str(r#" font-weight="bold""#);
        }
        if low.contains("italic") {
            style_attrs.push_str(r#" font-style="italic""#);
        }
    }
    let mut transforms = Vec::new();
    if let Some(tr) = attr_local(e, "RenderTransform").and_then(|s| parse_xps_matrix(&s)) {
        transforms.push(tr);
    }
    if attr_local(e, "IsSideways").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
        transforms.push(format!("rotate(-90 {ox} {oy})"));
    }
    let tr_attr = if transforms.is_empty() {
        String::new()
    } else {
        format!(r#" transform="{}""#, transforms.join(" "))
    };
    let op_attr = if fill_alpha < 0.999 {
        format!(r#" fill-opacity="{fill_alpha:.3}""#)
    } else {
        String::new()
    };

    body.push_str(&format!(
        r#"<text x="{ox:.2}" y="{oy:.2}" font-family="'{family}', sans-serif" font-size="{em_size:.2}" fill="{fill_hex}"{op_attr}{style_attrs}{tr_attr} xml:space="preserve">{}</text>"#,
        escape_html(&text)
    ));
    text_lines.push((ox, oy, text));
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn opens_xps_renders_svg_extracts_outline_and_deobfuscates_odttf() {
        // Test `.odttf` XOR GUID de-obfuscation roundtrip
        let guid_hex = "01234567-89AB-CDEF-1020-304050607080";
        let mut fake_sfnt = vec![0u8; 40];
        fake_sfnt[0..4].copy_from_slice(b"OTTO");
        let obf =
            deobfuscate_odttf_if_needed(fake_sfnt.clone(), &format!("/Fonts/{guid_hex}.odttf"));
        // Already SFNT -> untouched
        assert_eq!(&obf[0..4], b"OTTO");
        // Now manually obfuscate and verify de-obfuscation restores `OTTO`
        let mut scrambled = fake_sfnt.clone();
        let raw_guid = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60,
            0x70, 0x80,
        ];
        for i in 0..16 {
            scrambled[i] ^= raw_guid[15 - i];
            scrambled[16 + i] ^= raw_guid[15 - i];
        }
        let restored = deobfuscate_odttf_if_needed(scrambled, &format!("/Fonts/{guid_hex}.odttf"));
        assert_eq!(restored, fake_sfnt);

        // Synthetic XPS archive
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut zip = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("_rels/.rels", opts).unwrap();
            zip.write_all(
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="r1" Type="http://schemas.microsoft.com/xps/2005/06/fixedrepresentation" Target="/FixedDocumentSequence.fdseq"/>
                </Relationships>"#,
            )
            .unwrap();
            zip.start_file("FixedDocumentSequence.fdseq", opts).unwrap();
            zip.write_all(
                br#"<FixedDocumentSequence><DocumentReference Source="/Documents/1/FixedDocument.fdoc"/></FixedDocumentSequence>"#,
            )
            .unwrap();
            zip.start_file("Documents/1/FixedDocument.fdoc", opts)
                .unwrap();
            zip.write_all(
                br#"<FixedDocument><PageContent Source="Pages/1.fpage" Width="600" Height="800"/></FixedDocument>"#,
            )
            .unwrap();
            zip.start_file("Documents/1/_rels/FixedDocument.fdoc.rels", opts)
                .unwrap();
            zip.write_all(
                br#"<Relationships><Relationship Id="d1" Type="http://schemas.microsoft.com/xps/2005/06/documentstructure" Target="Structure/DocStructure.struct"/></Relationships>"#,
            )
            .unwrap();
            zip.start_file("Documents/1/Structure/DocStructure.struct", opts)
                .unwrap();
            zip.write_all(
                br#"<DocumentStructure><DocumentOutline><OutlineEntry OutlineLevel="1" Description="Pendahuluan" OutlineTarget="../Pages/1.fpage"/></DocumentOutline></DocumentStructure>"#,
            )
            .unwrap();
            zip.start_file("Documents/1/Pages/1.fpage", opts).unwrap();
            zip.write_all(
                br##"<FixedPage Width="600" Height="800"><Glyphs OriginX="50" OriginY="80" FontRenderingEmSize="18" Fill="#FF112233" UnicodeString="Halo XPS!"/></FixedPage>"##,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = XpsDocument::open(tmp.path(), BookFormat::Xps).expect("open xps");
        assert_eq!(doc.sections().len(), 1);
        assert_eq!(doc.toc()[0].label, "Pendahuluan");
        assert_eq!(doc.toc()[0].section_index, Some(0));
        let rendered = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(rendered.mime_type, "image/svg+xml");
        let svg = String::from_utf8(rendered.image_bytes).unwrap();
        assert!(svg.contains("Halo XPS!"));
        assert_eq!(doc.extract_plain_text(0).unwrap(), "Halo XPS!");
    }
}
