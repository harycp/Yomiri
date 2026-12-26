//! Gateway-presigned Backblaze B2 & signed Cloudinary cover transfer helpers.

use std::{path::Path, time::Duration};

use futures_util::StreamExt;
use reqwest::{Body, Client, StatusCode};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
};
use uuid::Uuid;
use yomiri_models::{YomiriError, YomiriResult};
use yomiri_services::YomiriApiClient;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

fn build_http_client() -> YomiriResult<Client> {
    Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent("yomiri-desktop/0.1 GatewayTransfer")
        .build()
        .map_err(|e| YomiriError::SyncError(e.to_string()))
}

/// Requests a presigned PUT URL from `yomiri-server` and streams the local book file straight to B2.
/// Returns the persisted `object_key`.
pub async fn upload_book_via_gateway(
    api: &YomiriApiClient,
    access_token: &str,
    book_id: &str,
    extension: &str,
    local_path: &Path,
) -> YomiriResult<String> {
    let presign = api
        .request_b2_presign_upload(access_token, book_id, extension)
        .await?;

    let file = fs::File::open(local_path).await?;
    let file_len = file.metadata().await?.len();
    let stream = futures_util::stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
        match f.read(&mut buf).await {
            Ok(0) | Err(_) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, std::io::Error>(buf), f))
            }
        }
    });

    let client = build_http_client()?;
    let resp = client
        .put(&presign.url)
        .header("content-type", "application/octet-stream")
        .header("content-length", file_len.to_string())
        .body(Body::wrap_stream(stream))
        .send()
        .await
        .map_err(|e| {
            YomiriError::SyncError(format!(
                "Unggah buku ke Backblaze B2 gagal: {}",
                e.without_url()
            ))
        })?;

    if !resp.status().is_success() {
        return Err(YomiriError::SyncError(format!(
            "B2 presigned PUT error ({})",
            resp.status()
        )));
    }

    Ok(presign.object_key)
}

/// Requests a presigned GET URL from `yomiri-server` and streams the book binary to `.tmp` then target.
pub async fn download_book_via_gateway(
    api: &YomiriApiClient,
    access_token: &str,
    book_id: &str,
    remote_object_key: Option<&str>,
    extension: Option<&str>,
    local_path: &Path,
) -> YomiriResult<()> {
    let presign = api
        .request_b2_presign_download(access_token, book_id, remote_object_key, extension)
        .await?;

    let client = build_http_client()?;
    let resp = client.get(&presign.url).send().await.map_err(|e| {
        YomiriError::SyncError(format!(
            "Unduh buku dari Backblaze B2 gagal: {}",
            e.without_url()
        ))
    })?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Err(YomiriError::NotFound(format!(
            "Berkas buku belum tersedia di Backblaze B2: {book_id}"
        )));
    }
    if !resp.status().is_success() {
        return Err(YomiriError::SyncError(format!(
            "B2 presigned GET error ({})",
            resp.status()
        )));
    }

    if let Some(parent) = local_path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let tmp = local_path.with_extension(format!("dl-{}", Uuid::new_v4()));
    let mut dst = fs::File::create(&tmp).await?;
    let mut byte_stream = resp.bytes_stream();
    while let Some(chunk_res) = byte_stream.next().await {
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

/// Uploads a local book cover directly to Cloudinary using a server-issued signature,
/// returning `(secure_url, public_id)` when Cloudinary is configured on the gateway.
pub async fn upload_cover_via_cloudinary(
    api: &YomiriApiClient,
    access_token: &str,
    book_id: &str,
    cover_path: &Path,
) -> YomiriResult<(String, String)> {
    let sig = api
        .request_cover_upload_signature(access_token, book_id)
        .await?;
    let bytes = fs::read(cover_path).await?;
    if bytes.len() > sig.max_bytes as usize {
        return Err(YomiriError::ValidationError(
            "Ukuran gambar sampul melebihi batas server".to_string(),
        ));
    }

    let file_name = cover_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cover.jpg")
        .to_string();

    let form = reqwest::multipart::Form::new()
        .text("api_key", sig.api_key.clone())
        .text("timestamp", sig.timestamp.to_string())
        .text("allowed_formats", sig.allowed_formats.clone())
        .text("folder", sig.folder.clone())
        .text("public_id", sig.public_id.clone())
        .text("signature", sig.signature.clone())
        .part(
            "file",
            reqwest::multipart::Part::bytes(bytes).file_name(file_name),
        );

    let client = build_http_client()?;
    let resp = client
        .post(&sig.upload_url)
        .multipart(form)
        .send()
        .await
        .map_err(|e| YomiriError::SyncError(format!("Unggah sampul Cloudinary gagal: {e}")))?;

    if !resp.status().is_success() {
        return Err(YomiriError::SyncError(format!(
            "Cloudinary upload error ({})",
            resp.status()
        )));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::SyncError(e.to_string()))?;
    let secure_url = json
        .get("secure_url")
        .or_else(|| json.get("url"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| YomiriError::SyncError("Respons Cloudinary tanpa secure_url".into()))?
        .to_string();
    let public_id = json
        .get("public_id")
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string)
        .unwrap_or(sig.public_id);

    Ok((secure_url, public_id))
}
