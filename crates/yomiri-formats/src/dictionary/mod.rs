//! Pure-Rust local offline dictionary engine supporting MDict (`.mdx` + `.mdd`)
//! and StarDict (`.ifo` + `.idx`/`.idx.gz` + `.dict`/`.dict.dz` + `.syn`).

pub mod dictzip;
pub mod lzo1x;
pub mod mdict;
pub mod ripemd128;
pub mod stardict;

use std::{
    fs,
    path::{Path, PathBuf},
};

use yomiri_models::{DictionaryEntry, YomiriError, YomiriResult};

use crate::{
    AssetBytes, guess_mime_type,
    sanitize::{sanitize_and_scope_book_css, sanitize_dictionary_html, strip_html_to_plain_text},
};

use self::{mdict::MdictHandle, stardict::StarDictHandle};

/// Unified handle over either a pure-Rust MDict or StarDict dictionary bundle.
pub enum LocalDictionaryHandle {
    Mdict {
        handle: MdictHandle,
        dir: PathBuf,
        raw_css: Vec<String>,
    },
    StarDict {
        handle: StarDictHandle,
        dir: PathBuf,
        raw_css: Vec<String>,
    },
}

impl LocalDictionaryHandle {
    /// Opens an `.mdx` or `.ifo` dictionary along with any companion `.mdd`/`.css` files in `dir`.
    pub fn open(dir: &Path, entry_file: &str, format: &str) -> YomiriResult<Self> {
        let entry_path = dir.join(entry_file);
        if !entry_path.is_file() {
            return Err(YomiriError::NotFound(format!(
                "Berkas kamus tidak ditemukan: {entry_file}"
            )));
        }

        let mut raw_css = Vec::new();
        let mut mdd_paths = Vec::new();
        if let Ok(read_dir) = fs::read_dir(dir) {
            for ent in read_dir.flatten() {
                let p = ent.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if ext == "css" {
                    if let Ok(text) = fs::read_to_string(&p)
                        && !text.trim().is_empty()
                    {
                        raw_css.push(text);
                    }
                } else if ext == "mdd" {
                    mdd_paths.push(p);
                }
            }
        }
        mdd_paths.sort();

        match format {
            "mdx" => {
                let refs: Vec<&Path> = mdd_paths.iter().map(PathBuf::as_path).collect();
                let handle = MdictHandle::open(&entry_path, &refs)?;
                Ok(Self::Mdict {
                    handle,
                    dir: dir.to_path_buf(),
                    raw_css,
                })
            }
            "stardict" => {
                let handle = StarDictHandle::open(&entry_path)?;
                Ok(Self::StarDict {
                    handle,
                    dir: dir.to_path_buf(),
                    raw_css,
                })
            }
            other => Err(YomiriError::UnsupportedFormat(format!(
                "Format kamus tidak didukung: {other}"
            ))),
        }
    }

    #[must_use]
    pub fn title(&self) -> &str {
        match self {
            Self::Mdict { handle, .. } => &handle.title,
            Self::StarDict { handle, .. } => &handle.bookname,
        }
    }

    #[must_use]
    pub fn entry_count(&self) -> usize {
        match self {
            Self::Mdict { handle, .. } => handle.entry_count,
            Self::StarDict { handle, .. } => handle.word_count,
        }
    }

