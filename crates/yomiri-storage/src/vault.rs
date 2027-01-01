//! Safe local filesystem vault for books, covers, fonts, dictionaries, and snapshots.
//! Enforces strict path containment via `LocalVault::validate_child_path`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use yomiri_models::{YomiriError, YomiriResult};

const COVER_EXTENSIONS: [&str; 5] = ["webp", "jpg", "jpeg", "png", "gif"];
const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

/// Manages the local filesystem vault for books, covers, fonts, dictionaries, and snapshots.
#[derive(Debug, Clone)]
pub struct LocalVault {
    root: PathBuf,
}

impl LocalVault {
    pub fn open(root: impl AsRef<Path>) -> YomiriResult<Self> {
        let root = root.as_ref().to_path_buf();
        let subdirs = ["books", "covers", "fonts", "dicts", "snapshots", "cache"];
        fs::create_dir_all(&root)?;
        for sub in subdirs {
            fs::create_dir_all(root.join(sub))?;
        }
        Ok(Self { root })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn database_path(&self) -> PathBuf {
        self.root.join("yomiri.db")
    }

    #[must_use]
    pub fn books_dir(&self) -> PathBuf {
        self.root.join("books")
    }

    #[must_use]
    pub fn covers_dir(&self) -> PathBuf {
        self.root.join("covers")
    }

    #[must_use]
    pub fn fonts_dir(&self) -> PathBuf {
        self.root.join("fonts")
    }

    #[must_use]
    pub fn dicts_dir(&self) -> PathBuf {
        self.root.join("dicts")
    }

    #[must_use]
    pub fn snapshots_dir(&self) -> PathBuf {
        self.root.join("snapshots")
    }

    #[must_use]
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn validate_child_path(&self, candidate: &Path) -> YomiriResult<PathBuf> {
        let canonical_root = self
            .root
            .canonicalize()
            .map_err(|e| YomiriError::IoError(e.to_string()))?;
        let canonical_candidate = candidate
            .canonicalize()
            .map_err(|e| YomiriError::IoError(e.to_string()))?;

        if !canonical_candidate.starts_with(&canonical_root) {
            return Err(YomiriError::Unauthorized(
                "Akses path di luar direktori vault ditolak".to_string(),
            ));
        }
        Ok(canonical_candidate)
    }

    /// Resolve a sync destination before writing any bytes from a personal store.
    pub fn sync_target(
        &self,
        book_id: &str,
        extension: &str,
        cover: bool,
    ) -> YomiriResult<PathBuf> {
        validate_safe_id(book_id)?;
        if extension.is_empty()
            || extension.len() > 16
            || !extension.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(YomiriError::ValidationError(
                "Ekstensi berkas tidak valid".into(),
            ));
        }
        let dir = if cover {
            self.covers_dir()
        } else {
            self.books_dir()
        };
        let safe_dir = self.validate_child_path(&dir)?;
        let path = safe_dir.join(format!("{book_id}.{extension}"));
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() && !metadata.is_symlink() => {
                let safe = self.validate_child_path(&path)?;
                if safe.parent() == Some(safe_dir.as_path()) {
                    return Ok(safe);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(err) => return Err(err.into()),
            _ => {}
        }
        Err(YomiriError::Unauthorized(
            "Lokasi sinkronisasi tidak aman".into(),
        ))
    }

    /// Only stale files created by the transfer pipeline. No directory traversal or symlinks.
    pub fn clean_stale_transfers(&self) -> YomiriResult<u64> {
        let cache = self.validate_child_path(&self.cache_dir())?;
        let mut bytes = 0;
        for entry in fs::read_dir(cache)?.flatten() {
            let path = entry.path();
            let Some((prefix, id)) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.split_once('-'))
            else {
                continue;
            };
            if !matches!(prefix, "saf" | "opds" | "export") || uuid::Uuid::parse_str(id).is_err() {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file()
                || !meta
                    .modified()
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= 86400)
            {
                continue;
            }
            if fs::remove_file(self.validate_child_path(&path)?).is_ok() {
                bytes += meta.len();
            }
        }
        Ok(bytes)
    }

