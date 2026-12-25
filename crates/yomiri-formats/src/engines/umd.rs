//! Native pure-Rust UMD (Universal Mobile Document, magic `0xDE9A9B89`) document engine.
//!
//! Key guarantees:
//! - Slices raw UTF-16LE bytes by `0x83` chapter byte offsets BEFORE CRLF normalization
//!   (prevents progressive chapter boundary drift on `\r\n` UMD files!).
//! - Skips zlib inflation on comic/image `$` chunks even when referenced in `0x81`.
//! - Handles `0x82` cover payload length variants (4, 5, >=6 bytes) and multi-entry `0x87` offsets.
//! - Deduplicates text chunks by file offset (safe when sloppy encoders reuse `id == 0`).
//! - Restores Unicode PUA paragraph indents (`U+E000..=U+F8FF` >= 90% line-leading -> `\u{3000}`).
//! - Supports Text (`LayoutMode::Reflowable`), Comic (`LayoutMode::Fixed`), and Mixed UMD.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
};

use flate2::read::{DeflateDecoder, ZlibDecoder};
use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    media_util::{sniff_image_dimensions, sniff_image_mime},
    sanitize::{escape_html, sanitize_book_html, strip_html_to_plain_text},
};

const UMD_MAGIC: u32 = 0xDE9A_9B89;
const MAX_UMD_RECORDS: usize = 100_000;
const MAX_UMD_TEXT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
struct UmdDataRecord {
    file_offset: usize,
    id: u32,
    owner: u16,
    bytes: Vec<u8>,
}

pub struct UmdDocument {
    metadata: BookMetadata,
    layout: LayoutMode,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
    comic_pages: Vec<AssetBytes>,
    assets: HashMap<String, AssetBytes>,
    cover: Option<AssetBytes>,
    page_dims: Vec<(u32, u32)>,
}

