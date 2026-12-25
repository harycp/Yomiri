//! Multi-format annotation export (`md`, `csv` RFC-4180, `json`, `txt`, `html`, selectable-text vector `pdf`)
//! with multi-book ZIP bundling, plus round-trip `.json`/`.csv` import with MD5 fallback & deduplication.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::Write,
    path::Path,
};

use chrono::Utc;
use yomiri_models::{
    Book, Bookmark, YomiriError, YomiriResult, HighlightStyle, ImportReport, Note,
    NoteContentFormat, NoteFilter,
};
use serde::{Deserialize, Serialize};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::StorageEngine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedAnnotationRecord {
    pub id: String,
    pub book_id: String,
    pub book_title: String,
    pub book_author: String,
    pub book_md5: String,
    pub chapter_title: String,
    pub chapter_index: i32,
    pub quote_text: String,
    pub note_content: String,
    pub content_format: NoteContentFormat,
    pub highlight_style: HighlightStyle,
    pub color_hex: String,
    pub percentage: f64,
    pub cfi: Option<String>,
    pub range_json: String,
    pub tags: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedAnnotationBundle {
    pub schema_version: u32,
    pub exported_at: String,
    pub notes: Vec<ExportedAnnotationRecord>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
}

impl StorageEngine {
    /// Exports notes/highlights (and bookmarks in JSON) into `md`, `csv`, `json`, `txt`, `html`, or `pdf`.
    /// When `dest_path` ends with `.zip` and records span multiple books, creates a bundle with
    /// `all.<ext>` plus one file per book.
    pub fn export_annotations(
        &self,
        book_id: Option<&str>,
        format: &str,
        dest_path: &Path,
    ) -> YomiriResult<usize> {
        let fmt = format.trim().to_ascii_lowercase();
        if !matches!(fmt.as_str(), "md" | "csv" | "json" | "txt" | "html" | "pdf") {
            return Err(YomiriError::UnsupportedFormat(format!(
                "Format ekspor tidak didukung: {fmt}"
            )));
        }

        let books = self.list_books(false)?;
        let book_map: HashMap<String, Book> =
            books.into_iter().map(|b| (b.id.clone(), b)).collect();

        let notes = self.list_notes(&NoteFilter {
            book_id: book_id.map(str::to_string),
            sort_by: Some("progress_asc".to_string()),
            ..Default::default()
        })?;
        let bookmarks = self.list_bookmarks(book_id)?;

        let records: Vec<ExportedAnnotationRecord> = notes
            .into_iter()
            .map(|n| {
                let book = book_map.get(&n.book_id);
                ExportedAnnotationRecord {
                    id: n.id,
                    book_id: n.book_id,
                    book_title: book
                        .map(|b| b.title.clone())
                        .unwrap_or_else(|| "Tanpa Judul".to_string()),
                    book_author: book.map(|b| b.author.clone()).unwrap_or_default(),
                    book_md5: book.map(|b| b.md5.clone()).unwrap_or_default(),
                    chapter_title: n.chapter_title,
                    chapter_index: n.chapter_index,
                    quote_text: n.quote_text,
                    note_content: n.note_content,
                    content_format: n.content_format,
                    highlight_style: n.highlight_style,
                    color_hex: n.color_hex,
                    percentage: n.percentage,
                    cfi: n.cfi,
                    range_json: n.range_json,
                    tags: n.tags,
                    created_at: n.created_at.to_rfc3339(),
                }
            })
            .collect();

        let count = records.len();
        let is_zip_target = dest_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);

        if is_zip_target {
            let mut by_book: BTreeMap<String, Vec<ExportedAnnotationRecord>> = BTreeMap::new();
            for rec in &records {
                by_book
                    .entry(rec.book_id.clone())
                    .or_default()
                    .push(rec.clone());
            }

            let file = File::create(dest_path)?;
            let mut zip = ZipWriter::new(file);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            let all_bytes = render_records_bytes(&records, &bookmarks, &fmt)?;
            zip.start_file(format!("all.{fmt}"), options)
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            zip.write_all(&all_bytes)?;

            for (bid, book_recs) in by_book {
                let book_bms: Vec<Bookmark> = bookmarks
                    .iter()
                    .filter(|bm| bm.book_id == bid)
                    .cloned()
                    .collect();
                let title = book_recs
                    .first()
                    .map(|r| sanitize_export_filename(&r.book_title))
                    .unwrap_or_else(|| bid.clone());
                let bytes = render_records_bytes(&book_recs, &book_bms, &fmt)?;
                zip.start_file(format!("{title}.{fmt}"), options)
                    .map_err(|e| YomiriError::StorageError(e.to_string()))?;
                zip.write_all(&bytes)?;
            }

            zip.finish()
                .map_err(|e| YomiriError::StorageError(e.to_string()))?;
            return Ok(count);
        }

        let bytes = render_records_bytes(&records, &bookmarks, &fmt)?;
        fs::write(dest_path, bytes)?;
        Ok(count)
    }

    /// Round-trip import of `.json` or `.csv` annotations with `book_id` -> `book_md5` fallback & deduplication.
    pub fn import_annotations_from_file(&self, source_path: &Path) -> YomiriResult<ImportReport> {
        let raw = fs::read_to_string(source_path)?;
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let (records, bookmarks) = if ext == "json" {
            parse_json_import(&raw)?
        } else if ext == "csv" {
            (parse_csv_import(&raw)?, Vec::new())
        } else {
            return Err(YomiriError::UnsupportedFormat(format!(
                "Format impor tidak didukung: .{ext} (gunakan .json atau .csv)"
            )));
        };

        let books = self.list_books(false)?;
        let by_id: HashMap<String, String> =
            books.iter().map(|b| (b.id.clone(), b.id.clone())).collect();
        let by_md5: HashMap<String, String> = books
            .iter()
            .filter(|b| !b.md5.is_empty())
            .map(|b| (b.md5.to_ascii_lowercase(), b.id.clone()))
            .collect();

        let existing_notes = self.list_notes(&NoteFilter::default())?;
        let mut seen_ids: HashSet<String> = existing_notes.iter().map(|n| n.id.clone()).collect();
        let mut seen_fingerprints: HashSet<(String, String, String)> = existing_notes
            .iter()
            .map(|n| {
                (
                    n.book_id.clone(),
                    n.quote_text.trim().to_string(),
                    n.note_content.trim().to_string(),
                )
            })
            .collect();

        let mut report = ImportReport::default();
        let mut unmatched_set: HashSet<String> = HashSet::new();

        for rec in records {
            let target_book_id = by_id
                .get(&rec.book_id)
                .or_else(|| by_md5.get(&rec.book_md5.to_ascii_lowercase()))
                .cloned();

            let Some(book_id) = target_book_id else {
                let label = if !rec.book_title.is_empty() {
                    rec.book_title.clone()
                } else {
                    rec.book_id.clone()
                };
                unmatched_set.insert(label);
                continue;
            };

            let fp = (
                book_id.clone(),
                rec.quote_text.trim().to_string(),
                rec.note_content.trim().to_string(),
            );
            if (!rec.id.is_empty() && seen_ids.contains(&rec.id)) || seen_fingerprints.contains(&fp)
            {
                report.skipped_duplicates += 1;
                continue;
            }

            let created = chrono::DateTime::parse_from_rfc3339(&rec.created_at)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());

            let note = Note {
                id: rec.id.clone(),
                book_id: book_id.clone(),
                user_id: None,
                chapter_title: rec.chapter_title,
                chapter_index: rec.chapter_index,
                quote_text: rec.quote_text,
                cfi: rec.cfi,
                range_json: if rec.range_json.trim().is_empty() {
                    "{}".to_string()
                } else {
                    rec.range_json
                },
                note_content: rec.note_content,
                content_format: rec.content_format,
                percentage: rec.percentage,
                highlight_style: rec.highlight_style,
                color_hex: if rec.color_hex.trim().is_empty() {
                    "#e5c07b".to_string()
                } else {
                    rec.color_hex
                },
                tags: rec.tags,
                created_at: created,
                updated_at: Utc::now(),
                deleted_at: None,
            };

            let saved = self.upsert_note(&note)?;
            seen_ids.insert(saved.id);
            seen_fingerprints.insert(fp);
            report.imported_notes += 1;
        }

        for bm in bookmarks {
            if !by_id.contains_key(&bm.book_id) {
                continue;
            }
            self.create_bookmark(&bm)?;
            report.imported_bookmarks += 1;
        }

        report.unmatched_books = unmatched_set.into_iter().collect();
        report.unmatched_books.sort();
        Ok(report)
    }
}

