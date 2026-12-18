//! Native pure-Rust Rich Text Format (`.rtf`) byte-level tokenizer & reflowable document engine.
//!
//! Key guarantees:
//! - Unified raw byte buffer decoded through `encoding_rs` (100% accurate UTF-8 `\ansicpg65001`,
//!   GB18030, Big5, Shift_JIS, Windows-125x — zero `"undefined"` corruption).
//! - Properly advances stream offset on `\binN`.
//! - Proper `\uN` (with UTF-16 surrogate pair handling) + `\ucN` skip count without un-skipping
//!   ignored destinations or resetting on formatting keywords.
//! - Full RTF table rendering (`\trowd`, `\intbl`, `\cell`, `\row`), `\field` preserving `\fldrslt`,
//!   `\shppict` vs `\nonshppict` image deduplication (`pngblip`, `jpegblip`, `dibitmap`->BMP),
//!   tolerant `\fonttbl`/`\colortbl`/`\stylesheet`/`\info`, and heading/outline TOC & chapters.

use std::{collections::HashMap, fs, path::Path};

use haread_models::{
    BookFormat, BookMetadata, HareadError, HareadResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    media_util::{dib_to_bmp, sniff_image_mime},
    sanitize::{escape_html, sanitize_book_html, strip_html_to_plain_text},
};