    /// Copies a source book file into `vault/books/<book_id>.<ext>` and validates containment.
    pub fn import_book_file(
        &self,
        book_id: &str,
        ext: &str,
        source: &Path,
    ) -> YomiriResult<PathBuf> {
        validate_safe_id(book_id)?;
        let clean_ext = sanitize_ext(ext);
        let dir = self.validate_child_path(&self.books_dir())?;
        crate::space::ensure(&dir, fs::metadata(source)?.len())?;
        let target = dir.join(format!("{book_id}.{clean_ext}"));
        let mut pending = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut fs::File::open(source)?, pending.as_file_mut())?;
        pending
            .persist(&target)
            .map_err(|e| YomiriError::IoError(e.error.to_string()))?;
        self.validate_child_path(&target)
    }

    /// Writes extracted cover image bytes into `vault/covers/<book_id>.<ext>`.
    pub fn save_cover_bytes(
        &self,
        book_id: &str,
        ext: &str,
        bytes: &[u8],
    ) -> YomiriResult<PathBuf> {
        validate_safe_id(book_id)?;
        let clean_ext = sanitize_ext(ext);
        let target = self.covers_dir().join(format!("{book_id}.{clean_ext}"));
        fs::write(&target, bytes).map_err(|e| YomiriError::IoError(e.to_string()))?;
        self.validate_child_path(&target)
    }

    /// Locates an existing local cover file for `book_id` inside `vault/covers/`.
    #[must_use]
    pub fn find_cover_file(&self, book_id: &str) -> Option<PathBuf> {
        if validate_safe_id(book_id).is_err() {
            return None;
        }
        for ext in COVER_EXTENSIONS {
            let candidate = self.covers_dir().join(format!("{book_id}.{ext}"));
            if candidate.is_file()
                && let Ok(safe) = self.validate_child_path(&candidate)
            {
                return Some(safe);
            }
        }
        None
    }

    /// Copies a validated local font (`.ttf`/`.otf`/`.woff`/`.woff2`) into `vault/fonts/`.
    pub fn save_font_file(&self, file_name: &str, source: &Path) -> YomiriResult<PathBuf> {
        validate_safe_filename(file_name)?;
        let ext = Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !FONT_EXTENSIONS.contains(&ext.as_str()) {
            return Err(YomiriError::UnsupportedFormat(format!(
                "Format font tidak didukung: .{ext} (mendukung ttf, otf, woff, woff2)"
            )));
        }
        let target = self.fonts_dir().join(file_name);
        fs::copy(source, &target).map_err(|e| YomiriError::IoError(e.to_string()))?;
        self.validate_child_path(&target)
    }

    /// Locates a registered custom font file safely inside `vault/fonts/`.
    #[must_use]
    pub fn find_font_file(&self, file_name: &str) -> Option<PathBuf> {
        if validate_safe_filename(file_name).is_err() {
            return None;
        }
        let candidate = self.fonts_dir().join(file_name);
        if candidate.is_file()
            && let Ok(safe) = self.validate_child_path(&candidate)
        {
            return Some(safe);
        }
        None
    }

    /// Removes a registered custom font file safely from `vault/fonts/`.
    pub fn remove_font_file(&self, file_name: &str) -> YomiriResult<()> {
        if let Some(safe) = self.find_font_file(file_name) {
            let _ = fs::remove_file(safe);
        }
        Ok(())
    }

    /// Permanently deletes book file and local cover from the vault after containment checks.
    pub fn remove_book_files(&self, book_id: &str, local_path: Option<&str>) -> YomiriResult<()> {
        if let Some(p) = local_path {
            let path = Path::new(p);
            if path.is_file()
                && let Ok(safe) = self.validate_child_path(path)
            {
                let _ = fs::remove_file(safe);
            }
        }
        if let Some(cover) = self.find_cover_file(book_id) {
            let _ = fs::remove_file(cover);
        }
        Ok(())
    }
}

