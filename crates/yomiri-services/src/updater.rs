//! Download only published assets of the official repository. Never execute an installer.
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;
use yomiri_models::UpdateCheckResult;

const REPO: &str = "harycp/Yomiri";
const MAX_BYTES: u64 = 96 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    published_at: Option<String>,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    state: String,
}

fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .user_agent(concat!("Yomiri/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let host = attempt.url().host_str().unwrap_or_default();
            if attempt.previous().len() < 5
                && attempt.url().scheme() == "https"
                && (host == "github.com" || host.ends_with(".githubusercontent.com"))
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| "Tidak dapat memulai pembaruan.".into())
}
async fn request(client: &Client, url: String, timeout: u64) -> Result<Response, String> {
    let response = client
        .get(url)
        .timeout(Duration::from_secs(timeout))
        .send()
        .await
        .map_err(|_| "GitHub tidak dapat dijangkau. Periksa koneksi Anda.")?;
    if !response.status().is_success() {
        return Err(format!(
            "GitHub mengembalikan status {}.",
            response.status()
        ));
    }
    Ok(response)
}

async fn release(include_pre: bool) -> Result<(Release, Version), String> {
    let client = client()?;
    let response = request(
        &client,
        format!("https://api.github.com/repos/{REPO}/releases?per_page=20"),
        20,
    )
    .await?;
    let releases: Vec<Release> = response
        .json()
        .await
        .map_err(|_| "Daftar rilis tidak valid.")?;
    select(releases, include_pre).ok_or_else(|| "Belum ada rilis untuk kanal ini.".into())
}
fn select(list: Vec<Release>, pre: bool) -> Option<(Release, Version)> {
    list.into_iter()
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            (!r.draft && (pre || (!r.prerelease && v.pre.is_empty()))).then_some((r, v))
        })
        .max_by(|a, b| a.1.cmp_precedence(&b.1))
}
fn newer(v: &Version, current: &str) -> bool {
    Version::parse(current).is_ok_and(|old| v.cmp_precedence(&old).is_gt())
}
pub async fn check_github_updates(current: &str, pre: bool) -> Result<UpdateCheckResult, String> {
    let (r, v) = release(pre).await?;
    Ok(UpdateCheckResult {
        current_version: current.into(),
        latest_version: v.to_string(),
        has_update: newer(&v, current),
        release_name: r.name.unwrap_or_else(|| r.tag_name.clone()),
        release_notes: r.body.unwrap_or_default(),
        release_url: format!("https://github.com/{REPO}/releases/tag/{}", r.tag_name),
        published_at: r.published_at,
        is_prerelease: r.prerelease,
        download_sizes: r
            .assets
            .iter()
            .filter(|a| a.expected_digest().is_ok())
            .map(|a| (a.name.clone(), a.size))
            .collect(),
        downloads: r
            .assets
            .iter()
            .filter(|a| a.expected_digest().is_ok())
            .map(|a| a.name.clone())
            .collect(),
    })
}
impl Asset {
    fn check_budget(&self, budget: Option<u64>) -> Result<(), String> {
        if budget.is_some_and(|max| self.size > max) {
            return Err("Ruang tidak cukup untuk pembaruan.".into());
        }
        Ok(())
    }

    fn expected_digest(&self) -> Result<&str, String> {
        self.digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| {
                self.state == "uploaded"
                    && (1..=MAX_BYTES).contains(&self.size)
                    && s.len() == 64
                    && s.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or_else(|| "Ukuran atau SHA-256 unduhan tidak valid.".into())
    }
    fn verify(&self, size: u64, hash: Sha256) -> Result<[u8; 32], String> {
        let digest: [u8; 32] = hash.finalize().into();
        if self.size != size || !hex::encode(digest).eq_ignore_ascii_case(self.expected_digest()?) {
            return Err("Verifikasi SHA-256 gagal. Berkas tidak disimpan.".into());
        }
        Ok(digest)
    }
}
pub fn installer_name(version: &str, ext: &str) -> Result<String, String> {
    let v = Version::parse(version).map_err(|_| "Versi tidak valid.")?;
    match ext {
        "exe" if cfg!(all(target_os = "windows", target_arch = "x86_64")) => {
            Ok(format!("Yomiri_{v}_x64-setup.exe"))
        }
        "msi" if cfg!(all(target_os = "windows", target_arch = "x86_64")) => {
            Ok(format!("Yomiri_{v}_x64.msi"))
        }
        "apk" if cfg!(all(target_os = "android", target_arch = "aarch64")) => {
            Ok(format!("Yomiri_{v}_arm64.apk"))
        }
        _ => Err("Paket tidak tersedia untuk perangkat ini.".into()),
    }
}

/// Metadata used to restore a Tauri update from an already verified download.
/// The installer name and signature address are derived here, never supplied by a WebView.
pub async fn windows_manifest(
    current: &str,
    version: &str,
    ext: &str,
    pre: bool,
) -> Result<serde_json::Value, String> {
    if !matches!(ext, "exe" | "msi") {
        return Err("unsupported".into());
    }
    let name = installer_name(version, ext)?;
    let (r, v) = release(pre).await?;
    if !newer(&v, current) || v.to_string() != version {
        return Err("release_changed".into());
    }
    let sig = format!("{name}.sig");
    let asset = r
        .assets
        .iter()
        .find(|a| a.name == sig && a.size <= 8192)
        .ok_or("signature_missing")?;
    asset.expected_digest()?;
    let url = format!("https://github.com/{REPO}/releases/download/v{v}/{name}");
    let mut response = request(&client()?, format!("{url}.sig"), 30).await?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "signature_invalid")? {
        if data.len() + chunk.len() > asset.size as usize {
            return Err("signature_invalid".into());
        }
        data.extend_from_slice(&chunk);
    }
    asset.verify(data.len() as u64, Sha256::new().chain_update(&data))?;
    let signature = std::str::from_utf8(&data)
        .map_err(|_| "signature_invalid")?
        .trim();
    Ok(serde_json::json!({"version":version,"url":url,"signature":signature}))
}

