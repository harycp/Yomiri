//! Native pure-Rust Comic Archive (`CBZ` ZIP, `CBR` RAR 1.5–5 via `rar-reader`,
//! `CBT` TAR, & `CB7` 7-Zip) Fixed-Layout document engine with magic-byte sniffing,
//! `ComicInfo.xml` metadata extraction, O(1) TAR indexing, and solid-archive caching.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Mutex,
};

use yomiri_models::{
    BookFormat, BookMetadata, LayoutMode, SectionInfo, TocNode, YomiriError, YomiriResult,
};
use yomiri_xml::{Reader, events::Event};
use zip::ZipArchive;

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    media_util::{natural_cmp, sniff_image_dimensions, sniff_image_mime},
    sanitize::{decode_text_auto, guess_mime_type},
};

const MAX_SOLID_CACHE_BYTES: usize = 96 * 1024 * 1024;

struct RarBacking {
    archive: rar_reader::Archive<BufReader<File>>,
    entry_indices: HashMap<String, usize>,
    cache: HashMap<String, Vec<u8>>,
    cached_bytes: usize,
}

struct SevenZBacking {
    path: PathBuf,
    cache: HashMap<String, Vec<u8>>,
    cached_bytes: usize,
}

struct TarBacking {
    path: PathBuf,
    /// Map of archive entry name -> `(raw_data_offset, byte_size)` for O(1) page reads.
    index: HashMap<String, (u64, u64)>,
}

enum ComicBacking {
    Zip(Mutex<ZipArchive<File>>),
    Rar(Box<Mutex<RarBacking>>),
    Tar(TarBacking),
    SevenZ(Mutex<SevenZBacking>),
}

#[derive(Debug, Clone)]
struct ComicEntryMeta {
    name: String,
    byte_size: u64,
}

pub struct ComicDocument {
    format: BookFormat,
    backing: ComicBacking,
    page_entries: Vec<ComicEntryMeta>,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
}

/// Sniffs real archive container magic bytes to handle renamed `.cbr`/`.cbz`/`.cb7`/`.cbt` files.
fn sniff_comic_container(path: &Path, declared: BookFormat) -> YomiriResult<BookFormat> {
    let mut header = [0u8; 265];
    let n = File::open(path)
        .and_then(|mut f| f.read(&mut header))
        .map_err(|e| YomiriError::IoError(e.to_string()))?;
    let bytes = &header[..n];

    if bytes.starts_with(b"Rar!\x1a\x07") {
        return Ok(BookFormat::Cbr);
    }
    if bytes.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Ok(BookFormat::Cb7);
    }
    if bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08")
    {
        return Ok(BookFormat::Cbz);
    }
    if bytes.len() >= 262 && &bytes[257..262] == b"ustar" {
        return Ok(BookFormat::Cbt);
    }
    Ok(declared)
}

impl ComicDocument {
    /// Opens any comic archive (`CBZ`, `CBR`, `CBT`, `CB7`), automatically matching real container magic bytes.
    pub fn open_auto(path: &Path, declared: BookFormat) -> YomiriResult<Self> {
        let actual = sniff_comic_container(path, declared)?;
        let mut doc = match actual {
            BookFormat::Cbz => Self::open_cbz_raw(path)?,
            BookFormat::Cbr => Self::open_cbr_raw(path)?,
            BookFormat::Cbt => Self::open_cbt_raw(path)?,
            BookFormat::Cb7 => Self::open_cb7_raw(path)?,
            _ => Self::open_cbz_raw(path)?,
        };
        doc.format = declared;
        Ok(doc)
    }

    pub fn open_cbz(path: &Path) -> YomiriResult<Self> {
        Self::open_auto(path, BookFormat::Cbz)
    }

    pub fn open_cbr(path: &Path) -> YomiriResult<Self> {
        Self::open_auto(path, BookFormat::Cbr)
    }

    pub fn open_cbt(path: &Path) -> YomiriResult<Self> {
        Self::open_auto(path, BookFormat::Cbt)
    }

    pub fn open_cb7(path: &Path) -> YomiriResult<Self> {
        Self::open_auto(path, BookFormat::Cb7)
    }

