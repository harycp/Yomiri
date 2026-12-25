//! Full MD5 and KOReader-compatible partial MD5 hashing for book deduplication & sync.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use yomiri_models::{YomiriError, YomiriResult};
use md5::{Digest, Md5};

/// Computed hashes and byte size for an imported book file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFingerprint {
    pub md5: String,
    pub partial_md5: String,
    pub file_size: i64,
}

/// Computes full MD5, KOReader partial MD5, and exact byte length in a single file pass.
pub fn compute_file_fingerprint(path: &Path) -> YomiriResult<FileFingerprint> {
    let mut file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
    let metadata = file
        .metadata()
        .map_err(|e| YomiriError::IoError(e.to_string()))?;
    let file_size = metadata.len();

    // Full MD5
    let mut full_hasher = Md5::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        if n == 0 {
            break;
        }
        full_hasher.update(&buf[..n]);
    }
    let md5 = hex::encode(full_hasher.finalize());

    // KOReader partial MD5: reads 1024-byte samples at offsets 0 and 1024 * 4^i for i = 0..=10
    let mut partial_hasher = Md5::new();
    let mut sample = [0u8; 1024];
    for step in -1i32..=10 {
        let offset = if step < 0 {
            0u64
        } else {
            1024u64.checked_shl((step as u32) * 2).unwrap_or(u64::MAX)
        };
        if offset >= file_size {
            break;
        }
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let n = read_at_most(&mut file, &mut sample)
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        if n > 0 {
            partial_hasher.update(&sample[..n]);
        }
    }
    let partial_md5 = hex::encode(partial_hasher.finalize());

    Ok(FileFingerprint {
        md5,
        partial_md5,
        file_size: i64::try_from(file_size).unwrap_or(i64::MAX),
    })
}

/// Computes only KOReader-compatible partial MD5 for an existing file without reading the full file.
pub fn compute_partial_md5(path: &Path) -> YomiriResult<String> {
    let mut file = File::open(path).map_err(|e| YomiriError::IoError(e.to_string()))?;
    let file_size = file
        .metadata()
        .map_err(|e| YomiriError::IoError(e.to_string()))?
        .len();
    let mut partial_hasher = Md5::new();
    let mut sample = [0u8; 1024];
    for step in -1i32..=10 {
        let offset = if step < 0 {
            0u64
        } else {
            1024u64.checked_shl((step as u32) * 2).unwrap_or(u64::MAX)
        };
        if offset >= file_size {
            break;
        }
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let n = read_at_most(&mut file, &mut sample)
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        if n > 0 {
            partial_hasher.update(&sample[..n]);
        }
    }
    Ok(hex::encode(partial_hasher.finalize()))
}

fn read_at_most(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

/// Computes a fast MD5 hex digest for raw in-memory bytes (e.g., cover images).
#[must_use]
pub fn md5_bytes_hex(bytes: &[u8]) -> String {
    let mut hasher = Md5::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn computes_deterministic_full_and_partial_md5() {
        let mut tmp = NamedTempFile::new().expect("temp file");
        tmp.write_all(&vec![b'h'; 8192]).expect("write");
        let fp = compute_file_fingerprint(tmp.path()).expect("fingerprint");
        assert_eq!(fp.md5.len(), 32);
        assert_eq!(fp.partial_md5.len(), 32);
        assert_eq!(fp.file_size, 8192);
    }
}
