//! KOReader Progress Sync (`kosync` v1) HTTP client & coordinate mapper.
//!
//! Protocol details:
//! - Default server: `https://sync.koreader.rocks`
//! - Headers: `Accept: application/vnd.koreader.v1+json`, `x-auth-user`, `x-auth-key` (`md5(raw_password)` lowercase hex)
//! - Handles `200 {}` (empty JSON object) cleanly as `None` (no remote progress yet)
//! - Converts `yomiri` `0.0..=100.0` percentage <-> KOReader `0.0..=1.0` percentage
//! - Converts `yomiri` `(chapter_index, xpath)` <-> KOReader CREngine XPointer `/body/DocFragment[N]/body/.../text().0`

use std::time::Duration;

use yomiri_models::{YomiriError, YomiriResult, LayoutMode};
use md5::{Digest, Md5};
use reqwest::Client;
use serde::{Deserialize, Serialize};

const KOSYNC_ACCEPT: &str = "application/vnd.koreader.v1+json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KosyncProgress {
    pub document: String,
    pub percentage: f64,
    pub progress: String,
    pub device: String,
    pub device_id: String,
    #[serde(default)]
    pub timestamp: i64,
}

#[derive(Debug, Serialize)]
struct RegisterBody<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Debug, Serialize)]
struct PushProgressBody<'a> {
    document: &'a str,
    progress: &'a str,
    percentage: f64,
    device: &'a str,
    device_id: &'a str,
}

#[derive(Debug, Deserialize)]
struct PushProgressResp {
    #[serde(default)]
    timestamp: i64,
}

/// Computes KOReader's exact `x-auth-key`: lowercase 32-char hex MD5 of the raw password (untrimmed).
#[must_use]
pub fn hash_kosync_password(raw_password: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(raw_password.as_bytes());
    hex::encode(hasher.finalize())
}

/// Normalizes a KOReader sync server URL (prepends `https://` if missing, strips trailing `/`).
pub fn normalize_kosync_server(raw: &str) -> YomiriResult<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let with_scheme = if trimmed.is_empty() {
        "https://sync.koreader.rocks".to_string()
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).map_err(|_| {
        YomiriError::ValidationError("Alamat server sinkron tidak valid.".to_string())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(YomiriError::ValidationError(
            "Alamat server harus memakai http:// atau https://.".to_string(),
        ));
    }
    Ok(with_scheme)
}

fn build_client() -> YomiriResult<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| YomiriError::ServiceError(e.to_string()))
}

/// Registers a new account on a KOReader sync server (`POST /users/create`).
pub async fn kosync_register(
    server_url: &str,
    username: &str,
    auth_key_hex: &str,
) -> YomiriResult<()> {
    let base = normalize_kosync_server(server_url)?;
    let user = username.trim();
    if user.is_empty() || auth_key_hex.len() != 32 {
        return Err(YomiriError::ValidationError(
            "Nama pengguna dan kata sandi wajib diisi.".to_string(),
        ));
    }
    let client = build_client()?;
    let resp = client
        .post(format!("{base}/users/create"))
        .header("Accept", KOSYNC_ACCEPT)
        .json(&RegisterBody {
            username: user,
            password: auth_key_hex,
        })
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(format!("Gagal menghubungi server: {e}")))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    if code == 402 || code == 409 || body.contains("2002") {
        return Err(YomiriError::ValidationError(
            "Nama pengguna sudah terdaftar di server ini.".to_string(),
        ));
    }
    Err(YomiriError::ServiceError(format!(
        "Pendaftaran ditolak server (kode {code})."
    )))
}

