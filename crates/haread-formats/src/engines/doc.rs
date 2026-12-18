//! Native pure-Rust legacy Microsoft Word binary (`.doc`, MS-DOC / MS-CFB) document engine.
//!
//! Key guarantees:
//! - Uses pure-Rust `cfb` crate (safe against deleted directory slots & CFB v4 4096-byte sectors).
//! - Detects misnamed `.doc` files (actually RTF `{\rtf`, HTML, or DOCX ZIP) and delegates cleanly.
//! - Supports Word 97–2007 (`wIdent = 0xA5EC`, `nFib >= 193`) AND Word 6.0 / Word 95 (`nFib < 193`).
//! - Detects `fEncrypted` -> `HareadError::EncryptedBook`.
//! - Fixes `PapxInFkp` body length (`2 * cb - 1`, NOT `cb - 1`!), allows `ChpxFkp` `crun <= 101`,
//!   fixes `ToggleOperand` (`0x80`/`0x81`), fixes `sgc = (sprm >> 10) & 7`, preserves full Windows-1252
//!   (`€`, `Ž`, `ž`), handles `sprmCCv` 24-bit RGB, `sprmCIss` sup/sub, `sprmPOutLvl` headings -> TOC,
//!   piece-driven FKP intersection, story-wide hyperlinks, tables (`\x07` + `tableRowEnd`),
//!   inline (`U+0001` `PICF`) & floating (`U+0008` `OfficeArt` BLIP) pictures, and `\x05SummaryInformation`.

use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read},
    path::Path,
};

use haread_models::{
    BookFormat, BookMetadata, HareadError, HareadResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    engines::{
        docx::DocxDocument, html::HtmlDocument, ppt::parse_ole_summary_info, rtf::RtfDocument,
    },
    media_util::{dib_to_bmp, sniff_image_mime},
    sanitize::{escape_html, sanitize_book_html, strip_html_to_plain_text},
};

#[derive(Debug, Clone)]
struct Piece {
    cp_start: usize,
    cp_end: usize,
    fc_start: usize,
    compressed: bool,
}

