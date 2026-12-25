//! Pure cover & avatar media domain DTOs (Cloudinary direct signed uploads).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AllowedImageFormat {
    Jpg,
    Jpeg,
    Png,
    Webp,
}

impl AllowedImageFormat {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Jpg => "jpg",
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignCoverUploadInput {
    pub book_id: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitCoverInput {
    pub book_id: Uuid,
    pub cover_url: String,
    pub cover_public_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadSignatureResponse {
    pub cloud_name: String,
    pub api_key: String,
    pub timestamp: i64,
    pub folder: String,
    pub public_id: String,
    pub signature: String,
    pub upload_url: String,
    pub allowed_formats: String,
    pub max_bytes: u32,
}
