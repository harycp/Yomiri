//! Pure Cloudflare R2 / S3 object presigning domain DTOs.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct R2PresignUploadInput {
    pub book_id: String,
    #[serde(default)]
    pub extension: Option<String>,
    #[serde(default)]
    pub object_key: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct R2PresignDownloadInput {
    pub book_id: String,
    #[serde(default)]
    pub object_key: Option<String>,
    #[serde(default)]
    pub extension: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresignedUrlOutput {
    pub url: String,
    pub object_key: String,
    pub method: String,
    pub expires_in_seconds: u64,
}