    fn open_cbz_raw(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip CBZ tidak valid: {e}")))?;

        let mut pages = Vec::new();
        let mut comic_info_xml: Option<Vec<u8>> = None;

        for i in 0..archive.len() {
            if let Ok(mut entry) = archive.by_index(i)
                && !entry.is_dir()
            {
                let name = entry
                    .name()
                    .map_err(|e| YomiriError::ParseError(e.to_string()))?
                    .into_owned();
                if is_comic_info_xml(&name) && comic_info_xml.is_none() {
                    let mut buf = Vec::new();
                    let _ = entry.read_to_end(&mut buf);
                    comic_info_xml = Some(buf);
                } else if is_supported_comic_image(&name) {
                    pages.push(ComicEntryMeta {
                        name,
                        byte_size: entry.size(),
                    });
                }
            }
        }
        pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman gambar ditemukan di dalam CBZ".to_string(),
            ));
        }

        Ok(Self::build(
            BookFormat::Cbz,
            ComicBacking::Zip(Mutex::new(archive)),
            pages,
            path,
            comic_info_xml.as_deref(),
        ))
    }

    fn open_cbr_raw(path: &Path) -> YomiriResult<Self> {
        let mut archive = rar_reader::Archive::open_path(path, rar_reader::Limits::default())
            .map_err(|e| match e {
                rar_reader::Error::Unsupported(
                    rar_reader::Unsupported::EncryptedHeaders
                    | rar_reader::Unsupported::EncryptedData,
                ) => YomiriError::EncryptedBook("Arsip CBR terkunci password".to_string()),
                other => YomiriError::ParseError(format!("Arsip CBR tidak valid: {other}")),
            })?;

        let mut pages = Vec::new();
        let mut entry_indices = HashMap::new();
        let mut comic_info_idx: Option<usize> = None;

        for (idx, entry) in archive.entries().iter().enumerate() {
            if !entry.is_file() {
                continue;
            }
            let norm_name = entry.name.replace('\\', "/");
            if is_comic_info_xml(&norm_name) && comic_info_idx.is_none() {
                comic_info_idx = Some(idx);
            } else if is_supported_comic_image(&norm_name) {
                entry_indices.insert(norm_name.clone(), idx);
                pages.push(ComicEntryMeta {
                    name: norm_name,
                    byte_size: entry.size,
                });
            }
        }

        pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman gambar ditemukan di dalam CBR".to_string(),
            ));
        }

        let comic_info_xml = comic_info_idx.and_then(|idx| {
            let mut out = Vec::new();
            archive.extract(idx, &mut out).ok().map(|_| out)
        });

        let backing = ComicBacking::Rar(Box::new(Mutex::new(RarBacking {
            archive,
            entry_indices,
            cache: HashMap::new(),
            cached_bytes: 0,
        })));

        Ok(Self::build(
            BookFormat::Cbr,
            backing,
            pages,
            path,
            comic_info_xml.as_deref(),
        ))
    }

    fn open_cbt_raw(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = tar::Archive::new(file);
        let mut pages = Vec::new();
        let mut index: HashMap<String, (u64, u64)> = HashMap::new();
        let mut comic_info_xml: Option<Vec<u8>> = None;

        for entry in archive
            .entries()
            .map_err(|e| YomiriError::ParseError(format!("Arsip CBT tidak valid: {e}")))?
        {
            let mut entry = entry.map_err(|e| YomiriError::IoError(e.to_string()))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let Ok(p) = entry.path() else {
                continue;
            };
            let name = p.to_string_lossy().to_string();
            let size = entry.size();
            let offset = entry.raw_file_position();

            if is_comic_info_xml(&name) && comic_info_xml.is_none() {
                let mut buf = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
                let _ = entry.read_to_end(&mut buf);
                comic_info_xml = Some(buf);
            } else if is_supported_comic_image(&name) {
                index.insert(name.clone(), (offset, size));
                pages.push(ComicEntryMeta {
                    name,
                    byte_size: size,
                });
            }
        }
        pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman gambar ditemukan di dalam CBT".to_string(),
            ));
        }

        Ok(Self::build(
            BookFormat::Cbt,
            ComicBacking::Tar(TarBacking {
                path: path.to_path_buf(),
                index,
            }),
            pages,
            path,
            comic_info_xml.as_deref(),
        ))
    }

    fn open_cb7_raw(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let reader = sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
            .map_err(|e| {
                let msg = e.to_string();
                if msg.to_ascii_lowercase().contains("password")
                    || msg.to_ascii_lowercase().contains("encrypt")
                {
                    YomiriError::EncryptedBook("Arsip CB7 terkunci password".to_string())
                } else {
                    YomiriError::ParseError(format!("Arsip CB7 tidak valid: {msg}"))
                }
            })?;

        let mut pages: Vec<ComicEntryMeta> = reader
            .archive()
            .files
            .iter()
            .filter(|f| !f.is_directory() && is_supported_comic_image(f.name()))
            .map(|f| ComicEntryMeta {
                name: f.name().to_string(),
                byte_size: f.size(),
            })
            .collect();
        pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman gambar ditemukan di dalam CB7".to_string(),
            ));
        }

        Ok(Self::build(
            BookFormat::Cb7,
            ComicBacking::SevenZ(Mutex::new(SevenZBacking {
                path: path.to_path_buf(),
                cache: HashMap::new(),
                cached_bytes: 0,
            })),
            pages,
            path,
            None,
        ))
    }

    fn build(
        format: BookFormat,
        backing: ComicBacking,
        page_entries: Vec<ComicEntryMeta>,
        path: &Path,
        comic_info_xml: Option<&[u8]>,
    ) -> Self {
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Comic")
            .to_string();

        let sections: Vec<SectionInfo> = page_entries
            .iter()
            .enumerate()
            .map(|(idx, meta)| SectionInfo {
                index: idx,
                id: format!("page-{idx}"),
                href: meta.name.clone(),
                title: Some(format!("Page {}", idx + 1)),
                byte_size: meta.byte_size,
            })
            .collect();

        let toc: Vec<TocNode> = sections
            .iter()
            .map(|sec| TocNode {
                id: sec.id.clone(),
                label: sec
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Page {}", sec.index + 1)),
                href: sec.href.clone(),
                section_index: Some(sec.index),
                children: Vec::new(),
            })
            .collect();

        let mut metadata = BookMetadata {
            title: fallback_title,
            author: String::new(),
            page_count: u32::try_from(page_entries.len()).unwrap_or(0),
            layout: LayoutMode::Fixed,
            ..BookMetadata::default()
        };

        if let Some(xml_bytes) = comic_info_xml {
            apply_comic_info_xml(xml_bytes, &mut metadata);
        }

        Self {
            format,
            backing,
            page_entries,
            metadata,
            toc,
            sections,
        }
    }

    fn read_page_bytes(&self, entry_name: &str) -> YomiriResult<Vec<u8>> {
        match &self.backing {
            ComicBacking::Zip(archive) => {
                let mut guard = archive.lock().map_err(|_| {
                    YomiriError::ParseError("Comic archive mutex poisoned".to_string())
                })?;
                let mut entry = guard
                    .by_name(entry_name)
                    .map_err(|e| YomiriError::NotFound(e.to_string()))?;
                let mut buf = Vec::with_capacity(entry.size().min(64 * 1024) as usize);
                entry
                    .read_to_end(&mut buf)
                    .map_err(|e| YomiriError::IoError(e.to_string()))?;
                Ok(buf)
            }
            ComicBacking::Rar(rar_mutex) => {
                let mut guard = rar_mutex
                    .lock()
                    .map_err(|_| YomiriError::ParseError("CBR archive mutex poisoned".into()))?;
                if let Some(cached) = guard.cache.get(entry_name) {
                    return Ok(cached.clone());
                }
                let Some(&idx) = guard.entry_indices.get(entry_name) else {
                    return Err(YomiriError::NotFound(format!(
                        "Halaman komik CBR tidak ditemukan: {entry_name}"
                    )));
                };
                let mut buf = Vec::new();
                guard.archive.extract(idx, &mut buf).map_err(|e| match e {
                    rar_reader::Error::Unsupported(
                        rar_reader::Unsupported::EncryptedData
                        | rar_reader::Unsupported::EncryptedHeaders,
                    ) => YomiriError::EncryptedBook("Halaman CBR terenkripsi".to_string()),
                    other => YomiriError::ParseError(format!("Ekstraksi CBR gagal: {other}")),
                })?;
                if guard.cached_bytes.saturating_add(buf.len()) <= MAX_SOLID_CACHE_BYTES {
                    guard.cached_bytes = guard.cached_bytes.saturating_add(buf.len());
                    guard.cache.insert(entry_name.to_string(), buf.clone());
                }
                Ok(buf)
            }
            ComicBacking::Tar(tar_backing) => {
                let Some(&(offset, size)) = tar_backing.index.get(entry_name) else {
                    return Err(YomiriError::NotFound(format!(
                        "Halaman komik CBT tidak ditemukan: {entry_name}"
                    )));
                };
                let mut file = File::open(&tar_backing.path)
                    .map_err(|e| YomiriError::IoError(e.to_string()))?;
                file.seek(SeekFrom::Start(offset))
                    .map_err(|e| YomiriError::IoError(e.to_string()))?;
                let mut buf = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
                file.take(size)
                    .read_to_end(&mut buf)
                    .map_err(|e| YomiriError::IoError(e.to_string()))?;
                Ok(buf)
            }
            ComicBacking::SevenZ(sz_mutex) => {
                let mut guard = sz_mutex
                    .lock()
                    .map_err(|_| YomiriError::ParseError("CB7 archive mutex poisoned".into()))?;
                if let Some(cached) = guard.cache.get(entry_name) {
                    return Ok(cached.clone());
                }

                let file =
                    File::open(&guard.path).map_err(|e| YomiriError::IoError(e.to_string()))?;
                let mut reader =
                    sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())
                        .map_err(|e| YomiriError::ParseError(e.to_string()))?;

                let mut found: Option<Vec<u8>> = None;
                let mut newly_cached: Vec<(String, Vec<u8>)> = Vec::new();
                let mut budget_used = guard.cached_bytes;

                reader
                    .for_each_entries(|entry, data_reader| {
                        let name = entry.name().to_string();
                        if name == entry_name {
                            let mut buf = Vec::with_capacity(entry.size().min(64 * 1024) as usize);
                            data_reader.read_to_end(&mut buf)?;
                            found = Some(buf);
                            // Keep caching remaining entries in solid block if within budget? Stop early to stay fast!
                            return Ok(false);
                        } else if !entry.is_directory()
                            && is_supported_comic_image(&name)
                            && budget_used
                                .saturating_add(usize::try_from(entry.size()).unwrap_or(usize::MAX))
                                <= MAX_SOLID_CACHE_BYTES
                        {
                            // While scanning forward past earlier entries in a solid 7z stream, capture them for free!
                            let mut buf = Vec::with_capacity(entry.size().min(64 * 1024) as usize);
                            if data_reader.read_to_end(&mut buf).is_ok() {
                                budget_used = budget_used.saturating_add(buf.len());
                                newly_cached.push((name, buf));
                            }
                        }
                        Ok(true)
                    })
                    .map_err(|e| YomiriError::ParseError(e.to_string()))?;

                for (k, v) in newly_cached {
                    guard.cached_bytes = guard.cached_bytes.saturating_add(v.len());
                    guard.cache.insert(k, v);
                }

                if let Some(bytes) = found {
                    if guard.cached_bytes.saturating_add(bytes.len()) <= MAX_SOLID_CACHE_BYTES {
                        guard.cached_bytes = guard.cached_bytes.saturating_add(bytes.len());
                        guard.cache.insert(entry_name.to_string(), bytes.clone());
                    }
                    return Ok(bytes);
                }

                Err(YomiriError::NotFound(format!(
                    "Halaman komik CB7 tidak ditemukan: {entry_name}"
                )))
            }
        }
    }
}

