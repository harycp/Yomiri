//! Native Rust HTML / XHTML / MHTML document engine.

use std::{collections::HashMap, fs, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload, SectionStylesheet,
    sanitize::{
        decode_text_auto, extract_body_inner, extract_inline_styles, guess_mime_type,
        sanitize_book_html, strip_html_to_plain_text,
    },
};

pub struct HtmlDocument {
    format: BookFormat,
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    body_html: String,
    stylesheets: Vec<SectionStylesheet>,
    assets: HashMap<String, AssetBytes>,
}

impl HtmlDocument {
    pub fn open(path: &Path, format: BookFormat) -> YomiriResult<Self> {
        let bytes = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let (raw_text, charset) = decode_text_auto(&bytes);

        let (html_source, assets) = if format == BookFormat::Mhtml {
            parse_mhtml_parts(&raw_text)
        } else {
            (raw_text, HashMap::new())
        };

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Document")
            .to_string();

        let title = extract_html_title(&html_source).unwrap_or(fallback_title);
        let stylesheets = extract_inline_styles(&html_source)
            .into_iter()
            .map(|css| SectionStylesheet {
                base_path: String::new(),
                css,
            })
            .collect();
        let body = sanitize_book_html(extract_body_inner(&html_source));

        let sections = vec![SectionInfo {
            index: 0,
            id: "html-0".to_string(),
            href: "index.html".to_string(),
            title: Some(title.clone()),
            byte_size: body.len() as u64,
        }];

        let toc = vec![TocNode {
            id: "html-toc-0".to_string(),
            label: title.clone(),
            href: "index.html".to_string(),
            section_index: Some(0),
            children: Vec::new(),
        }];

        let metadata = BookMetadata {
            title,
            author: String::new(),
            charset: Some(charset),
            page_count: 1,
            layout: LayoutMode::Reflowable,
            ..BookMetadata::default()
        };

        Ok(Self {
            format,
            metadata,
            toc,
            sections,
            body_html: body,
            stylesheets,
            assets,
        })
    }
}

impl BookDocument for HtmlDocument {
    fn format(&self) -> BookFormat {
        self.format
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
        if index != 0 {
            return Err(YomiriError::NotFound(format!(
                "Section {index} out of bounds"
            )));
        }
        Ok(SectionPayload {
            index: 0,
            href: "index.html".to_string(),
            html: self.body_html.clone(),
            base_path: String::new(),
            stylesheets: self.stylesheets.clone(),
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let key = path.trim_start_matches('/');
        self.assets
            .get(key)
            .cloned()
            .ok_or_else(|| YomiriError::NotFound(format!("Aset HTML tidak ditemukan: {key}")))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "HTML adalah format reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        if section != 0 {
            return Err(YomiriError::NotFound(format!(
                "Section {section} out of bounds"
            )));
        }
        Ok(strip_html_to_plain_text(&self.body_html))
    }
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let close_open = lower[start..].find('>')?;
    let content_start = start + close_open + 1;
    let end = lower[content_start..].find("</title>")?;
    let raw = strip_html_to_plain_text(&html[content_start..content_start + end]);
    if raw.is_empty() { None } else { Some(raw) }
}

fn parse_mhtml_parts(raw: &str) -> (String, HashMap<String, AssetBytes>) {
    let mut boundary: Option<String> = None;
    for line in raw.lines().take(40) {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("boundary=") {
            let val = line[pos + 9..]
                .trim()
                .trim_matches('"')
                .split(';')
                .next()
                .unwrap_or_default()
                .trim();
            if !val.is_empty() {
                boundary = Some(format!("--{val}"));
                break;
            }
        }
    }

    let Some(delim) = boundary else {
        return (raw.to_string(), HashMap::new());
    };

    let mut main_html: Option<String> = None;
    let mut assets = HashMap::new();

    for part in raw.split(&delim).skip(1) {
        if part.starts_with("--") {
            break;
        }
        let Some((headers_raw, body_raw)) = split_headers_body(part) else {
            continue;
        };
        let mut content_type = "text/plain".to_string();
        let mut encoding = String::new();
        let mut location = String::new();

        for hline in headers_raw.lines() {
            if let Some((k, v)) = hline.split_once(':') {
                let kl = k.trim().to_ascii_lowercase();
                let val = v.trim();
                match kl.as_str() {
                    "content-type" => {
                        content_type = val.split(';').next().unwrap_or(val).trim().to_string();
                    }
                    "content-transfer-encoding" => encoding = val.to_ascii_lowercase(),
                    "content-location" => location = val.to_string(),
                    _ => {}
                }
            }
        }

        if content_type.contains("html") && main_html.is_none() {
            let decoded = if encoding == "quoted-printable" {
                decode_quoted_printable(body_raw)
            } else if encoding == "base64" {
                let compact: String = body_raw.chars().filter(|c| !c.is_whitespace()).collect();
                BASE64_STANDARD
                    .decode(compact)
                    .map(|b| decode_text_auto(&b).0)
                    .unwrap_or_else(|_| body_raw.to_string())
            } else {
                body_raw.to_string()
            };
            main_html = Some(decoded);
        } else if !location.is_empty() {
            let data = if encoding == "base64" {
                let compact: String = body_raw.chars().filter(|c| !c.is_whitespace()).collect();
                BASE64_STANDARD.decode(compact).unwrap_or_default()
            } else {
                body_raw.as_bytes().to_vec()
            };
            let key = location.trim_start_matches('/').to_string();
            let mime = if content_type.is_empty() {
                guess_mime_type(&key).to_string()
            } else {
                content_type
            };
            assets.insert(
                key,
                AssetBytes {
                    mime_type: mime,
                    data,
                },
            );
        }
    }

    (main_html.unwrap_or_else(|| raw.to_string()), assets)
}

fn split_headers_body(part: &str) -> Option<(&str, &str)> {
    part.split_once("\r\n\r\n")
        .or_else(|| part.split_once("\n\n"))
}

fn decode_quoted_printable(input: &str) -> String {
    let normalized = input.replace("=\r\n", "").replace("=\n", "");
    let bytes = normalized.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'='
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
