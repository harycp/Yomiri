//! Pure usecase generating user-isolated pre-signed Cloudflare R2 upload & download URLs.

use chrono::Utc;
use uuid::Uuid;

use crate::{
    domain::storage::{PresignedUrlOutput, R2PresignDownloadInput, R2PresignUploadInput},
    pkg::{
        constants::DEFAULT_R2_PRESIGN_TTL_SECS,
        error::{AppError, AppResult, ErrorReason, FieldViolation},
        storage::ObjectStoragePort,
    },
};

pub fn presign_upload<S: ObjectStoragePort>(
    storage: &S,
    user_id: Uuid,
    input: R2PresignUploadInput,
) -> AppResult<PresignedUrlOutput> {
    let book_id = sanitize_id_segment(&input.book_id, "bookId")?;
    let object_key = match input
        .object_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom_key) => validate_user_scoped_key(user_id, custom_key)?,
        None => {
            let ext = sanitize_extension(input.extension.as_deref().unwrap_or("bin"));
            format!("users/{user_id}/books/{book_id}.{ext}")
        }
    };

    storage.presign_put(&object_key, DEFAULT_R2_PRESIGN_TTL_SECS, Utc::now())
}

pub fn presign_download<S: ObjectStoragePort>(
    storage: &S,
    user_id: Uuid,
    input: R2PresignDownloadInput,
) -> AppResult<PresignedUrlOutput> {
    let book_id = sanitize_id_segment(&input.book_id, "bookId")?;
    let object_key = match input
        .object_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom_key) => validate_user_scoped_key(user_id, custom_key)?,
        None => {
            let ext = sanitize_extension(input.extension.as_deref().unwrap_or("bin"));
            format!("users/{user_id}/books/{book_id}.{ext}")
        }
    };

    storage.presign_get(&object_key, DEFAULT_R2_PRESIGN_TTL_SECS, Utc::now())
}

fn sanitize_id_segment(raw: &str, field: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(AppError::validation(vec![FieldViolation::new(
            field,
            "Identifier buku tidak valid",
        )]));
    }
    Ok(trimmed.to_string())
}

fn sanitize_extension(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect();
    if clean.is_empty() {
        "bin".to_string()
    } else {
        clean.to_ascii_lowercase()
    }
}

fn validate_user_scoped_key(user_id: Uuid, raw: &str) -> AppResult<String> {
    let clean = raw.trim().trim_start_matches('/');
    let expected_prefix = format!("users/{user_id}/");
    if clean.contains("..") || clean.contains('\\') {
        return Err(AppError::validation(vec![FieldViolation::new(
            "objectKey",
            "Kunci objek tidak valid",
        )]));
    }
    if !clean.starts_with(&expected_prefix) {
        return Err(AppError::forbidden(
            ErrorReason::Forbidden,
            "Akses ke kunci objek pengguna lain ditolak",
        ));
    }
    Ok(clean.to_string())
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    #[derive(Clone)]
    struct MockR2;

    impl ObjectStoragePort for MockR2 {
        fn is_configured(&self) -> bool {
            true
        }

        fn presign_put(
            &self,
            object_key: &str,
            expires_in_seconds: u64,
            _now: DateTime<Utc>,
        ) -> AppResult<PresignedUrlOutput> {
            Ok(PresignedUrlOutput {
                url: format!("https://r2.mock/{object_key}?put=1"),
                object_key: object_key.to_string(),
                method: "PUT".to_string(),
                expires_in_seconds,
            })
        }

        fn presign_get(
            &self,
            object_key: &str,
            expires_in_seconds: u64,
            _now: DateTime<Utc>,
        ) -> AppResult<PresignedUrlOutput> {
            Ok(PresignedUrlOutput {
                url: format!("https://r2.mock/{object_key}?get=1"),
                object_key: object_key.to_string(),
                method: "GET".to_string(),
                expires_in_seconds,
            })
        }
    }

    #[test]
    fn enforces_user_tenant_prefix_on_presigned_urls() {
        let uid = Uuid::now_v7();
        let other = Uuid::now_v7();

        let out = presign_upload(
            &MockR2,
            uid,
            R2PresignUploadInput {
                book_id: "book-123".to_string(),
                extension: Some("epub".to_string()),
                object_key: None,
                content_type: None,
                size_bytes: None,
            },
        )
        .expect("presign upload");
        assert_eq!(out.object_key, format!("users/{uid}/books/book-123.epub"));

        let err = presign_download(
            &MockR2,
            uid,
            R2PresignDownloadInput {
                book_id: "book-123".to_string(),
                object_key: Some(format!("users/{other}/books/book-123.epub")),
                extension: None,
            },
        )
        .expect_err("cross-tenant key must be forbidden");
        assert_eq!(err.reason, ErrorReason::Forbidden);
    }
}
