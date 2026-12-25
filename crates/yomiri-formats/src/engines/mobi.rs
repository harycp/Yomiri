//! Native pure-Rust PalmDOC (`TEXtREAd`), MOBI6, and KF8/AZW3 (`BOOKMOBI`) document engine.
//!
//! Key guarantees:
//! - Strict DRM detection (`encryption != 0` -> `YomiriError::EncryptedBook`).
//! - Safe `mobi_len` guards for `trailing_flags` (>= 228), `indx` (>= 232), and KF8 fields (>= 248).
//! - O(N) `u64`-window HUFF/CDIC decompression with depth limit (`32`) and bounds guards.
//! - Combo MOBI6+KF8 automatic fallback to MOBI6 if the KF8 half is damaged + Record 0 EXTH merge.
//! - Zero-fragment KF8 skeleton safety, fixed `RESC` `?>` off-by-two slice, TAGX `mask == 0` guard,
//!   cycle-safe NCX tree builder, MOBI6 binary NCX + multi-section `<guide>` TOC, `FONT` XOR+zlib
//!   deobfuscation, and fixed-layout manga KF8 support.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

use flate2::read::ZlibDecoder;
use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload, SectionStylesheet,
    media_util::{decode_html_entities, sniff_image_dimensions, sniff_image_mime},
    sanitize::{
        decode_text_auto, escape_html, extract_body_inner, extract_inline_styles,
        sanitize_book_html, strip_html_to_plain_text,
    },
};

const MAX_TEXT_STREAM_BYTES: usize = 128 * 1024 * 1024;
const MAX_HUFF_RECURSION: usize = 32;

#[derive(Debug, Clone)]
struct PdbIndex {
    name: String,
    pdb_type: [u8; 4],
    creator: [u8; 4],
    records: Vec<(u64, u64)>,
}

impl PdbIndex {
    fn parse(file: &mut File) -> YomiriResult<Self> {
        let file_len = file
            .metadata()
            .map_err(|e| YomiriError::IoError(e.to_string()))?
            .len();
        if file_len < 78 {
            return Err(YomiriError::ParseError(
                "Berkas MOBI/PDB terlalu pendek (< 78 byte)".to_string(),
            ));
        }
        let mut hdr = [0u8; 78];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut hdr)?;

        let name =
            String::from_utf8_lossy(hdr[0..32].split(|&b| b == 0).next().unwrap_or(&hdr[0..32]))
                .trim()
                .to_string();
        let pdb_type: [u8; 4] = hdr[60..64].try_into().unwrap_or([0; 4]);
        let creator: [u8; 4] = hdr[64..68].try_into().unwrap_or([0; 4]);
        let num_records = usize::from(u16::from_be_bytes([hdr[76], hdr[77]]));
        if num_records == 0 {
            return Err(YomiriError::ParseError(
                "Berkas PDB tidak memiliki record".to_string(),
            ));
        }

        let table_bytes = num_records.saturating_mul(8);
        if 78u64.saturating_add(table_bytes as u64) > file_len {
            return Err(YomiriError::ParseError(
                "Tabel record PDB melampaui ukuran berkas".to_string(),
            ));
        }

        let mut raw_table = vec![0u8; table_bytes];
        file.read_exact(&mut raw_table)?;
        let mut starts = Vec::with_capacity(num_records);
        for chunk in raw_table.as_chunks::<8>().0 {
            let off = u64::from(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            starts.push(off.min(file_len));
        }

        let mut records = Vec::with_capacity(num_records);
        for i in 0..num_records {
            let s = starts[i];
            let e = if i + 1 < num_records {
                starts[i + 1].max(s).min(file_len)
            } else {
                file_len
            };
            records.push((s, e));
        }

        Ok(Self {
            name,
            pdb_type,
            creator,
            records,
        })
    }

    fn read_record(&self, file: &mut File, index: usize) -> YomiriResult<Vec<u8>> {
        let &(start, end) = self
            .records
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Record PDB {index} di luar batas")))?;
        let len = usize::try_from(end.saturating_sub(start)).unwrap_or(0);
        let mut buf = vec![0u8; len];
        if len > 0 {
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut buf)?;
        }
        Ok(buf)
    }
}

#[derive(Debug, Clone)]
struct PalmDocHeader {
    compression: u16,
    text_length: u32,
    num_text_records: u16,
}

#[derive(Debug, Clone, Default)]
struct ExthMeta {
    authors: Vec<String>,
    publisher: Option<String>,
    description: Option<String>,
    isbn: Option<String>,
    subjects: Vec<String>,
    published_at: Option<String>,
    rights: Option<String>,
    asin: Option<String>,
    title: Option<String>,
    language: Option<String>,
    boundary: Option<usize>,
    cover_offset: Option<u32>,
    thumb_offset: Option<u32>,
    has_fake_cover: bool,
    cover_uri: Option<String>,
    fixed_layout: bool,
    book_type: Option<String>,
    original_resolution: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
struct MobiHeader {
    palmdoc: PalmDocHeader,
    version: u32,
    encoding: u32,
    title: String,
    locale_lang: u8,
    locale_region: u8,
    resource_start: Option<usize>,
    huffcdic: Option<usize>,
    num_huffcdic: usize,
    trailing_flags: u32,
    indx: Option<usize>,
    fdst: Option<usize>,
    frag: Option<usize>,
    skel: Option<usize>,
    guide: Option<usize>,
    exth: ExthMeta,
}

fn read_u16_be(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

fn read_u32_be(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

fn opt_record(v: u32) -> Option<usize> {
    if v == 0xFFFF_FFFF {
        None
    } else {
        usize::try_from(v).ok()
    }
}

fn encoding_from_mobi_code(code: u32) -> &'static encoding_rs::Encoding {
    match code {
        65001 => encoding_rs::UTF_8,
        1252 => encoding_rs::WINDOWS_1252,
        _ => encoding_rs::UTF_8,
    }
}

fn decode_mobi_bytes(bytes: &[u8], enc_code: u32) -> String {
    if enc_code == 65001 {
        if let Ok(s) = std::str::from_utf8(bytes) {
            return s.to_string();
        }
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if enc_code == 1252 {
        let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
        return decoded.into_owned();
    }
    decode_text_auto(bytes).0
}

fn parse_palmdoc_header(rec: &[u8]) -> YomiriResult<PalmDocHeader> {
    if rec.len() < 16 {
        return Err(YomiriError::ParseError(
            "Header PalmDOC terlalu pendek".to_string(),
        ));
    }
    let compression = read_u16_be(rec, 0).unwrap_or(1);
    let text_length = read_u32_be(rec, 4).unwrap_or(0);
    let num_text_records = read_u16_be(rec, 8).unwrap_or(0);
    let encryption = read_u16_be(rec, 12).unwrap_or(0);
    if encryption != 0 {
        return Err(YomiriError::EncryptedBook(format!(
            "Buku MOBI/AZW dilindungi DRM (tipe enkripsi {encryption})"
        )));
    }
    Ok(PalmDocHeader {
        compression,
        text_length,
        num_text_records,
    })
}

fn parse_exth(rec: &[u8], offset: usize, enc_code: u32) -> ExthMeta {
    let mut meta = ExthMeta::default();
    if offset + 12 > rec.len() || &rec[offset..offset + 4] != b"EXTH" {
        return meta;
    }
    let count = read_u32_be(rec, offset + 8).unwrap_or(0).min(2048);
    let mut pos = offset + 12;

    for _ in 0..count {
        if pos + 8 > rec.len() {
            break;
        }
        let tag = read_u32_be(rec, pos).unwrap_or(0);
        let len = read_u32_be(rec, pos + 4).unwrap_or(0) as usize;
        if len < 8 || pos.saturating_add(len) > rec.len() {
            break;
        }
        let val = &rec[pos + 8..pos + len];
        pos += len;

        let read_uint = |bytes: &[u8]| -> Option<u32> {
            match bytes.len() {
                1 => Some(u32::from(bytes[0])),
                2 => read_u16_be(bytes, 0).map(u32::from),
                4 => read_u32_be(bytes, 0),
                8 => read_u32_be(bytes, 4),
                _ => None,
            }
        };
        let read_str = |bytes: &[u8]| -> String {
            decode_mobi_bytes(bytes, enc_code)
                .trim_matches('\0')
                .trim()
                .to_string()
        };

        match tag {
            100 => {
                let s = read_str(val);
                if !s.is_empty() && !meta.authors.contains(&s) {
                    meta.authors.push(s);
                }
            }
            101 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.publisher = Some(s);
                }
            }
            103 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.description = Some(s);
                }
            }
            104 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.isbn = Some(s);
                }
            }
            105 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.subjects.push(s);
                }
            }
            106 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.published_at = Some(s);
                }
            }
            109 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.rights = Some(s);
                }
            }
            113 | 504 => {
                let s = read_str(val);
                if !s.is_empty() && meta.asin.is_none() {
                    meta.asin = Some(s);
                }
            }
            121 => {
                if let Some(v) = read_uint(val) {
                    meta.boundary = opt_record(v);
                }
            }
            122 => {
                let s = read_str(val).to_ascii_lowercase();
                if matches!(s.as_str(), "true" | "yes" | "1" | "pre-paginated") {
                    meta.fixed_layout = true;
                }
            }
            126 => {
                let s = read_str(val);
                if let Some((w, h)) = s.split_once('x').or_else(|| s.split_once('X'))
                    && let (Ok(wv), Ok(hv)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>())
                    && wv > 0
                    && hv > 0
                {
                    meta.original_resolution = Some((wv, hv));
                }
            }
            129 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.cover_uri = Some(s);
                }
            }
            131 => {
                let s = read_str(val).to_ascii_lowercase();
                if matches!(s.as_str(), "comic" | "manga" | "children") {
                    meta.fixed_layout = true;
                }
                if !s.is_empty() {
                    meta.book_type = Some(s);
                }
            }
            132 => {
                let s = read_str(val).to_ascii_lowercase();
                if s == "true" {
                    meta.fixed_layout = true;
                }
            }
            201 => {
                if let Some(v) = read_uint(val)
                    && v != 0xFFFF_FFFF
                {
                    meta.cover_offset = Some(v);
                }
            }
            202 => {
                if let Some(v) = read_uint(val)
                    && v != 0xFFFF_FFFF
                {
                    meta.thumb_offset = Some(v);
                }
            }
            203 => {
                if let Some(v) = read_uint(val) {
                    meta.has_fake_cover = v != 0;
                }
            }
            503 => {
                let s = read_str(val);
                if !s.is_empty() {
                    meta.title = Some(s);
                }
            }
            524 => {
                let s = read_str(val);
                if !s.is_empty() && meta.language.is_none() {
                    meta.language = Some(s);
                }
            }
            _ => {}
        }
    }
    meta
}

