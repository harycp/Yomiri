//! Client-side HTTP adapters for `yomiri-server` Gateway API, direct OpenLibrary/Google Books
//! metadata lookup fallback, verified cover image downloader, native offline OCR, and free-tier BYO AI presets.

pub mod anki;
pub mod app_lock;
pub mod koreader;
pub mod ocr;
pub mod opds;
pub mod speech;
pub mod updater;

use std::time::Duration;

use chrono::{DateTime, Utc};
use yomiri_models::{
    AuthTokens, AuthUser, CloudinaryUploadSignature, YomiriError, YomiriResult, LoginPayload,
    LogoutPayload, MetadataCandidate, RefreshTokenPayload, RegisterPayload, ResetPasswordPayload,
    SendOtpPayload, SyncPullRequest, SyncPullResponse, SyncPushRequest, SyncPushResponse,
    UserDevice, VerifyOtpPayload,
};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};

const MAX_COVER_DOWNLOAD_BYTES: usize = 5 * 1024 * 1024;

/// Unified JSON response envelope matching `yomiri-server`'s `pkg::response::ApiResponse<T>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiEnvelope<T> {
    pub success: bool,
    pub code: u16,
    pub status: serde_json::Value,
    pub message: String,
    pub correlation_id: String,
    pub data: Option<T>,
}