fn render_records_bytes(
    records: &[ExportedAnnotationRecord],
    bookmarks: &[Bookmark],
    fmt: &str,
) -> YomiriResult<Vec<u8>> {
    match fmt {
        "json" => {
            let bundle = ExportedAnnotationBundle {
                schema_version: 1,
                exported_at: Utc::now().to_rfc3339(),
                notes: records.to_vec(),
                bookmarks: bookmarks.to_vec(),
            };
            let json = serde_json::to_string_pretty(&bundle)?;
            Ok(json.into_bytes())
        }
        "csv" => Ok(render_csv(records).into_bytes()),
        "md" => Ok(render_markdown(records).into_bytes()),
        "txt" => Ok(render_plain_text(records).into_bytes()),
        "html" => Ok(render_standalone_html(records).into_bytes()),
        "pdf" => Ok(render_selectable_vector_pdf(records)),
        _ => Err(YomiriError::UnsupportedFormat(fmt.to_string())),
    }
}

/// True RFC-4180 CSV encoder with UTF-8 BOM (`\u{FEFF}`).
pub fn render_csv(records: &[ExportedAnnotationRecord]) -> String {
    let mut out = String::from("\u{FEFF}");
    out.push_str(
        "id,book_id,book_title,book_author,book_md5,chapter_title,chapter_index,percentage,highlight_style,color_hex,tags,quote_text,note_content,content_format,cfi,created_at\r\n",
    );
    for r in records {
        let cells = [
            r.id.as_str(),
            r.book_id.as_str(),
            r.book_title.as_str(),
            r.book_author.as_str(),
            r.book_md5.as_str(),
            r.chapter_title.as_str(),
            &r.chapter_index.to_string(),
            &format!("{:.2}", r.percentage),
            r.highlight_style.as_str(),
            r.color_hex.as_str(),
            &r.tags.join("|"),
            r.quote_text.as_str(),
            r.note_content.as_str(),
            r.content_format.as_str(),
            r.cfi.as_deref().unwrap_or(""),
            r.created_at.as_str(),
        ];
        for (idx, cell) in cells.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(&escape_csv_cell(cell));
        }
        out.push_str("\r\n");
    }
    out
}

