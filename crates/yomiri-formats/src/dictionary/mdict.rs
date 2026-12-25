//! Pure-Rust MDict (`.mdx` + companion `.mdd`) lazy block reader.
//!
//! Features & binary-format safeguards:
//! - Supports MDict v1.2 (32-bit widths) & v2.0 (64-bit widths).
//! - Header checksum is `u32LE`, block checksums are `u32BE`.
//! - Transparently decrypts v2.0 `encrypt & 2` `key_block_info` using pure-Rust RIPEMD-128;
//!   cleanly rejects DRM-locked `encrypt & 1` dictionaries.
//! - Supports raw (`0`), LZO1X (`1`), and zlib (`2`) block compression with strict size caps.
//! - Parses ONLY `key_block_info` & `record_block_info` on open, keeping RAM tiny via bounded
//!   8-block LRU caches for decoded key blocks and record blocks.
//! - Chases `@@@LINK=` redirects with depth-6 cycle protection and substitutes `StyleSheet` tokens.
//! - `.mdd` companion files always decode keys as UTF-16LE and return raw binary asset bytes.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

use encoding_rs::Encoding;
use flate2::read::ZlibDecoder;
use yomiri_models::{YomiriError, YomiriResult};
use quick_xml::{Reader, events::Event};

use super::{lzo1x::decompress_lzo1x, ripemd128::ripemd128};

const MAX_HEADER_BYTES: usize = 1024 * 1024;
const MAX_BLOCK_DECOMP_BYTES: usize = 32 * 1024 * 1024;
const KEY_BLOCK_CACHE_CAP: usize = 8;
const REC_BLOCK_CACHE_CAP: usize = 8;

#[derive(Debug, Clone)]
struct KeyBlockMeta {
    first_key: String,
    last_key: String,
    comp_offset: u64,
    comp_size: u64,
    decomp_size: u64,
}

#[derive(Debug, Clone)]
struct RecordBlockMeta {
    comp_offset: u64,
    comp_size: u64,
    decomp_offset: u64,
    decomp_size: u64,
}

#[derive(Debug, Clone)]
struct DecodedKeyEntry {
    key: String,
    record_offset: u64,
    record_end: Option<u64>,
}

struct MdictRuntime {
    file: File,
    key_cache: VecDeque<(usize, Vec<DecodedKeyEntry>)>,
    rec_cache: VecDeque<(usize, Vec<u8>)>,
}

/// Pure-Rust lazy reader for a single `.mdx` or `.mdd` file.
pub struct MdictFile {
    pub title: String,
    pub num_entries: u64,
    is_v2: bool,
    is_mdd: bool,
    encoding: &'static Encoding,
    is_utf16: bool,
    strip_key: bool,
    stylesheet: HashMap<String, (String, String)>,
    key_blocks: Vec<KeyBlockMeta>,
    record_blocks: Vec<RecordBlockMeta>,
    total_record_decomp: u64,
    key_blocks_monotonic: bool,
    runtime: Mutex<MdictRuntime>,
}

/// Complete MDict bundle: primary `.mdx` plus optional companion `.mdd` asset archives.
pub struct MdictHandle {
    pub title: String,
    pub entry_count: usize,
    mdx: MdictFile,
    mdds: Vec<MdictFile>,
}

impl MdictHandle {
    pub fn open(mdx_path: &Path, mdd_paths: &[&Path]) -> YomiriResult<Self> {
        let mdx = MdictFile::open(mdx_path, false)?;
        let mut mdds = Vec::new();
        for p in mdd_paths {
            if let Ok(m) = MdictFile::open(p, true) {
                mdds.push(m);
            }
        }
        let title = mdx.title.clone();
        let entry_count = usize::try_from(mdx.num_entries).unwrap_or(usize::MAX);
        Ok(Self {
            title,
            entry_count,
            mdx,
            mdds,
        })
    }