    /// Queries the dictionary with candidate normalization (trimmed, lowercase, stripped punctuation)
    /// and returns strictly sanitized HTML entries scoped to `.hr-dict-scope`.
    pub fn lookup_entries(
        &self,
        dict_id: &str,
        dict_name: &str,
        query: &str,
        protocol_origin: &str,
    ) -> YomiriResult<Vec<DictionaryEntry>> {
        let candidates = build_lookup_candidates(query);
        let mut raw_hits = Vec::new();
        for cand in &candidates {
            let hits = match self {
                Self::Mdict { handle, .. } => handle.lookup(cand)?,
                Self::StarDict { handle, .. } => handle.lookup(cand)?,
            };
            if !hits.is_empty() {
                raw_hits = hits;
                break;
            }
        }
        if raw_hits.is_empty() {
            return Ok(Vec::new());
        }

        let asset_prefix = format!(
            "{}/dict/{dict_id}/asset",
            protocol_origin.trim_end_matches('/')
        );
        let raw_css = match self {
            Self::Mdict { raw_css, .. } | Self::StarDict { raw_css, .. } => raw_css,
        };
        let scoped_css: Vec<String> = raw_css
            .iter()
            .map(|c| sanitize_and_scope_book_css(c, "", &asset_prefix, ".hr-dict-scope"))
            .filter(|c| !c.trim().is_empty())
            .collect();

        let mut entries = Vec::with_capacity(raw_hits.len());
        for (headword, raw_html) in raw_hits {
            let clean_html = sanitize_dictionary_html(&raw_html, &asset_prefix);
            let plain_text = strip_html_to_plain_text(&clean_html);
            if clean_html.trim().is_empty() && plain_text.is_empty() {
                continue;
            }
            entries.push(DictionaryEntry {
                dictionary_id: dict_id.to_string(),
                dictionary_name: dict_name.to_string(),
                headword,
                html: clean_html,
                plain_text,
                scoped_css: scoped_css.clone(),
            });
        }
        Ok(entries)
    }

    #[must_use]
    pub fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        match self {
            Self::Mdict { handle, .. } => handle.suggest(prefix, limit),
            Self::StarDict { handle, .. } => handle.suggest(prefix, limit),
        }
    }

    /// Loads an asset (image/audio/font) from `.mdd` or safely from the dictionary directory.
    pub fn load_asset(&self, asset_key: &str) -> YomiriResult<AssetBytes> {
        let cleaned = asset_key
            .trim()
            .trim_start_matches('/')
            .trim_start_matches('\\');
        if cleaned.is_empty() || cleaned.contains("..") {
            return Err(YomiriError::Unauthorized(
                "Path aset kamus tidak valid".to_string(),
            ));
        }

        if let Self::Mdict { handle, .. } = self
            && let Some(data) = handle.load_mdd_asset(cleaned)
        {
            return Ok(AssetBytes {
                mime_type: guess_mime_type(cleaned).to_string(),
                data,
            });
        }

        let dir = match self {
            Self::Mdict { dir, .. } | Self::StarDict { dir, .. } => dir,
        };
        let candidate = dir.join(cleaned.replace('\\', "/"));
        let canonical_dir =
            fs::canonicalize(dir).map_err(|e| YomiriError::IoError(e.to_string()))?;
        if let Ok(canonical_target) = fs::canonicalize(&candidate)
            && canonical_target.starts_with(&canonical_dir)
            && canonical_target.is_file()
        {
            let data =
                fs::read(&canonical_target).map_err(|e| YomiriError::IoError(e.to_string()))?;
            return Ok(AssetBytes {
                mime_type: guess_mime_type(cleaned).to_string(),
                data,
            });
        }

        Err(YomiriError::NotFound(format!(
            "Aset kamus tidak ditemukan: {cleaned}"
        )))
    }
}

