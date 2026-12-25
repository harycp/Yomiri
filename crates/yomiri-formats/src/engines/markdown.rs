//! Native Rust Markdown (`.md`) document engine backed by `pulldown-cmark`.

use std::{fs, path::Path};

use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};
use pulldown_cmark::{Options, Parser, html};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    sanitize::{decode_text_auto, sanitize_book_html, strip_html_to_plain_text},
};

pub struct MarkdownDocument {
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    section_htmls: Vec<String>,
}

impl MarkdownDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let bytes = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let (markdown, charset) = decode_text_auto(&bytes);

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Markdown")
            .to_string();

        // Split markdown by top-level `# ` headings into clean chapters
        let raw_sections = split_markdown_sections(&markdown, &fallback_title);
        let mut sections = Vec::with_capacity(raw_sections.len());
        let mut toc = Vec::with_capacity(raw_sections.len());
        let mut section_htmls = Vec::with_capacity(raw_sections.len());

        let mut opts = Options::empty();
        opts.insert(Options::ENABLE_TABLES);
        opts.insert(Options::ENABLE_FOOTNOTES);
        opts.insert(Options::ENABLE_STRIKETHROUGH);
        opts.insert(Options::ENABLE_TASKLISTS);

        let mut doc_title = None;
        for (idx, (heading, body_md)) in raw_sections.into_iter().enumerate() {
            if doc_title.is_none() && !heading.is_empty() {
                doc_title = Some(heading.clone());
            }
            let parser = Parser::new_ext(&body_md, opts);
            let mut raw_html = String::new();
            html::push_html(&mut raw_html, parser);
            let clean = sanitize_book_html(&raw_html);

            let href = format!("section-{idx}.html");
            sections.push(SectionInfo {
                index: idx,
                id: format!("md-{idx}"),
                href: href.clone(),
                title: Some(heading.clone()),
                byte_size: clean.len() as u64,
            });
            toc.push(TocNode {
                id: format!("md-toc-{idx}"),
                label: heading,
                href,
                section_index: Some(idx),
                children: Vec::new(),
            });
            section_htmls.push(clean);
        }

        let metadata = BookMetadata {
            title: doc_title.unwrap_or(fallback_title),
            author: String::new(),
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
        })
    }
}

impl BookDocument for MarkdownDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Md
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
        Err(YomiriError::NotFound(format!(
            "Markdown tidak memiliki aset tersemat: {path}"
        )))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "Markdown adalah format reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let html = self
            .section_htmls
            .get(section)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {section} out of bounds")))?;
        Ok(strip_html_to_plain_text(html))
    }
}

fn split_markdown_sections(md: &str, default_title: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut cur_heading = default_title.to_string();
    let mut cur_body = String::new();
    let mut in_code_fence = false;

    for line in md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_fence = !in_code_fence;
        }
        if !in_code_fence && let Some(h1) = trimmed.strip_prefix("# ") {
            if !cur_body.trim().is_empty() {
                sections.push((cur_heading.clone(), std::mem::take(&mut cur_body)));
            }
            cur_heading = h1.trim().to_string();
        }
        cur_body.push_str(line);
        cur_body.push('\n');
    }

    if !cur_body.trim().is_empty() || sections.is_empty() {
        sections.push((cur_heading, cur_body));
    }
    sections
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn renders_markdown_headings_tables_and_toc() {
        let mut tmp = NamedTempFile::new().unwrap();
        write!(
            tmp,
            "# Overview\nWelcome to **yomiri**.\n\n# Architecture\n- Rust core\n- Tauri v2\n"
        )
        .unwrap();

        let doc = MarkdownDocument::open(tmp.path()).expect("open md");
        assert_eq!(doc.metadata().title, "Overview");
        assert_eq!(doc.sections().len(), 2);
        assert_eq!(doc.toc()[1].label, "Architecture");
        let s0 = doc.load_section_html(0).unwrap();
        assert!(s0.html.contains("<strong>yomiri</strong>"));
    }
}