fn escape_csv_cell(cell: &str) -> String {
    if cell.contains(',') || cell.contains('"') || cell.contains('\n') || cell.contains('\r') {
        let doubled = cell.replace('"', "\"\"");
        format!("\"{doubled}\"")
    } else {
        cell.to_string()
    }
}

fn render_markdown(records: &[ExportedAnnotationRecord]) -> String {
    let mut out = String::from("# Yomiri — Catatan & Sorotan\n\n");
    let mut grouped: BTreeMap<(&str, &str), Vec<&ExportedAnnotationRecord>> = BTreeMap::new();
    for r in records {
        grouped
            .entry((r.book_title.as_str(), r.book_author.as_str()))
            .or_default()
            .push(r);
    }

    for ((title, author), items) in grouped {
        out.push_str(&format!("## {title}\n"));
        if !author.is_empty() {
            out.push_str(&format!("*{author}*\n"));
        }
        out.push('\n');
        let mut last_chapter = "";
        for r in items {
            if !r.chapter_title.is_empty() && r.chapter_title != last_chapter {
                out.push_str(&format!("### {}\n\n", r.chapter_title));
                last_chapter = &r.chapter_title;
            }
            if !r.quote_text.trim().is_empty() {
                for line in r.quote_text.lines() {
                    out.push_str(&format!("> {line}\n"));
                }
                out.push('\n');
            }
            if !r.note_content.trim().is_empty() {
                out.push_str(&format!("**Catatan:** {}\n\n", r.note_content.trim()));
            }
            let tags_str = if r.tags.is_empty() {
                String::new()
            } else {
                format!(" · Tag: {}", r.tags.join(", "))
            };
            out.push_str(&format!(
                "*{} · {:.1}% · {} ({}){}*\n\n---\n\n",
                r.created_at.get(..10).unwrap_or(&r.created_at),
                r.percentage,
                r.highlight_style.as_str(),
                r.color_hex,
                tags_str
            ));
        }
    }
    out
}

