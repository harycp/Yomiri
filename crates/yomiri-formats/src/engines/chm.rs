//! Native 100% pure-Rust Microsoft Compiled HTML Help (`.chm` / ITSS / ITSF) document engine.
//!
//! Key guarantees:
//! - Uses `LayoutMode::Reflowable` (never forces fixed-layout on HTML CHMs!).
//! - Zero C dependencies: parses ITSF + ITSP + PMGL + `ControlData` + `ResetTable` + `lzxd`
//!   with frame-group reset alignment and bounded reset-group caching.
//! - Eliminates mojibake with priority encoding detection:
//!   BOM -> HTML `<meta charset>` -> strict UTF-8 -> `#SYSTEM` LCID / GDI charset -> ITSF LCID -> Win-1252.
//! - Parses `.hhc` (preserving folder TOC nodes!), Binary TOC (`/#TOCIDX` + `/#TOPICS` + `/#STRINGS`
//!   + `/#URLTBL` + `/#URLSTR`), and `.hhk` fallback.
//! - Orders spine by DFS TOC traversal + `default_topic` + natural sort for unreferenced pages.
//! - Resolves relative links & assets against the current HTML file's directory and rewrites
//!   self-referential `ms-its:` / `mk:@MSITStore:` links cleanly.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::Path,
    sync::Mutex,
};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};
use lzxd::{Lzxd, WindowSize};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload, SectionStylesheet,
    media_util::{decode_html_entities, natural_cmp, sniff_image_mime},
    sanitize::{
        extract_body_inner, extract_inline_styles, extract_linked_stylesheet_hrefs,
        guess_mime_type, resolve_relative_path, sanitize_book_html, strip_html_to_plain_text,
    },
};

const MAX_CACHE_GROUPS: usize = 64;

#[derive(Debug, Clone)]
struct ChmEntry {
    path: String,
    section: u64,
    offset: u64,
    length: u64,
}

#[derive(Debug, Clone)]
struct LzxConfig {
    window_size: WindowSize,
    reset_interval: u64,
    block_len: u64,
    uncompressed_len: u64,
    compressed_len: u64,
    content_section0_offset: u64,
    reset_offsets: Vec<u64>,
}

#[derive(Debug, Default)]
struct LzxGroupCache {
    groups: HashMap<usize, Vec<u8>>,
    lru: VecDeque<usize>,
}

impl LzxGroupCache {
    fn get(&self, group_idx: usize) -> Option<&[u8]> {
        self.groups.get(&group_idx).map(Vec::as_slice)
    }

    fn insert(&mut self, group_idx: usize, data: Vec<u8>) {
        if self.groups.contains_key(&group_idx) {
            return;
        }
        if self.lru.len() >= MAX_CACHE_GROUPS
            && let Some(evict) = self.lru.pop_front()
        {
            self.groups.remove(&evict);
        }
        self.lru.push_back(group_idx);
        self.groups.insert(group_idx, data);
    }
}

struct ChmArchive {
    raw: Vec<u8>,
    content_offset: u64,
    itsf_lcid: u32,
    entries: Vec<ChmEntry>,
    by_lower: HashMap<String, usize>,
    lzx: Option<LzxConfig>,
    cache: Mutex<LzxGroupCache>,
}

impl ChmArchive {
    fn parse(raw: Vec<u8>) -> YomiriResult<Self> {
        if raw.len() < 96 || &raw[0..4] != b"ITSF" {
            return Err(YomiriError::ParseError(
                "Header ITSF CHM tidak valid".to_string(),
            ));
        }
        let version = read_u32_le(&raw, 4).unwrap_or(0);
        let itsf_lcid = read_u32_le(&raw, 20).unwrap_or(0x0409);

        // Header section table at offset 56: sec0 (offset, len), sec1 (dir_offset, dir_len)
        let dir_offset = read_u64_le(&raw, 72).unwrap_or(0);
        let dir_len = read_u64_le(&raw, 80).unwrap_or(0);
        let content_offset = if version >= 3 && raw.len() >= 96 {
            read_u64_le(&raw, 88).unwrap_or(dir_offset + dir_len)
        } else {
            dir_offset.saturating_add(dir_len)
        };

        let dir_off = usize::try_from(dir_offset)
            .map_err(|_| YomiriError::ParseError("Offset direktori CHM tidak valid".into()))?;
        if dir_off + 84 > raw.len() || &raw[dir_off..dir_off + 4] != b"ITSP" {
            return Err(YomiriError::ParseError(
                "Header ITSP direktori CHM tidak ditemukan".to_string(),
            ));
        }

        let itsp_hdr_len = read_u32_le(&raw, dir_off + 8).unwrap_or(84) as usize;
        let chunk_size = read_u32_le(&raw, dir_off + 16).unwrap_or(4096) as usize;
        let num_chunks = read_u32_le(&raw, dir_off + 44).unwrap_or(0) as usize;
        let itsp_lcid = read_u32_le(&raw, dir_off + 60).unwrap_or(itsf_lcid);
        let effective_lcid = if itsf_lcid != 0 { itsf_lcid } else { itsp_lcid };

        if chunk_size < 64 {
            return Err(YomiriError::ParseError(
                "Ukuran chunk PMGL CHM tidak valid".to_string(),
            ));
        }

        let chunks_start = dir_off.saturating_add(itsp_hdr_len);
        let mut entries = Vec::new();
        let mut by_lower = HashMap::new();

        for idx in 0..num_chunks {
            let c_start = chunks_start.saturating_add(idx.saturating_mul(chunk_size));
            let c_end = c_start.saturating_add(chunk_size);
            if c_end > raw.len() {
                break;
            }
            let chunk = &raw[c_start..c_end];
            if &chunk[0..4] != b"PMGL" {
                continue;
            }
            let free_space = read_u32_le(chunk, 4).unwrap_or(0) as usize;
            let limit = chunk_size.saturating_sub(free_space).min(chunk_size);
            let mut pos = 20usize; // PMGL header is 20 bytes

            while pos < limit {
                let Some(name_len) =
                    read_encint(chunk, &mut pos).and_then(|v| usize::try_from(v).ok())
                else {
                    break;
                };
                if name_len == 0 || pos.saturating_add(name_len) > limit {
                    break;
                }
                let raw_name = &chunk[pos..pos + name_len];
                pos += name_len;
                let Some(section) = read_encint(chunk, &mut pos) else {
                    break;
                };
                let Some(offset) = read_encint(chunk, &mut pos) else {
                    break;
                };
                let Some(length) = read_encint(chunk, &mut pos) else {
                    break;
                };

                let path = String::from_utf8_lossy(raw_name).replace('\\', "/");
                let key = normalize_chm_key(&path);
                let e_idx = entries.len();
                entries.push(ChmEntry {
                    path,
                    section,
                    offset,
                    length,
                });
                by_lower.entry(key).or_insert(e_idx);
            }
        }

        let mut archive = Self {
            raw,
            content_offset,
            itsf_lcid: effective_lcid,
            entries,
            by_lower,
            lzx: None,
            cache: Mutex::new(LzxGroupCache::default()),
        };

        archive.lzx = archive.parse_lzx_config();
        Ok(archive)
    }

