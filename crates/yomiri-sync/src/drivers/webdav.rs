//! WebDAV object store driver (Nextcloud, Koofr, TeraCloud, Synology, Nginx/Apache DAV)
//! supporting recursive MKCOL, strict `quick-xml` PROPFIND parsing, & streaming file transfers.

use std::{collections::HashSet, path::Path, time::Duration};

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use futures_util::{StreamExt, stream};
use yomiri_models::{YomiriError, YomiriResult};
use quick_xml::{Reader, events::Event};
use reqwest::{Body, Client, Method, StatusCode, Url};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
};
use uuid::Uuid;

use super::{RemoteObjectStore, sanitize_relative_key};

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct WebDavStore {
    http: Client,
    base_url: Url,
    root_segments: Vec<String>,
    auth_header: Option<String>,
}

impl WebDavStore {
    pub fn new(
        base_url: &str,
        username: &str,
        password: &str,
        root_path: &str,
    ) -> YomiriResult<Self> {
        let trimmed_url = base_url.trim().trim_end_matches('/');
        if trimmed_url.is_empty() {
            return Err(YomiriError::ValidationError(
                "URL server WebDAV wajib diisi".to_string(),
            ));
        }
        let parsed = Url::parse(trimmed_url)
            .map_err(|e| YomiriError::ValidationError(format!("URL WebDAV tidak valid: {e}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(YomiriError::ValidationError(
                "URL WebDAV harus menggunakan http:// atau https://".to_string(),
            ));
        }

        let root_segments: Vec<String> = root_path
            .trim()
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .map(ToString::to_string)
            .collect();

        let auth_header = if !username.trim().is_empty() || !password.is_empty() {
            let token = BASE64_STANDARD.encode(format!("{}:{}", username.trim(), password));
            Some(format!("Basic {token}"))
        } else {
            None
        };

        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .user_agent("yomiri-desktop/0.1 WebDAV")
            .build()
            .map_err(|e| YomiriError::SyncError(e.to_string()))?;

        Ok(Self {
            http,
            base_url: parsed,
            root_segments,
            auth_header,
        })
    }

    fn url_for_segments(&self, segments: &[String], trailing_slash: bool) -> YomiriResult<Url> {
        let mut url = self.base_url.clone();
        {
            let mut segs = url
                .path_segments_mut()
                .map_err(|()| YomiriError::ValidationError("URL WebDAV tidak valid".to_string()))?;
            segs.pop_if_empty();
            for s in &self.root_segments {
                segs.push(s);
            }
            for s in segments {
                segs.push(s);
            }
            if trailing_slash {
                segs.push("");
            }
        }
        Ok(url)
    }

    fn root_path_prefix(&self) -> String {
        let mut path = self.base_url.path().trim_end_matches('/').to_string();
        for seg in &self.root_segments {
            path.push('/');
            path.push_str(seg);
        }
        if path.is_empty() {
            "/".to_string()
        } else {
            path
        }
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.auth_header {
            Some(hdr) => req.header("authorization", hdr),
            None => req,
        }
    }

    async fn ensure_dir_chain(&self, dir_segments: &[String]) -> YomiriResult<()> {
        let mut current = Vec::new();
        // Ensure root_segments exist first, then sub-directories of key
        if !self.root_segments.is_empty() {
            let root_url = self.url_for_segments(&[], true)?;
            self.mkcol(&root_url).await?;
        }
        for seg in dir_segments {
            current.push(seg.clone());
            let url = self.url_for_segments(&current, true)?;
            self.mkcol(&url).await?;
        }
        Ok(())
    }

    async fn mkcol(&self, url: &Url) -> YomiriResult<()> {
        let method = Method::from_bytes(b"MKCOL")
            .map_err(|e| YomiriError::SyncError(format!("Method MKCOL invalid: {e}")))?;
        let resp = self
            .apply_auth(self.http.request(method, url.clone()))
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("MKCOL gagal: {e}")))?;

        match resp.status() {
            StatusCode::CREATED
            | StatusCode::OK
            | StatusCode::NO_CONTENT
            | StatusCode::METHOD_NOT_ALLOWED
            | StatusCode::MOVED_PERMANENTLY
            | StatusCode::CONFLICT => Ok(()),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
                "Autentikasi WebDAV ditolak (periksa username/password)".to_string(),
            )),
            status => Err(YomiriError::SyncError(format!(
                "WebDAV MKCOL error ({status}) pada {url}"
            ))),
        }
    }

    async fn propfind_dir(&self, segments: &[String]) -> YomiriResult<Vec<PropfindItem>> {
        let url = self.url_for_segments(segments, true)?;
        let method = Method::from_bytes(b"PROPFIND")
            .map_err(|e| YomiriError::SyncError(format!("Method PROPFIND invalid: {e}")))?;
        let xml_body = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:">
  <D:prop>
    <D:resourcetype/>
    <D:getetag/>
  </D:prop>
</D:propfind>"#;

        let resp = self
            .apply_auth(
                self.http
                    .request(method, url.clone())
                    .header("depth", "1")
                    .header("content-type", "application/xml; charset=utf-8")
                    .body(xml_body),
            )
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV PROPFIND gagal: {e}")))?;

        match resp.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                return Err(YomiriError::Unauthorized(
                    "Autentikasi WebDAV ditolak saat PROPFIND".to_string(),
                ));
            }
            StatusCode::NOT_FOUND => return Ok(Vec::new()),
            s if !s.is_success() && s != StatusCode::MULTI_STATUS => {
                return Err(YomiriError::SyncError(format!(
                    "WebDAV PROPFIND gagal ({s})"
                )));
            }
            _ => {}
        }

        let xml_text = resp
            .text()
            .await
            .map_err(|e| YomiriError::SyncError(e.to_string()))?;
        Ok(parse_propfind_xml(&xml_text))
    }
}

