//! Match the book bytes being copied against the database inside the same ZIP.
//! Never follow an absolute path stored on the device that made the backup.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
};

use md5::Md5;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use yomiri_models::{YomiriError, YomiriResult};
use zip::{ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{reading_activity::db, vault::validate_safe_filename};

const MARKER: &str = "yomiri-backup.json";

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum BackupKind {
    SnapshotV1,
    FullV1 { books_sha256: String },
}

impl BackupKind {
    pub(super) fn write(&self, zip: &mut ZipWriter<File>) -> YomiriResult<()> {
        zip.start_file(MARKER, SimpleFileOptions::default())
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        zip.write_all(&serde_json::to_vec(self)?)?;
        Ok(())
    }

    // Older archives had no marker. Their database is still authoritative.
    pub(super) fn read(zip: &mut ZipArchive<File>) -> YomiriResult<Option<Self>> {
        let mut entry = match zip.by_name(MARKER) {
            Ok(entry) => entry,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(YomiriError::ParseError(e.to_string())),
        };
        let mut bytes = Vec::new();
        entry.by_ref().take(513).read_to_end(&mut bytes)?;
        if bytes.len() > 512 {
            return Err(YomiriError::ParseError(
                "Penanda cadangan terlalu besar.".into(),
            ));
        }
        serde_json::from_slice(&bytes).map(Some).map_err(|_| {
            YomiriError::ParseError("Jenis atau versi cadangan tidak dikenali.".into())
        })
    }
}

struct Expected {
    size: i64,
    fingerprint: String,
}

#[derive(Default)]
pub(super) struct Inventory {
    required: BTreeMap<String, Expected>,
    copied: BTreeMap<String, [u8; 32]>,
}

impl Inventory {
    pub(super) fn from_database(conn: &Connection) -> YomiriResult<Self> {
        let mut inventory = Self::default();
        // Include recoverable trash too. Cloud-only records have no local file.
        let mut stmt = conn
            .prepare(
                "SELECT id, local_path, file_size, md5 FROM books WHERE local_path IS NOT NULL",
            )
            .map_err(db)?;
        let mut rows = stmt.query([]).map_err(db)?;
        while let Some(row) = rows.next().map_err(db)? {
            let id: String = row.get(0).map_err(db)?;
            let path: String = row.get(1).map_err(db)?;
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            validate_safe_filename(name)?;
            if !name
                .rsplit_once('.')
                .is_some_and(|(stem, ext)| stem == id && !ext.is_empty())
            {
                return Err(YomiriError::ValidationError(
                    "Nama berkas buku tidak sesuai dengan pustaka.".into(),
                ));
            }
            inventory.required.insert(
                name.to_owned(),
                Expected {
                    size: row.get(2).map_err(db)?,
                    fingerprint: row.get(3).map_err(db)?,
                },
            );
        }
        Ok(inventory)
    }

    /// Digest the actual bytes sent to the ZIP or staging file in a single pass.
    pub(super) fn copy(
        &mut self,
        name: &str,
        mut input: impl Read,
        mut output: impl Write,
    ) -> YomiriResult<()> {
        let Some(filename) = name.strip_prefix("books/") else {
            std::io::copy(&mut input, &mut output)?;
            return Ok(());
        };
        let expected = self.required.remove(filename);
        // MD5 is the existing import identifier. Do not interpret older opaque IDs as hashes.
        let fingerprint = expected
            .as_ref()
            .map(|e| e.fingerprint.as_str())
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        let mut legacy = fingerprint.map(|_| Md5::new());
        let mut sha = Sha256::new();
        let mut bytes = 0u64;
        let mut buf = vec![0; 64 * 1024];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            bytes += n as u64;
            sha.update(&buf[..n]);
            if let Some(h) = &mut legacy {
                h.update(&buf[..n]);
            }
        }
        let wrong_size = expected
            .as_ref()
            .is_some_and(|e| e.size > 0 && e.size as u64 != bytes);
        let wrong_book = legacy
            .zip(fingerprint)
            .is_some_and(|(h, id)| !id.eq_ignore_ascii_case(&format!("{:x}", h.finalize())));
        if wrong_size || wrong_book {
            return Err(YomiriError::ValidationError(
                "Isi berkas buku tidak sesuai dengan database cadangan.".into(),
            ));
        }
        if self
            .copied
            .insert(filename.to_ascii_lowercase(), sha.finalize().into())
            .is_some()
        {
            return Err(YomiriError::ValidationError(
                "Nama berkas buku ganda.".into(),
            ));
        }
        Ok(())
    }

    /// A stable checksum independent of directory traversal and ZIP entry order.
    pub(super) fn finish(self) -> YomiriResult<String> {
        if !self.required.is_empty() {
            return Err(YomiriError::ValidationError(format!(
                "Cadangan tidak lengkap. Berkas untuk {} buku lokal tidak ditemukan.",
                self.required.len()
            )));
        }
        let mut sum = Sha256::new();
        for (name, digest) in self.copied {
            sum.update(name.as_bytes());
            sum.update([0]);
            sum.update(digest);
        }
        Ok(format!("{:x}", sum.finalize()))
    }
}