fn parse_mobi_header(rec: &[u8]) -> YomiriResult<MobiHeader> {
    let palmdoc = parse_palmdoc_header(rec)?;
    if rec.len() < 132 || &rec[16..20] != b"MOBI" {
        return Err(YomiriError::ParseError(
            "Header MOBI tidak ditemukan pada record header".to_string(),
        ));
    }

    let mobi_len = read_u32_be(rec, 20).unwrap_or(0) as usize;
    let encoding = read_u32_be(rec, 28).unwrap_or(65001);
    let version = read_u32_be(rec, 36).unwrap_or(6);

    let title_off = read_u32_be(rec, 84).unwrap_or(0) as usize;
    let title_len = read_u32_be(rec, 88).unwrap_or(0) as usize;
    let title = if title_off > 0 && title_off.saturating_add(title_len) <= rec.len() {
        decode_mobi_bytes(&rec[title_off..title_off + title_len], encoding)
            .trim_matches('\0')
            .trim()
            .to_string()
    } else {
        String::new()
    };

    let locale_region = *rec.get(94).unwrap_or(&0);
    let locale_lang = *rec.get(95).unwrap_or(&0);
    let resource_start = read_u32_be(rec, 108).and_then(opt_record);
    let huffcdic = read_u32_be(rec, 112).and_then(opt_record);
    let num_huffcdic = read_u32_be(rec, 116).unwrap_or(0) as usize;
    let exth_flag = read_u32_be(rec, 128).unwrap_or(0);

    // Strictly guard trailing_flags (offset 240..244 => mobi_len >= 228) and indx (>= 232)
    let trailing_flags = if mobi_len >= 228 && rec.len() >= 244 {
        read_u32_be(rec, 240).unwrap_or(0)
    } else {
        0
    };
    let indx = if mobi_len >= 232 && rec.len() >= 248 {
        read_u32_be(rec, 244).and_then(opt_record)
    } else {
        None
    };

    let (fdst, frag, skel, guide) = if version >= 8 && mobi_len >= 248 && rec.len() >= 256 {
        let fdst = read_u32_be(rec, 192).and_then(opt_record);
        let frag = read_u32_be(rec, 248).and_then(opt_record);
        let skel = read_u32_be(rec, 252).and_then(opt_record);
        let guide = if mobi_len >= 248 && rec.len() >= 264 {
            read_u32_be(rec, 260).and_then(opt_record)
        } else {
            None
        };
        (fdst, frag, skel, guide)
    } else {
        (None, None, None, None)
    };

    let exth = if (exth_flag & 0x40) != 0 {
        parse_exth(rec, 16usize.saturating_add(mobi_len), encoding)
    } else {
        ExthMeta::default()
    };

    Ok(MobiHeader {
        palmdoc,
        version,
        encoding,
        title,
        locale_lang,
        locale_region,
        resource_start,
        huffcdic,
        num_huffcdic,
        trailing_flags,
        indx,
        fdst,
        frag,
        skel,
        guide,
        exth,
    })
}

fn strip_trailing_bytes(mut slice: &[u8], flags: u32) -> &[u8] {
    if flags == 0 || slice.is_empty() {
        return slice;
    }
    let multibyte = (flags & 1) != 0;
    let extra_entries = (flags >> 1).count_ones();

    for _ in 0..extra_entries {
        if slice.is_empty() {
            break;
        }
        let mut size = 0usize;
        let mut shift = 0u32;
        let start = slice.len().saturating_sub(4);
        for &b in slice[start..].iter().rev() {
            size |= usize::from(b & 0x7F) << shift;
            shift += 7;
            if (b & 0x80) != 0 {
                break;
            }
        }
        if size == 0 || size > slice.len() {
            break;
        }
        slice = &slice[..slice.len() - size];
    }

    if multibyte && !slice.is_empty() {
        let overlap = usize::from(slice[slice.len() - 1] & 0x03) + 1;
        if overlap <= slice.len() {
            slice = &slice[..slice.len() - overlap];
        }
    }
    slice
}

fn decompress_palmdoc(src: &[u8], out: &mut Vec<u8>) {
    let mut i = 0usize;
    while i < src.len() {
        let b = src[i];
        i += 1;
        match b {
            0x00 | 0x09..=0x7F => out.push(b),
            0x01..=0x08 => {
                let count = usize::from(b);
                let end = i.saturating_add(count).min(src.len());
                out.extend_from_slice(&src[i..end]);
                i = end;
            }
            0x80..=0xBF => {
                if i >= src.len() {
                    break;
                }
                let next = src[i];
                i += 1;
                let pair = (u16::from(b) << 8) | u16::from(next);
                let distance = usize::from((pair & 0x3FFF) >> 3);
                let length = usize::from(pair & 0x07) + 3;
                if distance == 0 || distance > out.len() {
                    continue;
                }
                for _ in 0..length {
                    let byte = out[out.len() - distance];
                    out.push(byte);
                }
            }
            0xC0..=0xFF => {
                out.push(b' ');
                out.push(b ^ 0x80);
            }
        }
    }
}

struct HuffCdicDecoder {
    table1: [(bool, u8, u32); 256], // (term, codelen, maxcode)
    mincode: [u32; 33],
    maxcode: [u32; 33],
    dict: Vec<(Vec<u8>, bool)>,
}

impl HuffCdicDecoder {
    fn load(
        pdb: &PdbIndex,
        file: &mut File,
        start: usize,
        huff_idx: usize,
        num_huff: usize,
    ) -> YomiriResult<Self> {
        if num_huff < 2 {
            return Err(YomiriError::ParseError(
                "Record HUFF/CDIC tidak lengkap".to_string(),
            ));
        }
        let huff = pdb.read_record(file, start + huff_idx)?;
        if huff.len() < 24 || &huff[0..4] != b"HUFF" {
            return Err(YomiriError::ParseError(
                "Header HUFF tidak valid".to_string(),
            ));
        }
        let off1 = read_u32_be(&huff, 8).unwrap_or(0) as usize;
        let off2 = read_u32_be(&huff, 12).unwrap_or(0) as usize;
        if off1 + 256 * 4 > huff.len() || off2 + 64 * 4 > huff.len() {
            return Err(YomiriError::ParseError(
                "Tabel HUFF melebihi ukuran record".to_string(),
            ));
        }

        let mut table1 = [(false, 0u8, 0u32); 256];
        for (i, slot) in table1.iter_mut().enumerate() {
            let x = read_u32_be(&huff, off1 + i * 4).unwrap_or(0);
            *slot = ((x & 0x80) != 0, (x & 0x1F) as u8, x >> 8);
        }

        let mut mincode = [0u32; 33];
        let mut maxcode = [0u32; 33];
        for bits in 1..=32usize {
            let base = off2 + (bits - 1) * 8;
            let mn = read_u32_be(&huff, base).unwrap_or(0);
            let mx = read_u32_be(&huff, base + 4).unwrap_or(0);
            mincode[bits] = mn;
            maxcode[bits] = mx;
        }

        let mut dict: Vec<(Vec<u8>, bool)> = Vec::new();
        for c in 1..num_huff {
            let cdic = pdb.read_record(file, start + huff_idx + c)?;
            if cdic.len() < 16 || &cdic[0..4] != b"CDIC" {
                break;
            }
            let hdr_len = read_u32_be(&cdic, 4).unwrap_or(16) as usize;
            let total_entries = read_u32_be(&cdic, 8).unwrap_or(0) as usize;
            let code_len = read_u32_be(&cdic, 12).unwrap_or(0).min(20);
            let max_in_rec = 1usize << code_len;
            let remaining = total_entries.saturating_sub(dict.len());
            let count = max_in_rec.min(remaining);
            for idx in 0..count {
                let Some(rel_off) = read_u16_be(&cdic, hdr_len + idx * 2) else {
                    break;
                };
                let entry_pos = hdr_len.saturating_add(usize::from(rel_off));
                let Some(flag_len) = read_u16_be(&cdic, entry_pos) else {
                    break;
                };
                let slen = usize::from(flag_len & 0x7FFF);
                let is_decomp = (flag_len & 0x8000) != 0;
                let data_start = entry_pos + 2;
                let data_end = data_start.saturating_add(slen).min(cdic.len());
                dict.push((cdic[data_start..data_end].to_vec(), is_decomp));
            }
        }

        Ok(Self {
            table1,
            mincode,
            maxcode,
            dict,
        })
    }

    fn decompress(&mut self, src: &[u8], out: &mut Vec<u8>) -> YomiriResult<()> {
        self.decompress_inner(src, out, 0)
    }

