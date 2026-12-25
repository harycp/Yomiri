//! Native pure-Rust DjVu (`.djvu` / `.djv`) fixed-layout document engine.
//!
//! Full EA IFF85 (`FORM:DJVU` single-page & `FORM:DJVM` bundled multi-page), BZZ, ZP'-Coder,
//! IW44 wavelet, JB2 soft-pattern-matching + shared `Djbz` dictionary cache, `FGbz` palette,
//! `BGjp`/`FGjp` JPEG (pure-Rust `zune-jpeg`, top-down directly without double vertical flip),
//! MRC 3-layer compositing + rotation, PNG page rasterizer, hidden `TXTa`/`TXTz` selectable
//! text overlay, `NAVM` outline TOC, and `ANTa`/`ANTz` metadata extraction.

pub mod bzz;
pub mod iff;
pub mod iw44;
pub mod jb2;
pub mod text;
pub mod zp;

use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::Cursor,
    path::Path,
    sync::{Arc, Mutex},
};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{AssetBytes, BookDocument, FixedTextSpan, RenderedPage, SectionPayload};

use self::{
    bzz::bzz_decode,
    iff::{
        IffChunk, parse_form_children, read_cstr, read_top_level_form, read_u16_be, read_u24_be,
        read_u32_be,
    },
    iw44::{Iw44Decoder, Iw44Pixmap, decode_iw44},
    jb2::{Jb2DictData, Jb2ImageData, decode_jb2_dict, decode_jb2_image, jb2_to_mask},
    text::{
        DjvuOutlineNode, DjvuTextLayer, decode_text_chunk, flatten_leaf_zones,
        parse_annotation_metadata, parse_navm,
    },
};

const FILE_TYPE_PAGE: u8 = 1;
const FILE_TYPE_THUMBNAILS: u8 = 2;
const PAGE_CACHE_CAP: usize = 6;

#[derive(Debug, Clone, Copy)]
struct DjvuPageInfo {
    width: usize,
    height: usize,
    rotation: u8,
    version: u16,
}

#[derive(Debug, Clone)]
struct DjvuDirEntry {
    id: String,
    name: String,
    title: String,
    offset: usize,
    entry_type: u8,
    chunk: Option<IffChunk>,
}

#[derive(Debug, Clone)]
struct DjvuPageRec {
    info: DjvuPageInfo,
    chunks: Vec<IffChunk>,
    included_chunks: Vec<IffChunk>,
}

struct DjvuFgbz {
    palette: Vec<u8>,
    color_index: Vec<usize>,
}

struct PageRenderCache {
    order: VecDeque<(usize, u32)>,
    items: HashMap<(usize, u32), RenderedPage>,
}

impl PageRenderCache {
    fn new() -> Self {
        Self {
            order: VecDeque::new(),
            items: HashMap::new(),
        }
    }

    fn get(&self, key: (usize, u32)) -> Option<RenderedPage> {
        self.items.get(&key).cloned()
    }

    fn insert(&mut self, key: (usize, u32), page: RenderedPage) {
        if let std::collections::hash_map::Entry::Occupied(mut e) = self.items.entry(key) {
            e.insert(page);
            return;
        }
        while self.order.len() >= PAGE_CACHE_CAP {
            if let Some(old) = self.order.pop_front() {
                self.items.remove(&old);
            }
        }
        self.order.push_back(key);
        self.items.insert(key, page);
    }
}

pub struct DjvuDocument {
    data: Vec<u8>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    pages: Vec<DjvuPageRec>,
    thumbnail_chunks: Vec<IffChunk>,
    dict_cache: Mutex<HashMap<usize, Arc<Jb2DictData>>>,
    text_cache: Mutex<HashMap<usize, DjvuTextLayer>>,
    render_cache: Mutex<PageRenderCache>,
}