    fn find_entry(&self, path: &str) -> Option<&ChmEntry> {
        let key = normalize_chm_key(path);
        self.by_lower.get(&key).and_then(|&i| self.entries.get(i))
    }

    fn read_section0_slice(&self, offset: u64, length: u64) -> YomiriResult<&[u8]> {
        let start = usize::try_from(self.content_offset.saturating_add(offset))
            .map_err(|_| YomiriError::ParseError("Offset CHM meluap".into()))?;
        let len = usize::try_from(length)
            .map_err(|_| YomiriError::ParseError("Panjang CHM meluap".into()))?;
        let end = start.saturating_add(len);
        if end > self.raw.len() {
            return Err(YomiriError::ParseError(
                "Rentang baca CHM melebihi ukuran berkas".to_string(),
            ));
        }
        Ok(&self.raw[start..end])
    }

    fn parse_lzx_config(&self) -> Option<LzxConfig> {
        let ctrl_entry = self.find_entry("::DataSpace/Storage/MSCompressed/ControlData")?;
        let ctrl = self
            .read_section0_slice(ctrl_entry.offset, ctrl_entry.length)
            .ok()?;
        if ctrl.len() < 28 || &ctrl[4..8] != b"LZXC" {
            return None;
        }
        let ver = read_u32_le(ctrl, 8).unwrap_or(2);
        let mut reset_interval = u64::from(read_u32_le(ctrl, 12).unwrap_or(2));
        let mut win_size = read_u32_le(ctrl, 16).unwrap_or(2);
        if ver == 2 {
            if reset_interval < 0x8000 {
                reset_interval = reset_interval.saturating_mul(0x8000);
            }
            if win_size < 0x8000 {
                win_size = win_size.saturating_mul(0x8000);
            }
        }
        let window_bits = win_size.trailing_zeros().clamp(15, 21);
        let window_size = match window_bits {
            15 => WindowSize::KB32,
            16 => WindowSize::KB64,
            17 => WindowSize::KB128,
            18 => WindowSize::KB256,
            19 => WindowSize::KB512,
            20 => WindowSize::MB1,
            _ => WindowSize::MB2,
        };

        let rt_entry = self.find_entry(
            "::DataSpace/Storage/MSCompressed/Transform/{7FC28940-9D31-11D0-9B27-00A0C91E9C7C}/InstanceData/ResetTable",
        )?;
        let rt = self
            .read_section0_slice(rt_entry.offset, rt_entry.length)
            .ok()?;
        if rt.len() < 40 {
            return None;
        }
        let block_count = read_u32_le(rt, 4).unwrap_or(0) as usize;
        let table_off = read_u32_le(rt, 12).unwrap_or(40) as usize;
        let uncompressed_len = read_u64_le(rt, 16).unwrap_or(0);
        let compressed_len = read_u64_le(rt, 24).unwrap_or(0);
        let block_len = read_u64_le(rt, 32).unwrap_or(0x8000).max(1);

        let mut reset_offsets = Vec::with_capacity(block_count);
        for i in 0..block_count {
            let off = table_off + i * 8;
            if let Some(val) = read_u64_le(rt, off) {
                reset_offsets.push(val);
            } else {
                break;
            }
        }

        let content_entry = self.find_entry("::DataSpace/Storage/MSCompressed/Content")?;
        Some(LzxConfig {
            window_size,
            reset_interval: reset_interval.max(block_len),
            block_len,
            uncompressed_len,
            compressed_len: compressed_len.min(content_entry.length),
            content_section0_offset: content_entry.offset,
            reset_offsets,
        })
    }

    fn read_entry_bytes(&self, entry: &ChmEntry) -> YomiriResult<Vec<u8>> {
        if entry.length == 0 {
            return Ok(Vec::new());
        }
        if entry.section == 0 {
            return Ok(self
                .read_section0_slice(entry.offset, entry.length)?
                .to_vec());
        }
        let cfg = self.lzx.as_ref().ok_or_else(|| {
            YomiriError::ParseError("Stream MSCompressed LZX CHM tidak tersedia".to_string())
        })?;
        self.read_compressed_range(cfg, entry.offset, entry.length)
    }

