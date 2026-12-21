//! WAL-safe automated SQLite snapshots (`VACUUM INTO` + ZIP rotation) and Full Vault Backup/Restore
//! including `books/`, `covers/`, `fonts/`, and `dicts/`.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Duration,
};

use chrono::Utc;
use haread_models::{HareadError, HareadResult, SnapshotInfo};
use rusqlite::{Connection, backup::Backup};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{StorageEngine, vault::validate_safe_filename};

const SNAPSHOT_PREFIX: &str = "haread-snapshot-";
const VAULT_BACKUP_DIRS: [&str; 4] = ["books", "covers", "fonts", "dicts"];

impl StorageEngine {
    /// Creates a WAL-safe compressed snapshot of `haread.db` using `VACUUM INTO`
    /// and prunes oldest snapshots beyond `max_snapshots`.
    pub fn create_snapshot(&self, max_snapshots: u32) -> HareadResult<SnapshotInfo> {
        let now = Utc::now();
        let stamp = now.format("%Y%m%d-%H%M%S-%3f").to_string();
        let temp_db = self.vault().cache_dir().join(format!("vacuum_{stamp}.db"));
        let _ = fs::remove_file(&temp_db);

        {
            let conn = self.lock_conn()?;
            let escaped_path = temp_db.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped_path}';"))
                .map_err(|e| HareadError::StorageError(format!("VACUUM INTO gagal: {e}")))?;
        }

        let file_name = format!("{SNAPSHOT_PREFIX}{stamp}.zip");
        let zip_path = self.vault().snapshots_dir().join(&file_name);

        let db_bytes = fs::read(&temp_db)?;
        let _ = fs::remove_file(&temp_db);

        {
            let f = File::create(&zip_path)?;
            let mut zip = ZipWriter::new(f);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("haread.db", options)
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            zip.write_all(&db_bytes)?;
            zip.finish()
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
        }

        let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
        self.prune_old_snapshots(max_snapshots.max(1) as usize)?;

