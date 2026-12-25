//! Shared pure-Rust binary image sniffing, DIB-to-BMP synthesis, HTML entity decoding,
//! and overflow-safe natural string sorting shared across Tier 1–3 format engines.

use std::cmp::Ordering;

/// Detects image MIME type strictly from leading magic bytes.
#[must_use]
pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 2 && bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    if bytes.len() >= 4
        && (bytes.starts_with(&[0x49, 0x49, 0x2A, 0x00])
            || bytes.starts_with(&[0x4D, 0x4D, 0x00, 0x2A]))
    {
        return Some("image/tiff");
    }
    if bytes.len() >= 5 {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
        let trimmed = head.trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return Some("image/svg+xml");
        }
    }
    None
}

/// Sniffs `(width, height)` in pixels purely from image headers without full pixel decoding.
#[must_use]
pub fn sniff_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: IHDR chunk starts at offset 16 (w: BE u32, h: BE u32)
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
        return None;
    }

    // GIF: logical screen width/height LE u16 at offset 6..10
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
        let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        if w > 0 && h > 0 {
            return Some((w, h));
        }
        return None;
    }

    // BMP: DIB header starts at offset 14; height is SIGNED i32 (negative = top-down!)
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
        if dib_size == 12 && bytes.len() >= 22 {
            let w = u32::from(u16::from_le_bytes([bytes[18], bytes[19]]));
            let h = u32::from(u16::from_le_bytes([bytes[20], bytes[21]]));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        } else if dib_size >= 40 {
            let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
            let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        return None;
    }

    // WebP: VP8X / VP8L / VP8
    if bytes.len() >= 30 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        let chunk = &bytes[12..16];
        if chunk == b"VP8X" {
            let w = 1
                + (u32::from(bytes[24])
                    | (u32::from(bytes[25]) << 8)
                    | (u32::from(bytes[26]) << 16));
            let h = 1
                + (u32::from(bytes[27])
                    | (u32::from(bytes[28]) << 8)
                    | (u32::from(bytes[29]) << 16));
            return Some((w, h));
        }
        if chunk == b"VP8L" && bytes[20] == 0x2F {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            return Some((w, h));
        }
        if chunk == b"VP8 " && bytes[23] == 0x9D && bytes[24] == 0x01 && bytes[25] == 0x2A {
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        return None;
    }

    // JPEG: walk markers skipping repeated 0xFF fill bytes, stopping at SOS (0xDA) or EOI (0xD9)
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 1 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            // Standalone markers without length
            if marker == 0x00 || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
                continue;
            }
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0 | 0xC1
                    | 0xC2
                    | 0xC3
                    | 0xC5
                    | 0xC6
                    | 0xC7
                    | 0xC9
                    | 0xCA
                    | 0xCB
                    | 0xCD
                    | 0xCE
                    | 0xCF
            );
            if is_sof && seg_len >= 7 {
                let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
                let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            i += seg_len;
        }
    }

    None
}

/// Sniffs PNG `pHYs` DPI `(dpi_x, dpi_y)` if present (used by XPS `ImageBrush` 96-DPI scaling).
#[must_use]
pub fn sniff_png_dpi(bytes: &[u8]) -> Option<(f32, f32)> {
    if bytes.len() < 33 || !bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return None;
    }
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let kind = &bytes[pos + 4..pos + 8];
        if kind == b"pHYs" && len == 9 && pos + 8 + 9 <= bytes.len() {
            let d = &bytes[pos + 8..pos + 17];
            if d[8] == 1 {
                let px_per_m_x = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as f32;
                let px_per_m_y = u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as f32;
                if px_per_m_x > 0.0 && px_per_m_y > 0.0 {
                    return Some((px_per_m_x * 0.0254, px_per_m_y * 0.0254));
                }
            }
            return None;
        }
        if kind == b"IDAT" || kind == b"IEND" {
            break;
        }
        pos = pos.saturating_add(12).saturating_add(len);
    }
    None
}