    fn read_by_path(&self, path: &str) -> YomiriResult<Vec<u8>> {
        let entry = self
            .find_entry(path)
            .ok_or_else(|| YomiriError::NotFound(format!("Entri CHM tidak ditemukan: {path}")))?;
        self.read_entry_bytes(entry)
    }

    fn read_compressed_range(
        &self,
        cfg: &LzxConfig,
        offset: u64,
        length: u64,
    ) -> YomiriResult<Vec<u8>> {
        let frames_per_reset = (cfg.reset_interval / cfg.block_len).max(1) as usize;
        let group_uncomp_size = cfg.block_len.saturating_mul(frames_per_reset as u64);
        let end_off = offset.saturating_add(length).min(cfg.uncompressed_len);
        if offset >= end_off {
            return Ok(Vec::new());
        }

        let first_group = (offset / group_uncomp_size) as usize;
        let last_group = ((end_off - 1) / group_uncomp_size) as usize;
        let mut out = Vec::with_capacity(usize::try_from(end_off - offset).unwrap_or(0));

        for g in first_group..=last_group {
            let group_bytes = self.decode_lzx_group(cfg, g, frames_per_reset)?;
            let g_start = (g as u64).saturating_mul(group_uncomp_size);
            let slice_start = usize::try_from(offset.saturating_sub(g_start)).unwrap_or(0);
            let slice_end = usize::try_from(end_off.saturating_sub(g_start))
                .unwrap_or(group_bytes.len())
                .min(group_bytes.len());
            if slice_start < slice_end {
                out.extend_from_slice(&group_bytes[slice_start..slice_end]);
            }
        }
        Ok(out)
    }

    fn decode_lzx_group(
        &self,
        cfg: &LzxConfig,
        group_idx: usize,
        frames_per_reset: usize,
    ) -> YomiriResult<Vec<u8>> {
        if let Ok(guard) = self.cache.lock()
            && let Some(cached) = guard.get(group_idx)
        {
            return Ok(cached.to_vec());
        }

        let content_bytes =
            self.read_section0_slice(cfg.content_section0_offset, cfg.compressed_len)?;
        let first_frame = group_idx * frames_per_reset;
        let last_frame = (first_frame + frames_per_reset).min(cfg.reset_offsets.len());
        if first_frame >= last_frame {
            return Ok(Vec::new());
        }

        let mut lzxd = Lzxd::new(cfg.window_size);
        let mut decoded_group =
            Vec::with_capacity((last_frame - first_frame).saturating_mul(cfg.block_len as usize));

        for f in first_frame..last_frame {
            let c_start = usize::try_from(cfg.reset_offsets[f]).unwrap_or(0);
            let c_end = cfg
                .reset_offsets
                .get(f + 1)
                .and_then(|&v| usize::try_from(v).ok())
                .unwrap_or(content_bytes.len())
                .min(content_bytes.len());
            if c_start >= c_end {
                break;
            }
            let frame_uncomp_off = (f as u64).saturating_mul(cfg.block_len);
            let expected = cfg
                .block_len
                .min(cfg.uncompressed_len.saturating_sub(frame_uncomp_off))
                as usize;
            if expected == 0 {
                break;
            }
            let frame_out = lzxd
                .decompress_next(&content_bytes[c_start..c_end], expected)
                .map_err(|e| YomiriError::ParseError(format!("Dekompresi LZX CHM gagal: {e}")))?;
            decoded_group.extend_from_slice(frame_out);
        }

        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(group_idx, decoded_group.clone());
        }
        Ok(decoded_group)
    }
}

#[derive(Debug, Default)]
struct ChmSystemInfo {
    toc_file: Option<String>,
    index_file: Option<String>,
    default_topic: Option<String>,
    title: Option<String>,
    lcid: Option<u32>,
    gdi_charset: Option<u8>,
}

pub struct ChmDocument {
    archive: ChmArchive,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_paths: Vec<String>,
    section_index_by_key: HashMap<String, usize>,
    default_encoding: &'static encoding_rs::Encoding,
    cover_path: Option<String>,
}

