//! Local Folder / Mounted Cloud Drive object store driver with path-traversal guard & atomic writes.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use yomiri_models::{YomiriError, YomiriResult};
use tokio::{fs, io};
use uuid::Uuid;

use super::{RemoteObjectStore, sanitize_relative_key};

#[derive(Debug, Clone)]
pub struct LocalFolderStore {
    root: PathBuf,
}

impl LocalFolderStore {
    pub fn new(root: impl AsRef<Path>) -> YomiriResult<Self> {
        let root_path = root.as_ref().to_path_buf();
        if root_path.as_os_str().is_empty() {
            return Err(YomiriError::ValidationError(
                "Lokasi folder sinkronisasi wajib diisi".to_string(),
            ));
        }
        std::fs::create_dir_all(&root_path)?;
        let canonical = root_path
            .canonicalize()
            .map_err(|e| YomiriError::IoError(format!("Folder sinkronisasi tidak valid: {e}")))?;
        if !canonical.is_dir() {
            return Err(YomiriError::ValidationError(
                "Path target sinkronisasi bukan sebuah direktori".to_string(),
            ));
        }
        Ok(Self { root: canonical })
    }

    fn resolve_target(&self, key: &str) -> YomiriResult<PathBuf> {
        let segments = sanitize_relative_key(key)?;
        let mut target = self.root.clone();
        for seg in segments {
            target.push(seg);
        }
        if !target.starts_with(&self.root) {
            return Err(YomiriError::Unauthorized(
                "Akses di luar folder sinkronisasi ditolak".to_string(),
            ));
        }
        Ok(target)
    }
}

#[async_trait]
impl RemoteObjectStore for LocalFolderStore {
    async fn put_object(&self, key: &str, bytes: Vec<u8>, _content_type: &str) -> YomiriResult<()> {
        let target = self.resolve_target(key)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = target.with_extension(format!("tmp-{}", Uuid::new_v4()));
        fs::write(&tmp, &bytes).await?;
        if fs::try_exists(&target).await.unwrap_or(false) {
            let _ = fs::remove_file(&target).await;
        }
        fs::rename(&tmp, &target).await?;
        Ok(())
    }

    async fn get_object(&self, key: &str) -> YomiriResult<Vec<u8>> {
        let target = self.resolve_target(key)?;
        match fs::read(&target).await {
            Ok(bytes) => Ok(bytes),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Err(YomiriError::NotFound(
                format!("Objek tidak ditemukan di folder sinkronisasi: {key}"),
            )),
            Err(err) => Err(YomiriError::IoError(err.to_string())),
        }
    }

    async fn get_object_optional(&self, key: &str) -> YomiriResult<Option<Vec<u8>>> {
        let target = self.resolve_target(key)?;
        match fs::read(&target).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(YomiriError::IoError(err.to_string())),
        }
    }

    async fn put_file(
        &self,
        key: &str,
        local_path: &Path,
        _content_type: &str,
    ) -> YomiriResult<()> {
        let target = self.resolve_target(key)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = target.with_extension(format!("tmp-{}", Uuid::new_v4()));
        let mut src = fs::File::open(local_path).await?;
        let mut dst = fs::File::create(&tmp).await?;
        io::copy(&mut src, &mut dst).await?;
        dst.sync_all().await?;
        drop(dst);
        if fs::try_exists(&target).await.unwrap_or(false) {
            let _ = fs::remove_file(&target).await;
        }
        fs::rename(&tmp, &target).await?;
        Ok(())
    }

    async fn get_file(&self, key: &str, local_path: &Path) -> YomiriResult<()> {
        let source = self.resolve_target(key)?;
        if !fs::try_exists(&source).await.unwrap_or(false) {
            return Err(YomiriError::NotFound(format!(
                "Berkas remote tidak ditemukan di folder: {key}"
            )));
        }
        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = local_path.with_extension(format!("dl-{}", Uuid::new_v4()));
        let mut src = fs::File::open(&source).await?;
        let mut dst = fs::File::create(&tmp).await?;
        io::copy(&mut src, &mut dst).await?;
        dst.sync_all().await?;
        drop(dst);
        if fs::try_exists(local_path).await.unwrap_or(false) {
            let _ = fs::remove_file(local_path).await;
        }
        fs::rename(&tmp, local_path).await?;
        Ok(())
    }

    async fn delete_object(&self, key: &str) -> YomiriResult<()> {
        let target = self.resolve_target(key)?;
        match fs::remove_file(&target).await {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(YomiriError::IoError(err.to_string())),
        }
    }

    async fn list_prefix(&self, prefix: &str) -> YomiriResult<Vec<String>> {
        let clean_prefix = prefix.trim().trim_start_matches('/').trim_end_matches('/');
        let start_dir = if clean_prefix.is_empty() {
            self.root.clone()
        } else {
            self.resolve_target(clean_prefix)?
        };
        if !fs::try_exists(&start_dir).await.unwrap_or(false) {
            return Ok(Vec::new());
        }

        let mut results = Vec::new();
        let mut stack = vec![start_dir];
        while let Some(dir) = stack.pop() {
            let mut entries = fs::read_dir(&dir).await?;
            while let Some(entry) = entries.next_entry().await? {
                let path = entry.path();
                let meta = entry.metadata().await?;
                if meta.is_dir() {
                    stack.push(path);
                } else if meta.is_file()
                    && let Ok(rel) = path.strip_prefix(&self.root)
                {
                    let key = rel
                        .iter()
                        .map(|s| s.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    results.push(key);
                }
            }
        }
        results.sort();
        Ok(results)
    }
}
