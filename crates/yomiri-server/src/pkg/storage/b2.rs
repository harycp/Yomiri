//! Pure-Rust AWS Signature V4 Presigned URL generator for Backblaze B2 (zero heavy AWS SDK).

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use secrecy::ExposeSecret;
use sha2::{Digest, Sha256};

use crate::{
    config::B2Config,
    domain::storage::PresignedUrlOutput,
    pkg::{
        constants::DEFAULT_B2_PRESIGN_TTL_SECS,
        error::{AppError, AppResult, ErrorReason},
    },
};

type HmacSha256 = Hmac<Sha256>;

/// Port trait for generating user-scoped pre-signed B2 upload & download URLs.
pub trait ObjectStoragePort: Send + Sync + Clone + 'static {
    fn is_configured(&self) -> bool;

    fn presign_put(
        &self,
        object_key: &str,
        expires_in_seconds: u64,
        now: DateTime<Utc>,
    ) -> AppResult<PresignedUrlOutput>;

    fn presign_get(
        &self,
        object_key: &str,
        expires_in_seconds: u64,
        now: DateTime<Utc>,
    ) -> AppResult<PresignedUrlOutput>;
}

#[derive(Clone)]
pub struct B2Presigner {
    creds: Option<B2Config>,
}

impl B2Presigner {
    #[must_use]
    pub fn from_config(creds: Option<B2Config>) -> Self {
        Self { creds }
    }

    fn require_creds(&self) -> AppResult<&B2Config> {
        self.creds.as_ref().ok_or_else(|| {
            AppError::service_unavailable(
                ErrorReason::B2NotConfigured,
                "Backblaze B2 belum dikonfigurasi pada server",
            )
        })
    }

    fn presign_method(
        &self,
        method: &str,
        object_key: &str,
        expires_in_seconds: u64,
        now: DateTime<Utc>,
    ) -> AppResult<PresignedUrlOutput> {
        let creds = self.require_creds()?;
        let clean_key = sanitize_object_key(object_key)?;
        let ttl = if expires_in_seconds == 0 {
            DEFAULT_B2_PRESIGN_TTL_SECS
        } else {
            expires_in_seconds.min(604_800)
        };

        let region = creds.region.as_str();
        let host = format!("s3.{region}.backblazeb2.com");
        let mut segments = vec![aws_uri_encode(&creds.bucket)];
        for seg in clean_key.split('/') {
            if !seg.is_empty() {
                segments.push(aws_uri_encode(seg));
            }
        }
        let canonical_uri = format!("/{}", segments.join("/"));

        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let service = "s3";
        let scope = format!("{date_stamp}/{region}/{service}/aws4_request");
        let credential = format!("{}/{scope}", creds.access_key_id);

        let query_pairs = [
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential", aws_uri_encode(&credential)),
            ("X-Amz-Date", amz_date.clone()),
            ("X-Amz-Expires", ttl.to_string()),
            ("X-Amz-SignedHeaders", "host".to_string()),
        ];

        let canonical_query = query_pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");

        let canonical_headers = format!("host:{host}\n");
        let canonical_request = format!(
            "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\nhost\nUNSIGNED-PAYLOAD"
        );

        let req_hash = sha256_hex(canonical_request.as_bytes());
        let string_to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{req_hash}");

        let signing_key = derive_signing_key(
            creds.secret_access_key.expose_secret().as_bytes(),
            &date_stamp,
            region,
            service,
        )?;
        let signature = hmac_hex(&signing_key, string_to_sign.as_bytes())?;

        let url =
            format!("https://{host}{canonical_uri}?{canonical_query}&X-Amz-Signature={signature}");

        Ok(PresignedUrlOutput {
            url,
            object_key: clean_key,
            method: method.to_string(),
            expires_in_seconds: ttl,
        })
    }
}

impl ObjectStoragePort for B2Presigner {
    fn is_configured(&self) -> bool {
        self.creds.is_some()
    }

    fn presign_put(
        &self,
        object_key: &str,
        expires_in_seconds: u64,
        now: DateTime<Utc>,
    ) -> AppResult<PresignedUrlOutput> {
        self.presign_method("PUT", object_key, expires_in_seconds, now)
    }

    fn presign_get(
        &self,
        object_key: &str,
        expires_in_seconds: u64,
        now: DateTime<Utc>,
    ) -> AppResult<PresignedUrlOutput> {
        self.presign_method("GET", object_key, expires_in_seconds, now)
    }
}

fn sanitize_object_key(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.contains('\\') {
        return Err(AppError::bad_request(
            ErrorReason::ValidationError,
            "Kunci objek penyimpanan tidak valid",
        ));
    }
    Ok(trimmed.to_string())
}

fn derive_signing_key(
    secret: &[u8],
    date_stamp: &str,
    region: &str,
    service: &str,
) -> AppResult<Vec<u8>> {
    let mut k_secret = Vec::with_capacity(4 + secret.len());
    k_secret.extend_from_slice(b"AWS4");
    k_secret.extend_from_slice(secret);

    let k_date = hmac_raw(&k_secret, date_stamp.as_bytes())?;
    let k_region = hmac_raw(&k_date, region.as_bytes())?;
    let k_service = hmac_raw(&k_region, service.as_bytes())?;
    hmac_raw(&k_service, b"aws4_request")
}

fn hmac_raw(key: &[u8], data: &[u8]) -> AppResult<Vec<u8>> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|err| AppError::internal(format!("HMAC key init failed: {err}")))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn hmac_hex(key: &[u8], data: &[u8]) -> AppResult<String> {
    let raw = hmac_raw(key, data)?;
    Ok(hex::encode(raw))
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn aws_uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_presigner() -> B2Presigner {
        B2Presigner::from_config(Some(B2Config {
            region: "us-west-004".to_string(),
            access_key_id: "test-key".to_string(),
            secret_access_key: "test-secret".into(),
            bucket: "yomiri-books".to_string(),
        }))
    }

    #[test]
    fn signs_b2_urls_with_the_bucket_region() {
        let presigner = test_presigner();
        assert!(presigner.is_configured());

        let fixed_time = DateTime::from_timestamp(1_730_000_000, 0).expect("ts");
        let put1 = presigner
            .presign_put("users/u1/books/b1.epub", 900, fixed_time)
            .expect("presign put");
        let put2 = presigner
            .presign_put("users/u1/books/b1.epub", 900, fixed_time)
            .expect("presign put deterministic");

        assert_eq!(put1, put2);
        assert!(put1.url.contains("%2Fus-west-004%2Fs3%2Faws4_request"));
        assert_eq!(put1.method, "PUT");
        assert_eq!(put1.expires_in_seconds, 900);
        assert!(put1.url.starts_with(
            "https://s3.us-west-004.backblazeb2.com/yomiri-books/users/u1/books/b1.epub?"
        ));
        assert!(put1.url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(put1.url.contains("X-Amz-SignedHeaders=host"));
        assert!(put1.url.contains("X-Amz-Signature="));

        let sig = put1
            .url
            .split("X-Amz-Signature=")
            .nth(1)
            .expect("signature param");
        assert_eq!(sig.len(), 64);

        let get_out = presigner
            .presign_get("users/u1/books/b1.epub", 600, fixed_time)
            .expect("presign get");
        assert_eq!(get_out.method, "GET");
        assert_ne!(get_out.url, put1.url);
    }

    #[test]
    fn rejects_path_traversal_object_keys() {
        let presigner = test_presigner();
        let err = presigner
            .presign_put("../secret.txt", 900, Utc::now())
            .expect_err("must reject traversal");
        assert_eq!(err.reason, ErrorReason::ValidationError);
    }
}
