//! DjVu hidden text layer (`TXTa`/`TXTz`), annotations (`ANTa`/`ANTz`), and outline (`NAVM`).

use yomiri_models::{YomiriError, YomiriResult};

use super::{
    bzz::bzz_decode,
    iff::{read_u16_be, read_u24_be},
};

#[derive(Debug, Clone)]
pub struct DjvuTextZone {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub text: String,
    pub children: Vec<DjvuTextZone>,
}

#[derive(Debug, Clone, Default)]
pub struct DjvuTextLayer {
    pub text: String,
    pub zones: Vec<DjvuTextZone>,
}

#[derive(Debug, Clone, Default)]
pub struct DjvuMetaFields {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DjvuOutlineNode {
    pub label: String,
    pub href: String,
    pub children: Vec<DjvuOutlineNode>,
}

#[derive(Debug, Clone, Copy)]
struct ZoneRect {
    x: i32,
    y: i32,
    xmax: i32,
    ymax: i32,
}

struct DecodedZone {
    zone: DjvuTextZone,
    rect: ZoneRect,
    text_start: i32,
    text_len: i32,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn read8(&mut self) -> YomiriResult<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| YomiriError::ParseError("DjVu text: EOF".to_string()))?;
        self.pos += 1;
        Ok(b)
    }

    fn read16(&mut self) -> YomiriResult<u16> {
        let v = read_u16_be(self.data, self.pos)?;
        self.pos += 2;
        Ok(v)
    }

    fn read24(&mut self) -> YomiriResult<u32> {
        let v = read_u24_be(self.data, self.pos)?;
        self.pos += 3;
        Ok(v)
    }
}

fn is_block_zone(type_code: u8) -> bool {
    matches!(type_code, 1 | 4 | 5)
}

fn decode_zone(
    cur: &mut Cursor<'_>,
    text_bytes: &[u8],
    parent: Option<(ZoneRect, i32)>,
    prev: Option<&DecodedZone>,
    depth: usize,
) -> YomiriResult<DecodedZone> {
    if depth > 64 {
        return Err(YomiriError::ParseError(
            "DjVu text: kedalaman pohon zona terlalu dalam".to_string(),
        ));
    }
    let type_code = cur.read8()?;
    if !(1..=7).contains(&type_code) {
        return Err(YomiriError::ParseError(
            "DjVu text: kode tipe zona tidak valid".to_string(),
        ));
    }
    let mut x = i32::from(cur.read16()?) - 0x8000;
    let mut y = i32::from(cur.read16()?) - 0x8000;
    let width = i32::from(cur.read16()?) - 0x8000;
    let height = i32::from(cur.read16()?) - 0x8000;
    let mut text_start = i32::from(cur.read16()?) - 0x8000;
    let text_len = cur.read24()? as i32;

    if let Some(p) = prev {
        if is_block_zone(type_code) {
            x += p.rect.x;
            y = p.rect.y - (y + height);
        } else {
            x += p.rect.xmax;
            y += p.rect.y;
        }
        text_start += p.text_start + p.text_len;
    } else if let Some((pr, p_start)) = parent {
        x += pr.x;
        y = pr.ymax - (y + height);
        text_start += p_start;
    }

    let rect = ZoneRect {
        x,
        y,
        xmax: x + width,
        ymax: y + height,
    };
    if text_start < 0 || text_len < 0 || (text_start + text_len) as usize > text_bytes.len() {
        return Err(YomiriError::ParseError(
            "DjVu text: rentang teks zona tidak valid".to_string(),
        ));
    }

    let child_count = cur.read24()? as usize;
    let slice = &text_bytes[text_start as usize..(text_start + text_len) as usize];
    let text = String::from_utf8_lossy(slice).into_owned();

    let mut children = Vec::with_capacity(child_count.min(4096));
    let mut prev_child: Option<DecodedZone> = None;
    for _ in 0..child_count {
        let child = decode_zone(
            cur,
            text_bytes,
            Some((rect, text_start)),
            prev_child.as_ref(),
            depth + 1,
        )?;
        children.push(child.zone.clone());
        prev_child = Some(child);
    }

    Ok(DecodedZone {
        zone: DjvuTextZone {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
            text,
            children,
        },
        rect,
        text_start,
        text_len,
    })
}

pub fn decode_text_chunk(data: &[u8], compressed: bool, page_height: i32) -> DjvuTextLayer {
    let owned;
    let raw = if compressed {
        match bzz_decode(data) {
            Ok(d) => {
                owned = d;
                owned.as_slice()
            }
            Err(_) => return DjvuTextLayer::default(),
        }
    } else {
        data
    };
    if raw.len() < 3 {
        return DjvuTextLayer::default();
    }
    let Ok(text_size_u32) = read_u24_be(raw, 0) else {
        return DjvuTextLayer::default();
    };
    let text_size = text_size_u32 as usize;
    if 3 + text_size > raw.len() {
        return DjvuTextLayer::default();
    }
    let text_bytes = &raw[3..3 + text_size];
    let text = String::from_utf8_lossy(text_bytes).into_owned();
    let mut layer = DjvuTextLayer {
        text,
        zones: Vec::new(),
    };
    if 3 + text_size + 1 < raw.len() {
        let mut cur = Cursor {
            data: raw,
            pos: 3 + text_size + 1,
        };
        if let Ok(root) = decode_zone(&mut cur, text_bytes, None, None, 0) {
            let mut zones = root.zone.children;
            for z in &mut zones {
                flip_zone_to_top_origin(z, page_height);
            }
            layer.zones = zones;
        }
    }
    layer
}