/// Verifies credentials against `GET /users/auth`.
pub async fn kosync_verify_auth(
    server_url: &str,
    username: &str,
    auth_key_hex: &str,
) -> YomiriResult<()> {
    let base = normalize_kosync_server(server_url)?;
    let user = username.trim();
    if user.is_empty() || auth_key_hex.len() != 32 {
        return Err(YomiriError::ValidationError(
            "Nama pengguna dan kata sandi wajib diisi.".to_string(),
        ));
    }
    let client = build_client()?;
    let resp = client
        .get(format!("{base}/users/auth"))
        .header("Accept", KOSYNC_ACCEPT)
        .header("x-auth-user", user)
        .header("x-auth-key", auth_key_hex)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(format!("Gagal menghubungi server: {e}")))?;

    if resp.status().is_success() {
        return Ok(());
    }
    if resp.status().as_u16() == 401 {
        return Err(YomiriError::Unauthorized(
            "Nama pengguna atau kata sandi salah.".to_string(),
        ));
    }
    Err(YomiriError::ServiceError(format!(
        "Verifikasi gagal (kode {}).",
        resp.status().as_u16()
    )))
}

/// Pulls remote progress for a book's `partial_md5` (`GET /syncs/progress/:document`).
/// Returns `Ok(None)` when the server responds with `200 {}`, `204`, or `404`.
pub async fn kosync_pull_progress(
    server_url: &str,
    username: &str,
    auth_key_hex: &str,
    partial_md5: &str,
) -> YomiriResult<Option<KosyncProgress>> {
    let base = normalize_kosync_server(server_url)?;
    let doc_hash = partial_md5.trim().to_ascii_lowercase();
    if doc_hash.len() != 32 {
        return Ok(None);
    }
    let client = build_client()?;
    let resp = client
        .get(format!("{base}/syncs/progress/{doc_hash}"))
        .header("Accept", KOSYNC_ACCEPT)
        .header("x-auth-user", username.trim())
        .header("x-auth-key", auth_key_hex)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(format!("Gagal mengambil progres: {e}")))?;

    let status = resp.status().as_u16();
    if status == 404 || status == 204 {
        return Ok(None);
    }
    if status == 401 {
        return Err(YomiriError::Unauthorized(
            "Sesi KOReader ditolak — periksa kata sandi Anda.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal mengambil progres (kode {status})."
        )));
    }

    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::ParseError(e.to_string()))?;
    // sync.koreader.rocks returns `200 {}` when a document has never been synced
    let Some(obj) = val.as_object() else {
        return Ok(None);
    };
    if obj.is_empty() || obj.get("progress").and_then(|v| v.as_str()).is_none() {
        return Ok(None);
    }
    let parsed: KosyncProgress =
        serde_json::from_value(val).map_err(|e| YomiriError::ParseError(e.to_string()))?;
    Ok(Some(parsed))
}

/// Pushes local reading progress to `PUT /syncs/progress` and returns the server's stamped Unix timestamp.
pub async fn kosync_push_progress(
    server_url: &str,
    username: &str,
    auth_key_hex: &str,
    progress: &KosyncProgress,
) -> YomiriResult<i64> {
    let base = normalize_kosync_server(server_url)?;
    let client = build_client()?;
    let resp = client
        .put(format!("{base}/syncs/progress"))
        .header("Accept", KOSYNC_ACCEPT)
        .header("x-auth-user", username.trim())
        .header("x-auth-key", auth_key_hex)
        .json(&PushProgressBody {
            document: &progress.document,
            progress: &progress.progress,
            percentage: progress.percentage.clamp(0.0, 1.0),
            device: &progress.device,
            device_id: &progress.device_id,
        })
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(format!("Gagal mengirim progres: {e}")))?;

    if resp.status().as_u16() == 401 {
        return Err(YomiriError::Unauthorized(
            "Sesi KOReader ditolak — periksa kata sandi Anda.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal mengirim progres (kode {}).",
            resp.status().as_u16()
        )));
    }
    let parsed: PushProgressResp = resp
        .json()
        .await
        .unwrap_or(PushProgressResp { timestamp: 0 });
    Ok(parsed.timestamp)
}

/// Converts `yomiri` `0.0..=100.0` percentage to KOReader `0.0..=1.0`.
#[must_use]
pub fn yomiri_pct_to_kosync(pct_0_100: f64) -> f64 {
    (pct_0_100 / 100.0).clamp(0.0, 1.0)
}

