//! Pure-Rust AWS SigV4 S3 / Backblaze B2 / MinIO object store driver
//! with header signing, `ListObjectsV2`, streaming transfers, & 8 MiB Multipart Upload.

use std::{path::Path, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use hmac::{Hmac, Mac};
use quick_xml::{Reader, events::Event};
use reqwest::{Body, Client, Method, StatusCode, Url};
use sha2::{Digest, Sha256};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
};
use uuid::Uuid;
use yomiri_models::{YomiriError, YomiriResult};

use super::{RemoteObjectStore, sanitize_relative_key};

type HmacSha256 = Hmac<Sha256>;

const MULTIPART_CHUNK_SIZE: usize = 8 * 1024 * 1024; // 8 MiB

#[derive(Clone)]
pub struct S3Store {
    http: Client,
    endpoint: Url,
    region: String,
    bucket: String,
    access_key_id: String,
    secret_access_key: String,
    prefix: String,
    force_path_style: bool,
}

impl S3Store {
    pub fn new(
        endpoint: &str,
        region: &str,
        bucket: &str,
        access_key_id: &str,
        secret_access_key: &str,
        prefix: &str,
        force_path_style: bool,
    ) -> YomiriResult<Self> {
        let ep_raw = endpoint.trim().trim_end_matches('/');
        if ep_raw.is_empty() {
            return Err(YomiriError::ValidationError(
                "Endpoint S3 / Backblaze B2 wajib diisi".to_string(),
            ));
        }
        let endpoint_url = if ep_raw.starts_with("s3.") && ep_raw.ends_with(".backblazeb2.com") {
            format!("https://{ep_raw}")
        } else {
            ep_raw.to_owned()
        };
        let parsed = Url::parse(&endpoint_url)
            .map_err(|e| YomiriError::ValidationError(format!("Endpoint S3 tidak valid: {e}")))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(YomiriError::ValidationError(
                "Endpoint S3 wajib memakai skema http:// atau https:// dengan host valid"
                    .to_string(),
            ));
        }
        let clean_bucket = bucket.trim();
        if clean_bucket.is_empty() {
            return Err(YomiriError::ValidationError(
                "Nama bucket S3 / B2 wajib diisi".to_string(),
            ));
        }
        if access_key_id.trim().is_empty() || secret_access_key.trim().is_empty() {
            return Err(YomiriError::ValidationError(
                "Access Key ID dan Secret Access Key S3 / B2 wajib diisi".to_string(),
            ));
        }