impl UmdDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let bytes = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled UMD")
            .to_string();
        Self::from_bytes(&bytes, fallback_title)
    }

    pub fn from_bytes(bytes: &[u8], fallback_title: String) -> YomiriResult<Self> {
        if bytes.len() < 8 {
            return Err(YomiriError::ParseError(
                "Berkas UMD terlalu pendek".to_string(),
            ));
        }
        let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if magic != UMD_MAGIC {
            return Err(YomiriError::ParseError("Magic UMD tidak valid".to_string()));
        }

        let mut pos = 4usize;
        let mut owner: u16 = 0;
        let mut raw_type: u8 = 1;
        let mut content_length: usize = 0;

        let mut title = String::new();
        let mut author = String::new();
        let mut year = String::new();
        let mut month = String::new();
        let mut day = String::new();
        let mut category = String::new();
        let mut publisher = String::new();

        let mut content_index_id: Option<u32> = None;
        let mut chapter_offsets_id: Option<u32> = None;
        let mut chapter_titles_id: Option<u32> = None;
        let mut cover_candidates: Vec<u32> = Vec::new();
        let mut reserved_ids: HashSet<u32> = HashSet::new();
        let mut data_records: Vec<UmdDataRecord> = Vec::new();

        let mut records_seen = 0usize;
        while pos < bytes.len() && records_seen < MAX_UMD_RECORDS {
            records_seen += 1;
            match bytes[pos] {
                0x23 => {
                    // Header / function chunk `#`
                    if pos + 5 > bytes.len() {
                        break;
                    }
                    let chunk_type = u16::from_le_bytes([bytes[pos + 1], bytes[pos + 2]]);
                    let total_len = usize::from(bytes[pos + 4]);
                    if total_len < 5 || pos + total_len > bytes.len() {
                        break;
                    }
                    let payload = &bytes[pos + 5..pos + total_len];
                    pos += total_len;

                    if !matches!(chunk_type, 0x0A | 0xF0 | 0xF1) {
                        owner = chunk_type;
                    }

                    match chunk_type {
                        0x01 if !payload.is_empty() => raw_type = payload[0],
                        0x02 => title = decode_utf16le_trimmed(payload),
                        0x03 => author = decode_utf16le_trimmed(payload),
                        0x04 => year = decode_utf16le_trimmed(payload),
                        0x05 => month = decode_utf16le_trimmed(payload),
                        0x06 => day = decode_utf16le_trimmed(payload),
                        0x07 => category = decode_utf16le_trimmed(payload),
                        0x08 => publisher = decode_utf16le_trimmed(payload),
                        0x0B if payload.len() >= 4 => {
                            content_length =
                                u32::from_le_bytes(payload[0..4].try_into().unwrap()) as usize;
                        }
                        0x81 if payload.len() >= 4 => {
                            let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                            content_index_id = Some(id);
                            reserved_ids.insert(id);
                        }
                        0x82 => {
                            if payload.len() == 4 {
                                let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                                cover_candidates.push(id);
                                reserved_ids.insert(id);
                            } else if payload.len() >= 5 {
                                let id1 = u32::from_le_bytes(payload[1..5].try_into().unwrap());
                                if payload[0] != 0 {
                                    cover_candidates.push(id1);
                                    reserved_ids.insert(id1);
                                }
                                if payload.len() >= 6 {
                                    let tail = payload.len() - 4;
                                    let id2 = u32::from_le_bytes(
                                        payload[tail..tail + 4].try_into().unwrap(),
                                    );
                                    cover_candidates.push(id2);
                                    reserved_ids.insert(id2);
                                }
                            }
                        }
                        0x83 if payload.len() >= 4 => {
                            let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                            chapter_offsets_id = Some(id);
                            reserved_ids.insert(id);
                        }
                        0x84 if payload.len() >= 4 => {
                            let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                            chapter_titles_id = Some(id);
                            reserved_ids.insert(id);
                        }
                        0x87 => {
                            if payload.len() >= 6 {
                                let id = u32::from_le_bytes(payload[2..6].try_into().unwrap());
                                reserved_ids.insert(id);
                            } else if payload.len() >= 4 {
                                let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                                reserved_ids.insert(id);
                            }
                        }
                        _ => {}
                    }
                }
                0x24 => {
                    // Data chunk `$`
                    if pos + 9 > bytes.len() {
                        break;
                    }
                    let file_offset = pos;
                    let id = u32::from_le_bytes(bytes[pos + 1..pos + 5].try_into().unwrap());
                    let total_len =
                        u32::from_le_bytes(bytes[pos + 5..pos + 9].try_into().unwrap()) as usize;
                    if total_len < 9 || pos.saturating_add(total_len) > bytes.len() {
                        break;
                    }
                    let data = bytes[pos + 9..pos + total_len].to_vec();
                    pos += total_len;
                    data_records.push(UmdDataRecord {
                        file_offset,
                        id,
                        owner,
                        bytes: data,
                    });
                }
                _ => {
                    pos += 1;
                }
            }
        }

        let by_id: HashMap<u32, usize> = data_records
            .iter()
            .enumerate()
            .map(|(idx, r)| (r.id, idx))
            .collect();

        // Cover extraction
        let cover = cover_candidates
            .iter()
            .find_map(|id| by_id.get(id).and_then(|&idx| data_records.get(idx)))
            .and_then(|rec| {
                sniff_image_mime(&rec.bytes).map(|m| AssetBytes {
                    mime_type: m.to_string(),
                    data: rec.bytes.clone(),
                })
            });

        // Parse 0x81 content index IDs as membership set (physical file order wins!)
        let content_id_set: HashSet<u32> = content_index_id
            .and_then(|id| by_id.get(&id))
            .and_then(|&idx| data_records.get(idx))
            .map(|rec| {
                rec.bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c))
                    .collect()
            })
            .unwrap_or_default();

        // Collect comic / embedded images (owner 0x0E/0x0F or unreferenced image magic chunks)
        let mut image_blobs: Vec<AssetBytes> = Vec::new();
        let mut image_offsets: HashSet<usize> = HashSet::new();
        for rec in &data_records {
            if reserved_ids.contains(&rec.id) {
                continue;
            }
            let is_img_owner = matches!(rec.owner, 0x0E | 0x0F) || raw_type == 2;
            if let Some(mime) = sniff_image_mime(&rec.bytes)
                && (is_img_owner || !content_id_set.contains(&rec.id))
            {
                image_offsets.insert(rec.file_offset);
                image_blobs.push(AssetBytes {
                    mime_type: mime.to_string(),
                    data: rec.bytes.clone(),
                });
            }
        }

        // Decompress text blocks in physical file order (skipping raw images!)
        let mut raw_utf16_bytes = Vec::new();
        if raw_type != 2 {
            let limit = if content_length > 0 {
                (content_length + 64 * 1024).min(MAX_UMD_TEXT_BYTES)
            } else {
                MAX_UMD_TEXT_BYTES
            };
            let mut seen_offsets = HashSet::new();
            for rec in &data_records {
                if reserved_ids.contains(&rec.id)
                    || image_offsets.contains(&rec.file_offset)
                    || !seen_offsets.insert(rec.file_offset)
                {
                    continue;
                }
                let is_text_chunk = if !content_id_set.is_empty() {
                    content_id_set.contains(&rec.id)
                } else {
                    matches!(rec.owner, 0x84 | 0x81)
                };
                if !is_text_chunk || sniff_image_mime(&rec.bytes).is_some() {
                    continue;
                }
                if let Ok(decompressed) = inflate_umd_block(&rec.bytes) {
                    raw_utf16_bytes.extend_from_slice(&decompressed);
                    if raw_utf16_bytes.len() >= limit {
                        raw_utf16_bytes.truncate(limit);
                        break;
                    }
                }
            }
            if content_length > 0 && content_length < raw_utf16_bytes.len() {
                raw_utf16_bytes.truncate(content_length);
            }
        }

        let published_at = if !year.is_empty() {
            Some(match (month.is_empty(), day.is_empty()) {
                (false, false) => format!("{year}-{month:0>2}-{day:0>2}"),
                (false, true) => format!("{year}-{month:0>2}"),
                _ => year,
            })
        } else {
            None
        };

        let effective_title = if title.is_empty() {
            fallback_title
        } else {
            title
        };

        // Comic / image-only UMD -> Fixed layout
        if (raw_type == 2 || raw_utf16_bytes.is_empty()) && !image_blobs.is_empty() {
            let page_dims: Vec<(u32, u32)> = image_blobs
                .iter()
                .map(|img| sniff_image_dimensions(&img.data).unwrap_or((800, 1200)))
                .collect();
            let sections: Vec<SectionInfo> = image_blobs
                .iter()
                .enumerate()
                .map(|(i, img)| SectionInfo {
                    index: i,
                    id: format!("umd-page-{i}"),
                    href: format!("page-{i}"),
                    title: Some(format!("Page {}", i + 1)),
                    byte_size: img.data.len() as u64,
                })
                .collect();
            let toc: Vec<TocNode> = sections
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
                .collect();
            let cover = cover.or_else(|| image_blobs.first().cloned());
            let metadata = BookMetadata {
                title: effective_title,
                author,
                publisher: (!publisher.is_empty()).then_some(publisher),
                subject: (!category.is_empty()).then_some(category),
                published_at,
                page_count: u32::try_from(sections.len()).unwrap_or(0),
                layout: LayoutMode::Fixed,
                ..BookMetadata::default()
            };
            return Ok(Self {
                metadata,
                layout: LayoutMode::Fixed,
                toc,
                sections,
                section_htmls: Vec::new(),
                comic_pages: image_blobs,
                assets: HashMap::new(),
                cover,
                page_dims,
            });
        }

        // Parse 0x83 byte offsets & 0x84 chapter titles
        let offsets: Vec<usize> = chapter_offsets_id
            .and_then(|id| by_id.get(&id))
            .and_then(|&idx| data_records.get(idx))
            .map(|rec| {
                rec.bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| (u32::from_le_bytes(*c) as usize) & !1)
                    .collect()
            })
            .unwrap_or_default();

        let titles: Vec<String> = chapter_titles_id
            .and_then(|id| by_id.get(&id))
            .and_then(|&idx| data_records.get(idx))
            .map(|rec| parse_umd_titles(&rec.bytes))
            .unwrap_or_default();

        // Detect dominant PUA indent character globally across decoded text
        let full_preview = decode_utf16le_raw(&raw_utf16_bytes);
        let pua_indent_char = detect_pua_indent_char(&full_preview);

        // Slice raw UTF-16LE BYTES FIRST by `0x83` offsets, THEN normalize each chapter!
        let mut sections = Vec::new();
        let mut section_htmls = Vec::new();
        let mut toc = Vec::new();

        let mut chapter_slices: Vec<(String, &[u8])> = Vec::new();
        if offsets.is_empty() {
            chapter_slices.push((effective_title.clone(), &raw_utf16_bytes));
        } else {
            for i in 0..offsets.len() {
                let start = offsets[i].min(raw_utf16_bytes.len());
                let end = if i + 1 < offsets.len() {
                    offsets[i + 1].max(start).min(raw_utf16_bytes.len())
                } else {
                    raw_utf16_bytes.len()
                };
                let ch_title = titles
                    .get(i)
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format!("Bab {}", i + 1));
                chapter_slices.push((ch_title, &raw_utf16_bytes[start..end]));
            }
        }

        for (idx, (ch_title, raw_slice)) in chapter_slices.into_iter().enumerate() {
            let decoded = decode_utf16le_raw(raw_slice);
            let normalized = normalize_umd_chapter_text(&decoded, pua_indent_char);
            let html = build_umd_chapter_html(&ch_title, &normalized);
            let clean = sanitize_book_html(&html);
            let href = format!("sec-{idx:05}.html");
            sections.push(SectionInfo {
                index: idx,
                id: format!("umd-sec-{idx}"),
                href: href.clone(),
                title: Some(ch_title.clone()),
                byte_size: clean.len() as u64,
            });
            toc.push(TocNode {
                id: format!("umd-toc-{idx}"),
                label: ch_title,
                href,
                section_index: Some(idx),
                children: Vec::new(),
            });
            section_htmls.push(clean);
        }

        // Mixed UMD: append embedded illustrations gallery section
        let mut assets = HashMap::new();
        if !image_blobs.is_empty() {
            let mut gallery_html = String::from("<h1>Ilustrasi</h1>\n");
            for (i, img) in image_blobs.into_iter().enumerate() {
                let key = format!("img/umd-{i:04}.img");
                gallery_html.push_str(&format!(r#"<p><img src="{key}" alt="" /></p>"#));
                assets.insert(key, img);
            }
            let idx = sections.len();
            let clean = sanitize_book_html(&gallery_html);
            let href = format!("sec-{idx:05}.html");
            sections.push(SectionInfo {
                index: idx,
                id: format!("umd-sec-{idx}"),
                href: href.clone(),
                title: Some("Ilustrasi".to_string()),
                byte_size: clean.len() as u64,
            });
            toc.push(TocNode {
                id: format!("umd-toc-{idx}"),
                label: "Ilustrasi".to_string(),
                href,
                section_index: Some(idx),
                children: Vec::new(),
            });
            section_htmls.push(clean);
        }

        let metadata = BookMetadata {
            title: effective_title,
            author,
            publisher: (!publisher.is_empty()).then_some(publisher),
            subject: (!category.is_empty()).then_some(category),
            published_at,
            charset: Some("utf-16le".to_string()),
            page_count: u32::try_from(sections.len()).unwrap_or(0),
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };

        Ok(Self {
            metadata,
            layout: LayoutMode::Reflowable,
            toc,
            sections,
            section_htmls,
            comic_pages: Vec::new(),
            assets,
            cover,
            page_dims: Vec::new(),
        })
    }
}

