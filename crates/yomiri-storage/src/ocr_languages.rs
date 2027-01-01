//! Device-local LSTM data files for the bundled PDF recognizer.
use crate::LocalVault;
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};
use yomiri_models::{YomiriError, YomiriResult};

pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

pub fn valid_code(code: &str) -> bool {
    code.len() == 3
        && code.bytes().all(|b| b.is_ascii_lowercase())
        && !matches!(code, "ind" | "eng" | "con" | "aux" | "prn" | "nul")
}

fn invalid() -> YomiriError {
    YomiriError::ParseError("Paket bahasa tidak valid".into())
}

fn validate(bytes: &[u8]) -> YomiriResult<()> {
    // Little-endian traineddata directory. Require LSTM, alphabet and recoder.
    if bytes.len() < 196 || bytes.len() as u64 > MAX_BYTES || bytes[..4] != 24i32.to_le_bytes() {
        return Err(invalid());
    }
    let mut previous = 195;
    let mut offsets = [bytes.len(); 24];
    for (index, entry) in bytes[4..196].as_chunks::<8>().0.iter().enumerate() {
        let offset = i64::from_le_bytes(*entry);
        if offset == -1 && !matches!(index, 17 | 21 | 22) {
            continue;
        }
        if offset <= previous || offset >= bytes.len() as i64 {
            return Err(invalid());
        }
        previous = offset;
        offsets[index] = offset as usize;
    }
    let component = |index: usize| {
        let start = offsets[index];
        let end = offsets[index + 1..]
            .iter()
            .copied()
            .find(|&at| at < bytes.len())
            .unwrap_or(bytes.len());
        &bytes[start..end]
    };
    let alphabet = std::str::from_utf8(component(21)).map_err(|_| invalid())?;
    let mut lines = alphabet.lines();
    let count = lines
        .next()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .ok_or_else(invalid)?;
    let recoder = component(22);
    // Directory offsets alone also accept a truncated or empty LSTM model.
    // Cross-check the alphabet with the recoder before exposing it to the worker.
    if component(17).len() < 32
        || count == 0
        || lines.count() != count
        || recoder.len() < 4
        || recoder[..4] != (count as u32).to_le_bytes()
        || recoder.len() < 4 + count * 5
    {
        return Err(invalid());
    }
    Ok(())
}

impl LocalVault {
    fn language_dir(&self) -> YomiriResult<PathBuf> {
        let root = self.validate_child_path(self.root())?;
        let dir = root.join("ocr-languages");
        if !dir.exists() {
            fs::create_dir_all(&dir)?;
        }
        if self.validate_child_path(&dir)? != dir {
            return Err(invalid());
        }
        Ok(dir)
    }

    fn language_path(&self, code: &str) -> YomiriResult<PathBuf> {
        if !valid_code(code) {
            return Err(invalid());
        }
        let path = self.language_dir()?.join(format!("{code}.traineddata"));
        if self.validate_child_path(&path)? != path {
            return Err(invalid());
        }
        Ok(path)
    }

    pub fn ocr_languages(&self) -> YomiriResult<Vec<String>> {
        let mut codes = Vec::new();
        for entry in fs::read_dir(self.language_dir()?)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(code) = name.to_str().and_then(|s| s.strip_suffix(".traineddata"))
                && valid_code(code)
                && entry.file_type()?.is_file()
            {
                codes.push(code.to_owned());
            }
        }
        codes.sort();
        Ok(codes)
    }

    pub fn install_ocr_language(&self, code: &str, bytes: &[u8]) -> YomiriResult<()> {
        if !valid_code(code) {
            return Err(invalid());
        }
        validate(bytes)?;
        let dir = self.language_dir()?;
        crate::space::ensure(&dir, bytes.len() as u64)?;
        let path = dir.join(format!("{code}.traineddata"));
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
    pub fn read_ocr_language(&self, code: &str) -> YomiriResult<Vec<u8>> {
        let mut data = Vec::new();
        fs::File::open(self.language_path(code)?)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)?;
        validate(&data)?;
        Ok(data)
    }
    pub fn remove_ocr_language(&self, code: &str) -> YomiriResult<()> {
        fs::remove_file(self.language_path(code)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_offsets_reserved_codes_and_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LocalVault::open(dir.path()).unwrap();
        let mut data = vec![255; 256];
        data[..4].copy_from_slice(&24i32.to_le_bytes());
        assert!(vault.install_ocr_language("fra", &data).is_err());
        for (i, offset) in [(17, 196i64), (21, 230), (22, 240)] {
            data[4 + i * 8..12 + i * 8].copy_from_slice(&offset.to_le_bytes());
        }
        for code in ["../", "con", "eng", "ind", "FRA"] {
            assert!(vault.install_ocr_language(code, &data).is_err());
        }
        assert!(vault.install_ocr_language("fra", &data).is_err());
        assert!(vault.ocr_languages().unwrap().is_empty());
        data[230..240].copy_from_slice(b"1\nA Latin\n");
        data[240..244].copy_from_slice(&1u32.to_le_bytes());
        assert!(vault.install_ocr_language("fra", &data[..245]).is_err());
        vault.install_ocr_language("fra", &data).unwrap();
        assert!(vault.install_ocr_language("fra", &data).is_err());
        assert_eq!(vault.read_ocr_language("fra").unwrap(), data);
        assert_eq!(vault.ocr_languages().unwrap(), ["fra"]);
        vault.remove_ocr_language("fra").unwrap();
        assert!(vault.ocr_languages().unwrap().is_empty());
    }
}