impl DjvuDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let data = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled DjVu")
            .to_string();
        Self::from_bytes(data, fallback_title)
    }

    pub fn from_bytes(data: Vec<u8>, fallback_title: String) -> YomiriResult<Self> {
        let root = read_top_level_form(&data)?;
        let mut pages = Vec::new();
        let mut thumbnail_chunks = Vec::new();
        let mut outline_nodes: Vec<DjvuOutlineNode> = Vec::new();
        let mut page_entries: Vec<DjvuDirEntry> = Vec::new();
        let mut all_entries: Vec<DjvuDirEntry> = Vec::new();

        if &root.form == b"DJVU" {
            let children = parse_form_children(&data, &root)?;
            let info = read_page_info(&data, &children)?;
            pages.push(DjvuPageRec {
                info,
                chunks: children,
                included_chunks: Vec::new(),
            });
            page_entries.push(DjvuDirEntry {
                id: "page.djvu".to_string(),
                name: "page.djvu".to_string(),
                title: "Halaman 1".to_string(),
                offset: 0,
                entry_type: FILE_TYPE_PAGE,
                chunk: Some(root),
            });
        } else if &root.form == b"DJVM" {
            let children = parse_form_children(&data, &root)?;
            let mut forms = Vec::new();
            let mut dirm_chunk = None;
            let mut navm_chunk = None;
            for child in children {
                if &child.id == b"FORM" {
                    forms.push(child);
                } else if &child.id == b"DIRM" {
                    dirm_chunk = Some(child);
                } else if &child.id == b"NAVM" {
                    navm_chunk = Some(child);
                }
            }
            let dirm = dirm_chunk.ok_or_else(|| {
                YomiriError::ParseError("DjVu DJVM tidak memiliki chunk DIRM".to_string())
            })?;
            let (bundled, mut entries) = parse_dirm(dirm.data(&data))?;
            if !bundled {
                return Err(YomiriError::UnsupportedFormat(
                    "DjVu multi-berkas (indirect) tidak didukung; gunakan berkas bundled (.djvu)"
                        .to_string(),
                ));
            }
            let by_offset: HashMap<usize, IffChunk> = forms.iter().map(|f| (f.start, *f)).collect();
            for (idx, entry) in entries.iter_mut().enumerate() {
                entry.chunk = by_offset
                    .get(&entry.offset)
                    .copied()
                    .or_else(|| forms.get(idx).copied());
            }

            // Collect thumbnail chunks (`THUM` -> `TH44`)
            for entry in &entries {
                if entry.entry_type == FILE_TYPE_THUMBNAILS
                    && let Some(ch) = entry.chunk
                    && let Ok(sub) = parse_form_children(&data, &ch)
                {
                    for s in sub {
                        if &s.id == b"TH44" {
                            thumbnail_chunks.push(s);
                        }
                    }
                }
            }

            // Build pages + resolve `INCL` shared chunks
            for entry in &entries {
                if entry.entry_type != FILE_TYPE_PAGE {
                    continue;
                }
                let Some(ch) = entry.chunk else { continue };
                let p_chunks = parse_form_children(&data, &ch)?;
                let Ok(info) = read_page_info(&data, &p_chunks) else {
                    continue;
                };
                let mut included = Vec::new();
                for sub in &p_chunks {
                    if &sub.id == b"INCL" {
                        let inc_id = String::from_utf8_lossy(sub.data(&data))
                            .trim_end_matches('\0')
                            .to_string();
                        if let Some(shared) =
                            entries.iter().find(|e| e.id == inc_id || e.name == inc_id)
                            && let Some(sc) = shared.chunk
                            && let Ok(sc_children) = parse_form_children(&data, &sc)
                        {
                            included.extend(sc_children);
                        }
                    }
                }
                pages.push(DjvuPageRec {
                    info,
                    chunks: p_chunks,
                    included_chunks: included,
                });
                page_entries.push(entry.clone());
            }

            if let Some(navm) = navm_chunk
                && let Ok(nodes) = parse_navm(navm.data(&data))
            {
                outline_nodes = nodes;
            }
            all_entries = entries;
        } else {
            return Err(YomiriError::ParseError(format!(
                "Tipe FORM DjVu tidak didukung: {:?}",
                String::from_utf8_lossy(&root.form)
            )));
        }

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Berkas DjVu tidak memiliki halaman yang valid".to_string(),
            ));
        }

        let sections: Vec<SectionInfo> = pages
            .iter()
            .enumerate()
            .map(|(i, _)| SectionInfo {
                index: i,
                id: format!("djvu-page-{}", i + 1),
                href: format!("page-{}", i + 1),
                title: page_entries
                    .get(i)
                    .map(|e| e.title.clone())
                    .filter(|t| !t.is_empty() && !t.ends_with(".djvu"))
                    .or_else(|| Some(format!("Halaman {}", i + 1))),
                byte_size: 0,
            })
            .collect();

        let mut seq = 0usize;
        let mut toc = convert_outline(&outline_nodes, &page_entries, &all_entries, &mut seq);
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|s| TocNode {
                    id: s.id.clone(),
                    label: s
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Halaman {}", s.index + 1)),
                    href: s.href.clone(),
                    section_index: Some(s.index),
                    children: Vec::new(),
                })
                .collect();
        }

        // Extract optional metadata from page 0 annotations (`ANTa`/`ANTz`)
        let mut metadata = BookMetadata {
            title: fallback_title,
            page_count: u32::try_from(pages.len()).unwrap_or(0),
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };
        if let Some(first_page) = pages.first() {
            let anno_text = collect_annotation_text(&data, first_page);
            if !anno_text.is_empty() {
                let fields = parse_annotation_metadata(&anno_text);
                if let Some(t) = fields.title {
                    metadata.title = t;
                }
                if let Some(a) = fields.author {
                    metadata.author = a;
                }
                metadata.description = fields.description;
                metadata.publisher = fields.publisher;
                metadata.language = fields.language;
            }
        }

        Ok(Self {
            data,
            metadata,
            toc,
            sections,
            pages,
            thumbnail_chunks,
            dict_cache: Mutex::new(HashMap::new()),
            text_cache: Mutex::new(HashMap::new()),
            render_cache: Mutex::new(PageRenderCache::new()),
        })
    }

    fn get_shared_dict(&self, page: &DjvuPageRec) -> Option<Arc<Jb2DictData>> {
        let djbz = page
            .chunks
            .iter()
            .chain(page.included_chunks.iter())
            .find(|c| &c.id == b"Djbz")?;
        if let Ok(guard) = self.dict_cache.lock()
            && let Some(cached) = guard.get(&djbz.data_start)
        {
            return Some(Arc::clone(cached));
        }
        let decoded = decode_jb2_dict(djbz.data(&self.data)).ok()?;
        let arc = Arc::new(decoded);
        if let Ok(mut guard) = self.dict_cache.lock() {
            guard.insert(djbz.data_start, Arc::clone(&arc));
        }
        Some(arc)
    }

    fn get_text_layer(&self, page_index: usize) -> DjvuTextLayer {
        if let Ok(guard) = self.text_cache.lock()
            && let Some(cached) = guard.get(&page_index)
        {
            return cached.clone();
        }
        let Some(page) = self.pages.get(page_index) else {
            return DjvuTextLayer::default();
        };
        let mut layer = DjvuTextLayer::default();
        let own_text: Vec<&IffChunk> = page
            .chunks
            .iter()
            .filter(|c| &c.id == b"TXTz" || &c.id == b"TXTa")
            .collect();
        let source: Vec<&IffChunk> = if own_text.is_empty() {
            page.included_chunks
                .iter()
                .filter(|c| &c.id == b"TXTz" || &c.id == b"TXTa")
                .collect()
        } else {
            own_text
        };
        for chunk in source {
            layer = decode_text_chunk(
                chunk.data(&self.data),
                &chunk.id == b"TXTz",
                page.info.height as i32,
            );
        }
        if let Ok(mut guard) = self.text_cache.lock() {
            guard.insert(page_index, layer.clone());
        }
        layer
    }

    fn render_page_rgba(&self, page_index: usize, scale: f32) -> YomiriResult<(u32, u32, Vec<u8>)> {
        let page = self
            .pages
            .get(page_index)
            .ok_or_else(|| YomiriError::NotFound(format!("Halaman DjVu {page_index} tidak ada")))?;
        let w = page.info.width;
        let h = page.info.height;
        let dict = self.get_shared_dict(page);

        let mut jb2_img: Option<Jb2ImageData> = None;
        let mut bg_dec: Option<Iw44Decoder> = None;
        let mut fg_dec: Option<Iw44Decoder> = None;
        let mut fgbz: Option<DjvuFgbz> = None;
        let mut bg_jpeg: Option<Iw44Pixmap> = None;
        let mut fg_jpeg: Option<Iw44Pixmap> = None;

        for ch in &page.chunks {
            match &ch.id {
                b"Sjbz" => {
                    if let Ok(img) = decode_jb2_image(
                        ch.data(&self.data),
                        dict.as_deref(),
                        page.info.version <= 18,
                    ) {
                        jb2_img = Some(img);
                    }
                }
                b"BG44" => {
                    let dec = bg_dec.get_or_insert_with(Iw44Decoder::new);
                    let _ = dec.decode_chunk(ch.data(&self.data));
                }
                b"FG44" => {
                    let dec = fg_dec.get_or_insert_with(Iw44Decoder::new);
                    let _ = dec.decode_chunk(ch.data(&self.data));
                }
                b"FGbz" => {
                    if let Ok(parsed) = parse_fgbz(ch.data(&self.data)) {
                        fgbz = Some(parsed);
                    }
                }
                b"BGjp" => {
                    bg_jpeg = decode_jpeg_rgb(ch.data(&self.data));
                }
                b"FGjp" => {
                    fg_jpeg = decode_jpeg_rgb(ch.data(&self.data));
                }
                _ => {}
            }
        }

        let bg_pix = bg_dec.and_then(|d| d.get_pixmap()).or(bg_jpeg);
        let fg_pix = fg_dec.and_then(|d| d.get_pixmap()).or(fg_jpeg);
        let mask = jb2_img.as_ref().map(jb2_to_mask);

        // Downscale oversized pages cleanly when scale < 1 or image exceeds 2400px on long edge.
        let clamped_scale = if scale.is_finite() && scale > 0.05 {
            scale.min(1.0)
        } else {
            1.0
        };
        let auto_cap = if w.max(h) > 2600 {
            2600.0 / (w.max(h) as f32)
        } else {
            1.0
        };
        let eff_scale = clamped_scale.min(auto_cap);

        let out_w = ((w as f32 * eff_scale).round() as usize).max(1);
        let out_h = ((h as f32 * eff_scale).round() as usize).max(1);
        let rgba = compose_mrc(
            w,
            h,
            out_w,
            out_h,
            bg_pix.as_ref(),
            fg_pix.as_ref(),
            mask.as_ref(),
            fgbz.as_ref(),
            jb2_img.as_ref(),
        );

        let rot = (4 - (page.info.rotation & 3)) & 3;
        let (rw, rh, rot_rgba) = rotate_rgba(&rgba, out_w, out_h, rot);
        Ok((rw as u32, rh as u32, rot_rgba))
    }
}