fn render_plain_text(records: &[ExportedAnnotationRecord]) -> String {
    let mut out =
        String::from("YOMIRI — CATATAN & SOROTAN\n========================================\n\n");
    for r in records {
        out.push_str(&format!("{} — {}\n", r.book_title, r.book_author));
        if !r.chapter_title.is_empty() {
            out.push_str(&format!(
                "Bab: {} ({:.1}%)\n",
                r.chapter_title, r.percentage
            ));
        }
        if !r.quote_text.trim().is_empty() {
            out.push_str(&format!("\"{}\"\n", r.quote_text.trim()));
        }
        if !r.note_content.trim().is_empty() {
            out.push_str(&format!("Catatan: {}\n", r.note_content.trim()));
        }
        if !r.tags.is_empty() {
            out.push_str(&format!("Tag: {}\n", r.tags.join(", ")));
        }
        out.push_str("----------------------------------------\n\n");
    }
    out
}

fn render_standalone_html(records: &[ExportedAnnotationRecord]) -> String {
    let mut body = String::new();
    for r in records {
        let tags_html: String = r
            .tags
            .iter()
            .map(|t| format!("<span class=\"tag\">{}</span>", escape_html(t)))
            .collect();
        let note_html = if r.note_content.trim().is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"note\">{}</div>",
                escape_html(r.note_content.trim()).replace('\n', "<br />")
            )
        };
        body.push_str(&format!(
            "<article class=\"card\">\
                <div class=\"meta\"><strong>{}</strong> · {} · {:.1}%</div>\
                <blockquote style=\"border-left-color:{}\">{}</blockquote>\
                {}\
                <div class=\"footer\">{} {}</div>\
             </article>",
            escape_html(&r.book_title),
            escape_html(&r.chapter_title),
            r.percentage,
            escape_html(&r.color_hex),
            escape_html(&r.quote_text),
            note_html,
            escape_html(r.created_at.get(..10).unwrap_or(&r.created_at)),
            tags_html,
        ));
    }

    format!(
        "<!DOCTYPE html><html lang=\"id\"><head><meta charset=\"utf-8\"/>\
         <title>Yomiri — Catatan &amp; Sorotan</title>\
         <style>\
         body{{font-family:Georgia,serif;max-width:820px;margin:40px auto;padding:0 24px;color:#1f2328;background:#fafafa;line-height:1.7;}}\
         h1{{font-size:24px;border-bottom:1px solid #d0d7de;padding-bottom:12px;}}\
         .card{{background:#fff;border:1px solid #e5e7eb;border-radius:8px;padding:18px 20px;margin:18px 0;page-break-inside:avoid;}}\
         .meta{{font-family:system-ui,sans-serif;font-size:12px;color:#57606a;margin-bottom:10px;}}\
         blockquote{{margin:0 0 10px 0;padding:8px 14px;border-left:4px solid #e5c07b;background:#f8fafc;}}\
         .note{{background:#fef9c3;padding:10px 12px;border-radius:6px;margin-top:8px;font-family:system-ui,sans-serif;font-size:14px;}}\
         .footer{{margin-top:10px;font-family:system-ui,sans-serif;font-size:11px;color:#6e7781;}}\
         .tag{{display:inline-block;background:#eef2ff;color:#3730a3;padding:2px 8px;border-radius:999px;margin-left:6px;}}\
         @media print{{body{{background:#fff;margin:0;}}.card{{box-shadow:none;}}}}\
         </style></head><body><h1>Yomiri — Catatan &amp; Sorotan</h1>{body}</body></html>"
    )
}

