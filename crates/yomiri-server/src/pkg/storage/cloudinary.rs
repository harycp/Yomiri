//! Cloudinary Free-Tier Signed Direct Upload & Callback SHA-256 Verification Client.
//! Uses pure `sha2` + `hex` with `secrecy::SecretString` and zero unsafe code.

use std::{collections::BTreeMap, time::Duration};

use chrono::{DateTime, Utc};
use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

use crate::{
    config::CloudinaryConfig,
    domain::media::UploadSignatureResponse,
    pkg::{
        constants::{CLOUDINARY_API_BASE_URL, EXTERNAL_HTTP_TIMEOUT_SECS, MAX_COVER_IMAGE_BYTES},
        error::{AppError, AppResult, ErrorReason},
    },
};

const ALLOWED_FORMATS_CSV: &str = "jpg,jpeg,png,webp";

/// Storage port so media usecases remain 100% unit-testable without live Cloudinary credentials.
pub trait CoverStoragePort: Send + Sync + Clone + 'static {
    fn sign_direct_upload(
        &self,
        user_id: &str,
        book_id: &str,
        now: DateTime<Utc>,
    ) -> AppResult<UploadSignatureResponse>;

    fn verify_callback_signature(
        &self,
        public_id: &str,
        version: &str,
        provided_signature: &str,
    ) -> AppResult<bool>;
}

#[derive(Clone)]
struct CloudinaryCredentials {
    cloud_name: String,
    api_key: String,
    api_secret: SecretString,
    upload_folder: String,
}

#[derive(Clone)]
pub struct CloudinaryClient {
    creds: Option<CloudinaryCredentials>,
    api_base_url: String,
    #[allow(dead_code)]
    http: reqwest::Client,
}

impl CloudinaryClient {
    pub fn from_config(cfg: &CloudinaryConfig) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(EXTERNAL_HTTP_TIMEOUT_SECS))
            .user_agent("yomiri-server/0.1")
            .build()
            .map_err(|err| {
                AppError::internal(format!("Failed to build Cloudinary HTTP client: {err}"))
            })?;

        let creds = match (&cfg.cloud_name, &cfg.api_key, &cfg.api_secret) {
            (Some(cn), Some(ak), Some(sec)) => Some(CloudinaryCredentials {
                cloud_name: cn.clone(),
                api_key: ak.clone(),
                api_secret: sec.clone(),
                upload_folder: cfg.upload_folder.clone(),
            }),
            _ => None,
        };

        Ok(Self {
            creds,
            api_base_url: CLOUDINARY_API_BASE_URL.to_string(),
            http,
        })
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.creds.is_some()
    }

    fn require_creds(&self) -> AppResult<&CloudinaryCredentials> {
        self.creds.as_ref().ok_or_else(|| {
            AppError::service_unavailable(
                ErrorReason::CloudinaryNotConfigured,
                "Cloudinary belum dikonfigurasi pada server",
            )
        })
    }
}

/// Computes Cloudinary deterministic SHA-256 signature over alphabetically sorted params + secret.
#[must_use]
pub fn compute_cloudinary_signature(params: &BTreeMap<&str, String>, api_secret: &str) -> String {
    let serialized = params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let mut hasher = Sha256::new();
    hasher.update(format!("{serialized}{api_secret}").as_bytes());
    hex::encode(hasher.finalize())
}

impl CoverStoragePort for CloudinaryClient {
    fn sign_direct_upload(
        &self,
        user_id: &str,
        book_id: &str,
        now: DateTime<Utc>,
    ) -> AppResult<UploadSignatureResponse> {
        let creds = self.require_creds()?;
        let timestamp = now.timestamp();
        let folder = format!("{}/{}", creds.upload_folder.trim_end_matches('/'), user_id);
        let public_id = format!("cover_{book_id}");

        let mut params = BTreeMap::new();
        params.insert("allowed_formats", ALLOWED_FORMATS_CSV.to_string());
        params.insert("folder", folder.clone());
        params.insert("public_id", public_id.clone());
        params.insert("timestamp", timestamp.to_string());

        let signature = compute_cloudinary_signature(&params, creds.api_secret.expose_secret());

        Ok(UploadSignatureResponse {
            cloud_name: creds.cloud_name.clone(),
            api_key: creds.api_key.clone(),
            timestamp,
            folder,
            public_id,
            signature,
            upload_url: format!("{}/{}/image/upload", self.api_base_url, creds.cloud_name),
            allowed_formats: ALLOWED_FORMATS_CSV.to_string(),
            max_bytes: MAX_COVER_IMAGE_BYTES,
        })
    }

    fn verify_callback_signature(
        &self,
        public_id: &str,
        version: &str,
        provided_signature: &str,
    ) -> AppResult<bool> {
        let creds = self.require_creds()?;
        let mut params = BTreeMap::new();
        params.insert("public_id", public_id.to_string());
        params.insert("version", version.to_string());
        let expected = compute_cloudinary_signature(&params, creds.api_secret.expose_secret());
        Ok(constant_time_eq(
            expected.as_bytes(),
            provided_signature.as_bytes(),
        ))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_verifies_cloudinary_sha256_deterministically() {
        let cfg = CloudinaryConfig {
            cloud_name: Some("yomiri-cloud".to_string()),
            api_key: Some("123456".to_string()),
            api_secret: Some(SecretString::from("super_secret_key")),
            upload_folder: "yomiri/covers".to_string(),
        };
        let client = CloudinaryClient::from_config(&cfg).expect("client");
        let now = DateTime::from_timestamp(1_700_000_000, 0).expect("ts");
        let signed = client
            .sign_direct_upload("user-1", "book-1", now)
            .expect("sign");

        assert_eq!(signed.signature.len(), 64);
        assert_eq!(signed.folder, "yomiri/covers/user-1");
        assert_eq!(signed.public_id, "cover_book-1");

        let mut cb = BTreeMap::new();
        cb.insert("public_id", "cover_book-1".to_string());
        cb.insert("version", "1700000001".to_string());
        let valid_sig = compute_cloudinary_signature(&cb, "super_secret_key");
        assert!(
            client
                .verify_callback_signature("cover_book-1", "1700000001", &valid_sig)
                .expect("verify")
        );
        assert!(
            !client
                .verify_callback_signature("cover_book-1", "1700000001", "tampered")
                .expect("verify tampered")
        );
    }
}