    fn decompress_inner(
        &mut self,
        src: &[u8],
        out: &mut Vec<u8>,
        depth: usize,
    ) -> YomiriResult<()> {
        if depth > MAX_HUFF_RECURSION {
            return Err(YomiriError::ParseError(
                "Rekursi kamus HUFF/CDIC melebihi batas aman".to_string(),
            ));
        }
        let total_bits = src.len().saturating_mul(8);
        let mut bit_pos = 0usize;

        while bit_pos < total_bits {
            let byte_idx = bit_pos / 8;
            let bit_off = bit_pos % 8;
            let mut window: u64 = 0;
            for k in 0..5usize {
                let b = *src.get(byte_idx + k).unwrap_or(&0);
                window = (window << 8) | u64::from(b);
            }
            let bits32 = ((window << bit_off) >> 8) as u32;
            let top8 = (bits32 >> 24) as usize;
            let (term, mut codelen, mut maxcode) = self.table1[top8];
            if codelen == 0 {
                break;
            }
            if !term {
                while (codelen as usize) < 32 {
                    let shift = 32u32.saturating_sub(u32::from(codelen));
                    let code_val = if shift == 32 { 0 } else { bits32 >> shift };
                    if code_val >= self.mincode[codelen as usize] {
                        break;
                    }
                    codelen += 1;
                }
                if (codelen as usize) > 32 {
                    break;
                }
                maxcode = self.maxcode[codelen as usize];
            }

            if bit_pos.saturating_add(usize::from(codelen)) > total_bits {
                break;
            }
            bit_pos += usize::from(codelen);

            let shift = 32u32.saturating_sub(u32::from(codelen));
            let val = if shift == 32 { 0 } else { bits32 >> shift };
            let Some(dict_idx) = maxcode
                .checked_sub(val)
                .and_then(|v| usize::try_from(v).ok())
            else {
                break;
            };
            let Some((slice, is_decomp)) = self.dict.get(dict_idx).cloned() else {
                break;
            };
            if is_decomp {
                out.extend_from_slice(&slice);
            } else {
                let mut expanded = Vec::new();
                self.decompress_inner(&slice, &mut expanded, depth + 1)?;
                out.extend_from_slice(&expanded);
                if let Some(slot) = self.dict.get_mut(dict_idx) {
                    *slot = (expanded, true);
                }
            }
        }
        Ok(())
    }
}

fn read_forward_vwi(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    for _ in 0..9 {
        let &b = bytes.get(*pos)?;
        *pos += 1;
        val = (val << 7) | u64::from(b & 0x7F);
        if (b & 0x80) != 0 {
            return Some(val);
        }
    }
    Some(val)
}

#[derive(Debug, Clone)]
struct IndxEntry {
    name: String,
    tags: HashMap<u8, Vec<u64>>,
}

#[derive(Debug, Clone)]
struct IndxTable {
    entries: Vec<IndxEntry>,
    cncx: HashMap<u64, String>,
}

fn parse_indx_table(
    pdb: &PdbIndex,
    file: &mut File,
    start: usize,
    indx_rel: usize,
    fallback_enc: u32,
) -> YomiriResult<IndxTable> {
    let primary = pdb.read_record(file, start + indx_rel)?;
    if primary.len() < 56 || &primary[0..4] != b"INDX" {
        return Err(YomiriError::ParseError(
            "Header INDX tidak valid".to_string(),
        ));
    }
    let header_len = read_u32_be(&primary, 4).unwrap_or(192) as usize;
    let num_records = read_u32_be(&primary, 24).unwrap_or(0) as usize;
    let enc_code = read_u32_be(&primary, 28)
        .filter(|&c| c != 0xFFFF_FFFF && c != 0)
        .unwrap_or(fallback_enc);
    let num_cncx = read_u32_be(&primary, 52).unwrap_or(0) as usize;

    // Parse TAGX
    let mut num_control_bytes = 0usize;
    let mut tagx_entries: Vec<(u8, u8, u8, u8)> = Vec::new();
    if header_len + 12 <= primary.len() && &primary[header_len..header_len + 4] == b"TAGX" {
        let tagx_len = read_u32_be(&primary, header_len + 4).unwrap_or(12) as usize;
        num_control_bytes = read_u32_be(&primary, header_len + 8).unwrap_or(0) as usize;
        let end = header_len.saturating_add(tagx_len).min(primary.len());
        let mut p = header_len + 12;
        while p + 4 <= end {
            tagx_entries.push((primary[p], primary[p + 1], primary[p + 2], primary[p + 3]));
            p += 4;
        }
    }

    // Parse CNCX string records
    let mut cncx = HashMap::new();
    for c_idx in 0..num_cncx {
        let Ok(rec) = pdb.read_record(file, start + indx_rel + 1 + num_records + c_idx) else {
            break;
        };
        let mut pos = 0usize;
        while pos < rec.len() {
            let entry_offset = pos as u64;
            let Some(slen) = read_forward_vwi(&rec, &mut pos) else {
                break;
            };
            let slen = slen as usize;
            if slen == 0 || pos.saturating_add(slen) > rec.len() {
                break;
            }
            let text = decode_mobi_bytes(&rec[pos..pos + slen], enc_code);
            cncx.insert(((c_idx as u64) * 0x10000) + entry_offset, text);
            pos += slen;
        }
    }

    // Parse secondary INDX data records
    let mut entries = Vec::new();
    for r_idx in 0..num_records {
        let Ok(rec) = pdb.read_record(file, start + indx_rel + 1 + r_idx) else {
            break;
        };
        if rec.len() < 28 || &rec[0..4] != b"INDX" {
            continue;
        }
        let idxt_off = read_u32_be(&rec, 20).unwrap_or(0) as usize;
        let rec_entries = read_u32_be(&rec, 24).unwrap_or(0) as usize;
        if idxt_off + 4 > rec.len() || &rec[idxt_off..idxt_off + 4] != b"IDXT" {
            continue;
        }
        for e in 0..rec_entries {
            let Some(entry_off) = read_u16_be(&rec, idxt_off + 4 + e * 2).map(usize::from) else {
                break;
            };
            if entry_off >= rec.len() {
                continue;
            }
            let name_len = usize::from(rec[entry_off]);
            let name_start = entry_off + 1;
            let name_end = name_start.saturating_add(name_len).min(rec.len());
            let name = decode_mobi_bytes(&rec[name_start..name_end], enc_code);
            let ctrl_start = name_end;
            let ctrl_end = ctrl_start.saturating_add(num_control_bytes).min(rec.len());
            let control = &rec[ctrl_start..ctrl_end];
            let mut val_pos = ctrl_end;

            let mut tags: HashMap<u8, Vec<u64>> = HashMap::new();
            let mut ctrl_i = 0usize;
            // Collect (tag, num_values, count_or_byte_len_flag)
            let mut to_read: Vec<(u8, usize, bool)> = Vec::new();
            for &(tag, num_values, bitmask, end_flag) in &tagx_entries {
                if (end_flag & 1) != 0 {
                    ctrl_i += 1;
                    continue;
                }
                if bitmask == 0 {
                    continue;
                }
                let Some(&cb) = control.get(ctrl_i) else {
                    break;
                };
                let v = cb & bitmask;
                if v == 0 {
                    continue;
                }
                if v == bitmask {
                    if bitmask.count_ones() > 1 {
                        to_read.push((tag, 0, true));
                    } else {
                        to_read.push((tag, usize::from(num_values), false));
                    }
                } else {
                    let count = usize::from(v >> bitmask.trailing_zeros())
                        .saturating_mul(usize::from(num_values));
                    to_read.push((tag, count, false));
                }
            }

            for (tag, count, is_byte_len) in to_read {
                let mut vals = Vec::new();
                if is_byte_len {
                    if let Some(blen) = read_forward_vwi(&rec, &mut val_pos) {
                        let target = val_pos.saturating_add(blen as usize).min(rec.len());
                        while val_pos < target {
                            let before = val_pos;
                            if let Some(v) = read_forward_vwi(&rec, &mut val_pos) {
                                vals.push(v);
                            } else {
                                break;
                            }
                            if val_pos == before {
                                break;
                            }
                        }
                    }
                } else {
                    for _ in 0..count {
                        if let Some(v) = read_forward_vwi(&rec, &mut val_pos) {
                            vals.push(v);
                        } else {
                            break;
                        }
                    }
                }
                if !vals.is_empty() {
                    tags.insert(tag, vals);
                }
            }

            entries.push(IndxEntry { name, tags });
        }
    }

    Ok(IndxTable { entries, cncx })
}