    /// Looks up a headword, resolving `@@@LINK=` redirect chains up to depth 6.
    pub fn lookup(&self, query: &str) -> YomiriResult<Vec<(String, String)>> {
        let mut visited = HashSet::new();
        self.lookup_inner(query, 0, &mut visited)
    }

    fn lookup_inner(
        &self,
        query: &str,
        depth: usize,
        visited: &mut HashSet<String>,
    ) -> YomiriResult<Vec<(String, String)>> {
        if depth > 6 {
            return Ok(Vec::new());
        }
        let norm = normalize_key(query, self.mdx.strip_key);
        if norm.is_empty() || !visited.insert(norm) {
            return Ok(Vec::new());
        }

        let raw_hits = self.mdx.lookup_raw(query)?;
        let mut out = Vec::new();
        for (hw, bytes) in raw_hits {
            let text = decode_mdict_text(&bytes, self.mdx.encoding, self.mdx.is_utf16);
            let trimmed = text.trim_matches(|c: char| c.is_control() || c.is_whitespace());
            if let Some(target) = strip_prefix_ignore_ascii_case(trimmed, "@@@LINK=") {
                let target_clean = target.trim();
                if !target_clean.is_empty() {
                    let linked = self.lookup_inner(target_clean, depth + 1, visited)?;
                    out.extend(linked);
                    continue;
                }
            }
            let styled = if self.mdx.stylesheet.is_empty() {
                text
            } else {
                apply_stylesheet(&text, &self.mdx.stylesheet)
            };
            if !styled.trim().is_empty() {
                out.push((hw, styled));
            }
        }
        Ok(out)
    }

    #[must_use]
    pub fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        self.mdx.suggest(prefix, limit)
    }

    /// Loads a binary asset (image, audio, font, CSS) from any attached `.mdd` companion archive.
    pub fn load_mdd_asset(&self, raw_key: &str) -> Option<Vec<u8>> {
        if self.mdds.is_empty() {
            return None;
        }
        let cleaned = raw_key
            .trim()
            .trim_start_matches("sound://")
            .trim_start_matches("entry://")
            .trim_start_matches("file://")
            .trim_start_matches("res://")
            .trim_start_matches('/')
            .trim_start_matches('\\');
        if cleaned.is_empty() {
            return None;
        }
        let back = cleaned.replace('/', "\\");
        let fwd = cleaned.replace('\\', "/");
        let candidates = [
            format!("\\{back}"),
            back.clone(),
            format!("/{fwd}"),
            fwd.clone(),
            format!("\\{}", back.to_ascii_lowercase()),
            back.to_ascii_lowercase(),
        ];

        for mdd in &self.mdds {
            for cand in &candidates {
                if let Ok(hits) = mdd.lookup_raw(cand)
                    && let Some((_, bytes)) = hits.into_iter().next()
                    && !bytes.is_empty()
                {
                    return Some(bytes);
                }
            }
        }
        None
    }
}