#[async_trait]
impl RemoteObjectStore for WebDavStore {
    async fn put_object(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> YomiriResult<()> {
        let segments = sanitize_relative_key(key)?;
        if segments.len() > 1 {
            self.ensure_dir_chain(&segments[..segments.len() - 1])
                .await?;
        } else if !self.root_segments.is_empty() {
            self.ensure_dir_chain(&[]).await?;
        }

        let url = self.url_for_segments(&segments, false)?;
        let resp = self
            .apply_auth(
                self.http
                    .put(url.clone())
                    .header("content-type", content_type)
                    .body(bytes),
            )
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV PUT gagal: {e}")))?;

        map_write_status(resp.status(), "PUT")
    }

    async fn get_object(&self, key: &str) -> YomiriResult<Vec<u8>> {
        match self.get_object_optional(key).await? {
            Some(bytes) => Ok(bytes),
            None => Err(YomiriError::NotFound(format!(
                "Objek tidak ditemukan di WebDAV: {key}"
            ))),
        }
    }

    async fn get_object_optional(&self, key: &str) -> YomiriResult<Option<Vec<u8>>> {
        let segments = sanitize_relative_key(key)?;
        let url = self.url_for_segments(&segments, false)?;
        let resp = self
            .apply_auth(self.http.get(url))
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV GET gagal: {e}")))?;

        match resp.status() {
            StatusCode::NOT_FOUND => Ok(None),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
                "Autentikasi WebDAV kedaluwarsa atau ditolak".to_string(),
            )),
            s if s.is_success() => {
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| YomiriError::SyncError(e.to_string()))?;
                Ok(Some(bytes.to_vec()))
            }
            s => Err(YomiriError::SyncError(format!("WebDAV GET error ({s})"))),
        }
    }

    async fn put_file(&self, key: &str, local_path: &Path, content_type: &str) -> YomiriResult<()> {
        let segments = sanitize_relative_key(key)?;
        if segments.len() > 1 {
            self.ensure_dir_chain(&segments[..segments.len() - 1])
                .await?;
        } else if !self.root_segments.is_empty() {
            self.ensure_dir_chain(&[]).await?;
        }

        let file = fs::File::open(local_path).await?;
        let file_len = file.metadata().await?.len();
        let stream = stream::unfold(file, |mut f| async move {
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            match f.read(&mut buf).await {
                Ok(0) | Err(_) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((Ok::<_, std::io::Error>(buf), f))
                }
            }
        });

        let url = self.url_for_segments(&segments, false)?;
        let resp = self
            .apply_auth(
                self.http
                    .put(url)
                    .header("content-type", content_type)
                    .header("content-length", file_len.to_string())
                    .body(Body::wrap_stream(stream)),
            )
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV PUT stream gagal: {e}")))?;

        map_write_status(resp.status(), "PUT stream")
    }

    async fn get_file(&self, key: &str, local_path: &Path) -> YomiriResult<()> {
        let segments = sanitize_relative_key(key)?;
        let url = self.url_for_segments(&segments, false)?;
        let resp = self
            .apply_auth(self.http.get(url))
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV GET stream gagal: {e}")))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Err(YomiriError::NotFound(format!(
                "Berkas WebDAV tidak ditemukan: {key}"
            )));
        }
        if matches!(
            resp.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            return Err(YomiriError::Unauthorized(
                "Autentikasi WebDAV ditolak saat mengunduh".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(YomiriError::SyncError(format!(
                "WebDAV GET stream error ({})",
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

    async fn delete_object(&self, key: &str) -> YomiriResult<()> {
        let segments = sanitize_relative_key(key)?;
        let url = self.url_for_segments(&segments, false)?;
        let resp = self
            .apply_auth(self.http.delete(url))
            .send()
            .await
            .map_err(|e| YomiriError::SyncError(format!("WebDAV DELETE gagal: {e}")))?;

        match resp.status() {
            StatusCode::NO_CONTENT
            | StatusCode::OK
            | StatusCode::ACCEPTED
            | StatusCode::NOT_FOUND => Ok(()),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
                "Autentikasi WebDAV ditolak saat menghapus".to_string(),
            )),
            s => Err(YomiriError::SyncError(format!("WebDAV DELETE error ({s})"))),
        }
    }

    async fn list_prefix(&self, prefix: &str) -> YomiriResult<Vec<String>> {
        let start_segments = if prefix.trim().trim_matches('/').is_empty() {
            Vec::new()
        } else {
            sanitize_relative_key(prefix)?
        };
        let root_prefix = self.root_path_prefix();
        let mut keys = Vec::new();
        let mut visited_dirs: HashSet<Vec<String>> = HashSet::new();
        let mut stack = vec![start_segments];

        while let Some(dir_segs) = stack.pop() {
            if !visited_dirs.insert(dir_segs.clone()) {
                continue;
            }
            let current_rel = dir_segs.join("/");
            let items = self.propfind_dir(&dir_segs).await?;
            for item in items {
                let Some(rel_key) = extract_relative_key(&item.href, &root_prefix) else {
                    continue;
                };
                if rel_key.is_empty() || rel_key == current_rel {
                    continue;
                }
                if item.is_collection {
                    if let Ok(sub_segs) = sanitize_relative_key(&rel_key) {
                        stack.push(sub_segs);
                    }
                } else {
                    keys.push(rel_key);
                }
            }
        }

        keys.sort();
        keys.dedup();
        Ok(keys)
    }
}

fn map_write_status(status: StatusCode, op: &str) -> YomiriResult<()> {
    match status {
        StatusCode::CREATED | StatusCode::OK | StatusCode::NO_CONTENT => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(YomiriError::Unauthorized(
            "Autentikasi WebDAV ditolak saat menulis berkas".to_string(),
        )),
        s => Err(YomiriError::SyncError(format!("WebDAV {op} error ({s})"))),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PropfindItem {
    pub href: String,
    pub is_collection: bool,
}

pub(crate) fn parse_propfind_xml(xml: &str) -> Vec<PropfindItem> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut items = Vec::new();
    let mut in_response = false;
    let mut in_href = false;
    let mut in_resourcetype = false;
    let mut cur_href = String::new();
    let mut cur_is_collection = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = local_xml_name(&name);
                if local.eq_ignore_ascii_case("response") {
                    in_response = true;
                    cur_href.clear();
                    cur_is_collection = false;
                } else if in_response && local.eq_ignore_ascii_case("href") {
                    in_href = true;
                } else if in_response && local.eq_ignore_ascii_case("resourcetype") {
                    in_resourcetype = true;
                } else if in_resourcetype && local.eq_ignore_ascii_case("collection") {
                    cur_is_collection = true;
                }
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = local_xml_name(&name);
                if in_resourcetype && local.eq_ignore_ascii_case("collection") {
                    cur_is_collection = true;
                }
            }
            Ok(Event::Text(t)) => {
                if in_href && let Ok(decoded) = t.unescape() {
                    cur_href.push_str(&decoded);
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let local = local_xml_name(&name);
                if local.eq_ignore_ascii_case("href") {
                    in_href = false;
                } else if local.eq_ignore_ascii_case("resourcetype") {
                    in_resourcetype = false;
                } else if local.eq_ignore_ascii_case("response") {
                    in_response = false;
                    if !cur_href.trim().is_empty() {
                        items.push(PropfindItem {
                            href: cur_href.trim().to_string(),
                            is_collection: cur_is_collection,
                        });
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    items
}

fn local_xml_name(qname: &str) -> &str {
    qname.split(':').next_back().unwrap_or(qname)
}

fn extract_relative_key(href: &str, root_prefix: &str) -> Option<String> {
    let raw_path = if href.starts_with("http://") || href.starts_with("https://") {
        Url::parse(href).ok().map(|u| u.path().to_string())?
    } else {
        href.to_string()
    };

    let decoded_path = percent_decode(&raw_path);
    let clean_path = decoded_path.trim_end_matches('/');
    let clean_root = root_prefix.trim_end_matches('/');

    let rel = if clean_root == "/" || clean_root.is_empty() {
        clean_path.trim_start_matches('/')
    } else if clean_path == clean_root {
        ""
    } else {
        clean_path.strip_prefix(&format!("{clean_root}/"))?
    };

    Some(rel.trim_matches('/').to_string())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
