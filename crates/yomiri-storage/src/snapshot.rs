//! WAL-safe automated SQLite snapshots (`VACUUM INTO` + ZIP rotation) and Full Vault Backup/Restore
//! including `books/`, `covers/`, `fonts/`, and `dicts/`.

mod inventory;
mod recovery;

use inventory::{BackupKind, Inventory};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Duration,
};

use chrono::Utc;
use rusqlite::{Connection, backup::Backup};
use yomiri_models::{SnapshotInfo, YomiriError, YomiriResult};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{StorageEngine, vault::validate_safe_filename};

const SNAPSHOT_PREFIX: &str = "yomiri-snapshot-";
const VAULT_BACKUP_DIRS: [&str; 4] = ["books", "covers", "fonts", "dicts"];

impl StorageEngine {
    fn write_database(
        &self,
        zip: &mut ZipWriter<File>,
        inventory: Option<&mut Inventory>,
    ) -> YomiriResult<()> {
        let cache = self
            .vault()
            .validate_child_path(&self.vault().cache_dir())?;
        let temp = tempfile::NamedTempFile::new_in(cache)?;
        self.lock_conn()?
            .execute("VACUUM INTO ?1", [temp.path().to_string_lossy().as_ref()])
            .map_err(|_| {
                YomiriError::StorageError(
                    "Ruang untuk salinan database tidak mencukupi atau database sedang dipakai."
                        .into(),
                )
            })?;
        {
            // Keep wishlist metadata but leave device-specific transfers and session preferences behind.
            let copy =
                rusqlite::Connection::open(temp.path()).map_err(crate::reading_activity::db)?;
            copy.execute_batch("PRAGMA journal_mode=DELETE;
                 DELETE FROM discovery_saved WHERE wanted=0;
                 UPDATE discovery_saved SET pending=NULL,details=json_set(details,'$.pending',NULL) WHERE pending IS NOT NULL;
                 DELETE FROM discovery_layout;
                 DELETE FROM discovery_exclusions;
                 DELETE FROM discovery_options;").map_err(crate::reading_activity::db)?;
            if let Some(books) = inventory {
                *books = Inventory::from_database(&copy)?;
            }
        }
        start_member(zip, "yomiri.db", temp.as_file())?;
        std::io::copy(&mut temp.reopen()?, zip)?;
        Ok(())
    }

    /// Only publish a complete snapshot. Keep existing snapshots on a failed write.
    pub fn create_snapshot(&self, max_snapshots: u32) -> YomiriResult<SnapshotInfo> {
        let now = Utc::now();
        let stamp = now.format("%Y%m%d-%H%M%S-%9f").to_string();
        let file_name = format!("{SNAPSHOT_PREFIX}{stamp}.zip");
        let folder = self
            .vault()
            .validate_child_path(&self.vault().snapshots_dir())?;
        let zip_path = folder.join(&file_name);
        let staged = tempfile::NamedTempFile::new_in(folder)?;
        let mut zip = ZipWriter::new(staged.reopen()?);
        self.write_database(&mut zip, None)?;
        BackupKind::SnapshotV1.write(&mut zip)?;
        zip.finish()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?
            .sync_all()?;
        staged.persist_noclobber(&zip_path).map_err(|e| e.error)?;
        let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
        self.prune_old_snapshots(max_snapshots.max(1) as usize)?;

        Ok(SnapshotInfo {
            file_name,
            created_at: now.to_rfc3339(),
            size_bytes,
        })
    }

    /// Lists all local snapshots newest-first.
    pub fn list_snapshots(&self) -> YomiriResult<Vec<SnapshotInfo>> {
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
    pub fn restore_snapshot(&self, file_name: &str) -> YomiriResult<()> {
        let _guard = self.recovery_guard()?;
        validate_safe_filename(file_name)?;
        let zip_path = self.vault().snapshots_dir().join(file_name);
        let safe_zip = self.vault().validate_child_path(&zip_path)?;

        let mut archive = ZipArchive::new(File::open(&safe_zip)?)
            .map_err(|e| YomiriError::ParseError(format!("Snapshot ZIP korup: {e}")))?;
        let (_temp, source) = self.prepare_restore(&mut archive)?;
        if matches!(
            BackupKind::read(&mut archive)?,
            Some(BackupKind::FullV1 { .. })
        ) {
            return Err(YomiriError::ValidationError(
                "Gunakan pemulihan cadangan penuh untuk arsip ini.".into(),
            ));
        }
        self.prepare_device_data(&source)
            .map_err(crate::reading_activity::db)?;
        drop(archive);
        self.create_snapshot(30)?;
        self.replace_live_db(&source)
    }

    pub fn delete_snapshot(&self, file_name: &str) -> YomiriResult<()> {
        validate_safe_filename(file_name)?;
        let zip_path = self.vault().snapshots_dir().join(file_name);
        let safe_zip = self.vault().validate_child_path(&zip_path)?;
        fs::remove_file(safe_zip)?;
        Ok(())
    }

    /// Exports a full vault backup ZIP containing WAL-safe `yomiri.db`, `books/`, `covers/`, `fonts/`, and `dicts/`.
    pub fn export_full_vault_backup(&self, dest_path: &Path) -> YomiriResult<u64> {
        crate::vault::publish_archive(self.vault(), dest_path, |zip| {
            let mut books = Inventory::default();
            self.write_database(zip, Some(&mut books))?;
            for dir_name in VAULT_BACKUP_DIRS {
                let folder = self.vault().root().join(dir_name);
                write_dir_recursive_to_zip(self.vault(), &folder, dir_name, zip, &mut books)?;
            }
            BackupKind::FullV1 {
                books_sha256: books.finish()?,
            }
            .write(zip)
        })
    }

    /// Restores a full vault backup ZIP with strict path-traversal guards, integrity check, and online DB restoration.
    pub fn restore_full_vault_backup(&self, source_path: &Path) -> YomiriResult<()> {
        let _guard = self.recovery_guard()?;
        let f = File::open(source_path)?;
        let mut archive = ZipArchive::new(f)
            .map_err(|e| YomiriError::ParseError(format!("Backup ZIP tidak valid: {e}")))?;

        let (_temp, source) = self.prepare_restore(&mut archive)?;
        let expected = match BackupKind::read(&mut archive)? {
            Some(BackupKind::SnapshotV1) => {
                return Err(YomiriError::ValidationError(
                    "Arsip ini hanya titik pulih database. Pilih cadangan penuh.".into(),
                ));
            }
            Some(BackupKind::FullV1 { books_sha256 }) => Some(books_sha256),
            None => None,
        };
        // Read requirements before rebasing. A malformed path must not silently
        // turn a missing local file into a cloud-only book.
        let mut books = Inventory::from_database(&source)?;
        self.prepare_device_data(&source)
            .map_err(crate::reading_activity::db)?;
        let cache = self
            .vault()
            .validate_child_path(&self.vault().cache_dir())?;
        let staging = tempfile::Builder::new()
            .prefix("restore-")
            .tempdir_in(cache)?;
        let mut prepared = Vec::new();
        let mut destinations = std::collections::HashSet::new();
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| YomiriError::ParseError(e.to_string()))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|e| YomiriError::ParseError(e.to_string()))?
                .into_owned();
            let Some((dir_name, rel_path)) = name.split_once('/') else {
                continue;
            };
            if !VAULT_BACKUP_DIRS.contains(&dir_name) {
                continue;
            }
            let segments: Vec<&str> = rel_path.split('/').collect();
            if segments.is_empty()
                || (dir_name != "dicts" && segments.len() > 1)
                || segments.len() > 16
                || segments.iter().any(|s| validate_safe_filename(s).is_err())
            {
                return Err(YomiriError::ParseError(
                    "Nama berkas cadangan tidak didukung.".into(),
                ));
            }
            if !destinations.insert(name.to_ascii_lowercase()) {
                return Err(YomiriError::ParseError(
                    "Nama berkas cadangan ganda.".into(),
                ));
            }
            let path = staging.path().join(format!("incoming-{i}"));
            let mut staged = File::create_new(&path)?;
            books.copy(&name, &mut entry, &mut staged)?;
            staged.sync_all()?;
            prepared.push((path, name));
        }
        let actual = books.finish()?;
        if expected.is_some_and(|sum| sum != actual) {
            return Err(YomiriError::ValidationError(
                "Isi buku dalam cadangan berubah atau tidak lengkap.".into(),
            ));
        }
        drop(archive);
        // Even an empty dictionary folder is a live-vault change. Defer
        // destination resolution until all staged content has passed validation.
        self.create_snapshot(30)?;
        self.install_files(staging, prepared, &source)
    }

    fn restore_target(&self, name: &str) -> YomiriResult<std::path::PathBuf> {
        let mut segments = name.split('/');
        let top = segments.next().unwrap_or_default();
        let depth = segments.clone().count();
        if !VAULT_BACKUP_DIRS.contains(&top)
            || depth == 0
            || depth > 16
            || (top != "dicts" && depth != 1)
            || segments.any(|s| validate_safe_filename(s).is_err())
        {
            return Err(YomiriError::ValidationError(
                "Tujuan pemulihan tidak aman.".into(),
            ));
        }
        let mut parts = name.split('/');
        let filename = parts
            .next_back()
            .ok_or_else(|| YomiriError::ValidationError("Nama berkas kosong.".into()))?;
        let mut parent = self.vault().validate_child_path(self.vault().root())?;
        for part in parts {
            let path = parent.join(part);
            if !path.try_exists()? {
                fs::create_dir(&path)?;
            }
            if !path.symlink_metadata()?.is_dir() {
                return Err(YomiriError::Unauthorized(
                    "Folder pemulihan tidak aman.".into(),
                ));
            }
            parent = self.vault().validate_child_path(&path)?;
        }
        let target = parent.join(filename);
        if target.try_exists()? && !target.symlink_metadata()?.is_file() {
            return Err(YomiriError::ValidationError(
                "Tujuan pemulihan bukan berkas biasa.".into(),
            ));
        }
        Ok(target)
    }

    fn prepare_restore(
        &self,
        archive: &mut ZipArchive<File>,
    ) -> YomiriResult<(tempfile::NamedTempFile, Connection)> {
        crate::vault::validate_archive_entries(archive)?;
        let mut entry = archive.by_name("yomiri.db").map_err(|e| {
            YomiriError::ParseError(format!("Database cadangan tidak ditemukan: {e}"))
        })?;
        let mut magic = [0u8; 16];
        entry.read_exact(&mut magic)?;
        if &magic != b"SQLite format 3\0" {
            return Err(YomiriError::ParseError(
                "Database cadangan bukan berkas SQLite".to_owned(),
            ));
        }
        let cache = self
            .vault()
            .validate_child_path(&self.vault().cache_dir())?;
        let mut temp = tempfile::NamedTempFile::new_in(cache)?;
        temp.write_all(&magic)?;
        std::io::copy(&mut entry, &mut temp)?;
        let src_conn =
            Connection::open_with_flags(temp.path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(|e| YomiriError::StorageError(format!("Gagal membuka snapshot DB: {e}")))?;
        let integrity: String = src_conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .map_err(|e| {
                YomiriError::StorageError(format!("Pemeriksaan integritas DB gagal: {e}"))
            })?;
        if !integrity.eq_ignore_ascii_case("ok") {
            return Err(YomiriError::ParseError(format!(
                "Database cadangan gagal pemeriksaan integritas: {integrity}"
            )));
        }

        src_conn
            .prepare("SELECT id, title FROM books LIMIT 0")
            .map_err(|_| {
                YomiriError::ParseError("Skema database cadangan tidak dikenali".to_owned())
            })?;
        crate::migrations::run_migrations(&src_conn)?;
        Ok((temp, src_conn))
    }

    /// Keep credentials paired with this device's own settings. A portable database
    /// must never redirect an existing credential or disable the current app lock.
    fn prepare_device_data(&self, source: &Connection) -> rusqlite::Result<()> {
        let current = self
            .lock_conn()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let tx = source.unchecked_transaction()?;
        for key in [
            "local_device_id",
            "sync_config",
            "integrations_config",
            "opds_catalogs",
            "koreader_config",
            "app_lock_config",
        ] {
            use rusqlite::OptionalExtension;
            let row = current
                .query_row(
                    "SELECT value_json,updated_at FROM kv_settings WHERE key=?1",
                    [key],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            tx.execute("DELETE FROM kv_settings WHERE key=?1", [key])?;
            if let Some((json, updated)) = row {
                tx.execute(
                    "INSERT INTO kv_settings(key,value_json,updated_at) VALUES (?1,?2,?3)",
                    (key, json, updated),
                )?;
            }
        }
        tx.execute("DELETE FROM sync_state", [])?;
        // Rebase both Windows and Android paths using safe vault filenames only.
        let mut books =
            tx.prepare("SELECT id,local_path FROM books WHERE local_path IS NOT NULL")?;
        for row in books.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (id, old) = row?;
            let name = old.rsplit(['/', '\\']).next().unwrap_or_default();
            let relative = validate_safe_filename(name).is_ok()
                && name.rsplit_once('.').is_some_and(|(stem, _)| stem == id);
            let new_path = relative.then(|| {
                self.vault()
                    .books_dir()
                    .join(name)
                    .to_string_lossy()
                    .into_owned()
            });
            tx.execute("UPDATE books SET local_path=?1 WHERE id=?2", (new_path, id))?;
        }
        drop(books);
        tx.commit()
    }

    fn replace_live_db(&self, src_conn: &Connection) -> YomiriResult<()> {
        let mut dst_conn = self.lock_conn()?;
        {
            let backup = Backup::new(src_conn, &mut dst_conn).map_err(|e| {
                YomiriError::StorageError(format!("Gagal inisialisasi restore DB: {e}"))
            })?;
            backup
                .run_to_completion(100, Duration::from_millis(5), None)
                .map_err(|e| YomiriError::StorageError(format!("Restore DB gagal: {e}")))?;
        }
        Ok(())
    }

    fn prune_old_snapshots(&self, limit: usize) -> YomiriResult<()> {
        let snaps = self.list_snapshots()?;
        for old in snaps.into_iter().skip(limit) {
            let _ = self.delete_snapshot(&old.file_name);
        }
        Ok(())
    }
}

