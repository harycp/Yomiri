//! Read-only GitHub Releases update checker with strict semver comparison.
//! Never downloads or executes unsigned binaries — returns release metadata and the
//! official release page URL to open safely in the user's browser.

use std::time::Duration;

use yomiri_models::{YomiriError, YomiriResult, UpdateCheckResult};
use reqwest::Client;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    prerelease: bool,
    draft: bool,
}

/// Checks GitHub Releases for `<owner>/<repo>` and compares against `current_version`.
pub async fn check_github_updates(
    repo: &str,
    current_version: &str,
    include_prerelease: bool,
) -> YomiriResult<UpdateCheckResult> {
    let slug = repo.trim().trim_matches('/');
    let valid_slug = slug
        .split_once('/')
        .is_some_and(|(o, r)| !o.is_empty() && !r.is_empty() && !r.contains('/'));
    if !valid_slug {
        return Err(YomiriError::ValidationError(
            "Nama repositori pembaruan tidak valid.".to_string(),
        ));
    }

    let endpoint = if include_prerelease {
        format!("https://api.github.com/repos/{slug}/releases?per_page=10")
    } else {
        format!("https://api.github.com/repos/{slug}/releases/latest")
    };

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .user_agent(format!("yomiri/{current_version}"))
        .build()
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;

    let resp = client
        .get(&endpoint)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| {
            YomiriError::ServiceError(
                "Tidak dapat memeriksa pembaruan. Periksa koneksi internet Anda.".to_string(),
            )
        })?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateCheckResult {
            current_version: normalize_semver_str(current_version),
            latest_version: normalize_semver_str(current_version),
            has_update: false,
            release_name: format!("v{}", normalize_semver_str(current_version)),
            release_notes: String::new(),
            release_url: format!("https://github.com/{slug}/releases"),
            published_at: None,
            is_prerelease: false,
        });
    }

    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal memeriksa pembaruan (kode {}).",
            resp.status().as_u16()
        )));
    }

    let release = if include_prerelease {
        let list: Vec<GithubRelease> = resp
            .json()
            .await
            .map_err(|e| YomiriError::ParseError(e.to_string()))?;
        list.into_iter().find(|r| !r.draft)
    } else {
        let one: GithubRelease = resp
            .json()
            .await
            .map_err(|e| YomiriError::ParseError(e.to_string()))?;
        if one.draft { None } else { Some(one) }
    };

    let Some(rel) = release else {
        return Ok(UpdateCheckResult {
            current_version: normalize_semver_str(current_version),
            latest_version: normalize_semver_str(current_version),
            has_update: false,
            release_name: format!("v{}", normalize_semver_str(current_version)),
            release_notes: String::new(),
            release_url: format!("https://github.com/{slug}/releases"),
            published_at: None,
            is_prerelease: false,
        });
    };

    let cur_norm = normalize_semver_str(current_version);
    let latest_norm = normalize_semver_str(&rel.tag_name);
    let has_update = is_version_newer(&latest_norm, &cur_norm);

    Ok(UpdateCheckResult {
        current_version: cur_norm,
        latest_version: latest_norm.clone(),
        has_update,
        release_name: rel
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("v{latest_norm}")),
        release_notes: rel.body.unwrap_or_default(),
        release_url: rel.html_url,
        published_at: rel.published_at,
        is_prerelease: rel.prerelease,
    })
}

#[must_use]
pub fn normalize_semver_str(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

/// Returns `true` when `candidate` is strictly newer than `current` (semver major.minor.patch + prerelease).
#[must_use]
pub fn is_version_newer(candidate: &str, current: &str) -> bool {
    let (c_core, c_pre) = split_semver(candidate);
    let (cur_core, cur_pre) = split_semver(current);
    match c_core.cmp(&cur_core) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (c_pre.is_empty(), cur_pre.is_empty()) {
            (true, false) => true,  // stable > prerelease
            (false, true) => false, // prerelease < stable
            _ => c_pre > cur_pre,
        },
    }
}

fn split_semver(raw: &str) -> ([u64; 3], String) {
    let norm = normalize_semver_str(raw);
    let (core_part, pre) = norm
        .split_once('-')
        .map(|(a, b)| (a, b.to_string()))
        .unwrap_or((&norm, String::new()));
    let mut nums = [0u64; 3];
    for (i, part) in core_part.split('.').take(3).enumerate() {
        nums[i] = part.parse::<u64>().unwrap_or(0);
    }
    (nums, pre)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_version_newer("0.2.0", "0.1.0"));
        assert!(is_version_newer("v1.0.0", "0.9.9"));
        assert!(is_version_newer("0.2.0", "0.2.0-beta.1"));
        assert!(!is_version_newer("0.2.0-beta.1", "0.2.0"));
        assert!(!is_version_newer("0.1.0", "0.1.0"));
        assert!(!is_version_newer("0.0.9", "0.1.0"));
    }
}
