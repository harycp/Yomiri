//! Native Rust FictionBook 2 (`.fb2`) XML document engine with embedded base64 cover & image support.

use std::{collections::HashMap, fs, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use yomiri_models::{
    BookFormat, BookMetadata, LayoutMode, SectionInfo, TocNode, YomiriError, YomiriResult,
};
use yomiri_xml::{Reader, events::Event};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    sanitize::{decode_text_auto, escape_html, guess_mime_type, strip_html_to_plain_text},
};

pub struct Fb2Document {
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
    binaries: HashMap<String, AssetBytes>,
    cover_binary_id: Option<String>,
}

impl Fb2Document {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let raw_bytes = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let (xml, charset) = decode_text_auto(&raw_bytes);

        let mut reader = Reader::new(&xml);

        let mut title = String::new();
        let mut author_first = String::new();
        let mut author_last = String::new();
        let mut language: Option<String> = None;
        let mut annotation = String::new();
        let mut cover_binary_id: Option<String> = None;

        let mut in_title_info = false;
        let mut in_author = false;
        let mut in_annotation = false;
        let mut in_coverpage = false;
        let mut in_body = false;
        let mut in_section_title = false;
        let mut section_depth = 0usize;

        let mut current_tag = String::new();
        let mut current_binary_id: Option<(String, String)> = None;
        let mut current_binary_b64 = String::new();
        let mut binaries: HashMap<String, AssetBytes> = HashMap::new();