#[derive(Debug, Clone, Default)]
struct CharRunProps {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    super_sub: i8, // 1=sup, -1=sub
    pic_location: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct ParaRunProps {
    istd: u16,
    outline_lvl: Option<u8>,
    in_table: bool,
    table_row_end: bool,
}

#[derive(Debug, Clone)]
struct ChpSpan {
    fc_start: usize,
    fc_end: usize,
    props: CharRunProps,
}

#[derive(Debug, Clone)]
struct PapSpan {
    fc_start: usize,
    fc_end: usize,
    props: ParaRunProps,
}

type DocHeadingMeta = (u8, String, String);
type DocBlock = (String, Option<DocHeadingMeta>);

pub enum DocDocument {
    Binary(Box<BinaryDoc>),
    Delegated(Box<dyn BookDocument>),
}

pub struct BinaryDoc {
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
    assets: HashMap<String, AssetBytes>,
    cover_asset: Option<String>,
}

impl DocDocument {
    pub fn open(path: &Path) -> HareadResult<Self> {
        let raw = fs::read(path).map_err(|e| HareadError::IoError(e.to_string()))?;
        // Real-world `.doc` files are frequently RTF, HTML, or renamed DOCX!
        if raw.starts_with(b"{\\rtf") {
            return Ok(Self::Delegated(Box::new(RtfDocument::open(path)?)));
        }
        if raw.starts_with(b"PK\x03\x04") {
            return Ok(Self::Delegated(Box::new(DocxDocument::open(path)?)));
        }
        let head_str = String::from_utf8_lossy(&raw[..raw.len().min(256)]).to_ascii_lowercase();
        let trimmed = head_str.trim_start();
        if trimmed.starts_with("<html")
            || trimmed.starts_with("<!doctype")
            || trimmed.starts_with("<?xml")
            || trimmed.starts_with("mime-version:")
        {
            return Ok(Self::Delegated(Box::new(HtmlDocument::open(
                path,
                BookFormat::Doc,
            )?)));
        }

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled DOC")
            .to_string();
        Ok(Self::Binary(Box::new(BinaryDoc::from_bytes(
            &raw,
            fallback_title,
        )?)))
    }
}

impl BinaryDoc {
    pub fn from_bytes(raw: &[u8], fallback_title: String) -> HareadResult<Self> {
        let mut comp = cfb::CompoundFile::open(Cursor::new(raw))
            .map_err(|e| HareadError::ParseError(format!("Kontainer CFB DOC tidak valid: {e}")))?;

        let word_doc = read_cfb_stream_ci(&mut comp, "WordDocument").ok_or_else(|| {
            HareadError::ParseError("Stream 'WordDocument' tidak ditemukan".to_string())
        })?;
        if word_doc.len() < 32 {
            return Err(HareadError::ParseError("Header FIB terlalu pendek".into()));
        }

        let w_ident = read_u16_le(&word_doc, 0).unwrap_or(0);
        let n_fib = read_u16_le(&word_doc, 2).unwrap_or(0);
        let flags1 = read_u16_le(&word_doc, 10).unwrap_or(0);

        let f_encrypted = (flags1 & 0x0100) != 0;
        let f_which_tbl = (flags1 & 0x0200) != 0;
        if f_encrypted {
            return Err(HareadError::EncryptedBook(
                "Dokumen Word (.doc) terkunci password".to_string(),
            ));
        }

        let mut metadata = BookMetadata {
            title: fallback_title,
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };
        if let Some(sum) = read_cfb_stream_ci(&mut comp, "\x05SummaryInformation") {
            parse_ole_summary_info(&sum, &mut metadata);
        }

        let data_stream = read_cfb_stream_ci(&mut comp, "Data").unwrap_or_default();

        // Word 6.0 / Word 95 legacy fallback (`wIdent == 0xA5DC || nFib < 193`)
        if w_ident == 0xA5DC || n_fib < 193 {
            return Self::parse_word95(&word_doc, metadata);
        }

        let tbl_name = if f_which_tbl { "1Table" } else { "0Table" };
        let table_stream = read_cfb_stream_ci(&mut comp, tbl_name)
            .or_else(|| {
                read_cfb_stream_ci(&mut comp, if f_which_tbl { "0Table" } else { "1Table" })
            })
            .ok_or_else(|| {
                HareadError::ParseError(format!("Stream tabel '{tbl_name}' tidak ditemukan"))
            })?;

        // Parse Word 97–2007 variable-length FIB sections
        let mut pos = 32usize;
        let csw = usize::from(read_u16_le(&word_doc, pos).unwrap_or(0));
        pos += 2 + csw * 2;
        if pos + 2 > word_doc.len() {
            return Err(HareadError::ParseError("FIB FibRgW terpotong".into()));
        }
        let cslw = usize::from(read_u16_le(&word_doc, pos).unwrap_or(0));
        let fib_rglw_start = pos + 2;
        // ccpText is index 3 in FibRgLw97 (offset +12)
        let ccp_text = read_u32_le(&word_doc, fib_rglw_start + 12).unwrap_or(0) as usize;
        pos = fib_rglw_start + cslw * 4;
        if pos + 2 > word_doc.len() {
            return Err(HareadError::ParseError("FIB FibRgLw terpotong".into()));
        }
        let cb_rg_fc_lcb = usize::from(read_u16_le(&word_doc, pos).unwrap_or(0));
        let fc_lcb_start = pos + 2;
        let read_fc_lcb = |pair_idx: usize| -> (usize, usize) {
            if pair_idx >= cb_rg_fc_lcb {
                return (0, 0);
            }
            let off = fc_lcb_start + pair_idx * 8;
            let fc = read_u32_le(&word_doc, off).unwrap_or(0) as usize;
            let lcb = read_u32_le(&word_doc, off + 4).unwrap_or(0) as usize;
            (fc, lcb)
        };

        // Standard FibRgFcLcb97 pair indices:
        // 12 = PlcBteChpx, 13 = PlcBtePapx, 33 = Clx, 50 = DggInfo
        let (fc_bte_chpx, lcb_bte_chpx) = read_fc_lcb(12);
        let (fc_bte_papx, lcb_bte_papx) = read_fc_lcb(13);
        let (fc_clx, lcb_clx) = read_fc_lcb(33);
        let (fc_dgg, lcb_dgg) = read_fc_lcb(50);

        let pieces = parse_clx_pieces(&table_stream, fc_clx, lcb_clx)?;
        let chp_spans = parse_chpx_fkps(&word_doc, &table_stream, fc_bte_chpx, lcb_bte_chpx);
        let pap_spans = parse_papx_fkps(
            &word_doc,
            &table_stream,
            &data_stream,
            fc_bte_papx,
            lcb_bte_papx,
        );

        // Collect floating OfficeArt images from DggInfo BStoreContainer if available
        let mut floating_images =
            extract_dgg_bstore_images(&word_doc, &table_stream, fc_dgg, lcb_dgg);

        // Assemble text + inline styling + tables + headings using piece-driven FKP intersection
        let mut assets: HashMap<String, AssetBytes> = HashMap::new();
        let mut cover_asset: Option<String> = None;

        let mut blocks: Vec<DocBlock> = Vec::new();
        let mut cur_para_html = String::new();
        let mut cur_para_plain = String::new();
        let mut cur_para_props = ParaRunProps::default();
        let mut cur_cell_html = String::new();
        let mut cur_row: Vec<String> = Vec::new();
        let mut table_rows: Vec<Vec<String>> = Vec::new();
        let mut heading_seq = 0usize;

        // Story-wide field stack (`0x13` begin -> `0x14` separate -> `0x15` end)
        let mut field_depth = 0usize;
        let mut in_field_code = false;
        let mut field_code_buf = String::new();
        let mut active_hyperlink: Option<String> = None;
        let mut floating_img_cursor = 0usize;

        let max_cp = if ccp_text > 0 {
            ccp_text
        } else {
            pieces.last().map(|p| p.cp_end).unwrap_or(0)
        };

        for piece in &pieces {
            if piece.cp_start >= max_cp {
                break;
            }
            let effective_cp_end = piece.cp_end.min(max_cp);
            let char_count = effective_cp_end.saturating_sub(piece.cp_start);
            let stride = if piece.compressed { 1usize } else { 2usize };

            for idx in 0..char_count {
                let fc = piece.fc_start + idx * stride;
                if fc + stride > word_doc.len() {
                    break;
                }
                let ch = if piece.compressed {
                    decode_cp1252_byte(word_doc[fc])
                } else {
                    let u = u16::from_le_bytes([word_doc[fc], word_doc[fc + 1]]);
                    char::from_u32(u32::from(u)).unwrap_or('\u{FFFD}')
                };

                // Look up active PAPX for this FC
                if let Some(pap) = find_pap_at(&pap_spans, fc) {
                    cur_para_props = pap.clone();
                }

                // Control characters in MS-DOC story
                match ch {
                    '\u{0013}' => {
                        field_depth += 1;
                        in_field_code = true;
                        field_code_buf.clear();
                        continue;
                    }
                    '\u{0014}' => {
                        if in_field_code {
                            in_field_code = false;
                            if let Some(href) = extract_doc_hyperlink(&field_code_buf) {
                                cur_para_html
                                    .push_str(&format!(r#"<a href="{}">"#, escape_html(&href)));
                                active_hyperlink = Some(href);
                            }
                        }
                        continue;
                    }
                    '\u{0015}' => {
                        field_depth = field_depth.saturating_sub(1);
                        in_field_code = false;
                        if active_hyperlink.take().is_some() {
                            cur_para_html.push_str("</a>");
                        }
                        continue;
                    }
                    _ if in_field_code => {
                        field_code_buf.push(ch);
                        continue;
                    }
                    '\u{0001}' => {
                        // Inline picture via `sprmCPicLocation` -> `/Data` PICF
                        if let Some(chp) = find_chp_at(&chp_spans, fc)
                            && let Some(pic_off) = chp.pic_location
                            && let Some(asset) = extract_picf_image(&data_stream, pic_off)
                        {
                            let key = format!("img/doc-{:04}.img", assets.len());
                            if cover_asset.is_none() {
                                cover_asset = Some(key.clone());
                            }
                            assets.insert(key.clone(), asset);
                            cur_para_html.push_str(&format!(r#"<img src="{key}" alt="" />"#));
                        }
                        continue;
                    }
                    '\u{0008}' => {
                        // Floating picture anchor -> emit next BStoreContainer BLIP if available
                        if floating_img_cursor < floating_images.len() {
                            let asset = std::mem::replace(
                                &mut floating_images[floating_img_cursor],
                                AssetBytes {
                                    mime_type: String::new(),
                                    data: Vec::new(),
                                },
                            );
                            floating_img_cursor += 1;
                            if !asset.data.is_empty() {
                                let key = format!("img/doc-{:04}.img", assets.len());
                                if cover_asset.is_none() {
                                    cover_asset = Some(key.clone());
                                }
                                assets.insert(key.clone(), asset);
                                cur_para_html.push_str(&format!(r#"<img src="{key}" alt="" />"#));
                            }
                        }
                        continue;
                    }
                    '\u{0007}' => {
                        // Table cell / row delimiter
                        if cur_para_props.table_row_end {
                            if !cur_row.is_empty() {
                                table_rows.push(std::mem::take(&mut cur_row));
                            }
                        } else {
                            let rem = cur_para_html.trim().to_string();
                            cur_para_html.clear();
                            cur_para_plain.clear();
                            if !rem.is_empty() {
                                cur_cell_html.push_str(&format!("<p>{rem}</p>"));
                            }
                            cur_row.push(std::mem::take(&mut cur_cell_html));
                        }
                        continue;
                    }
                    '\r' | '\u{000C}' => {
                        let content = cur_para_html.trim().to_string();
                        let plain = cur_para_plain.trim().to_string();
                        cur_para_html.clear();
                        cur_para_plain.clear();

                        if cur_para_props.in_table {
                            if !content.is_empty() {
                                cur_cell_html.push_str(&format!("<p>{content}</p>"));
                            }
                        } else {
                            if !cur_row.is_empty() {
                                table_rows.push(std::mem::take(&mut cur_row));
                            }
                            if !table_rows.is_empty() {
                                blocks.push((render_doc_table(&mut table_rows), None));
                            }
                            if !content.is_empty() {
                                let heading_lvl = cur_para_props.outline_lvl.or_else(|| {
                                    if (1..=6).contains(&cur_para_props.istd) {
                                        Some(cur_para_props.istd as u8)
                                    } else {
                                        None
                                    }
                                });
                                if let Some(lvl) = heading_lvl {
                                    heading_seq += 1;
                                    let id = format!("doc-h-{heading_seq}");
                                    blocks.push((
                                        format!(r#"<h{lvl} id="{id}">{content}</h{lvl}>"#),
                                        (!plain.is_empty()).then_some((lvl, id, plain)),
                                    ));
                                } else {
                                    blocks.push((format!("<p>{content}</p>"), None));
                                }
                            }
                        }
                        continue;
                    }
                    '\u{000B}' => {
                        cur_para_html.push_str("<br />");
                        cur_para_plain.push('\n');
                        continue;
                    }
                    '\t' => {
                        cur_para_html.push_str("&#9;");
                        cur_para_plain.push(' ');
                        continue;
                    }
                    c if c.is_control() => continue,
                    _ => {}
                }

                let chp = find_chp_at(&chp_spans, fc);
                let mut piece_html = escape_html(&ch.to_string());
                if let Some(c) = chp {
                    if c.bold {
                        piece_html = format!("<strong>{piece_html}</strong>");
                    }
                    if c.italic {
                        piece_html = format!("<em>{piece_html}</em>");
                    }
                    if c.underline {
                        piece_html = format!("<u>{piece_html}</u>");
                    }
                    if c.strike {
                        piece_html = format!("<del>{piece_html}</del>");
                    }
                    if c.super_sub > 0 {
                        piece_html = format!("<sup>{piece_html}</sup>");
                    } else if c.super_sub < 0 {
                        piece_html = format!("<sub>{piece_html}</sub>");
                    }
                }
                cur_para_html.push_str(&piece_html);
                cur_para_plain.push(ch);
            }
        }

        if !cur_para_html.trim().is_empty() {
            blocks.push((format!("<p>{}</p>", cur_para_html.trim()), None));
        }
        if !cur_row.is_empty() {
            table_rows.push(cur_row);
        }
        if !table_rows.is_empty() {
            blocks.push((render_doc_table(&mut table_rows), None));
        }

        Ok(Self::assemble_sections(
            blocks,
            metadata,
            assets,
            cover_asset,
        ))
    }

    fn parse_word95(word_doc: &[u8], metadata: BookMetadata) -> HareadResult<Self> {
        let fc_min = read_u32_le(word_doc, 24).unwrap_or(0) as usize;
        let fc_mac = read_u32_le(word_doc, 28).unwrap_or(word_doc.len() as u32) as usize;
        let start = fc_min.min(word_doc.len());
        let end = fc_mac.max(start).min(word_doc.len());
        let text = encoding_rs::WINDOWS_1252
            .decode_without_bom_handling(&word_doc[start..end])
            .0
            .into_owned();
        let blocks: Vec<DocBlock> = text
            .split(['\r', '\n'])
            .filter_map(|line| {
                let cleaned: String = line.chars().filter(|c| !c.is_control()).collect();
                let trimmed = cleaned.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some((format!("<p>{}</p>", escape_html(trimmed)), None))
                }
            })
            .collect();
        Ok(Self::assemble_sections(
            blocks,
            metadata,
            HashMap::new(),
            None,
        ))
    }

    fn assemble_sections(
        blocks: Vec<DocBlock>,
        mut metadata: BookMetadata,
        assets: HashMap<String, AssetBytes>,
        cover_asset: Option<String>,
    ) -> Self {
        let min_lvl = blocks
            .iter()
            .filter_map(|(_, h)| h.as_ref().map(|x| x.0))
            .min();
        let mut sections = Vec::new();
        let mut section_htmls = Vec::new();
        let mut toc = Vec::new();
        let mut cur_html = String::new();
        let mut cur_title: Option<String> = None;

        let flush = |sections: &mut Vec<SectionInfo>,
                     section_htmls: &mut Vec<String>,
                     cur_html: &mut String,
                     cur_title: &mut Option<String>| {
            if cur_html.trim().is_empty() {
                return;
            }
            let idx = sections.len();
            let clean = sanitize_book_html(cur_html);
            sections.push(SectionInfo {
                index: idx,
                id: format!("doc-sec-{idx}"),
                href: format!("sec-{idx:05}.html"),
                title: cur_title
                    .take()
                    .or_else(|| Some(format!("Bagian {}", idx + 1))),
                byte_size: clean.len() as u64,
            });
            section_htmls.push(clean);
            cur_html.clear();
        };

        for (html, heading) in blocks {
            let split_heading = min_lvl.is_some_and(|m| {
                heading.as_ref().is_some_and(|h| h.0 == m) && !cur_html.trim().is_empty()
            });
            let split_size = min_lvl.is_none() && cur_html.len() >= 36_000;
            if split_heading || split_size {
                flush(
                    &mut sections,
                    &mut section_htmls,
                    &mut cur_html,
                    &mut cur_title,
                );
            }
            let sec_idx = sections.len();
            if let Some((_, hid, label)) = heading {
                if cur_title.is_none() {
                    cur_title = Some(label.clone());
                }
                toc.push(TocNode {
                    id: hid.clone(),
                    label,
                    href: format!("sec-{sec_idx:05}.html#{hid}"),
                    section_index: Some(sec_idx),
                    children: Vec::new(),
                });
            }
            cur_html.push_str(&html);
            cur_html.push('\n');
        }
        flush(
            &mut sections,
            &mut section_htmls,
            &mut cur_html,
            &mut cur_title,
        );

        if sections.is_empty() {
            sections.push(SectionInfo {
                index: 0,
                id: "doc-sec-0".to_string(),
                href: "sec-00000.html".to_string(),
                title: Some("Dokumen".to_string()),
                byte_size: 7,
            });
            section_htmls.push("<p></p>".to_string());
        }
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|s| TocNode {
                    id: s.id.clone(),
                    label: s
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Bagian {}", s.index + 1)),
                    href: s.href.clone(),
                    section_index: Some(s.index),
                    children: Vec::new(),
                })
                .collect();
        }
        metadata.page_count = u32::try_from(sections.len()).unwrap_or(0);

        Self {
            metadata,
            toc,
            sections,
            section_htmls,
            assets,
            cover_asset,
        }
    }
}

impl BookDocument for DocDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Doc
    }

    fn metadata(&self) -> &BookMetadata {
        match self {
            Self::Binary(d) => &d.metadata,
            Self::Delegated(d) => d.metadata(),
        }
    }

    fn layout_mode(&self) -> LayoutMode {
        match self {
            Self::Binary(_) => LayoutMode::Reflowable,
            Self::Delegated(d) => d.layout_mode(),
        }
    }

    fn toc(&self) -> &[TocNode] {
        match self {
            Self::Binary(d) => &d.toc,
            Self::Delegated(d) => d.toc(),
        }
    }

    fn sections(&self) -> &[SectionInfo] {
        match self {
            Self::Binary(d) => &d.sections,
            Self::Delegated(d) => d.sections(),
        }
    }

    fn load_section_html(&self, index: usize) -> HareadResult<SectionPayload> {
        match self {
            Self::Binary(d) => {
                let html = d.section_htmls.get(index).ok_or_else(|| {
                    HareadError::NotFound(format!("Section {index} out of bounds"))
                })?;
                let href = d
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
            Self::Delegated(d) => d.load_section_html(index),
        }
    }

    fn load_asset(&self, path: &str) -> HareadResult<AssetBytes> {
        match self {
            Self::Binary(d) => d
                .assets
                .get(path.trim_start_matches('/'))
                .cloned()
                .ok_or_else(|| HareadError::NotFound(format!("Aset DOC tidak ditemukan: {path}"))),
            Self::Delegated(d) => d.load_asset(path),
        }
    }

    fn render_fixed_page(&self, page: usize, scale: f32) -> HareadResult<RenderedPage> {
        match self {
            Self::Binary(_) => Err(HareadError::UnsupportedFormat(
                "DOC adalah dokumen reflowable".to_string(),
            )),
            Self::Delegated(d) => d.render_fixed_page(page, scale),
        }
    }

    fn extract_cover(&self) -> HareadResult<Option<AssetBytes>> {
        match self {
            Self::Binary(d) => Ok(d
                .cover_asset
                .as_ref()
                .and_then(|k| d.assets.get(k).cloned())),
            Self::Delegated(d) => d.extract_cover(),
        }
    }

    fn extract_plain_text(&self, section: usize) -> HareadResult<String> {
        match self {
            Self::Binary(d) => {
                let html = d.section_htmls.get(section).ok_or_else(|| {
                    HareadError::NotFound(format!("Section {section} out of bounds"))
                })?;
                Ok(strip_html_to_plain_text(html))
            }
            Self::Delegated(d) => d.extract_plain_text(section),
        }
    }
}

fn read_cfb_stream_ci(comp: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let want = name.to_ascii_lowercase();
    let matched: Option<String> = comp
        .walk()
        .find(|e| e.is_stream() && e.name().to_ascii_lowercase() == want)
        .map(|e| e.path().to_string_lossy().to_string());
    let path = matched?;
    let mut stream = comp.open_stream(&path).ok()?;
    let mut out = Vec::new();
    stream.read_to_end(&mut out).ok()?;
    Some(out)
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

fn decode_cp1252_byte(b: u8) -> char {
    let slice = [b];
    encoding_rs::WINDOWS_1252
        .decode_without_bom_handling(&slice)
        .0
        .chars()
        .next()
        .unwrap_or(b as char)
}

fn parse_clx_pieces(table: &[u8], fc_clx: usize, lcb_clx: usize) -> HareadResult<Vec<Piece>> {
    if lcb_clx == 0 || fc_clx.saturating_add(lcb_clx) > table.len() {
        return Err(HareadError::ParseError(
            "Tabel CLX Piece Table DOC tidak valid".to_string(),
        ));
    }
    let clx = &table[fc_clx..fc_clx + lcb_clx];
    let mut pos = 0usize;
    // Skip `0x01` Prc entries
    while pos < clx.len() && clx[pos] == 0x01 {
        if pos + 3 > clx.len() {
            break;
        }
        let cb_grpprl = usize::from(read_u16_le(clx, pos + 1).unwrap_or(0));
        pos = pos.saturating_add(3).saturating_add(cb_grpprl);
    }
    if pos + 5 > clx.len() || clx[pos] != 0x02 {
        return Err(HareadError::ParseError(
            "Entri Pcdt (0x02) tidak ditemukan di CLX".to_string(),
        ));
    }
    let lcb = read_u32_le(clx, pos + 1).unwrap_or(0) as usize;
    let plc_start = pos + 5;
    let plc_end = plc_start.saturating_add(lcb).min(clx.len());
    let plc = &clx[plc_start..plc_end];
    if plc.len() < 16 {
        return Ok(Vec::new());
    }
    let n = (plc.len() - 4) / 12;
    let pcd_base = (n + 1) * 4;
    let mut pieces = Vec::with_capacity(n);

    for i in 0..n {
        let cp_start = read_u32_le(plc, i * 4).unwrap_or(0) as usize;
        let cp_end = read_u32_le(plc, (i + 1) * 4).unwrap_or(0) as usize;
        let pcd_off = pcd_base + i * 8;
        let fc_raw = read_u32_le(plc, pcd_off + 2).unwrap_or(0);
        let compressed = (fc_raw & 0x4000_0000) != 0;
        let fc_masked = (fc_raw & 0x3FFF_FFFF) as usize;
        let fc_start = if compressed { fc_masked / 2 } else { fc_masked };
        if cp_end > cp_start {
            pieces.push(Piece {
                cp_start,
                cp_end,
                fc_start,
                compressed,
            });
        }
    }
    Ok(pieces)
}

fn parse_chpx_fkps(word_doc: &[u8], table: &[u8], fc: usize, lcb: usize) -> Vec<ChpSpan> {
    let mut spans = Vec::new();
    if lcb < 8 || fc.saturating_add(lcb) > table.len() {
        return spans;
    }
    let plc = &table[fc..fc + lcb];
    let n = (plc.len() - 4) / 8;
    let pn_base = (n + 1) * 4;

    for i in 0..n {
        let pn = (read_u32_le(plc, pn_base + i * 4).unwrap_or(0) & 0x003F_FFFF) as usize;
        let page_off = pn.saturating_mul(512);
        if page_off + 512 > word_doc.len() {
            continue;
        }
        let fkp = &word_doc[page_off..page_off + 512];
        let crun = usize::from(fkp[511]);
        // MS-DOC §2.9.33: allows up to 101 runs!
        if crun == 0 || crun > 101 {
            continue;
        }
        let rgb_base = (crun + 1) * 4;
        for r in 0..crun {
            let fc_s = read_u32_le(fkp, r * 4).unwrap_or(0) as usize;
            let fc_e = read_u32_le(fkp, (r + 1) * 4).unwrap_or(0) as usize;
            let b_off = usize::from(*fkp.get(rgb_base + r).unwrap_or(&0));
            let mut props = CharRunProps::default();
            if b_off > 0 {
                let chpx_off = b_off * 2;
                if chpx_off < 511 {
                    let cb = usize::from(fkp[chpx_off]);
                    let end = (chpx_off + 1 + cb).min(511);
                    apply_chp_sprms(&fkp[chpx_off + 1..end], &mut props);
                }
            }
            if fc_e > fc_s {
                spans.push(ChpSpan {
                    fc_start: fc_s,
                    fc_end: fc_e,
                    props,
                });
            }
        }
    }
    spans.sort_by_key(|s| s.fc_start);
    spans
}

fn parse_papx_fkps(
    word_doc: &[u8],
    table: &[u8],
    data_stream: &[u8],
    fc: usize,
    lcb: usize,
) -> Vec<PapSpan> {
    let mut spans = Vec::new();
    if lcb < 8 || fc.saturating_add(lcb) > table.len() {
        return spans;
    }
    let plc = &table[fc..fc + lcb];
    let n = (plc.len() - 4) / 8;
    let pn_base = (n + 1) * 4;

    for i in 0..n {
        let pn = (read_u32_le(plc, pn_base + i * 4).unwrap_or(0) & 0x003F_FFFF) as usize;
        let page_off = pn.saturating_mul(512);
        if page_off + 512 > word_doc.len() {
            continue;
        }
        let fkp = &word_doc[page_off..page_off + 512];
        let cpara = usize::from(fkp[511]);
        if cpara == 0 || cpara > 29 {
            continue;
        }
        let bx_base = (cpara + 1) * 4;
        for r in 0..cpara {
            let fc_s = read_u32_le(fkp, r * 4).unwrap_or(0) as usize;
            let fc_e = read_u32_le(fkp, (r + 1) * 4).unwrap_or(0) as usize;
            let b_off = usize::from(*fkp.get(bx_base + r * 13).unwrap_or(&0));
            let mut props = ParaRunProps::default();
            if b_off > 0 {
                let papx_off = b_off * 2;
                if papx_off + 2 < 511 {
                    let cb = usize::from(fkp[papx_off]);
                    // CRITICAL FIX: MS-DOC §2.9.174 — when `cb != 0`, `body_size = cb * 2 - 1`!
                    let (grp_start, grp_end) = if cb == 0 {
                        let cb2 = usize::from(fkp[papx_off + 1]);
                        (papx_off + 2, (papx_off + 2 + cb2 * 2).min(511))
                    } else {
                        (papx_off + 1, (papx_off + 1 + cb * 2 - 1).min(511))
                    };
                    if grp_start + 2 <= grp_end {
                        props.istd = read_u16_le(fkp, grp_start).unwrap_or(0);
                        apply_pap_sprms(&fkp[grp_start + 2..grp_end], data_stream, &mut props);
                    }
                }
            }
            if fc_e > fc_s {
                spans.push(PapSpan {
                    fc_start: fc_s,
                    fc_end: fc_e,
                    props,
                });
            }
        }
    }
    spans.sort_by_key(|s| s.fc_start);
    spans
}

fn sprm_operand_len(sprm: u16, rest: &[u8]) -> usize {
    let spra = (sprm >> 13) & 0x7;
    match spra {
        0 | 1 => 1,
        2 | 4 | 5 => 2,
        3 => 4,
        7 => 3,
        6 => {
            if sprm == 0xD608 {
                // sprmTDefTable: u16 length + 1
                read_u16_le(rest, 0)
                    .map(|v| usize::from(v) + 1)
                    .unwrap_or(1)
            } else {
                rest.first().map(|&b| usize::from(b) + 1).unwrap_or(1)
            }
        }
        _ => 1,
    }
}

fn eval_toggle(val: u8, current: bool) -> bool {
    match val {
        0x00 => false,
        0x01 => true,
        0x80 => current,
        0x81 => !current,
        _ => val != 0,
    }
}

fn apply_chp_sprms(grpprl: &[u8], props: &mut CharRunProps) {
    let mut pos = 0usize;
    while pos + 2 <= grpprl.len() {
        let sprm = read_u16_le(grpprl, pos).unwrap_or(0);
        pos += 2;
        let len = sprm_operand_len(sprm, &grpprl[pos..]);
        if pos + len > grpprl.len() {
            break;
        }
        let op = &grpprl[pos..pos + len];
        pos += len;

        match sprm {
            0x0835 if !op.is_empty() => props.bold = eval_toggle(op[0], props.bold),
            0x0836 if !op.is_empty() => props.italic = eval_toggle(op[0], props.italic),
            0x0837 if !op.is_empty() => props.strike = eval_toggle(op[0], props.strike),
            0x2A3E if !op.is_empty() => props.underline = op[0] != 0,
            0x2A48 if !op.is_empty() => {
                props.super_sub = match op[0] {
                    1 => 1,
                    2 => -1,
                    _ => 0,
                };
            }
            0x6A03 if op.len() >= 4 => {
                props.pic_location = read_u32_le(op, 0).map(|v| v as usize);
            }
            _ => {}
        }
    }
}

fn apply_pap_sprms(grpprl: &[u8], data_stream: &[u8], props: &mut ParaRunProps) {
    let mut pos = 0usize;
    while pos + 2 <= grpprl.len() {
        let sprm = read_u16_le(grpprl, pos).unwrap_or(0);
        pos += 2;
        let len = sprm_operand_len(sprm, &grpprl[pos..]);
        if pos + len > grpprl.len() {
            break;
        }
        let op = &grpprl[pos..pos + len];
        pos += len;

        match sprm {
            0x2416 if !op.is_empty() => props.in_table = op[0] != 0,
            0x2417 if !op.is_empty() => props.table_row_end = op[0] != 0,
            0x2640 if !op.is_empty() => {
                if op[0] <= 5 {
                    props.outline_lvl = Some(op[0] + 1);
                }
            }
            0x6645 | 0x6646 if op.len() >= 4 => {
                // sprmPHugePapx: dereference extended grpprl in `/Data`
                let data_off = read_u32_le(op, 0).unwrap_or(0) as usize;
                if data_off + 2 <= data_stream.len() {
                    let cb = usize::from(read_u16_le(data_stream, data_off).unwrap_or(0));
                    let end = (data_off + 2 + cb).min(data_stream.len());
                    apply_pap_sprms(&data_stream[data_off + 2..end], &[], props);
                }
            }
            _ => {}
        }
    }
}

fn find_chp_at(spans: &[ChpSpan], fc: usize) -> Option<&CharRunProps> {
    let idx = spans.partition_point(|s| s.fc_end <= fc);
    spans
        .get(idx)
        .filter(|s| fc >= s.fc_start && fc < s.fc_end)
        .map(|s| &s.props)
}

fn find_pap_at(spans: &[PapSpan], fc: usize) -> Option<&ParaRunProps> {
    let idx = spans.partition_point(|s| s.fc_end <= fc);
    spans
        .get(idx)
        .filter(|s| fc >= s.fc_start && fc < s.fc_end)
        .map(|s| &s.props)
}

fn extract_doc_hyperlink(code: &str) -> Option<String> {
    let upper = code.to_ascii_uppercase();
    let idx = upper.find("HYPERLINK")?;
    let rest = code[idx + 9..].trim();
    let is_local = rest.starts_with("\\l") || rest.starts_with("\\L");
    let after = if is_local { rest[2..].trim() } else { rest };
    let target = if let Some(q) = after.strip_prefix('"') {
        q.split('"').next()?
    } else {
        after.split_whitespace().next()?
    };
    if target.is_empty() {
        return None;
    }
    if is_local {
        Some(format!("#{target}"))
    } else {
        Some(target.to_string())
    }
}

fn extract_picf_image(data_stream: &[u8], off: usize) -> Option<AssetBytes> {
    if off + 68 > data_stream.len() {
        return None;
    }
    let lcb = read_u32_le(data_stream, off).unwrap_or(0) as usize;
    let cb_hdr = usize::from(read_u16_le(data_stream, off + 4).unwrap_or(68));
    let end = off.saturating_add(lcb).min(data_stream.len());
    let start = off.saturating_add(cb_hdr).min(end);
    if start >= end {
        return None;
    }
    scan_officeart_blip(&data_stream[start..end])
}

fn extract_dgg_bstore_images(
    word_doc: &[u8],
    table: &[u8],
    fc_dgg: usize,
    lcb_dgg: usize,
) -> Vec<AssetBytes> {
    let mut out = Vec::new();
    if lcb_dgg < 8 || fc_dgg.saturating_add(lcb_dgg) > table.len() {
        return out;
    }
    let slice = &table[fc_dgg..fc_dgg + lcb_dgg];
    let mut pos = 0usize;
    while pos + 8 <= slice.len() {
        let ver_inst = read_u16_le(slice, pos).unwrap_or(0);
        let rec_type = read_u16_le(slice, pos + 2).unwrap_or(0);
        let rec_len = read_u32_le(slice, pos + 4).unwrap_or(0) as usize;
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(slice.len());
        if rec_type == 0xF007 && pos + 8 + 32 <= end {
            let fo_delay = read_u32_le(slice, pos + 8 + 28).unwrap_or(u32::MAX) as usize;
            if fo_delay < word_doc.len()
                && let Some(img) = scan_officeart_blip(
                    &word_doc[fo_delay..word_doc.len().min(fo_delay + 16 * 1024 * 1024)],
                )
            {
                out.push(img);
            }
        }
        if (ver_inst & 0x0F) == 0x0F {
            pos += 8;
        } else {
            pos = end.max(pos + 8);
        }
    }
    out
}

fn scan_officeart_blip(slice: &[u8]) -> Option<AssetBytes> {
    // Walk OfficeArt records looking for JPEG (0xF01D), PNG (0xF01E), DIB (0xF01F)
    let mut pos = 0usize;
    while pos + 8 <= slice.len() {
        let ver_inst = read_u16_le(slice, pos).unwrap_or(0);
        let rec_type = read_u16_le(slice, pos + 2).unwrap_or(0);
        let rec_len = read_u32_le(slice, pos + 4).unwrap_or(0) as usize;
        let end = pos
            .saturating_add(8)
            .saturating_add(rec_len)
            .min(slice.len());
        let body = &slice[pos + 8..end];
        let rec_inst = ver_inst >> 4;

        if (0xF01D..=0xF01F).contains(&rec_type) {
            let skip = if matches!(rec_inst, 0x46B | 0x6E3 | 0x6E1 | 0x7A9) {
                33
            } else {
                17
            };
            if skip < body.len() {
                let payload = &body[skip..];
                if rec_type == 0xF01F {
                    if let Some(bmp) = dib_to_bmp(payload) {
                        return Some(AssetBytes {
                            mime_type: "image/bmp".to_string(),
                            data: bmp,
                        });
                    }
                } else if let Some(mime) = sniff_image_mime(payload) {
                    return Some(AssetBytes {
                        mime_type: mime.to_string(),
                        data: payload.to_vec(),
                    });
                }
            }
        }

        if (ver_inst & 0x0F) == 0x0F {
            pos += 8;
        } else {
            pos = end.max(pos + 8);
        }
    }
    None
}

fn render_doc_table(rows: &mut Vec<Vec<String>>) -> String {
    let mut html = String::from("<table><tbody>");
    for row in rows.drain(..) {
        html.push_str("<tr>");
        for cell in row {
            html.push_str("<td>");
            html.push_str(&cell);
            html.push_str("</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn opens_synthetic_word97_doc_and_rejects_encrypted_doc() {
        let text = b"Bab Satu\rParagraf uji Word 97.\r";
        let mut word_doc = vec![0u8; 512];
        // FibBase
        word_doc[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
        word_doc[2..4].copy_from_slice(&193u16.to_le_bytes());
        word_doc[10..12].copy_from_slice(&0x0200u16.to_le_bytes()); // fWhichTblStm = 1Table
        // FibRgW: csw = 0
        word_doc[32..34].copy_from_slice(&0u16.to_le_bytes());
        // FibRgLw: cslw = 4, ccpText at index 3 (+12)
        word_doc[34..36].copy_from_slice(&4u16.to_le_bytes());
        word_doc[36 + 12..36 + 16].copy_from_slice(&(text.len() as u32).to_le_bytes());
        // FibRgFcLcb: 34 pairs (index 33 = Clx)
        let fc_lcb_pos = 36 + 16;
        word_doc[fc_lcb_pos..fc_lcb_pos + 2].copy_from_slice(&34u16.to_le_bytes());
        let text_fc = 400usize;
        word_doc[text_fc..text_fc + text.len()].copy_from_slice(text);

        // Build CLX in 1Table: 0x02 + lcb(16) + cp[0]=0, cp[1]=len + Pcd(fc=(text_fc*2)|0x40000000)
        let mut table = Vec::new();
        table.push(0x02);
        table.extend_from_slice(&16u32.to_le_bytes());
        table.extend_from_slice(&0u32.to_le_bytes());
        table.extend_from_slice(&(text.len() as u32).to_le_bytes());
        table.extend_from_slice(&0u16.to_le_bytes());
        let fc_encoded = ((text_fc as u32) * 2) | 0x4000_0000;
        table.extend_from_slice(&fc_encoded.to_le_bytes());
        table.extend_from_slice(&0u16.to_le_bytes());

        // Write Clx (pair 33) fc=0, lcb=table.len()
        let clx_entry = fc_lcb_pos + 2 + 33 * 8;
        word_doc[clx_entry..clx_entry + 4].copy_from_slice(&0u32.to_le_bytes());
        word_doc[clx_entry + 4..clx_entry + 8].copy_from_slice(&(table.len() as u32).to_le_bytes());

        let mut cfb_buf = Cursor::new(Vec::new());
        {
            let mut comp = cfb::CompoundFile::create(&mut cfb_buf).unwrap();
            comp.create_stream("/WordDocument")
                .unwrap()
                .write_all(&word_doc)
                .unwrap();
            comp.create_stream("/1Table")
                .unwrap()
                .write_all(&table)
                .unwrap();
        }

        let doc = BinaryDoc::from_bytes(cfb_buf.get_ref(), "Uji DOC".into()).expect("parse doc");
        let html = doc.section_htmls[0].clone();
        assert!(html.contains("Bab Satu") && html.contains("Paragraf uji Word 97."));

        // Encrypted check
        word_doc[10..12].copy_from_slice(&0x0300u16.to_le_bytes()); // fEncrypted | fWhichTblStm
        let mut enc_buf = Cursor::new(Vec::new());
        {
            let mut comp = cfb::CompoundFile::create(&mut enc_buf).unwrap();
            comp.create_stream("/WordDocument")
                .unwrap()
                .write_all(&word_doc)
                .unwrap();
        }
        let err = BinaryDoc::from_bytes(enc_buf.get_ref(), "Enc".into())
            .err()
            .expect("must fail encrypted");
        assert!(matches!(err, HareadError::EncryptedBook(_)));
    }
}