impl ChmDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let raw = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled CHM")
            .to_string();
        Self::from_bytes(raw, fallback_title)
    }

    pub fn from_bytes(raw: Vec<u8>, fallback_title: String) -> YomiriResult<Self> {
        let archive = ChmArchive::parse(raw)?;
        let sys_bytes = archive.read_by_path("/#SYSTEM").ok();
        let sys_lcid_prelim = sys_bytes
            .as_deref()
            .and_then(extract_system_lcid)
            .unwrap_or(archive.itsf_lcid);
        let default_encoding = lcid_to_encoding(sys_lcid_prelim);
        let sys = sys_bytes
            .as_deref()
            .map(|b| parse_chm_system(b, default_encoding))
            .unwrap_or_default();

        let default_encoding = sys
            .lcid
            .map(lcid_to_encoding)
            .or_else(|| sys.gdi_charset.and_then(gdi_charset_to_encoding))
            .unwrap_or(default_encoding);

        // Collect all normal HTML entries
        let mut all_html_paths: Vec<String> = archive
            .entries
            .iter()
            .filter(|e| is_normal_chm_html(&e.path))
            .map(|e| e.path.clone())
            .collect();
        all_html_paths.sort_by(|a, b| natural_cmp(a, b));

        let mut all_html_by_key: HashMap<String, String> = HashMap::new();
        for p in &all_html_paths {
            all_html_by_key
                .entry(normalize_chm_key(p))
                .or_insert_with(|| p.clone());
        }

        // Parse TOC: 1) .hhc from #SYSTEM or shallowest *.hhc, 2) Binary /#TOCIDX, 3) .hhk
        let hhc_path = sys.toc_file.clone().or_else(|| {
            archive
                .entries
                .iter()
                .filter(|e| e.path.to_ascii_lowercase().ends_with(".hhc"))
                .min_by_key(|e| e.path.matches('/').count())
                .map(|e| e.path.clone())
        });

        let mut raw_toc: Vec<RawTocItem> = hhc_path
            .as_deref()
            .and_then(|p| archive.read_by_path(p).ok())
            .map(|bytes| {
                let text = decode_chm_text(&bytes, default_encoding);
                parse_hhc_sitemap(&text)
            })
            .unwrap_or_default();

        if raw_toc.is_empty() {
            raw_toc = parse_binary_tocidx(&archive, default_encoding).unwrap_or_default();
        }
        if raw_toc.is_empty()
            && let Some(ref hhk) = sys.index_file
            && let Ok(bytes) = archive.read_by_path(hhk)
        {
            let text = decode_chm_text(&bytes, default_encoding);
            raw_toc = parse_hhc_sitemap(&text);
        }

        // Build canonical spine: default_topic -> DFS TOC order -> remaining HTML sorted naturally
        let mut section_paths: Vec<String> = Vec::new();
        let mut seen_keys: HashSet<String> = HashSet::new();

        let mut push_if_html = |candidate: &str| {
            let clean = candidate.split('#').next().unwrap_or(candidate);
            let key = normalize_chm_key(clean);
            if let Some(real_path) = all_html_by_key.get(&key)
                && seen_keys.insert(key)
            {
                section_paths.push(real_path.clone());
            }
        };

        if let Some(ref def) = sys.default_topic {
            push_if_html(def);
        }
        fn walk_raw_toc(items: &[RawTocItem], push: &mut impl FnMut(&str)) {
            for item in items {
                if let Some(ref loc) = item.local {
                    push(loc);
                }
                walk_raw_toc(&item.children, push);
            }
        }
        walk_raw_toc(&raw_toc, &mut push_if_html);

        for p in &all_html_paths {
            let key = normalize_chm_key(p);
            if seen_keys.insert(key) {
                section_paths.push(p.clone());
            }
        }

        let mut section_index_by_key = HashMap::new();
        let mut sections = Vec::with_capacity(section_paths.len());
        for (idx, p) in section_paths.iter().enumerate() {
            let key = normalize_chm_key(p);
            section_index_by_key.insert(key, idx);
            let byte_size = archive.find_entry(p).map(|e| e.length).unwrap_or(0);
            sections.push(SectionInfo {
                index: idx,
                id: format!("chm-sec-{idx}"),
                href: p.trim_start_matches('/').to_string(),
                title: None,
                byte_size,
            });
        }

        // Convert raw TOC tree preserving folder nodes without `Local`!
        let mut toc_seq = 0usize;
        let mut toc = convert_raw_toc(&raw_toc, &section_index_by_key, &mut toc_seq);

        // Assign section titles from TOC
        let mut title_map = HashMap::new();
        collect_toc_titles(&toc, &mut title_map);
        for sec in &mut sections {
            if let Some(t) = title_map.get(&sec.index) {
                sec.title = Some(t.clone());
            }
        }
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|s| TocNode {
                    id: s.id.clone(),
                    label: s.title.clone().unwrap_or_else(|| {
                        s.href.rsplit('/').next().unwrap_or(&s.href).to_string()
                    }),
                    href: s.href.clone(),
                    section_index: Some(s.index),
                    children: Vec::new(),
                })
                .collect();
        }

        // Optional cover candidate (first image named cover* or first image in archive)
        let cover_path = archive
            .entries
            .iter()
            .find(|e| {
                let low = e.path.to_ascii_lowercase();
                (low.ends_with(".jpg") || low.ends_with(".jpeg") || low.ends_with(".png"))
                    && low.contains("cover")
            })
            .map(|e| e.path.clone());

        let title = sys
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_title);

        let metadata = BookMetadata {
            title,
            charset: Some(default_encoding.name().to_ascii_lowercase()),
            page_count: u32::try_from(sections.len()).unwrap_or(0),
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };

        Ok(Self {
            archive,
            metadata,
            toc,
            sections,
            section_paths,
            section_index_by_key,
            default_encoding,
            cover_path,
        })
    }
}

