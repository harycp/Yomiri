//! Pure-Rust StarDict (`.ifo` + `.idx`/`.idx.gz` + `.dict`/`.dict.dz` + `.syn`) reader.
//!
//! Supports both 32-bit and 64-bit `.idx` offsets (`idxoffsetbits`), exact GLib
//! `g_ascii_strcasecmp` + `strcmp` sorting (`stardict_strcmp`), DictZip random access,
//! `.syn` synonym lookup, and `sametypesequence` decoding (`h`, `x`, `k`, `m`, `g`, `t`).

use std::{
    cmp::Ordering,
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

use flate2::read::GzDecoder;
use haread_models::{HareadError, HareadResult};

use super::dictzip::DictZipReader;

#[derive(Debug, Clone)]
struct IdxEntry {
    word: String,
    offset: u64,
    size: u32,
}

#[derive(Debug, Clone)]
struct SynEntry {
    synonym: String,
    orig_idx: usize,
}

enum DictDataSource {
    Plain(File),
    DictZip(DictZipReader),
}

impl DictDataSource {
    fn read_slice(&mut self, offset: u64, size: usize) -> HareadResult<Vec<u8>> {
        match self {
            Self::Plain(f) => {
                let capped = size.min(4 * 1024 * 1024);
                f.seek(SeekFrom::Start(offset))
                    .map_err(|e| HareadError::IoError(e.to_string()))?;
                let mut buf = vec![0u8; capped];
                let mut total = 0usize;
                while total < capped {
                    let n = f
                        .read(&mut buf[total..])
                        .map_err(|e| HareadError::IoError(e.to_string()))?;
                    if n == 0 {
                        break;
                    }
                    total += n;
                }
                buf.truncate(total);
                Ok(buf)
            }
            Self::DictZip(dz) => dz.read_slice(offset, size),
        }
    }
}

/// Thread-safe StarDict dictionary handle.
pub struct StarDictHandle {
    pub bookname: String,
    pub word_count: usize,
    same_type_sequence: String,
    entries: Vec<IdxEntry>,
    synonyms: Vec<SynEntry>,
    source: Mutex<DictDataSource>,
}

/// Exact StarDict index comparator: ASCII-only case-insensitive comparison (`g_ascii_strcasecmp`)
/// with raw byte `strcmp` tie-breaker.
#[must_use]
pub fn stardict_strcmp(a: &[u8], b: &[u8]) -> Ordering {
    for (&ba, &bb) in a.iter().zip(b.iter()) {
        let la = ba.to_ascii_lowercase();
        let lb = bb.to_ascii_lowercase();
        if la != lb {
            return la.cmp(&lb);
        }
    }
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    a.cmp(b)
}

#[must_use]
fn stardict_ascii_ci_cmp(a: &[u8], b: &[u8]) -> Ordering {
    for (&ba, &bb) in a.iter().zip(b.iter()) {
        let la = ba.to_ascii_lowercase();
        let lb = bb.to_ascii_lowercase();
        if la != lb {
            return la.cmp(&lb);
        }
    }
    a.len().cmp(&b.len())
}

impl StarDictHandle {
    pub fn open(ifo_path: &Path) -> HareadResult<Self> {
        let ifo_text = fs::read_to_string(ifo_path)
            .map_err(|e| HareadError::ParseError(format!("Gagal membaca berkas .ifo: {e}")))?;
        let mut lines = ifo_text.lines();
        let first_line = lines.next().unwrap_or("").trim();
        if !first_line.starts_with("StarDict's dict ifo file") {
            return Err(HareadError::ParseError(
                "Header berkas .ifo StarDict tidak valid".to_string(),
            ));
        }

        let mut meta = HashMap::<String, String>::new();
        for line in lines {
            if let Some((k, v)) = line.split_once('=') {
                meta.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }

        let bookname = meta
            .get("bookname")
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                ifo_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Kamus StarDict")
                    .to_string()
            });
        let idx_offset_bits: u32 = meta
            .get("idxoffsetbits")
            .and_then(|s| s.parse().ok())
            .unwrap_or(32);
        if idx_offset_bits != 32 && idx_offset_bits != 64 {
            return Err(HareadError::ParseError(format!(
                "Nilai idxoffsetbits tidak didukung: {idx_offset_bits}"
            )));
        }
        let same_type_sequence = meta.get("sametypesequence").cloned().unwrap_or_default();

        let parent = ifo_path.parent().unwrap_or_else(|| Path::new("."));
        let stem = ifo_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();

        // Locate .idx or .idx.gz
        let idx_bytes = if parent.join(format!("{stem}.idx")).is_file() {
            fs::read(parent.join(format!("{stem}.idx")))
                .map_err(|e| HareadError::IoError(e.to_string()))?
        } else if parent.join(format!("{stem}.idx.gz")).is_file() {
            let gz_bytes = fs::read(parent.join(format!("{stem}.idx.gz")))
                .map_err(|e| HareadError::IoError(e.to_string()))?;
            gunzip_tolerant(&gz_bytes)?
        } else {
            return Err(HareadError::ParseError(
                "Berkas indeks (.idx / .idx.gz) StarDict tidak ditemukan".to_string(),
            ));
        };

        let mut entries = parse_idx(&idx_bytes, idx_offset_bits == 64)?;
        // Ensure sorted by stardict_strcmp even if a third-party dictionary was slightly unsorted
        if !entries.windows(2).all(|w| {
            stardict_strcmp(w[0].word.as_bytes(), w[1].word.as_bytes()) != Ordering::Greater
        }) {
            entries.sort_by(|a, b| stardict_strcmp(a.word.as_bytes(), b.word.as_bytes()));
        }

        // Optional .syn file
        let synonyms = if parent.join(format!("{stem}.syn")).is_file() {
            let syn_bytes = fs::read(parent.join(format!("{stem}.syn")))
                .map_err(|e| HareadError::IoError(e.to_string()))?;
            let mut syns = parse_syn(&syn_bytes, entries.len());
            syns.sort_by(|a, b| stardict_strcmp(a.synonym.as_bytes(), b.synonym.as_bytes()));
            syns
        } else {
            Vec::new()
        };

        // Locate .dict.dz or .dict
        let dz_path = parent.join(format!("{stem}.dict.dz"));
        let plain_path = parent.join(format!("{stem}.dict"));
        let source = if dz_path.is_file() {
            DictDataSource::DictZip(DictZipReader::open(&dz_path)?)
        } else if plain_path.is_file() {
            DictDataSource::Plain(
                File::open(&plain_path).map_err(|e| HareadError::IoError(e.to_string()))?,
            )
        } else {
            return Err(HareadError::ParseError(
                "Berkas data (.dict / .dict.dz) StarDict tidak ditemukan".to_string(),
            ));
        };

        let word_count = entries.len();
        Ok(Self {
            bookname,
            word_count,
            same_type_sequence,
            entries,
            synonyms,
            source: Mutex::new(source),
        })
    }

    /// Looks up exact/case-insensitive matches (including `.syn` synonyms) and returns `(headword, raw_html)` pairs.
    pub fn lookup(&self, query: &str) -> HareadResult<Vec<(String, String)>> {
        let needle = query.trim();
        if needle.is_empty() || self.entries.is_empty() {
            return Ok(Vec::new());
        }

        let mut matched_indices = Vec::new();

        // Binary search on ASCII case-insensitive equality
        let start = self.entries.partition_point(|e| {
            stardict_ascii_ci_cmp(e.word.as_bytes(), needle.as_bytes()) == Ordering::Less
        });
        for (i, entry) in self.entries.iter().enumerate().skip(start) {
            if stardict_ascii_ci_cmp(entry.word.as_bytes(), needle.as_bytes()) != Ordering::Equal {
                break;
            }
            matched_indices.push(i);
            if matched_indices.len() >= 8 {
                break;
            }
        }

        // Also check .syn synonyms
        if !self.synonyms.is_empty() && matched_indices.len() < 8 {
            let syn_start = self.synonyms.partition_point(|s| {
                stardict_ascii_ci_cmp(s.synonym.as_bytes(), needle.as_bytes()) == Ordering::Less
            });
            for s in &self.synonyms[syn_start..] {
                if stardict_ascii_ci_cmp(s.synonym.as_bytes(), needle.as_bytes()) != Ordering::Equal
                {
                    break;
                }
                if !matched_indices.contains(&s.orig_idx) {
                    matched_indices.push(s.orig_idx);
                    if matched_indices.len() >= 8 {
                        break;
                    }
                }
            }
        }

        if matched_indices.is_empty() {
            return Ok(Vec::new());
        }

        let mut src = self
            .source
            .lock()
            .map_err(|_| HareadError::StorageError("Dictionary mutex poisoned".to_string()))?;
        let mut results = Vec::with_capacity(matched_indices.len());
        for idx in matched_indices {
            let entry = &self.entries[idx];
            let raw = src.read_slice(entry.offset, entry.size as usize)?;
            let html = decode_stardict_record(&raw, &self.same_type_sequence);
            if !html.trim().is_empty() {
                results.push((entry.word.clone(), html));
            }
        }
        Ok(results)
    }

    /// Returns up to `limit` prefix suggestions starting with `prefix` (ASCII case-insensitive).
    #[must_use]
    pub fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        let p = prefix.trim();
        if p.is_empty() || limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let p_lower = p.to_ascii_lowercase();
        let start = self.entries.partition_point(|e| {
            stardict_ascii_ci_cmp(e.word.as_bytes(), p.as_bytes()) == Ordering::Less
        });
        let mut out = Vec::new();
        for e in &self.entries[start..] {
            if !e.word.to_ascii_lowercase().starts_with(&p_lower) {
                break;
            }
            if !out.contains(&e.word) {
                out.push(e.word.clone());
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

fn gunzip_tolerant(data: &[u8]) -> HareadResult<Vec<u8>> {
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    match decoder.read_to_end(&mut out) {
        Ok(_) => Ok(out),
        Err(_) if !out.is_empty() => Ok(out),
        Err(e) => Err(HareadError::ParseError(format!(
            "Gagal mendekompresi indeks .idx.gz: {e}"
        ))),
    }
}

fn parse_idx(bytes: &[u8], is_64bit: bool) -> HareadResult<Vec<IdxEntry>> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    let tail_len = if is_64bit { 12 } else { 8 };

    while pos < bytes.len() {
        let Some(rel_nul) = bytes[pos..].iter().position(|&b| b == 0) else {
            break;
        };
        let word = String::from_utf8_lossy(&bytes[pos..pos + rel_nul]).into_owned();
        pos += rel_nul + 1;
        if pos + tail_len > bytes.len() {
            break;
        }
        let (offset, size) = if is_64bit {
            let off = u64::from_be_bytes([
                bytes[pos],
                bytes[pos + 1],
                bytes[pos + 2],
                bytes[pos + 3],
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            let sz = u32::from_be_bytes([
                bytes[pos + 8],
                bytes[pos + 9],
                bytes[pos + 10],
                bytes[pos + 11],
            ]);
            (off, sz)
        } else {
            let off = u64::from(u32::from_be_bytes([
                bytes[pos],
                bytes[pos + 1],
                bytes[pos + 2],
                bytes[pos + 3],
            ]));
            let sz = u32::from_be_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            (off, sz)
        };
        pos += tail_len;
        if !word.is_empty() {
            entries.push(IdxEntry { word, offset, size });
        }
    }
    Ok(entries)
}

fn parse_syn(bytes: &[u8], entry_count: usize) -> Vec<SynEntry> {
    let mut syns = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(rel_nul) = bytes[pos..].iter().position(|&b| b == 0) else {
            break;
        };
        let synonym = String::from_utf8_lossy(&bytes[pos..pos + rel_nul]).into_owned();
        pos += rel_nul + 1;
        if pos + 4 > bytes.len() {
            break;
        }
        let idx = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        pos += 4;
        if !synonym.is_empty() && idx < entry_count {
            syns.push(SynEntry {
                synonym,
                orig_idx: idx,
            });
        }
    }
    syns
}

fn decode_stardict_record(raw: &[u8], same_type_sequence: &str) -> String {
    let mut parts = Vec::<String>::new();
    if !same_type_sequence.is_empty() {
        let types: Vec<char> = same_type_sequence.chars().collect();
        let mut pos = 0usize;
        for (idx, &ty) in types.iter().enumerate() {
            if pos >= raw.len() {
                break;
            }
            let is_last = idx + 1 == types.len();
            if ty.is_ascii_uppercase() {
                let slice = if is_last {
                    let s = &raw[pos..];
                    pos = raw.len();
                    s
                } else if pos + 4 <= raw.len() {
                    let len =
                        u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]])
                            as usize;
                    pos += 4;
                    let end = (pos + len).min(raw.len());
                    let s = &raw[pos..end];
                    pos = end;
                    s
                } else {
                    break;
                };
                if let Some(html) = render_stardict_field(ty, slice) {
                    parts.push(html);
                }
            } else {
                let slice = if is_last {
                    let s = &raw[pos..];
                    pos = raw.len();
                    s
                } else if let Some(rel) = raw[pos..].iter().position(|&b| b == 0) {
                    let s = &raw[pos..pos + rel];
                    pos += rel + 1;
                    s
                } else {
                    let s = &raw[pos..];
                    pos = raw.len();
                    s
                };
                if let Some(html) = render_stardict_field(ty, slice) {
                    parts.push(html);
                }
            }
        }
    } else {
        let mut pos = 0usize;
        while pos < raw.len() {
            let ty = raw[pos] as char;
            pos += 1;
            if pos > raw.len() {
                break;
            }
            if ty.is_ascii_uppercase() {
                if pos + 4 > raw.len() {
                    break;
                }
                let len = u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]])
                    as usize;
                pos += 4;
                let end = (pos + len).min(raw.len());
                let slice = &raw[pos..end];
                pos = end;
                if let Some(html) = render_stardict_field(ty, slice) {
                    parts.push(html);
                }
            } else {
                let slice = if let Some(rel) = raw[pos..].iter().position(|&b| b == 0) {
                    let s = &raw[pos..pos + rel];
                    pos += rel + 1;
                    s
                } else {
                    let s = &raw[pos..];
                    pos = raw.len();
                    s
                };
                if let Some(html) = render_stardict_field(ty, slice) {
                    parts.push(html);
                }
            }
        }
    }

    parts.join("\n")
}