impl MdictFile {
    pub fn open(path: &Path, is_mdd: bool) -> YomiriResult<Self> {
        let mut file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;

        // 1. Header XML (u32BE length + UTF-16LE XML + u32LE Adler32)
        let header_len = read_u32_be(&mut file)? as usize;
        if header_len == 0 || header_len > MAX_HEADER_BYTES {
            return Err(YomiriError::ParseError(
                "Header berkas MDict tidak valid atau terlalu besar".to_string(),
            ));
        }
        let mut header_bytes = vec![0u8; header_len];
        file.read_exact(&mut header_bytes)
            .map_err(|e| YomiriError::ParseError(format!("Header MDict terpotong: {e}")))?;
        let _header_adler_le = read_u32_le(&mut file)?;

        let header_xml = decode_utf16le(&header_bytes);
        let attrs = parse_header_attrs(&header_xml);

        let engine_ver: f32 = attrs
            .get("generatedbyengineversion")
            .and_then(|s| s.parse().ok())
            .unwrap_or(2.0);
        let is_v2 = engine_ver >= 2.0;

        let encrypt = parse_encrypt_flag(attrs.get("encrypted").map(String::as_str).unwrap_or(""));
        if (encrypt & 1) != 0 {
            return Err(YomiriError::EncryptedBook(
                "Kamus MDict ini dilindungi enkripsi berlisensi".to_string(),
            ));
        }

        let (encoding, is_utf16) = if is_mdd {
            (encoding_rs::UTF_16LE, true)
        } else {
            resolve_encoding(attrs.get("encoding").map(String::as_str).unwrap_or("UTF-8"))
        };
        let unit_bytes = if is_utf16 { 2usize } else { 1usize };

        let strip_key = !attrs
            .get("stripkey")
            .is_some_and(|s| s.eq_ignore_ascii_case("no"));
        let title = attrs
            .get("title")
            .filter(|s| !s.trim().is_empty() && !s.contains("Title (No HTML code allowed)"))
            .cloned()
            .unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Kamus MDict")
                    .to_string()
            });
        let stylesheet = attrs
            .get("stylesheet")
            .map(|s| parse_stylesheet(s))
            .unwrap_or_default();

        // 2. Key Block Header
        let (num_blocks, num_entries, _kb_info_decomp_size, kb_info_size, key_block_size) = if is_v2
        {
            let mut hdr = [0u8; 40];
            file.read_exact(&mut hdr).map_err(|e| {
                YomiriError::ParseError(format!("Header key-block MDict v2 terpotong: {e}"))
            })?;
            let _adler_be = read_u32_be(&mut file)?;
            (
                be_u64(&hdr[0..8]),
                be_u64(&hdr[8..16]),
                be_u64(&hdr[16..24]),
                be_u64(&hdr[24..32]),
                be_u64(&hdr[32..40]),
            )
        } else {
            let mut hdr = [0u8; 16];
            file.read_exact(&mut hdr).map_err(|e| {
                YomiriError::ParseError(format!("Header key-block MDict v1.2 terpotong: {e}"))
            })?;
            (
                u64::from(be_u32(&hdr[0..4])),
                u64::from(be_u32(&hdr[4..8])),
                0u64,
                u64::from(be_u32(&hdr[8..12])),
                u64::from(be_u32(&hdr[12..16])),
            )
        };

        if kb_info_size > MAX_BLOCK_DECOMP_BYTES as u64 {
            return Err(YomiriError::ParseError(
                "Ukuran key-block-info MDict melebihi batas aman".to_string(),
            ));
        }

        // 3. Key Block Info
        let mut kb_info_raw = vec![0u8; kb_info_size as usize];
        file.read_exact(&mut kb_info_raw)
            .map_err(|e| YomiriError::ParseError(format!("Key-block-info MDict terpotong: {e}")))?;

        let kb_info_bytes = if is_v2 {
            if kb_info_raw.len() < 8 {
                return Err(YomiriError::ParseError(
                    "Key-block-info MDict v2 terlalu pendek".to_string(),
                ));
            }
            if (encrypt & 2) != 0 {
                decrypt_key_block_info_v2(&mut kb_info_raw);
            }
            decompress_mdict_block(&kb_info_raw, _kb_info_decomp_size as usize)?
        } else {
            kb_info_raw
        };

        let key_blocks_start = file
            .stream_position()
            .map_err(|e| YomiriError::IoError(e.to_string()))?;

        let key_blocks = parse_key_block_info(
            &kb_info_bytes,
            num_blocks as usize,
            is_v2,
            encoding,
            is_utf16,
            unit_bytes,
            key_blocks_start,
        )?;

        // Check monotonicity of block `last_key`s so binary search can be trusted
        let key_blocks_monotonic = key_blocks.windows(2).all(|w| {
            normalize_key(&w[0].last_key, strip_key) <= normalize_key(&w[1].last_key, strip_key)
        });

        // 4. Seek past key blocks to Record Block Header
        file.seek(SeekFrom::Start(
            key_blocks_start.saturating_add(key_block_size),
        ))
        .map_err(|e| YomiriError::IoError(e.to_string()))?;

        let (num_rec_blocks, _rec_num_entries, rec_info_size, _rec_block_size) = if is_v2 {
            let mut hdr = [0u8; 32];
            file.read_exact(&mut hdr).map_err(|e| {
                YomiriError::ParseError(format!("Header record-block MDict v2 terpotong: {e}"))
            })?;
            (
                be_u64(&hdr[0..8]),
                be_u64(&hdr[8..16]),
                be_u64(&hdr[16..24]),
                be_u64(&hdr[24..32]),
            )
        } else {
            let mut hdr = [0u8; 16];
            file.read_exact(&mut hdr).map_err(|e| {
                YomiriError::ParseError(format!("Header record-block MDict v1.2 terpotong: {e}"))
            })?;
            (
                u64::from(be_u32(&hdr[0..4])),
                u64::from(be_u32(&hdr[4..8])),
                u64::from(be_u32(&hdr[8..12])),
                u64::from(be_u32(&hdr[12..16])),
            )
        };

        if rec_info_size > MAX_BLOCK_DECOMP_BYTES as u64 {
            return Err(YomiriError::ParseError(
                "Ukuran record-block-info MDict melebihi batas aman".to_string(),
            ));
        }

        let mut rec_info_raw = vec![0u8; rec_info_size as usize];
        file.read_exact(&mut rec_info_raw).map_err(|e| {
            YomiriError::ParseError(format!("Record-block-info MDict terpotong: {e}"))
        })?;

        let rec_data_start = file
            .stream_position()
            .map_err(|e| YomiriError::IoError(e.to_string()))?;

        let (record_blocks, total_record_decomp) = parse_record_block_info(
            &rec_info_raw,
            num_rec_blocks as usize,
            is_v2,
            rec_data_start,
        )?;

        Ok(Self {
            title,
            num_entries,
            is_v2,
            is_mdd,
            encoding,
            is_utf16,
            strip_key,
            stylesheet,
            key_blocks,
            record_blocks,
            total_record_decomp,
            key_blocks_monotonic,
            runtime: Mutex::new(MdictRuntime {
                file,
                key_cache: VecDeque::with_capacity(KEY_BLOCK_CACHE_CAP),
                rec_cache: VecDeque::with_capacity(REC_BLOCK_CACHE_CAP),
            }),
        })
    }

    fn lookup_raw(&self, query: &str) -> YomiriResult<Vec<(String, Vec<u8>)>> {
        if self.key_blocks.is_empty() || self.record_blocks.is_empty() {
            return Ok(Vec::new());
        }
        let target_norm = normalize_key(query, self.strip_key);
        if target_norm.is_empty() {
            return Ok(Vec::new());
        }

        let candidate_blocks: Vec<usize> = if self.key_blocks_monotonic {
            let idx = self
                .key_blocks
                .partition_point(|b| normalize_key(&b.last_key, self.strip_key) < target_norm);
            let mut blocks = Vec::new();
            if idx < self.key_blocks.len() {
                blocks.push(idx);
                if idx + 1 < self.key_blocks.len()
                    && normalize_key(&self.key_blocks[idx + 1].first_key, self.strip_key)
                        <= target_norm
                {
                    blocks.push(idx + 1);
                }
            }
            if idx > 0
                && normalize_key(&self.key_blocks[idx - 1].last_key, self.strip_key) >= target_norm
            {
                blocks.push(idx - 1);
            }
            blocks
        } else {
            // Bounded scan for rare non-monotonic dictionaries
            (0..self.key_blocks.len().min(512)).collect()
        };

        let mut rt = self
            .runtime
            .lock()
            .map_err(|_| YomiriError::StorageError("MDict mutex poisoned".to_string()))?;

        let mut matches = Vec::new();
        for b_idx in candidate_blocks {
            let entries = self.load_key_block(&mut rt, b_idx)?;
            for (i, entry) in entries.iter().enumerate() {
                let norm = normalize_key(&entry.key, self.strip_key);
                if norm == target_norm {
                    let rec_end = if let Some(end) = entry.record_end {
                        end
                    } else if i + 1 < entries.len() {
                        entries[i + 1].record_offset
                    } else if b_idx + 1 < self.key_blocks.len() {
                        let next_entries = self.load_key_block(&mut rt, b_idx + 1)?;
                        next_entries
                            .first()
                            .map(|e| e.record_offset)
                            .unwrap_or(self.total_record_decomp)
                    } else {
                        self.total_record_decomp
                    };

                    let bytes = self.read_record_bytes(&mut rt, entry.record_offset, rec_end)?;
                    matches.push((entry.key.clone(), bytes));
                    if matches.len() >= 8 {
                        return Ok(matches);
                    }
                }
            }
            if !matches.is_empty() && self.key_blocks_monotonic {
                break;
            }
        }
        Ok(matches)
    }

    fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        if self.key_blocks.is_empty() || limit == 0 || self.is_mdd {
            return Vec::new();
        }
        let target_norm = normalize_key(prefix, self.strip_key);
        if target_norm.is_empty() {
            return Vec::new();
        }
        let start_block = if self.key_blocks_monotonic {
            self.key_blocks
                .partition_point(|b| normalize_key(&b.last_key, self.strip_key) < target_norm)
        } else {
            0
        };
        let Ok(mut rt) = self.runtime.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for b_idx in start_block..(start_block + 3).min(self.key_blocks.len()) {
            let Ok(entries) = self.load_key_block(&mut rt, b_idx) else {
                break;
            };
            for e in entries {
                if normalize_key(&e.key, self.strip_key).starts_with(&target_norm)
                    && !out.contains(&e.key)
                {
                    out.push(e.key);
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    fn load_key_block(
        &self,
        rt: &mut MdictRuntime,
        block_idx: usize,
    ) -> YomiriResult<Vec<DecodedKeyEntry>> {
        if let Some(pos) = rt.key_cache.iter().position(|(i, _)| *i == block_idx)
            && let Some(item) = rt.key_cache.remove(pos)
        {
            let cloned = item.1.clone();
            rt.key_cache.push_back(item);
            return Ok(cloned);
        }

        let meta = &self.key_blocks[block_idx];
        rt.file
            .seek(SeekFrom::Start(meta.comp_offset))
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut comp = vec![0u8; meta.comp_size as usize];
        rt.file
            .read_exact(&mut comp)
            .map_err(|e| YomiriError::ParseError(format!("Key block MDict terpotong: {e}")))?;

        let raw = decompress_mdict_block(&comp, meta.decomp_size as usize)?;
        let entries = decode_key_block_entries(&raw, self.is_v2, self.encoding, self.is_utf16);

        if rt.key_cache.len() >= KEY_BLOCK_CACHE_CAP {
            rt.key_cache.pop_front();
        }
        rt.key_cache.push_back((block_idx, entries.clone()));
        Ok(entries)
    }

    fn read_record_bytes(
        &self,
        rt: &mut MdictRuntime,
        start_offset: u64,
        end_offset: u64,
    ) -> YomiriResult<Vec<u8>> {
        if end_offset <= start_offset || self.record_blocks.is_empty() {
            return Ok(Vec::new());
        }
        let rec_idx = self
            .record_blocks
            .partition_point(|r| r.decomp_offset + r.decomp_size <= start_offset);
        if rec_idx >= self.record_blocks.len() {
            return Ok(Vec::new());
        }
        let meta = &self.record_blocks[rec_idx];
        let block = self.load_record_block(rt, rec_idx)?;
        let local_start =
            usize::try_from(start_offset.saturating_sub(meta.decomp_offset)).unwrap_or(block.len());
        let local_end = usize::try_from(end_offset.saturating_sub(meta.decomp_offset))
            .unwrap_or(block.len())
            .min(block.len());
        if local_start >= local_end {
            return Ok(Vec::new());
        }
        Ok(block[local_start..local_end].to_vec())
    }

    fn load_record_block(&self, rt: &mut MdictRuntime, rec_idx: usize) -> YomiriResult<Vec<u8>> {
        if let Some(pos) = rt.rec_cache.iter().position(|(i, _)| *i == rec_idx)
            && let Some(item) = rt.rec_cache.remove(pos)
        {
            let cloned = item.1.clone();
            rt.rec_cache.push_back(item);
            return Ok(cloned);
        }

        let meta = &self.record_blocks[rec_idx];
        rt.file
            .seek(SeekFrom::Start(meta.comp_offset))
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut comp = vec![0u8; meta.comp_size as usize];
        rt.file
            .read_exact(&mut comp)
            .map_err(|e| YomiriError::ParseError(format!("Record block MDict terpotong: {e}")))?;

        let raw = decompress_mdict_block(&comp, meta.decomp_size as usize)?;
        if rt.rec_cache.len() >= REC_BLOCK_CACHE_CAP {
            rt.rec_cache.pop_front();
        }
        rt.rec_cache.push_back((rec_idx, raw.clone()));
        Ok(raw)
    }
}

fn decrypt_key_block_info_v2(raw: &mut [u8]) {
    if raw.len() <= 8 {
        return;
    }
    let mut seed = [0u8; 8];
    seed[0..4].copy_from_slice(&raw[4..8]);
    seed[4..8].copy_from_slice(&[0x95, 0x36, 0x00, 0x00]);
    let key = ripemd128(&seed);

    let mut prev: u8 = 0x36;
    for (i, byte) in raw[8..].iter_mut().enumerate() {
        let orig = *byte;
        let dec = orig.rotate_left(4) ^ prev ^ (i as u8) ^ key[i % 16];
        *byte = dec;
        prev = orig;
    }
}

fn decompress_mdict_block(block: &[u8], expected_len: usize) -> YomiriResult<Vec<u8>> {
    if block.len() < 8 {
        return Err(YomiriError::ParseError(
            "Header blok MDict terlalu pendek".to_string(),
        ));
    }
    let comp_type = block[0];
    let payload = &block[8..];
    match comp_type {
        0 => Ok(payload.to_vec()),
        1 => decompress_lzo1x(payload, expected_len, MAX_BLOCK_DECOMP_BYTES),
        2 => {
            let mut decoder = ZlibDecoder::new(payload);
            let mut out = Vec::with_capacity(expected_len.min(256 * 1024));
            let mut limited = decoder.by_ref().take((MAX_BLOCK_DECOMP_BYTES + 1) as u64);
            limited.read_to_end(&mut out).map_err(|e| {
                YomiriError::ParseError(format!("Dekompresi zlib MDict gagal: {e}"))
            })?;
            if out.len() > MAX_BLOCK_DECOMP_BYTES {
                return Err(YomiriError::ParseError(
                    "Blok MDict melebihi batas ukuran dekompresi".to_string(),
                ));
            }
            Ok(out)
        }
        other => Err(YomiriError::ParseError(format!(
            "Tipe kompresi MDict tidak didukung: {other}"
        ))),
    }
}

fn parse_key_block_info(
    data: &[u8],
    num_blocks: usize,
    is_v2: bool,
    encoding: &'static Encoding,
    is_utf16: bool,
    unit_bytes: usize,
    key_blocks_start: u64,
) -> YomiriResult<Vec<KeyBlockMeta>> {
    let mut blocks = Vec::with_capacity(num_blocks.min(16_384));
    let mut pos = 0usize;
    let mut comp_cursor = key_blocks_start;

    for _ in 0..num_blocks {
        if pos >= data.len() {
            break;
        }
        // Skip block_num_entries
        pos += if is_v2 { 8 } else { 4 };
        if pos >= data.len() {
            break;
        }
        let first_len_units = if is_v2 {
            if pos + 2 > data.len() {
                break;
            }
            let n = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            n + 1 // v2 includes null terminator
        } else {
            let n = usize::from(data[pos]);
            pos += 1;
            n
        };
        let first_bytes = first_len_units * unit_bytes;
        if pos + first_bytes > data.len() {
            break;
        }
        let first_key = decode_mdict_text(&data[pos..pos + first_bytes], encoding, is_utf16);
        pos += first_bytes;

        if pos >= data.len() {
            break;
        }
        let last_len_units = if is_v2 {
            if pos + 2 > data.len() {
                break;
            }
            let n = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            n + 1
        } else {
            let n = usize::from(data[pos]);
            pos += 1;
            n
        };
        let last_bytes = last_len_units * unit_bytes;
        if pos + last_bytes > data.len() {
            break;
        }
        let last_key = decode_mdict_text(&data[pos..pos + last_bytes], encoding, is_utf16);
        pos += last_bytes;

        let (comp_size, decomp_size) = if is_v2 {
            if pos + 16 > data.len() {
                break;
            }
            let c = be_u64(&data[pos..pos + 8]);
            let d = be_u64(&data[pos + 8..pos + 16]);
            pos += 16;
            (c, d)
        } else {
            if pos + 8 > data.len() {
                break;
            }
            let c = u64::from(be_u32(&data[pos..pos + 4]));
            let d = u64::from(be_u32(&data[pos + 4..pos + 8]));
            pos += 8;
            (c, d)
        };

        blocks.push(KeyBlockMeta {
            first_key,
            last_key,
            comp_offset: comp_cursor,
            comp_size,
            decomp_size,
        });
        comp_cursor = comp_cursor.saturating_add(comp_size);
    }

    Ok(blocks)
}

fn parse_record_block_info(
    data: &[u8],
    num_blocks: usize,
    is_v2: bool,
    rec_data_start: u64,
) -> YomiriResult<(Vec<RecordBlockMeta>, u64)> {
    let mut blocks = Vec::with_capacity(num_blocks.min(16_384));
    let mut pos = 0usize;
    let mut comp_cursor = rec_data_start;
    let mut decomp_cursor = 0u64;

    for _ in 0..num_blocks {
        let (comp_size, decomp_size) = if is_v2 {
            if pos + 16 > data.len() {
                break;
            }
            let c = be_u64(&data[pos..pos + 8]);
            let d = be_u64(&data[pos + 8..pos + 16]);
            pos += 16;
            (c, d)
        } else {
            if pos + 8 > data.len() {
                break;
            }
            let c = u64::from(be_u32(&data[pos..pos + 4]));
            let d = u64::from(be_u32(&data[pos + 4..pos + 8]));
            pos += 8;
            (c, d)
        };
        blocks.push(RecordBlockMeta {
            comp_offset: comp_cursor,
            comp_size,
            decomp_offset: decomp_cursor,
            decomp_size,
        });
        comp_cursor = comp_cursor.saturating_add(comp_size);
        decomp_cursor = decomp_cursor.saturating_add(decomp_size);
    }

    Ok((blocks, decomp_cursor))
}

fn decode_key_block_entries(
    raw: &[u8],
    is_v2: bool,
    encoding: &'static Encoding,
    is_utf16: bool,
) -> Vec<DecodedKeyEntry> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let width = if is_v2 { 8usize } else { 4usize };

    while pos + width < raw.len() {
        let rec_off = if is_v2 {
            be_u64(&raw[pos..pos + 8])
        } else {
            u64::from(be_u32(&raw[pos..pos + 4]))
        };
        pos += width;

        let text_start = pos;
        let text_end = if is_utf16 {
            // Scan strictly on 2-byte aligned boundaries for UTF-16LE \0\0
            let mut scan = pos;
            while scan + 1 < raw.len() {
                if raw[scan] == 0 && raw[scan + 1] == 0 {
                    break;
                }
                scan += 2;
            }
            let end = scan.min(raw.len());
            pos = (end + 2).min(raw.len());
            end
        } else {
            let end = raw[pos..]
                .iter()
                .position(|&b| b == 0)
                .map(|r| pos + r)
                .unwrap_or(raw.len());
            pos = (end + 1).min(raw.len());
            end
        };

        let key = decode_mdict_text(&raw[text_start..text_end], encoding, is_utf16);
        if let Some(prev) = out.last_mut() {
            let prev_entry: &mut DecodedKeyEntry = prev;
            prev_entry.record_end = Some(rec_off);
        }
        out.push(DecodedKeyEntry {
            key,
            record_offset: rec_off,
            record_end: None,
        });
    }
    out
}

fn parse_header_attrs(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    while let Ok(ev) = reader.read_event_into(&mut buf) {
        match ev {
            Event::Start(e) | Event::Empty(e) => {
                for attr in e.attributes().flatten() {
                    let k = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
                    let v = attr
                        .unescape_value()
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&attr.value).into_owned());
                    map.insert(k, v);
                }
                break;
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    map
}

fn parse_encrypt_flag(raw: &str) -> u8 {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("no") {
        0
    } else if trimmed.eq_ignore_ascii_case("yes") {
        1
    } else {
        trimmed.parse::<u8>().unwrap_or(0)
    }
}

fn resolve_encoding(raw: &str) -> (&'static Encoding, bool) {
    let upper = raw.trim().to_ascii_uppercase();
    if upper.contains("UTF-16") || upper == "UTF16" {
        (encoding_rs::UTF_16LE, true)
    } else if upper == "GBK" || upper == "GB2312" || upper == "GB18030" {
        (encoding_rs::GB18030, false)
    } else if upper == "BIG5" {
        (encoding_rs::BIG5, false)
    } else if upper.contains("1252") || upper.contains("LATIN") {
        (encoding_rs::WINDOWS_1252, false)
    } else {
        (encoding_rs::UTF_8, false)
    }
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        units.push(u16::from_le_bytes(*pair));
    }
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string()
}

fn decode_mdict_text(bytes: &[u8], encoding: &'static Encoding, is_utf16: bool) -> String {
    if is_utf16 {
        decode_utf16le(bytes)
    } else {
        let (cow, _, _) = encoding.decode(bytes);
        cow.trim_end_matches('\0').to_string()
    }
}

fn normalize_key(input: &str, strip_key: bool) -> String {
    let trimmed = input.trim();
    if !strip_key {
        return trimmed.to_lowercase();
    }
    trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
        .flat_map(char::to_lowercase)
        .collect()
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn parse_stylesheet(raw: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    let lines: Vec<&str> = raw.lines().collect();
    let mut i = 0usize;
    while i + 2 < lines.len() {
        let key = lines[i].trim();
        let begin = lines[i + 1].to_string();
        let end = lines[i + 2].to_string();
        if !key.is_empty() {
            map.insert(key.to_string(), (begin, end));
        }
        i += 3;
    }
    map
}

fn apply_stylesheet(text: &str, sheet: &HashMap<String, (String, String)>) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut current_end = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(close) = after.find('`') {
            let token = &after[..close];
            if let Some((begin, end)) = sheet.get(token) {
                out.push_str(&current_end);
                out.push_str(begin);
                current_end = end.clone();
                rest = &after[close + 1..];
                continue;
            }
        }
        out.push('`');
        rest = after;
    }
    out.push_str(rest);
    out.push_str(&current_end);
    out
}

fn read_u32_be(file: &mut File) -> YomiriResult<u32> {
    let mut b = [0u8; 4];
    file.read_exact(&mut b)
        .map_err(|e| YomiriError::ParseError(format!("Gagal membaca u32BE MDict: {e}")))?;
    Ok(u32::from_be_bytes(b))
}

fn read_u32_le(file: &mut File) -> YomiriResult<u32> {
    let mut b = [0u8; 4];
    file.read_exact(&mut b)
        .map_err(|e| YomiriError::ParseError(format!("Gagal membaca u32LE MDict: {e}")))?;
    Ok(u32::from_le_bytes(b))
}

#[inline]
fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

#[inline]
fn be_u64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}