/// Converts KOReader `0.0..=1.0` percentage to `yomiri` `0.0..=100.0` (with guard for clients sending `0..100`).
#[must_use]
pub fn kosync_pct_to_yomiri(remote: f64) -> f64 {
    if !remote.is_finite() {
        return 0.0;
    }
    if remote <= 1.0 {
        (remote * 100.0).clamp(0.0, 100.0)
    } else {
        remote.clamp(0.0, 100.0)
    }
}

/// Builds a KOReader `progress` pointer from `yomiri` reading location.
#[must_use]
pub fn format_kosync_progress_pointer(
    layout: LayoutMode,
    chapter_index: i32,
    page: i32,
    xpath: Option<&str>,
) -> String {
    if layout == LayoutMode::Fixed {
        return page.max(1).to_string();
    }
    let frag_idx = chapter_index.max(0) + 1;
    let body_tail = xpath
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.trim_start_matches("/root")
                .trim_start_matches("/body")
                .trim_start_matches('/')
        })
        .unwrap_or("");
    if body_tail.is_empty() {
        format!("/body/DocFragment[{frag_idx}]/body/p[1]/text().0")
    } else {
        format!("/body/DocFragment[{frag_idx}]/body/{body_tail}/text().0")
    }
}

/// Parses a KOReader `progress` pointer back into `(chapter_index, page, xpath)`.
#[must_use]
pub fn parse_kosync_progress_pointer(
    layout: LayoutMode,
    raw_progress: &str,
    percentage_0_100: f64,
    total_sections: usize,
) -> (i32, i32, Option<String>) {
    let trimmed = raw_progress.trim();
    if layout == LayoutMode::Fixed {
        if let Ok(p) = trimmed.parse::<i32>() {
            let page = p.max(1);
            return (page - 1, page, None);
        }
        let est = ((percentage_0_100 / 100.0) * (total_sections.max(1) as f64)).round() as i32;
        let page = est.clamp(1, total_sections.max(1) as i32);
        return (page - 1, page, None);
    }

    // Reflowable CREngine XPointer: /body/DocFragment[N]/body/<rest>/text().0
    if let Some(after_frag) = trimmed.strip_prefix("/body/DocFragment[")
        && let Some((num_str, rest)) = after_frag.split_once(']')
        && let Ok(one_based) = num_str.parse::<i32>()
    {
        let chapter_idx = (one_based - 1).max(0);
        let without_text = rest
            .split("/text()")
            .next()
            .unwrap_or(rest)
            .trim_start_matches("/body")
            .trim_start_matches('/');
        let xpath = if without_text.is_empty() {
            None
        } else {
            Some(format!("/root/{without_text}"))
        };
        return (chapter_idx, 1, xpath);
    }

    // Fallback: map percentage proportionally across chapters
    let max_idx = total_sections.saturating_sub(1) as f64;
    let est_chapter = ((percentage_0_100 / 100.0) * max_idx).round() as i32;
    (est_chapter.max(0), 1, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_kosync_percentage_and_xpointer_coordinates() {
        assert!((yomiri_pct_to_kosync(42.5) - 0.425).abs() < 1e-6);
        assert!((kosync_pct_to_yomiri(0.425) - 42.5).abs() < 1e-6);
        assert!((kosync_pct_to_yomiri(42.5) - 42.5).abs() < 1e-6);

        let ptr =
            format_kosync_progress_pointer(LayoutMode::Reflowable, 4, 1, Some("/root/div[2]/p[7]"));
        assert_eq!(ptr, "/body/DocFragment[5]/body/div[2]/p[7]/text().0");
        let (ch, page, xp) = parse_kosync_progress_pointer(LayoutMode::Reflowable, &ptr, 40.0, 12);
        assert_eq!(ch, 4);
        assert_eq!(page, 1);
        assert_eq!(xp.as_deref(), Some("/root/div[2]/p[7]"));

        let pdf_ptr = format_kosync_progress_pointer(LayoutMode::Fixed, 14, 15, None);
        assert_eq!(pdf_ptr, "15");
        let (ch2, page2, xp2) =
            parse_kosync_progress_pointer(LayoutMode::Fixed, &pdf_ptr, 30.0, 50);
        assert_eq!(ch2, 14);
        assert_eq!(page2, 15);
        assert!(xp2.is_none());
    }
}
