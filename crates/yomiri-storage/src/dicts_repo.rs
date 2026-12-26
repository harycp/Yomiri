//! Local dictionaries registry (`local_dictionaries` table, v5) and machine-local
//! non-secret configuration persistence (`opds_catalogs`, `koreader_config`,
//! `integrations_config`, `app_lock_config`) inside `kv_settings` (never cloud-synced).

use std::{fs, path::PathBuf};

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use yomiri_models::{
    AppLockConfig, IntegrationsConfig, KoreaderConfig, LocalDictionary, OpdsCatalog, YomiriError,
    YomiriResult,
};

use crate::{StorageEngine, parse_dt, vault::validate_safe_filename};

const KEY_OPDS_CATALOGS: &str = "opds_catalogs";
const KEY_KOREADER_CONFIG: &str = "koreader_config";
const KEY_INTEGRATIONS_CONFIG: &str = "integrations_config";
const KEY_APP_LOCK_CONFIG: &str = "app_lock_config";

impl StorageEngine {
    // ========================================================================
    // Local Dictionaries (`vault/dicts/<dir_name>/`)
    // ========================================================================

    pub fn upsert_local_dictionary(&self, dict: &LocalDictionary) -> YomiriResult<()> {
        validate_safe_filename(&dict.dir_name)?;
        validate_safe_filename(&dict.entry_file)?;
        let companions_json = serde_json::to_string(&dict.companion_files)?;
        let conn = self.lock_conn()?;
        conn.execute(
            r#"
            INSERT INTO local_dictionaries (
                id, name, format, dir_name, entry_file, companion_files_json,
                entry_count, enabled, priority, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                format = excluded.format,
                dir_name = excluded.dir_name,
                entry_file = excluded.entry_file,
                companion_files_json = excluded.companion_files_json,
                entry_count = excluded.entry_count,
                enabled = excluded.enabled,
                priority = excluded.priority,
                updated_at = excluded.updated_at
            "#,
            params![
                dict.id,
                dict.name,
                dict.format,
                dict.dir_name,
                dict.entry_file,
                companions_json,
                dict.entry_count,
                i32::from(dict.enabled),
                dict.priority,
                dict.created_at.to_rfc3339(),
                dict.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn list_local_dictionaries(&self) -> YomiriResult<Vec<LocalDictionary>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, format, dir_name, entry_file, companion_files_json, \
                 entry_count, enabled, priority, created_at, updated_at \
                 FROM local_dictionaries ORDER BY priority ASC, name ASC",
            )
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], map_dict_row)
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| YomiriError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_local_dictionary(&self, dict_id: &str) -> YomiriResult<Option<LocalDictionary>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT id, name, format, dir_name, entry_file, companion_files_json, \
             entry_count, enabled, priority, created_at, updated_at \
             FROM local_dictionaries WHERE id = ?1",
            params![dict_id],
            map_dict_row,
        )
        .optional()
        .map_err(|e| YomiriError::StorageError(e.to_string()))
    }

    pub fn set_local_dictionary_enabled(&self, dict_id: &str, enabled: bool) -> YomiriResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE local_dictionaries SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![i32::from(enabled), now, dict_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn delete_local_dictionary(&self, dict_id: &str) -> YomiriResult<()> {
        let existing = self.get_local_dictionary(dict_id)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM local_dictionaries WHERE id = ?1",
            params![dict_id],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        drop(conn);

        if let Some(dict) = existing
            && validate_safe_filename(&dict.dir_name).is_ok()
        {
            let target = self.vault().dicts_dir().join(&dict.dir_name);
            if let Ok(safe) = self.vault().validate_child_path(&target)
                && safe.is_dir()
            {
                let _ = fs::remove_dir_all(safe);
            }
        }
        Ok(())
    }

    /// Resolves the validated directory path for a stored dictionary inside `vault/dicts/`.
    pub fn resolve_dictionary_dir(&self, dict: &LocalDictionary) -> YomiriResult<PathBuf> {
        validate_safe_filename(&dict.dir_name)?;
        let path = self.vault().dicts_dir().join(&dict.dir_name);
        self.vault().validate_child_path(&path)
    }

    // ========================================================================
    // Machine-Local Non-Secret Configs in `kv_settings`
    // ========================================================================

    pub fn list_opds_catalogs(&self) -> YomiriResult<Vec<OpdsCatalog>> {
        self.get_kv_json::<Vec<OpdsCatalog>>(KEY_OPDS_CATALOGS)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_opds_catalogs(&self, catalogs: &[OpdsCatalog]) -> YomiriResult<()> {
        self.set_kv_json(KEY_OPDS_CATALOGS, &catalogs)
    }

    pub fn get_koreader_config(&self) -> YomiriResult<KoreaderConfig> {
        self.get_kv_json::<KoreaderConfig>(KEY_KOREADER_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_koreader_config(&self, config: &KoreaderConfig) -> YomiriResult<()> {
        self.set_kv_json(KEY_KOREADER_CONFIG, config)
    }

    pub fn get_integrations_config(&self) -> YomiriResult<IntegrationsConfig> {
        self.get_kv_json::<IntegrationsConfig>(KEY_INTEGRATIONS_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_integrations_config(&self, config: &IntegrationsConfig) -> YomiriResult<()> {
        self.set_kv_json(KEY_INTEGRATIONS_CONFIG, config)
    }

    pub fn get_app_lock_config(&self) -> YomiriResult<AppLockConfig> {
        self.get_kv_json::<AppLockConfig>(KEY_APP_LOCK_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_app_lock_config(&self, config: &AppLockConfig) -> YomiriResult<()> {
        self.set_kv_json(KEY_APP_LOCK_CONFIG, config)
    }

    pub fn record_download(&self, book_id: &str, source: &str) -> YomiriResult<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(history_error)?;
        tx.execute(
            "INSERT OR REPLACE INTO kv_settings(key,value_json,updated_at) VALUES (?1,?2,?3)",
            params![
                format!("download:{book_id}"),
                serde_json::to_string(source)?,
                Utc::now().to_rfc3339()
            ],
        )
        .map_err(history_error)?;
        tx.execute("DELETE FROM kv_settings WHERE key IN (SELECT key FROM kv_settings WHERE key GLOB 'download:*' ORDER BY updated_at DESC LIMIT -1 OFFSET 50)",[]).map_err(history_error)?;
        tx.commit().map_err(history_error)?;
        Ok(())
    }

    pub fn download_history(&self) -> YomiriResult<Vec<yomiri_models::CatalogDownload>> {
        let conn = self.lock_conn()?;
        let mut statement=conn.prepare("SELECT b.id,b.title,k.value_json,k.updated_at FROM kv_settings k JOIN books b ON b.id=substr(k.key,10) WHERE k.key GLOB 'download:*' AND b.deleted_at IS NULL ORDER BY k.updated_at DESC LIMIT 50").map_err(history_error)?;
        let rows = statement
            .query_map([], |row| {
                Ok(yomiri_models::CatalogDownload {
                    book_id: row.get(0)?,
                    title: row.get(1)?,
                    source: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default(),
                    downloaded_at: row.get(3)?,
                })
            })
            .map_err(history_error)?;
        rows.collect::<Result<_, _>>().map_err(history_error)
    }

    pub fn clear_download_history(&self) -> YomiriResult<()> {
        self.lock_conn()?
            .execute("DELETE FROM kv_settings WHERE key GLOB 'download:*'", [])
            .map_err(history_error)?;
        Ok(())
    }

    fn get_kv_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> YomiriResult<Option<T>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        match raw {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    fn set_kv_json<T: serde::Serialize>(&self, key: &str, value: &T) -> YomiriResult<()> {
        let json = serde_json::to_string(value)?;
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            r#"
            INSERT INTO kv_settings (key, value_json, updated_at)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at
            "#,
            params![key, json, now],
        )
        .map_err(|e| YomiriError::StorageError(e.to_string()))?;
        Ok(())
    }
}

fn history_error(e: rusqlite::Error) -> YomiriError {
    YomiriError::StorageError(e.to_string())
}

fn map_dict_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LocalDictionary> {
    let companions_json: String = row.get(5)?;
    let companion_files: Vec<String> = serde_json::from_str(&companions_json).unwrap_or_default();
    Ok(LocalDictionary {
        id: row.get(0)?,
        name: row.get(1)?,
        format: row.get(2)?,
        dir_name: row.get(3)?,
        entry_file: row.get(4)?,
        companion_files,
        entry_count: row.get(6)?,
        enabled: row.get::<_, i32>(7)? != 0,
        priority: row.get(8)?,
        created_at: parse_dt(row.get::<_, String>(9)?),
        updated_at: parse_dt(row.get::<_, String>(10)?),
    })
}

#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn catalog_history_deduplicates_and_clears_without_removing_books() {
        let root = tempfile::tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(root.path()).unwrap();
        let book = yomiri_models::Book::new(
            "Cerita",
            "Penulis",
            "example",
            yomiri_models::BookFormat::Epub,
        );
        storage.upsert_book(&book).unwrap();
        for source in ["A", "B"] {
            storage.record_download(&book.id, source).unwrap();
        }
        let recent = storage.download_history().unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].source, "B");
        storage.clear_download_history().unwrap();
        assert!(storage.download_history().unwrap().is_empty());
        assert!(storage.get_book(&book.id).unwrap().is_some());
    }
}
