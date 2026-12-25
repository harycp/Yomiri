//! Shared Presentation Scene IR and pure-Rust crisp vector SVG slide renderer
//! shared by both OOXML (`.pptx`) and legacy binary PowerPoint (`.ppt`) engines.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use crate::sanitize::escape_html;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideShapeKind {
    Rect,
    RoundRect,
    Ellipse,
    Line,
}

#[derive(Debug, Clone, Default)]
pub struct SlideTextRun {
    pub text: String,
    pub font_size_px: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: String,
    pub font_family: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SlideParagraph {
    pub align: SlideAlign,
    pub bullet: Option<String>,
    pub runs: Vec<SlideTextRun>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SlideAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Default)]
pub struct SlideTableCell {
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
    pub fill: Option<String>,
    pub bold: bool,
}

#[derive(Debug, Clone)]
pub enum SlideElement {
    Shape {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        kind: SlideShapeKind,
        fill: Option<String>,
        stroke: Option<(String, f32)>,
        rotation_deg: f32,
        paragraphs: Vec<SlideParagraph>,
    },
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        mime: String,
        data: Vec<u8>,
        rotation_deg: f32,
    },
    Table {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rows: Vec<Vec<SlideTableCell>>,
    },
}

#[derive(Debug, Clone)]
pub struct SlideData {
    pub background_color: String,
    pub background_image: Option<(String, Vec<u8>)>,
    pub title: Option<String>,
    pub notes: Option<String>,
    pub elements: Vec<SlideElement>,
}

impl Default for SlideData {
    fn default() -> Self {
        Self {
            background_color: "#ffffff".to_string(),
            background_image: None,
            title: None,
            notes: None,
            elements: Vec::new(),
        }
    }
}