impl BookDocument for DjvuDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Djvu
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
            "DjVu adalah dokumen fixed-layout; gunakan render_fixed_page".to_string(),
        ))
    }

    fn load_asset(&self, _path: &str) -> YomiriResult<AssetBytes> {
        Err(YomiriError::NotFound(
            "DjVu menyajikan halaman melalui render_fixed_page".to_string(),
        ))
    }

    fn render_fixed_page(&self, page: usize, scale: f32) -> YomiriResult<RenderedPage> {
        let bucket = ((scale.clamp(0.25, 2.0) * 100.0).round() as u32).clamp(25, 200);
        let key = (page, bucket);
        if let Ok(guard) = self.render_cache.lock()
            && let Some(hit) = guard.get(key)
        {
            return Ok(hit);
        }
        let (rw, rh, rgba) = self.render_page_rgba(page, scale)?;
        let png_bytes = encode_rgba_png(rw, rh, &rgba)?;
        let rendered = RenderedPage {
            page_index: page,
            mime_type: "image/png".to_string(),
            image_bytes: png_bytes,
            width: rw,
            height: rh,
        };
        if let Ok(mut guard) = self.render_cache.lock() {
            guard.insert(key, rendered.clone());
        }
        Ok(rendered)
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        self.pages
            .iter()
            .map(|p| {
                let info = p.info;
                if (info.rotation & 1) == 1 {
                    (info.height as u32, info.width as u32)
                } else {
                    (info.width as u32, info.height as u32)
                }
            })
            .collect()
    }

    fn fixed_page_text_overlay(&self, page: usize) -> Option<Vec<FixedTextSpan>> {
        let p = self.pages.get(page)?;
        let layer = self.get_text_layer(page);
        let mut leaves = Vec::new();
        flatten_leaf_zones(&layer.zones, &mut leaves);
        let pw = p.info.width.max(1) as f32;
        let ph = p.info.height.max(1) as f32;
        Some(
            leaves
                .into_iter()
                .map(|z| FixedTextSpan {
                    text: z.text.clone(),
                    x: (z.x as f32 / pw).clamp(0.0, 1.0),
                    y: (z.y as f32 / ph).clamp(0.0, 1.0),
                    w: (z.width as f32 / pw).clamp(0.0, 1.0),
                    h: (z.height as f32 / ph).clamp(0.0, 1.0),
                })
                .collect(),
        )
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        if let Some(th) = self.thumbnail_chunks.first()
            && let Ok(Some(pix)) = decode_iw44(th.data(&self.data))
        {
            let mut rgba = Vec::with_capacity(pix.width * pix.height * 4);
            for rgb in pix.rgb.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            if let Ok(png) = encode_rgba_png(pix.width as u32, pix.height as u32, &rgba) {
                return Ok(Some(AssetBytes {
                    mime_type: "image/png".to_string(),
                    data: png,
                }));
            }
        }
        if let Ok((rw, rh, rgba)) = self.render_page_rgba(0, 0.35)
            && let Ok(png) = encode_rgba_png(rw, rh, &rgba)
        {
            return Ok(Some(AssetBytes {
                mime_type: "image/png".to_string(),
                data: png,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        Ok(self.get_text_layer(section).text)
    }
}

fn read_page_info(data: &[u8], chunks: &[IffChunk]) -> YomiriResult<DjvuPageInfo> {
    let info_chunk = chunks
        .iter()
        .find(|c| &c.id == b"INFO")
        .ok_or_else(|| YomiriError::ParseError("Halaman DjVu tanpa chunk INFO".to_string()))?;
    let raw = info_chunk.data(data);
    if raw.len() < 5 {
        return Err(YomiriError::ParseError(
            "Chunk INFO DjVu terlalu pendek".to_string(),
        ));
    }
    let width = usize::from(u16::from_be_bytes([raw[0], raw[1]]));
    let height = usize::from(u16::from_be_bytes([raw[2], raw[3]]));
    if width == 0 || height == 0 {
        return Err(YomiriError::ParseError(
            "Dimensi halaman DjVu bernilai nol".to_string(),
        ));
    }
    let mut version = u16::from(raw[4]);
    if raw.len() >= 6 && raw[5] != 0xFF {
        version = (u16::from(raw[5]) << 8) | u16::from(raw[4]);
    }
    let flags = if raw.len() >= 10 { raw[9] } else { 0 };
    let rotation = match flags & 0x7 {
        6 => 1,
        2 => 2,
        5 => 3,
        _ => 0,
    };
    Ok(DjvuPageInfo {
        width,
        height,
        rotation,
        version,
    })
}

fn parse_dirm(data: &[u8]) -> YomiriResult<(bool, Vec<DjvuDirEntry>)> {
    if data.len() < 3 {
        return Err(YomiriError::ParseError("DIRM terlalu pendek".to_string()));
    }
    let bundled = (data[0] & 0x80) != 0;
    let version = data[0] & 0x7F;
    let count = usize::from(read_u16_be(data, 1)?);
    let mut pos = 3usize;
    let mut entries = Vec::with_capacity(count.min(16_384));

    for _ in 0..count {
        let mut offset = 0usize;
        if bundled {
            offset = read_u32_be(data, pos)? as usize;
            pos += 4;
            if version == 0 {
                pos += 3;
            }
            if offset == 0 {
                return Err(YomiriError::ParseError(
                    "Offset DIRM DjVu bernilai nol".to_string(),
                ));
            }
        }
        entries.push(DjvuDirEntry {
            id: String::new(),
            name: String::new(),
            title: String::new(),
            offset,
            entry_type: 0,
            chunk: None,
        });
    }

    let payload = bzz_decode(&data[pos..])?;
    let mut p = 0usize;
    if version > 0 {
        p = p.saturating_add(entries.len() * 3);
    }
    let mut flags_list = Vec::with_capacity(entries.len());
    for entry in &mut entries {
        let fl = *payload.get(p).unwrap_or(&0);
        p += 1;
        entry.entry_type = fl & 0x3F;
        flags_list.push(fl);
    }
    for (entry, fl) in entries.iter_mut().zip(flags_list) {
        let (id, next) = read_cstr(&payload, p);
        entry.id = id;
        p = next;
        if (fl & 0x80) != 0 {
            let (name, next) = read_cstr(&payload, p);
            entry.name = name;
            p = next;
        } else {
            entry.name = entry.id.clone();
        }
        if (fl & 0x40) != 0 {
            let (title, next) = read_cstr(&payload, p);
            entry.title = title;
            p = next;
        } else {
            entry.title = entry.id.clone();
        }
    }
    Ok((bundled, entries))
}

fn parse_fgbz(data: &[u8]) -> YomiriResult<DjvuFgbz> {
    if data.len() < 3 {
        return Err(YomiriError::ParseError("FGbz terlalu pendek".to_string()));
    }
    let version = data[0];
    if (version & 0x7F) != 0 {
        return Err(YomiriError::ParseError(
            "Versi FGbz tidak valid".to_string(),
        ));
    }
    let palette_size = usize::from(u16::from_be_bytes([data[1], data[2]]));
    let mut pos = 3usize;
    if pos + palette_size * 3 > data.len() {
        return Err(YomiriError::ParseError("Palet FGbz terpotong".to_string()));
    }
    let mut palette = vec![0u8; palette_size * 3];
    for i in 0..palette_size {
        let b = data[pos];
        let g = data[pos + 1];
        let r = data[pos + 2];
        pos += 3;
        palette[i * 3] = r;
        palette[i * 3 + 1] = g;
        palette[i * 3 + 2] = b;
    }
    let mut color_index = Vec::new();
    if (version & 0x80) != 0 && pos + 3 <= data.len() {
        let datasize = read_u24_be(data, pos)? as usize;
        pos += 3;
        let payload = bzz_decode(&data[pos..])?;
        color_index.reserve(datasize.min(payload.len() / 2));
        for i in 0..datasize {
            if i * 2 + 1 >= payload.len() {
                break;
            }
            color_index.push(usize::from(u16::from_be_bytes([
                payload[i * 2],
                payload[i * 2 + 1],
            ])));
        }
    }
    Ok(DjvuFgbz {
        palette,
        color_index,
    })
}

/// Decodes JPEG (`BGjp`/`FGjp`) into top-down RGB directly via pure-Rust `zune-jpeg` (no flip!).
fn decode_jpeg_rgb(data: &[u8]) -> Option<Iw44Pixmap> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut dec = JpegDecoder::new_with_options(Cursor::new(data), opts);
    let pixels = dec.decode().ok()?;
    let info = dec.info()?;
    Some(Iw44Pixmap {
        width: usize::from(info.width),
        height: usize::from(info.height),
        rgb: pixels,
    })
}

fn compute_red(w: usize, h: usize, rw: usize, rh: usize) -> Option<usize> {
    (1..=12).find(|&red| w.div_ceil(red) == rw && h.div_ceil(red) == rh)
}

#[allow(clippy::too_many_arguments)]
fn compose_mrc(
    page_w: usize,
    page_h: usize,
    out_w: usize,
    out_h: usize,
    bg: Option<&Iw44Pixmap>,
    fg: Option<&Iw44Pixmap>,
    mask: Option<&jb2::Jb2Mask>,
    fgbz: Option<&DjvuFgbz>,
    jb2_img: Option<&Jb2ImageData>,
) -> Vec<u8> {
    let mut rgba = vec![255u8; out_w * out_h * 4];
    let step_x = page_w as f32 / out_w as f32;
    let step_y = page_h as f32 / out_h as f32;

    let fg_red = fg.and_then(|f| compute_red(page_w, page_h, f.width, f.height));
    let use_palette = fg_red.is_none() && fgbz.is_some() && jb2_img.is_some();

    // Area-averaged mask coverage for crisp text strokes at any scale
    let cell_area = (step_x * step_y).max(1.0);
    let coverage = if let Some(m) = mask
        && !use_palette
    {
        let mut cov = vec![0u16; out_w * out_h];
        let col_cell: Vec<usize> = (0..m.width)
            .map(|x| ((x as f32 / step_x) as usize).min(out_w - 1))
            .collect();
        for y in 0..m.height.min(page_h) {
            let oy = ((y as f32 / step_y) as usize).min(out_h - 1);
            let dst_row = oy * out_w;
            let src_row = y * m.width;
            for (x, &ox) in col_cell.iter().enumerate() {
                if m.bits[src_row + x] != 0 {
                    cov[dst_row + ox] = cov[dst_row + ox].saturating_add(1);
                }
            }
        }
        Some(cov)
    } else {
        None
    };

    for oy in 0..out_h {
        let ny = (oy as f32 + 0.5) * step_y - 0.5;
        let out_row = oy * out_w * 4;
        for ox in 0..out_w {
            let nx = (ox as f32 + 0.5) * step_x - 0.5;
            let o = out_row + ox * 4;

            let (mut r, mut g, mut b) = if let Some(bg_p) = bg
                && bg_p.width > 0
                && bg_p.height > 0
            {
                sample_bilinear(bg_p, nx, ny, page_w as f32, page_h as f32)
            } else {
                (255.0, 255.0, 255.0)
            };

            if let Some(ref cov) = coverage {
                let hits = cov[oy * out_w + ox];
                if hits > 0 {
                    let ratio = (f32::from(hits) / cell_area).min(1.0);
                    let (fr, fg_c, fb) = if let (Some(fg_p), Some(red)) = (fg, fg_red) {
                        let mx = (nx.round() as isize).clamp(0, page_w as isize - 1) as usize;
                        let my = (ny.round() as isize).clamp(0, page_h as isize - 1) as usize;
                        let fx = (mx / red).min(fg_p.width - 1);
                        let fy = fg_p.height - 1 - ((page_h - 1 - my) / red).min(fg_p.height - 1);
                        let s = (fy * fg_p.width + fx) * 3;
                        (
                            f32::from(fg_p.rgb[s]),
                            f32::from(fg_p.rgb[s + 1]),
                            f32::from(fg_p.rgb[s + 2]),
                        )
                    } else {
                        (0.0, 0.0, 0.0)
                    };
                    r += (fr - r) * ratio;
                    g += (fg_c - g) * ratio;
                    b += (fb - b) * ratio;
                }
            }

            rgba[o] = r.round().clamp(0.0, 255.0) as u8;
            rgba[o + 1] = g.round().clamp(0.0, 255.0) as u8;
            rgba[o + 2] = b.round().clamp(0.0, 255.0) as u8;
            rgba[o + 3] = 255;
        }
    }

    if use_palette && let (Some(pal), Some(img), Some(m)) = (fgbz, jb2_img, mask) {
        let count = img.blits.len().min(pal.color_index.len());
        for i in 0..count {
            let blit = img.blits[i];
            let Some(bm) = img
                .shapes
                .get(blit.shape_index)
                .and_then(|s| s.bitmap.as_ref())
            else {
                continue;
            };
            let ci = pal.color_index[i];
            if ci * 3 + 2 >= pal.palette.len() {
                continue;
            }
            let cr = pal.palette[ci * 3];
            let cg = pal.palette[ci * 3 + 1];
            let cb = pal.palette[ci * 3 + 2];
            for y in 0..bm.rows {
                let ny = page_h as i32 - 1 - (blit.bottom + y as i32);
                if ny < 0 || ny >= page_h as i32 {
                    continue;
                }
                let src = bm.row_offset(y as isize);
                let mask_row = ny as usize * m.width;
                for x in 0..bm.columns {
                    if bm.data[src + x] == 0 {
                        continue;
                    }
                    let nx = blit.left + x as i32;
                    if nx < 0 || nx >= page_w as i32 {
                        continue;
                    }
                    if m.bits.get(mask_row + nx as usize).copied().unwrap_or(0) == 0 {
                        continue;
                    }
                    let ox = ((nx as f32 / step_x) as usize).min(out_w - 1);
                    let oy = ((ny as f32 / step_y) as usize).min(out_h - 1);
                    let o = (oy * out_w + ox) * 4;
                    rgba[o] = cr;
                    rgba[o + 1] = cg;
                    rgba[o + 2] = cb;
                }
            }
        }
    }

    rgba
}

fn sample_bilinear(
    pix: &Iw44Pixmap,
    nx: f32,
    ny: f32,
    page_w: f32,
    page_h: f32,
) -> (f32, f32, f32) {
    let fx = ((nx + 0.5) * (pix.width as f32 / page_w) - 0.5).clamp(0.0, (pix.width - 1) as f32);
    let fy = ((ny + 0.5) * (pix.height as f32 / page_h) - 0.5).clamp(0.0, (pix.height - 1) as f32);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(pix.width - 1);
    let y1 = (y0 + 1).min(pix.height - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let s00 = (y0 * pix.width + x0) * 3;
    let s10 = (y0 * pix.width + x1) * 3;
    let s01 = (y1 * pix.width + x0) * 3;
    let s11 = (y1 * pix.width + x1) * 3;

    let interp = |c: usize| -> f32 {
        let top = f32::from(pix.rgb[s00 + c])
            + (f32::from(pix.rgb[s10 + c]) - f32::from(pix.rgb[s00 + c])) * tx;
        let bot = f32::from(pix.rgb[s01 + c])
            + (f32::from(pix.rgb[s11 + c]) - f32::from(pix.rgb[s01 + c])) * tx;
        top + (bot - top) * ty
    };
    (interp(0), interp(1), interp(2))
}

fn rotate_rgba(rgba: &[u8], w: usize, h: usize, rot: u8) -> (usize, usize, Vec<u8>) {
    let r = rot & 3;
    if r == 0 {
        return (w, h, rgba.to_vec());
    }
    let (out_w, out_h) = if r % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; out_w * out_h * 4];
    for y in 0..h {
        for x in 0..w {
            let s = (y * w + x) * 4;
            let (dx, dy) = match r {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            let d = (dy * out_w + dx) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (out_w, out_h, out)
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> YomiriResult<Vec<u8>> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| YomiriError::ParseError(format!("PNG header error: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| YomiriError::ParseError(format!("PNG encode error: {e}")))?;
    }
    Ok(buf)
}

fn collect_annotation_text(data: &[u8], page: &DjvuPageRec) -> String {
    let mut out = String::new();
    for ch in page.included_chunks.iter().chain(page.chunks.iter()) {
        if &ch.id == b"ANTz"
            && let Ok(raw) = bzz_decode(ch.data(data))
        {
            out.push_str(&String::from_utf8_lossy(&raw));
        } else if &ch.id == b"ANTa" {
            out.push_str(&String::from_utf8_lossy(ch.data(data)));
        }
    }
    out
}

fn convert_outline(
    nodes: &[DjvuOutlineNode],
    page_entries: &[DjvuDirEntry],
    all_entries: &[DjvuDirEntry],
    seq: &mut usize,
) -> Vec<TocNode> {
    nodes
        .iter()
        .map(|n| {
            *seq += 1;
            let page_idx = resolve_djvu_page_index(&n.href, page_entries, all_entries);
            TocNode {
                id: format!("djvu-toc-{}", *seq),
                label: n.label.clone(),
                href: page_idx
                    .map(|p| format!("page-{}", p + 1))
                    .unwrap_or_else(|| n.href.clone()),
                section_index: page_idx,
                children: convert_outline(&n.children, page_entries, all_entries, seq),
            }
        })
        .collect()
}

fn resolve_djvu_page_index(
    url: &str,
    page_entries: &[DjvuDirEntry],
    all_entries: &[DjvuDirEntry],
) -> Option<usize> {
    if url.is_empty() {
        return None;
    }
    let file_id = if let Some(rest) = url.strip_prefix('#') {
        rest.split('#').next().unwrap_or("")
    } else {
        let base = url.split('#').next().unwrap_or("");
        base.rsplit(['/', '\\']).next().unwrap_or(base)
    };
    if file_id.is_empty() {
        return None;
    }
    if let Ok(page_num) = file_id.parse::<usize>()
        && page_num >= 1
        && page_num <= page_entries.len()
    {
        return Some(page_num - 1);
    }
    if let Some(pos) = page_entries
        .iter()
        .position(|e| e.id == file_id || e.name == file_id)
    {
        return Some(pos);
    }
    all_entries
        .iter()
        .find(|e| (e.id == file_id || e.name == file_id) && e.entry_type == FILE_TYPE_PAGE)
        .and_then(|found| page_entries.iter().position(|e| e.id == found.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_iff_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(payload);
        if (payload.len() & 1) == 1 {
            out.push(0);
        }
    }

    #[test]
    fn iw44_grayscale_polarity_maps_white_and_black_accurately() {
        assert_eq!(iw44::grayscale_luma_to_rgb(127), 255);
        assert_eq!(iw44::grayscale_luma_to_rgb(0), 128);
        assert_eq!(iw44::grayscale_luma_to_rgb(-128), 0);
    }

    #[test]
    fn jb2_ensure_border_preserves_exact_rows_without_shifting() {
        let mut bm = jb2::Jb2Bitmap::new(3, 4, 1);
        let r0 = bm.row_offset(0);
        bm.data[r0 + 1] = 1;
        let r2 = bm.row_offset(2);
        bm.data[r2 + 3] = 1;
        bm.ensure_border(4);
        assert_eq!(bm.pixel(0, 1), 1);
        assert_eq!(bm.pixel(1, 1), 0);
        assert_eq!(bm.pixel(2, 3), 1);
    }

    #[test]
    fn parses_synthetic_single_page_djvu_renders_png_and_extracts_text_zones() {
        let mut form_body = Vec::new();
        form_body.extend_from_slice(b"DJVU");

        // INFO chunk: 100x120, ver 24, dpi 300, gamma 2.2, flags 1 (0 deg)
        let info: [u8; 10] = [0, 100, 0, 120, 24, 0, 0x2C, 0x01, 22, 1];
        push_iff_chunk(&mut form_body, b"INFO", &info);

        // ANTa metadata chunk
        let anta = br#"(metadata (title "Arsip DjVu") (author "Budi"))"#;
        push_iff_chunk(&mut form_body, b"ANTa", anta);

        // TXTa hidden text + root page zone + 1 word child zone
        let txt = b"Halo DjVu";
        let mut txta = Vec::new();
        txta.extend_from_slice(&[0, 0, txt.len() as u8]);
        txta.extend_from_slice(txt);
        txta.push(1); // version 1
        // Root page zone (type 1): x=0, y=0, w=100, h=120, text_start=0, text_len=9, children=1
        txta.push(1);
        for v in [0i32, 0, 100, 120, 0] {
            txta.extend_from_slice(&((v + 0x8000) as u16).to_be_bytes());
        }
        txta.extend_from_slice(&[0, 0, 9]);
        txta.extend_from_slice(&[0, 0, 1]);
        // Word child zone (type 6): relative to parent top-left: x=10, y_from_top=20 -> y_rel=20, w=60, h=18
        txta.push(6);
        for v in [10i32, 20, 60, 18, 0] {
            txta.extend_from_slice(&((v + 0x8000) as u16).to_be_bytes());
        }
        txta.extend_from_slice(&[0, 0, 9]);
        txta.extend_from_slice(&[0, 0, 0]);
        push_iff_chunk(&mut form_body, b"TXTa", &txta);

        let mut file = Vec::new();
        file.extend_from_slice(b"AT&T");
        push_iff_chunk(&mut file, b"FORM", &form_body);

        let doc = DjvuDocument::from_bytes(file, "fallback".to_string()).expect("open djvu");
        assert_eq!(doc.metadata().title, "Arsip DjVu");
        assert_eq!(doc.metadata().author, "Budi");
        assert_eq!(doc.page_dimensions(), vec![(100, 120)]);
        assert_eq!(doc.extract_plain_text(0).unwrap(), "Halo DjVu");

        let spans = doc.fixed_page_text_overlay(0).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "Halo DjVu");
        assert!((spans[0].x - 0.1).abs() < 0.02);

        let rendered = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(rendered.mime_type, "image/png");
        assert_eq!(rendered.width, 100);
        assert_eq!(rendered.height, 120);
        assert!(rendered.image_bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
