//! Native pure-Rust OFD (Open Fixed-layout Document, GB/T 33190) vector SVG engine.
//!
//! Key guarantees:
//! - Direct pure-Rust XML -> vector SVG (no 16x16 canvas polling, no 6s blank-page stalls,
//!   no blurry 5x raster cap, no global `console.log` monkey-patching).
//! - Parses `DocInfo` metadata, multi-`DocBody`, `<ofd:Outlines>` hierarchical TOC,
//!   ALL `<ofd:Template>` layers in strict GB/T 33190 Z-order, and per-page `PhysicalBox`.
//! - Correct transform nesting: `translate(bx*S, by*S)` outer + `matrix(a b c d e*S f*S)` inner.
//! - Iterates Unicode `chars()` (never UTF-16 surrogate pairs) for `TextCode` + RLE `DeltaX`/`DeltaY`
//!   (`g <count> <value>`) with short-delta last-positive repeat fallback.
//! - Translates `PathObject` `AbbreviatedData` (`S/M->M`, `L->L`, `Q->Q`, `B->C`, `A->A`, `C->Z`).
//! - Single parsed IR feeds both vector SVG rendering and spatial full-text search (zero split-brain).

use std::{collections::HashMap, fs::File, io::Read, path::Path, sync::Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use yomiri_models::{
    BookFormat, BookMetadata, YomiriError, YomiriResult, LayoutMode, SectionInfo, TocNode,
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use zip::ZipArchive;

use crate::{
    AssetBytes, BookDocument, RenderedPage, SectionPayload,
    media_util::sniff_image_mime,
    sanitize::{decode_text_auto, escape_html, guess_mime_type, resolve_relative_path},
};

/// 96 DPI CSS px per millimeter (`96 / 25.4`).
const MM_TO_PX: f32 = 96.0 / 25.4;

#[derive(Debug, Clone)]
struct OfdFont {
    name: String,
    bold: bool,
    italic: bool,
    font_file: Option<String>,
}

#[derive(Debug, Clone)]
struct OfdPageRef {
    id: String,
    content_path: String,
    width_mm: f32,
    height_mm: f32,
    doc_dir: String,
}

#[derive(Debug, Clone)]
struct OfdTemplateDef {
    content_path: String,
    default_zorder: String,
}

pub struct OfdDocument {
    archive: Mutex<ZipArchive<File>>,
    metadata: BookMetadata,
    pages: Vec<OfdPageRef>,
    templates: HashMap<String, OfdTemplateDef>,
    fonts: HashMap<String, OfdFont>,
    medias: HashMap<String, String>, // ResourceID -> ZIP entry path
    toc: Vec<TocNode>,
    sections: Vec<SectionInfo>,
    cover_entry: Option<String>,
}

impl OfdDocument {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| YomiriError::ParseError(format!("Arsip OFD tidak valid: {e}")))?;

        let fallback_title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled OFD")
            .to_string();

        let ofd_xml = read_zip_str_ci(&mut archive, "OFD.xml")?;
        let (mut metadata, doc_roots, cover_entry) = parse_ofd_root(&ofd_xml, fallback_title);

        let mut pages: Vec<OfdPageRef> = Vec::new();
        let mut page_idx_by_id: HashMap<String, usize> = HashMap::new();
        let mut templates: HashMap<String, OfdTemplateDef> = HashMap::new();
        let mut fonts: HashMap<String, OfdFont> = HashMap::new();
        let mut medias: HashMap<String, String> = HashMap::new();
        let mut raw_outlines: Vec<RawOfdOutline> = Vec::new();

        for doc_root in &doc_roots {
            let Ok(doc_xml) = read_zip_str_ci(&mut archive, doc_root) else {
                continue;
            };
            let doc_dir = parent_dir(doc_root);
            let parsed_doc = parse_ofd_document_xml(&doc_xml, &doc_dir);

            for res_path in parsed_doc
                .public_res
                .iter()
                .chain(parsed_doc.doc_res.iter())
            {
                if let Ok(res_xml) = read_zip_str_ci(&mut archive, res_path) {
                    parse_ofd_res(&res_xml, &parent_dir(res_path), &mut fonts, &mut medias);
                }
            }

            for (tid, tdef) in parsed_doc.templates {
                templates.insert(tid, tdef);
            }

            for (pid, base_loc) in parsed_doc.pages {
                let content_path = resolve_relative_path(&doc_dir, &base_loc);
                let (mut w_mm, mut h_mm) = (parsed_doc.default_w_mm, parsed_doc.default_h_mm);
                if let Ok(page_xml) = read_zip_str_ci(&mut archive, &content_path)
                    && let Some((pw, ph)) = sniff_ofd_page_box(&page_xml)
                {
                    w_mm = pw;
                    h_mm = ph;
                }
                let idx = pages.len();
                page_idx_by_id.insert(pid.clone(), idx);
                pages.push(OfdPageRef {
                    id: pid,
                    content_path,
                    width_mm: w_mm,
                    height_mm: h_mm,
                    doc_dir: doc_dir.clone(),
                });
            }

            raw_outlines.extend(parsed_doc.outlines);
        }

        if pages.is_empty() {
            return Err(YomiriError::ParseError(
                "Tidak ada halaman ditemukan di dalam dokumen OFD".to_string(),
            ));
        }

        let sections: Vec<SectionInfo> = pages
            .iter()
            .enumerate()
            .map(|(i, p)| SectionInfo {
                index: i,
                id: format!("ofd-page-{}", p.id),
                href: p.content_path.clone(),
                title: Some(format!("Page {}", i + 1)),
                byte_size: 0,
            })
            .collect();

        let mut seq = 0usize;
        let mut toc = convert_ofd_outlines(&raw_outlines, &page_idx_by_id, &mut seq);
        if toc.is_empty() {
            toc = sections
                .iter()
                .map(|s| TocNode {
                    id: s.id.clone(),
                    label: s
                        .title
                        .clone()
                        .unwrap_or_else(|| format!("Page {}", s.index + 1)),
                    href: s.href.clone(),
                    section_index: Some(s.index),
                    children: Vec::new(),
                })
                .collect();
        }

        metadata.page_count = u32::try_from(pages.len()).unwrap_or(0);
        metadata.layout = LayoutMode::Fixed;

        Ok(Self {
            archive: Mutex::new(archive),
            metadata,
            pages,
            templates,
            fonts,
            medias,
            toc,
            sections,
            cover_entry,
        })
    }

    fn read_entry(&self, path: &str) -> YomiriResult<Vec<u8>> {
        let mut guard = self
            .archive
            .lock()
            .map_err(|_| YomiriError::IoError("OFD archive mutex poisoned".into()))?;
        read_zip_bytes_ci(&mut guard, path)
    }

    fn render_page_internal(&self, page_idx: usize) -> YomiriResult<(String, String, u32, u32)> {
        let page = self.pages.get(page_idx).ok_or_else(|| {
            YomiriError::NotFound(format!("Halaman OFD {page_idx} di luar batas"))
        })?;
        let page_bytes = self.read_entry(&page.content_path)?;
        let page_xml = decode_text_auto(&page_bytes).0;

        let parsed = parse_ofd_page_content(&page_xml);
        let width_px = page.width_mm * MM_TO_PX;
        let height_px = page.height_mm * MM_TO_PX;

        let mut bg_layers = Vec::new();
        let mut fg_layers = Vec::new();
        for (tid, zorder) in &parsed.template_refs {
            if let Some(tdef) = self.templates.get(tid)
                && let Ok(t_bytes) = self.read_entry(&tdef.content_path)
            {
                let t_xml = decode_text_auto(&t_bytes).0;
                let t_parsed = parse_ofd_page_content(&t_xml);
                let z = if zorder.is_empty() {
                    tdef.default_zorder.as_str()
                } else {
                    zorder.as_str()
                };
                if z.eq_ignore_ascii_case("Foreground") {
                    fg_layers.extend(t_parsed.layers);
                } else {
                    bg_layers.extend(t_parsed.layers);
                }
            }
        }

        // Strict GB/T 33190 Z-order: BG Templates -> Page BG -> Page Body -> Page FG -> FG Templates
        let mut ordered_layers = Vec::new();
        ordered_layers.extend(bg_layers);
        for kind in ["Background", "Body", "Foreground"] {
            for layer in &parsed.layers {
                let effective = if layer.kind.is_empty() {
                    "Body"
                } else {
                    layer.kind.as_str()
                };
                if effective.eq_ignore_ascii_case(kind) {
                    ordered_layers.push(layer.clone());
                }
            }
        }
        ordered_layers.extend(fg_layers);

        let mut defs = String::new();
        let mut body = String::new();
        let mut clip_seq = 0usize;
        let mut text_items: Vec<(f32, f32, String)> = Vec::new();
        let mut font_css = String::new();
        let mut loaded_fonts = HashMap::new();

        for layer in &ordered_layers {
            for obj in &layer.objects {
                match obj {
                    OfdObject::Path(po) => {
                        let (bx, by, bw, bh) = po.boundary;
                        let svg_d = translate_ofd_abbreviated_data(&po.abbreviated_data);
                        if svg_d.is_empty() {
                            continue;
                        }
                        clip_seq += 1;
                        let cid = format!("p{page_idx}-b{clip_seq}");
                        defs.push_str(&format!(
                            r#"<clipPath id="{cid}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}"/></clipPath>"#,
                            bx * MM_TO_PX,
                            by * MM_TO_PX,
                            bw * MM_TO_PX,
                            bh * MM_TO_PX
                        ));
                        let inner_tr = po
                            .ctm
                            .map(|m| {
                                format!(
                                    r#" transform="matrix({} {} {} {} {:.2} {:.2})""#,
                                    m[0],
                                    m[1],
                                    m[2],
                                    m[3],
                                    m[4] * MM_TO_PX,
                                    m[5] * MM_TO_PX
                                )
                            })
                            .unwrap_or_default();
                        let stroke_attr = if po.stroke {
                            format!(
                                r#" stroke="{}" stroke-width="{:.2}""#,
                                po.stroke_color.as_deref().unwrap_or("#000000"),
                                po.line_width * MM_TO_PX
                            )
                        } else {
                            r#" stroke="none""#.to_string()
                        };
                        let fill_attr = if po.fill {
                            format!(
                                r#" fill="{}""#,
                                po.fill_color.as_deref().unwrap_or("#000000")
                            )
                        } else {
                            r#" fill="none""#.to_string()
                        };
                        body.push_str(&format!(
                            r#"<g clip-path="url(#{cid})"><g transform="translate({:.2} {:.2})"><path d="{}"{fill_attr}{stroke_attr}{inner_tr} pointer-events="none"/></g></g>"#,
                            bx * MM_TO_PX,
                            by * MM_TO_PX,
                            escape_html(&svg_d)
                        ));
                    }
                    OfdObject::Image(io) => {
                        let Some(media_path) = self.medias.get(&io.resource_id) else {
                            continue;
                        };
                        let Ok(img_bytes) = self.read_entry(media_path) else {
                            continue;
                        };
                        let mime = sniff_image_mime(&img_bytes)
                            .unwrap_or_else(|| guess_mime_type(media_path));
                        let b64 = BASE64.encode(&img_bytes);
                        let (bx, by, bw, bh) = io.boundary;
                        clip_seq += 1;
                        let cid = format!("p{page_idx}-i{clip_seq}");
                        defs.push_str(&format!(
                            r#"<clipPath id="{cid}"><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}"/></clipPath>"#,
                            bx * MM_TO_PX,
                            by * MM_TO_PX,
                            bw * MM_TO_PX,
                            bh * MM_TO_PX
                        ));
                        let img_el = if let Some(m) = io.ctm {
                            format!(
                                r#"<image x="0" y="0" width="1" height="1" preserveAspectRatio="none" transform="matrix({:.4} {:.4} {:.4} {:.4} {:.2} {:.2})" href="data:{mime};base64,{b64}"/>"#,
                                m[0] * MM_TO_PX,
                                m[1] * MM_TO_PX,
                                m[2] * MM_TO_PX,
                                m[3] * MM_TO_PX,
                                m[4] * MM_TO_PX,
                                m[5] * MM_TO_PX
                            )
                        } else {
                            format!(
                                r#"<image x="0" y="0" width="{:.2}" height="{:.2}" preserveAspectRatio="none" href="data:{mime};base64,{b64}"/>"#,
                                bw * MM_TO_PX,
                                bh * MM_TO_PX
                            )
                        };
                        body.push_str(&format!(
                            r#"<g clip-path="url(#{cid})"><g transform="translate({:.2} {:.2})">{img_el}</g></g>"#,
                            bx * MM_TO_PX,
                            by * MM_TO_PX
                        ));
                    }
                    OfdObject::Text(to) => {
                        let (bx, by, _bw, _bh) = to.boundary;
                        let font_info = self.fonts.get(&to.font_id);
                        let family = if let Some(f) = font_info {
                            if let Some(ref fpath) = f.font_file {
                                loaded_fonts
                                    .entry(to.font_id.clone())
                                    .or_insert_with(|| {
                                        let fam = format!("hr-ofd-f-{page_idx}-{}", to.font_id);
                                        if let Ok(fbytes) = self.read_entry(fpath) {
                                            let b64 = BASE64.encode(&fbytes);
                                            font_css.push_str(&format!(
                                                "@font-face {{ font-family: '{fam}'; src: url('data:font/ttf;base64,{b64}'); }}\n"
                                            ));
                                        }
                                        fam
                                    })
                                    .clone()
                            } else {
                                f.name.clone()
                            }
                        } else {
                            "sans-serif".to_string()
                        };

                        let weight_attr = if to.weight >= 600 || font_info.is_some_and(|f| f.bold) {
                            r#" font-weight="bold""#
                        } else {
                            ""
                        };
                        let italic_attr = if to.italic || font_info.is_some_and(|f| f.italic) {
                            r#" font-style="italic""#
                        } else {
                            ""
                        };
                        let fill_color = to.fill_color.as_deref().unwrap_or("#000000");
                        let font_size_px = to.size_mm * MM_TO_PX;
                        let inner_tr = to
                            .ctm
                            .map(|m| {
                                format!(
                                    r#" transform="matrix({} {} {} {} {:.2} {:.2})""#,
                                    m[0],
                                    m[1],
                                    m[2],
                                    m[3],
                                    m[4] * MM_TO_PX,
                                    m[5] * MM_TO_PX
                                )
                            })
                            .unwrap_or_default();

                        body.push_str(&format!(
                            r#"<g transform="translate({:.2} {:.2})"><g{inner_tr}>"#,
                            bx * MM_TO_PX,
                            by * MM_TO_PX
                        ));
                        for tc in &to.text_codes {
                            let chars: Vec<char> = tc.text.chars().collect();
                            if chars.is_empty() {
                                continue;
                            }
                            let dx = expand_ofd_deltas(&tc.delta_x, chars.len());
                            let dy = expand_ofd_deltas(&tc.delta_y, chars.len());
                            let mut xs = Vec::with_capacity(chars.len());
                            let mut ys = Vec::with_capacity(chars.len());
                            let mut cx = tc.x_mm * MM_TO_PX;
                            let mut cy = tc.y_mm * MM_TO_PX;
                            for idx in 0..chars.len() {
                                xs.push(format!("{cx:.2}"));
                                ys.push(format!("{cy:.2}"));
                                if idx < dx.len() {
                                    cx += dx[idx] * MM_TO_PX;
                                }
                                if idx < dy.len() {
                                    cy += dy[idx] * MM_TO_PX;
                                }
                            }
                            let x_attr = if dx.is_empty() {
                                format!("{:.2}", tc.x_mm * MM_TO_PX)
                            } else {
                                xs.join(" ")
                            };
                            let y_attr = if dy.is_empty() {
                                format!("{:.2}", tc.y_mm * MM_TO_PX)
                            } else {
                                ys.join(" ")
                            };
                            body.push_str(&format!(
                                r#"<text x="{x_attr}" y="{y_attr}" font-family="'{}', sans-serif" font-size="{font_size_px:.2}" fill="{fill_color}"{weight_attr}{italic_attr} xml:space="preserve">{}</text>"#,
                                escape_html(&family),
                                escape_html(&tc.text)
                            ));
                            text_items.push((
                                (bx + tc.x_mm) * MM_TO_PX,
                                (by + tc.y_mm) * MM_TO_PX,
                                tc.text.clone(),
                            ));
                        }
                        body.push_str("</g></g>");
                    }
                }
            }
        }

        let style_block = if font_css.is_empty() {
            String::new()
        } else {
            format!("<style>{font_css}</style>")
        };
        let defs_block = if defs.is_empty() && style_block.is_empty() {
            String::new()
        } else {
            format!("<defs>{style_block}{defs}</defs>")
        };

        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width_px:.2} {height_px:.2}" width="{width_px:.2}" height="{height_px:.2}" preserveAspectRatio="xMidYMid meet">{defs_block}<rect width="{width_px:.2}" height="{height_px:.2}" fill="#ffffff"/>{body}</svg>"##
        );

        text_items.sort_by(|a, b| {
            let ay = (a.1 / 6.0).round() as i32;
            let by = (b.1 / 6.0).round() as i32;
            ay.cmp(&by)
                .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        });
        let mut plain = String::new();
        let mut prev_y = f32::NAN;
        for (_, y, t) in text_items {
            if !plain.is_empty() {
                if (y - prev_y).abs() > 8.0 {
                    plain.push('\n');
                } else {
                    plain.push(' ');
                }
            }
            plain.push_str(&t);
            prev_y = y;
        }

        let _ = &page.doc_dir;
        Ok((
            svg,
            plain,
            width_px.round() as u32,
            height_px.round() as u32,
        ))
    }
}