/// Client configuration pointing strictly to the yomiri Gateway API.
/// Database credentials, JWT secrets, Gmail SMTP, Upstash Redis, Cloudinary API secret,
/// and Cloudflare R2 secrets live exclusively server-side in `yomiri-server`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiGatewayConfig {
    pub api_base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MetadataLookupRequest {
    pub isbn: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    #[serde(default)]
    pub limit: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayMetadataCandidate {
    pub source: String,
    pub title: String,
    pub author: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub published_at: Option<String>,
    pub isbn: Option<String>,
    pub language: Option<String>,
    pub subject: Option<String>,
    pub cover_url: Option<String>,
}

impl From<GatewayMetadataCandidate> for MetadataCandidate {
    fn from(c: GatewayMetadataCandidate) -> Self {
        Self {
            source: c.source,
            title: c.title,
            author: c.author,
            description: c.description,
            publisher: c.publisher,
            published_at: c.published_at,
            isbn: c.isbn,
            language: c.language,
            subject: c.subject,
            cover_url: c.cover_url,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataLookupResponse {
    pub source: String,
    pub cached: bool,
    pub title: Option<String>,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub isbn: Option<String>,
    pub cover_url: Option<String>,
    #[serde(default)]
    pub candidates: Vec<GatewayMetadataCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendToKindleRequest {
    pub kindle_email: String,
    pub filename: String,
    pub mime_type: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct R2PresignResponse {
    pub url: String,
    pub object_key: String,
    #[serde(default)]
    pub method: Option<String>,
    pub expires_in_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyOtpResult {
    pub verified: bool,
    pub purpose: String,
    pub tokens: Option<AuthTokens>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOkResponse {
    pub ok: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GatewayUserDevice {
    id: String,
    user_id: String,
    device_name: String,
    platform: String,
    app_version: String,
    last_seen_at: DateTime<Utc>,
    #[serde(default)]
    is_current: bool,
}

impl From<GatewayUserDevice> for UserDevice {
    fn from(d: GatewayUserDevice) -> Self {
        Self {
            id: d.id,
            user_id: d.user_id,
            device_name: d.device_name,
            platform: d.platform,
            app_version: d.app_version,
            last_seen_at: d.last_seen_at,
            is_current: d.is_current,
        }
    }
}

/// Unified client for yomiri Gateway API:
/// - Manual JWT/OTP Auth & Device management
/// - Cloudinary signed cover uploads & cover metadata commit
/// - Cloudflare R2 presigned book binary sync
/// - PostgreSQL row-level Delta Sync (`/api/v1/sync/{push,pull}`)
/// - Cached metadata lookup & Send-to-Kindle
#[derive(Clone)]
pub struct YomiriApiClient {
    http: Client,
    config: ApiGatewayConfig,
}

impl YomiriApiClient {
    #[must_use]
    pub fn new(config: ApiGatewayConfig) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("yomiri-desktop/0.1")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { http, config }
    }

    fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.config.api_base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    pub async fn register(&self, payload: &RegisterPayload) -> YomiriResult<AuthTokens> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/register"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/register").await
    }

    pub async fn login(&self, payload: &LoginPayload) -> YomiriResult<AuthTokens> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/login"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/login").await
    }

    pub async fn send_otp(&self, payload: &SendOtpPayload) -> YomiriResult<serde_json::Value> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/send-otp"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/send-otp").await
    }

    pub async fn verify_otp(&self, payload: &VerifyOtpPayload) -> YomiriResult<VerifyOtpResult> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/verify-otp"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/verify-otp").await
    }

    pub async fn reset_password(&self, payload: &ResetPasswordPayload) -> YomiriResult<()> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/reset-password"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        let _: ActionOkResponse = unwrap_envelope(resp, "auth/reset-password").await?;
        Ok(())
    }

    pub async fn refresh_token(&self, payload: &RefreshTokenPayload) -> YomiriResult<AuthTokens> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/auth/refresh"))
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/refresh").await
    }

    pub async fn logout(
        &self,
        access_token: Option<&str>,
        payload: &LogoutPayload,
    ) -> YomiriResult<()> {
        let mut req = self.http.post(self.endpoint("/api/v1/auth/logout"));
        if let Some(tok) = access_token
            && !tok.trim().is_empty()
        {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .json(payload)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        let _: ActionOkResponse = unwrap_envelope(resp, "auth/logout").await?;
        Ok(())
    }

    pub async fn get_me(&self, access_token: &str, device_id: &str) -> YomiriResult<AuthUser> {
        let resp = self
            .http
            .get(self.endpoint("/api/v1/auth/me"))
            .bearer_auth(access_token)
            .header("x-device-id", device_id)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "auth/me").await
    }

    pub async fn list_devices(
        &self,
        access_token: &str,
        device_id: &str,
    ) -> YomiriResult<Vec<UserDevice>> {
        let resp = self
            .http
            .get(self.endpoint("/api/v1/auth/devices"))
            .bearer_auth(access_token)
            .header("x-device-id", device_id)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        let devices: Vec<GatewayUserDevice> = unwrap_envelope(resp, "auth/devices").await?;
        Ok(devices.into_iter().map(Into::into).collect())
    }

    pub async fn revoke_device(
        &self,
        access_token: &str,
        target_device_id: &str,
    ) -> YomiriResult<()> {
        let resp = self
            .http
            .delete(self.endpoint(&format!("/api/v1/auth/devices/{target_device_id}")))
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        let _: ActionOkResponse = unwrap_envelope(resp, "auth/revoke-device").await?;
        Ok(())
    }

    pub async fn request_cover_upload_signature(
        &self,
        access_token: &str,
        book_id: &str,
    ) -> YomiriResult<CloudinaryUploadSignature> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/media/cloudinary-sign"))
            .bearer_auth(access_token)
            .json(&serde_json::json!({ "bookId": book_id }))
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "media/cloudinary-sign").await
    }

    pub async fn commit_cover_metadata(
        &self,
        access_token: &str,
        book_id: &str,
        cover_url: &str,
        cover_public_id: &str,
    ) -> YomiriResult<()> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/media/cover-commit"))
            .bearer_auth(access_token)
            .json(&serde_json::json!({
                "bookId": book_id,
                "coverUrl": cover_url,
                "coverPublicId": cover_public_id,
            }))
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        let _: ActionOkResponse = unwrap_envelope(resp, "media/cover-commit").await?;
        Ok(())
    }

    pub async fn request_r2_presign_upload(
        &self,
        access_token: &str,
        book_id: &str,
        extension: &str,
    ) -> YomiriResult<R2PresignResponse> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/storage/r2-presign-upload"))
            .bearer_auth(access_token)
            .json(&serde_json::json!({ "bookId": book_id, "extension": extension }))
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "storage/r2-presign-upload").await
    }

    pub async fn request_r2_presign_download(
        &self,
        access_token: &str,
        book_id: &str,
        object_key: Option<&str>,
        extension: Option<&str>,
    ) -> YomiriResult<R2PresignResponse> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/storage/r2-presign-download"))
            .bearer_auth(access_token)
            .json(&serde_json::json!({
                "bookId": book_id,
                "objectKey": object_key,
                "extension": extension,
            }))
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "storage/r2-presign-download").await
    }

    pub async fn push_sync_delta(
        &self,
        access_token: &str,
        req: &SyncPushRequest,
    ) -> YomiriResult<SyncPushResponse> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/sync/push"))
            .bearer_auth(access_token)
            .json(req)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "sync/push").await
    }

    pub async fn pull_sync_delta(
        &self,
        access_token: &str,
        req: &SyncPullRequest,
    ) -> YomiriResult<SyncPullResponse> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/sync/pull"))
            .bearer_auth(access_token)
            .json(req)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "sync/pull").await
    }

    pub async fn lookup_book_metadata(
        &self,
        access_token: &str,
        req: &MetadataLookupRequest,
    ) -> YomiriResult<MetadataLookupResponse> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/books/metadata-lookup"))
            .bearer_auth(access_token)
            .json(req)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "books/metadata-lookup").await
    }

    pub async fn send_to_kindle(
        &self,
        access_token: &str,
        req: &SendToKindleRequest,
    ) -> YomiriResult<serde_json::Value> {
        let resp = self
            .http
            .post(self.endpoint("/api/v1/mail/send-to-kindle"))
            .bearer_auth(access_token)
            .json(req)
            .send()
            .await
            .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
        unwrap_envelope(resp, "mail/send-to-kindle").await
    }
}