impl BookDocument for UmdDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Umd
    }

    fn metadata(&self) -> &BookMetadata {
        &self.metadata
    }

    fn layout_mode(&self) -> LayoutMode {
        self.layout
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
        self.assets
            .get(norm)
            .cloned()
            .ok_or_else(|| YomiriError::NotFound(format!("Aset UMD tidak ditemukan: {norm}")))
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        if self.layout != LayoutMode::Fixed {
            return Err(YomiriError::UnsupportedFormat(
                "UMD teks adalah dokumen reflowable".to_string(),
            ));
        }
        let img = self
            .comic_pages
            .get(page)
            .ok_or_else(|| YomiriError::NotFound(format!("Halaman UMD {page} di luar batas")))?;
        let (width, height) = self.page_dims.get(page).copied().unwrap_or((800, 1200));
        Ok(RenderedPage {
            page_index: page,
            width,
            height,
            mime_type: img.mime_type.clone(),
            image_bytes: img.data.clone(),
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        Ok(self.cover.clone())
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        if let Some(html) = self.section_htmls.get(section) {
            return Ok(strip_html_to_plain_text(html));
        }
        Ok(String::new())
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        self.page_dims.clone()
    }
}

fn inflate_umd_block(data: &[u8]) -> YomiriResult<Vec<u8>> {
    let mut out = Vec::new();
    if ZlibDecoder::new(data).read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Ok(out);
    }
    out.clear();
    DeflateDecoder::new(data)
        .read_to_end(&mut out)
        .map_err(|e| YomiriError::ParseError(format!("Dekompresi blok UMD gagal: {e}")))?;
    Ok(out)
}