impl BookDocument for OfdDocument {
    fn format(&self) -> BookFormat {
        BookFormat::Ofd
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
            "OFD menggunakan render_fixed_page (vector SVG)".to_string(),
        ))
    }

    fn load_asset(&self, path: &str) -> YomiriResult<AssetBytes> {
        let data = self.read_entry(path)?;
        let mime = sniff_image_mime(&data)
            .unwrap_or_else(|| guess_mime_type(path))
            .to_string();
        Ok(AssetBytes {
            mime_type: mime,
            data,
        })
    }

    fn render_fixed_page(&self, page: usize, _scale: f32) -> YomiriResult<RenderedPage> {
        let (svg, _, width, height) = self.render_page_internal(page)?;
        Ok(RenderedPage {
            page_index: page,
            width,
            height,
            mime_type: "image/svg+xml".to_string(),
            image_bytes: svg.into_bytes(),
        })
    }

    fn extract_cover(&self) -> YomiriResult<Option<AssetBytes>> {
        if let Some(ref c) = self.cover_entry
            && let Ok(data) = self.read_entry(c)
            && let Some(mime) = sniff_image_mime(&data)
        {
            return Ok(Some(AssetBytes {
                mime_type: mime.to_string(),
                data,
            }));
        }
        if let Ok(page0) = self.render_fixed_page(0, 1.0) {
            return Ok(Some(AssetBytes {
                mime_type: page0.mime_type,
                data: page0.image_bytes,
            }));
        }
        Ok(None)
    }

    fn extract_plain_text(&self, section: usize) -> YomiriResult<String> {
        let (_, plain, _, _) = self.render_page_internal(section)?;
        Ok(plain)
    }

    fn page_dimensions(&self) -> Vec<(u32, u32)> {
        self.pages
            .iter()
            .map(|p| {
                (
                    (p.width_mm * MM_TO_PX).round().max(1.0) as u32,
                    (p.height_mm * MM_TO_PX).round().max(1.0) as u32,
                )
            })
            .collect()
    }
}