async fn unwrap_envelope<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
    label: &str,
) -> YomiriResult<T> {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();

    if let Ok(envelope) = serde_json::from_str::<ApiEnvelope<T>>(&body) {
        if envelope.success
            && let Some(data) = envelope.data
        {
            return Ok(data);
        }
        let msg = format!(
            "{label} failed ({} / {} [cid={}]): {}",
            envelope.code, envelope.status, envelope.correlation_id, envelope.message
        );
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || envelope.code == 401
            || envelope.code == 403
        {
            return Err(YomiriError::Unauthorized(msg));
        }
        return Err(YomiriError::ServiceError(msg));
    }

    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(YomiriError::Unauthorized(format!(
            "{label} tidak terotorisasi ({status}): {body}"
        )));
    }

    if !status.is_success() {
        return Err(YomiriError::ServiceError(format!(
            "{label} gateway error ({status}): {body}"
        )));
    }

    serde_json::from_str::<T>(&body).map_err(|e| YomiriError::ServiceError(e.to_string()))
}

/// Searches OpenLibrary & Google Books directly from the desktop client when offline/unauthenticated
/// from `yomiri-server`, normalizing & deduplicating results into `Vec<MetadataCandidate>`.
pub async fn search_metadata_direct(
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let clean_isbn = isbn
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace(['-', ' '], ""));
    let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
    let clean_author = author.map(str::trim).filter(|s| !s.is_empty());

    if clean_isbn.is_none() && clean_title.is_none() && clean_author.is_none() {
        return Err(YomiriError::ValidationError(
            "Minimal satu kriteria (ISBN, judul, atau penulis) harus diisi".to_string(),
        ));
    }

    let max_results = limit.clamp(1, 20);
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("yomiri-desktop/0.1 (book-metadata-client)")
        .build()
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;

    let (ol_res, gb_res) = tokio::join!(
        fetch_openlibrary_direct(
            &client,
            clean_isbn.as_deref(),
            clean_title,
            clean_author,
            max_results
        ),
        fetch_google_books_direct(
            &client,
            clean_isbn.as_deref(),
            clean_title,
            clean_author,
            max_results
        )
    );

    let mut combined = Vec::new();
    match (ol_res, gb_res) {
        (Err(e1), Err(_)) => return Err(e1),
        (ol, gb) => {
            if let Ok(mut v) = ol {
                combined.append(&mut v);
            }
            if let Ok(mut v) = gb {
                combined.append(&mut v);
            }
        }
    }

    let mut deduped: Vec<MetadataCandidate> = Vec::new();
    for cand in combined {
        let key_title = cand.title.trim().to_ascii_lowercase();
        let key_author = cand.author.trim().to_ascii_lowercase();
        let duplicate = deduped.iter().any(|existing| {
            let same_isbn = existing
                .isbn
                .as_ref()
                .zip(cand.isbn.as_ref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            same_isbn
                || (existing.title.trim().eq_ignore_ascii_case(&key_title)
                    && existing.author.trim().eq_ignore_ascii_case(&key_author))
        });
        if !duplicate {
            deduped.push(cand);
        }
        if deduped.len() >= max_results {
            break;
        }
    }

    Ok(deduped)
}

