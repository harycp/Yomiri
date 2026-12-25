//! Pure-Rust DictZip (`.dict.dz`) random-access reader using streaming raw DEFLATE
//! (`flate2::Decompress::new(false)`) with a bounded 16-chunk LRU cache.

use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use flate2::{Decompress, FlushDecompress, Status};
use yomiri_models::{YomiriError, YomiriResult};

const DICTZIP_CACHE_CHUNKS: usize = 16;

/// Random-access reader for RFC 1952 `RA` FEXTRA DictZip compressed `.dict.dz` archives.
pub struct DictZipReader {
    file: File,
    chunk_len: usize,
    chunk_offsets: Vec<u64>,
    chunk_sizes: Vec<u16>,
    lru: VecDeque<(usize, Vec<u8>)>,
}

impl DictZipReader {
    pub fn open(path: &Path) -> YomiriResult<Self> {
        let mut file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut hdr = [0u8; 10];
        file.read_exact(&mut hdr)
            .map_err(|e| YomiriError::ParseError(format!("Header DictZip tidak valid: {e}")))?;

        if hdr[0] != 0x1F || hdr[1] != 0x8B || hdr[2] != 0x08 {
            return Err(YomiriError::ParseError(
                "Berkas .dict.dz bukan arsip gzip yang valid".to_string(),
            ));
        }
        let flags = hdr[3];
        if (flags & 0x04) == 0 {
            return Err(YomiriError::ParseError(
                "Berkas .dict.dz tidak memiliki header FEXTRA DictZip".to_string(),
            ));
        }

        let mut xlen_buf = [0u8; 2];
        file.read_exact(&mut xlen_buf)
            .map_err(|e| YomiriError::ParseError(format!("XLEN DictZip terpotong: {e}")))?;
        let xlen = usize::from(u16::from_le_bytes(xlen_buf));
        let mut extra = vec![0u8; xlen];
        file.read_exact(&mut extra)
            .map_err(|e| YomiriError::ParseError(format!("FEXTRA DictZip terpotong: {e}")))?;

        // Parse RFC 1952 subfields to locate SI1='R', SI2='A'
        let mut pos = 0usize;
        let mut chunk_len = 0usize;
        let mut chunk_sizes = Vec::new();
        while pos + 4 <= extra.len() {
            let si1 = extra[pos];
            let si2 = extra[pos + 1];
            let slen = usize::from(u16::from_le_bytes([extra[pos + 2], extra[pos + 3]]));
            pos += 4;
            if pos + slen > extra.len() {
                break;
            }
            if si1 == b'R' && si2 == b'A' && slen >= 6 {
                let ver = u16::from_le_bytes([extra[pos], extra[pos + 1]]);
                if ver != 1 {
                    return Err(YomiriError::ParseError(format!(
                        "Versi DictZip tidak didukung: {ver}"
                    )));
                }
                chunk_len = usize::from(u16::from_le_bytes([extra[pos + 2], extra[pos + 3]]));
                let chcnt = usize::from(u16::from_le_bytes([extra[pos + 4], extra[pos + 5]]));
                if chunk_len == 0 || 6 + chcnt * 2 > slen {
                    return Err(YomiriError::ParseError(
                        "Tabel chunk DictZip korup".to_string(),
                    ));
                }
                chunk_sizes.reserve(chcnt);
                for i in 0..chcnt {
                    let o = pos + 6 + i * 2;
                    chunk_sizes.push(u16::from_le_bytes([extra[o], extra[o + 1]]));
                }
                break;
            }
            pos += slen;
        }

        if chunk_len == 0 || chunk_sizes.is_empty() {
            return Err(YomiriError::ParseError(
                "Subfield RA DictZip tidak ditemukan".to_string(),
            ));
        }

        // Skip optional FNAME (0x08), FCOMMENT (0x10), FHCRC (0x02)
        if (flags & 0x08) != 0 {
            skip_cstr(&mut file)?;
        }
        if (flags & 0x10) != 0 {
            skip_cstr(&mut file)?;
        }
        if (flags & 0x02) != 0 {
            let mut crc = [0u8; 2];
            file.read_exact(&mut crc)
                .map_err(|e| YomiriError::ParseError(format!("FHCRC terpotong: {e}")))?;
        }

        let data_start = file
            .stream_position()
            .map_err(|e| YomiriError::IoError(e.to_string()))?;

        let mut chunk_offsets = Vec::with_capacity(chunk_sizes.len());
        let mut cursor = data_start;
        for &sz in &chunk_sizes {
            chunk_offsets.push(cursor);
            cursor = cursor.saturating_add(u64::from(sz));
        }

        let mut reader = Self {
            file,
            chunk_len,
            chunk_offsets,
            chunk_sizes,
            lru: VecDeque::with_capacity(DICTZIP_CACHE_CHUNKS),
        };
        // Verify chunk 0 decodes cleanly on open
        let _ = reader.read_chunk(0)?;
        Ok(reader)
    }