/// Digest of the verified stream, retained for revalidation at installation time.
pub struct VerifiedDownload {
    pub size: u64,
    pub digest: [u8; 32],
}

pub async fn download(
    current: &str,
    version: &str,
    ext: &str,
    pre: bool,
    sink: &mut impl std::io::Write,
    budget: Option<u64>,
    progress: impl Fn(u64),
) -> Result<VerifiedDownload, String> {
    let name = installer_name(version, ext)?;
    let (r, v) = release(pre).await?;
    if !newer(&v, current) || v.to_string() != version {
        return Err("Daftar rilis berubah. Periksa kembali.".into());
    }
    let asset = r
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or("Installer tidak tersedia.")?;
    asset.expected_digest()?;
    asset.check_budget(budget)?;
    let mut res = request(
        &client()?,
        format!("https://github.com/{REPO}/releases/download/v{v}/{name}"),
        180,
    )
    .await?;
    if res.content_length().is_some_and(|n| n != asset.size) {
        return Err("Ukuran installer tidak sesuai rilis.".into());
    }
    let mut received = 0u64;
    let mut hash = Sha256::new();
    let mut last = 0;
    while let Some(chunk) = res.chunk().await.map_err(|_| "Unduhan terputus.")? {
        received += chunk.len() as u64;
        if received > asset.size {
            return Err("Unduhan melebihi ukuran rilis.".into());
        }
        sink.write_all(&chunk)
            .map_err(|_| "Tidak dapat menyimpan unduhan. Periksa ruang kosong.")?;
        hash.update(&chunk);
        let percent = (received * 100 / asset.size).min(99);
        if percent != last {
            progress(percent);
            last = percent;
        }
    }
    let digest = asset.verify(received, hash)?;
    sink.flush().map_err(|_| "Gagal menyimpan installer.")?;
    Ok(VerifiedDownload {
        size: received,
        digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_corruption_and_missing_digests() {
        let mut a = Asset {
            name: String::new(),
            size: 3,
            digest: Some(format!("sha256:{}", hex::encode(Sha256::digest(b"abc")))),
            state: "uploaded".into(),
        };
        assert!(a.check_budget(Some(2)).is_err());
        assert!(a.check_budget(Some(3)).is_ok());
        assert!(a.verify(3, Sha256::new().chain_update(b"abc")).is_ok());
        assert!(a.verify(3, Sha256::new().chain_update(b"abd")).is_err());
        assert!(a.verify(2, Sha256::new().chain_update(b"ab")).is_err());
        a.digest = None;
        assert!(a.verify(3, Sha256::new().chain_update(b"abc")).is_err());
        assert!(installer_name("../attack", "exe").is_err());
        assert!(installer_name("1.0.0", "zip").is_err());
    }
    #[test]
    fn filters_drafts_and_prereleases_and_compares_numbers() {
        let make = |tag: &str, draft: bool| Release {
            tag_name: tag.into(),
            name: None,
            body: None,
            published_at: None,
            prerelease: false,
            draft,
            assets: vec![],
        };
        let list = || {
            vec![
                make("v1.0.0-beta.2", false),
                make("v1.0.0-beta.10", false),
                make("v0.9.0", false),
                make("v2.0.0", true),
            ]
        };
        assert_eq!(select(list(), false).unwrap().1.to_string(), "0.9.0");
        let v = select(list(), true).unwrap().1;
        assert!(newer(&v, "1.0.0-beta.2"));
        assert!(!newer(&v, "1.0.0"));
    }
}