/// Generates normalized lookup candidates (trimmed, lowercase, stripped edge punctuation, basic singular).
#[must_use]
pub fn build_lookup_candidates(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut cands = Vec::with_capacity(8);
    let mut push = |s: String| {
        let t = s.trim();
        if !t.is_empty() && !cands.iter().any(|x| x == t) {
            cands.push(t.to_string());
        }
    };

    push(trimmed.to_string());
    let lower = trimmed.to_lowercase();
    push(lower.clone());

    let stripped = trimmed
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
        .to_string();
    push(stripped.clone());
    let stripped_lower = stripped.to_lowercase();
    push(stripped_lower.clone());

    // Title-case candidate
    if let Some(first) = stripped_lower.chars().next() {
        let mut tc = first.to_uppercase().to_string();
        tc.push_str(&stripped_lower[first.len_utf8()..]);
        push(tc);
    }

    // Light English inflection fallback (only for ASCII words >= 4 chars)
    if stripped_lower.is_ascii() && stripped_lower.len() >= 4 {
        if let Some(stem) = stripped_lower.strip_suffix("ies") {
            push(format!("{stem}y"));
        } else if let Some(stem) = stripped_lower.strip_suffix("es") {
            push(stem.to_string());
        } else if let Some(stem) = stripped_lower.strip_suffix('s') {
            push(stem.to_string());
        }
        if let Some(stem) = stripped_lower.strip_suffix("ing")
            && stem.len() >= 3
        {
            push(stem.to_string());
            push(format!("{stem}e"));
        } else if let Some(stem) = stripped_lower.strip_suffix("ed")
            && stem.len() >= 3
        {
            push(stem.to_string());
            push(format!("{stem}e"));
        }
    }

    cands
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};
    use tempfile::tempdir;

    use super::{ripemd128::ripemd128, stardict::stardict_strcmp, *};

    #[test]
    fn stardict_strcmp_matches_glib_ascii_case_folding() {
        assert_eq!(
            stardict_strcmp(b"Apple", b"banana"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            stardict_strcmp(b"Apple", b"apple"),
            std::cmp::Ordering::Less
        );
        // UTF-8 non-ASCII bytes >= 0x80 are NOT case-folded
        assert_eq!(
            stardict_strcmp("Öl".as_bytes(), "ä".as_bytes()),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn opens_synthetic_stardict_with_synonyms_and_sanitizes_html() {
        let dir = tempdir().unwrap();
        let dict_data = b"<b>buku</b>: kumpulan lembaran kertas.<script>alert(1)</script>";
        let idx_word = b"buku\0";
        let mut idx = Vec::new();
        idx.extend_from_slice(idx_word);
        idx.extend_from_slice(&0u32.to_be_bytes());
        idx.extend_from_slice(&(dict_data.len() as u32).to_be_bytes());

        let mut syn = Vec::new();
        syn.extend_from_slice(b"kitab\0");
        syn.extend_from_slice(&0u32.to_be_bytes());

        let ifo = format!(
            "StarDict's dict ifo file\nversion=2.4.2\nwordcount=1\nsynwordcount=1\nidxfilesize={}\nbookname=Kamus Uji\nsametypesequence=h\n",
            idx.len()
        );
        fs::write(dir.path().join("uji.ifo"), ifo).unwrap();
        fs::write(dir.path().join("uji.idx"), idx).unwrap();
        fs::write(dir.path().join("uji.syn"), syn).unwrap();
        fs::write(dir.path().join("uji.dict"), dict_data).unwrap();

        let handle = LocalDictionaryHandle::open(dir.path(), "uji.ifo", "stardict").unwrap();
        assert_eq!(handle.title(), "Kamus Uji");
        assert_eq!(handle.entry_count(), 1);

        let hits = handle
            .lookup_entries("d1", "Kamus Uji", "kitab!", "http://yomiri.localhost")
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].headword, "buku");
        assert!(!hits[0].html.contains("<script"));
        assert!(hits[0].plain_text.contains("kumpulan lembaran kertas"));
    }

    #[test]
    fn opens_synthetic_mdx_v2_encrypted_key_block_and_resolves_link() {
        let dir = tempdir().unwrap();
        let mdx_path = dir.path().join("mini.mdx");

        // Header XML (UTF-16LE)
        let header_xml = r#"<Dictionary GeneratedByEngineVersion="2.0" Encoding="UTF-8" Encrypted="2" Title="Mini MDX" StripKey="Yes" />"#;
        let mut header_u16 = Vec::new();
        for u in header_xml.encode_utf16() {
            header_u16.extend_from_slice(&u.to_le_bytes());
        }
        header_u16.extend_from_slice(&0u16.to_le_bytes());

        // Records: "alpha" -> "<p>First letter</p>", "beta" -> "@@@LINK=alpha"
        let rec0 = b"<p>First letter</p>\0";
        let rec1 = b"@@@LINK=alpha\0";
        let mut rec_raw = Vec::new();
        rec_raw.extend_from_slice(rec0);
        rec_raw.extend_from_slice(rec1);

        let mut rec_z = ZlibEncoder::new(Vec::new(), Compression::default());
        rec_z.write_all(&rec_raw).unwrap();
        let rec_comp = rec_z.finish().unwrap();
        let mut rec_block = Vec::new();
        rec_block.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
        rec_block.extend_from_slice(&rec_comp);

        // Key block entries: (0, "alpha\0"), (rec0.len(), "beta\0")
        let mut kb_raw = Vec::new();
        kb_raw.extend_from_slice(&0u64.to_be_bytes());
        kb_raw.extend_from_slice(b"alpha\0");
        kb_raw.extend_from_slice(&(rec0.len() as u64).to_be_bytes());
        kb_raw.extend_from_slice(b"beta\0");

        let mut kb_z = ZlibEncoder::new(Vec::new(), Compression::default());
        kb_z.write_all(&kb_raw).unwrap();
        let kb_comp = kb_z.finish().unwrap();
        let mut key_block = Vec::new();
        key_block.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
        key_block.extend_from_slice(&kb_comp);

        // Key block info (1 block: first="alpha", last="beta")
        let mut kbi_raw = Vec::new();
        kbi_raw.extend_from_slice(&2u64.to_be_bytes()); // entries
        kbi_raw.extend_from_slice(&5u16.to_be_bytes());
        kbi_raw.extend_from_slice(b"alpha\0");
        kbi_raw.extend_from_slice(&4u16.to_be_bytes());
        kbi_raw.extend_from_slice(b"beta\0");
        kbi_raw.extend_from_slice(&(key_block.len() as u64).to_be_bytes());
        kbi_raw.extend_from_slice(&(kb_raw.len() as u64).to_be_bytes());

        let mut kbi_z = ZlibEncoder::new(Vec::new(), Compression::default());
        kbi_z.write_all(&kbi_raw).unwrap();
        let mut kbi_comp = kbi_z.finish().unwrap();

        // Encrypt kbi_comp using inverse of _fast_decrypt (encrypt & 2)
        let checksum = [0x11u8, 0x22, 0x33, 0x44];
        let mut seed = [0u8; 8];
        seed[0..4].copy_from_slice(&checksum);
        seed[4..8].copy_from_slice(&[0x95, 0x36, 0x00, 0x00]);
        let key = ripemd128(&seed);
        let mut prev: u8 = 0x36;
        for (i, b) in kbi_comp.iter_mut().enumerate() {
            let enc = (*b ^ prev ^ (i as u8) ^ key[i % 16]).rotate_right(4);
            *b = enc;
            prev = enc;
        }
        let mut kbi_block = Vec::new();
        kbi_block.extend_from_slice(&[2, 0, 0, 0]);
        kbi_block.extend_from_slice(&checksum);
        kbi_block.extend_from_slice(&kbi_comp);

        // Assemble full .mdx file
        let mut out = Vec::new();
        out.extend_from_slice(&(header_u16.len() as u32).to_be_bytes());
        out.extend_from_slice(&header_u16);
        out.extend_from_slice(&0u32.to_le_bytes());
        // Key block header (40 bytes + 4-byte adler32)
        out.extend_from_slice(&1u64.to_be_bytes());
        out.extend_from_slice(&2u64.to_be_bytes());
        out.extend_from_slice(&(kbi_raw.len() as u64).to_be_bytes());
        out.extend_from_slice(&(kbi_block.len() as u64).to_be_bytes());
        out.extend_from_slice(&(key_block.len() as u64).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&kbi_block);
        out.extend_from_slice(&key_block);
        // Record block header (32 bytes) + 1 record block info (16 bytes) + record block
        out.extend_from_slice(&1u64.to_be_bytes());
        out.extend_from_slice(&2u64.to_be_bytes());
        out.extend_from_slice(&16u64.to_be_bytes());
        out.extend_from_slice(&(rec_block.len() as u64).to_be_bytes());
        out.extend_from_slice(&(rec_block.len() as u64).to_be_bytes());
        out.extend_from_slice(&(rec_raw.len() as u64).to_be_bytes());
        out.extend_from_slice(&rec_block);

        fs::write(&mdx_path, out).unwrap();

        let handle = LocalDictionaryHandle::open(dir.path(), "mini.mdx", "mdx").unwrap();
        assert_eq!(handle.title(), "Mini MDX");
        assert_eq!(handle.entry_count(), 2);

        // Follow @@@LINK=alpha from "beta"
        let hits = handle
            .lookup_entries("m1", "Mini MDX", "BETA", "http://yomiri.localhost")
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].headword, "alpha");
        assert!(hits[0].plain_text.contains("First letter"));
    }
}