fn decode_utf16le_raw(bytes: &[u8]) -> String {
    let even_len = bytes.len() & !1;
    encoding_rs::UTF_16LE
        .decode_without_bom_handling(&bytes[..even_len])
        .0
        .into_owned()
}

fn decode_utf16le_trimmed(bytes: &[u8]) -> String {
    decode_utf16le_raw(bytes)
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

fn parse_umd_titles(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let len = usize::from(bytes[pos]);
        pos += 1;
        if pos + len > bytes.len() {
            break;
        }
        out.push(decode_utf16le_trimmed(&bytes[pos..pos + len]));
        pos += len;
    }
    out
}

fn detect_pua_indent_char(text: &str) -> Option<char> {
    let mut total: HashMap<char, usize> = HashMap::new();
    let mut leading: HashMap<char, usize> = HashMap::new();

    for line in text.split(['\n', '\r', '\u{2029}']) {
        let mut at_start = true;
        for ch in line.chars() {
            if ('\u{E000}'..='\u{F8FF}').contains(&ch) {
                *total.entry(ch).or_insert(0) += 1;
                if at_start {
                    *leading.entry(ch).or_insert(0) += 1;
                }
            } else if !ch.is_whitespace() {
                at_start = false;
            }
        }
    }

    total
        .into_iter()
        .filter(|&(ch, cnt)| {
            let lead = leading.get(&ch).copied().unwrap_or(0);
            cnt >= 2 && lead * 10 >= cnt * 9
        })
        .max_by_key(|&(_, cnt)| cnt)
        .map(|(ch, _)| ch)
}