fn start_member(zip: &mut ZipWriter<File>, name: &str, file: &File) -> YomiriResult<()> {
    let options = SimpleFileOptions::default()
        .large_file(file.metadata()?.len() >= u32::MAX as u64)
        .compression_method(CompressionMethod::Deflated);
    zip.start_file(name, options)
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
    Ok(())
}

fn write_dir_recursive_to_zip(
    vault: &crate::LocalVault,
    dir_path: &Path,
    prefix: &str,
    zip: &mut ZipWriter<File>,
    books: &mut Inventory,
) -> YomiriResult<()> {
    if prefix.matches('/').count() >= 16 || dir_path.symlink_metadata()?.is_symlink() {
        return Err(YomiriError::ValidationError(
            "Folder cadangan tidak aman.".into(),
        ));
    }
    for entry in fs::read_dir(vault.validate_child_path(dir_path)?)? {
        let entry = entry?;
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if validate_safe_filename(fname).is_err() {
            continue;
        }
        let zip_name = format!("{prefix}/{fname}");
        let kind = entry.file_type()?;
        if kind.is_dir() && prefix.starts_with("dicts") {
            write_dir_recursive_to_zip(vault, &path, &zip_name, zip, books)?;
        } else if kind.is_file() {
            let file = File::open(vault.validate_child_path(&path)?)?;
            start_member(zip, &zip_name, &file)?;
            books.copy(&zip_name, file, &mut *zip)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;
    use yomiri_models::{Book, BookFormat};

    use super::*;

    #[test]
    fn full_disk_does_not_replace_saved_settings() {
        let root = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(root.path()).unwrap();
        let mut prefs = storage.get_settings().unwrap();
        prefs.custom_app_css = "original".into();
        storage.save_settings(&prefs).unwrap();
        {
            let conn = storage.lock_conn().unwrap();
            let pages: i64 = conn
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .unwrap();
            conn.pragma_update(None, "max_page_count", pages).unwrap();
        }
        prefs.custom_app_css = "x".repeat(2 * 1024 * 1024);
        assert!(storage.save_settings(&prefs).is_err());
        drop(storage);
        let reopened = StorageEngine::open_in_vault(root.path()).unwrap();
        assert_eq!(reopened.get_settings().unwrap().custom_app_css, "original");
    }

    #[test]
    fn interrupted_transaction_reopens_at_last_commit() {
        const KEY: &str = "YOMIRI_QA_CRASH_CHILD_DIR";
        if let Some(path) = std::env::var_os(KEY) {
            let root = std::path::PathBuf::from(path);
            assert!(
                root.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("yomiri-wal-test-")
            );
            assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
            let storage = StorageEngine::open_in_vault(root).unwrap();
            let book = Book::new("Committed", "Author", "testhash", BookFormat::Epub);
            storage.upsert_book(&book).unwrap();
            let conn = storage.lock_conn().unwrap();
            conn.execute_batch("BEGIN IMMEDIATE; UPDATE books SET title='Uncommitted';")
                .unwrap();
            std::process::exit(37);
        }
        let root = tempfile::Builder::new()
            .prefix("yomiri-wal-test-")
            .tempdir()
            .unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("interrupted_transaction_reopens_at_last_commit")
            .env(KEY, root.path())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(37));
        let reopened = StorageEngine::open_in_vault(root.path()).unwrap();
        let books = reopened.list_books(false).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].title, "Committed");
    }

    #[test]
    fn failed_restore_rolls_back_replacements_and_new_books() {
        let root = tempdir().unwrap();
        let store = StorageEngine::open_in_vault(root.path()).unwrap();
        let books = store.vault().books_dir();
        let a = books.join("a.txt");
        fs::write(&a, b"old").unwrap();
        let staging = tempfile::tempdir_in(store.vault().cache_dir()).unwrap();
        let mut files = Vec::new();
        for name in ["a.txt", "b.txt"] {
            let path = staging.path().join(name);
            fs::write(&path, b"replacement").unwrap();
            files.push((path, format!("books/{name}")));
        }
        let source = Connection::open_in_memory().unwrap();
        crate::migrations::run_migrations(&source).unwrap();
        store
            .lock_conn()
            .unwrap()
            .execute_batch("BEGIN IMMEDIATE")
            .unwrap();
        assert!(store.install_files(staging, files, &source).is_err());
        assert_eq!(fs::read(a).unwrap(), b"old");
        assert!(!books.join("b.txt").exists());
        assert!(!root.path().join(".restore-active").exists());
    }

    #[test]
    fn restart_at_restore_boundaries() {
        if let Ok(root) = std::env::var("YOMIRI_TEST_RESTORE_DIR") {
            let store = StorageEngine::open_in_vault(Path::new(&root).join("vault")).unwrap();
            store
                .restore_full_vault_backup(&Path::new(&root).join("backup.zip"))
                .unwrap();
            panic!("missing checkpoint");
        }
        for step in [
            "published",
            "old",
            "changed",
            "added",
            "before-db",
            "committed",
        ] {
            let root = tempdir().unwrap();
            let vault = root.path().join("vault");
            let store = StorageEngine::open_in_vault(&vault).unwrap();
            let original = store.vault().books_dir().join("original.txt");
            let added = store.vault().books_dir().join("added.txt");
            fs::write(&original, b"new").unwrap();
            fs::write(&added, b"added").unwrap();
            let mut prefs = store.get_settings().unwrap();
            prefs.daily_goal_minutes = 55;
            store.save_settings(&prefs).unwrap();
            store
                .export_full_vault_backup(&root.path().join("backup.zip"))
                .unwrap();
            prefs.daily_goal_minutes = 10;
            store.save_settings(&prefs).unwrap();
            fs::write(&original, b"old").unwrap();
            fs::remove_file(&added).unwrap();
            drop(store);
            let interrupt = |point: &str| {
                let status = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "snapshot::tests::restart_at_restore_boundaries"])
                    .env("YOMIRI_TEST_RESTORE_DIR", root.path())
                    .env("YOMIRI_TEST_RESTORE_STOP", point)
                    .status()
                    .unwrap();
                assert_eq!(status.code(), Some(86), "{point}");
            };
            interrupt(step);
            if step == "before-db" {
                interrupt("undo");
            }
            for _ in 0..2 {
                let store = StorageEngine::open_in_vault(&vault).unwrap();
                let committed = step == "committed";
                assert_eq!(
                    store.get_settings().unwrap().daily_goal_minutes,
                    if committed { 55 } else { 10 }
                );
                assert_eq!(
                    fs::read(&original).unwrap(),
                    if committed { b"new" } else { b"old" }
                );
                assert_eq!(added.exists(), committed);
                assert!(!vault.join(".restore-active").exists());
            }
        }
    }

    #[test]
    fn failed_export_preserves_the_previous_archive() {
        let root = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(root.path()).unwrap();
        let dest = root.path().join("backup.zip");
        fs::write(&dest, b"previous").unwrap();
        fs::remove_dir(storage.vault().dicts_dir()).unwrap();
        assert!(storage.export_full_vault_backup(&dest).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"previous");
        assert_eq!(
            fs::read_dir(storage.vault().cache_dir()).unwrap().count(),
            0
        );
    }

    #[test]
    fn rejects_inconsistent_zip_headers_before_import() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("inconsistent.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file("books/first.epub", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"contents").unwrap();
        zip.finish().unwrap();
        let mut bytes = fs::read(&path).unwrap();
        let name = b"books/first.epub";
        let pos = bytes.windows(name.len()).position(|s| s == name).unwrap();
        bytes[pos..pos + name.len()].copy_from_slice(b"books/other.epub");
        fs::write(&path, bytes).unwrap();
        let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
        assert!(crate::vault::validate_archive_entries(&mut archive).is_err());
    }

    #[test]
    fn invalid_backup_never_overwrites_existing_books() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = storage.vault().books_dir().join("keep.epub");
        fs::write(&book, b"original").unwrap();
        let path = dir.path().join("invalid.zip");
        for database in [b"not a database".as_slice(), b"SQLite format 3\0broken"] {
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            zip.start_file("books/keep.epub", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"replacement").unwrap();
            zip.start_file("yomiri.db", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(database).unwrap();
            zip.finish().unwrap();
            assert!(storage.restore_full_vault_backup(&path).is_err());
            assert_eq!(fs::read(&book).unwrap(), b"original");
            assert!(storage.list_snapshots().unwrap().is_empty());
        }
    }

    #[test]
    fn adaptive_pdf_keeps_progress_and_display_rules_after_recovery() {
        use yomiri_models::{BookStyleOverride, ReadingProgress, TextRule};

        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let mut book = Book::new("Mixed PDF", "Yomiri", "mixed-pdf", BookFormat::Pdf);
        let source = dir.path().join("layout.pdf");
        let original = b"%PDF-1.7\nfixture for storage\n%%EOF";
        fs::write(&source, original).unwrap();
        let path = storage
            .vault()
            .import_book_file(&book.id, "pdf", &source)
            .unwrap();
        book.local_path = Some(path.to_string_lossy().into_owned());
        storage.upsert_book(&book).unwrap();
        let now = chrono::Utc::now();
        storage
            .save_reading_progress(&ReadingProgress {
                book_id: book.id.clone(),
                cycle: None,
                user_id: None,
                chapter_index: 48,
                chapter_href: None,
                chapter_title: None,
                page: 2,
                percentage: 49.0,
                device_id: None,
                cfi: Some("epubcfi(/6/98![/root/p[2]@p2])".into()),
                xpath: Some("/root/p[2]".into()),
                snippet_text: Some("ocean".into()),
                updated_at: now,
                deleted_at: None,
            })
            .unwrap();
        storage
            .save_book_style_override(&BookStyleOverride {
                book_id: book.id.clone(),
                enabled: false,
                custom_css: String::new(),
                style_patch: serde_json::json!({"pdf_adaptive":true, "font_size_px":22}),
                updated_at: now,
                deleted_at: None,
            })
            .unwrap();
        let rule = storage
            .upsert_text_rule(&TextRule {
                id: String::new(),
                book_id: Some(book.id.clone()),
                name: "ocean".into(),
                pattern: "ocean".into(),
                replacement: "sea".into(),
                action: "replace".into(),
                is_regex: false,
                case_sensitive: true,
                highlight_color: None,
                enabled: true,
                sort_order: 0,
                created_at: now,
                updated_at: now,
                deleted_at: None,
            })
            .unwrap();
        let verify = |vault: &StorageEngine| {
            let position = vault.get_reading_progress(&book.id).unwrap().unwrap();
            assert_eq!((position.chapter_index, position.page), (48, 2));
            assert_eq!(position.snippet_text.as_deref(), Some("ocean"));
            assert_eq!(position.xpath.as_deref(), Some("/root/p[2]"));
            let style = vault.get_book_style_override(&book.id).unwrap().unwrap();
            assert_eq!(style.style_patch["pdf_adaptive"], true);
            assert_eq!(style.style_patch["font_size_px"], 22);
            let saved = vault.list_text_rules(Some(&book.id)).unwrap();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].replacement, "sea");
            assert!(
                vault
                    .list_text_rules(Some("different-book"))
                    .unwrap()
                    .is_empty()
            );
            let file = vault
                .get_book(&book.id)
                .unwrap()
                .unwrap()
                .local_path
                .unwrap();
            let safe = vault.vault().validate_child_path(Path::new(&file)).unwrap();
            assert_eq!(fs::read(safe).unwrap(), original);
        };
        let snapshot = storage.create_snapshot(1).unwrap();
        storage.delete_text_rule(&rule.id).unwrap();
        storage.delete_book_style_override(&book.id).unwrap();
        storage.restore_snapshot(&snapshot.file_name).unwrap();
        verify(&storage);
        let archive = dir.path().join("PDF-backup.zip");
        storage.export_full_vault_backup(&archive).unwrap();
        let target = tempdir().unwrap();
        let restored = StorageEngine::open_in_vault(target.path()).unwrap();
        restored.restore_full_vault_backup(&archive).unwrap();
        verify(&restored);
    }

    #[test]
    fn creates_rotates_and_restores_wal_safe_snapshots_and_full_backup_with_fonts() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();

        let mut book1 = Book::new("Original Book", "Author A", "md5-1", BookFormat::Epub);
        let orig = dir.path().join("test.epub");
        fs::write(&orig, b"local book").unwrap();
        book1.local_path = Some(
            storage
                .vault()
                .import_book_file(&book1.id, "epub", &orig)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        storage.upsert_book(&book1).unwrap();

        storage.mark_book_status(&book1.id, "finished").unwrap();
        storage
            .record_reading_activity(crate::reading_activity::sample_activity(&book1.id))
            .unwrap();
        storage
            .set_book_deadline(&book1.id, Some("2027-01-09"))
            .unwrap();
        storage
            .save_reading_goals(
                &yomiri_models::ReadingGoals {
                    weekly_days: 3,
                    ..Default::default()
                },
                25,
            )
            .unwrap();
        let snap = storage.create_snapshot(2).unwrap();
        storage.set_book_deadline(&book1.id, None).unwrap();
        storage.save_reading_goals(&Default::default(), 0).unwrap();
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
        let device = storage2.get_or_create_device_id().unwrap();
        storage2.restore_full_vault_backup(&backup_zip).unwrap();
        assert_eq!(storage2.get_or_create_device_id().unwrap(), device);
        let stats = storage2.get_reading_stats("2026-12-28", 7, None).unwrap();
        assert_eq!(stats.today_seconds, 30);
        // Completion uses the real local date. Fixture activity uses a fixed historical day.
        let completed = storage2
            .get_reading_stats(&chrono::Local::now().date_naive().to_string(), 7, None)
            .unwrap();
        assert_eq!(completed.books_finished, 1);
        assert_eq!(
            storage2
                .reading_goals("2026-12-28")
                .unwrap()
                .goals
                .weekly_days,
            3
        );
        assert_eq!(storage2.get_settings().unwrap().daily_goal_minutes, 25);
        assert_eq!(
            storage2
                .book_journey(&book1.id, "2026-12-28", 0)
                .unwrap()
                .due_day
                .as_deref(),
            Some("2027-01-09")
        );
        let restored = storage2
            .get_book(&book1.id)
            .unwrap()
            .unwrap()
            .local_path
            .unwrap();
        let local = storage2
            .vault()
            .validate_child_path(Path::new(&restored))
            .unwrap();
        assert_eq!(fs::read(local).unwrap(), b"local book");
        assert_eq!(storage2.list_books(false).unwrap().len(), 1);
        assert_eq!(storage2.list_custom_fonts().unwrap().len(), 1);
        assert!(storage2.vault().find_font_file("MyFont.woff2").is_some());
    }
}