/// Generates a clean, multi-page ISO 32000-1 selectable-text vector PDF (A4) in pure Rust.
///
/// Encoding guarantees:
/// - True single-byte Windows-1252 / WinAnsi octal escapes (`\ooo`) for all ASCII, CP1252
///   punctuation (`“”‘’—–…•€™`), and Latin-1 accented glyphs (`é`, `ü`, `ñ`, `ç`, etc.) —
///   zero UTF-8 mojibake inside `/WinAnsiEncoding` streams.
/// - For lines containing non-WinAnsi Unicode characters (CJK, Arabic, Cyrillic, Greek, etc.),
///   wraps the PDF text operator in ISO 32000-1 §14.9.4 `/Span << /ActualText <FEFF...> >> BDC ... EMC`
///   with exact UTF-16BE payload so copy/paste and search recover 100% of original Unicode text.
fn render_selectable_vector_pdf(records: &[ExportedAnnotationRecord]) -> Vec<u8> {
    // Prepare wrapped lines: (is_bold, font_size, text)
    let mut lines: Vec<(bool, f32, String)> = Vec::new();
    lines.push((true, 16.0, "Yomiri — Catatan & Sorotan".to_string()));
    lines.push((
        false,
        9.0,
        format!("Diekspor pada {}", Utc::now().format("%Y-%m-%d %H:%M UTC")),
    ));
    lines.push((false, 10.0, String::new()));

    for r in records {
        let header = if r.chapter_title.is_empty() {
            format!("{} ({:.1}%)", r.book_title, r.percentage)
        } else {
            format!(
                "{} — {} ({:.1}%)",
                r.book_title, r.chapter_title, r.percentage
            )
        };
        for w in wrap_pdf_line(&header, 76) {
            lines.push((true, 11.0, w));
        }
        if !r.quote_text.trim().is_empty() {
            for w in wrap_pdf_line(&format!("“{}”", r.quote_text.trim()), 84) {
                lines.push((false, 10.0, w));
            }
        }
        if !r.note_content.trim().is_empty() {
            for w in wrap_pdf_line(&format!("Catatan: {}", r.note_content.trim()), 84) {
                lines.push((false, 10.0, w));
            }
        }
        if !r.tags.is_empty() {
            lines.push((false, 8.5, format!("Tag: {}", r.tags.join(", "))));
        }
        lines.push((
            false,
            8.0,
            "------------------------------------------------------------------------------------"
                .to_string(),
        ));
    }

    // Paginate onto A4 (595 x 842 pt, margin 48 pt)
    let page_h = 842.0_f32;
    let top_y = page_h - 54.0;
    let bottom_y = 54.0_f32;

    let mut pages_streams: Vec<String> = Vec::new();
    let mut current_stream = String::new();
    let mut y = top_y;

    for (bold, size, text) in lines {
        let leading = size + 5.0;
        if y - leading < bottom_y {
            pages_streams.push(current_stream);
            current_stream = String::new();
            y = top_y;
        }
        if !text.is_empty() {
            let font_key = if bold { "F2" } else { "F1" };
            let (winansi_literal, has_non_winansi) = encode_pdf_winansi_literal(&text);
            if has_non_winansi {
                let actual_hex = encode_pdf_utf16be_hex(&text);
                current_stream.push_str(&format!(
                    "/Span << /ActualText <{actual_hex}> >> BDC\n\
                     BT /{font_key} {size:.1} Tf 48.0 {y:.1} Td ({winansi_literal}) Tj ET\n\
                     EMC\n"
                ));
            } else {
                current_stream.push_str(&format!(
                    "BT /{font_key} {size:.1} Tf 48.0 {y:.1} Td ({winansi_literal}) Tj ET\n"
                ));
            }
        }
        y -= leading;
    }
    if !current_stream.is_empty() || pages_streams.is_empty() {
        pages_streams.push(current_stream);
    }

    // Assemble PDF objects:
    // 1 = Catalog, 2 = Pages, 3 = F1 (Helvetica), 4 = F2 (Helvetica-Bold),
    // then for each page i: (5 + 2*i) = Page, (6 + 2*i) = Contents stream
    let mut pdf = Vec::<u8>::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = vec![0]; // 1-indexed placeholder
    let push_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &str| {
        offs.push(buf.len());
        buf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
    };

    let page_kids: String = (0..pages_streams.len())
        .map(|i| format!("{} 0 R", 5 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");

    push_obj(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R >>",
    );
    push_obj(
        &mut pdf,
        &mut offsets,
        2,
        &format!(
            "<< /Type /Pages /Kids [ {page_kids} ] /Count {} >>",
            pages_streams.len()
        ),
    );
    push_obj(
        &mut pdf,
        &mut offsets,
        3,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    push_obj(
        &mut pdf,
        &mut offsets,
        4,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
    );

    for (idx, stream) in pages_streams.iter().enumerate() {
        let page_id = 5 + idx * 2;
        let content_id = page_id + 1;
        push_obj(
            &mut pdf,
            &mut offsets,
            page_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> \
                 /Contents {content_id} 0 R >>"
            ),
        );
        push_obj(
            &mut pdf,
            &mut offsets,
            content_id,
            &format!(
                "<< /Length {} >>\nstream\n{}endstream",
                stream.len(),
                stream
            ),
        );
    }

    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );

    pdf
}

fn wrap_pdf_line(input: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in input.lines() {
        let mut current = String::new();
        for word in para.split_whitespace() {
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_chars
            {
                out.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Maps a Unicode scalar value to its exact single Windows-1252 (`/WinAnsiEncoding`) byte.
fn char_to_winansi_byte(c: char) -> Option<u8> {
    let code = c as u32;
    if (0x20..=0x7E).contains(&code) || (0xA0..=0xFF).contains(&code) {
        return u8::try_from(code).ok();
    }
    let cp1252 = match c {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        _ => return None,
    };
    Some(cp1252)
}

/// Best-effort Latin-Extended ASCII fallback for glyphs outside CP1252 (used alongside `/ActualText`).
fn fallback_ascii_for_non_winansi(c: char) -> Option<u8> {
    match c {
        'ā' | 'ă' | 'ą' => Some(b'a'),
        'Ā' | 'Ă' | 'Ą' => Some(b'A'),
        'ć' | 'ĉ' | 'ċ' | 'č' => Some(b'c'),
        'Ć' | 'Ĉ' | 'Ċ' | 'Č' => Some(b'C'),
        'ď' | 'đ' => Some(b'd'),
        'Ď' | 'Đ' => Some(b'D'),
        'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some(b'e'),
        'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => Some(b'E'),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => Some(b'g'),
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => Some(b'G'),
        'ĥ' | 'ħ' => Some(b'h'),
        'Ĥ' | 'Ħ' => Some(b'H'),
        'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => Some(b'i'),
        'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => Some(b'I'),
        'ĺ' | 'ļ' | 'ľ' | 'ł' => Some(b'l'),
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ł' => Some(b'L'),
        'ń' | 'ņ' | 'ň' => Some(b'n'),
        'Ń' | 'Ņ' | 'Ň' => Some(b'N'),
        'ō' | 'ŏ' | 'ő' => Some(b'o'),
        'Ō' | 'Ŏ' | 'Ő' => Some(b'O'),
        'ŕ' | 'ŗ' | 'ř' => Some(b'r'),
        'Ŕ' | 'Ŗ' | 'Ř' => Some(b'R'),
        'ś' | 'ŝ' | 'ş' => Some(b's'),
        'Ś' | 'Ŝ' | 'Ş' => Some(b'S'),
        'ţ' | 'ť' | 'ŧ' => Some(b't'),
        'Ţ' | 'Ť' | 'Ŧ' => Some(b'T'),
        'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some(b'u'),
        'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => Some(b'U'),
        'ź' | 'ż' => Some(b'z'),
        'Ź' | 'Ż' => Some(b'Z'),
        '\t' | '\u{00A0}' | '\u{3000}' => Some(b' '),
        '「' | '『' | '【' => Some(b'['),
        '」' | '』' | '】' => Some(b']'),
        '，' | '、' => Some(b','),
        '。' => Some(b'.'),
        '：' => Some(b':'),
        '；' => Some(b';'),
        '！' => Some(b'!'),
        '？' => Some(b'?'),
        _ => None,
    }
}

/// Encodes a Rust UTF-8 string into an ISO 32000-1 PDF literal string using exact single-byte
/// `/WinAnsiEncoding` octal escapes (`\ooo`) for bytes >= 0x80.
/// Returns `(encoded_literal, had_non_winansi_chars)`.
fn encode_pdf_winansi_literal(input: &str) -> (String, bool) {
    let mut out = String::with_capacity(input.len() + 16);
    let mut had_non_winansi = false;

    let push_byte = |buf: &mut String, byte: u8| match byte {
        b'\\' => buf.push_str("\\\\"),
        b'(' => buf.push_str("\\("),
        b')' => buf.push_str("\\)"),
        0x20..=0x7E => buf.push(byte as char),
        other => {
            use std::fmt::Write as _;
            let _ = write!(buf, "\\{other:03o}");
        }
    };

    for ch in input.chars() {
        if let Some(byte) = char_to_winansi_byte(ch) {
            push_byte(&mut out, byte);
        } else {
            had_non_winansi = true;
            if let Some(fb) = fallback_ascii_for_non_winansi(ch) {
                push_byte(&mut out, fb);
            } else {
                // Emit subtle placeholder glyph while `/ActualText` preserves exact Unicode selection
                push_byte(&mut out, b'?');
            }
        }
    }

    (out, had_non_winansi)
}

/// Encodes a string as UTF-16BE with BOM (`FEFF...`) hex for PDF `/ActualText`.
fn encode_pdf_utf16be_hex(input: &str) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(4 + input.len() * 4);
    hex.push_str("FEFF");
    let mut buf = [0u16; 2];
    for ch in input.chars() {
        for unit in ch.encode_utf16(&mut buf) {
            let _ = write!(hex, "{unit:04X}");
        }
    }
    hex
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sanitize_export_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "book".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn parse_json_import(raw: &str) -> YomiriResult<(Vec<ExportedAnnotationRecord>, Vec<Bookmark>)> {
    let trimmed = raw.trim_start_matches('\u{FEFF}').trim();
    if let Ok(bundle) = serde_json::from_str::<ExportedAnnotationBundle>(trimmed) {
        return Ok((bundle.notes, bundle.bookmarks));
    }
    if let Ok(list) = serde_json::from_str::<Vec<ExportedAnnotationRecord>>(trimmed) {
        return Ok((list, Vec::new()));
    }
    Err(YomiriError::ParseError(
        "Format JSON anotasi tidak valid".to_string(),
    ))
}

/// True RFC-4180 CSV parser supporting UTF-8 BOM, quoted fields, doubled `""`, and embedded newlines.
fn parse_csv_import(raw: &str) -> YomiriResult<Vec<ExportedAnnotationRecord>> {
    let input = raw.trim_start_matches('\u{FEFF}');
    let rows = parse_rfc4180_rows(input);
    if rows.len() < 2 {
        return Ok(Vec::new());
    }

    let headers: HashMap<String, usize> = rows[0]
        .iter()
        .enumerate()
        .map(|(i, h)| (h.trim().to_ascii_lowercase(), i))
        .collect();

    let col = |row: &[String], key: &str| -> String {
        headers
            .get(key)
            .and_then(|&i| row.get(i))
            .cloned()
            .unwrap_or_default()
    };

    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let tags_raw = col(row, "tags");
        let tags: Vec<String> = tags_raw
            .split(['|', ','])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();

        out.push(ExportedAnnotationRecord {
            id: col(row, "id"),
            book_id: col(row, "book_id"),
            book_title: col(row, "book_title"),
            book_author: col(row, "book_author"),
            book_md5: col(row, "book_md5"),
            chapter_title: col(row, "chapter_title"),
            chapter_index: col(row, "chapter_index").parse().unwrap_or(0),
            quote_text: col(row, "quote_text"),
            note_content: col(row, "note_content"),
            content_format: NoteContentFormat::parse(&col(row, "content_format")),
            highlight_style: HighlightStyle::parse(&col(row, "highlight_style")),
            color_hex: col(row, "color_hex"),
            percentage: col(row, "percentage").parse().unwrap_or(0.0),
            cfi: {
                let c = col(row, "cfi");
                if c.is_empty() { None } else { Some(c) }
            },
            range_json: "{}".to_string(),
            tags,
            created_at: col(row, "created_at"),
        });
    }
    Ok(out)
}

fn parse_rfc4180_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(ch);
            }
        } else {
            match ch {
                '"' if cell.is_empty() => in_quotes = true,
                ',' => {
                    current_row.push(std::mem::take(&mut cell));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut current_row));
                }
                other => cell.push(other),
            }
        }
    }

    if !cell.is_empty() || !current_row.is_empty() {
        current_row.push(cell);
        rows.push(current_row);
    }

    rows
}