fn normalize_umd_chapter_text(text: &str, pua_indent: Option<char>) -> String {
    let unified = text
        .replace('\u{2029}', "\n")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut lines = Vec::new();
    for line in unified.split('\n') {
        let trimmed_end = line.trim_end_matches('\0');
        if let Some(pua) = pua_indent {
            let mut replaced = String::with_capacity(trimmed_end.len());
            let mut at_start = true;
            for ch in trimmed_end.chars() {
                if at_start && ch == pua {
                    replaced.push('\u{3000}');
                } else {
                    if !ch.is_whitespace() {
                        at_start = false;
                    }
                    replaced.push(ch);
                }
            }
            lines.push(replaced);
        } else {
            lines.push(trimmed_end.to_string());
        }
    }
    lines.join("\n")
}

fn build_umd_chapter_html(title: &str, text: &str) -> String {
    let mut html = format!("<h1>{}</h1>\n", escape_html(title));
    let mut stripped_first_title = false;

    for raw_line in text.split('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !stripped_first_title {
            stripped_first_title = true;
            if trimmed == title.trim() {
                continue;
            }
        }
        html.push_str("<p>");
        html.push_str(&escape_html(trimmed));
        html.push_str("</p>\n");
    }
    html
}

#[cfg(test)]
mod tests {
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    use super::*;