        Ok(SnapshotInfo {
            file_name,
            created_at: now.to_rfc3339(),
            size_bytes,
        })
    }

    /// Lists all local snapshots newest-first.
    pub fn list_snapshots(&self) -> HareadResult<Vec<SnapshotInfo>> {
        let mut items = Vec::new();
        for entry in fs::read_dir(self.vault().snapshots_dir())? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.starts_with(SNAPSHOT_PREFIX) || !fname.ends_with(".zip") {
                continue;
            }
            let meta = entry.metadata()?;
            let modified = meta
                .modified()
                .ok()
                .map(chrono::DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);
            items.push(SnapshotInfo {
                file_name: fname.to_string(),
                created_at: modified.to_rfc3339(),
                size_bytes: meta.len(),
            });
        }
        items.sort_by(|a, b| b.file_name.cmp(&a.file_name));
        Ok(items)
    }

    /// Restores a snapshot atomically into the live SQLite connection via SQLite's online Backup API.
    /// Runs `PRAGMA integrity_check` before swapping and creates a pre-restore safety snapshot first.
    pub fn restore_snapshot(&self, file_name: &str) -> HareadResult<()> {
        validate_safe_filename(file_name)?;
        let zip_path = self.vault().snapshots_dir().join(file_name);
        let safe_zip = self.vault().validate_child_path(&zip_path)?;

        let _ = self.create_snapshot(30);

        let f = File::open(&safe_zip)?;
        let mut archive = ZipArchive::new(f)
            .map_err(|e| HareadError::ParseError(format!("Snapshot ZIP korup: {e}")))?;
        let mut db_entry = archive.by_name("haread.db").map_err(|e| {
            HareadError::ParseError(format!("haread.db tidak ada di snapshot: {e}"))
        })?;
        let mut db_bytes = Vec::new();
        db_entry.read_to_end(&mut db_bytes)?;

        if !db_bytes.starts_with(b"SQLite format 3\0") {
            return Err(HareadError::ParseError(
                "Berkas snapshot bukan database SQLite yang valid".to_string(),
            ));
        }

        let temp_restore = self
            .vault()
            .cache_dir()
            .join(format!("restore_{}.db", Utc::now().timestamp_millis()));
        fs::write(&temp_restore, &db_bytes)?;

        let result = self.replace_live_db_from_file(&temp_restore);
        let _ = fs::remove_file(&temp_restore);
        result
    }

    pub fn delete_snapshot(&self, file_name: &str) -> HareadResult<()> {
        validate_safe_filename(file_name)?;
        let zip_path = self.vault().snapshots_dir().join(file_name);
        let safe_zip = self.vault().validate_child_path(&zip_path)?;
        fs::remove_file(safe_zip)?;
        Ok(())
    }

    /// Exports a full vault backup ZIP containing WAL-safe `haread.db`, `books/`, `covers/`, `fonts/`, and `dicts/`.
    pub fn export_full_vault_backup(&self, dest_path: &Path) -> HareadResult<u64> {
        let temp_db = self
            .vault()
            .cache_dir()
            .join(format!("backup_{}.db", Utc::now().timestamp_millis()));
        let _ = fs::remove_file(&temp_db);

        {
            let conn = self.lock_conn()?;
            let escaped = temp_db.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))
                .map_err(|e| HareadError::StorageError(format!("VACUUM INTO gagal: {e}")))?;
        }

        let f = File::create(dest_path)?;
        let mut zip = ZipWriter::new(f);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let db_bytes = fs::read(&temp_db)?;
        let _ = fs::remove_file(&temp_db);
        zip.start_file("haread.db", options)
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        zip.write_all(&db_bytes)?;

        for dir_name in VAULT_BACKUP_DIRS {
            let dir_path = self.vault().root().join(dir_name);
            if !dir_path.is_dir() {
                continue;
            }
            write_dir_recursive_to_zip(&dir_path, dir_name, &mut zip, options)?;
        }

        zip.finish()
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0))
    }

    /// Restores a full vault backup ZIP with strict path-traversal guards, integrity check, and online DB restoration.
    pub fn restore_full_vault_backup(&self, source_path: &Path) -> HareadResult<()> {
        let f = File::open(source_path)?;
        let mut archive = ZipArchive::new(f)
            .map_err(|e| HareadError::ParseError(format!("Backup ZIP tidak valid: {e}")))?;

        let mut has_db = false;
        for i in 0..archive.len() {
            let entry = archive
                .by_index(i)
                .map_err(|e| HareadError::ParseError(e.to_string()))?;
            let name = entry.name();
            if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
                return Err(HareadError::Unauthorized(format!(
                    "Entri backup tidak aman: {name}"
                )));
            }
            if name == "haread.db" {
                has_db = true;
            }
        }
        if !has_db {
            return Err(HareadError::ParseError(
                "Arsip backup tidak mengandung haread.db".to_string(),
            ));
        }

        let _ = self.create_snapshot(30);

        let mut db_bytes = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| HareadError::ParseError(e.to_string()))?;
            let name = entry.name().to_string();
            if entry.is_dir() {
                continue;
            }
            if name == "haread.db" {
                entry.read_to_end(&mut db_bytes)?;
                continue;
            }
            let Some((dir_name, rel_path)) = name.split_once('/') else {
                continue;
            };
            if !VAULT_BACKUP_DIRS.contains(&dir_name) {
                continue;
            }
            let segments: Vec<&str> = rel_path.split('/').collect();
            if segments.is_empty()
                || (dir_name != "dicts" && segments.len() > 1)
                || segments.len() > 3
                || segments.iter().any(|s| validate_safe_filename(s).is_err())
            {
                continue;
            }
            let mut target = self.vault().root().join(dir_name);
            for seg in &segments {
                target = target.join(seg);
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            fs::write(&target, &buf)?;
        }

        if !db_bytes.starts_with(b"SQLite format 3\0") {
            return Err(HareadError::ParseError(
                "haread.db di dalam backup korup".to_string(),
            ));
        }

        let temp_restore = self
            .vault()
            .cache_dir()
            .join(format!("full_restore_{}.db", Utc::now().timestamp_millis()));
        fs::write(&temp_restore, &db_bytes)?;
        let res = self.replace_live_db_from_file(&temp_restore);
        let _ = fs::remove_file(&temp_restore);
        res
    }

    fn replace_live_db_from_file(&self, source_db: &Path) -> HareadResult<()> {
        let src_conn = Connection::open(source_db)
            .map_err(|e| HareadError::StorageError(format!("Gagal membuka snapshot DB: {e}")))?;

        let integrity: String = src_conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .map_err(|e| {
                HareadError::StorageError(format!("Pemeriksaan integritas DB gagal: {e}"))
            })?;
        if !integrity.eq_ignore_ascii_case("ok") {
            return Err(HareadError::ParseError(format!(
                "Database cadangan gagal pemeriksaan integritas: {integrity}"
            )));
        }

        let mut dst_conn = self.lock_conn()?;
        {
            let backup = Backup::new(&src_conn, &mut dst_conn).map_err(|e| {
                HareadError::StorageError(format!("Gagal inisialisasi restore DB: {e}"))
            })?;
            backup
                .run_to_completion(100, Duration::from_millis(5), None)
                .map_err(|e| HareadError::StorageError(format!("Restore DB gagal: {e}")))?;
        }
        crate::migrations::run_migrations(&dst_conn)?;
        Ok(())
    }

    fn prune_old_snapshots(&self, limit: usize) -> HareadResult<()> {
        let snaps = self.list_snapshots()?;
        for old in snaps.into_iter().skip(limit) {
            let _ = self.delete_snapshot(&old.file_name);
        }
        Ok(())
    }
}