fn validate_safe_id(id: &str) -> YomiriResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if !valid {
        return Err(YomiriError::Unauthorized(
            "ID buku mengandung karakter tidak valid".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_safe_filename(name: &str) -> YomiriResult<()> {
    let valid = !name.is_empty()
        && name.len() <= 180
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    if !valid {
        return Err(YomiriError::Unauthorized(
            "Nama berkas mengandung karakter tidak aman".to_string(),
        ));
    }
    Ok(())
}

/// Publish only a complete, synced ZIP on the destination volume. A failed
/// source read, encoder, flush, or rename leaves the previous export in place.
pub(crate) fn publish_archive(
    vault: &LocalVault,
    dest: &Path,
    write: impl FnOnce(&mut zip::ZipWriter<fs::File>) -> YomiriResult<()>,
) -> YomiriResult<u64> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Never include the output ZIP in its own input or replace a live book.
    // Android's intermediate export lives in cache, outside those folders.
    let parent_path = parent.canonicalize()?;
    let root = vault.validate_child_path(vault.root())?;
    if let Ok(relative) = parent_path.strip_prefix(&root) {
        let managed = relative.iter().next().is_some_and(|dir| {
            [
                "books",
                "dicts",
                "covers",
                "fonts",
                "snapshots",
                ".restore-active",
            ]
            .iter()
            .any(|name| dir.to_string_lossy().eq_ignore_ascii_case(name))
        });
        let database = relative.as_os_str().is_empty()
            && dest.file_name().is_some_and(|name| {
                let name = name.to_string_lossy().to_ascii_lowercase();
                name.starts_with("yomiri.db") || name.starts_with(".restore-")
            });
        if managed || database {
            return Err(YomiriError::ValidationError(
                "Pilih lokasi ekspor di luar folder data pustaka.".into(),
            ));
        }
    }
    let staged = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = zip::ZipWriter::new(staged.reopen()?);
    write(&mut zip)?;
    let file = zip
        .finish()
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    file.sync_all()?;
    let size = file.metadata()?.len();
    drop(file);
    staged.persist(dest).map_err(|e| e.error)?;
    Ok(size)
}

/// Validate the entire index before importing a snapshot, backup or HDZ package.
pub(crate) fn validate_archive_entries(
    archive: &mut zip::ZipArchive<fs::File>,
) -> YomiriResult<()> {
    let invalid = |e: zip::result::ZipError| YomiriError::ParseError(e.to_string());
    archive.validate_header_consistency().map_err(invalid)?;
    let mut names = std::collections::HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(invalid)?;
        let name = entry.name().map_err(invalid)?;
        if entry.is_symlink()
            || entry.enclosed_name().is_none()
            || name.contains(['\\', ':', '\0'])
            || name
                .strip_suffix('/')
                .unwrap_or(&name)
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            || !names.insert(name.into_owned())
        {
            return Err(YomiriError::Unauthorized(
                "Entri arsip tidak aman atau duplikat".to_owned(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn sanitize_ext(ext: &str) -> String {
    let cleaned: String = ext
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        "bin".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Write};

    #[test]
    fn failed_zip_writes_leave_no_partial_archive() {
        let dir = tempfile::tempdir().unwrap();
        let separate = tempfile::tempdir().unwrap();
        let vault = LocalVault::open(separate.path()).unwrap();
        let dest = dir.path().join("export.hdz");
        fs::write(&dest, b"last good copy").unwrap();
        for kind in [ErrorKind::StorageFull, ErrorKind::WriteZero] {
            let result = publish_archive(&vault, &dest, |zip| {
                zip.start_file("book/test.txt", zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(b"partial book")?;
                Err(std::io::Error::from(kind).into())
            });
            assert!(result.is_err());
            assert_eq!(fs::read(&dest).unwrap(), b"last good copy");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }
}