/// Renders a single presentation slide into a standalone, crisp, selectable SVG document.
#[must_use]
pub fn render_slide_svg(slide: &SlideData, slide_idx: usize, width: f32, height: f32) -> String {
    let mut defs = String::new();
    let mut body = String::new();
    let mut clip_seq = 0usize;

    // Background fill & optional background image
    body.push_str(&format!(
        r#"<rect x="0" y="0" width="{width:.2}" height="{height:.2}" fill="{}" pointer-events="none"/>"#,
        escape_html(&slide.background_color)
    ));
    if let Some((ref mime, ref bytes)) = slide.background_image {
        let b64 = BASE64.encode(bytes);
        body.push_str(&format!(
            r#"<image x="0" y="0" width="{width:.2}" height="{height:.2}" preserveAspectRatio="xMidYMid slice" href="data:{mime};base64,{b64}" pointer-events="none"/>"#
        ));
    }

    for elem in &slide.elements {
        match elem {
            SlideElement::Image {
                x,
                y,
                w,
                h,
                mime,
                data,
                rotation_deg,
            } => {
                if *w <= 0.5 || *h <= 0.5 || data.is_empty() {
                    continue;
                }
                let b64 = BASE64.encode(data);
                let tr = rotation_attr(*rotation_deg, *x + *w * 0.5, *y + *h * 0.5);
                body.push_str(&format!(
                    r#"<image x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" preserveAspectRatio="xMidYMid meet"{tr} href="data:{mime};base64,{b64}" pointer-events="none"/>"#
                ));
            }
            SlideElement::Shape {
                x,
                y,
                w,
                h,
                kind,
                fill,
                stroke,
                rotation_deg,
                paragraphs,
            } => {
                let tr = rotation_attr(*rotation_deg, *x + *w * 0.5, *y + *h * 0.5);
                let fill_attr = fill
                    .as_deref()
                    .map(|c| format!(r#" fill="{}""#, escape_html(c)))
                    .unwrap_or_else(|| r#" fill="none""#.to_string());
                let stroke_attr = stroke
                    .as_ref()
                    .map(|(c, sw)| {
                        format!(
                            r#" stroke="{}" stroke-width="{:.2}""#,
                            escape_html(c),
                            sw.max(0.5)
                        )
                    })
                    .unwrap_or_default();

                if !tr.is_empty() {
                    body.push_str(&format!("<g{tr}>"));
                }

                if fill.is_some() || stroke.is_some() {
                    match kind {
                        SlideShapeKind::Rect => {
                            body.push_str(&format!(
                                r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}"{fill_attr}{stroke_attr} pointer-events="none"/>"#
                            ));
                        }
                        SlideShapeKind::RoundRect => {
                            let r = (w.min(*h) * 0.1).min(14.0);
                            body.push_str(&format!(
                                r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{r:.2}" ry="{r:.2}"{fill_attr}{stroke_attr} pointer-events="none"/>"#
                            ));
                        }
                        SlideShapeKind::Ellipse => {
                            let cx = x + w * 0.5;
                            let cy = y + h * 0.5;
                            let rx = (w * 0.5).max(0.5);
                            let ry = (h * 0.5).max(0.5);
                            body.push_str(&format!(
                                r#"<ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{rx:.2}" ry="{ry:.2}"{fill_attr}{stroke_attr} pointer-events="none"/>"#
                            ));
                        }
                        SlideShapeKind::Line => {
                            let x2 = x + w;
                            let y2 = y + h;
                            let lstroke = if stroke_attr.is_empty() {
                                r##" stroke="#333333" stroke-width="1.5""##.to_string()
                            } else {
                                stroke_attr
                            };
                            body.push_str(&format!(
                                r#"<line x1="{x:.2}" y1="{y:.2}" x2="{x2:.2}" y2="{y2:.2}"{lstroke} pointer-events="none"/>"#
                            ));
                        }
                    }
                }

                if !paragraphs.is_empty() && *w > 4.0 && *h > 4.0 {
                    clip_seq += 1;
                    let cid = format!("p{slide_idx}-s{clip_seq}");
                    defs.push_str(&format!(
                        r#"<clipPath id="{cid}"><rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}"/></clipPath>"#
                    ));
                    body.push_str(&format!(r#"<g clip-path="url(#{cid})">"#));
                    emit_slide_paragraphs(
                        &mut body,
                        *x + 8.0,
                        *y + 6.0,
                        (*w - 16.0).max(20.0),
                        paragraphs,
                    );
                    body.push_str("</g>");
                }

                if !tr.is_empty() {
                    body.push_str("</g>");
                }
            }
            SlideElement::Table { x, y, w, h, rows } => {
                if rows.is_empty() || *w <= 4.0 || *h <= 4.0 {
                    continue;
                }
                let row_count = rows.len();
                let col_count = rows
                    .iter()
                    .map(|r| r.iter().map(|c| c.colspan.max(1)).sum::<usize>())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let cell_w = *w / col_count as f32;
                let cell_h = (*h / row_count as f32).max(24.0);

                for (r_idx, row) in rows.iter().enumerate() {
                    let cy = y + r_idx as f32 * cell_h;
                    let mut col_cursor = 0usize;
                    for cell in row {
                        let span = cell.colspan.max(1);
                        let cx = x + col_cursor as f32 * cell_w;
                        let cw = cell_w * span as f32;
                        let fill = cell.fill.as_deref().unwrap_or(if r_idx == 0 {
                            "#f0f0ee"
                        } else {
                            "#ffffff"
                        });
                        body.push_str(&format!(
                            r##"<rect x="{cx:.2}" y="{cy:.2}" width="{cw:.2}" height="{cell_h:.2}" fill="{}" stroke="#c8c8c4" stroke-width="1" pointer-events="none"/>"##,
                            escape_html(fill)
                        ));
                        if !cell.text.trim().is_empty() {
                            let weight = if cell.bold || r_idx == 0 {
                                r#" font-weight="bold""#
                            } else {
                                ""
                            };
                            let text_y = cy + cell_h * 0.62;
                            body.push_str(&format!(
                                r##"<text x="{:.2}" y="{text_y:.2}" font-family="sans-serif" font-size="13" fill="#1c1c1e"{weight}>{}</text>"##,
                                cx + 6.0,
                                escape_html(cell.text.trim())
                            ));
                        }
                        col_cursor += span;
                    }
                }
            }
        }
    }

    let defs_block = if defs.is_empty() {
        String::new()
    } else {
        format!("<defs>{defs}</defs>")
    };

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.2} {height:.2}" width="{width:.2}" height="{height:.2}" preserveAspectRatio="xMidYMid meet">{defs_block}{body}</svg>"#
    )
}

fn rotation_attr(deg: f32, cx: f32, cy: f32) -> String {
    if deg.abs() < 0.05 {
        String::new()
    } else {
        format!(r#" transform="rotate({deg:.2} {cx:.2} {cy:.2})""#)
    }
}

fn emit_slide_paragraphs(
    out: &mut String,
    x: f32,
    y_start: f32,
    max_width: f32,
    paragraphs: &[SlideParagraph],
) {
    let mut cursor_y = y_start;

    for para in paragraphs {
        if para.runs.is_empty() {
            cursor_y += 14.0;
            continue;
        }
        let max_fs = para
            .runs
            .iter()
            .map(|r| r.font_size_px)
            .fold(14.0f32, f32::max)
            .clamp(9.0, 96.0);
        let line_h = max_fs * 1.32;

        // Combine runs for clean greedy word/CJK wrapping while keeping primary run styling
        let mut combined = String::new();
        if let Some(ref bullet) = para.bullet {
            combined.push_str(bullet);
            combined.push(' ');
        }
        for run in &para.runs {
            combined.push_str(&run.text);
        }
        if combined.trim().is_empty() {
            cursor_y += line_h * 0.6;
            continue;
        }

        let primary = &para.runs[0];
        let family = primary.font_family.as_deref().unwrap_or("sans-serif");
        let color = if primary.color.is_empty() {
            "#1c1c1e"
        } else {
            primary.color.as_str()
        };
        let weight = if primary.bold {
            r#" font-weight="bold""#
        } else {
            ""
        };
        let italic = if primary.italic {
            r#" font-style="italic""#
        } else {
            ""
        };
        let deco = if primary.underline {
            r#" text-decoration="underline""#
        } else {
            ""
        };
        let (anchor, text_x) = match para.align {
            SlideAlign::Left => ("start", x),
            SlideAlign::Center => ("middle", x + max_width * 0.5),
            SlideAlign::Right => ("end", x + max_width),
        };

        let wrapped = wrap_slide_text(&combined, max_width, max_fs);
        for line in wrapped {
            cursor_y += max_fs;
            out.push_str(&format!(
                r#"<text x="{text_x:.2}" y="{cursor_y:.2}" text-anchor="{anchor}" font-family="'{}', sans-serif" font-size="{max_fs:.1}" fill="{}"{weight}{italic}{deco}>{}</text>"#,
                escape_html(family),
                escape_html(color),
                escape_html(&line)
            ));
            cursor_y += line_h - max_fs;
        }
        cursor_y += max_fs * 0.25;
    }
}

/// Greedy CJK + Latin word wrapper estimating glyph advance width accurately in px.
fn wrap_slide_text(text: &str, max_width: f32, font_size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for hard_line in text.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0.0f32;
        let mut word = String::new();
        let mut word_w = 0.0f32;

        let flush_word = |cur: &mut String,
                          cur_w: &mut f32,
                          word: &mut String,
                          word_w: &mut f32,
                          lines: &mut Vec<String>| {
            if word.is_empty() {
                return;
            }
            if *cur_w > 0.0 && *cur_w + *word_w > max_width {
                lines.push(cur.trim_end().to_string());
                cur.clear();
                *cur_w = 0.0;
            }
            cur.push_str(word);
            *cur_w += *word_w;
            word.clear();
            *word_w = 0.0;
        };

        for ch in hard_line.chars() {
            let cw = estimate_char_width(ch, font_size);
            let is_cjk = is_cjk_char(ch);
            if ch.is_whitespace() {
                flush_word(&mut cur, &mut cur_w, &mut word, &mut word_w, &mut lines);
                if cur_w + cw <= max_width {
                    cur.push(ch);
                    cur_w += cw;
                }
            } else if is_cjk {
                flush_word(&mut cur, &mut cur_w, &mut word, &mut word_w, &mut lines);
                if cur_w > 0.0 && cur_w + cw > max_width {
                    lines.push(cur.trim_end().to_string());
                    cur.clear();
                    cur_w = 0.0;
                }
                cur.push(ch);
                cur_w += cw;
            } else {
                word.push(ch);
                word_w += cw;
                if word_w > max_width {
                    flush_word(&mut cur, &mut cur_w, &mut word, &mut word_w, &mut lines);
                }
            }
        }
        flush_word(&mut cur, &mut cur_w, &mut word, &mut word_w, &mut lines);
        if !cur.is_empty() || lines.is_empty() {
            lines.push(cur.trim_end().to_string());
        }
    }
    lines
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xFF00..=0xFFEF
    )
}

fn estimate_char_width(ch: char, font_size: f32) -> f32 {
    if is_cjk_char(ch) {
        font_size * 1.0
    } else if ch.is_whitespace() {
        font_size * 0.28
    } else if matches!(ch, 'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';') {
        font_size * 0.32
    } else if matches!(ch, 'm' | 'w' | 'M' | 'W') {
        font_size * 0.82
    } else {
        font_size * 0.56
    }
}

/// Extracts structured plain text from a slide (including optional speaker notes) for search & TTS.
#[must_use]
pub fn extract_slide_plain_text(slide: &SlideData) -> String {
    let mut parts = Vec::new();
    for elem in &slide.elements {
        match elem {
            SlideElement::Shape { paragraphs, .. } => {
                for p in paragraphs {
                    let line: String = p.runs.iter().map(|r| r.text.as_str()).collect();
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_string());
                    }
                }
            }
            SlideElement::Table { rows, .. } => {
                for row in rows {
                    let line: Vec<&str> = row
                        .iter()
                        .map(|c| c.text.trim())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !line.is_empty() {
                        parts.push(line.join(" | "));
                    }
                }
            }
            SlideElement::Image { .. } => {}
        }
    }
    if let Some(ref notes) = slide.notes
        && !notes.trim().is_empty()
    {
        parts.push(notes.trim().to_string());
    }
    parts.join("\n")
}