fn parent_dir(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => String::new(),
    }
}

fn read_zip_bytes_ci(archive: &mut ZipArchive<File>, target: &str) -> YomiriResult<Vec<u8>> {
    let want = target.trim_start_matches('/').replace('\\', "/");
    if let Ok(mut e) = archive.by_name(&want) {
        let mut buf = Vec::with_capacity(usize::try_from(e.size()).unwrap_or(0));
        e.read_to_end(&mut buf)?;
        return Ok(buf);
    }
    let want_low = want.to_ascii_lowercase();
    let mut matched_name = None;
    for i in 0..archive.len() {
        if let Ok(e) = archive.by_index(i)
            && e.name()
                .trim_start_matches('/')
                .replace('\\', "/")
                .to_ascii_lowercase()
                == want_low
        {
            matched_name = Some(e.name().to_string());
            break;
        }
    }
    let Some(real_name) = matched_name else {
        return Err(YomiriError::NotFound(format!(
            "Entri OFD tidak ditemukan: {target}"
        )));
    };
    let mut e = archive
        .by_name(&real_name)
        .map_err(|err| YomiriError::NotFound(err.to_string()))?;
    let mut buf = Vec::with_capacity(usize::try_from(e.size()).unwrap_or(0));
    e.read_to_end(&mut buf)?;
    Ok(buf)
}