#[cfg(test)]
mod tests {
    use yomiri_models::BookFormat;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn exports_all_six_formats_and_roundtrips_csv_with_quotes_and_newlines() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book = Book::new(
            "Designing Data",
            "Martin Kleppmann",
            "md5-ddia",
            BookFormat::Epub,
        );
        storage.upsert_book(&book).unwrap();

        storage
            .upsert_note(&Note {
                id: "note-1".to_string(),
                book_id: book.id.clone(),
                user_id: None,
                chapter_title: "Reliability, Scalability".to_string(),
                chapter_index: 0,
                quote_text: "A quote with \"quotes\", commas,\nand a newline".to_string(),
                cfi: Some("epubcfi(/6/2!/4/2,/1:0,/1:20)".to_string()),
                range_json: "{}".to_string(),
                note_content: "Catatan baris 1\nbaris 2".to_string(),
                content_format: NoteContentFormat::Markdown,
                percentage: 12.5,
                highlight_style: HighlightStyle::Wavy,
                color_hex: "#2eff2e".to_string(),
                tags: vec!["Sistem".to_string(), "Penting".to_string()],
                created_at: Utc::now(),
                updated_at: Utc::now(),
                deleted_at: None,
            })
            .unwrap();

        for fmt in ["md", "csv", "json", "txt", "html", "pdf"] {
            let dest = dir.path().join(format!("out.{fmt}"));
            let count = storage.export_annotations(None, fmt, &dest).unwrap();
            assert_eq!(count, 1);
            let bytes = fs::read(&dest).unwrap();
            assert!(!bytes.is_empty());
            if fmt == "pdf" {
                assert!(bytes.starts_with(b"%PDF-1.4"));
            }
        }