async fn fetch_openlibrary_direct(
    client: &Client,
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let mut url = reqwest::Url::parse("https://openlibrary.org/search.json")
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    {
        let mut qp = url.query_pairs_mut();
        if let Some(i) = isbn {
            qp.append_pair("isbn", i);
        } else {
            if let Some(t) = title {
                qp.append_pair("title", t);
            }
            if let Some(a) = author {
                qp.append_pair("author", a);
            }
        }
        qp.append_pair("limit", &limit.to_string());
        qp.append_pair(
            "fields",
            "title,author_name,publisher,first_publish_year,isbn,language,subject,cover_i",
        );
    }

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "OpenLibrary HTTP {}",
            resp.status()
        )));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    let docs = json
        .get("docs")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for doc in docs {
        let Some(t) = doc.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let author_name = doc
            .get("author_name")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Penulis Tidak Diketahui".to_string());
        let publisher = doc
            .get("publisher")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let published_at = doc
            .get("first_publish_year")
            .and_then(serde_json::Value::as_i64)
            .map(|y| y.to_string());
        let found_isbn = doc
            .get("isbn")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .find(|s| s.len() == 13)
                    .or_else(|| arr.first().and_then(serde_json::Value::as_str))
            })
            .map(ToString::to_string);
        let language = doc
            .get("language")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let subject = doc
            .get("subject")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty());
        let cover_url = doc
            .get("cover_i")
            .and_then(serde_json::Value::as_i64)
            .map(|cid| format!("https://covers.openlibrary.org/b/id/{cid}-L.jpg"));

        out.push(MetadataCandidate {
            source: "openlibrary".to_string(),
            title: t.trim().to_string(),
            author: author_name,
            description: None,
            publisher,
            published_at,
            isbn: found_isbn,
            language,
            subject,
            cover_url,
        });
    }
    Ok(out)
}

async fn fetch_google_books_direct(
    client: &Client,
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let mut terms = Vec::new();
    if let Some(i) = isbn {
        terms.push(format!("isbn:{i}"));
    }
    if let Some(t) = title {
        terms.push(format!("intitle:{t}"));
    }
    if let Some(a) = author {
        terms.push(format!("inauthor:{a}"));
    }
    let query = terms.join("+");

    let mut url = reqwest::Url::parse("https://www.googleapis.com/books/v1/volumes")
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("q", &query);
        qp.append_pair("maxResults", &limit.to_string());
    }

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Google Books HTTP {}",
            resp.status()
        )));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    let items = json
        .get("items")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in items {
        let Some(info) = item.get("volumeInfo") else {
            continue;
        };
        let Some(t) = info.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let author_name = info
            .get("authors")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Penulis Tidak Diketahui".to_string());
        let description = info
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let publisher = info
            .get("publisher")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let published_at = info
            .get("publishedDate")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let language = info
            .get("language")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subject = info
            .get("categories")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty());
        let found_isbn = info
            .get("industryIdentifiers")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|x| x.get("type").and_then(serde_json::Value::as_str) == Some("ISBN_13"))
                    .or_else(|| arr.first())
                    .and_then(|x| x.get("identifier"))
                    .and_then(serde_json::Value::as_str)
            })
            .map(ToString::to_string);
        let cover_url = info
            .get("imageLinks")
            .and_then(|imgs| {
                imgs.get("large")
                    .or_else(|| imgs.get("medium"))
                    .or_else(|| imgs.get("thumbnail"))
                    .or_else(|| imgs.get("smallThumbnail"))
            })
            .and_then(serde_json::Value::as_str)
            .map(|raw| raw.replace("http://", "https://"));

        out.push(MetadataCandidate {
            source: "google_books".to_string(),
            title: t.trim().to_string(),
            author: author_name,
            description,
            publisher,
            published_at,
            isbn: found_isbn,
            language,
            subject,
            cover_url,
        });
    }
    Ok(out)
}