fn read_zip_str_ci(archive: &mut ZipArchive<File>, target: &str) -> YomiriResult<String> {
    let bytes = read_zip_bytes_ci(archive, target)?;
    Ok(decode_text_auto(&bytes).0)
}

fn attr_local(e: &BytesStart<'_>, name: &str) -> Option<String> {
    for a in e.attributes().flatten() {
        if a.key
            .local_name()
            .as_ref()
            .eq_ignore_ascii_case(name.as_bytes())
            && let Ok(v) = a.unescape_value()
        {
            return Some(v.into_owned());
        }
    }
    None
}

fn parse_ofd_root(
    xml: &str,
    fallback_title: String,
) -> (BookMetadata, Vec<String>, Option<String>) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut tag = String::new();
    let mut meta = BookMetadata {
        title: fallback_title,
        layout: LayoutMode::Fixed,
        ..BookMetadata::default()
    };
    let mut roots = Vec::new();
    let mut cover = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                tag = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
            }
            Ok(Event::End(_)) => tag.clear(),
            Ok(Event::Text(t)) => {
                let v = t
                    .unescape()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if v.is_empty() {
                    continue;
                }
                match tag.as_str() {
                    "title" => meta.title = v,
                    "author" => meta.author = v,
                    "subject" => meta.subject = Some(v),
                    "abstract" => meta.description = Some(v),
                    "creationdate" | "moddate" if meta.published_at.is_none() => {
                        meta.published_at = Some(v);
                    }
                    "creator" if meta.publisher.is_none() => meta.publisher = Some(v),
                    "cover" => cover = Some(v),
                    "docroot" => roots.push(v),
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    (meta, roots, cover)
}

#[derive(Debug, Clone)]
struct RawOfdOutline {
    title: String,
    page_id: Option<String>,
    children: Vec<RawOfdOutline>,
}

struct ParsedOfdDoc {
    default_w_mm: f32,
    default_h_mm: f32,
    public_res: Vec<String>,
    doc_res: Vec<String>,
    templates: Vec<(String, OfdTemplateDef)>,
    pages: Vec<(String, String)>,
    outlines: Vec<RawOfdOutline>,
}

fn parse_ofd_document_xml(xml: &str, doc_dir: &str) -> ParsedOfdDoc {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut res = ParsedOfdDoc {
        default_w_mm: 210.0,
        default_h_mm: 297.0,
        public_res: Vec::new(),
        doc_res: Vec::new(),
        templates: Vec::new(),
        pages: Vec::new(),
        outlines: Vec::new(),
    };
    let mut tag = String::new();
    let mut outline_stack: Vec<RawOfdOutline> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                match local.as_str() {
                    "TemplatePage" => {
                        if let (Some(id), Some(loc)) =
                            (attr_local(&e, "ID"), attr_local(&e, "BaseLoc"))
                        {
                            res.templates.push((
                                id,
                                OfdTemplateDef {
                                    content_path: resolve_relative_path(doc_dir, &loc),
                                    default_zorder: attr_local(&e, "ZOrder")
                                        .unwrap_or_else(|| "Background".to_string()),
                                },
                            ));
                        }
                    }
                    "Page" => {
                        if let (Some(id), Some(loc)) =
                            (attr_local(&e, "ID"), attr_local(&e, "BaseLoc"))
                        {
                            res.pages.push((id, loc));
                        }
                    }
                    "OutlineElem" => {
                        outline_stack.push(RawOfdOutline {
                            title: attr_local(&e, "Title").unwrap_or_default(),
                            page_id: None,
                            children: Vec::new(),
                        });
                    }
                    "Dest" => {
                        if let Some(pid) = attr_local(&e, "PageID")
                            && let Some(top) = outline_stack.last_mut()
                            && top.page_id.is_none()
                        {
                            top.page_id = Some(pid);
                        }
                    }
                    _ => {}
                }
                tag = local.to_ascii_lowercase();
            }
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"TemplatePage" => {
                    if let (Some(id), Some(loc)) = (attr_local(&e, "ID"), attr_local(&e, "BaseLoc"))
                    {
                        res.templates.push((
                            id,
                            OfdTemplateDef {
                                content_path: resolve_relative_path(doc_dir, &loc),
                                default_zorder: attr_local(&e, "ZOrder")
                                    .unwrap_or_else(|| "Background".to_string()),
                            },
                        ));
                    }
                }
                b"Page" => {
                    if let (Some(id), Some(loc)) = (attr_local(&e, "ID"), attr_local(&e, "BaseLoc"))
                    {
                        res.pages.push((id, loc));
                    }
                }
                b"Dest" => {
                    if let Some(pid) = attr_local(&e, "PageID")
                        && let Some(top) = outline_stack.last_mut()
                        && top.page_id.is_none()
                    {
                        top.page_id = Some(pid);
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) => {
                let v = t
                    .unescape()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if v.is_empty() {
                    continue;
                }
                match tag.as_str() {
                    "physicalbox" => {
                        if let Some((_, _, w, h)) = parse_box4(&v) {
                            res.default_w_mm = w;
                            res.default_h_mm = h;
                        }
                    }
                    "publicres" => res.public_res.push(resolve_relative_path(doc_dir, &v)),
                    "documentres" => res.doc_res.push(resolve_relative_path(doc_dir, &v)),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                if e.local_name().as_ref() == b"OutlineElem"
                    && let Some(finished) = outline_stack.pop()
                {
                    if let Some(parent) = outline_stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        res.outlines.push(finished);
                    }
                }
                tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    res
}

fn parse_ofd_res(
    xml: &str,
    res_dir: &str,
    fonts: &mut HashMap<String, OfdFont>,
    medias: &mut HashMap<String, String>,
) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut base_loc = String::new();
    let mut cur_font_id: Option<String> = None;
    let mut cur_media_id: Option<String> = None;
    let mut tag = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                match local.as_str() {
                    "Res" => {
                        base_loc = attr_local(&e, "BaseLoc").unwrap_or_default();
                    }
                    "Font" => {
                        if let Some(id) = attr_local(&e, "ID") {
                            let name = attr_local(&e, "FontName")
                                .or_else(|| attr_local(&e, "FamilyName"))
                                .unwrap_or_else(|| "sans-serif".to_string());
                            let bold = attr_local(&e, "Bold")
                                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                            let italic = attr_local(&e, "Italic")
                                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                            fonts.insert(
                                id.clone(),
                                OfdFont {
                                    name,
                                    bold,
                                    italic,
                                    font_file: None,
                                },
                            );
                            cur_font_id = Some(id);
                        }
                    }
                    "MultiMedia" => {
                        cur_media_id = attr_local(&e, "ID");
                    }
                    _ => {}
                }
                tag = local.to_ascii_lowercase();
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"Font" => {
                if let Some(id) = attr_local(&e, "ID") {
                    let name = attr_local(&e, "FontName")
                        .or_else(|| attr_local(&e, "FamilyName"))
                        .unwrap_or_else(|| "sans-serif".to_string());
                    let bold =
                        attr_local(&e, "Bold").is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    let italic =
                        attr_local(&e, "Italic").is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    fonts.insert(
                        id,
                        OfdFont {
                            name,
                            bold,
                            italic,
                            font_file: None,
                        },
                    );
                }
            }
            Ok(Event::Text(t)) => {
                let v = t
                    .unescape()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if v.is_empty() {
                    continue;
                }
                let res_base = if base_loc.is_empty() {
                    res_dir.to_string()
                } else {
                    resolve_relative_path(res_dir, &base_loc)
                };
                if tag == "fontfile"
                    && let Some(ref fid) = cur_font_id
                    && let Some(f) = fonts.get_mut(fid)
                {
                    f.font_file = Some(resolve_relative_path(&res_base, &v));
                } else if tag == "mediafile"
                    && let Some(ref mid) = cur_media_id
                {
                    medias.insert(mid.clone(), resolve_relative_path(&res_base, &v));
                }
            }
            Ok(Event::End(e)) => {
                match e.local_name().as_ref() {
                    b"Font" => cur_font_id = None,
                    b"MultiMedia" => cur_media_id = None,
                    _ => {}
                }
                tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn sniff_ofd_page_box(xml: &str) -> Option<(f32, f32)> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut in_pbox = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"PhysicalBox" => in_pbox = true,
            Ok(Event::Text(t)) if in_pbox => {
                if let Ok(v) = t.unescape()
                    && let Some((_, _, w, h)) = parse_box4(&v)
                {
                    return Some((w, h));
                }
                return None;
            }
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"Content" => return None,
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

#[derive(Debug, Clone)]
struct OfdTextCode {
    x_mm: f32,
    y_mm: f32,
    delta_x: String,
    delta_y: String,
    text: String,
}

#[derive(Debug, Clone)]
struct OfdTextObj {
    boundary: (f32, f32, f32, f32),
    font_id: String,
    size_mm: f32,
    weight: u32,
    italic: bool,
    ctm: Option<[f32; 6]>,
    fill_color: Option<String>,
    text_codes: Vec<OfdTextCode>,
}

#[derive(Debug, Clone)]
struct OfdPathObj {
    boundary: (f32, f32, f32, f32),
    stroke: bool,
    fill: bool,
    line_width: f32,
    ctm: Option<[f32; 6]>,
    stroke_color: Option<String>,
    fill_color: Option<String>,
    abbreviated_data: String,
}

#[derive(Debug, Clone)]
struct OfdImageObj {
    boundary: (f32, f32, f32, f32),
    resource_id: String,
    ctm: Option<[f32; 6]>,
}

#[derive(Debug, Clone)]
enum OfdObject {
    Text(OfdTextObj),
    Path(OfdPathObj),
    Image(OfdImageObj),
}

#[derive(Debug, Clone)]
struct OfdLayer {
    kind: String,
    objects: Vec<OfdObject>,
}

struct ParsedOfdPage {
    template_refs: Vec<(String, String)>,
    layers: Vec<OfdLayer>,
}

fn parse_ofd_page_content(xml: &str) -> ParsedOfdPage {
    let mut reader = Reader::from_str(xml);
    // IMPORTANT: Do NOT trim text inside `<ofd:TextCode>`!
    let mut buf = Vec::new();
    let mut template_refs = Vec::new();
    let mut layers: Vec<OfdLayer> = Vec::new();
    let mut cur_layer: Option<OfdLayer> = None;
    let mut cur_text: Option<OfdTextObj> = None;
    let mut cur_tc: Option<OfdTextCode> = None;
    let mut cur_path: Option<OfdPathObj> = None;
    let mut in_abbrev = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"Template" => {
                    if let Some(tid) = attr_local(&e, "TemplateID") {
                        template_refs.push((tid, attr_local(&e, "ZOrder").unwrap_or_default()));
                    }
                }
                b"Layer" => {
                    cur_layer = Some(OfdLayer {
                        kind: attr_local(&e, "Type").unwrap_or_else(|| "Body".to_string()),
                        objects: Vec::new(),
                    });
                }
                b"TextObject" => {
                    cur_text = Some(OfdTextObj {
                        boundary: attr_local(&e, "Boundary")
                            .and_then(|s| parse_box4(&s))
                            .unwrap_or((0.0, 0.0, 210.0, 297.0)),
                        font_id: attr_local(&e, "Font").unwrap_or_default(),
                        size_mm: attr_local(&e, "Size")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(3.5),
                        weight: attr_local(&e, "Weight")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(400),
                        italic: attr_local(&e, "Italic")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true")),
                        ctm: attr_local(&e, "CTM").and_then(|s| parse_ctm6(&s)),
                        fill_color: None,
                        text_codes: Vec::new(),
                    });
                }
                b"TextCode" if cur_text.is_some() => {
                    cur_tc = Some(OfdTextCode {
                        x_mm: attr_local(&e, "X")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0),
                        y_mm: attr_local(&e, "Y")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.0),
                        delta_x: attr_local(&e, "DeltaX").unwrap_or_default(),
                        delta_y: attr_local(&e, "DeltaY").unwrap_or_default(),
                        text: String::new(),
                    });
                }
                b"PathObject" => {
                    cur_path = Some(OfdPathObj {
                        boundary: attr_local(&e, "Boundary")
                            .and_then(|s| parse_box4(&s))
                            .unwrap_or((0.0, 0.0, 210.0, 297.0)),
                        stroke: !attr_local(&e, "Stroke")
                            .is_some_and(|v| v.eq_ignore_ascii_case("false")),
                        fill: attr_local(&e, "Fill")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true")),
                        line_width: attr_local(&e, "LineWidth")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.353),
                        ctm: attr_local(&e, "CTM").and_then(|s| parse_ctm6(&s)),
                        stroke_color: None,
                        fill_color: None,
                        abbreviated_data: String::new(),
                    });
                }
                b"AbbreviatedData" if cur_path.is_some() => in_abbrev = true,
                b"FillColor" => {
                    if let Some(col) = attr_local(&e, "Value").and_then(|v| parse_ofd_color(&v)) {
                        if let Some(to) = cur_text.as_mut() {
                            to.fill_color = Some(col);
                        } else if let Some(po) = cur_path.as_mut() {
                            po.fill_color = Some(col);
                        }
                    }
                }
                b"StrokeColor" => {
                    if let Some(col) = attr_local(&e, "Value").and_then(|v| parse_ofd_color(&v))
                        && let Some(po) = cur_path.as_mut()
                    {
                        po.stroke_color = Some(col);
                    }
                }
                b"ImageObject" => {
                    if let (Some(layer), Some(rid)) =
                        (cur_layer.as_mut(), attr_local(&e, "ResourceID"))
                    {
                        layer.objects.push(OfdObject::Image(OfdImageObj {
                            boundary: attr_local(&e, "Boundary")
                                .and_then(|s| parse_box4(&s))
                                .unwrap_or((0.0, 0.0, 100.0, 100.0)),
                            resource_id: rid,
                            ctm: attr_local(&e, "CTM").and_then(|s| parse_ctm6(&s)),
                        }));
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"Template" => {
                    if let Some(tid) = attr_local(&e, "TemplateID") {
                        template_refs.push((tid, attr_local(&e, "ZOrder").unwrap_or_default()));
                    }
                }
                b"FillColor" => {
                    if let Some(col) = attr_local(&e, "Value").and_then(|v| parse_ofd_color(&v)) {
                        if let Some(to) = cur_text.as_mut() {
                            to.fill_color = Some(col);
                        } else if let Some(po) = cur_path.as_mut() {
                            po.fill_color = Some(col);
                        }
                    }
                }
                b"StrokeColor" => {
                    if let Some(col) = attr_local(&e, "Value").and_then(|v| parse_ofd_color(&v))
                        && let Some(po) = cur_path.as_mut()
                    {
                        po.stroke_color = Some(col);
                    }
                }
                b"ImageObject" => {
                    if let (Some(layer), Some(rid)) =
                        (cur_layer.as_mut(), attr_local(&e, "ResourceID"))
                    {
                        layer.objects.push(OfdObject::Image(OfdImageObj {
                            boundary: attr_local(&e, "Boundary")
                                .and_then(|s| parse_box4(&s))
                                .unwrap_or((0.0, 0.0, 100.0, 100.0)),
                            resource_id: rid,
                            ctm: attr_local(&e, "CTM").and_then(|s| parse_ctm6(&s)),
                        }));
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if let Ok(s) = t.unescape() {
                    if let Some(tc) = cur_tc.as_mut() {
                        tc.text.push_str(&s);
                    } else if in_abbrev && let Some(po) = cur_path.as_mut() {
                        po.abbreviated_data.push_str(&s);
                    }
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"TextCode" => {
                    if let (Some(to), Some(tc)) = (cur_text.as_mut(), cur_tc.take()) {
                        to.text_codes.push(tc);
                    }
                }
                b"TextObject" => {
                    if let (Some(layer), Some(to)) = (cur_layer.as_mut(), cur_text.take()) {
                        layer.objects.push(OfdObject::Text(to));
                    }
                }
                b"AbbreviatedData" => in_abbrev = false,
                b"PathObject" => {
                    if let (Some(layer), Some(po)) = (cur_layer.as_mut(), cur_path.take()) {
                        layer.objects.push(OfdObject::Path(po));
                    }
                }
                b"Layer" => {
                    if let Some(layer) = cur_layer.take() {
                        layers.push(layer);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    ParsedOfdPage {
        template_refs,
        layers,
    }
}

fn convert_ofd_outlines(
    items: &[RawOfdOutline],
    page_by_id: &HashMap<String, usize>,
    seq: &mut usize,
) -> Vec<TocNode> {
    let mut out = Vec::new();
    for item in items {
        *seq += 1;
        let id = format!("ofd-toc-{}", *seq);
        let children = convert_ofd_outlines(&item.children, page_by_id, seq);
        let sec_idx = item
            .page_id
            .as_deref()
            .and_then(|pid| page_by_id.get(pid).copied())
            .or_else(|| children.first().and_then(|c| c.section_index));
        let href = sec_idx.map(|i| format!("page-{i}")).unwrap_or_default();
        if !item.title.is_empty() {
            out.push(TocNode {
                id,
                label: item.title.clone(),
                href,
                section_index: sec_idx,
                children,
            });
        }
    }
    out
}

fn parse_box4(s: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = s
        .split_whitespace()
        .filter_map(|p| p.parse::<f32>().ok())
        .collect();
    if nums.len() >= 4 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

fn parse_ctm6(s: &str) -> Option<[f32; 6]> {
    let nums: Vec<f32> = s
        .split_whitespace()
        .filter_map(|p| p.parse::<f32>().ok())
        .collect();
    if nums.len() >= 6 {
        Some([nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]])
    } else {
        None
    }
}

fn parse_ofd_color(s: &str) -> Option<String> {
    let nums: Vec<u8> = s
        .split_whitespace()
        .filter_map(|p| p.parse::<f32>().ok())
        .map(|v| v.clamp(0.0, 255.0).round() as u8)
        .collect();
    match nums.as_slice() {
        [g] => Some(format!("#{g:02x}{g:02x}{g:02x}")),
        [r, g, b, ..] => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => None,
    }
}

/// Expands GB/T 33190 `DeltaX`/`DeltaY` RLE tokens (`g <count> <value>`) with short-list repeat fallback.
fn expand_ofd_deltas(raw: &str, char_count: usize) -> Vec<f32> {
    if raw.trim().is_empty() || char_count <= 1 {
        return Vec::new();
    }
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut vals = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i] == "g" && i + 2 < tokens.len() {
            let count = tokens[i + 1].parse::<usize>().unwrap_or(0).min(char_count);
            let step = tokens[i + 2].parse::<f32>().unwrap_or(0.0);
            for _ in 0..count {
                vals.push(step);
            }
            i += 3;
        } else {
            if let Ok(v) = tokens[i].parse::<f32>() {
                vals.push(v);
            }
            i += 1;
        }
    }
    // Real-world quirk: short delta list repeats last positive delta
    if !vals.is_empty() && vals.len() < char_count - 1 {
        let last_pos = vals.iter().rev().copied().find(|&v| v > 0.0).unwrap_or(0.0);
        while vals.len() < char_count - 1 {
            vals.push(last_pos);
        }
    }
    vals
}

/// Translates GB/T 33190 `AbbreviatedData` (`S/M->M`, `L->L`, `Q->Q`, `B->C`, `A->A`, `C->Z`) to px SVG `d`.
fn translate_ofd_abbreviated_data(raw: &str) -> String {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let px = |s: &str| -> String {
        s.parse::<f32>()
            .map(|v| format!("{:.2}", v * MM_TO_PX))
            .unwrap_or_else(|_| "0".to_string())
    };
    while i < tokens.len() {
        match tokens[i] {
            "S" | "M" if i + 2 < tokens.len() => {
                out.push_str(&format!("M {} {} ", px(tokens[i + 1]), px(tokens[i + 2])));
                i += 3;
            }
            "L" if i + 2 < tokens.len() => {
                out.push_str(&format!("L {} {} ", px(tokens[i + 1]), px(tokens[i + 2])));
                i += 3;
            }
            "Q" if i + 4 < tokens.len() => {
                out.push_str(&format!(
                    "Q {} {} {} {} ",
                    px(tokens[i + 1]),
                    px(tokens[i + 2]),
                    px(tokens[i + 3]),
                    px(tokens[i + 4])
                ));
                i += 5;
            }
            "B" if i + 6 < tokens.len() => {
                out.push_str(&format!(
                    "C {} {} {} {} {} {} ",
                    px(tokens[i + 1]),
                    px(tokens[i + 2]),
                    px(tokens[i + 3]),
                    px(tokens[i + 4]),
                    px(tokens[i + 5]),
                    px(tokens[i + 6])
                ));
                i += 7;
            }
            "A" if i + 7 < tokens.len() => {
                out.push_str(&format!(
                    "A {} {} {} {} {} {} {} ",
                    px(tokens[i + 1]),
                    px(tokens[i + 2]),
                    tokens[i + 3],
                    tokens[i + 4],
                    tokens[i + 5],
                    px(tokens[i + 6]),
                    px(tokens[i + 7])
                ));
                i += 8;
            }
            "C" => {
                out.push_str("Z ");
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn parses_ofd_metadata_outlines_delta_rle_and_renders_svg() {
        let tmp = NamedTempFile::new().unwrap();
        {
            let mut zip = ZipWriter::new(tmp.reopen().unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("OFD.xml", opts).unwrap();
            zip.write_all(
                br#"<ofd:OFD xmlns:ofd="http://www.ofdspec.org/2016">
                <ofd:DocBody><ofd:DocInfo><ofd:Title>Dokumen OFD</ofd:Title><ofd:Author>Tim</ofd:Author></ofd:DocInfo>
                <ofd:DocRoot>Doc_0/Document.xml</ofd:DocRoot></ofd:DocBody></ofd:OFD>"#,
            )
            .unwrap();
            zip.start_file("Doc_0/Document.xml", opts).unwrap();
            zip.write_all(
                br#"<ofd:Document xmlns:ofd="http://www.ofdspec.org/2016">
                <ofd:CommonData><ofd:PageArea><ofd:PhysicalBox>0 0 210 297</ofd:PhysicalBox></ofd:PageArea></ofd:CommonData>
                <ofd:Pages><ofd:Page ID="1" BaseLoc="Pages/Page_0/Content.xml"/></ofd:Pages>
                <ofd:Outlines><ofd:OutlineElem Title="Bab Awal"><ofd:Actions><ofd:Action Event="CLICK"><ofd:Goto><ofd:Dest PageID="1"/></ofd:Goto></ofd:Action></ofd:Actions></ofd:OutlineElem></ofd:Outlines>
                </ofd:Document>"#,
            )
            .unwrap();
            zip.start_file("Doc_0/Pages/Page_0/Content.xml", opts)
                .unwrap();
            zip.write_all(
                r#"<ofd:Page xmlns:ofd="http://www.ofdspec.org/2016"><ofd:Content><ofd:Layer ID="1" Type="Body">
                <ofd:TextObject ID="2" Boundary="10 20 100 10" Font="1" Size="4"><ofd:TextCode X="0" Y="4" DeltaX="g 3 4.0">中文测试</ofd:TextCode></ofd:TextObject>
                <ofd:PathObject ID="3" Boundary="10 35 80 10" Stroke="true"><ofd:AbbreviatedData>M 0 0 L 50 0 C</ofd:AbbreviatedData></ofd:PathObject>
                </ofd:Layer></ofd:Content></ofd:Page>"#.as_bytes(),
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = OfdDocument::open(tmp.path()).expect("open ofd");
        assert_eq!(doc.metadata().title, "Dokumen OFD");
        assert_eq!(doc.toc()[0].label, "Bab Awal");
        let page = doc.render_fixed_page(0, 1.0).unwrap();
        assert_eq!(page.mime_type, "image/svg+xml");
        let svg = String::from_utf8(page.image_bytes).unwrap();
        assert!(svg.contains("中文测试"));
        assert!(svg.contains("Z"));
        assert_eq!(doc.extract_plain_text(0).unwrap(), "中文测试");
    }
}