        let requested = region.trim();
        let endpoint_region = parsed
            .host_str()
            .and_then(|host| host.strip_prefix("s3."))
            .and_then(|host| host.strip_suffix(".backblazeb2.com"));
        let clean_region = if let Some(b2_region) = endpoint_region {
            if parsed.scheme() != "https"
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
                || parsed.port().is_some()
                || b2_region.is_empty()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err(YomiriError::ValidationError(
                    "Gunakan alamat HTTPS Backblaze B2 tanpa nama bucket.".into(),
                ));
            }
            if !requested.is_empty() && requested != "auto" && requested != b2_region {
                return Err(YomiriError::ValidationError(
                    "Wilayah tidak cocok dengan alamat Backblaze B2.".into(),
                ));
            }
            b2_region.to_string()
        } else if requested.is_empty() {
            "auto".to_string()
        } else {
            requested.to_string()
        };

        let http = Client::builder()
            .timeout(Duration::from_secs(120))
            .user_agent("yomiri-desktop/0.1 S3")
            .build()
            .map_err(|e| YomiriError::SyncError(e.to_string()))?;

        Ok(Self {
            http,
            endpoint: parsed,
            region: clean_region,
            bucket: clean_bucket.to_string(),
            access_key_id: access_key_id.trim().to_string(),
            secret_access_key: secret_access_key.trim().to_string(),
            prefix: prefix.trim().trim_matches('/').to_string(),
            force_path_style,
        })
    }

    fn full_key(&self, key: &str) -> YomiriResult<String> {
        let segments = sanitize_relative_key(key)?;
        if self.prefix.is_empty() {
            Ok(segments.join("/"))
        } else {
            Ok(format!("{}/{}", self.prefix, segments.join("/")))
        }
    }

    fn build_object_url(
        &self,
        full_key: Option<&str>,
        query_pairs: &[(String, String)],
    ) -> YomiriResult<Url> {
        let mut url = self.endpoint.clone();
        if !self.force_path_style {
            let host = url.host_str().unwrap_or_default().to_string();
            url.set_host(Some(&format!("{}.{}", self.bucket, host)))
                .map_err(|e| {
                    YomiriError::ValidationError(format!("Host bucket tidak valid: {e}"))
                })?;
        }

        let base_path = url.path().trim_end_matches('/').to_string();
        let mut full_path = String::from(&base_path);
        if self.force_path_style {
            full_path.push('/');
            full_path.push_str(&self.bucket);
        }
        if let Some(k) = full_key {
            let clean = k.trim_start_matches('/');
            if !clean.is_empty() {
                for seg in clean.split('/') {
                    full_path.push('/');
                    full_path.push_str(&aws_uri_encode(seg, true));
                }
            }
        }
        if full_path.is_empty() {
            full_path.push('/');
        }
        url.set_path(&full_path);

        if query_pairs.is_empty() {
            url.set_query(None);
        } else {
            let mut canonical_pairs: Vec<(String, String)> = query_pairs
                .iter()
                .map(|(k, v)| (aws_uri_encode(k, true), aws_uri_encode(v, true)))
                .collect();
            canonical_pairs.sort();
            let q = canonical_pairs
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&");
            url.set_query(Some(&q));
        }

        Ok(url)
    }

    fn sign_request(
        &self,
        method: &str,
        url: &Url,
        payload_hash: &str,
        content_type: Option<&str>,
        now: DateTime<Utc>,
    ) -> YomiriResult<SignedHeaders> {
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let host = match url.port() {
            Some(p) => format!("{}:{p}", url.host_str().unwrap_or_default()),
            None => url.host_str().unwrap_or_default().to_string(),
        };

        let canonical_uri = if url.path().is_empty() {
            "/"
        } else {
            url.path()
        };
        let canonical_query = url.query().unwrap_or("");

        let mut header_pairs: Vec<(&str, String)> = vec![
            ("host", host),
            ("x-amz-content-sha256", payload_hash.to_string()),
            ("x-amz-date", amz_date.clone()),
        ];
        if let Some(ct) = content_type {
            header_pairs.push(("content-type", ct.trim().to_string()));
        }
        header_pairs.sort_by(|a, b| a.0.cmp(b.0));

        let mut canonical_headers = String::new();
        let mut signed_names = Vec::with_capacity(header_pairs.len());
        for (k, v) in &header_pairs {
            canonical_headers.push_str(k);
            canonical_headers.push(':');
            canonical_headers.push_str(v.trim());
            canonical_headers.push('\n');
            signed_names.push(*k);
        }
        let signed_headers = signed_names.join(";");

        let canonical_request = format!(
            "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
        );

        let credential_scope = format!("{date_stamp}/{}/s3/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_date = hmac_sha256(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            date_stamp.as_bytes(),
        )?;
        let k_region = hmac_sha256(&k_date, self.region.as_bytes())?;
        let k_service = hmac_sha256(&k_region, b"s3")?;
        let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
        let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes())?);

        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key_id
        );

        Ok(SignedHeaders {
            amz_date,
            payload_hash: payload_hash.to_string(),
            authorization,
        })
    }

    async fn put_multipart_file(
        &self,
        full_key: &str,
        local_path: &Path,
        content_type: &str,
    ) -> YomiriResult<()> {
        // 1. Initiate multipart upload
        let init_url =
            self.build_object_url(Some(full_key), &[("uploads".into(), String::new())])?;
        let init_sig = self.sign_request(
            "POST",
            &init_url,
            &sha256_hex(b""),
            Some(content_type),
            Utc::now(),
        )?;
        let init_resp = self
            .http
            .post(init_url)
            .header("content-type", content_type)
            .header("x-amz-date", init_sig.amz_date)
            .header("x-amz-content-sha256", init_sig.payload_hash)
            .header("authorization", init_sig.authorization)
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 Multipart init gagal: {e}")))?;
        check_s3_status(init_resp.status(), "CreateMultipartUpload")?;
        let init_xml = init_resp
            .text()
            .await
            .map_err(|e| YomiriError::SyncError(e.to_string()))?;
        let upload_id = parse_xml_tag_text(&init_xml, "UploadId").ok_or_else(|| {
            YomiriError::SyncError("Respons CreateMultipartUpload tidak memiliki UploadId".into())
        })?;

        // 2. Upload parts sequentially in 8 MiB chunks
        let upload_res: YomiriResult<Vec<(usize, String)>> = async {
            let mut file = fs::File::open(local_path).await?;
            let mut part_number = 1usize;
            let mut completed_parts = Vec::new();
            let mut buf = vec![0u8; MULTIPART_CHUNK_SIZE];

            loop {
                let mut filled = 0;
                while filled < MULTIPART_CHUNK_SIZE {
                    let n = file.read(&mut buf[filled..]).await?;
                    if n == 0 {
                        break;
                    }
                    filled += n;
                }
                if filled == 0 {
                    break;
                }

                let chunk = buf[..filled].to_vec();
                let chunk_hash = sha256_hex(&chunk);
                let part_url = self.build_object_url(
                    Some(full_key),
                    &[
                        ("partNumber".into(), part_number.to_string()),
                        ("uploadId".into(), upload_id.clone()),
                    ],
                )?;
                let part_sig =
                    self.sign_request("PUT", &part_url, &chunk_hash, None, Utc::now())?;

                let resp = self
                    .http
                    .put(part_url)
                    .header("x-amz-date", part_sig.amz_date)
                    .header("x-amz-content-sha256", part_sig.payload_hash)
                    .header("authorization", part_sig.authorization)
                    .body(chunk)
                    .send()
                    .await
                    .map_err(|e| {
                        YomiriError::SyncError(format!("S3 UploadPart #{part_number} gagal: {e}"))
                    })?;
                check_s3_status(resp.status(), "UploadPart")?;
                let etag = resp
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "\"\"".to_string());
                completed_parts.push((part_number, etag));
                part_number += 1;
            }
            Ok(completed_parts)
        }
        .await;

        let parts = match upload_res {
            Ok(p) => p,
            Err(err) => {
                // Best-effort abort so incomplete parts do not accumulate cost in B2/S3
                if let Ok(abort_url) =
                    self.build_object_url(Some(full_key), &[("uploadId".into(), upload_id.clone())])
                    && let Ok(abort_sig) =
                        self.sign_request("DELETE", &abort_url, &sha256_hex(b""), None, Utc::now())
                {
                    let _ = self
                        .http
                        .delete(abort_url)
                        .header("x-amz-date", abort_sig.amz_date)
                        .header("x-amz-content-sha256", abort_sig.payload_hash)
                        .header("authorization", abort_sig.authorization)
                        .send()
                        .await;
                }
                return Err(err);
            }
        };

        // 3. Complete multipart upload
        let mut complete_xml = String::from("<CompleteMultipartUpload>");
        for (num, etag) in parts {
            complete_xml.push_str(&format!(
                "<Part><PartNumber>{num}</PartNumber><ETag>{etag}</ETag></Part>"
            ));
        }
        complete_xml.push_str("</CompleteMultipartUpload>");

        let complete_bytes = complete_xml.into_bytes();
        let complete_hash = sha256_hex(&complete_bytes);
        let complete_url =
            self.build_object_url(Some(full_key), &[("uploadId".into(), upload_id)])?;
        let complete_sig = self.sign_request(
            "POST",
            &complete_url,
            &complete_hash,
            Some("application/xml"),
            Utc::now(),
        )?;
        let complete_resp = self
            .http
            .post(complete_url)
            .header("content-type", "application/xml")
            .header("x-amz-date", complete_sig.amz_date)
            .header("x-amz-content-sha256", complete_sig.payload_hash)
            .header("authorization", complete_sig.authorization)
            .body(complete_bytes)
            .send()
            .await
            .map_err(|e| {
                YomiriError::SyncError(format!("S3 CompleteMultipartUpload gagal: {e}"))
            })?;
        check_s3_status(complete_resp.status(), "CompleteMultipartUpload")
    }
}