fn decompress_text_stream(
    pdb: &PdbIndex,
    file: &mut File,
    start: usize,
    palmdoc: &PalmDocHeader,
    trailing_flags: u32,
    huff_cfg: Option<(usize, usize)>,
) -> YomiriResult<Vec<u8>> {
    let cap = usize::try_from(palmdoc.text_length)
        .unwrap_or(0)
        .min(MAX_TEXT_STREAM_BYTES);
    let mut out = Vec::with_capacity(cap);

    let mut huff = if palmdoc.compression == 17480 {
        let (h_idx, h_num) = huff_cfg.ok_or_else(|| {
            YomiriError::ParseError("Konfigurasi HUFF/CDIC tidak ditemukan".to_string())
        })?;
        Some(HuffCdicDecoder::load(pdb, file, start, h_idx, h_num)?)
    } else {
        None
    };

    let count = usize::from(palmdoc.num_text_records);
    for i in 1..=count {
        let rec_idx = start + i;
        if rec_idx >= pdb.records.len() {
            break;
        }
        let raw = pdb.read_record(file, rec_idx)?;
        let stripped = strip_trailing_bytes(&raw, trailing_flags);
        match palmdoc.compression {
            1 => out.extend_from_slice(stripped),
            2 => decompress_palmdoc(stripped, &mut out),
            17480 => {
                if let Some(decoder) = huff.as_mut() {
                    decoder.decompress(stripped, &mut out)?;
                }
            }
            other => {
                return Err(YomiriError::UnsupportedFormat(format!(
                    "Kompresi MOBI tidak didukung: {other}"
                )));
            }
        }
        if out.len() > MAX_TEXT_STREAM_BYTES {
            out.truncate(MAX_TEXT_STREAM_BYTES);
            break;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct SectionContent {
    html: String,
    stylesheets: Vec<SectionStylesheet>,
    fixed_resource_idx: Option<usize>,
}

enum MobiVariant {
    Sections(Vec<SectionContent>),
}

pub struct MobiDocument {
    format: BookFormat,
    pdb: PdbIndex,
    file: Mutex<File>,
    variant: MobiVariant,
    resource_start: Option<usize>,
    flows: Vec<Vec<u8>>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cover_record: Option<usize>,
    layout: LayoutMode,
    page_dims: Vec<(u32, u32)>,
}

impl MobiDocument {
    pub fn open(path: &Path, declared_format: BookFormat) -> YomiriResult<Self> {
        let mut file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let pdb = PdbIndex::parse(&mut file)?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                if pdb.name.is_empty() {
                    "Untitled MOBI".to_string()
                } else {
                    pdb.name.clone()
                }
            });

        let rec0 = pdb.read_record(&mut file, 0)?;

        // Legacy PalmDOC `TEXtREAd` (no MOBI header)
        if (&pdb.pdb_type == b"TEXt" && &pdb.creator == b"REAd")
            || rec0.len() < 20
            || &rec0[16..20] != b"MOBI"
        {
            return Self::open_palmdoc(path, declared_format, pdb, file, &rec0, fallback_title);
        }

        let header0 = parse_mobi_header(&rec0)?;
        let shared_resource_start = header0.resource_start;

        // Combo MOBI6 + KF8: try KF8 half first, safely fall back to MOBI6 on damaged KF8 half
        if header0.version < 8
            && let Some(boundary) = header0.exth.boundary
            && boundary > 0
            && boundary < pdb.records.len()
            && let Ok(kf8_rec) = pdb.read_record(&mut file, boundary)
            && let Ok(mut kf8_hdr) = parse_mobi_header(&kf8_rec)
        {
            merge_exth_fallback(&mut kf8_hdr.exth, &header0.exth);
            if kf8_hdr.title.is_empty() {
                kf8_hdr.title = header0.title.clone();
            }
            let effective_res = shared_resource_start
                .or_else(|| kf8_hdr.resource_start.map(|r| boundary.saturating_add(r)));
            if let Ok(doc) = Self::build_kf8(
                declared_format,
                pdb.clone(),
                file.try_clone()
                    .map_err(|e| YomiriError::IoError(e.to_string()))?,
                boundary,
                &kf8_hdr,
                effective_res,
                &fallback_title,
            ) {
                return Ok(doc);
            }
        }

        if header0.version >= 8
            && let Ok(doc) = Self::build_kf8(
                declared_format,
                pdb.clone(),
                file.try_clone()
                    .map_err(|e| YomiriError::IoError(e.to_string()))?,
                0,
                &header0,
                shared_resource_start,
                &fallback_title,
            )
        {
            return Ok(doc);
        }

        Self::build_mobi6(
            declared_format,
            pdb,
            file,
            &header0,
            shared_resource_start,
            &fallback_title,
        )
    }

    fn open_palmdoc(
        _path: &Path,
        format: BookFormat,
        pdb: PdbIndex,
        mut file: File,
        rec0: &[u8],
        fallback_title: String,
    ) -> YomiriResult<Self> {
        let palmdoc = parse_palmdoc_header(rec0)?;
        let raw = decompress_text_stream(&pdb, &mut file, 0, &palmdoc, 0, None)?;
        let (text, charset) = decode_text_auto(&raw);

        let chunk_chars = 24_000usize;
        let mut sections = Vec::new();
        let mut contents = Vec::new();
        let mut cur_html = String::new();
        let mut cur_len = 0usize;

        for para in text.split('\n') {
            let trimmed = para.trim();
            if trimmed.is_empty() {
                continue;
            }
            cur_html.push_str("<p>");
            cur_html.push_str(&escape_html(trimmed));
            cur_html.push_str("</p>\n");
            cur_len += trimmed.len();
            if cur_len >= chunk_chars {
                let idx = contents.len();
                sections.push(SectionInfo {
                    index: idx,
                    id: format!("palmdoc-{idx}"),
                    href: format!("sec-{idx:05}.html"),
                    title: Some(format!("Bagian {}", idx + 1)),
                    byte_size: cur_html.len() as u64,
                });
                contents.push(SectionContent {
                    html: std::mem::take(&mut cur_html),
                    stylesheets: Vec::new(),
                    fixed_resource_idx: None,
                });
                cur_len = 0;
            }
        }
        if !cur_html.is_empty() || contents.is_empty() {
            let idx = contents.len();
            if cur_html.is_empty() {
                cur_html.push_str("<p></p>");
            }
            sections.push(SectionInfo {
                index: idx,
                id: format!("palmdoc-{idx}"),
                href: format!("sec-{idx:05}.html"),
                title: Some(format!("Bagian {}", idx + 1)),
                byte_size: cur_html.len() as u64,
            });
            contents.push(SectionContent {
                html: cur_html,
                stylesheets: Vec::new(),
                fixed_resource_idx: None,
            });
        }

        let toc = fallback_toc_from_sections(&sections);
        let metadata = BookMetadata {
            title: fallback_title,
            charset: Some(charset),
            page_count: u32::try_from(sections.len()).unwrap_or(0),
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };

        Ok(Self {
            format,
            pdb,
            file: Mutex::new(file),
            variant: MobiVariant::Sections(contents),
            resource_start: None,
            flows: Vec::new(),
            metadata,
            toc,
            sections,
            cover_record: None,
            layout: LayoutMode::Reflowable,
            page_dims: Vec::new(),
        })
    }

    fn build_mobi6(
        format: BookFormat,
        pdb: PdbIndex,
        mut file: File,
        hdr: &MobiHeader,
        resource_start: Option<usize>,
        fallback_title: &str,
    ) -> YomiriResult<Self> {
        let huff_cfg = hdr.huffcdic.map(|h| (h, hdr.num_huffcdic));
        let raw_bytes = decompress_text_stream(
            &pdb,
            &mut file,
            0,
            &hdr.palmdoc,
            hdr.trailing_flags,
            huff_cfg,
        )?;

        // Split raw stream on `<mbp:pagebreak...>` byte positions
        let breaks = find_mbp_pagebreaks(&raw_bytes);
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut cursor = 0usize;
        for (b_start, b_end) in breaks {
            if b_start > cursor {
                ranges.push((cursor, b_start));
            }
            cursor = b_end;
        }
        if cursor < raw_bytes.len() || ranges.is_empty() {
            ranges.push((cursor.min(raw_bytes.len()), raw_bytes.len()));
        }

        // Collect all referenced `filepos` targets from NCX and anchor links
        let ncx_table = hdr
            .indx
            .and_then(|idx| parse_indx_table(&pdb, &mut file, 0, idx, hdr.encoding).ok());
        let mut filepos_targets: HashSet<usize> = HashSet::new();
        if let Some(ref tbl) = ncx_table {
            for e in &tbl.entries {
                if let Some(&off) = e.tags.get(&1).and_then(|v| v.first()) {
                    filepos_targets.insert(off as usize);
                }
            }
        }

        // Scan raw HTML for `filepos="NNNN"` links so we inject target anchors cleanly
        let full_decoded_for_scan = decode_mobi_bytes(&raw_bytes, hdr.encoding);
        collect_filepos_links(&full_decoded_for_scan, &mut filepos_targets);

        let locate_filepos = |fp: usize| -> usize {
            ranges
                .iter()
                .position(|&(s, e)| fp >= s && fp <= e)
                .unwrap_or_else(|| ranges.iter().rposition(|&(s, _)| s <= fp).unwrap_or(0))
        };

        let mut contents = Vec::with_capacity(ranges.len());
        let mut sections = Vec::with_capacity(ranges.len());
        let mut guide_toc_href: Option<usize> = None;

        // Check first and last sections for `<guide><reference type="toc" filepos="...">`
        for &check_idx in &[0usize, ranges.len().saturating_sub(1)] {
            if let Some(&(s, e)) = ranges.get(check_idx) {
                let txt = decode_mobi_bytes(&raw_bytes[s..e], hdr.encoding);
                if let Some(fp) = extract_mobi6_guide_toc_filepos(&txt) {
                    guide_toc_href = Some(fp);
                    break;
                }
            }
        }

        for (sec_idx, &(start, end)) in ranges.iter().enumerate() {
            let mut sec_bytes = raw_bytes[start..end].to_vec();
            // Inject `<a id="fileposN"></a>` in reverse byte order (snapping outside `<...>`)
            let mut local_targets: Vec<usize> = filepos_targets
                .iter()
                .copied()
                .filter(|&fp| fp >= start && fp < end)
                .collect();
            local_targets.sort_unstable();
            local_targets.dedup();
            for fp in local_targets.into_iter().rev() {
                let mut rel = fp - start;
                rel = snap_out_of_html_tag(&sec_bytes, rel);
                let marker = format!(r#"<a id="filepos{fp}"></a>"#);
                sec_bytes.splice(rel..rel, marker.bytes());
            }

            let decoded = decode_mobi_bytes(&sec_bytes, hdr.encoding);
            let stripped_guide = strip_tag_block(&decoded, "guide");
            let rewritten = rewrite_mobi6_html(&stripped_guide, &locate_filepos);
            let inline_css = extract_inline_styles(&rewritten);
            let mut stylesheets: Vec<SectionStylesheet> = inline_css
                .into_iter()
                .map(|css| SectionStylesheet {
                    base_path: String::new(),
                    css,
                })
                .collect();
            stylesheets.push(SectionStylesheet {
                base_path: String::new(),
                css: "blockquote { margin: 0.8em 1.5em; }".to_string(),
            });

            let clean_html = sanitize_book_html(extract_body_inner(&rewritten));
            sections.push(SectionInfo {
                index: sec_idx,
                id: format!("mobi-sec-{sec_idx}"),
                href: format!("sec-{sec_idx:05}.html"),
                title: None,
                byte_size: clean_html.len() as u64,
            });
            contents.push(SectionContent {
                html: clean_html,
                stylesheets,
                fixed_resource_idx: None,
            });
        }

        // Build TOC: prefer binary NCX, then HTML guide TOC, then section fallback
        let mut toc = if let Some(ref tbl) = ncx_table {
            build_ncx_toc(tbl, |e| {
                let fp = e.tags.get(&1)?.first().copied()? as usize;
                let s_idx = locate_filepos(fp);
                Some((s_idx, format!("sec-{s_idx:05}.html#filepos{fp}")))
            })
        } else {
            Vec::new()
        };

        if toc.is_empty()
            && let Some(toc_fp) = guide_toc_href
        {
            let toc_sec = locate_filepos(toc_fp);
            if let Some(sec) = contents.get(toc_sec) {
                toc = extract_html_toc_links(&sec.html);
            }
        }

        populate_section_titles(&mut sections, &toc);
        if toc.is_empty() {
            toc = fallback_toc_from_sections(&sections);
        }

        let cover_record = resolve_cover_record(&pdb, &mut file, &hdr.exth, resource_start);
        let metadata =
            build_book_metadata(hdr, fallback_title, sections.len(), LayoutMode::Reflowable);

        Ok(Self {
            format,
            pdb,
            file: Mutex::new(file),
            variant: MobiVariant::Sections(contents),
            resource_start,
            flows: Vec::new(),
            metadata,
            toc,
            sections,
            cover_record,
            layout: LayoutMode::Reflowable,
            page_dims: Vec::new(),
        })
    }

    fn build_kf8(
        format: BookFormat,
        pdb: PdbIndex,
        mut file: File,
        start: usize,
        hdr: &MobiHeader,
        resource_start: Option<usize>,
        fallback_title: &str,
    ) -> YomiriResult<Self> {
        let huff_cfg = hdr.huffcdic.map(|h| (h, hdr.num_huffcdic));
        let raw_stream = decompress_text_stream(
            &pdb,
            &mut file,
            start,
            &hdr.palmdoc,
            hdr.trailing_flags,
            huff_cfg,
        )?;

        // Parse FDST flow ranges
        let mut flows: Vec<Vec<u8>> = Vec::new();
        if let Some(fdst_rel) = hdr.fdst
            && let Ok(fdst_rec) = pdb.read_record(&mut file, start + fdst_rel)
            && fdst_rec.len() >= 12
            && &fdst_rec[0..4] == b"FDST"
        {
            let count = read_u32_be(&fdst_rec, 8).unwrap_or(0) as usize;
            for i in 0..count {
                let off = 12 + i * 8;
                let Some(s) = read_u32_be(&fdst_rec, off).map(|v| v as usize) else {
                    break;
                };
                let Some(e) = read_u32_be(&fdst_rec, off + 4).map(|v| v as usize) else {
                    break;
                };
                if s <= e && e <= raw_stream.len() {
                    flows.push(raw_stream[s..e].to_vec());
                } else {
                    flows.push(Vec::new());
                }
            }
        }
        if flows.is_empty() {
            flows.push(raw_stream);
        }
        let flow0 = &flows[0];

        let skel_rel = hdr
            .skel
            .ok_or_else(|| YomiriError::ParseError("Tabel SKEL KF8 tidak ditemukan".to_string()))?;
        let frag_rel = hdr
            .frag
            .ok_or_else(|| YomiriError::ParseError("Tabel FRAG KF8 tidak ditemukan".to_string()))?;

        let skel_tbl = parse_indx_table(&pdb, &mut file, start, skel_rel, hdr.encoding)?;
        let frag_tbl = parse_indx_table(&pdb, &mut file, start, frag_rel, hdr.encoding)?;

        // Assemble each skeleton + its fragments into full XHTML sections
        let mut frag_cursor = 0usize;
        let mut fid_to_section: HashMap<u64, (usize, usize)> = HashMap::new(); // fid -> (section_idx, frag_start_in_flow0)
        let mut raw_sections_html: Vec<String> = Vec::with_capacity(skel_tbl.entries.len());

        for (sec_idx, skel) in skel_tbl.entries.iter().enumerate() {
            let num_frags = skel
                .tags
                .get(&1)
                .and_then(|v| v.first())
                .copied()
                .unwrap_or(0) as usize;
            let skel_geom = skel.tags.get(&6).cloned().unwrap_or_default();
            let skel_off = skel_geom.first().copied().unwrap_or(0) as usize;
            let skel_len = skel_geom.get(1).copied().unwrap_or(0) as usize;
            let skel_end = skel_off.saturating_add(skel_len).min(flow0.len());
            let mut assembled = if skel_off < skel_end {
                flow0[skel_off..skel_end].to_vec()
            } else {
                Vec::new()
            };

            let frag_base = skel_off.saturating_add(skel_len);
            let mut insertions: Vec<(usize, Vec<u8>)> = Vec::with_capacity(num_frags);

            for _ in 0..num_frags {
                let Some(frag) = frag_tbl.entries.get(frag_cursor) else {
                    break;
                };
                frag_cursor += 1;

                let insert_abs = frag.name.trim().parse::<usize>().unwrap_or(skel_off);
                let fid = frag
                    .tags
                    .get(&4)
                    .and_then(|v| v.first())
                    .copied()
                    .unwrap_or(frag_cursor as u64 - 1);
                let fgeom = frag.tags.get(&6).cloned().unwrap_or_default();
                let f_rel_off = fgeom.first().copied().unwrap_or(0) as usize;
                let f_len = fgeom.get(1).copied().unwrap_or(0) as usize;
                let f_start = frag_base.saturating_add(f_rel_off).min(flow0.len());
                let f_end = f_start.saturating_add(f_len).min(flow0.len());

                fid_to_section.insert(fid, (sec_idx, f_start));
                let rel_ins = insert_abs.saturating_sub(skel_off);
                if f_start < f_end {
                    insertions.push((rel_ins, flow0[f_start..f_end].to_vec()));
                }
            }

            // Insert fragments into skeleton tracking cumulative shift + tag-boundary guard
            let mut delta = 0usize;
            for (rel_ins, piece) in insertions {
                let mut pos = rel_ins.saturating_add(delta).min(assembled.len());
                pos = snap_out_of_html_tag(&assembled, pos);
                let added = piece.len();
                assembled.splice(pos..pos, piece);
                delta += added;
            }

            raw_sections_html.push(decode_mobi_bytes(&assembled, hdr.encoding));
        }

        if raw_sections_html.is_empty() {
            return Err(YomiriError::ParseError(
                "KF8 tidak memiliki skeleton/bab".to_string(),
            ));
        }

        // Resolve CSS flows referenced by `<link href="kindle:flow:XXXX">` & rewrite `kindle:` URIs
        let mut contents = Vec::with_capacity(raw_sections_html.len());
        let mut sections = Vec::with_capacity(raw_sections_html.len());
        let mut fixed_img_count = 0usize;

        for (sec_idx, raw_html) in raw_sections_html.iter().enumerate() {
            let mut stylesheets: Vec<SectionStylesheet> = extract_inline_styles(raw_html)
                .into_iter()
                .map(|css| SectionStylesheet {
                    base_path: String::new(),
                    css: rewrite_kindle_urls_in_css(&css),
                })
                .collect();

            for flow_id in extract_linked_kindle_flow_ids(raw_html) {
                if let Some(css_bytes) = flows.get(flow_id) {
                    let css = decode_mobi_bytes(css_bytes, hdr.encoding);
                    stylesheets.push(SectionStylesheet {
                        base_path: String::new(),
                        css: rewrite_kindle_urls_in_css(&css),
                    });
                }
            }

            let fixed_res = if hdr.exth.fixed_layout {
                extract_single_kindle_embed_resource(raw_html)
            } else {
                None
            };
            if fixed_res.is_some() {
                fixed_img_count += 1;
            }

            let rewritten = rewrite_kf8_html(raw_html, &fid_to_section, flow0);
            let clean_html = sanitize_book_html(extract_body_inner(&rewritten));

            sections.push(SectionInfo {
                index: sec_idx,
                id: format!("kf8-sec-{sec_idx}"),
                href: format!("sec-{sec_idx:05}.html"),
                title: None,
                byte_size: clean_html.len() as u64,
            });
            contents.push(SectionContent {
                html: clean_html,
                stylesheets,
                fixed_resource_idx: fixed_res,
            });
        }

        // Fixed-layout comic/manga KF8 when majority of sections are single-image pages
        let is_fixed_comic = hdr.exth.fixed_layout
            && resource_start.is_some()
            && fixed_img_count * 2 >= contents.len().max(1);
        let layout = if is_fixed_comic {
            LayoutMode::Fixed
        } else {
            LayoutMode::Reflowable
        };

        let mut page_dims = Vec::new();
        if is_fixed_comic {
            let fallback_dim = hdr.exth.original_resolution.unwrap_or((800, 1200));
            page_dims = vec![fallback_dim; contents.len()];
        }

        // Build NCX TOC (or fallback to Guide / sections)
        let ncx_table = hdr
            .indx
            .and_then(|idx| parse_indx_table(&pdb, &mut file, start, idx, hdr.encoding).ok());
        let mut toc = if let Some(ref tbl) = ncx_table {
            build_ncx_toc(tbl, |e| {
                if let Some(pair) = e.tags.get(&6)
                    && let Some(&fid) = pair.first()
                    && let Some(&(s_idx, _)) = fid_to_section.get(&fid)
                {
                    return Some((s_idx, format!("sec-{s_idx:05}.html")));
                }
                None
            })
        } else {
            Vec::new()
        };

        if toc.is_empty()
            && let Some(guide_rel) = hdr.guide
            && let Ok(gtbl) = parse_indx_table(&pdb, &mut file, start, guide_rel, hdr.encoding)
        {
            for (i, e) in gtbl.entries.iter().enumerate() {
                let label = e
                    .tags
                    .get(&1)
                    .and_then(|v| v.first())
                    .and_then(|k| gtbl.cncx.get(k))
                    .cloned()
                    .unwrap_or_else(|| e.name.clone());
                let s_idx = e
                    .tags
                    .get(&6)
                    .and_then(|v| v.first())
                    .and_then(|fid| fid_to_section.get(fid).map(|&(s, _)| s));
                if let Some(idx) = s_idx {
                    toc.push(TocNode {
                        id: format!("guide-{i}"),
                        label,
                        href: format!("sec-{idx:05}.html"),
                        section_index: Some(idx),
                        children: Vec::new(),
                    });
                }
            }
        }

        populate_section_titles(&mut sections, &toc);
        if toc.is_empty() {
            toc = fallback_toc_from_sections(&sections);
        }

        let cover_record = resolve_cover_record(&pdb, &mut file, &hdr.exth, resource_start);
        let metadata = build_book_metadata(hdr, fallback_title, sections.len(), layout);

        Ok(Self {
            format,
            pdb,
            file: Mutex::new(file),
            variant: MobiVariant::Sections(contents),
            resource_start,
            flows,
            metadata,
            toc,
            sections,
            cover_record,
            layout,
            page_dims,
        })
    }

    fn read_resource_record(&self, res_idx: usize) -> YomiriResult<AssetBytes> {
        let base = self.resource_start.ok_or_else(|| {
            YomiriError::NotFound("Buku MOBI tidak memiliki tabel resource".to_string())
        })?;
        let mut guard = self
            .file
            .lock()
            .map_err(|_| YomiriError::IoError("MOBI file mutex poisoned".into()))?;
        let raw = self.pdb.read_record(&mut guard, base + res_idx)?;

        // Embedded FONT record (XOR obfuscated + optional zlib)
        if raw.len() >= 24 && &raw[0..4] == b"FONT" {
            let decoded = decode_mobi_font_record(&raw)?;
            let mime = if decoded.starts_with(b"OTTO") {
                "font/otf"
            } else if decoded.starts_with(b"wOFF") {
                "font/woff"
            } else if decoded.starts_with(b"wOF2") {
                "font/woff2"
            } else {
                "font/ttf"
            };
            return Ok(AssetBytes {
                mime_type: mime.to_string(),
                data: decoded,
            });
        }

        // AUDI / VIDE media wrapper: strip 12-byte header
        if raw.len() > 12 && (&raw[0..4] == b"AUDI" || &raw[0..4] == b"VIDE") {
            return Ok(AssetBytes {
                mime_type: "application/octet-stream".to_string(),
                data: raw[12..].to_vec(),
            });
        }

        let mime = sniff_image_mime(&raw)
            .unwrap_or("application/octet-stream")
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data: raw,
        })
    }
}

