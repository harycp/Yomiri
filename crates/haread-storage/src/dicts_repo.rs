//! Local dictionaries registry (`local_dictionaries` table, v5) and machine-local
//! non-secret configuration persistence (`opds_catalogs`, `koreader_config`,
//! `integrations_config`, `app_lock_config`) inside `kv_settings` (never cloud-synced).

use std::{fs, path::PathBuf};

use chrono::Utc;
use haread_models::{
    AppLockConfig, HareadError, HareadResult, IntegrationsConfig, KoreaderConfig, LocalDictionary,
    OpdsCatalog,
};
use rusqlite::{OptionalExtension, params};

use crate::{StorageEngine, parse_dt, vault::validate_safe_filename};

const KEY_OPDS_CATALOGS: &str = "opds_catalogs";
const KEY_KOREADER_CONFIG: &str = "koreader_config";
const KEY_INTEGRATIONS_CONFIG: &str = "integrations_config";
const KEY_APP_LOCK_CONFIG: &str = "app_lock_config";

impl StorageEngine {
    // ========================================================================
    // Local Dictionaries (`vault/dicts/<dir_name>/`)
    // ========================================================================

    pub fn upsert_local_dictionary(&self, dict: &LocalDictionary) -> HareadResult<()> {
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
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn list_local_dictionaries(&self) -> HareadResult<Vec<LocalDictionary>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, format, dir_name, entry_file, companion_files_json, \
                 entry_count, enabled, priority, created_at, updated_at \
                 FROM local_dictionaries ORDER BY priority ASC, name ASC",
            )
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        let rows = stmt
            .query_map([], map_dict_row)
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| HareadError::StorageError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_local_dictionary(&self, dict_id: &str) -> HareadResult<Option<LocalDictionary>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT id, name, format, dir_name, entry_file, companion_files_json, \
             entry_count, enabled, priority, created_at, updated_at \
             FROM local_dictionaries WHERE id = ?1",
            params![dict_id],
            map_dict_row,
        )
        .optional()
        .map_err(|e| HareadError::StorageError(e.to_string()))
    }

    pub fn set_local_dictionary_enabled(&self, dict_id: &str, enabled: bool) -> HareadResult<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE local_dictionaries SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![i32::from(enabled), now, dict_id],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(())
    }

    pub fn delete_local_dictionary(&self, dict_id: &str) -> HareadResult<()> {
        let existing = self.get_local_dictionary(dict_id)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM local_dictionaries WHERE id = ?1",
            params![dict_id],
        )
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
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
    pub fn resolve_dictionary_dir(&self, dict: &LocalDictionary) -> HareadResult<PathBuf> {
        validate_safe_filename(&dict.dir_name)?;
        let path = self.vault().dicts_dir().join(&dict.dir_name);
        self.vault().validate_child_path(&path)
    }

    // ========================================================================
    // Machine-Local Non-Secret Configs in `kv_settings`
    // ========================================================================

    pub fn list_opds_catalogs(&self) -> HareadResult<Vec<OpdsCatalog>> {
        self.get_kv_json::<Vec<OpdsCatalog>>(KEY_OPDS_CATALOGS)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_opds_catalogs(&self, catalogs: &[OpdsCatalog]) -> HareadResult<()> {
        self.set_kv_json(KEY_OPDS_CATALOGS, &catalogs)
    }

    pub fn get_koreader_config(&self) -> HareadResult<KoreaderConfig> {
        self.get_kv_json::<KoreaderConfig>(KEY_KOREADER_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_koreader_config(&self, config: &KoreaderConfig) -> HareadResult<()> {
        self.set_kv_json(KEY_KOREADER_CONFIG, config)
    }

    pub fn get_integrations_config(&self) -> HareadResult<IntegrationsConfig> {
        self.get_kv_json::<IntegrationsConfig>(KEY_INTEGRATIONS_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_integrations_config(&self, config: &IntegrationsConfig) -> HareadResult<()> {
        self.set_kv_json(KEY_INTEGRATIONS_CONFIG, config)
    }

    pub fn get_app_lock_config(&self) -> HareadResult<AppLockConfig> {
        self.get_kv_json::<AppLockConfig>(KEY_APP_LOCK_CONFIG)
            .map(|opt| opt.unwrap_or_default())
    }

    pub fn save_app_lock_config(&self, config: &AppLockConfig) -> HareadResult<()> {
        self.set_kv_json(KEY_APP_LOCK_CONFIG, config)
    }

    fn get_kv_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> HareadResult<Option<T>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| HareadError::StorageError(e.to_string()))?;
        match raw {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    fn set_kv_json<T: serde::Serialize>(&self, key: &str, value: &T) -> HareadResult<()> {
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
        .map_err(|e| HareadError::StorageError(e.to_string()))?;
        Ok(())
    }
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