impl BookDocument for ComicDocument {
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
            "Komik fixed-layout menggunakan render_fixed_page".to_string(),
        ))
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let data = self.read_page_bytes(path)?;
        let mime = sniff_image_mime(&data)
            .unwrap_or_else(|| guess_mime_type(path))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data,
        })
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        let entry = self
            .page_entries
            .get(page)
            .ok_or_else(|| YomiriError::NotFound(format!("Page {page} out of bounds")))?;
        let image_bytes = self.read_page_bytes(&entry.name)?;
        let (width, height) = sniff_image_dimensions(&image_bytes).unwrap_or((0, 0));
        let mime_type = sniff_image_mime(&image_bytes)
            .unwrap_or_else(|| guess_mime_type(&entry.name))
            .to_string();
        Ok(RenderedPage {
            page_index: page,
            width,
            height,
            mime_type,
            image_bytes,
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(first) = self.page_entries.first() else {
            return Ok(None);
        };
        Ok(Some(self.load_asset(&first.name)?))
    }

    fn extract_plain_text(&self, _section: usize) -> YomiriResult<String> {
        Ok(String::new())
    }
}

fn is_comic_info_xml(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.eq_ignore_ascii_case("comicinfo.xml")
}

fn apply_comic_info_xml(bytes: &[u8], metadata: &mut BookMetadata) {
    let (xml, _) = decode_text_auto(bytes);
    let mut reader = Reader::new(&xml);
    reader.trim_text(true);
    let mut current_tag = String::new();
    let mut year = String::new();
    let mut month = String::new();
    let mut day = String::new();
    let mut authors = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                current_tag = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
            }
            Ok(Event::End(_)) => current_tag.clear(),
            Ok(Event::Text(t)) => {
                let val = yomiri_xml::unescape(&t)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if val.is_empty() {
                    continue;
                }
                match current_tag.as_str() {
                    "title" => metadata.title = val,
                    "series" if metadata.title.is_empty() => metadata.title = val,
                    "writer" | "penciller" if !authors.contains(&val) => authors.push(val),
                    "summary" => metadata.description = Some(val),
                    "publisher" => metadata.publisher = Some(val),
                    "languageiso" => metadata.language = Some(val),
                    "genre" => metadata.subject = Some(val),
                    "year" => year = val,
                    "month" => month = val,
                    "day" => day = val,
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if !authors.is_empty() {
        metadata.author = authors.join(", ");
    }
    if !year.is_empty() {
        metadata.published_at = Some(match (month.is_empty(), day.is_empty()) {
            (false, false) => format!("{year}-{month:0>2}-{day:0>2}"),
            (false, true) => format!("{year}-{month:0>2}"),
            _ => year,
        });
    }
}

fn is_supported_comic_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let base = lower.rsplit(['/', '\\']).next().unwrap_or("");
    if lower.contains("__macosx") || base.starts_with('.') {
        return false;
    }
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".jfif")
        || lower.ends_with(".jpe")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".avif")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn reads_cb7_pages_in_natural_order_without_extracting_files() {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.cb7");
        let mut writer = ArchiveWriter::create(&path).unwrap();
        for name in ["10.png", "2.png"] {
            writer
                .push_archive_entry(ArchiveEntry::new_file(name), Some(name.as_bytes()))
                .unwrap();
        }
        writer.finish().unwrap();
        let comic = ComicDocument::open_cb7(&path).unwrap();
        assert_eq!(comic.page_entries[0].name, "2.png");
        assert_eq!(comic.read_page_bytes("2.png").unwrap(), b"2.png");
        assert_eq!(comic.read_page_bytes("10.png").unwrap(), b"10.png");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn sorts_cbz_pages_naturally_parses_comic_info_and_filters_macosx() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut zip = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            let png_1x1: &[u8] = &[
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
                b'D', b'R', 0x00, 0x00, 0x00, 0x0A, 0x00, 0x00, 0x00, 0x14, 0x08, 0x02, 0x00, 0x00,
                0x00,
            ];
            zip.start_file("ComicInfo.xml", opts).unwrap();
            zip.write_all(
                br#"<ComicInfo><Title>Ksatria Malam</Title><Writer>Budi</Writer><Year>2025</Year></ComicInfo>"#,
            )
            .unwrap();
            for name in [
                "__MACOSX/._page1.png",
                "ch1\\._hidden.png",
                "ch1/page10.png",
                "ch1/page2.png",
                "ch1/page1.png",
            ] {
                zip.start_file(name, opts).unwrap();
                zip.write_all(png_1x1).unwrap();
            }
            zip.finish().unwrap();
        }

        // Also test opening a ZIP disguised as `.cbr` (magic-byte container sniffing!)
        let doc = ComicDocument::open_cbr(tmp.path()).expect("open disguised cbr");
        assert_eq!(doc.layout_mode(), LayoutMode::Fixed);
        assert_eq!(doc.metadata().title, "Ksatria Malam");
        assert_eq!(doc.metadata().author, "Budi");
        assert_eq!(doc.sections().len(), 3);
        assert_eq!(doc.sections()[0].href, "ch1/page1.png");
        assert_eq!(doc.sections()[1].href, "ch1/page2.png");
        assert_eq!(doc.sections()[2].href, "ch1/page10.png");

        let rendered = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(rendered.width, 10);
        assert_eq!(rendered.height, 20);
        assert_eq!(rendered.mime_type, "image/png");
    }
}
