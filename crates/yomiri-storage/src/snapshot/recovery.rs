//! A directory rename publishes the undo log before any live file moves.
//! The SQLite backup commits the matching ID together with the new database.
use super::*;
use crate::reading_activity::db;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const ACTIVE: &str = ".restore-active";
const MARKER: &str = "local_restore_commit";

#[derive(Serialize, Deserialize)]
struct Journal {
    id: Uuid,
    files: Vec<(String, bool)>,
}

fn checkpoint(_step: &str) {
    #[cfg(test)]
    if std::env::var("YOMIRI_TEST_RESTORE_STOP").as_deref() == Ok(_step) {
        std::process::exit(86);
    }
}

impl StorageEngine {
    pub(crate) fn recovery_guard(&self) -> YomiriResult<File> {
        let root = self.vault().validate_child_path(self.vault().root())?;
        let path = root.join(".restore-lock");
        if path.try_exists()? {
            self.vault().validate_child_path(&path)?;
        }
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        lock.try_lock()
            .map_err(|_| YomiriError::StorageError("Pemulihan sedang berjalan.".into()))?;
        self.recover_files()?;
        Ok(lock)
    }

    fn recover_files(&self) -> YomiriResult<()> {
        let root = self.vault().validate_child_path(self.vault().root())?;
        let dir = root.join(ACTIVE);
        if !dir.try_exists()? {
            return Ok(());
        }
        if !dir.symlink_metadata()?.is_dir() || self.vault().validate_child_path(&dir)? != dir {
            return Err(YomiriError::Unauthorized(
                "Folder pemulihan tidak aman.".into(),
            ));
        }
        let log = self
            .vault()
            .validate_child_path(&dir.join("journal.json"))?;
        let journal: Journal = serde_json::from_reader(File::open(log)?)?;
        let marker: Option<String> = self
            .lock_conn()?
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key=?1",
                [MARKER],
                |row| row.get(0),
            )
            .optional()
            .map_err(db)?;
        if marker != Some(serde_json::to_string(&journal.id)?) {
            for (i, (name, existed)) in journal.files.iter().enumerate().rev() {
                let target = self.restore_target(name)?;
                let old = dir.join(format!("old-{i}"));
                if *existed {
                    if old.try_exists()? {
                        if !old.symlink_metadata()?.is_file() {
                            return Err(YomiriError::Unauthorized("Salinan tidak aman.".into()));
                        }
                        self.vault().validate_child_path(&old)?;
                        fs::rename(old, target)?;
                    } else if !target.try_exists()? {
                        return Err(YomiriError::StorageError(
                            "Salinan buku tidak tersedia.".into(),
                        ));
                    }
                } else if !dir.join(format!("new-{i}")).try_exists()? && target.try_exists()? {
                    fs::remove_file(target)?;
                }
                checkpoint("undo");
            }
        }
        // Retire atomically. Interrupted cleanup must never repeat an undo.
        let retired = tempfile::tempdir_in(root)?;
        fs::rename(dir, retired.path().join("done"))?;
        Ok(())
    }

    pub(super) fn install_files(
        &self,
        staging: tempfile::TempDir,
        prepared: Vec<(std::path::PathBuf, String)>,
        source: &Connection,
    ) -> YomiriResult<()> {
        let root = self.vault().validate_child_path(self.vault().root())?;
        let dir = root.join(ACTIVE);
        let mut journal = Journal {
            id: Uuid::new_v4(),
            files: Vec::new(),
        };
        for (path, name) in prepared {
            let target = self.restore_target(&name)?;
            let i = journal.files.len();
            fs::rename(path, staging.path().join(format!("new-{i}")))?;
            journal.files.push((name, target.try_exists()?));
        }
        source
            .execute(
                "INSERT OR REPLACE INTO kv_settings(key,value_json,updated_at) VALUES (?1,?2,?3)",
                (
                    MARKER,
                    serde_json::to_string(&journal.id)?,
                    Utc::now().to_rfc3339(),
                ),
            )
            .map_err(db)?;
        let mut log = File::create_new(staging.path().join("journal.json"))?;
        serde_json::to_writer(&mut log, &journal)?;
        log.sync_all()?;
        drop(log);
        fs::rename(staging.path(), &dir)?;
        checkpoint("published");
        let result = (|| {
            for (i, (name, existed)) in journal.files.iter().enumerate() {
                let target = self.restore_target(name)?;
                if *existed {
                    fs::rename(&target, dir.join(format!("old-{i}")))?;
                    checkpoint("old");
                }
                fs::rename(dir.join(format!("new-{i}")), target)?;
                checkpoint(if *existed { "changed" } else { "added" });
            }
            checkpoint("before-db");
            self.replace_live_db(source)?;
            checkpoint("committed");
            Ok(())
        })();
        // A committed restore must reload the UI even if cleanup has to
        // wait for the next open (e.g. a file temporarily held by Windows).
        let cleanup = self.recover_files();
        if result.is_err() {
            cleanup?;
        }
        result
    }
}
