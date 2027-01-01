//! Native Rust Plain Text (`.txt`) document engine with auto charset detection & chapter splitting.

use std::{fs, path::Path};

use yomiri_models::{
    BookFormat, BookMetadata, LayoutMode, SectionInfo, TocNode, YomiriError, YomiriResult,
};

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    sanitize::{decode_text_auto, escape_html, strip_html_to_plain_text},
};

const MAX_CHUNK_CHARS: usize = 20_000;

struct TxtChapter {
    title: String,
    html: String,
    plain: String,
}

pub struct TxtDocument {
    metadata: BookMetadata,
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    chapters: Vec<TxtChapter>,
}

impl TxtDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        Self::open_with_title(path, None)
    }

    pub(super) fn open_with_title(path: &Path, title: Option<&str>) -> YomiriResult<Self> {
        let bytes = fs::read(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let (text, charset) = decode_text_auto(&bytes);

        let title = title
            .map(str::trim)
            .map(|s| if s.is_empty() { "Untitled Text" } else { s })
            .or_else(|| path.file_stem().and_then(|s| s.to_str()))
            .unwrap_or("Untitled Text")
            .to_string();

        let chapters = split_txt_into_chapters(&text, &title);
        let sections: Vec<SectionInfo> = chapters
            .iter()
            .enumerate()
            .map(|(idx, ch)| SectionInfo {
                index: idx,
                id: format!("txt-{idx}"),
                href: format!("chapter-{idx}.html"),
                title: Some(ch.title.clone()),
                byte_size: ch.html.len() as u64,
            })
            .collect();

        let toc: Vec<TocNode> = sections
            .iter()
            .map(|sec| TocNode {
                id: sec.id.clone(),
                label: sec
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Part {}", sec.index + 1)),
                href: sec.href.clone(),
                section_index: Some(sec.index),
                children: Vec::new(),
            })
            .collect();

        let metadata = BookMetadata {
            title,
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
            chapters,
        })
    }
}

impl BookDocument for TxtDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Txt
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
        let ch = self
            .chapters
            .get(index)
            .ok_or_else(|| YomiriError::NotFound(format!("Section {index} out of bounds")))?;
        Ok(SectionPayload {
            index,
            href: format!("chapter-{index}.html"),
            html: ch.html.clone(),
            base_path: String::new(),
            stylesheets: Vec::new(),
            scoped_css: Vec::new(),
        })
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        Err(YomiriError::NotFound(format!(
            "TXT tidak memiliki aset tersemat: {path}"
        )))
    }

    fn render_fixed_page(&self, _page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        Err(YomiriError::UnsupportedFormat(
            "TXT adalah format reflowable".to_string(),
        ))
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        self.chapters
            .get(section)
            .map(|c| {
                if c.plain.is_empty() {
                    strip_html_to_plain_text(&c.html)
                } else {
                    c.plain.clone()
                }
            })
            .ok_or_else(|| YomiriError::NotFound(format!("Section {section} out of bounds")))
    }
}

fn is_chapter_heading(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("chapter ")
        || lower.starts_with("bab ")
        || lower.starts_with("bagian ")
        || lower.starts_with("part ")
        || lower.starts_with("prologue")
        || lower.starts_with("epilogue")
        || (trimmed.starts_with('第') && (trimmed.contains('章') || trimmed.contains('节')))
}

fn split_txt_into_chapters(text: &str, default_title: &str) -> Vec<TxtChapter> {
    let mut chapters: Vec<TxtChapter> = Vec::new();
    let mut cur_title = default_title.to_string();
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;

    let flush = |title: &str, lines: &[&str], out: &mut Vec<TxtChapter>| {
        if lines.is_empty() && !out.is_empty() {
            return;
        }
        let mut html = format!("<h2>{}</h2>\n", escape_html(title));
        let mut plain = String::new();
        for line in lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            html.push_str("<p>");
            html.push_str(&escape_html(trimmed));
            html.push_str("</p>\n");
            plain.push_str(trimmed);
            plain.push('\n');
        }
        out.push(TxtChapter {
            title: title.to_string(),
            html,
            plain,
        });
    };

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if is_chapter_heading(trimmed) && !cur_lines.is_empty() {
            flush(&cur_title, &cur_lines, &mut chapters);
            cur_title = trimmed.to_string();
            cur_lines.clear();
            cur_chars = 0;
            continue;
        }
        if cur_chars >= MAX_CHUNK_CHARS && trimmed.is_empty() {
            flush(&cur_title, &cur_lines, &mut chapters);
            cur_title = format!("Part {}", chapters.len() + 1);
            cur_lines.clear();
            cur_chars = 0;
            continue;
        }
        cur_chars += raw_line.len();
        cur_lines.push(raw_line);
    }

    flush(&cur_title, &cur_lines, &mut chapters);
    chapters
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn vault_title_is_escaped_and_does_not_replace_authored_headings() {
        let mut tmp = tempfile::Builder::new().suffix(".txt").tempfile().unwrap();
        write!(
            tmp,
            "Intro paragraph.\nChapter 1: Dawn\nFirst chapter line."
        )
        .unwrap();
        let title = "Island <script> & Sea";
        let doc = crate::engines::open_book_with_title(tmp.path(), None, Some(title)).unwrap();
        assert_eq!(doc.toc()[0].label, title);
        assert_eq!(doc.sections()[0].title.as_deref(), Some(title));
        assert_eq!(doc.toc()[1].label, "Chapter 1: Dawn");
        let html = doc.load_section_html(0).unwrap().html;
        assert!(html.contains("Island &lt;script&gt; &amp; Sea"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn splits_txt_chapters_and_renders_html() {
        let mut tmp = NamedTempFile::new().unwrap();
        write!(
            tmp,
            "Intro paragraph.\n\nChapter 1: Dawn\nFirst chapter line.\n\nChapter 2: Dusk\nSecond chapter line."
        )
        .unwrap();

        let doc = TxtDocument::open(tmp.path()).expect("open txt");
        assert_eq!(doc.sections().len(), 3);
        assert_eq!(doc.toc()[1].label, "Chapter 1: Dawn");
        let ch1 = doc.load_section_html(1).unwrap();
        assert!(ch1.html.contains("First chapter line."));
    }
}
