//! Remote object storage drivers for portable BYO cloud/folder targets and Gateway R2.

pub mod gateway_r2;
pub mod local_folder;
pub mod s3_r2;
pub mod webdav;

use std::path::Path;

use async_trait::async_trait;
use yomiri_models::{YomiriError, YomiriResult};
use uuid::Uuid;

pub use local_folder::LocalFolderStore;
pub use s3_r2::S3R2Store;
pub use webdav::WebDavStore;

/// Abstract remote object storage for portable metadata manifests and streaming book/cover binaries
/// across Cloudflare R2 / S3, WebDAV, and mounted local/synced folders.
#[async_trait]
pub trait RemoteObjectStore: Send + Sync {
    async fn put_object(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> YomiriResult<()>;
    async fn get_object(&self, key: &str) -> YomiriResult<Vec<u8>>;
    async fn get_object_optional(&self, key: &str) -> YomiriResult<Option<Vec<u8>>>;
    async fn put_file(&self, key: &str, local_path: &Path, content_type: &str) -> YomiriResult<()>;
    async fn get_file(&self, key: &str, local_path: &Path) -> YomiriResult<()>;
    async fn delete_object(&self, key: &str) -> YomiriResult<()>;
    async fn list_prefix(&self, prefix: &str) -> YomiriResult<Vec<String>>;

    /// Performs a real non-destructive write -> read -> verify -> delete round-trip probe.
    async fn verify_connection(&self) -> YomiriResult<String> {
        let probe_key = format!(".yomiri-probe-{}.txt", Uuid::new_v4());
        let expected = format!("yomiri-probe-{}", Uuid::new_v4());
        self.put_object(&probe_key, expected.as_bytes().to_vec(), "text/plain")
            .await?;
        let fetched = self.get_object(&probe_key).await;
        let _ = self.delete_object(&probe_key).await;

        let bytes = fetched?;
        if bytes != expected.as_bytes() {
            return Err(YomiriError::SyncError(
                "Probe verifikasi integritas gagal: isi berkas tidak cocok".to_string(),
            ));
        }
        Ok("Koneksi terverifikasi (tulis, baca, & hapus sukses)".to_string())
    }
}

/// Validates and normalizes an object storage key to prevent path traversal outside target root.
pub(crate) fn sanitize_relative_key(raw_key: &str) -> YomiriResult<Vec<String>> {
    let normalized = raw_key.trim().trim_start_matches('/');
    if normalized.is_empty() {
        return Err(YomiriError::ValidationError(
            "Kunci objek sinkronisasi tidak boleh kosong".to_string(),
        ));
    }
    if normalized.contains('\\') || normalized.contains('\0') {
        return Err(YomiriError::Unauthorized(
            "Kunci objek mengandung karakter jalur tidak valid".to_string(),
        ));
    }

    let mut segments = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            return Err(YomiriError::Unauthorized(format!(
                "Segmen kunci objek tidak diizinkan: '{seg}'"
            )));
        }
        segments.push(seg.to_string());
    }
    Ok(segments)
}
