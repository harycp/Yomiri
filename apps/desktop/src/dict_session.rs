//! Bounded LRU pool for open local offline dictionaries (`.mdx` / StarDict)
//! and validated vault import helpers (`vault/dicts/<dict_id>/`).

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use chrono::Utc;
use uuid::Uuid;
use yomiri_formats::LocalDictionaryHandle;
use yomiri_models::{DictionaryLookupResult, LocalDictionary, YomiriError, YomiriResult};
use yomiri_storage::StorageEngine;

const DICT_POOL_CAPACITY: usize = 6;

pub struct DictSessionPool {
    cache: Mutex<VecDeque<(String, Arc<LocalDictionaryHandle>)>>,
}

impl Default for DictSessionPool {
    fn default() -> Self {
        Self::new()
    }
}

impl DictSessionPool {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(VecDeque::with_capacity(DICT_POOL_CAPACITY)),
        }
    }

    pub fn clear(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    pub fn get_or_open(
        &self,
        storage: &StorageEngine,
        dict_id: &str,
    ) -> YomiriResult<Arc<LocalDictionaryHandle>> {
        {
            let mut guard = self
                .cache
                .lock()
                .map_err(|_| YomiriError::StorageError("Dict pool mutex poisoned".to_string()))?;
            if let Some(pos) = guard.iter().position(|(id, _)| id == dict_id)
                && let Some(item) = guard.remove(pos)
            {
                let arc = Arc::clone(&item.1);
                guard.push_back(item);
                return Ok(arc);
            }
        }

        let meta = storage
            .get_local_dictionary(dict_id)?
            .ok_or_else(|| YomiriError::NotFound("Kamus lokal tidak ditemukan".to_string()))?;
        let dir = storage.resolve_dictionary_dir(&meta)?;
        let handle = Arc::new(LocalDictionaryHandle::open(
            &dir,
            &meta.entry_file,
            &meta.format,
        )?);

        let mut guard = self
            .cache
            .lock()
            .map_err(|_| YomiriError::StorageError("Dict pool mutex poisoned".to_string()))?;
        if guard.len() >= DICT_POOL_CAPACITY {
            guard.pop_front();
        }
        guard.push_back((dict_id.to_string(), Arc::clone(&handle)));
        Ok(handle)
    }

    pub fn evict(&self, dict_id: &str) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.retain(|(id, _)| id != dict_id);
        }
    }
}

/// Imports a user-selected `.mdx` or StarDict `.ifo` file (automatically discovering companion
/// `.mdd`, `.css`, `.idx`/`.idx.gz`, `.dict`/`.dict.dz`, `.syn` files in the same directory)
/// into `vault/dicts/<uuid>/`, validates it by opening, and registers it in SQLite.
pub fn import_local_dictionary(
    storage: &StorageEngine,
    selected_path: &Path,
) -> YomiriResult<LocalDictionary> {
    if !selected_path.is_file() {
        return Err(YomiriError::NotFound(
            "Berkas kamus tidak ditemukan.".to_string(),
        ));
    }
    let ext = selected_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let format = match ext.as_str() {
        "mdx" => "mdx",
        "ifo" => "stardict",
        _ => {
            return Err(YomiriError::UnsupportedFormat(
                "Pilih berkas kamus .mdx atau .ifo (StarDict).".to_string(),
            ));
        }
    };

    let src_dir = selected_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = selected_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("kamus")
        .to_string();
    let entry_file = selected_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| YomiriError::ValidationError("Nama berkas kamus tidak valid.".to_string()))?
        .to_string();

    let mut files_to_copy: Vec<PathBuf> = vec![selected_path.to_path_buf()];
    let mut companion_names: Vec<String> = Vec::new();

    if let Ok(entries) = fs::read_dir(src_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_file() || p == selected_path {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            let stem_lower = stem.to_ascii_lowercase();
            let is_companion = if format == "mdx" {
                (lower.ends_with(".mdd") || lower.ends_with(".css"))
                    && lower.starts_with(&stem_lower)
            } else {
                lower == format!("{stem_lower}.idx")
                    || lower == format!("{stem_lower}.idx.gz")
                    || lower == format!("{stem_lower}.dict")
                    || lower == format!("{stem_lower}.dict.dz")
                    || lower == format!("{stem_lower}.syn")
                    || (lower.ends_with(".css") && lower.starts_with(&stem_lower))
            };
            if is_companion {
                companion_names.push(fname.to_string());
                files_to_copy.push(p);
            }
        }
    }

    let dict_id = Uuid::new_v4().to_string();
    let target_dir = storage.vault().dicts_dir().join(&dict_id);
    fs::create_dir_all(&target_dir)?;

    for src in &files_to_copy {
        if let Some(fname) = src.file_name().and_then(|s| s.to_str()) {
            let dst = target_dir.join(fname);
            if let Err(err) = fs::copy(src, &dst) {
                let _ = fs::remove_dir_all(&target_dir);
                return Err(YomiriError::IoError(format!(
                    "Gagal menyalin berkas kamus: {err}"
                )));
            }
        }
    }

    // Validate by opening with our pure-Rust parser before persisting to SQLite
    let opened = match LocalDictionaryHandle::open(&target_dir, &entry_file, format) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_dir_all(&target_dir);
            return Err(err);
        }
    };

    let existing_count = storage.list_local_dictionaries()?.len() as i32;
    let now = Utc::now();
    let record = LocalDictionary {
        id: dict_id.clone(),
        name: opened.title().to_string(),
        format: format.to_string(),
        dir_name: dict_id,
        entry_file,
        companion_files: companion_names,
        entry_count: i64::try_from(opened.entry_count()).unwrap_or(0),
        enabled: true,
        priority: existing_count,
        created_at: now,
        updated_at: now,
    };

    storage.upsert_local_dictionary(&record)?;
    Ok(record)
}

/// Queries all enabled local dictionaries in priority order and aggregates sanitized entries & suggestions.
pub fn lookup_across_dictionaries(
    storage: &StorageEngine,
    pool: &DictSessionPool,
    query: &str,
    protocol_origin: &str,
) -> YomiriResult<DictionaryLookupResult> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(DictionaryLookupResult {
            query: String::new(),
            entries: Vec::new(),
            suggestions: Vec::new(),
        });
    }

    if trimmed.len() > 4096 || trimmed.contains(char::is_control) {
        return Err(YomiriError::ValidationError("Istilah tidak valid".into()));
    }
    let dicts = storage.list_local_dictionaries()?;
    let mut attempted = false;
    let mut available = false;
    let mut entries = Vec::new();
    let mut suggestions = Vec::new();

    for dict in dicts.into_iter().filter(|d| d.enabled) {
        attempted = true;
        let Ok(handle) = pool.get_or_open(storage, &dict.id) else {
            continue;
        };
        if let Ok(hits) = handle.lookup_entries(&dict.id, &dict.name, trimmed, protocol_origin) {
            available = true;
            entries.extend(hits);
        } else {
            continue;
        }
        if entries.is_empty() && suggestions.len() < 8 {
            for sug in handle.suggest(trimmed, 8 - suggestions.len()) {
                if !suggestions.contains(&sug) {
                    suggestions.push(sug);
                }
            }
        }
    }

    if attempted && !available {
        return Err(YomiriError::StorageError("Kamus belum dapat dibuka".into()));
    }
    Ok(DictionaryLookupResult {
        query: trimmed.to_string(),
        entries,
        suggestions,
    })
}