impl BookDocument for MobiDocument {
    fn format(&self) -> BookFormat {
        self.format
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
        let MobiVariant::Sections(ref list) = self.variant;
        let sec = list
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
            html: sec.html.clone(),
            base_path: String::new(),
            stylesheets: sec.stylesheets.clone(),
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let norm = path.trim_start_matches('/');
        if let Some(rest) = norm.strip_prefix("res/") {
            let num_part = rest.split('.').next().unwrap_or(rest);
            let idx = num_part
                .parse::<usize>()
                .map_err(|_| YomiriError::NotFound(format!("ID aset MOBI tidak valid: {path}")))?;
            return self.read_resource_record(idx);
        }
        if let Some(rest) = norm.strip_prefix("flow/") {
            let num_part = rest.split('.').next().unwrap_or(rest);
            let flow_id = num_part
                .parse::<usize>()
                .map_err(|_| YomiriError::NotFound(format!("ID flow KF8 tidak valid: {path}")))?;
            let data = self
                .flows
                .get(flow_id)
                .ok_or_else(|| YomiriError::NotFound(format!("Flow KF8 {flow_id} tidak ada")))?;
            let mime = sniff_image_mime(data).unwrap_or("text/plain; charset=utf-8");
            return Ok(AssetBytes {
                mime_type: mime.to_string(),
                data: data.clone(),
            });
        }
        Err(YomiriError::NotFound(format!(
            "Aset MOBI tidak ditemukan: {path}"
        )))
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        if self.layout != LayoutMode::Fixed {
            return Err(YomiriError::UnsupportedFormat(
                "MOBI/AZW3 reflowable menggunakan load_section_html".to_string(),
            ));
        }
        let MobiVariant::Sections(ref list) = self.variant;
        let sec = list
            .get(page)
            .ok_or_else(|| YomiriError::NotFound(format!("Halaman {page} di luar batas")))?;
        let res_idx = sec.fixed_resource_idx.ok_or_else(|| {
            YomiriError::NotFound(format!("Halaman fixed KF8 {page} tidak memiliki gambar"))
        })?;
        let asset = self.read_resource_record(res_idx)?;
        let (width, height) = sniff_image_dimensions(&asset.data)
            .or_else(|| self.page_dims.get(page).copied())
            .unwrap_or((800, 1200));
        Ok(RenderedPage {
            page_index: page,
            width,
            height,
            mime_type: asset.mime_type,
            image_bytes: asset.data,
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(rec_idx) = self.cover_record else {
            return Ok(None);
        };
        let mut guard = self
            .file
            .lock()
            .map_err(|_| YomiriError::IoError("MOBI file mutex poisoned".into()))?;
        let raw = self.pdb.read_record(&mut guard, rec_idx)?;
        if let Some(mime) = sniff_image_mime(&raw) {
            return Ok(Some(AssetBytes {
                mime_type: mime.to_string(),
                data: raw,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let MobiVariant::Sections(ref list) = self.variant;
        let sec = list
            .get(section)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {section} out of bounds")))?;
        Ok(strip_html_to_plain_text(&sec.html))
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        self.page_dims.clone()
    }
}

fn decode_mobi_font_record(raw: &[u8]) -> YomiriResult<Vec<u8>> {
    if raw.len() < 24 || &raw[0..4] != b"FONT" {
        return Err(YomiriError::ParseError("Record FONT tidak valid".into()));
    }
    let flags = read_u32_be(raw, 8).unwrap_or(0);
    let data_start = read_u32_be(raw, 12).unwrap_or(24) as usize;
    let key_len = read_u32_be(raw, 16).unwrap_or(0) as usize;
    let key_start = read_u32_be(raw, 20).unwrap_or(0) as usize;
    if data_start > raw.len() {
        return Err(YomiriError::ParseError(
            "Offset data FONT di luar batas".into(),
        ));
    }
    let mut payload = raw[data_start..].to_vec();

    // Bit 1: XOR obfuscated
    if (flags & 2) != 0 && key_len > 0 && key_start.saturating_add(key_len) <= raw.len() {
        let key = &raw[key_start..key_start + key_len];
        let xor_len = if key_len == 16 { 1024 } else { 1040 }.min(payload.len());
        for (i, b) in payload[..xor_len].iter_mut().enumerate() {
            *b ^= key[i % key_len];
        }
    }

    // Bit 0: zlib compressed
    if (flags & 1) != 0 {
        let mut decoder = ZlibDecoder::new(payload.as_slice());
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| YomiriError::ParseError(format!("Dekompresi font MOBI gagal: {e}")))?;
        return Ok(out);
    }
    Ok(payload)
}

fn merge_exth_fallback(dst: &mut ExthMeta, src: &ExthMeta) {
    if dst.authors.is_empty() {
        dst.authors = src.authors.clone();
    }
    if dst.publisher.is_none() {
        dst.publisher = src.publisher.clone();
    }
    if dst.description.is_none() {
        dst.description = src.description.clone();
    }
    if dst.isbn.is_none() {
        dst.isbn = src.isbn.clone();
    }
    if dst.subjects.is_empty() {
        dst.subjects = src.subjects.clone();
    }
    if dst.published_at.is_none() {
        dst.published_at = src.published_at.clone();
    }
    if dst.rights.is_none() {
        dst.rights = src.rights.clone();
    }
    if dst.asin.is_none() {
        dst.asin = src.asin.clone();
    }
    if dst.title.is_none() {
        dst.title = src.title.clone();
    }
    if dst.language.is_none() {
        dst.language = src.language.clone();
    }
    if dst.cover_offset.is_none() {
        dst.cover_offset = src.cover_offset;
    }
    if dst.thumb_offset.is_none() {
        dst.thumb_offset = src.thumb_offset;
    }
    if dst.cover_uri.is_none() {
        dst.cover_uri = src.cover_uri.clone();
    }
}

fn resolve_cover_record(
    pdb: &PdbIndex,
    file: &mut File,
    exth: &ExthMeta,
    resource_start: Option<usize>,
) -> Option<usize> {
    let base = resource_start?;
    let mut candidates: Vec<usize> = Vec::new();
    if let Some(off) = exth.cover_offset
        && !exth.has_fake_cover
    {
        candidates.push(base + off as usize);
    }
    if let Some(ref uri) = exth.cover_uri
        && let Some(idx) = parse_kindle_embed_zero_based(uri)
    {
        candidates.push(base + idx);
    }
    if let Some(off) = exth.cover_offset
        && exth.has_fake_cover
    {
        candidates.push(base + off as usize);
    }
    if let Some(off) = exth.thumb_offset {
        candidates.push(base + off as usize);
    }
    // Bounded scan of first 16 resources as fallback
    for i in 0..16usize {
        if base + i < pdb.records.len() {
            candidates.push(base + i);
        }
    }

    for rec_idx in candidates {
        if let Ok(raw) = pdb.read_record(file, rec_idx)
            && sniff_image_mime(&raw).is_some_and(|m| m != "image/svg+xml")
        {
            return Some(rec_idx);
        }
    }
    None
}

fn build_book_metadata(
    hdr: &MobiHeader,
    fallback_title: &str,
    section_count: usize,
    layout: LayoutMode,
) -> BookMetadata {
    let title = hdr
        .exth
        .title
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| (!hdr.title.is_empty()).then(|| hdr.title.clone()))
        .unwrap_or_else(|| fallback_title.to_string());
    let author = hdr.exth.authors.join(", ");
    let language = hdr
        .exth
        .language
        .clone()
        .or_else(|| mobi_locale_to_bcp47(hdr.locale_lang, hdr.locale_region));

    BookMetadata {
        title,
        author,
        description: hdr.exth.description.clone(),
        publisher: hdr.exth.publisher.clone(),
        language,
        isbn: hdr.exth.isbn.clone(),
        identifier: hdr.exth.asin.clone(),
        subject: (!hdr.exth.subjects.is_empty()).then(|| hdr.exth.subjects.join(", ")),
        rights: hdr.exth.rights.clone(),
        published_at: hdr.exth.published_at.clone(),
        charset: Some(
            encoding_from_mobi_code(hdr.encoding)
                .name()
                .to_ascii_lowercase(),
        ),
        page_count: u32::try_from(section_count).unwrap_or(0),
        layout,
    }
}

fn mobi_locale_to_bcp47(lang: u8, region: u8) -> Option<String> {
    let code = match lang {
        0x01 => "ar",
        0x04 => match region >> 2 {
            1 | 3 | 5 => "zh-TW",
            _ => "zh-CN",
        },
        0x07 => "de",
        0x09 => "en",
        0x0A => "es",
        0x0C => "fr",
        0x10 => "it",
        0x11 => "ja",
        0x12 => "ko",
        0x13 => "nl",
        0x15 => "pl",
        0x16 => "pt",
        0x19 => "ru",
        0x1E => "th",
        0x1F => "tr",
        0x21 => "id",
        0x2A => "vi",
        _ => return None,
    };
    Some(code.to_string())
}

fn find_mbp_pagebreaks(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let needle = b"<mbp:pagebreak";
    let mut i = 0usize;
    while i + needle.len() <= bytes.len() {
        if bytes[i..i + needle.len()].eq_ignore_ascii_case(needle)
            && let Some(gt_rel) = bytes[i + needle.len()..].iter().position(|&b| b == b'>')
        {
            let end = i + needle.len() + gt_rel + 1;
            out.push((i, end));
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

fn snap_out_of_html_tag(bytes: &[u8], mut pos: usize) -> usize {
    pos = pos.min(bytes.len());
    // Ensure UTF-8 char boundary if valid UTF-8
    while pos > 0 && pos < bytes.len() && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    // Check if inside `<...>`
    let back = pos.saturating_sub(256);
    if let Some(lt) = bytes[back..pos].iter().rposition(|&b| b == b'<') {
        let lt_abs = back + lt;
        if !bytes[lt_abs..pos].contains(&b'>') {
            return lt_abs;
        }
    }
    pos
}

fn collect_filepos_links(html: &str, out: &mut HashSet<usize>) {
    let lower = html.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find("filepos=") {
        let val_start = search_from + rel + 8;
        let rest = &html[val_start..];
        let trimmed = rest.trim_start_matches(['"', '\'', ' ']);
        let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(fp) = digits.parse::<usize>() {
            out.insert(fp);
        }
        search_from = val_start;
    }
}

fn extract_mobi6_guide_toc_filepos(html: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let g_start = lower.find("<guide")?;
    let g_end = lower[g_start..].find("</guide>").map(|e| g_start + e)?;
    let guide = &html[g_start..g_end];
    let g_low = &lower[g_start..g_end];
    let mut pos = 0usize;
    while let Some(rel) = g_low[pos..].find("<reference") {
        let tag_start = pos + rel;
        let tag_end = g_low[tag_start..].find('>').map(|e| tag_start + e + 1)?;
        let tag = &guide[tag_start..tag_end];
        let tag_low = &g_low[tag_start..tag_end];
        if (tag_low.contains("type=\"toc\"") || tag_low.contains("type='toc'"))
            && let Some(fp_rel) = tag_low.find("filepos=")
        {
            let digits: String = tag[fp_rel + 8..]
                .trim_start_matches(['"', '\'', ' '])
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(fp) = digits.parse::<usize>() {
                return Some(fp);
            }
        }
        pos = tag_end;
    }
    None
}

fn strip_tag_block(html: &str, tag_name: &str) -> String {
    let open = format!("<{tag_name}");
    let close = format!("</{tag_name}>");
    let lower = html.to_ascii_lowercase();
    if let Some(s) = lower.find(&open)
        && let Some(e_rel) = lower[s..].find(&close)
    {
        let mut out = String::with_capacity(html.len());
        out.push_str(&html[..s]);
        out.push_str(&html[s + e_rel + close.len()..]);
        return out;
    }
    html.to_string()
}

fn rewrite_mobi6_html<F: Fn(usize) -> usize>(html: &str, locate_filepos: &F) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut i = 0usize;
    let bytes = html.as_bytes();

    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(gt_rel) = bytes[i..].iter().position(|&b| b == b'>')
        {
            let tag = &html[i..=i + gt_rel];
            let lower = tag.to_ascii_lowercase();
            if lower.starts_with("<mbp:pagebreak") {
                i += gt_rel + 1;
                continue;
            }
            if lower.starts_with("<img")
                && let Some(rec_idx) = extract_attr_usize(tag, "hirecindex")
                    .or_else(|| extract_attr_usize(tag, "recindex"))
                    .or_else(|| extract_attr_usize(tag, "lorecindex"))
                && rec_idx >= 1
            {
                let rewritten = format!(r#"<img src="res/{:05}.img" alt="" />"#, rec_idx - 1);
                out.push_str(&rewritten);
                i += gt_rel + 1;
                continue;
            }
            if lower.starts_with("<a")
                && let Some(fp) = extract_attr_usize(tag, "filepos")
            {
                let sec = locate_filepos(fp);
                out.push_str(&format!(r#"<a href="sec-{sec:05}.html#filepos{fp}">"#));
                i += gt_rel + 1;
                continue;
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

fn extract_attr_usize(tag: &str, attr_name: &str) -> Option<usize> {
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
    val.trim().parse::<usize>().ok()
}

fn parse_kindle_embed_zero_based(uri: &str) -> Option<usize> {
    let lower = uri.to_ascii_lowercase();
    let rest = lower.strip_prefix("kindle:embed:")?;
    let token = rest.split(['?', '#', '"', '\'', ')', ' ']).next()?;
    let id_1based = usize::from_str_radix(token, 32).ok()?;
    id_1based.checked_sub(1)
}

fn parse_kindle_flow_id(uri: &str) -> Option<usize> {
    let lower = uri.to_ascii_lowercase();
    let rest = lower.strip_prefix("kindle:flow:")?;
    let token = rest.split(['?', '#', '"', '\'', ')', ' ']).next()?;
    usize::from_str_radix(token, 32).ok()
}

fn extract_linked_kindle_flow_ids(html: &str) -> Vec<usize> {
    let mut ids = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<link") {
        let start = pos + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let tag = &html[start..=start + end_rel];
        let t_low = &lower[start..=start + end_rel];
        if t_low.contains("stylesheet")
            && let Some(k_rel) = t_low.find("kindle:flow:")
            && let Some(fid) = parse_kindle_flow_id(&tag[k_rel..])
            && !ids.contains(&fid)
        {
            ids.push(fid);
        }
        pos = start + end_rel + 1;
    }
    ids
}

fn extract_single_kindle_embed_resource(html: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let k_idx = lower.find("kindle:embed:")?;
    parse_kindle_embed_zero_based(&html[k_idx..])
}

fn rewrite_kindle_urls_in_css(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    let lower = css.to_ascii_lowercase();
    while i < css.len() {
        if let Some(rel) = lower[i..].find("kindle:embed:") {
            let abs = i + rel;
            out.push_str(&css[i..abs]);
            let rest = &css[abs..];
            let token_end = rest
                .find(['"', '\'', ')', ' ', ';', '\r', '\n'])
                .unwrap_or(rest.len());
            if let Some(res_idx) = parse_kindle_embed_zero_based(&rest[..token_end]) {
                out.push_str(&format!("res/{res_idx:05}.res"));
            } else {
                out.push_str(&rest[..token_end]);
            }
            i = abs + token_end;
        } else {
            out.push_str(&css[i..]);
            break;
        }
    }
    out
}

fn rewrite_kf8_html(
    html: &str,
    fid_to_section: &HashMap<u64, (usize, usize)>,
    _flow0: &[u8],
) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut i = 0usize;
    let lower = html.to_ascii_lowercase();

    while i < html.len() {
        if let Some(rel) = lower[i..].find("kindle:") {
            let abs = i + rel;
            out.push_str(&html[i..abs]);
            let rest = &html[abs..];
            let token_end = rest
                .find(['"', '\'', ' ', '>', ')', '\r', '\n'])
                .unwrap_or(rest.len());
            let uri = &rest[..token_end];
            let uri_low = uri.to_ascii_lowercase();

            if let Some(res_idx) = parse_kindle_embed_zero_based(&uri_low) {
                out.push_str(&format!("res/{res_idx:05}.img"));
            } else if let Some(flow_id) = parse_kindle_flow_id(&uri_low) {
                out.push_str(&format!("flow/{flow_id:05}.bin"));
            } else if let Some(pos_rest) = uri_low.strip_prefix("kindle:pos:fid:") {
                let fid_str = pos_rest.split(':').next().unwrap_or("");
                if let Ok(fid) = u64::from_str_radix(fid_str, 32)
                    && let Some(&(sec_idx, _)) = fid_to_section.get(&fid)
                {
                    out.push_str(&format!("sec-{sec_idx:05}.html"));
                } else {
                    out.push('#');
                }
            } else {
                out.push_str(uri);
            }
            i = abs + token_end;
        } else {
            out.push_str(&html[i..]);
            break;
        }
    }
    out
}

fn build_ncx_toc<F>(tbl: &IndxTable, resolve_target: F) -> Vec<TocNode>
where
    F: Fn(&IndxEntry) -> Option<(usize, String)>,
{
    let n = tbl.entries.len();
    if n == 0 {
        return Vec::new();
    }
    let mut labels = Vec::with_capacity(n);
    let mut targets = Vec::with_capacity(n);
    let mut parents: Vec<Option<usize>> = Vec::with_capacity(n);

    for (idx, e) in tbl.entries.iter().enumerate() {
        let label = e
            .tags
            .get(&3)
            .and_then(|v| v.first())
            .and_then(|k| tbl.cncx.get(k))
            .map(|s| decode_html_entities(s).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Bab {}", idx + 1));
        labels.push(label);
        targets.push(resolve_target(e));
        let p = e
            .tags
            .get(&21)
            .and_then(|v| v.first())
            .copied()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&p_idx| p_idx < n && p_idx != idx);
        parents.push(p);
    }

    let mut children_by_parent: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut roots: Vec<usize> = Vec::new();
    for (idx, p) in parents.iter().enumerate() {
        if let Some(p_idx) = p {
            children_by_parent.entry(*p_idx).or_default().push(idx);
        } else {
            roots.push(idx);
        }
    }
    if roots.is_empty() {
        roots = (0..n).collect();
    }

    fn build_node(
        idx: usize,
        labels: &[String],
        targets: &[Option<(usize, String)>],
        children_by_parent: &BTreeMap<usize, Vec<usize>>,
        visited: &mut [bool],
    ) -> Option<TocNode> {
        if visited[idx] {
            return None;
        }
        visited[idx] = true;
        let mut children = Vec::new();
        if let Some(ch_list) = children_by_parent.get(&idx) {
            for &c in ch_list {
                if let Some(child) = build_node(c, labels, targets, children_by_parent, visited) {
                    children.push(child);
                }
            }
        }
        let (sec_idx, href) = targets[idx]
            .clone()
            .map(|(s, h)| (Some(s), h))
            .unwrap_or_else(|| (None, String::new()));
        Some(TocNode {
            id: format!("ncx-{idx}"),
            label: labels[idx].clone(),
            href,
            section_index: sec_idx,
            children,
        })
    }

    let mut visited = vec![false; n];
    let mut out = Vec::new();
    for r in roots {
        if let Some(node) = build_node(r, &labels, &targets, &children_by_parent, &mut visited) {
            out.push(node);
        }
    }
    out
}

fn extract_html_toc_links(html: &str) -> Vec<TocNode> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<a ") {
        let start = pos + rel;
        let Some(open_end) = lower[start..].find('>') else {
            break;
        };
        let tag = &html[start..=start + open_end];
        let body_start = start + open_end + 1;
        let Some(close_rel) = lower[body_start..].find("</a>") else {
            break;
        };
        let label = strip_html_to_plain_text(&html[body_start..body_start + close_rel]);
        if let Some(href_idx) = tag.to_ascii_lowercase().find("href=\"") {
            let rest = &tag[href_idx + 6..];
            if let Some(href) = rest.split('"').next()
                && let Some(sec_str) = href.strip_prefix("sec-")
                && let Ok(sec_idx) = sec_str.split('.').next().unwrap_or("").parse::<usize>()
                && !label.is_empty()
            {
                out.push(TocNode {
                    id: format!("toc-{}", out.len()),
                    label,
                    href: href.to_string(),
                    section_index: Some(sec_idx),
                    children: Vec::new(),
                });
            }
        }
        pos = body_start + close_rel + 4;
    }
    out
}

fn populate_section_titles(sections: &mut [SectionInfo], toc: &[TocNode]) {
    fn walk(nodes: &[TocNode], map: &mut HashMap<usize, String>) {
        for node in nodes {
            if let Some(idx) = node.section_index
                && !node.label.is_empty()
            {
                map.entry(idx).or_insert_with(|| node.label.clone());
            }
            walk(&node.children, map);
        }
    }
    let mut map = HashMap::new();
    walk(toc, &mut map);
    for sec in sections {
        if let Some(t) = map.get(&sec.index) {
            sec.title = Some(t.clone());
        }
    }
}

fn fallback_toc_from_sections(sections: &[SectionInfo]) -> Vec<TocNode> {
    sections
        .iter()
        .map(|sec| TocNode {
            id: format!("sec-{}", sec.index),
            label: sec
                .title
                .clone()
                .unwrap_or_else(|| format!("Bab {}", sec.index + 1)),
            href: sec.href.clone(),
            section_index: Some(sec.index),
            children: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;

    use super::*;

    fn build_synthetic_mobi6(html: &[u8], title: &str, encrypted: bool) -> Vec<u8> {
        let mut rec0 = vec![0u8; 256];
        // PalmDOC header
        rec0[0..2].copy_from_slice(&1u16.to_be_bytes()); // uncompressed
        rec0[4..8].copy_from_slice(&(html.len() as u32).to_be_bytes());
        rec0[8..10].copy_from_slice(&1u16.to_be_bytes()); // 1 text record
        rec0[10..12].copy_from_slice(&4096u16.to_be_bytes());
        rec0[12..14].copy_from_slice(&(if encrypted { 2u16 } else { 0u16 }).to_be_bytes());
        // MOBI header (length = 232)
        rec0[16..20].copy_from_slice(b"MOBI");
        rec0[20..24].copy_from_slice(&232u32.to_be_bytes());
        rec0[24..28].copy_from_slice(&2u32.to_be_bytes());
        rec0[28..32].copy_from_slice(&65001u32.to_be_bytes()); // UTF-8
        rec0[36..40].copy_from_slice(&6u32.to_be_bytes()); // MOBI6
        let title_off = 256u32;
        rec0[84..88].copy_from_slice(&title_off.to_be_bytes());
        rec0[88..92].copy_from_slice(&(title.len() as u32).to_be_bytes());
        rec0[108..112].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        rec0[244..248].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        rec0.extend_from_slice(title.as_bytes());

        let mut pdb = vec![0u8; 78 + 2 * 8];
        pdb[0..4].copy_from_slice(b"Test");
        pdb[60..68].copy_from_slice(b"BOOKMOBI");
        pdb[76..78].copy_from_slice(&2u16.to_be_bytes());
        let off0 = pdb.len() as u32;
        let off1 = off0 + rec0.len() as u32;
        pdb[78..82].copy_from_slice(&off0.to_be_bytes());
        pdb[86..90].copy_from_slice(&off1.to_be_bytes());
        pdb.extend_from_slice(&rec0);
        pdb.extend_from_slice(html);
        pdb
    }

    #[test]
    fn opens_mobi6_splits_pagebreaks_and_rejects_drm() {
        let html = b"<html><body><h1>Bab 1</h1><p>Halo Dunia</p><mbp:pagebreak/><h1>Bab 2</h1><p>Lanjutan</p></body></html>";
        let bytes = build_synthetic_mobi6(html, "Novel Uji MOBI", false);
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(&bytes).unwrap();

        let doc = MobiDocument::open(tmp.path(), BookFormat::Mobi).expect("open mobi6");
        assert_eq!(doc.metadata().title, "Novel Uji MOBI");
        assert_eq!(doc.sections().len(), 2);
        assert!(
            doc.load_section_html(0)
                .unwrap()
                .html
                .contains("Halo Dunia")
        );
        assert!(doc.load_section_html(1).unwrap().html.contains("Lanjutan"));

        let drm_bytes = build_synthetic_mobi6(html, "DRM Book", true);
        let mut tmp_drm = NamedTempFile::new().unwrap();
        tmp_drm.write_all(&drm_bytes).unwrap();
        let err = MobiDocument::open(tmp_drm.path(), BookFormat::Azw3)
            .err()
            .expect("drm must fail");
        assert!(matches!(err, YomiriError::EncryptedBook(_)));
    }

    #[test]
    fn decompresses_palmdoc_lz77_correctly() {
        // literal "AB", then back-reference distance=2, len=4 -> "ABABAB", then space+'c' (0xC0 | 'c' = 0xE3)
        let pair: u16 = 0x8000 | (2 << 3) | 1; // dist=2, len=1+3=4
        let input = [
            b'A',
            b'B',
            (pair >> 8) as u8,
            (pair & 0xFF) as u8,
            b'c' ^ 0x80,
        ];
        let mut out = Vec::new();
        decompress_palmdoc(&input, &mut out);
        assert_eq!(out, b"ABABAB c");
    }
}
