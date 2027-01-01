//! Format engine registry & unified `open_book` factory for Tier 1–3 formats.

pub mod chm;
pub mod comic;
pub mod djvu;
pub mod doc;
pub mod docx;
pub mod epub;
pub mod fb2;
pub mod html;
pub mod markdown;
pub mod mobi;
pub mod ofd;
pub mod pdf;
pub mod ppt;
pub mod pptx;
pub mod rtf;
pub mod slide_svg;
pub mod txt;
pub mod umd;
pub mod xps;

use std::{fs::File, io::Read, path::Path};

use yomiri_models::{BookFormat, YomiriError, YomiriResult};

use crate::{BookDocument, detector::detect_format};

/// Detects the format via magic bytes + extension and opens the corresponding native Rust engine.
pub fn open_book(
    path: &Path,
    format_hint: Option<BookFormat>,
) -> YomiriResult<Box<dyn BookDocument>> {
    open_book_with_title(path, format_hint, None)
}

/// Keep magic-byte detection when opening a vault file whose name is an internal ID.
pub fn open_book_with_title(
    path: &Path,
    format_hint: Option<BookFormat>,
    title: Option<&str>,
) -> YomiriResult<Box<dyn BookDocument>> {
    let mut header = [0u8; 512];
    let read_len = File::open(path)
        .and_then(|mut f| f.read(&mut header))
        .map_err(|e| YomiriError::IoError(e.to_string()))?;

    let detected = detect_format(&header[..read_len], Some(path))
        .or(format_hint)
        .ok_or_else(|| {
            YomiriError::UnsupportedFormat(format!(
                "Format berkas tidak dikenali: {}",
                path.display()
            ))
        })?;

    match detected {
        BookFormat::Epub => Ok(Box::new(epub::EpubDocument::open(path)?)),
        BookFormat::Pdf => Ok(Box::new(pdf::PdfDocument::open(path)?)),
        BookFormat::Txt => Ok(Box::new(txt::TxtDocument::open_with_title(path, title)?)),
        BookFormat::Md => Ok(Box::new(markdown::MarkdownDocument::open(path)?)),
        BookFormat::Html => Ok(Box::new(html::HtmlDocument::open(path, BookFormat::Html)?)),
        BookFormat::Mhtml => Ok(Box::new(html::HtmlDocument::open(path, BookFormat::Mhtml)?)),
        BookFormat::Fb2 => Ok(Box::new(fb2::Fb2Document::open(path)?)),
        BookFormat::Cbz => Ok(Box::new(comic::ComicDocument::open_cbz(path)?)),
        BookFormat::Cbr => Ok(Box::new(comic::ComicDocument::open_cbr(path)?)),
        BookFormat::Cbt => Ok(Box::new(comic::ComicDocument::open_cbt(path)?)),
        BookFormat::Cb7 => Ok(Box::new(comic::ComicDocument::open_cb7(path)?)),
        BookFormat::Mobi | BookFormat::Azw | BookFormat::Azw3 => {
            Ok(Box::new(mobi::MobiDocument::open(path, detected)?))
        }
        BookFormat::Docx => Ok(Box::new(docx::DocxDocument::open(path)?)),
        BookFormat::Rtf => Ok(Box::new(rtf::RtfDocument::open(path)?)),
        BookFormat::Umd => Ok(Box::new(umd::UmdDocument::open(path)?)),
        BookFormat::Chm => Ok(Box::new(chm::ChmDocument::open(path)?)),
        BookFormat::Xps | BookFormat::Oxps => Ok(Box::new(xps::XpsDocument::open(path, detected)?)),
        BookFormat::Djvu => Ok(Box::new(djvu::DjvuDocument::open(path)?)),
        BookFormat::Doc => Ok(Box::new(doc::DocDocument::open(path)?)),
        BookFormat::Ofd => Ok(Box::new(ofd::OfdDocument::open(path)?)),
        BookFormat::Pptx => Ok(Box::new(pptx::PptxDocument::open(path)?)),
        BookFormat::Ppt => Ok(Box::new(ppt::PptDocument::open(path)?)),
        BookFormat::Hdz => Err(YomiriError::UnsupportedFormat(
            "Paket arsip .hdz dibuka melalui menu Impor Paket Arsip di Pengaturan".to_string(),
        )),
    }
}