fn flip_zone_to_top_origin(zone: &mut DjvuTextZone, page_height: i32) {
    zone.y = page_height - (zone.y + zone.height);
    for child in &mut zone.children {
        flip_zone_to_top_origin(child, page_height);
    }
}

pub fn flatten_leaf_zones<'a>(zones: &'a [DjvuTextZone], out: &mut Vec<&'a DjvuTextZone>) {
    for z in zones {
        if z.children.is_empty() {
            if !z.text.trim().is_empty() && z.width > 0 && z.height > 0 {
                out.push(z);
            }
        } else {
            flatten_leaf_zones(&z.children, out);
        }
    }
}

/// Parses compressed `NAVM` outline records.
pub fn parse_navm(compressed: &[u8]) -> YomiriResult<Vec<DjvuOutlineNode>> {
    let data = bzz_decode(compressed)?;
    if data.len() < 2 {
        return Ok(Vec::new());
    }
    let total = usize::from(read_u16_be(&data, 0)?);
    let mut pos = 2usize;
    let mut remaining = total;

    fn read_node(
        data: &[u8],
        pos: &mut usize,
        remaining: &mut usize,
        depth: usize,
    ) -> YomiriResult<DjvuOutlineNode> {
        if depth > 64 || *pos >= data.len() || *remaining == 0 {
            return Err(YomiriError::ParseError(
                "DjVu NAVM: data daftar isi terpotong".to_string(),
            ));
        }
        *remaining -= 1;
        let child_count = usize::from(data[*pos]);
        *pos += 1;
        let desc_len = read_u24_be(data, *pos)? as usize;
        *pos += 3;
        let desc_end = pos
            .checked_add(desc_len)
            .filter(|&e| e <= data.len())
            .ok_or_else(|| YomiriError::ParseError("DjVu NAVM: label invalid".to_string()))?;
        let label = String::from_utf8_lossy(&data[*pos..desc_end]).into_owned();
        *pos = desc_end;

        let url_len = read_u24_be(data, *pos)? as usize;
        *pos += 3;
        let url_end = pos
            .checked_add(url_len)
            .filter(|&e| e <= data.len())
            .ok_or_else(|| YomiriError::ParseError("DjVu NAVM: url invalid".to_string()))?;
        let href = String::from_utf8_lossy(&data[*pos..url_end]).into_owned();
        *pos = url_end;

        let mut children = Vec::with_capacity(child_count.min(256));
        for _ in 0..child_count {
            if *remaining == 0 {
                break;
            }
            children.push(read_node(data, pos, remaining, depth + 1)?);
        }
        Ok(DjvuOutlineNode {
            label,
            href,
            children,
        })
    }

    let mut roots = Vec::new();
    while remaining > 0 && pos < data.len() {
        roots.push(read_node(&data, &mut pos, &mut remaining, 0)?);
    }
    Ok(roots)
}

/// Extracts common metadata fields from `ANTa`/`ANTz` S-expression annotation text.
pub fn parse_annotation_metadata(raw_text: &str) -> DjvuMetaFields {
    let mut meta = DjvuMetaFields::default();
    let lower = raw_text.to_ascii_lowercase();
    let Some(m_idx) = lower.find("(metadata") else {
        return meta;
    };
    let slice = &raw_text[m_idx..];

    // Supports both `(metadata (title "...") (author "..."))` and `(metadata "<xmp>...")`
    meta.title = extract_sexpr_kv(slice, "title")
        .or_else(|| extract_xml_tag(slice, "dc:title"))
        .or_else(|| extract_xml_tag(slice, "title"));
    meta.author = extract_sexpr_kv(slice, "author")
        .or_else(|| extract_sexpr_kv(slice, "creator"))
        .or_else(|| extract_xml_tag(slice, "dc:creator"))
        .or_else(|| extract_xml_tag(slice, "author"));
    meta.description = extract_sexpr_kv(slice, "subject")
        .or_else(|| extract_sexpr_kv(slice, "description"))
        .or_else(|| extract_xml_tag(slice, "dc:description"));
    meta.publisher =
        extract_sexpr_kv(slice, "publisher").or_else(|| extract_xml_tag(slice, "dc:publisher"));
    meta.language =
        extract_sexpr_kv(slice, "language").or_else(|| extract_xml_tag(slice, "dc:language"));
    meta
}

fn extract_sexpr_kv(text: &str, key: &str) -> Option<String> {
    let needle = format!("({key}");
    let lower = text.to_ascii_lowercase();
    let start = lower.find(&needle)?;
    let rest = &text[start + needle.len()..];
    let trimmed = rest.trim_start();
    let quoted = trimmed.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = quoted.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            break;
        }
        if ch == '\\'
            && let Some(next) = chars.next()
        {
            match next {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
        } else {
            out.push(ch);
        }
    }
    let clean = out.trim().to_string();
    (!clean.is_empty()).then_some(clean)
}

fn extract_xml_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let lower = text.to_ascii_lowercase();
    let s = lower.find(&open)?;
    let after_open = text[s..].find('>')? + s + 1;
    let e = lower[after_open..].find(&close)? + after_open;
    let val = text[after_open..e].trim();
    (!val.is_empty()).then(|| val.to_string())
}