/// Downloads a remote cover URL with strict protocol, size ceiling (5 MiB), and magic-byte validation.
/// Returns `(extension, bytes)` on success.
pub async fn download_verified_cover_bytes(url: &str) -> YomiriResult<(String, Vec<u8>)> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(YomiriError::ValidationError(
            "URL sampul harus menggunakan http:// atau https://".to_string(),
        ));
    }

    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("yomiri-desktop/0.1")
        .build()
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;

    let resp = client
        .get(trimmed)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal mengunduh gambar sampul (HTTP {})",
            resp.status()
        )));
    }

    if let Some(len) = resp.content_length()
        && len as usize > MAX_COVER_DOWNLOAD_BYTES
    {
        return Err(YomiriError::ValidationError(
            "Ukuran gambar sampul melebihi batas 5 MiB".to_string(),
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_DOWNLOAD_BYTES {
        return Err(YomiriError::ValidationError(
            "Data gambar sampul kosong atau terlalu besar".to_string(),
        ));
    }

    let ext = detect_image_magic_ext(&bytes).ok_or_else(|| {
        YomiriError::UnsupportedFormat(
            "Berkas yang diunduh bukan gambar PNG/JPEG/WebP/GIF yang valid".to_string(),
        )
    })?;

    Ok((ext.to_string(), bytes.to_vec()))
}

#[must_use]
pub fn detect_image_magic_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }
    None
}

/// Built-in free-tier BYO AI provider presets (OpenAI-compatible SSE).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderPreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub free_tier_note: &'static str,
}

#[must_use]
pub fn default_free_ai_presets() -> Vec<AiProviderPreset> {
    vec![
        AiProviderPreset {
            id: "gemini",
            display_name: "Google Gemini (OpenAI Compat)",
            base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
            default_model: "gemini-2.5-flash",
            free_tier_note: "Free tier via Google AI Studio API Key",
        },
        AiProviderPreset {
            id: "groq",
            display_name: "Groq Cloud",
            base_url: "https://api.groq.com/openai/v1",
            default_model: "llama-3.3-70b-versatile",
            free_tier_note: "Free tier ultra-cepat dengan limit harian",
        },
        AiProviderPreset {
            id: "openrouter",
            display_name: "OpenRouter",
            base_url: "https://openrouter.ai/api/v1",
            default_model: "meta-llama/llama-3.3-70b-instruct:free",
            free_tier_note: "Banyak model berlabel :free",
        },
        AiProviderPreset {
            id: "ollama",
            display_name: "Ollama (Local Offline)",
            base_url: "http://127.0.0.1:11434/v1",
            default_model: "qwen2.5:7b",
            free_tier_note: "100% lokal, gratis & privat",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_valid_cover_magic_bytes_and_rejects_html() {
        assert_eq!(
            detect_image_magic_ext(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
            Some("png")
        );
        assert_eq!(
            detect_image_magic_ext(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("jpg")
        );
        assert_eq!(
            detect_image_magic_ext(b"RIFF\x12\x00\x00\x00WEBPvp8x"),
            Some("webp")
        );
        assert_eq!(detect_image_magic_ext(b"GIF89a..."), Some("gif"));
        assert_eq!(detect_image_magic_ext(b"<html>404</html>"), None);
    }
}