impl BookDocument for ChmDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Chm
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
        let raw_path = self
            .section_paths
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {index} out of bounds")))?;
        let raw_bytes = self.archive.read_by_path(raw_path)?;
        let decoded = decode_chm_text(&raw_bytes, self.default_encoding);

        let clean_path = raw_path.trim_start_matches('/').to_string();
        let base_dir = match clean_path.rsplit_once('/') {
            Some((dir, _)) => dir.to_string(),
            None => String::new(),
        };

        // Extract linked & inline stylesheets
        let mut stylesheets = Vec::new();
        for href in extract_linked_stylesheet_hrefs(&decoded) {
            let resolved = resolve_relative_path(&base_dir, strip_chm_protocol_prefix(&href));
            if let Ok(css_bytes) = self.archive.read_by_path(&resolved) {
                let css = decode_chm_text(&css_bytes, self.default_encoding);
                let css_dir = match resolved.rsplit_once('/') {
                    Some((d, _)) => d.to_string(),
                    None => String::new(),
                };
                stylesheets.push(SectionStylesheet {
                    base_path: css_dir,
                    css,
                });
            }
        }
        for css in extract_inline_styles(&decoded) {
            stylesheets.push(SectionStylesheet {
                base_path: base_dir.clone(),
                css,
            });
        }

        // Rewrite self-referential `ms-its:`/`mk:` internal links and resolve relative HTML hrefs
        let rewritten_links = rewrite_chm_internal_links(
            &decoded,
            &base_dir,
            &self.section_index_by_key,
            &self.sections,
        );
        let clean_html = sanitize_book_html(extract_body_inner(&rewritten_links));

        Ok(SectionPayload {
            index,
            href: clean_path,
            html: clean_html,
            base_path: base_dir,
            stylesheets,
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let stripped = strip_chm_protocol_prefix(path);
        let data = self
            .archive
            .read_by_path(stripped)
            .or_else(|_| self.archive.read_by_path(&percent_decode_simple(stripped)))?;
        let mime = sniff_image_mime(&data)
            .unwrap_or_else(|| guess_mime_type(stripped))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data,
        })
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "CHM adalah dokumen HTML reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(ref path) = self.cover_path else {
            return Ok(None);
        };
        match self.load_asset(path) {
            Ok(asset) => Ok(Some(asset)),
            Err(_) => Ok(None),
        }
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let payload = self.load_section_html(section)?;
        Ok(strip_html_to_plain_text(&payload.html))
    }
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
        *b.get(off + 4)?,
        *b.get(off + 5)?,
        *b.get(off + 6)?,
        *b.get(off + 7)?,
    ]))
}

fn read_encint(chunk: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    for _ in 0..10 {
        let &b = chunk.get(*pos)?;
        *pos += 1;
        val = (val << 7) | u64::from(b & 0x7F);
        if (b & 0x80) == 0 {
            return Some(val);
        }
    }
    Some(val)
}

fn normalize_chm_key(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let trimmed = replaced.trim().trim_start_matches('/');
    trimmed.to_ascii_lowercase()
}

fn is_normal_chm_html(path: &str) -> bool {
    let trimmed = path.trim_start_matches('/');
    if trimmed.starts_with('#') || trimmed.starts_with('$') || trimmed.starts_with("::") {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    low.ends_with(".html") || low.ends_with(".htm") || low.ends_with(".xhtml")
}

fn extract_system_lcid(bytes: &[u8]) -> Option<u32> {
    let mut pos = 4usize;
    while pos + 4 <= bytes.len() {
        let code = read_u16_le(bytes, pos)?;
        let len = usize::from(read_u16_le(bytes, pos + 2)?);
        pos += 4;
        if pos + len > bytes.len() {
            break;
        }
        if code == 4 && len >= 4 {
            return read_u32_le(bytes, pos);
        }
        pos += len;
    }
    None
}

fn parse_chm_system(bytes: &[u8], enc: &'static encoding_rs::Encoding) -> ChmSystemInfo {
    let mut info = ChmSystemInfo::default();
    let mut pos = 4usize;
    while pos + 4 <= bytes.len() {
        let Some(code) = read_u16_le(bytes, pos) else {
            break;
        };
        let Some(len) = read_u16_le(bytes, pos + 2).map(usize::from) else {
            break;
        };
        pos += 4;
        if pos + len > bytes.len() {
            break;
        }
        let val = &bytes[pos..pos + len];
        pos += len;

        let decode_cstr = |b: &[u8]| -> String {
            let trimmed = b.split(|&c| c == 0).next().unwrap_or(b);
            enc.decode_without_bom_handling(trimmed)
                .0
                .trim()
                .to_string()
        };

        match code {
            0 => {
                let s = decode_cstr(val);
                if !s.is_empty() {
                    info.toc_file = Some(s);
                }
            }
            1 => {
                let s = decode_cstr(val);
                if !s.is_empty() {
                    info.index_file = Some(s);
                }
            }
            2 => {
                let s = decode_cstr(val);
                if !s.is_empty() {
                    info.default_topic = Some(s);
                }
            }
            3 => {
                let s = decode_cstr(val);
                if !s.is_empty() {
                    info.title = Some(s);
                }
            }
            4 if val.len() >= 4 => {
                info.lcid = read_u32_le(val, 0);
            }
            16 => {
                let s = decode_cstr(val);
                if let Some(cs_str) = s.split(',').nth(2)
                    && let Ok(cs) = cs_str.trim().parse::<u8>()
                {
                    info.gdi_charset = Some(cs);
                }
            }
            _ => {}
        }
    }
    info
}

fn lcid_to_encoding(lcid: u32) -> &'static encoding_rs::Encoding {
    match lcid {
        0x0804 | 0x1004 => encoding_rs::GB18030,
        0x0404 | 0x0C04 | 0x1404 => encoding_rs::BIG5,
        0x0411 => encoding_rs::SHIFT_JIS,
        0x0412 => encoding_rs::EUC_KR,
        _ => match lcid & 0x3FF {
            0x04 => encoding_rs::GB18030,
            0x11 => encoding_rs::SHIFT_JIS,
            0x12 => encoding_rs::EUC_KR,
            0x19 | 0x22 | 0x23 | 0x02 | 0x2F => encoding_rs::WINDOWS_1251,
            0x0E | 0x15 | 0x05 | 0x1B | 0x1A | 0x24 | 0x18 | 0x1C => encoding_rs::WINDOWS_1250,
            0x08 => encoding_rs::WINDOWS_1253,
            0x1F => encoding_rs::WINDOWS_1254,
            0x0D => encoding_rs::WINDOWS_1255,
            0x01 | 0x29 | 0x20 => encoding_rs::WINDOWS_1256,
            0x25..=0x27 => encoding_rs::WINDOWS_1257,
            0x2A => encoding_rs::WINDOWS_1258,
            0x1E => encoding_rs::WINDOWS_874,
            _ => encoding_rs::WINDOWS_1252,
        },
    }
}

