//! Charset decoding, HTML/CSS sanitization, SVG & relative URI rewriting, and MIME helpers.

use std::collections::HashSet;

use chardetng::EncodingDetector;

/// Decodes arbitrary byte slices to UTF-8 using BOM check -> `chardetng` -> `encoding_rs`.
/// Returns `(decoded_text, detected_charset_name)`.
#[must_use]
pub fn decode_text_auto(bytes: &[u8]) -> (String, String) {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return (
            utf8.trim_start_matches('\u{feff}').to_string(),
            "utf-8".to_string(),
        );
    }

    let mut detector = EncodingDetector::new();
    let sample_len = bytes.len().min(64 * 1024);
    detector.feed(&bytes[..sample_len], bytes.len() == sample_len);
    let encoding = detector.guess(None, true);
    let (decoded, _, _) = encoding.decode(bytes);
    (
        decoded.trim_start_matches('\u{feff}').to_string(),
        encoding.name().to_ascii_lowercase(),
    )
}

/// Sanitizes untrusted book HTML/XHTML using `ammonia`, stripping `<script>`, event handlers,
/// and dangerous URI schemes while keeping semantic typography, SVG illustrations, images, links,
/// and IDs intact.
#[must_use]
pub fn sanitize_book_html(raw_html: &str) -> String {
    let mut builder = ammonia::Builder::default();
    let extra_tags = [
        "section",
        "article",
        "aside",
        "header",
        "footer",
        "main",
        "figure",
        "figcaption",
        "ruby",
        "rt",
        "rp",
        "mark",
        "small",
        "sub",
        "sup",
        "abbr",
        "cite",
        "dfn",
        "kbd",
        "samp",
        "var",
        "time",
        "details",
        "summary",
        "svg",
        "image",
        "g",
        "path",
        "rect",
        "circle",
        "ellipse",
        "line",
        "polygon",
        "polyline",
        "text",
        "tspan",
        "defs",
        "use",
    ];
    builder.add_tags(extra_tags);
    builder.add_generic_attributes(["id", "class", "lang", "dir", "title", "role"]);
    builder.add_tag_attributes("img", ["src", "alt", "width", "height"]);
    builder.add_tag_attributes(
        "svg",
        [
            "viewBox",
            "viewbox",
            "preserveAspectRatio",
            "preserveaspectratio",
            "width",
            "height",
            "xmlns",
            "xmlns:xlink",
        ],
    );
    builder.add_tag_attributes("image", ["href", "xlink:href", "x", "y", "width", "height"]);
    let svg_paint_attrs = ["fill", "stroke", "stroke-width", "opacity", "transform"];
    builder.add_tag_attributes("g", svg_paint_attrs);
    builder.add_tag_attributes(
        "path",
        [
            "d",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "rect",
        [
            "x",
            "y",
            "width",
            "height",
            "rx",
            "ry",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "circle",
        [
            "cx",
            "cy",
            "r",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "ellipse",
        [
            "cx",
            "cy",
            "rx",
            "ry",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "line",
        [
            "x1",
            "y1",
            "x2",
            "y2",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "polygon",
        [
            "points",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "polyline",
        [
            "points",
            "fill",
            "stroke",
            "stroke-width",
            "opacity",
            "transform",
        ],
    );
    builder.add_tag_attributes(
        "text",
        [
            "x",
            "y",
            "dx",
            "dy",
            "text-anchor",
            "font-size",
            "fill",
            "transform",
        ],
    );
    builder.add_tag_attributes("tspan", ["x", "y", "dx", "dy", "fill"]);
    builder.add_tag_attributes(
        "use",
        [
            "href",
            "xlink:href",
            "x",
            "y",
            "width",
            "height",
            "transform",
        ],
    );
    builder.add_tag_attributes("a", ["href", "name"]);
    builder.add_tag_attributes("td", ["colspan", "rowspan"]);
    builder.add_tag_attributes("th", ["colspan", "rowspan", "scope"]);

    let schemes: HashSet<&str> = HashSet::from(["http", "https", "mailto", "haread", "data"]);
    builder.url_schemes(schemes);
    builder.url_relative(ammonia::UrlRelative::PassThrough);

    builder.clean(raw_html).to_string()
}

/// Resolves a relative asset path inside an archive relative to a section's base directory.
/// Normalizes `..` and `.` segments and strips leading slashes.
#[must_use]
pub fn resolve_relative_path(base_dir: &str, relative: &str) -> String {
    let clean_rel = relative
        .split('#')
        .next()
        .unwrap_or(relative)
        .split('?')
        .next()
        .unwrap_or(relative)
        .replace('\\', "/");

    let combined = if clean_rel.starts_with('/') || base_dir.is_empty() {
        clean_rel.trim_start_matches('/').to_string()
    } else {
        format!("{}/{}", base_dir.trim_end_matches('/'), clean_rel)
    };

    let mut stack: Vec<&str> = Vec::new();
    for segment in combined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            seg => stack.push(seg),
        }
    }
    stack.join("/")
}

/// Rewrites relative `src="..."`, `xlink:href="..."`, and SVG `<image ... href="...">` attributes
/// into a custom prefix such as `http://haread.localhost/book/<id>/asset/<resolved_path>`.
/// Leaves `<a href="...">` chapter/anchor hyperlinks untouched so the reader can resolve them.
#[must_use]
pub fn rewrite_html_asset_urls(html: &str, base_dir: &str, asset_url_prefix: &str) -> String {
    let prefix = asset_url_prefix.trim_end_matches('/');
    let step1 = rewrite_attribute_urls(html, "src", base_dir, prefix, false);
    let step2 = rewrite_attribute_urls(&step1, "xlink:href", base_dir, prefix, false);
    rewrite_attribute_urls(&step2, "href", base_dir, prefix, true)
}

fn rewrite_attribute_urls(
    html: &str,
    attr_name: &str,
    base_dir: &str,
    prefix: &str,
    image_tag_only: bool,
) -> String {
    let mut output = String::with_capacity(html.len() + 256);
    let mut rest = html;

    while let Some((attr_start, quote, val_start)) = find_next_attr(rest, attr_name) {
        let should_rewrite = if image_tag_only {
            is_inside_image_tag(&rest[..attr_start])
        } else {
            true
        };

        output.push_str(&rest[..val_start]);
        let after_val = &rest[val_start..];
        let Some(val_end) = after_val.find(quote) else {
            output.push_str(after_val);
            return output;
        };

        let raw_val = after_val[..val_end].trim();
        let lower = raw_val.to_ascii_lowercase();
        let is_external = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("data:")
            || lower.starts_with("haread:")
            || lower.starts_with('#')
            || lower.is_empty();

        if !should_rewrite || is_external {
            output.push_str(&after_val[..val_end]);
        } else {
            let resolved = resolve_relative_path(base_dir, raw_val);
            output.push_str(prefix);
            output.push('/');
            output.push_str(&resolved);
        }

        rest = &rest[val_start + val_end..];
    }

    output.push_str(rest);
    output
}

fn is_inside_image_tag(prefix_slice: &str) -> bool {
    let Some(lt) = prefix_slice.rfind('<') else {
        return false;
    };
    let tag_head = prefix_slice[lt + 1..].trim_start();
    let tag_name: String = tag_head
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == ':')
        .collect();
    tag_name.eq_ignore_ascii_case("image") || tag_name.eq_ignore_ascii_case("svg:image")
}

fn find_next_attr(input: &str, attr_name: &str) -> Option<(usize, char, usize)> {
    let bytes = input.as_bytes();
    let needle = attr_name.as_bytes();
    let nlen = needle.len();
    let len = bytes.len();
    let mut i = 0;

    while i + nlen + 2 < len {
        let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if prev_ok
            && bytes[i..i + nlen].eq_ignore_ascii_case(needle)
            && bytes[i + nlen] == b'='
            && (bytes[i + nlen + 1] == b'"' || bytes[i + nlen + 1] == b'\'')
        {
            return Some((i, bytes[i + nlen + 1] as char, i + nlen + 2));
        }
        i += 1;
    }
    None
}

/// Extracts linked stylesheet `href`s from `<link rel="stylesheet" href="...">` tags in raw XHTML/HTML.
#[must_use]
pub fn extract_linked_stylesheet_hrefs(raw_html: &str) -> Vec<String> {
    let mut hrefs = Vec::new();
    let lower = raw_html.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some(rel_pos) = lower[cursor..].find("<link") {
        let tag_start = cursor + rel_pos;
        let Some(rel_end) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &raw_html[tag_start..=tag_start + rel_end];
        let tag_lower = &lower[tag_start..=tag_start + rel_end];

        if (tag_lower.contains("stylesheet") || tag_lower.contains("text/css"))
            && let Some(href) = extract_attr_value(tag, "href")
        {
            hrefs.push(href);
        }
        cursor = tag_start + rel_end + 1;
    }

    hrefs
}

/// Extracts all inline `<style>...</style>` blocks from raw XHTML/HTML.
#[must_use]
pub fn extract_inline_styles(raw_html: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let lower = raw_html.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some(rel_open) = lower[cursor..].find("<style") {
        let open_pos = cursor + rel_open;
        let Some(rel_gt) = lower[open_pos..].find('>') else {
            break;
        };
        let content_start = open_pos + rel_gt + 1;
        let Some(rel_close) = lower[content_start..].find("</style>") else {
            break;
        };
        let css = raw_html[content_start..content_start + rel_close].trim();
        if !css.is_empty() {
            blocks.push(css.to_string());
        }
        cursor = content_start + rel_close + "</style>".len();
    }

    blocks
}

fn extract_attr_value(tag: &str, attr_name: &str) -> Option<String> {
    let (_, quote, val_start) = find_next_attr(tag, attr_name)?;
    let after = &tag[val_start..];
    let val_end = after.find(quote)?;
    let val = after[..val_end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

/// Sanitizes book CSS, rewrites relative `url(...)` references (fonts, images) to `haread://`,
/// removes `@import` / `javascript:` / `expression(`, and prefixes selectors with `scope_selector`
/// (e.g. `.hr-book-scope`) so EPUB styles never leak into the application chrome.
#[must_use]
pub fn sanitize_and_scope_book_css(
    raw_css: &str,
    css_base_dir: &str,
    asset_url_prefix: &str,
    scope_selector: &str,
) -> String {
    let stripped = strip_css_comments(raw_css);
    let rewritten_urls = rewrite_css_urls(&stripped, css_base_dir, asset_url_prefix);
    scope_css_blocks(&rewritten_urls, scope_selector)
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("*/") {
            rest = &after[end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn rewrite_css_urls(css: &str, css_base_dir: &str, asset_url_prefix: &str) -> String {
    let prefix = asset_url_prefix.trim_end_matches('/');
    let mut out = String::with_capacity(css.len() + 128);
    let mut rest = css;

    while let Some(pos) = find_url_call(rest) {
        out.push_str(&rest[..pos + 4]); // includes `url(`
        let after = &rest[pos + 4..];
        let Some(close_idx) = after.find(')') else {
            out.push_str(after);
            return out;
        };
        let inner = after[..close_idx].trim();
        let unquoted = inner.trim_matches('"').trim_matches('\'').trim();
        let lower = unquoted.to_ascii_lowercase();

        if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
            out.push_str("''");
        } else if lower.is_empty()
            || lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("data:")
            || lower.starts_with("haread:")
            || lower.starts_with('#')
        {
            out.push_str(inner);
        } else {
            let resolved = resolve_relative_path(css_base_dir, unquoted);
            out.push('"');
            out.push_str(prefix);
            out.push('/');
            out.push_str(&resolved);
            out.push('"');
        }
        out.push(')');
        rest = &after[close_idx + 1..];
    }

    out.push_str(rest);
    out
}

fn find_url_call(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i + 4 <= len {
        if (bytes[i] == b'u' || bytes[i] == b'U')
            && (bytes[i + 1] == b'r' || bytes[i + 1] == b'R')
            && (bytes[i + 2] == b'l' || bytes[i + 2] == b'L')
            && bytes[i + 3] == b'('
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn scope_css_blocks(css: &str, scope_selector: &str) -> String {
    let mut out = String::with_capacity(css.len() + 256);
    let chars: Vec<char> = css.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        // Skip whitespace
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        // Read prelude until '{' or ';'
        let start = i;
        while i < len && chars[i] != '{' && chars[i] != ';' {
            i += 1;
        }
        let prelude: String = chars[start..i].iter().collect();
        let trimmed_prelude = prelude.trim();

        if i >= len {
            break;
        }

        if chars[i] == ';' {
            // Standalone statement like `@charset` or `@import` — drop `@import` for safety
            i += 1;
            continue;
        }

        // Extract balanced `{ ... }` body
        let body_start = i + 1;
        let mut depth = 1usize;
        i += 1;
        while i < len && depth > 0 {
            if chars[i] == '{' {
                depth += 1;
            } else if chars[i] == '}' {
                depth -= 1;
            }
            i += 1;
        }
        let body_end = i.saturating_sub(1);
        let body: String = chars[body_start..body_end].iter().collect();

        let lower_prelude = trimmed_prelude.to_ascii_lowercase();
        if lower_prelude.starts_with("@font-face") {
            // Keep `@font-face` global so web fonts load inside `.hr-book-scope`
            let safe_body = sanitize_css_declarations(&body);
            out.push_str(trimmed_prelude);
            out.push_str(" { ");
            out.push_str(&safe_body);
            out.push_str(" }\n");
        } else if lower_prelude.starts_with("@media") || lower_prelude.starts_with("@supports") {
            let nested = scope_css_blocks(&body, scope_selector);
            if !nested.trim().is_empty() {
                out.push_str(trimmed_prelude);
                out.push_str(" {\n");
                out.push_str(&nested);
                out.push_str("}\n");
            }
        } else if lower_prelude.starts_with('@') {
            // Skip `@page`, `@keyframes`, etc. that may interfere with pagination
            continue;
        } else {
            let safe_body = sanitize_css_declarations(&body);
            if safe_body.trim().is_empty() {
                continue;
            }
            let scoped_selectors: Vec<String> = trimmed_prelude
                .split(',')
                .filter_map(|sel| {
                    let s = sel.trim();
                    if s.is_empty() {
                        return None;
                    }
                    let sl = s.to_ascii_lowercase();
                    if sl == "html" || sl == "body" || sl == ":root" || sl == "*" {
                        Some(scope_selector.to_string())
                    } else if let Some(rest) =
                        s.strip_prefix("body ").or_else(|| s.strip_prefix("html "))
                    {
                        Some(format!("{scope_selector} {}", rest.trim()))
                    } else {
                        Some(format!("{scope_selector} {s}"))
                    }
                })
                .collect();

            if !scoped_selectors.is_empty() {
                out.push_str(&scoped_selectors.join(", "));
                out.push_str(" { ");
                out.push_str(&safe_body);
                out.push_str(" }\n");
            }
        }
    }

    out
}

fn sanitize_css_declarations(body: &str) -> String {
    let mut kept = Vec::new();
    for decl in body.split(';') {
        let trimmed = decl.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        // Drop unsafe expressions and rules that break pagination/theme readability
        if lower.contains("expression(")
            || lower.contains("javascript:")
            || lower.starts_with("position:")
            || lower.starts_with("position ")
            || lower.starts_with("background-color:")
            || lower.starts_with("background:")
            || lower.starts_with("color:")
        {
            continue;
        }
        kept.push(trimmed);
    }
    kept.join("; ")
}

/// Extracts inner content of `<body>...</body>` if present, otherwise returns the input trimmed.
#[must_use]
pub fn extract_body_inner(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    if let Some(body_open) = lower.find("<body")
        && let Some(open_end_rel) = lower[body_open..].find('>')
    {
        let start = body_open + open_end_rel + 1;
        if let Some(body_close_rel) = lower[start..].rfind("</body>") {
            return &html[start..start + body_close_rel];
        }
        return &html[start..];
    }
    html
}

/// Strips HTML tags and collapses whitespace for FTS5 indexing and progress snippets.
#[must_use]
pub fn strip_html_to_plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut last_was_space = true;

    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
            }
            '>' => in_tag = false,
            _ if !in_tag => {
                if ch.is_whitespace() {
                    if !last_was_space {
                        out.push(' ');
                        last_was_space = true;
                    }
                } else {
                    out.push(ch);
                    last_was_space = false;
                }
            }
            _ => {}
        }
    }

    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .trim()
        .to_string()
}

/// Escapes plain text for safe insertion inside HTML elements.
#[must_use]
pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Guesses standard MIME type from a file path or extension.
#[must_use]
pub fn guess_mime_type(path: &str) -> &'static str {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jfif" | "jpe" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "css" => "text/css; charset=utf-8",
        "html" | "htm" | "xhtml" => "text/html; charset=utf-8",
        "xml" | "opf" | "ncx" => "application/xml; charset=utf-8",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Guesses a clean image extension (`.jpg`, `.png`, `.webp`, etc.) from MIME type or magic bytes.
#[must_use]
pub fn guess_image_extension(mime: &str, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) || mime.contains("png") {
        "png"
    } else if bytes.starts_with(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WEBP"
        || mime.contains("webp")
    {
        "webp"
    } else if bytes.starts_with(b"GIF8") || mime.contains("gif") {
        "gif"
    } else {
        "jpg"
    }
}

/// Strictly sanitizes untrusted local dictionary HTML (`.mdx`, StarDict `h`/`x`/`k`),
/// stripping `<script>`, `<style>`, inline `style`, iframes, forms, and event handlers,
/// while rewriting `entry://`/`bword://` cross-links to `data-dict-entry` and relative/MDD
/// image & audio URLs to `asset_prefix` (`http://haread.localhost/dict/<id>/asset/...`).
#[must_use]
pub fn sanitize_dictionary_html(raw_html: &str, asset_prefix: &str) -> String {
    let rewritten_links = rewrite_dict_entry_links(raw_html);
    let rewritten_assets = rewrite_html_asset_urls(&rewritten_links, "", asset_prefix);

    let mut builder = ammonia::Builder::default();
    builder
        .tags(HashSet::from([
            "div",
            "span",
            "p",
            "br",
            "b",
            "i",
            "em",
            "strong",
            "u",
            "sub",
            "sup",
            "ul",
            "ol",
            "li",
            "dl",
            "dt",
            "dd",
            "table",
            "thead",
            "tbody",
            "tr",
            "td",
            "th",
            "ruby",
            "rt",
            "rp",
            "img",
            "audio",
            "source",
            "a",
            "hr",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "blockquote",
            "small",
            "mark",
            "code",
            "pre",
        ]))
        .generic_attributes(HashSet::from(["class"]))
        .tag_attributes(std::collections::HashMap::from([
            ("a", HashSet::from(["href", "data-dict-entry", "title"])),
            ("img", HashSet::from(["src", "alt", "width", "height"])),
            ("audio", HashSet::from(["src", "controls"])),
            ("source", HashSet::from(["src", "type"])),
            ("td", HashSet::from(["colspan", "rowspan"])),
            ("th", HashSet::from(["colspan", "rowspan"])),
        ]))
        .url_schemes(HashSet::from(["http", "https", "haread", "data"]))
        .clean(&rewritten_assets)
        .to_string()
}

fn rewrite_dict_entry_links(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 32);
    let mut rest = html;
    while let Some(pos) = find_ascii_ci(rest, "href=") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 5..];
        let Some(quote) = after.as_bytes().first().copied() else {
            out.push_str("href=");
            rest = after;
            break;
        };
        if quote != b'"' && quote != b'\'' {
            out.push_str("href=");
            rest = after;
            continue;
        }
        let val_start = &after[1..];
        if let Some(end_q) = val_start.find(quote as char) {
            let val = &val_start[..end_q];
            let lower = val.trim().to_ascii_lowercase();
            let entry_target = if lower.starts_with("entry://") || lower.starts_with("bword://") {
                Some(&val.trim()[8..])
            } else {
                None
            };
            if let Some(target) = entry_target {
                let clean_target = target.trim().replace('"', "&quot;");
                out.push_str(&format!(r##"href="#" data-dict-entry="{clean_target}""##));
            } else {
                out.push_str("href=");
                out.push(quote as char);
                out.push_str(val);
                out.push(quote as char);
            }
            rest = &val_start[end_q + 1..];
        } else {
            out.push_str("href=");
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_archive_paths_safely() {
        assert_eq!(
            resolve_relative_path("OEBPS/Text", "../Images/cover.jpg"),
            "OEBPS/Images/cover.jpg"
        );
        assert_eq!(
            resolve_relative_path("", "./ch1/fig.png#top"),
            "ch1/fig.png"
        );
        assert_eq!(
            resolve_relative_path("Text", "../../../../etc/passwd"),
            "etc/passwd"
        );
    }

    #[test]
    fn sanitizes_scripts_and_rewrites_image_and_svg_urls_without_touching_links() {
        let dirty = r#"<p>Hello</p><script>alert(1)</script><img src="../img/a.png" alt="fig"><svg viewBox="0 0 100 100"><path d="M0 0 L10 10" stroke="currentColor" /><image xlink:href="../img/cover.jpg" width="100" height="100" /></svg><a href="ch2.xhtml#sec1">Next</a>"#;
        let clean = sanitize_book_html(dirty);
        assert!(!clean.contains("<script"));
        assert!(clean.contains("<p>Hello</p>"));
        assert!(clean.contains(r#"d="M0 0 L10 10""#));

        let rewritten = rewrite_html_asset_urls(
            &clean,
            "OEBPS/Text",
            "http://haread.localhost/book/b1/asset",
        );
        assert!(rewritten.contains("http://haread.localhost/book/b1/asset/OEBPS/img/a.png"));
        assert!(rewritten.contains("http://haread.localhost/book/b1/asset/OEBPS/img/cover.jpg"));
        assert!(rewritten.contains(r#"href="ch2.xhtml#sec1""#));
    }

    #[test]
    fn scopes_book_css_and_rewrites_font_urls() {
        let css = r#"
            @import url("evil.css");
            @font-face { font-family: "BookSerif"; src: url("../Fonts/serif.woff2"); }
            body { margin: 0; color: #000; }
            p.indent { text-indent: 2em; font-style: italic; }
        "#;
        let scoped = sanitize_and_scope_book_css(
            css,
            "OEBPS/Styles",
            "http://haread.localhost/book/b1/asset",
            ".hr-book-scope",
        );
        assert!(!scoped.contains("@import"));
        assert!(scoped.contains("http://haread.localhost/book/b1/asset/OEBPS/Fonts/serif.woff2"));
        assert!(scoped.contains(".hr-book-scope p.indent"));
        assert!(!scoped.contains("color: #000"));
    }
}