        // Import CSV into a second clean vault that has the same book MD5 (different book_id!)
        let dir2 = tempdir().unwrap();
        let storage2 = StorageEngine::open_in_vault(dir2.path()).unwrap();
        let book2 = Book::new(
            "Designing Data",
            "Martin Kleppmann",
            "md5-ddia",
            BookFormat::Epub,
        );
        storage2.upsert_book(&book2).unwrap();

        let report = storage2
            .import_annotations_from_file(&dir.path().join("out.csv"))
            .unwrap();
        assert_eq!(report.imported_notes, 1);
        assert_eq!(report.skipped_duplicates, 0);

        let imported = storage2.list_notes(&NoteFilter::default()).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].book_id, book2.id);
        assert!(
            imported[0]
                .quote_text
                .contains("\"quotes\", commas,\nand a newline")
        );
    }

    #[test]
    fn pdf_export_encodes_winansi_single_bytes_and_actual_text_for_unicode() {
        // Pure Latin-1 / CP1252 accented & typographic chars must encode as exact single WinAnsi octals
        let (encoded, has_non_winansi) = encode_pdf_winansi_literal("Café — “über” … €");
        assert!(!has_non_winansi);
        // é = 0xE9 = octal 351; — = 0x97 = octal 227; “ = 0x93 = octal 223; ü = 0xFC = octal 374; € = 0x80 = octal 200
        assert!(encoded.contains("\\351"));
        assert!(encoded.contains("\\227"));
        assert!(encoded.contains("\\223"));
        assert!(encoded.contains("\\374"));
        assert!(encoded.contains("\\200"));
        assert!(!encoded.contains("\\303")); // Must NOT contain UTF-8 lead byte!

        // CJK / Unicode text must emit /ActualText <FEFF...> inside the PDF stream
        let rec = ExportedAnnotationRecord {
            id: "n-zh".to_string(),
            book_id: "b1".to_string(),
            book_title: "三体".to_string(),
            book_author: "刘慈欣".to_string(),
            book_md5: "md5-zh".to_string(),
            chapter_title: "第一章".to_string(),
            chapter_index: 0,
            quote_text: "给岁月以文明".to_string(),
            note_content: "Résumé: café".to_string(),
            content_format: NoteContentFormat::Text,
            highlight_style: HighlightStyle::Background,
            color_hex: "#fef3cd".to_string(),
            percentage: 10.0,
            cfi: None,
            range_json: "{}".to_string(),
            tags: Vec::new(),
            created_at: "2026-12-11T00:00:00Z".to_string(),
        };
        let pdf_bytes = render_selectable_vector_pdf(&[rec]);
        let pdf_str = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_str.contains("/ActualText <FEFF"));
        assert!(pdf_str.contains("\\351")); // Résumé café
    }
}