    fn to_utf16le(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn push_hdr(buf: &mut Vec<u8>, kind: u16, payload: &[u8]) {
        buf.push(0x23);
        buf.extend_from_slice(&kind.to_le_bytes());
        buf.push(0);
        buf.push((5 + payload.len()) as u8);
        buf.extend_from_slice(payload);
    }

    fn push_data(buf: &mut Vec<u8>, id: u32, data: &[u8]) {
        buf.push(0x24);
        buf.extend_from_slice(&id.to_le_bytes());
        buf.extend_from_slice(&((9 + data.len()) as u32).to_le_bytes());
        buf.extend_from_slice(data);
    }

    #[test]
    fn slices_umd_chapters_by_raw_utf16_bytes_before_crlf_normalization() {
        let ch1 = "Bab Satu\r\nBaris satu.\r\nBaris dua.\r\n";
        let ch2 = "Bab Dua\r\nTeks bab kedua.";
        let ch1_bytes = to_utf16le(ch1);
        let ch2_bytes = to_utf16le(ch2);
        let ch2_off = ch1_bytes.len() as u32;

        let mut all_utf16 = Vec::new();
        all_utf16.extend_from_slice(&ch1_bytes);
        all_utf16.extend_from_slice(&ch2_bytes);

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&all_utf16).unwrap();
        let compressed = enc.finish().unwrap();

        let mut umd = Vec::new();
        umd.extend_from_slice(&UMD_MAGIC.to_le_bytes());
        push_hdr(&mut umd, 0x01, &[1, 0, 0]);
        push_hdr(&mut umd, 0x02, &to_utf16le("Novel UMD"));
        push_hdr(&mut umd, 0x03, &to_utf16le("Penulis"));
        push_hdr(&mut umd, 0x0B, &(all_utf16.len() as u32).to_le_bytes());

        // Chapter offsets (0x83) -> data id 10
        push_hdr(&mut umd, 0x83, &10u32.to_le_bytes());
        let mut off_bytes = Vec::new();
        off_bytes.extend_from_slice(&0u32.to_le_bytes());
        off_bytes.extend_from_slice(&ch2_off.to_le_bytes());
        push_data(&mut umd, 10, &off_bytes);

        // Chapter titles (0x84) -> data id 11
        push_hdr(&mut umd, 0x84, &11u32.to_le_bytes());
        let mut title_tbl = Vec::new();
        for t in ["Bab Satu", "Bab Dua"] {
            let b = to_utf16le(t);
            title_tbl.push(b.len() as u8);
            title_tbl.extend_from_slice(&b);
        }
        push_data(&mut umd, 11, &title_tbl);

        // Compressed text block -> data id 20 (owner = 0x84)
        push_data(&mut umd, 20, &compressed);
        // Content index (0x81) -> data id 12
        push_hdr(&mut umd, 0x81, &12u32.to_le_bytes());
        push_data(&mut umd, 12, &20u32.to_le_bytes());

        let doc = UmdDocument::from_bytes(&umd, "fallback".into()).expect("parse umd");
        assert_eq!(doc.metadata().title, "Novel UMD");
        assert_eq!(doc.sections().len(), 2);
        let s0 = doc.load_section_html(0).unwrap().html;
        let s1 = doc.load_section_html(1).unwrap().html;
        assert!(s0.contains("Baris dua.") && !s0.contains("Teks bab kedua."));
        assert!(s1.contains("Teks bab kedua."));
    }
}