    /// Reads `size` uncompressed bytes starting at `offset` across one or more DictZip chunks.
    pub fn read_slice(&mut self, offset: u64, size: usize) -> YomiriResult<Vec<u8>> {
        if size == 0 {
            return Ok(Vec::new());
        }
        // Cap single dictionary entry to 4 MiB to prevent DoS
        let capped = size.min(4 * 1024 * 1024);
        let mut out = Vec::with_capacity(capped);
        let mut cur_off = offset;
        let mut remaining = capped;

        while remaining > 0 {
            let chunk_idx =
                usize::try_from(cur_off / (self.chunk_len as u64)).unwrap_or(usize::MAX);
            if chunk_idx >= self.chunk_offsets.len() {
                break;
            }
            let in_chunk = usize::try_from(cur_off % (self.chunk_len as u64)).unwrap_or(0);
            let chunk = self.read_chunk(chunk_idx)?;
            if in_chunk >= chunk.len() {
                break;
            }
            let take = remaining.min(chunk.len() - in_chunk);
            out.extend_from_slice(&chunk[in_chunk..in_chunk + take]);
            cur_off += take as u64;
            remaining -= take;
        }
        Ok(out)
    }

    fn read_chunk(&mut self, chunk_idx: usize) -> YomiriResult<Vec<u8>> {
        if let Some(pos) = self.lru.iter().position(|(idx, _)| *idx == chunk_idx)
            && let Some(item) = self.lru.remove(pos)
        {
            let data = item.1.clone();
            self.lru.push_back(item);
            return Ok(data);
        }

        let comp_off = self.chunk_offsets[chunk_idx];
        let comp_len = usize::from(self.chunk_sizes[chunk_idx]);
        self.file
            .seek(SeekFrom::Start(comp_off))
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let mut comp = vec![0u8; comp_len];
        self.file
            .read_exact(&mut comp)
            .map_err(|e| YomiriError::ParseError(format!("Chunk DictZip terpotong: {e}")))?;

        let decomp = inflate_dictzip_chunk(&comp, self.chunk_len)?;
        if self.lru.len() >= DICTZIP_CACHE_CHUNKS {
            self.lru.pop_front();
        }
        self.lru.push_back((chunk_idx, decomp.clone()));
        Ok(decomp)
    }
}

fn skip_cstr(file: &mut File) -> YomiriResult<()> {
    let mut b = [0u8; 1];
    loop {
        file.read_exact(&mut b)
            .map_err(|e| YomiriError::ParseError(format!("Header DictZip terpotong: {e}")))?;
        if b[0] == 0 {
            return Ok(());
        }
    }
}

/// Inflates a single raw-DEFLATE `Z_SYNC_FLUSH` DictZip chunk using streaming `flate2::Decompress`.
fn inflate_dictzip_chunk(comp: &[u8], expected_max: usize) -> YomiriResult<Vec<u8>> {
    let mut decoder = Decompress::new(false);
    let mut out = vec![0u8; expected_max.max(4096)];
    let mut total_in = 0usize;
    let mut total_out = 0usize;

    loop {
        if total_out == out.len() {
            if out.len() >= 2 * 1024 * 1024 {
                break;
            }
            out.resize(out.len() * 2, 0);
        }
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let status = decoder
            .decompress(
                &comp[total_in..],
                &mut out[total_out..],
                FlushDecompress::Sync,
            )
            .map_err(|e| YomiriError::ParseError(format!("Inflate DictZip gagal: {e}")))?;
        let consumed = (decoder.total_in() - before_in) as usize;
        let produced = (decoder.total_out() - before_out) as usize;
        total_in += consumed;
        total_out += produced;

        if matches!(status, Status::StreamEnd)
            || total_in >= comp.len()
            || (consumed == 0 && produced == 0)
        {
            break;
        }
    }
    out.truncate(total_out);
    Ok(out)
}