fn write_dir_recursive_to_zip(
    dir_path: &Path,
    prefix: &str,
    zip: &mut ZipWriter<File>,
    options: SimpleFileOptions,
) -> HareadResult<()> {
    for entry in fs::read_dir(dir_path)? {
        let entry = entry?;
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if validate_safe_filename(fname).is_err() {
            continue;
        }
        let zip_name = format!("{prefix}/{fname}");
        if path.is_dir() && prefix.starts_with("dicts") {
            write_dir_recursive_to_zip(&path, &zip_name, zip, options)?;
        } else if path.is_file() {
            let bytes = fs::read(&path)?;
            zip.start_file(zip_name, options)
                .map_err(|e| HareadError::StorageError(e.to_string()))?;
            zip.write_all(&bytes)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use haread_models::{Book, BookFormat};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn creates_rotates_and_restores_wal_safe_snapshots_and_full_backup_with_fonts() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let book1 = Book::new("Original Book", "Author A", "md5-1", BookFormat::Epub);
        storage.upsert_book(&book1).unwrap();

        let snap = storage.create_snapshot(2).unwrap();
        assert!(snap.size_bytes > 0);

        let book2 = Book::new("Second Book", "Author B", "md5-2", BookFormat::Epub);
        storage.upsert_book(&book2).unwrap();
        assert_eq!(storage.list_books(false).unwrap().len(), 2);

        storage.restore_snapshot(&snap.file_name).unwrap();
        let books_after = storage.list_books(false).unwrap();
        assert_eq!(books_after.len(), 1);
        assert_eq!(books_after[0].title, "Original Book");

        storage.create_snapshot(2).unwrap();
        storage.create_snapshot(2).unwrap();
        assert!(storage.list_snapshots().unwrap().len() <= 2);

        let dummy_font = dir.path().join("MyFont.woff2");
        fs::write(&dummy_font, b"wOF2dummyfontbytes").unwrap();
        storage.import_custom_font(&dummy_font).unwrap();

        let backup_zip = dir.path().join("full_backup.zip");
        let bytes_written = storage.export_full_vault_backup(&backup_zip).unwrap();
        assert!(bytes_written > 0);

        let dir2 = tempdir().unwrap();
        let storage2 = StorageEngine::open_in_vault(dir2.path()).unwrap();
        storage2.restore_full_vault_backup(&backup_zip).unwrap();
        assert_eq!(storage2.list_books(false).unwrap().len(), 1);
        assert_eq!(storage2.list_custom_fonts().unwrap().len(), 1);
        assert!(storage2.vault().find_font_file("MyFont.woff2").is_some());
    }
}