        let mut chapters: Vec<(String, String)> = Vec::new();
        let mut cur_chapter_title = String::new();
        let mut cur_chapter_html = String::new();

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                    match tag.as_str() {
                        "title-info" => in_title_info = true,
                        "author" if in_title_info => in_author = true,
                        "annotation" if in_title_info => in_annotation = true,
                        "coverpage" if in_title_info => in_coverpage = true,
                        "body" => in_body = true,
                        "section" if in_body => {
                            section_depth += 1;
                            if section_depth == 1 {
                                cur_chapter_title.clear();
                                cur_chapter_html.clear();
                            }
                        }
                        "title" if in_body && section_depth >= 1 => {
                            in_section_title = true;
                        }
                        "p" if in_body && !in_section_title => cur_chapter_html.push_str("<p>"),
                        "emphasis" if in_body => cur_chapter_html.push_str("<em>"),
                        "strong" if in_body => cur_chapter_html.push_str("<strong>"),
                        "epigraph" | "cite" if in_body => {
                            cur_chapter_html.push_str("<blockquote>");
                        }
                        "subtitle" if in_body => cur_chapter_html.push_str("<h3>"),
                        "binary" => {
                            let mut id = None;
                            let mut ctype = "image/jpeg".to_string();
                            for attr in e.attributes().flatten() {
                                let k = local_name(attr.key.as_ref()).to_ascii_lowercase();
                                if let Ok(v) =
                                    attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                                {
                                    if k == "id" {
                                        id = Some(v.to_string());
                                    } else if k == "content-type" {
                                        ctype = v.to_string();
                                    }
                                }
                            }
                            current_binary_id = id.map(|i| (i, ctype));
                            current_binary_b64.clear();
                        }
                        _ => {}
                    }
                    current_tag = tag;
                }
                Ok(Event::Empty(e)) => {
                    let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                    if tag == "image" {
                        let href = e.attributes().flatten().find_map(|attr| {
                            if local_name(attr.key.as_ref()).eq_ignore_ascii_case("href") {
                                attr.normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                                    .ok()
                                    .map(|v| v.trim_start_matches('#').to_string())
                            } else {
                                None
                            }
                        });
                        if let Some(bin_id) = href {
                            if in_coverpage && cover_binary_id.is_none() {
                                cover_binary_id = Some(bin_id);
                            } else if in_body {
                                cur_chapter_html.push_str(&format!(
                                    r#"<figure><img src="{}" alt=""/></figure>"#,
                                    escape_html(&bin_id)
                                ));
                            }
                        }
                    } else if tag == "empty-line" && in_body {
                        cur_chapter_html.push_str("<hr/>");
                    }
                }
                Ok(Event::Text(e)) => {
                    if let Ok(txt) = yomiri_xml::unescape(&e) {
                        if current_binary_id.is_some() {
                            current_binary_b64.push_str(txt.trim());
                        } else if in_title_info {
                            let t = txt.trim();
                            if !t.is_empty() {
                                match current_tag.as_str() {
                                    "book-title" if title.is_empty() => title = t.to_string(),
                                    "first-name" if in_author && author_first.is_empty() => {
                                        author_first = t.to_string();
                                    }
                                    "last-name" if in_author && author_last.is_empty() => {
                                        author_last = t.to_string();
                                    }
                                    "lang" if language.is_none() => language = Some(t.to_string()),
                                    _ if in_annotation => {
                                        if !annotation.is_empty() {
                                            annotation.push(' ');
                                        }
                                        annotation.push_str(t);
                                    }
                                    _ => {}
                                }
                            }
                        } else if in_body {
                            if in_section_title {
                                let t = txt.trim();
                                if !t.is_empty() {
                                    if !cur_chapter_title.is_empty() {
                                        cur_chapter_title.push(' ');
                                    }
                                    cur_chapter_title.push_str(t);
                                }
                            } else {
                                cur_chapter_html.push_str(&escape_html(&txt));
                            }
                        }
                    }
                }
                Ok(Event::End(e)) => {
                    let tag = local_name(e.name().as_ref()).to_ascii_lowercase();
                    match tag.as_str() {
                        "title-info" => in_title_info = false,
                        "author" => in_author = false,
                        "annotation" => in_annotation = false,
                        "coverpage" => in_coverpage = false,
                        "body" => in_body = false,
                        "title" if in_body && in_section_title => {
                            in_section_title = false;
                            if !cur_chapter_title.is_empty() {
                                cur_chapter_html.push_str(&format!(
                                    "<h2>{}</h2>\n",
                                    escape_html(&cur_chapter_title)
                                ));
                            }
                        }
                        "p" if in_body && !in_section_title => cur_chapter_html.push_str("</p>\n"),
                        "emphasis" if in_body => cur_chapter_html.push_str("</em>"),
                        "strong" if in_body => cur_chapter_html.push_str("</strong>"),
                        "epigraph" | "cite" if in_body => {
                            cur_chapter_html.push_str("</blockquote>\n");
                        }
                        "subtitle" if in_body => cur_chapter_html.push_str("</h3>\n"),
                        "section" if in_body && section_depth > 0 => {
                            section_depth -= 1;
                            if section_depth == 0 {
                                let heading = if cur_chapter_title.is_empty() {
                                    format!("Section {}", chapters.len() + 1)
                                } else {
                                    cur_chapter_title.clone()
                                };
                                chapters.push((heading, std::mem::take(&mut cur_chapter_html)));
                                cur_chapter_title.clear();
                            }
                        }
                        "binary" => {
                            if let Some((bin_id, mime)) = current_binary_id.take() {
                                let compact: String = current_binary_b64
                                    .chars()
                                    .filter(|c| !c.is_whitespace())
                                    .collect();
                                if let Ok(data) = BASE64_STANDARD.decode(compact) {
                                    let mime_type = if mime.is_empty() {
                                        guess_mime_type(&bin_id).to_string()
                                    } else {
                                        mime
                                    };
                                    binaries.insert(bin_id, AssetBytes { mime_type, data });
                                }
                                current_binary_b64.clear();
                            }
                        }
                        _ => {}
                    }
                    current_tag.clear();
                }
                Ok(Event::Eof) => break,
                Err(err) => {
                    return Err(YomiriError::ParseError(format!("FB2 XML error: {err}")));
                }
                _ => {}
            }
        }

        if title.is_empty() {
            title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled FB2")
                .to_string();
        }
        if chapters.is_empty() {
            chapters.push((title.clone(), "<p>(Empty FB2 document)</p>".to_string()));
        }

        let author = format!("{author_first} {author_last}").trim().to_string();
        let mut sections = Vec::with_capacity(chapters.len());
        let mut toc = Vec::with_capacity(chapters.len());
        let mut section_htmls = Vec::with_capacity(chapters.len());

        for (idx, (heading, html)) in chapters.into_iter().enumerate() {
            let href = format!("section-{idx}.html");
            sections.push(SectionInfo {
                index: idx,
                id: format!("fb2-{idx}"),
                href: href.clone(),
                title: Some(heading.clone()),
                byte_size: html.len() as u64,
            });
            toc.push(TocNode {
                id: format!("fb2-toc-{idx}"),
                label: heading,
                href,
                section_index: Some(idx),
                children: Vec::new(),
            });
            section_htmls.push(html);
        }

        let metadata = BookMetadata {
            title,
            author,
            description: if annotation.is_empty() {
                None
            } else {
                Some(annotation)
            },
            language,
            charset: Some(charset),
            page_count: u32::try_from(sections.len()).unwrap_or(1),
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };

        Ok(Self {
            metadata,
            toc,
            sections,
            section_htmls,
            binaries,
            cover_binary_id,
        })
    }
}

impl BookDocument for Fb2Document {
    fn format(&self) -> BookFormat {
        BookFormat::Fb2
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
        let html = self
            .section_htmls
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {index} out of bounds")))?;
        Ok(SectionPayload {
            index,
            href: format!("section-{index}.html"),
            html: html.clone(),
            base_path: String::new(),
            stylesheets: Vec::new(),
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let key = path.trim_start_matches('/').trim_start_matches('#');
        self.binaries
            .get(key)
            .cloned()
            .ok_or_else(|| YomiriError::NotFound(format!("FB2 binary tidak ditemukan: {key}")))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "FB2 adalah format reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        let Some(id) = &self.cover_binary_id else {
            return Ok(None);
        };
        Ok(self.binaries.get(id).cloned())
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let html = self
            .section_htmls
            .get(section)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {section} out of bounds")))?;
        Ok(strip_html_to_plain_text(html))
    }
}

fn local_name(raw: &[u8]) -> &str {
    let s = std::str::from_utf8(raw).unwrap_or_default();
    match s.rsplit_once(':') {
        Some((_, local)) => local,
        None => s,
    }
}