fn render_stardict_field(ty: char, slice: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(slice)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    if text.is_empty() {
        return None;
    }
    match ty {
        'h' => Some(text),
        't' => Some(format!(
            "<div class=\"hr-dict-phonetic\">/{}/</div>",
            escape_html_text(&text)
        )),
        'x' => Some(render_xdxf(&text)),
        'k' => Some(render_powerword_xml(&text)),
        'm' | 'l' | 'g' | 'y' | 'w' => {
            let escaped = escape_html_text(&text).replace('\n', "<br/>");
            Some(format!("<p>{escaped}</p>"))
        }
        _ => None,
    }
}

fn render_xdxf(src: &str) -> String {
    // Convert common XDXF tags to clean semantic HTML before ammonia sanitization
    let mut s = src.to_string();
    for (from, to) in [
        ("<k>", "<strong class=\"hr-dict-hw\">"),
        ("</k>", "</strong><br/>"),
        ("<kref>", "<a href=\"#\" class=\"hr-dict-ref\">"),
        ("</kref>", "</a>"),
        ("<dtrn>", "<span>"),
        ("</dtrn>", "</span>"),
        ("<ex>", "<blockquote class=\"hr-dict-ex\">"),
        ("</ex>", "</blockquote>"),
        ("<tr", "<span class=\"hr-dict-phonetic\""),
        ("</tr>", "</span>"),
        ("<co>", "<em class=\"hr-dict-note\">"),
        ("</co>", "</em>"),
        ("<abr>", "<small>"),
        ("</abr>", "</small>"),
    ] {
        s = s.replace(from, to);
    }
    s.replace('\n', "<br/>")
}

fn render_powerword_xml(src: &str) -> String {
    // Strip CDATA wrappers and convert common PowerWord tags safely
    src.replace("<![CDATA[", "")
        .replace("]]>", "")
        .replace('\n', "<br/>")
}

fn escape_html_text(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