fn gdi_charset_to_encoding(cs: u8) -> Option<&'static encoding_rs::Encoding> {
    let enc = match cs {
        128 => encoding_rs::SHIFT_JIS,
        129 => encoding_rs::EUC_KR,
        134 => encoding_rs::GB18030,
        136 => encoding_rs::BIG5,
        161 => encoding_rs::WINDOWS_1253,
        162 => encoding_rs::WINDOWS_1254,
        163 => encoding_rs::WINDOWS_1258,
        177 => encoding_rs::WINDOWS_1255,
        178 => encoding_rs::WINDOWS_1256,
        186 => encoding_rs::WINDOWS_1257,
        204 => encoding_rs::WINDOWS_1251,
        222 => encoding_rs::WINDOWS_874,
        238 => encoding_rs::WINDOWS_1250,
        _ => return None,
    };
    Some(enc)
}

fn decode_chm_text(bytes: &[u8], fallback_enc: &'static encoding_rs::Encoding) -> String {
    // 1. BOM check
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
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

    // 2. HTML `<meta charset=...>` ASCII scan in head
    let head_len = bytes.len().min(4096);
    if let Some(meta_enc) = sniff_html_meta_charset(&bytes[..head_len]) {
        return meta_enc.decode_without_bom_handling(bytes).0.into_owned();
    }

    // 3. Strict UTF-8 check when non-ASCII bytes are present
    if bytes.iter().any(|&b| b >= 0x80)
        && let Ok(s) = std::str::from_utf8(bytes)
    {
        return s.to_string();
    }

    // 4. LCID / #SYSTEM encoding fallback
    fallback_enc
        .decode_without_bom_handling(bytes)
        .0
        .into_owned()
}