const MAX_RTF_DEPTH: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RtfDest {
    Body,
    Skip,
    Info,
    InfoField(InfoKind),
    FontTbl,
    ColorTbl,
    StyleSheet,
    Pict,
    Field,
    FldInst,
    FldRslt,
    BkmkStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InfoKind {
    Title,
    Author,
    Subject,
    Keywords,
    Comment,
}

#[derive(Debug, Clone)]
struct RtfState {
    dest: RtfDest,
    uc: usize,
    skip_ansi: usize,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    super_sub: i8, // 1 = sup, -1 = sub, 0 = normal
    font_id: i32,
    outline_lvl: Option<u8>,
    style_id: Option<i32>,
    in_table: bool,
    in_shppict: bool,
    rendered_shppict: bool,
    // Pict accumulator
    pict_kind: Option<PictKind>,
    pict_hex: String,
    pict_bin: Vec<u8>,
    // Field accumulator
    fld_inst: String,
    // Font table entry state
    ft_cur_id: Option<i32>,
    ft_cur_cp: Option<u32>,
    ft_cur_bytes: Vec<u8>,
    // Stylesheet entry state
    st_cur_id: Option<i32>,
    st_cur_outline: Option<u8>,
    st_cur_bytes: Vec<u8>,
    // Bookmark accumulator
    bkmk_name: String,
    // Info accumulator
    info_bytes: Vec<u8>,
    // Pending high surrogate for `\uN`
    high_surrogate: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PictKind {
    Png,
    Jpeg,
    Dib,
    Other,
}

impl Default for RtfState {
    fn default() -> Self {
        Self {
            dest: RtfDest::Body,
            uc: 1,
            skip_ansi: 0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            super_sub: 0,
            font_id: 0,
            outline_lvl: None,
            style_id: None,
            in_table: false,
            in_shppict: false,
            rendered_shppict: false,
            pict_kind: None,
            pict_hex: String::new(),
            pict_bin: Vec::new(),
            fld_inst: String::new(),
            ft_cur_id: None,
            ft_cur_cp: None,
            ft_cur_bytes: Vec::new(),
            st_cur_id: None,
            st_cur_outline: None,
            st_cur_bytes: Vec::new(),
            bkmk_name: String::new(),
            info_bytes: Vec::new(),
            high_surrogate: None,
        }
    }
}

#[derive(Debug, Clone)]
struct RtfBlock {
    html: String,
    heading_level: Option<u8>,
    heading_id: Option<String>,
    heading_label: Option<String>,
}

pub struct RtfDocument {
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
    assets: HashMap<String, AssetBytes>,
    cover_asset: Option<String>,
}

impl RtfDocument {
    pub fn open(path: &Path) -> HareadResult<Self> {
        let bytes = fs::read(path).map_err(|e| HareadError::IoError(e.to_string()))?;
        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled RTF")
            .to_string();
        Self::from_bytes(&bytes, fallback_title)
    }

    pub fn from_bytes(bytes: &[u8], fallback_title: String) -> HareadResult<Self> {
        let mut parser = RtfParser::new(bytes, fallback_title);
        parser.parse()?;
        Ok(parser.finish())
    }
}

impl BookDocument for RtfDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Rtf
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

    fn load_section_html(&self, index: usize) -> HareadResult<SectionPayload> {
        let html = self
            .section_htmls
            .get(index)
            .ok_or_else(|| HareadError::NotFound(format!("Section {index} out of bounds")))?;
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

    fn load_asset(&self, path: &str) -> HareadResult<AssetBytes> {
        let norm = path.trim_start_matches('/');
        self.assets
            .get(norm)
            .cloned()
            .ok_or_else(|| HareadError::NotFound(format!("Aset RTF tidak ditemukan: {norm}")))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> HareadResult<RenderedPage> {
        Err(HareadError::UnsupportedFormat(
            "RTF adalah dokumen reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> HareadResult<Option<AssetBytes>> {
        Ok(self
            .cover_asset
            .as_ref()
            .and_then(|k| self.assets.get(k).cloned()))
    }

    fn extract_plain_text(&self, section: usize) -> HareadResult<String> {
        let html = self
            .section_htmls
            .get(section)
            .ok_or_else(|| HareadError::NotFound(format!("Section {section} out of bounds")))?;
        Ok(strip_html_to_plain_text(html))
    }
}

struct RtfParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    stack: Vec<RtfState>,
    state: RtfState,
    default_cp: u32,
    fonts_cp: HashMap<i32, u32>,
    styles_heading: HashMap<i32, u8>,
    metadata: BookMetadata,
    pending_bytes: Vec<u8>,
    cur_para_html: String,
    cur_para_plain: String,
    cur_cell_html: String,
    cur_row_cells: Vec<String>,
    table_rows: Vec<Vec<String>>,
    blocks: Vec<RtfBlock>,
    assets: HashMap<String, AssetBytes>,
    cover_asset: Option<String>,
    heading_seq: usize,
    pending_star: bool,
    active_hyperlink: Option<String>,
}

impl<'a> RtfParser<'a> {
    fn new(bytes: &'a [u8], fallback_title: String) -> Self {
        Self {
            bytes,
            pos: 0,
            stack: Vec::with_capacity(16),
            state: RtfState::default(),
            default_cp: 1252,
            fonts_cp: HashMap::new(),
            styles_heading: HashMap::new(),
            metadata: BookMetadata {
                title: fallback_title,
                layout: LayoutMode::Reflowable,
                ..BookMetadata::default()
            },
            pending_bytes: Vec::new(),
            cur_para_html: String::new(),
            cur_para_plain: String::new(),
            cur_cell_html: String::new(),
            cur_row_cells: Vec::new(),
            table_rows: Vec::new(),
            blocks: Vec::new(),
            assets: HashMap::new(),
            cover_asset: None,
            heading_seq: 0,
            pending_star: false,
            active_hyperlink: None,
        }
    }

    fn current_cp(&self) -> u32 {
        self.fonts_cp
            .get(&self.state.font_id)
            .copied()
            .filter(|&cp| cp != 42 && cp != 0)
            .unwrap_or(self.default_cp)
    }

    fn flush_pending_bytes(&mut self) {
        if self.pending_bytes.is_empty() {
            return;
        }
        let cp = self.current_cp();
        let raw = std::mem::take(&mut self.pending_bytes);
        let decoded = decode_codepage(&raw, cp);
        self.emit_text_str(&decoded);
    }

    fn emit_text_str(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        match self.state.dest {
            RtfDest::Body | RtfDest::FldRslt => {
                let mut html = escape_html(text);
                if self.state.bold {
                    html = format!("<strong>{html}</strong>");
                }
                if self.state.italic {
                    html = format!("<em>{html}</em>");
                }
                if self.state.underline {
                    html = format!("<u>{html}</u>");
                }
                if self.state.strike {
                    html = format!("<del>{html}</del>");
                }
                if self.state.super_sub > 0 {
                    html = format!("<sup>{html}</sup>");
                } else if self.state.super_sub < 0 {
                    html = format!("<sub>{html}</sub>");
                }
                self.cur_para_html.push_str(&html);
                self.cur_para_plain.push_str(text);
            }
            RtfDest::FldInst => self.state.fld_inst.push_str(text),
            RtfDest::BkmkStart => self.state.bkmk_name.push_str(text),
            _ => {}
        }
    }

    fn flush_table_if_open(&mut self) {
        if !self.cur_row_cells.is_empty() {
            let row = std::mem::take(&mut self.cur_row_cells);
            self.table_rows.push(row);
        }
        if self.table_rows.is_empty() {
            return;
        }
        let mut html = String::from("<table><tbody>");
        for row in self.table_rows.drain(..) {
            html.push_str("<tr>");
            for cell in row {
                html.push_str("<td>");
                html.push_str(&cell);
                html.push_str("</td>");
            }
            html.push_str("</tr>");
        }
        html.push_str("</tbody></table>");
        self.blocks.push(RtfBlock {
            html,
            heading_level: None,
            heading_id: None,
            heading_label: None,
        });
    }

    fn flush_paragraph(&mut self) {
        self.flush_pending_bytes();
        let content = self.cur_para_html.trim().to_string();
        let plain = self.cur_para_plain.trim().to_string();
        self.cur_para_html.clear();
        self.cur_para_plain.clear();

        if self.state.in_table {
            if !content.is_empty() {
                self.cur_cell_html.push_str(&format!("<p>{content}</p>"));
            }
            return;
        }

        self.flush_table_if_open();
        if content.is_empty() {
            return;
        }

        let heading_lvl = self.state.outline_lvl.or_else(|| {
            self.state
                .style_id
                .and_then(|sid| self.styles_heading.get(&sid).copied())
        });

        if let Some(lvl) = heading_lvl {
            let lvl = lvl.clamp(1, 6);
            self.heading_seq += 1;
            let id = format!("rtf-h-{}", self.heading_seq);
            self.blocks.push(RtfBlock {
                html: format!(r#"<h{lvl} id="{id}">{content}</h{lvl}>"#),
                heading_level: Some(lvl),
                heading_id: Some(id),
                heading_label: (!plain.is_empty()).then_some(plain),
            });
        } else {
            self.blocks.push(RtfBlock {
                html: format!("<p>{content}</p>"),
                heading_level: None,
                heading_id: None,
                heading_label: None,
            });
        }
    }

    fn parse(&mut self) -> HareadResult<()> {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        if !self.bytes[self.pos..].starts_with(b"{\\rtf") {
            return Err(HareadError::ParseError(
                "Header RTF ({\\rtf) tidak valid".to_string(),
            ));
        }

        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match b {
                b'{' => {
                    self.flush_pending_bytes();
                    self.pos += 1;
                    self.pending_star = false;
                    if self.stack.len() < MAX_RTF_DEPTH {
                        self.stack.push(self.state.clone());
                    }
                    // Reset group-local accumulators
                    self.state.pict_hex.clear();
                    self.state.pict_bin.clear();
                    self.state.bkmk_name.clear();
                    self.state.info_bytes.clear();
                    self.state.fld_inst.clear();
                }
                b'}' => {
                    self.flush_pending_bytes();
                    self.pos += 1;
                    self.pending_star = false;
                    self.on_group_close();
                    if let Some(parent) = self.stack.pop() {
                        let rendered_shppict = self.state.rendered_shppict;
                        self.state = parent;
                        if rendered_shppict {
                            self.state.rendered_shppict = true;
                        }
                    }
                }
                b'\r' | b'\n' => {
                    self.pos += 1;
                }
                b'\\' => {
                    self.pos += 1;
                    self.parse_escape();
                }
                _ => {
                    self.pos += 1;
                    self.handle_raw_byte(b);
                }
            }
        }
        self.flush_paragraph();
        self.flush_table_if_open();
        Ok(())
    }

    fn on_group_close(&mut self) {
        match self.state.dest {
            RtfDest::FontTbl => {
                self.commit_font_entry();
            }
            RtfDest::StyleSheet => {
                self.commit_style_entry();
            }
            RtfDest::InfoField(kind) => {
                let txt = decode_codepage(&self.state.info_bytes, self.default_cp)
                    .trim()
                    .to_string();
                if !txt.is_empty() {
                    match kind {
                        InfoKind::Title => self.metadata.title = txt,
                        InfoKind::Author => self.metadata.author = txt,
                        InfoKind::Subject => self.metadata.subject = Some(txt),
                        InfoKind::Keywords if self.metadata.subject.is_none() => {
                            self.metadata.subject = Some(txt);
                        }
                        InfoKind::Comment => self.metadata.description = Some(txt),
                        _ => {}
                    }
                }
            }
            RtfDest::BkmkStart => {
                let name = self.state.bkmk_name.trim().to_string();
                if !name.is_empty() && !name.starts_with('_') {
                    self.cur_para_html
                        .push_str(&format!(r#"<span id="{}"></span>"#, escape_html(&name)));
                }
            }
            RtfDest::FldInst => {
                let inst = self.state.fld_inst.trim().to_string();
                if let Some(href) = extract_rtf_hyperlink(&inst) {
                    self.active_hyperlink = Some(href);
                }
            }
            RtfDest::FldRslt => {
                if self.active_hyperlink.take().is_some() {
                    self.cur_para_html.push_str("</a>");
                }
            }
            RtfDest::Pict => {
                self.commit_picture();
            }
            _ => {}
        }
    }

    fn commit_font_entry(&mut self) {
        if let Some(id) = self.state.ft_cur_id.take()
            && let Some(cp) = self.state.ft_cur_cp.take()
        {
            self.fonts_cp.insert(id, cp);
        }
        self.state.ft_cur_bytes.clear();
    }

    fn commit_style_entry(&mut self) {
        if let Some(id) = self.state.st_cur_id.take() {
            let name = decode_codepage(&self.state.st_cur_bytes, self.default_cp)
                .trim_matches(|c: char| c.is_whitespace() || c == ';')
                .to_string();
            let lvl = self
                .state
                .st_cur_outline
                .take()
                .or_else(|| super::docx::heading_level_from_name_pub(&name));
            if let Some(l) = lvl {
                self.styles_heading.insert(id, l);
            }
        }
        self.state.st_cur_bytes.clear();
    }

    fn commit_picture(&mut self) {
        let raw = if !self.state.pict_bin.is_empty() {
            std::mem::take(&mut self.state.pict_bin)
        } else {
            decode_hex_ignoring_ws(&self.state.pict_hex)
        };
        if raw.is_empty() {
            return;
        }
        let (data, ext, mime) = match self.state.pict_kind {
            Some(PictKind::Png) => (raw, "png", "image/png"),
            Some(PictKind::Jpeg) => (raw, "jpg", "image/jpeg"),
            Some(PictKind::Dib) => {
                if let Some(bmp) = dib_to_bmp(&raw) {
                    (bmp, "bmp", "image/bmp")
                } else {
                    return;
                }
            }
            _ => {
                if let Some(m) = sniff_image_mime(&raw) {
                    let ext = match m {
                        "image/png" => "png",
                        "image/jpeg" => "jpg",
                        "image/gif" => "gif",
                        "image/bmp" => "bmp",
                        _ => "bin",
                    };
                    (raw, ext, m)
                } else {
                    return;
                }
            }
        };

        let idx = self.assets.len();
        let key = format!("img/pict-{idx:04}.{ext}");
        self.assets.insert(
            key.clone(),
            AssetBytes {
                mime_type: mime.to_string(),
                data,
            },
        );
        if self.cover_asset.is_none() {
            self.cover_asset = Some(key.clone());
        }
        self.cur_para_html
            .push_str(&format!(r#"<img src="{key}" alt="" />"#));
        if self.state.in_shppict {
            self.state.rendered_shppict = true;
        }
    }

    fn handle_raw_byte(&mut self, b: u8) {
        if self.state.dest == RtfDest::Skip {
            return;
        }
        if self.state.skip_ansi > 0 {
            self.state.skip_ansi -= 1;
            return;
        }
        match self.state.dest {
            RtfDest::Body | RtfDest::FldRslt | RtfDest::FldInst | RtfDest::BkmkStart => {
                self.pending_bytes.push(b);
            }
            RtfDest::InfoField(_) => self.state.info_bytes.push(b),
            RtfDest::FontTbl => {
                if b == b';' {
                    self.commit_font_entry();
                } else {
                    self.state.ft_cur_bytes.push(b);
                }
            }
            RtfDest::StyleSheet => {
                if b == b';' {
                    self.commit_style_entry();
                } else {
                    self.state.st_cur_bytes.push(b);
                }
            }
            RtfDest::Pict if b.is_ascii_hexdigit() => {
                self.state.pict_hex.push(b as char);
            }
            _ => {}
        }
    }

    fn parse_escape(&mut self) {
        if self.pos >= self.bytes.len() {
            return;
        }
        let b = self.bytes[self.pos];
        if !b.is_ascii_alphabetic() {
            self.pos += 1;
            match b {
                b'*' => {
                    self.pending_star = true;
                }
                b'\'' => {
                    if self.pos + 2 <= self.bytes.len()
                        && let (Some(h1), Some(h2)) = (
                            hex_val(self.bytes[self.pos]),
                            hex_val(self.bytes[self.pos + 1]),
                        )
                    {
                        self.pos += 2;
                        let byte = (h1 << 4) | h2;
                        self.handle_raw_byte(byte);
                    }
                }
                b'\\' | b'{' | b'}' => self.handle_raw_byte(b),
                b'~' => {
                    self.flush_pending_bytes();
                    if self.state.skip_ansi > 0 {
                        self.state.skip_ansi -= 1;
                    } else {
                        self.emit_text_str("\u{00A0}");
                    }
                }
                b'_' => {
                    self.flush_pending_bytes();
                    if self.state.skip_ansi > 0 {
                        self.state.skip_ansi -= 1;
                    } else {
                        self.emit_text_str("\u{2011}");
                    }
                }
                b'-' => {
                    self.flush_pending_bytes();
                    if self.state.skip_ansi > 0 {
                        self.state.skip_ansi -= 1;
                    } else {
                        self.emit_text_str("\u{00AD}");
                    }
                }
                b'\r' => {
                    if self.bytes.get(self.pos) == Some(&b'\n') {
                        self.pos += 1;
                    }
                    if matches!(self.state.dest, RtfDest::Body | RtfDest::FldRslt) {
                        self.flush_paragraph();
                    }
                }
                b'\n' => {
                    if matches!(self.state.dest, RtfDest::Body | RtfDest::FldRslt) {
                        self.flush_paragraph();
                    }
                }
                _ => {}
            }
            return;
        }

        // Parse ASCII control word (up to 32 letters) + optional signed parameter
        let word_start = self.pos;
        while self.pos < self.bytes.len()
            && self.bytes[self.pos].is_ascii_alphabetic()
            && self.pos - word_start < 32
        {
            self.pos += 1;
        }
        let word = std::str::from_utf8(&self.bytes[word_start..self.pos])
            .unwrap_or("")
            .to_string();

        let mut param: Option<i64> = None;
        if self.pos < self.bytes.len() {
            let neg = self.bytes[self.pos] == b'-'
                && self.bytes.get(self.pos + 1).is_some_and(u8::is_ascii_digit);
            if neg {
                self.pos += 1;
            }
            let num_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos > num_start
                && let Ok(v) = std::str::from_utf8(&self.bytes[num_start..self.pos])
                    .unwrap_or("0")
                    .parse::<i64>()
            {
                param = Some(if neg { -v } else { v });
            }
        }
        // Optional single space delimiter
        if self.bytes.get(self.pos) == Some(&b' ') {
            self.pos += 1;
        }

        self.handle_control_word(&word, param);
    }

    fn handle_control_word(&mut self, word: &str, param: Option<i64>) {
        // Handle `\binN` FIRST — MUST advance `self.pos += n`!
        if word == "bin" {
            let n = usize::try_from(param.unwrap_or(0).max(0)).unwrap_or(0);
            let end = self.pos.saturating_add(n).min(self.bytes.len());
            if self.state.dest == RtfDest::Pict {
                self.state
                    .pict_bin
                    .extend_from_slice(&self.bytes[self.pos..end]);
            }
            self.pos = end;
            if self.state.skip_ansi > 0 {
                self.state.skip_ansi -= 1;
            }
            return;
        }

        let was_star = std::mem::take(&mut self.pending_star);

        // If already in a skipped destination, stay skipped (even on `\uc`!)
        if self.state.dest == RtfDest::Skip {
            return;
        }

        // Destination switches
        match word {
            "fonttbl" => {
                self.state.dest = RtfDest::FontTbl;
                return;
            }
            "colortbl" => {
                self.state.dest = RtfDest::ColorTbl;
                return;
            }
            "stylesheet" => {
                self.state.dest = RtfDest::StyleSheet;
                return;
            }
            "info" => {
                self.state.dest = RtfDest::Info;
                return;
            }
            "title" if self.state.dest == RtfDest::Info => {
                self.state.dest = RtfDest::InfoField(InfoKind::Title);
                return;
            }
            "author" if self.state.dest == RtfDest::Info => {
                self.state.dest = RtfDest::InfoField(InfoKind::Author);
                return;
            }
            "subject" if self.state.dest == RtfDest::Info => {
                self.state.dest = RtfDest::InfoField(InfoKind::Subject);
                return;
            }
            "keywords" if self.state.dest == RtfDest::Info => {
                self.state.dest = RtfDest::InfoField(InfoKind::Keywords);
                return;
            }
            "doccomm" if self.state.dest == RtfDest::Info => {
                self.state.dest = RtfDest::InfoField(InfoKind::Comment);
                return;
            }
            "shppict" => {
                self.state.in_shppict = true;
                return;
            }
            "nonshppict" => {
                if self.state.rendered_shppict {
                    self.state.dest = RtfDest::Skip;
                }
                return;
            }
            "pict" => {
                self.flush_pending_bytes();
                self.state.dest = RtfDest::Pict;
                self.state.pict_kind = None;
                return;
            }
            "field" => {
                self.flush_pending_bytes();
                self.state.dest = RtfDest::Field;
                return;
            }
            "fldinst" => {
                self.state.dest = RtfDest::FldInst;
                return;
            }
            "fldrslt" => {
                self.state.dest = RtfDest::FldRslt;
                if let Some(ref href) = self.active_hyperlink {
                    self.cur_para_html
                        .push_str(&format!(r#"<a href="{}">"#, escape_html(href)));
                }
                return;
            }
            "bkmkstart" => {
                self.state.dest = RtfDest::BkmkStart;
                return;
            }
            "header" | "headerl" | "headerr" | "headerf" | "footer" | "footerl" | "footerr"
            | "footerf" | "listtable" | "listoverridetable" | "revtbl" | "rsidtbl"
            | "themedata" | "colorschememapping" | "latentstyles" | "datastore" | "xmlnstbl"
            | "mmathPr" | "objdata" | "objclass" | "bkmkend" | "xe" | "tc" | "rxe" | "txe"
            | "private1" | "generator" | "panose" | "falt" | "fname" | "fontemb" | "datafield"
            | "fldpriv" | "atnid" | "atnauthor" | "annotation" | "shpinst" | "sp" | "sn" | "sv"
            | "ftnsep" | "ftnsepc" | "aftnsep" | "aftnsepc" | "listtext" | "pntext" => {
                self.state.dest = RtfDest::Skip;
                return;
            }
            "ud" => return,
            _ if was_star => {
                self.state.dest = RtfDest::Skip;
                return;
            }
            _ => {}
        }

        // Destination-specific control words
        match self.state.dest {
            RtfDest::FontTbl => {
                match word {
                    "f" => self.state.ft_cur_id = param.map(|v| v as i32),
                    "fcharset" => {
                        if let Some(cs) = param.and_then(fcharset_to_codepage) {
                            self.state.ft_cur_cp = Some(cs);
                        }
                    }
                    "cpg" => {
                        if let Some(cp) = param.and_then(|v| u32::try_from(v).ok()) {
                            self.state.ft_cur_cp = Some(cp);
                        }
                    }
                    _ => {}
                }
                return;
            }
            RtfDest::StyleSheet => {
                match word {
                    "s" => self.state.st_cur_id = param.map(|v| v as i32),
                    "outlinelevel" => {
                        if let Some(v) = param
                            && (0..=5).contains(&v)
                        {
                            self.state.st_cur_outline = Some((v + 1) as u8);
                        }
                    }
                    _ => {}
                }
                return;
            }
            RtfDest::Pict => {
                match word {
                    "pngblip" => self.state.pict_kind = Some(PictKind::Png),
                    "jpegblip" => self.state.pict_kind = Some(PictKind::Jpeg),
                    "dibitmap" | "wbitmap" => self.state.pict_kind = Some(PictKind::Dib),
                    "wmetafile" | "emfblip" if self.state.pict_kind.is_none() => {
                        self.state.pict_kind = Some(PictKind::Other);
                    }
                    _ => {}
                }
                return;
            }
            RtfDest::ColorTbl | RtfDest::Info => return,
            _ => {}
        }

        // Body & FldRslt control words
        match word {
            "ansicpg" => {
                if let Some(cp) = param.and_then(|v| u32::try_from(v).ok()) {
                    self.default_cp = cp;
                }
            }
            "ansi" => self.default_cp = 1252,
            "mac" => self.default_cp = 10000,
            "pc" => self.default_cp = 437,
            "pca" => self.default_cp = 850,
            "uc" => {
                self.state.uc = usize::try_from(param.unwrap_or(1).max(0)).unwrap_or(1);
            }
            "u" => {
                self.flush_pending_bytes();
                let raw_n = param.unwrap_or(0);
                if raw_n > 0xFFFF
                    && let Ok(cp) = u32::try_from(raw_n)
                    && let Some(ch) = char::from_u32(cp)
                {
                    self.state.high_surrogate = None;
                    self.emit_text_str(&ch.to_string());
                    self.state.skip_ansi = self.state.uc;
                    return;
                }
                let code_u16 = if raw_n < 0 {
                    (raw_n + 65536) as u16
                } else {
                    (raw_n & 0xFFFF) as u16
                };
                if (0xD800..=0xDBFF).contains(&code_u16) {
                    self.state.high_surrogate = Some(code_u16);
                } else if (0xDC00..=0xDFFF).contains(&code_u16)
                    && let Some(hi) = self.state.high_surrogate.take()
                {
                    let cp =
                        0x10000 + ((u32::from(hi - 0xD800) << 10) | u32::from(code_u16 - 0xDC00));
                    if let Some(ch) = char::from_u32(cp) {
                        self.emit_text_str(&ch.to_string());
                    }
                } else {
                    self.state.high_surrogate = None;
                    if let Some(ch) = char::from_u32(u32::from(code_u16)) {
                        self.emit_text_str(&ch.to_string());
                    }
                }
                self.state.skip_ansi = self.state.uc;
            }
            "f" => {
                self.flush_pending_bytes();
                if let Some(fid) = param {
                    self.state.font_id = fid as i32;
                }
            }
            "b" => {
                self.flush_pending_bytes();
                self.state.bold = param != Some(0);
            }
            "i" => {
                self.flush_pending_bytes();
                self.state.italic = param != Some(0);
            }
            "ul" => {
                self.flush_pending_bytes();
                self.state.underline = param != Some(0);
            }
            "ulnone" => {
                self.flush_pending_bytes();
                self.state.underline = false;
            }
            "strike" | "striked" => {
                self.flush_pending_bytes();
                self.state.strike = param != Some(0);
            }
            "super" => {
                self.flush_pending_bytes();
                self.state.super_sub = 1;
            }
            "sub" => {
                self.flush_pending_bytes();
                self.state.super_sub = -1;
            }
            "nosupersub" => {
                self.flush_pending_bytes();
                self.state.super_sub = 0;
            }
            "plain" => {
                self.flush_pending_bytes();
                self.state.bold = false;
                self.state.italic = false;
                self.state.underline = false;
                self.state.strike = false;
                self.state.super_sub = 0;
            }
            "pard" => {
                self.state.in_table = false;
                self.state.outline_lvl = None;
                self.state.style_id = None;
            }
            "s" => {
                self.state.style_id = param.map(|v| v as i32);
            }
            "outlinelevel" => {
                if let Some(v) = param
                    && (0..=5).contains(&v)
                {
                    self.state.outline_lvl = Some((v + 1) as u8);
                }
            }
            "intbl" => {
                self.state.in_table = true;
            }
            "trowd" => {
                self.state.in_table = true;
            }
            "cell" | "nestcell" => {
                self.flush_pending_bytes();
                let rem = self.cur_para_html.trim().to_string();
                self.cur_para_html.clear();
                self.cur_para_plain.clear();
                if !rem.is_empty() {
                    self.cur_cell_html.push_str(&format!("<p>{rem}</p>"));
                }
                self.cur_row_cells
                    .push(std::mem::take(&mut self.cur_cell_html));
            }
            "row" | "nestrow" => {
                if !self.cur_row_cells.is_empty() {
                    self.table_rows
                        .push(std::mem::take(&mut self.cur_row_cells));
                }
            }
            "par" | "page" | "sect" => {
                self.flush_paragraph();
            }
            "line" => {
                self.flush_pending_bytes();
                self.cur_para_html.push_str("<br />");
                self.cur_para_plain.push('\n');
            }
            "tab" => {
                self.flush_pending_bytes();
                self.emit_text_str("    ");
            }
            "emdash" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{2014}");
            }
            "endash" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{2013}");
            }
            "lquote" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{2018}");
            }
            "rquote" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{2019}");
            }
            "ldblquote" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{201C}");
            }
            "rdblquote" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{201D}");
            }
            "bullet" => {
                self.flush_pending_bytes();
                self.emit_text_str("\u{2022}");
            }
            _ => {}
        }
    }

    fn finish(mut self) -> RtfDocument {
        let min_lvl = self.blocks.iter().filter_map(|b| b.heading_level).min();
        let mut sections = Vec::new();
        let mut section_htmls = Vec::new();
        let mut toc = Vec::new();
        let mut cur_html = String::new();
        let mut cur_title: Option<String> = None;

        let flush_sec = |sections: &mut Vec<SectionInfo>,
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
                id: format!("rtf-sec-{idx}"),
                href: format!("sec-{idx:05}.html"),
                title: cur_title
                    .take()
                    .or_else(|| Some(format!("Bagian {}", idx + 1))),
                byte_size: clean.len() as u64,
            });
            section_htmls.push(clean);
            cur_html.clear();
        };

        for blk in &self.blocks {
            let split_heading = min_lvl
                .is_some_and(|m| blk.heading_level == Some(m) && !cur_html.trim().is_empty());
            let split_size = min_lvl.is_none() && cur_html.len() >= 36_000;
            if split_heading || split_size {
                flush_sec(
                    &mut sections,
                    &mut section_htmls,
                    &mut cur_html,
                    &mut cur_title,
                );
            }
            let sec_idx = sections.len();
            if let (Some(hid), Some(label)) = (&blk.heading_id, &blk.heading_label) {
                if cur_title.is_none() {
                    cur_title = Some(label.clone());
                }
                toc.push(TocNode {
                    id: hid.clone(),
                    label: label.clone(),
                    href: format!("sec-{sec_idx:05}.html#{hid}"),
                    section_index: Some(sec_idx),
                    children: Vec::new(),
                });
            }
            cur_html.push_str(&blk.html);
            cur_html.push('\n');
        }
        flush_sec(
            &mut sections,
            &mut section_htmls,
            &mut cur_html,
            &mut cur_title,
        );

        if sections.is_empty() {
            sections.push(SectionInfo {
                index: 0,
                id: "rtf-sec-0".to_string(),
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

        self.metadata.page_count = u32::try_from(sections.len()).unwrap_or(0);
        RtfDocument {
            metadata: self.metadata,
            toc,
            sections,
            section_htmls,
            assets: self.assets,
            cover_asset: self.cover_asset,
        }
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_ignoring_ws(hex: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(hex.len() / 2);
    let mut hi: Option<u8> = None;
    for b in hex.bytes() {
        let Some(v) = hex_val(b) else {
            continue;
        };
        if let Some(h) = hi.take() {
            out.push((h << 4) | v);
        } else {
            hi = Some(v);
        }
    }
    out
}

fn extract_rtf_hyperlink(inst: &str) -> Option<String> {
    let upper = inst.to_ascii_uppercase();
    let idx = upper.find("HYPERLINK")?;
    let rest = inst[idx + 9..].trim();
    let is_local = rest.starts_with("\\l") || rest.starts_with("\\L");
    let after = if is_local { rest[2..].trim() } else { rest };
    let target = if let Some(quoted) = after.strip_prefix('"') {
        quoted.split('"').next()?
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

fn fcharset_to_codepage(charset: i64) -> Option<u32> {
    let cp = match charset {
        0 => 1252,
        2 => 42,
        77 => 10000,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        255 => 850,
        _ => return None,
    };
    Some(cp)
}

fn decode_codepage(bytes: &[u8], cp: u32) -> String {
    let enc: &'static encoding_rs::Encoding = match cp {
        65001 => encoding_rs::UTF_8,
        932 => encoding_rs::SHIFT_JIS,
        936 | 54936 => encoding_rs::GB18030,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        874 => encoding_rs::WINDOWS_874,
        1250 => encoding_rs::WINDOWS_1250,
        1251 => encoding_rs::WINDOWS_1251,
        1252 => encoding_rs::WINDOWS_1252,
        1253 => encoding_rs::WINDOWS_1253,
        1254 => encoding_rs::WINDOWS_1254,
        1255 => encoding_rs::WINDOWS_1255,
        1256 => encoding_rs::WINDOWS_1256,
        1257 => encoding_rs::WINDOWS_1257,
        1258 => encoding_rs::WINDOWS_1258,
        10000 => encoding_rs::MACINTOSH,
        _ => encoding_rs::WINDOWS_1252,
    };
    enc.decode_without_bom_handling(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_cjk_bin_skip_tables_and_metadata() {
        let rtf = br#"{\rtf1\ansi\ansicpg65001{\info{\title Uji RTF}{\author Sari}}{\*\ignored \uc1 sampah tersembunyi}\outlinelevel0 Judul Bab\par\pard Halo \'e4\'b8\'ad\'e6\'96\'87 \u128512? \b tebal\b0\par \trowd\intbl Sel1\cell Sel2\cell\row}"#;
        let doc = RtfDocument::from_bytes(rtf, "fallback".into()).expect("parse rtf");
        assert_eq!(doc.metadata().title, "Uji RTF");
        assert_eq!(doc.metadata().author, "Sari");
        let html = doc.load_section_html(0).unwrap().html;
        assert!(html.contains("Judul Bab"));
        assert!(html.contains("中文"));
        assert!(html.contains('😀'));
        assert!(!html.contains("undefined"));
        assert!(!html.contains("sampah tersembunyi"));
        assert!(html.contains("<strong>tebal</strong>"));
        assert!(html.contains("<table>") && html.contains("Sel1") && html.contains("Sel2"));
    }
}
