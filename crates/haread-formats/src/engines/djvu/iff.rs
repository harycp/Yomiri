//! DjVu EA IFF85 container chunk parser (DjVu Spec §8.1/§8.2).

use haread_models::{HareadError, HareadResult};

pub const DJVU_MAGIC: &[u8; 4] = b"AT&T";

#[derive(Debug, Clone, Copy)]
pub struct IffChunk {
    pub id: [u8; 4],
    pub form: [u8; 4],
    pub start: usize,
    pub data_start: usize,
    pub data_end: usize,
    pub length: usize,
}

impl IffChunk {
    #[inline]
    pub fn data<'a>(&self, buf: &'a [u8]) -> &'a [u8] {
        &buf[self.data_start..self.data_end]
    }
}

#[inline]
pub fn read_u16_be(data: &[u8], off: usize) -> HareadResult<u16> {
    let slice = data
        .get(off..off + 2)
        .ok_or_else(|| HareadError::ParseError("DjVu: EOF membaca u16".to_string()))?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

#[inline]
pub fn read_u24_be(data: &[u8], off: usize) -> HareadResult<u32> {
    let slice = data
        .get(off..off + 3)
        .ok_or_else(|| HareadError::ParseError("DjVu: EOF membaca u24".to_string()))?;
    Ok((u32::from(slice[0]) << 16) | (u32::from(slice[1]) << 8) | u32::from(slice[2]))
}

#[inline]
pub fn read_u32_be(data: &[u8], off: usize) -> HareadResult<u32> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| HareadError::ParseError("DjVu: EOF membaca u32".to_string()))?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
pub fn read_fourcc(data: &[u8], off: usize) -> HareadResult<[u8; 4]> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| HareadError::ParseError("DjVu: EOF membaca fourcc".to_string()))?;
    Ok([slice[0], slice[1], slice[2], slice[3]])
}

pub fn parse_iff_chunks(data: &[u8], start: usize, end: usize) -> HareadResult<Vec<IffChunk>> {
    let mut chunks = Vec::new();
    let mut offset = start;
    while offset.saturating_add(8) <= end {
        let id = read_fourcc(data, offset)?;
        let length = read_u32_be(data, offset + 4)? as usize;
        let data_start = offset + 8;
        let data_end = data_start
            .checked_add(length)
            .ok_or_else(|| HareadError::ParseError("DjVu: overflow panjang chunk".to_string()))?;
        if data_end > end {
            return Err(HareadError::ParseError(format!(
                "DjVu: chunk {:?} melampaui batas kontainer",
                String::from_utf8_lossy(&id)
            )));
        }
        let form = if &id == b"FORM" && length >= 4 {
            read_fourcc(data, data_start)?
        } else {
            [0; 4]
        };
        chunks.push(IffChunk {
            id,
            form,
            start: offset,
            data_start,
            data_end,
            length,
        });
        offset = data_end.saturating_add(length & 1);
    }
    Ok(chunks)
}

pub fn read_top_level_form(data: &[u8]) -> HareadResult<IffChunk> {
    if data.len() < 16 || &data[0..4] != DJVU_MAGIC {
        return Err(HareadError::ParseError(
            "Berkas DjVu tidak valid: tanda tangan AT&T tidak ditemukan".to_string(),
        ));
    }
    let chunks = parse_iff_chunks(data, 4, data.len())?;
    let first = chunks.first().copied().ok_or_else(|| {
        HareadError::ParseError("Berkas DjVu tidak valid: chunk FORM utama kosong".to_string())
    })?;
    if &first.id != b"FORM" {
        return Err(HareadError::ParseError(
            "Berkas DjVu tidak valid: chunk utama bukan FORM".to_string(),
        ));
    }
    Ok(first)
}

pub fn parse_form_children(data: &[u8], form: &IffChunk) -> HareadResult<Vec<IffChunk>> {
    if &form.id != b"FORM" || form.length < 4 {
        return Ok(Vec::new());
    }
    parse_iff_chunks(data, form.data_start + 4, form.data_end)
}

pub fn read_cstr(data: &[u8], offset: usize) -> (String, usize) {
    if offset >= data.len() {
        return (String::new(), data.len());
    }
    let mut end = offset;
    while end < data.len() && data[end] != 0 {
        end += 1;
    }
    let text = String::from_utf8_lossy(&data[offset..end]).into_owned();
    let next = if end < data.len() { end + 1 } else { end };
    (text, next)
}