#[async_trait]
impl RemoteObjectStore for S3Store {
    async fn put_object(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> YomiriResult<()> {
        let full_key = self.full_key(key)?;
        let payload_hash = sha256_hex(&bytes);
        let url = self.build_object_url(Some(&full_key), &[])?;
        let sig = self.sign_request("PUT", &url, &payload_hash, Some(content_type), Utc::now())?;

        let resp = self
            .http
            .put(url)
            .header("content-type", content_type)
            .header("x-amz-date", sig.amz_date)
            .header("x-amz-content-sha256", sig.payload_hash)
            .header("authorization", sig.authorization)
            .body(bytes)
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 PUT gagal: {e}")))?;

        check_s3_status(resp.status(), "PUT")
    }

    async fn get_object(&self, key: &str) -> YomiriResult<Vec<u8>> {
        match self.get_object_optional(key).await? {
            Some(bytes) => Ok(bytes),
            None => Err(YomiriError::NotFound(format!(
                "Objek tidak ditemukan di S3/B2: {key}"
            ))),
        }
    }

    async fn get_object_optional(&self, key: &str) -> YomiriResult<Option<Vec<u8>>> {
        let full_key = self.full_key(key)?;
        let empty_hash = sha256_hex(b"");
        let url = self.build_object_url(Some(&full_key), &[])?;
        let sig = self.sign_request("GET", &url, &empty_hash, None, Utc::now())?;

        let resp = self
            .http
            .get(url)
            .header("x-amz-date", sig.amz_date)
            .header("x-amz-content-sha256", sig.payload_hash)
            .header("authorization", sig.authorization)
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 GET gagal: {e}")))?;

        match resp.status() {
            StatusCode::NOT_FOUND => Ok(None),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
                "Kredensial S3/B2 ditolak oleh server".to_string(),
            )),
            s if s.is_success() => {
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| YomiriError::SyncError(e.to_string()))?;
                Ok(Some(bytes.to_vec()))
            }
            s => Err(YomiriError::SyncError(format!("S3 GET error ({s})"))),
        }
    }

    async fn put_file(&self, key: &str, local_path: &Path, content_type: &str) -> YomiriResult<()> {
        let full_key = self.full_key(key)?;
        let meta = fs::metadata(local_path).await?;
        let file_len = meta.len();
        if file_len > MULTIPART_CHUNK_SIZE as u64 {
            return self
                .put_multipart_file(&full_key, local_path, content_type)
                .await;
        }

        let file = fs::File::open(local_path).await?;
        let stream = futures_util::stream::unfold(file, |mut f| async move {
            let mut buf = vec![0u8; 64 * 1024];
            match f.read(&mut buf).await {
                Ok(0) | Err(_) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((Ok::<_, std::io::Error>(buf), f))
                }
            }
        });

        let url = self.build_object_url(Some(&full_key), &[])?;
        let sig = self.sign_request(
            "PUT",
            &url,
            "UNSIGNED-PAYLOAD",
            Some(content_type),
            Utc::now(),
        )?;

        let resp = self
            .http
            .put(url)
            .header("content-type", content_type)
            .header("content-length", file_len.to_string())
            .header("x-amz-date", sig.amz_date)
            .header("x-amz-content-sha256", sig.payload_hash)
            .header("authorization", sig.authorization)
            .body(Body::wrap_stream(stream))
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 PUT file gagal: {e}")))?;

        check_s3_status(resp.status(), "PUT file")
    }

    async fn get_file(&self, key: &str, local_path: &Path) -> YomiriResult<()> {
        let full_key = self.full_key(key)?;
        let url = self.build_object_url(Some(&full_key), &[])?;
        let sig = self.sign_request("GET", &url, &sha256_hex(b""), None, Utc::now())?;

        let resp = self
            .http
            .get(url)
            .header("x-amz-date", sig.amz_date)
            .header("x-amz-content-sha256", sig.payload_hash)
            .header("authorization", sig.authorization)
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 GET stream gagal: {e}")))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Err(YomiriError::NotFound(format!(
                "Berkas tidak ditemukan di S3/B2: {key}"
            )));
        }
        check_s3_status(resp.status(), "GET stream")?;

        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = local_path.with_extension(format!("dl-{}", Uuid::new_v4()));
        let mut dst = fs::File::create(&tmp).await?;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| YomiriError::SyncError(e.to_string()))?;
            dst.write_all(&chunk).await?;
        }
        dst.sync_all().await?;
        drop(dst);
        if fs::try_exists(local_path).await.unwrap_or(false) {
            let _ = fs::remove_file(local_path).await;
        }
        fs::rename(&tmp, local_path).await?;
        Ok(())
    }

    async fn delete_object(&self, key: &str) -> YomiriResult<()> {
        let full_key = self.full_key(key)?;
        let url = self.build_object_url(Some(&full_key), &[])?;
        let sig = self.sign_request("DELETE", &url, &sha256_hex(b""), None, Utc::now())?;

        let resp = self
            .http
            .delete(url)
            .header("x-amz-date", sig.amz_date)
            .header("x-amz-content-sha256", sig.payload_hash)
            .header("authorization", sig.authorization)
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("S3 DELETE gagal: {e}")))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(());
        }
        check_s3_status(resp.status(), "DELETE")
    }

    async fn list_prefix(&self, prefix: &str) -> YomiriResult<Vec<String>> {
        let clean = prefix.trim().trim_start_matches('/');
        let effective_prefix = match (self.prefix.is_empty(), clean.is_empty()) {
            (true, true) => String::new(),
            (false, true) => format!("{}/", self.prefix),
            (true, false) => clean.to_string(),
            (false, false) => format!("{}/{}", self.prefix, clean),
        };
        let strip_root = if self.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", self.prefix)
        };

        let mut out = Vec::new();
        let mut continuation: Option<String> = None;

        loop {
            let mut qp = vec![("list-type".to_string(), "2".to_string())];
            if !effective_prefix.is_empty() {
                qp.push(("prefix".to_string(), effective_prefix.clone()));
            }
            if let Some(tok) = continuation.take() {
                qp.push(("continuation-token".to_string(), tok));
            }

            let url = self.build_object_url(None, &qp)?;
            let sig = self.sign_request(
                Method::GET.as_str(),
                &url,
                &sha256_hex(b""),
                None,
                Utc::now(),
            )?;

            let resp = self
                .http
                .get(url)
                .header("x-amz-date", sig.amz_date)
                .header("x-amz-content-sha256", sig.payload_hash)
                .header("authorization", sig.authorization)
                .send()
                .await
                .map_err(|e| YomiriError::SyncError(format!("S3 ListObjectsV2 gagal: {e}")))?;
            check_s3_status(resp.status(), "ListObjectsV2")?;

            let xml = resp
                .text()
                .await
                .map_err(|e| YomiriError::SyncError(e.to_string()))?;
            let page = parse_list_v2_xml(&xml);
            for key in page.keys {
                let rel = if !strip_root.is_empty() {
                    key.strip_prefix(&strip_root).unwrap_or(&key).to_string()
                } else {
                    key
                };
                if !rel.is_empty() {
                    out.push(rel);
                }
            }

            if page.is_truncated && page.next_token.is_some() {
                continuation = page.next_token;
            } else {
                break;
            }
        }

        out.sort();
        Ok(out)
    }
}