fn sniff_html_meta_charset(head: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let ascii: String = head
        .iter()
        .map(|&b| {
            if b.is_ascii() {
                (b as char).to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let idx = ascii.find("charset=")?;
    let rest = ascii[idx + 8..].trim_start_matches(['"', '\'', ' ']);
    let label: String = rest
        .chars()
        .take_while(|&c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        .collect();
    if label == "gb2312" || label == "gbk" {
        return Some(encoding_rs::GB18030);
    }
    encoding_rs::Encoding::for_label(label.as_bytes())
}

#[derive(Debug, Clone)]
struct RawTocItem {
    label: String,
    local: Option<String>,
    children: Vec<RawTocItem>,
}

fn parse_hhc_sitemap(html: &str) -> Vec<RawTocItem> {
    let mut stack: Vec<Vec<RawTocItem>> = vec![Vec::new()];
    let mut cur_name: Option<String> = None;
    let mut cur_local: Option<String> = None;
    let mut in_object = false;

    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(gt_rel) = bytes[i..].iter().position(|&b| b == b'>')
        {
            let tag = &html[i..=i + gt_rel];
            let lower = tag.to_ascii_lowercase();
            if lower.starts_with("<ul") {
                stack.push(Vec::new());
            } else if lower.starts_with("</ul") {
                if stack.len() > 1 {
                    let children = stack.pop().unwrap_or_default();
                    if let Some(parent_list) = stack.last_mut() {
                        if let Some(last_item) = parent_list.last_mut() {
                            last_item.children.extend(children);
                        } else {
                            parent_list.extend(children);
                        }
                    }
                }
            } else if lower.starts_with("<object") {
                in_object = true;
                cur_name = None;
                cur_local = None;
            } else if lower.starts_with("</object") && in_object {
                in_object = false;
                if let Some(label) = cur_name.take().filter(|s| !s.is_empty())
                    && let Some(list) = stack.last_mut()
                {
                    list.push(RawTocItem {
                        label,
                        local: cur_local.take(),
                        children: Vec::new(),
                    });
                }
            } else if in_object
                && lower.starts_with("<param")
                && let (Some(n), Some(v)) = (
                    extract_html_attr(tag, "name"),
                    extract_html_attr(tag, "value"),
                )
            {
                if n.eq_ignore_ascii_case("Name") {
                    cur_name = Some(decode_html_entities(&v).trim().to_string());
                } else if n.eq_ignore_ascii_case("Local") {
                    let cleaned = strip_chm_protocol_prefix(&decode_html_entities(&v))
                        .trim()
                        .to_string();
                    if !cleaned.is_empty() {
                        cur_local = Some(cleaned);
                    }
                }
            }
            i += gt_rel + 1;
            continue;
        }
        i += 1;
    }

    while stack.len() > 1 {
        let children = stack.pop().unwrap_or_default();
        if let Some(parent) = stack.last_mut() {
            parent.extend(children);
        }
    }
    stack.pop().unwrap_or_default()
}

fn parse_binary_tocidx(
    archive: &ChmArchive,
    enc: &'static encoding_rs::Encoding,
) -> Option<Vec<RawTocItem>> {
    let tocidx = archive.read_by_path("/#TOCIDX").ok()?;
    let topics = archive.read_by_path("/#TOPICS").ok()?;
    let strings = archive.read_by_path("/#STRINGS").ok()?;
    let urltbl = archive.read_by_path("/#URLTBL").ok()?;
    let urlstr = archive.read_by_path("/#URLSTR").ok()?;

    let root_off = read_u32_le(&tocidx, 0)? as usize;
    if root_off == 0 || root_off >= tocidx.len() {
        return None;
    }

    let read_cstr = |buf: &[u8], off: usize| -> Option<String> {
        if off >= buf.len() {
            return None;
        }
        let end = buf[off..]
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(buf.len() - off);
        Some(
            enc.decode_without_bom_handling(&buf[off..off + end])
                .0
                .trim()
                .to_string(),
        )
    };

    let read_topic = |topic_idx: usize| -> Option<(String, Option<String>)> {
        let t_off = topic_idx.checked_mul(16)?;
        if t_off + 16 > topics.len() {
            return None;
        }
        let title_str_off = read_u32_le(&topics, t_off + 4)? as usize;
        let url_tbl_off = read_u32_le(&topics, t_off + 8)? as usize;
        let label = read_cstr(&strings, title_str_off)?;
        // `#URLTBL` is divided into 4096-byte blocks (341 * 12-byte records + 4-byte pad)
        let local = if url_tbl_off + 12 <= urltbl.len() {
            let urlstr_off = read_u32_le(&urltbl, url_tbl_off + 8)? as usize;
            read_cstr(&urlstr, urlstr_off + 8).filter(|s| !s.is_empty())
        } else {
            None
        };
        Some((label, local))
    };

    fn walk_node(
        tocidx: &[u8],
        off: usize,
        read_topic: &impl Fn(usize) -> Option<(String, Option<String>)>,
        visited: &mut HashSet<usize>,
        depth: usize,
    ) -> Vec<RawTocItem> {
        if depth > 32 || off == 0 || off + 20 > tocidx.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = off;
        while cur != 0 && cur + 20 <= tocidx.len() && visited.insert(cur) {
            let flags = read_u32_le(tocidx, cur + 4).unwrap_or(0);
            let topic_or_str = read_u32_le(tocidx, cur + 8).unwrap_or(0) as usize;
            let next_sibling = read_u32_le(tocidx, cur + 16).unwrap_or(0) as usize;
            let first_child = if (flags & 4) != 0 && cur + 28 <= tocidx.len() {
                read_u32_le(tocidx, cur + 20).unwrap_or(0) as usize
            } else {
                0
            };
            let children = if first_child != 0 {
                walk_node(tocidx, first_child, read_topic, visited, depth + 1)
            } else {
                Vec::new()
            };
            if (flags & 8) != 0
                && let Some((label, local)) = read_topic(topic_or_str)
                && !label.is_empty()
            {
                out.push(RawTocItem {
                    label,
                    local,
                    children,
                });
            }
            cur = next_sibling;
        }
        out
    }

    let mut visited = HashSet::new();
    let items = walk_node(&tocidx, root_off, &read_topic, &mut visited, 0);
    (!items.is_empty()).then_some(items)
}

fn convert_raw_toc(
    items: &[RawTocItem],
    sec_by_key: &HashMap<String, usize>,
    seq: &mut usize,
) -> Vec<TocNode> {
    let mut out = Vec::new();
    for item in items {
        *seq += 1;
        let id = format!("chm-toc-{}", *seq);
        let children = convert_raw_toc(&item.children, sec_by_key, seq);
        let (sec_idx, href) = if let Some(ref loc) = item.local {
            let (base, frag) = match loc.split_once('#') {
                Some((b, f)) => (b, Some(f)),
                None => (loc.as_str(), None),
            };
            let key = normalize_chm_key(base);
            let idx = sec_by_key.get(&key).copied();
            let clean_href = match frag {
                Some(f) if !f.is_empty() => format!("{}#{f}", base.trim_start_matches('/')),
                _ => base.trim_start_matches('/').to_string(),
            };
            (idx, clean_href)
        } else {
            // Preserve folder node and optionally bind to first child section for click-navigation
            let first_child_target = children
                .iter()
                .find_map(|c| c.section_index.map(|i| (i, c.href.clone())));
            match first_child_target {
                Some((i, h)) => (Some(i), h),
                None => (None, String::new()),
            }
        };

        out.push(TocNode {
            id,
            label: item.label.clone(),
            href,
            section_index: sec_idx,
            children,
        });
    }
    out
}

fn collect_toc_titles(nodes: &[TocNode], out: &mut HashMap<usize, String>) {
    for node in nodes {
        if let Some(idx) = node.section_index
            && !node.label.is_empty()
        {
            out.entry(idx).or_insert_with(|| node.label.clone());
        }
        collect_toc_titles(&node.children, out);
    }
}

fn strip_chm_protocol_prefix(raw: &str) -> &str {
    let low = raw.to_ascii_lowercase();
    if (low.starts_with("ms-its:") || low.starts_with("mk:@msitstore:") || low.starts_with("its:"))
        && let Some(idx) = raw.find("::/")
    {
        return &raw[idx + 3..];
    }
    raw
}

fn rewrite_chm_internal_links(
    html: &str,
    base_dir: &str,
    sec_by_key: &HashMap<String, usize>,
    sections: &[SectionInfo],
) -> String {
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(gt_rel) = bytes[i..].iter().position(|&b| b == b'>')
        {
            let tag = &html[i..=i + gt_rel];
            let lower = tag.to_ascii_lowercase();
            if lower.starts_with("<a ")
                && let Some(href) = extract_html_attr(tag, "href")
            {
                let stripped = strip_chm_protocol_prefix(&href);
                if !stripped.starts_with("http://")
                    && !stripped.starts_with("https://")
                    && !stripped.starts_with("mailto:")
                    && !stripped.starts_with('#')
                {
                    let (target_file, frag) = match stripped.split_once('#') {
                        Some((f, a)) => (f, Some(a)),
                        None => (stripped, None),
                    };
                    let resolved = resolve_relative_path(base_dir, target_file);
                    let key = normalize_chm_key(&resolved);
                    if let Some(&sec_idx) = sec_by_key.get(&key)
                        && let Some(sec) = sections.get(sec_idx)
                    {
                        let new_href = match frag {
                            Some(a) if !a.is_empty() => format!("{}#{a}", sec.href),
                            _ => sec.href.clone(),
                        };
                        out.push_str(&format!(r#"<a href="{}">"#, new_href));
                        i += gt_rel + 1;
                        continue;
                    }
                }
            }
            out.push_str(tag);
            i += gt_rel + 1;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn extract_html_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let idx = lower.find(&needle)?;
    let rest = tag[idx + needle.len()..].trim_start();
    let val = if let Some(after) = rest.strip_prefix('"') {
        after.split('"').next()?
    } else if let Some(after) = rest.strip_prefix('\'') {
        after.split('\'').next()?
    } else {
        rest.split(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .next()?
    };
    Some(val.to_string())
}

fn percent_decode_simple(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_encint(out: &mut Vec<u8>, mut v: u64) {
        let mut buf = [0u8; 10];
        let mut len = 0;
        buf[0] = (v & 0x7F) as u8;
        len += 1;
        v >>= 7;
        while v > 0 {
            buf[len] = ((v & 0x7F) as u8) | 0x80;
            len += 1;
            v >>= 7;
        }
        for i in (0..len).rev() {
            out.push(buf[i]);
        }
    }

    #[test]
    fn parses_uncompressed_itsf_chm_with_hhc_folder_toc_and_reflowable_layout() {
        let hhc = br#"<ul>
            <li><object type="text/sitemap"><param name="Name" value="Bagian Utama"></object>
                <ul>
                    <li><object type="text/sitemap"><param name="Name" value="Bab 2"><param name="Local" value="ch2.htm"></object></li>
                    <li><object type="text/sitemap"><param name="Name" value="Bab 1"><param name="Local" value="ch1.htm"></object></li>
                </ul>
            </li>
        </ul>"#;
        let ch1 = b"<html><body><h1>Bab Satu</h1><p>Isi bab 1</p></body></html>";
        let ch2 = b"<html><body><h1>Bab Dua</h1><p>Isi bab 2</p></body></html>";

        // Build section 0 content blob
        let mut content = Vec::new();
        let off_hhc = content.len() as u64;
        content.extend_from_slice(hhc);
        let off_ch1 = content.len() as u64;
        content.extend_from_slice(ch1);
        let off_ch2 = content.len() as u64;
        content.extend_from_slice(ch2);

        // Build 1 PMGL chunk (4096 bytes)
        let mut pmgl = vec![0u8; 4096];
        pmgl[0..4].copy_from_slice(b"PMGL");
        let mut entries_buf = Vec::new();
        for (name, off, len) in [
            ("/ch1.htm", off_ch1, ch1.len() as u64),
            ("/ch2.htm", off_ch2, ch2.len() as u64),
            ("/toc.hhc", off_hhc, hhc.len() as u64),
        ] {
            push_encint(&mut entries_buf, name.len() as u64);
            entries_buf.extend_from_slice(name.as_bytes());
            push_encint(&mut entries_buf, 0);
            push_encint(&mut entries_buf, off);
            push_encint(&mut entries_buf, len);
        }
        let free_space = (4096 - 20 - entries_buf.len()) as u32;
        pmgl[4..8].copy_from_slice(&free_space.to_le_bytes());
        pmgl[20..20 + entries_buf.len()].copy_from_slice(&entries_buf);

        // Build ITSP (84 bytes)
        let mut itsp = vec![0u8; 84];
        itsp[0..4].copy_from_slice(b"ITSP");
        itsp[8..12].copy_from_slice(&84u32.to_le_bytes());
        itsp[16..20].copy_from_slice(&4096u32.to_le_bytes());
        itsp[44..48].copy_from_slice(&1u32.to_le_bytes());
        itsp[60..64].copy_from_slice(&0x0409u32.to_le_bytes());

        // Build ITSF (96 bytes)
        let dir_offset = 96u64;
        let dir_len = (itsp.len() + pmgl.len()) as u64;
        let content_offset = dir_offset + dir_len;
        let mut itsf = vec![0u8; 96];
        itsf[0..4].copy_from_slice(b"ITSF");
        itsf[4..8].copy_from_slice(&3u32.to_le_bytes());
        itsf[20..24].copy_from_slice(&0x0409u32.to_le_bytes());
        itsf[72..80].copy_from_slice(&dir_offset.to_le_bytes());
        itsf[80..88].copy_from_slice(&dir_len.to_le_bytes());
        itsf[88..96].copy_from_slice(&content_offset.to_le_bytes());

        let mut chm_bytes = Vec::new();
        chm_bytes.extend_from_slice(&itsf);
        chm_bytes.extend_from_slice(&itsp);
        chm_bytes.extend_from_slice(&pmgl);
        chm_bytes.extend_from_slice(&content);

        let doc = ChmDocument::from_bytes(chm_bytes, "Manual CHM".into()).expect("parse chm");
        assert_eq!(doc.layout_mode(), LayoutMode::Reflowable);
        // Folder node preserved!
        assert_eq!(doc.toc().len(), 1);
        assert_eq!(doc.toc()[0].label, "Bagian Utama");
        assert_eq!(doc.toc()[0].children.len(), 2);
        // Spine follows HHC DFS order (ch2 BEFORE ch1!)
        assert_eq!(doc.sections()[0].href, "ch2.htm");
        assert_eq!(doc.sections()[1].href, "ch1.htm");
        assert!(doc.load_section_html(0).unwrap().html.contains("Isi bab 2"));
    }
}
