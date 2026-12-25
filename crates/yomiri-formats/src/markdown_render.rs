//! Safe Markdown & HTML note preview renderer using `pulldown-cmark` and `ammonia`.
//!
//! Guarantees zero XSS vectors (`<script>`, `<iframe>`, inline `style`, `on*` handlers,
//! `javascript:` URLs) before rendering user notes in the WebView.

use std::collections::{HashMap, HashSet};

use yomiri_models::NoteContentFormat;
use pulldown_cmark::{Options, Parser, html};

/// Renders a user note safely into sanitized HTML ready for preview display.
#[must_use]
pub fn render_note_content_safe(content: &str, format: NoteContentFormat) -> String {
    match format {
        NoteContentFormat::Text => {
            let escaped = escape_html(content);
            escaped.replace('\n', "<br />")
        }
        NoteContentFormat::Markdown => {
            let mut opts = Options::empty();
            opts.insert(Options::ENABLE_STRIKETHROUGH);
            opts.insert(Options::ENABLE_TABLES);
            opts.insert(Options::ENABLE_TASKLISTS);
            let parser = Parser::new_ext(content, opts);
            let mut raw_html = String::with_capacity(content.len() + 64);
            html::push_html(&mut raw_html, parser);
            sanitize_note_html(&raw_html)
        }
        NoteContentFormat::Html => sanitize_note_html(content),
        NoteContentFormat::InkSvg => String::new(),
    }
}

/// Strictly sanitizes user-authored note HTML (no `<style>`, no inline `style`, no active content).
#[must_use]
pub fn sanitize_note_html(raw_html: &str) -> String {
    let tags: HashSet<&str> = [
        "p",
        "br",
        "hr",
        "strong",
        "b",
        "em",
        "i",
        "u",
        "s",
        "del",
        "ins",
        "mark",
        "code",
        "pre",
        "blockquote",
        "ul",
        "ol",
        "li",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "a",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        "sup",
        "sub",
        "span",
        "input",
    ]
    .into_iter()
    .collect();

    let mut tag_attrs: HashMap<&str, HashSet<&str>> = HashMap::new();
    tag_attrs.insert("a", ["href", "title"].into_iter().collect());
    tag_attrs.insert(
        "input",
        ["type", "checked", "disabled"].into_iter().collect(),
    );

    let mut builder = ammonia::Builder::new();
    builder
        .tags(tags)
        .tag_attributes(tag_attrs)
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .link_rel(Some("noopener noreferrer"));

    builder.clean(raw_html).to_string()
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_markdown_and_strips_xss() {
        let md = "**Halo** *dunia*\n\n<script>alert(1)</script><img src=x onerror=alert(2)>";
        let html = render_note_content_safe(md, NoteContentFormat::Markdown);
        assert!(html.contains("<strong>Halo</strong>"));
        assert!(html.contains("<em>dunia</em>"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("onerror"));
    }

    #[test]
    fn escapes_plain_text_and_preserves_line_breaks() {
        let html = render_note_content_safe("<b>hi</b>\nline2", NoteContentFormat::Text);
        assert_eq!(html, "&lt;b&gt;hi&lt;/b&gt;<br />line2");
    }
}