struct SignedHeaders {
    amz_date: String,
    payload_hash: String,
    authorization: String,
}

fn check_s3_status(status: StatusCode, op: &str) -> YomiriResult<()> {
    match status {
        s if s.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
            "Kredensial S3/B2 tidak valid atau akses bucket ditolak".to_string(),
        )),
        s => Err(YomiriError::SyncError(format!("S3 {op} error ({s})"))),
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> YomiriResult<Vec<u8>> {
    let mut mac =
        HmacSha256::new_from_slice(key).map_err(|e| YomiriError::SyncError(e.to_string()))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn aws_uri_encode(input: &str, encode_slash: bool) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'~' | b'.');
        if unreserved || (!encode_slash && byte == b'/') {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn parse_xml_tag_text(xml: &str, target_tag: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut active = false;
    let mut out = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = name.split(':').next_back().unwrap_or(&name);
                if local.eq_ignore_ascii_case(target_tag) {
                    active = true;
                    out.clear();
                }
            }
            Ok(Event::Text(t)) if active => {
                if let Ok(decoded) = t.unescape() {
                    out.push_str(&decoded);
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = name.split(':').next_back().unwrap_or(&name);
                if local.eq_ignore_ascii_case(target_tag) && active {
                    return Some(out);
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

struct ListV2Page {
    keys: Vec<String>,
    is_truncated: bool,
    next_token: Option<String>,
}

fn parse_list_v2_xml(xml: &str) -> ListV2Page {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut page = ListV2Page {
        keys: Vec::new(),
        is_truncated: false,
        next_token: None,
    };
    let mut current_tag = String::new();
    let mut in_contents = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = name.split(':').next_back().unwrap_or(&name).to_string();
                if local.eq_ignore_ascii_case("Contents") {
                    in_contents = true;
                }
                current_tag = local;
            }
            Ok(Event::Text(t)) => {
                if let Ok(decoded) = t.unescape() {
                    let val = decoded.trim();
                    if in_contents && current_tag.eq_ignore_ascii_case("Key") && !val.is_empty() {
                        page.keys.push(val.to_string());
                    } else if current_tag.eq_ignore_ascii_case("IsTruncated") {
                        page.is_truncated = val.eq_ignore_ascii_case("true");
                    } else if current_tag.eq_ignore_ascii_case("NextContinuationToken")
                        && !val.is_empty()
                    {
                        page.next_token = Some(val.to_string());
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = name.split(':').next_back().unwrap_or(&name);
                if local.eq_ignore_ascii_case("Contents") {
                    in_contents = false;
                }
                current_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backblaze_accepts_a_bare_host_and_signs_with_its_region() {
        let store = |host: &str, region: &str| {
            S3Store::new(host, region, "yomiri-books", "id", "secret", "", true)
        };
        let host = "s3.us-west-004.backblazeb2.com";
        let direct = store(host, "auto").unwrap();
        assert_eq!(direct.region, "us-west-004");
        assert_eq!(direct.endpoint.scheme(), "https");
        assert!(store(host, "eu-central-003").is_err());
        assert!(store(&format!("http://{host}"), "auto").is_err());
        assert_eq!(
            store("http://localhost:9000", "custom").unwrap().region,
            "custom"
        );
    }
}
