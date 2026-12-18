//! Magic-byte book format detection with safe extension fallback.

use std::path::Path;

use haread_models::BookFormat;

/// Detects a book format using magic bytes first, falling back to file extension.
#[must_use]
pub fn detect_format(header_bytes: &[u8], path: Option<&Path>) -> Option<BookFormat> {
    let ext_hint = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .and_then(BookFormat::from_extension);

    // PDF: "%PDF-"
    if header_bytes.starts_with(b"%PDF-") {
        return Some(BookFormat::Pdf);
    }

    // DjVu: "AT&TFORM"
    if header_bytes.starts_with(b"AT&TFORM") {
        return Some(BookFormat::Djvu);
    }

    // CHM: "ITSF"
    if header_bytes.starts_with(b"ITSF") {
        return Some(BookFormat::Chm);
    }

    // UMD: 0xDE9A9B89 (little-endian: 89 9B 9A DE)
    if header_bytes.starts_with(&[0x89, 0x9B, 0x9A, 0xDE]) {
        return Some(BookFormat::Umd);
    }

    // RTF: "{\rtf"
    if header_bytes.starts_with(b"{\\rtf") {
        return Some(BookFormat::Rtf);
    }

    // RAR (CBR): "Rar!\x1a\x07"
    if header_bytes.starts_with(b"Rar!\x1a\x07") {
        return Some(BookFormat::Cbr);
    }

    // 7z (CB7): 37 7A BC AF 27 1C
    if header_bytes.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some(BookFormat::Cb7);
    }

    // OLE2 Compound File Binary (MS-CFB): legacy `.doc` / `.ppt`
    if header_bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return match ext_hint {
            Some(BookFormat::Ppt) => Some(BookFormat::Ppt),
            Some(BookFormat::Doc) => Some(BookFormat::Doc),
            _ => Some(BookFormat::Doc),
        };
    }

    // MOBI / AZW3: PalmDB magic "BOOKMOBI" or "TEXtREAd" at offset 60..68
    if header_bytes.len() >= 68 {
        let sig = &header_bytes[60..68];
        if sig == b"BOOKMOBI" || sig == b"TEXtREAd" {
            if let Some(fmt) = ext_hint
                && matches!(fmt, BookFormat::Azw | BookFormat::Azw3 | BookFormat::Mobi)
            {
                return Some(fmt);
            }
            return Some(BookFormat::Mobi);
        }
    }

    // Fallback to extension (ZIP-based containers: EPUB/DOCX/CBZ/XPS/OXPS/OFD/PPTX/HDZ & text formats)
    ext_hint
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_pdf_by_magic_bytes() {
        let fmt = detect_format(b"%PDF-1.7\n", Some(Path::new("mystery.bin")));
        assert_eq!(fmt, Some(BookFormat::Pdf));
    }

    #[test]
    fn detects_djvu_chm_umd_cbr_and_ole2() {
        assert_eq!(detect_format(b"AT&TFORM0000", None), Some(BookFormat::Djvu));
        assert_eq!(detect_format(b"ITSF\x03\x00", None), Some(BookFormat::Chm));
        assert_eq!(
            detect_format(&[0x89, 0x9B, 0x9A, 0xDE, 0x00], None),
            Some(BookFormat::Umd)
        );
        assert_eq!(
            detect_format(b"Rar!\x1a\x07\x01\x00", None),
            Some(BookFormat::Cbr)
        );
        let cfb = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        assert_eq!(
            detect_format(&cfb, Some(Path::new("slides.ppt"))),
            Some(BookFormat::Ppt)
        );
        assert_eq!(
            detect_format(&cfb, Some(Path::new("letter.doc"))),
            Some(BookFormat::Doc)
        );
    }

    #[test]
    fn detects_zip_container_formats_by_extension() {
        for (file, expected) in [
            ("novel.epub", BookFormat::Epub),
            ("manga.cbz", BookFormat::Cbz),
            ("report.docx", BookFormat::Docx),
            ("invoice.xps", BookFormat::Xps),
            ("manual.oxps", BookFormat::Oxps),
            ("archive.ofd", BookFormat::Ofd),
            ("deck.pptx", BookFormat::Pptx),
        ] {
            assert_eq!(
                detect_format(b"PK\x03\x04", Some(Path::new(file))),
                Some(expected)
            );
        }
    }
}