/// Wraps a raw Windows DIB (BITMAPCOREHEADER / BITMAPINFOHEADER / BITMAPV4 / BITMAPV5)
/// inside a valid 14-byte `BITMAPFILEHEADER` BMP image.
#[must_use]
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 12 {
        return None;
    }
    if dib.starts_with(b"BM") {
        return Some(dib.to_vec());
    }
    let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
    let palette_bytes: u32 = if header_size == 12 {
        let bpp = u16::from_le_bytes([dib[10], dib[11]]);
        if bpp <= 8 { (1u32 << bpp) * 3 } else { 0 }
    } else if header_size >= 40 && dib.len() >= 40 {
        let bpp = u16::from_le_bytes([dib[14], dib[15]]);
        let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
        let clr_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]);
        let mask_bytes = if header_size == 40 && compression == 3 {
            12
        } else if header_size == 40 && compression == 6 {
            16
        } else {
            0
        };
        let color_entries = if clr_used > 0 {
            clr_used
        } else if bpp <= 8 {
            1u32 << bpp
        } else {
            0
        };
        mask_bytes + color_entries.saturating_mul(4)
    } else {
        return None;
    };

    let pixel_offset = 14u32
        .saturating_add(header_size)
        .saturating_add(palette_bytes);
    let file_size = 14u32.saturating_add(u32::try_from(dib.len()).ok()?);
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&pixel_offset.to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// Decodes common HTML named & numeric (`&#123;`, `&#x1F4D6;`) character entities.
#[must_use]
pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi_rel) = bytes[i + 1..bytes.len().min(i + 14)]
                .iter()
                .position(|&b| b == b';')
        {
            let entity = &input[i + 1..i + 1 + semi_rel];
            if let Some(decoded) = resolve_html_entity(entity) {
                out.push_str(&decoded);
                i += semi_rel + 2;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn resolve_html_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    let s = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00A0}",
        "ndash" => "\u{2013}",
        "mdash" => "\u{2014}",
        "hellip" => "\u{2026}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "copy" => "\u{00A9}",
        "reg" => "\u{00AE}",
        "trade" => "\u{2122}",
        "bull" => "\u{2022}",
        "middot" => "\u{00B7}",
        "times" => "\u{00D7}",
        _ => return None,
    };
    Some(s.to_string())
}

/// Overflow-safe natural numeric sort so `ch2.htm` < `ch10.htm` with strict total order.
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();

    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                while let Some(&c) = ai.peek() {
                    if c.is_ascii_digit() {
                        an.push(c);
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut bn = String::new();
                while let Some(&c) = bi.peek() {
                    if c.is_ascii_digit() {
                        bn.push(c);
                        bi.next();
                    } else {
                        break;
                    }
                }
                let a_trim = an.trim_start_matches('0');
                let b_trim = bn.trim_start_matches('0');
                let ord = a_trim
                    .len()
                    .cmp(&b_trim.len())
                    .then_with(|| a_trim.cmp(b_trim));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), Some(_)) => {
                let ac = ai.next().unwrap_or_default().to_ascii_lowercase();
                let bc = bi.next().unwrap_or_default().to_ascii_lowercase();
                let ord = ac.cmp(&bc);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_bmp_negative_height_safely() {
        let mut bmp = vec![0u8; 54];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&800i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-600i32).to_le_bytes());
        assert_eq!(sniff_image_dimensions(&bmp), Some((800, 600)));
    }

    #[test]
    fn natural_sort_handles_arbitrary_length_numbers() {
        let mut items = vec![
            "ch10.htm",
            "ch2.htm",
            "ch1.htm",
            "id9999999999999999999999999999999999999999999.jpg",
            "id10000000000000000000000000000000000000000000.jpg",
        ];
        items.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            items,
            vec![
                "ch1.htm",
                "ch2.htm",
                "ch10.htm",
                "id9999999999999999999999999999999999999999999.jpg",
                "id10000000000000000000000000000000000000000000.jpg",
            ]
        );
    }

    #[test]
    fn decodes_named_and_numeric_html_entities() {
        assert_eq!(
            decode_html_entities("Bab 1 &amp; &#x4E2D;&#25991; &mdash; &quot;OK&quot;"),
            "Bab 1 & 中文 — \"OK\""
        );
    }
}
