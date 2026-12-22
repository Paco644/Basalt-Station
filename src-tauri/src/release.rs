//! Basalt release fetching: first install and opt-in updates.
//! First Start installs the pinned `BASALT_VERSION`. The station checks
//! GitHub's `releases/latest` on startup and offers newer releases only
//! through the explicit update flow.

use crate::presets;
use sha2::Digest;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub type Progress = Arc<Mutex<Option<(String, f32)>>>;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct State {
    pub basalt_version: String,
}

pub fn load_state() -> std::io::Result<State> {
    let text = match std::fs::read_to_string(presets::state_file()) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(State::default());
        }
        Err(error) => return Err(error),
    };
    serde_json::from_str(&text).map_err(std::io::Error::other)
}

pub fn save_state(s: &State) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    std::fs::write(presets::state_file(), json)
}

/// The Basalt release installed on first Start. Bump this constant to move
/// the station to a newer Basalt; opt-in updates are handled separately.
pub const BASALT_VERSION: &str = "v0.10.0";
/// SHA-256 published by GitHub for the pinned Windows x64 archive.
pub const BASALT_VERSION_SHA256: &str =
    "sha256:4b73a23ae413702caa71bf60c27fcbc089a5cdb1756b135b4dc9d1ab848a19b6";

/// (tag, windows-x64 zip url) of the pinned release.
pub fn release_download() -> (String, String) {
    (BASALT_VERSION.to_string(), release_url(BASALT_VERSION))
}

pub fn release_url(tag: &str) -> String {
    format!(
        "https://github.com/jesdga95/basalt/releases/download/{tag}/basalt-{tag}-windows-x64.zip"
    )
}

fn windows_asset_name(tag: &str) -> String {
    format!("basalt-{tag}-windows-x64.zip")
}

fn parse_sha256(value: &str) -> Option<String> {
    let digest = value.strip_prefix("sha256:").unwrap_or(value);
    (digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| digest.to_ascii_lowercase())
}

/// Extract the canonical Windows asset and its authenticated GitHub digest.
/// Both are required: an update without verifiable bytes is not offered.
fn release_asset(v: &serde_json::Value, tag: &str) -> Option<(String, String)> {
    let assets = v.get("assets")?.as_array()?;
    assets.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        let url = asset.get("browser_download_url")?.as_str()?;
        if name != windows_asset_name(tag) || !validate_update_target(tag, url) {
            return None;
        }
        let digest = parse_sha256(asset.get("digest")?.as_str()?)?;
        Some((url.to_string(), digest))
    })
}

pub fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && !parse_version(tag).is_empty()
}

/// Only allow the canonical GitHub release asset for the requested tag.
pub fn validate_update_target(tag: &str, url: &str) -> bool {
    if !valid_tag(tag) {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return false;
    }
    let prefix = format!("/jesdga95/basalt/releases/download/{tag}/");
    parsed
        .path()
        .strip_prefix(&prefix)
        .is_some_and(|asset| !asset.contains('/') && asset.ends_with("-windows-x64.zip"))
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub tag: String,
    pub url: String,
    pub installed: String,
    /// SHA-256 digest supplied by GitHub for the archive.
    pub sha256: String,
}

/// `v0.10.0` -> `[0, 10, 0]`; non-numeric suffixes are ignored.
pub fn parse_version(tag: &str) -> Vec<u64> {
    tag.trim_start_matches('v')
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .filter_map(|n| n.parse::<u64>().ok())
        .collect()
}

/// True when `candidate` is strictly newer than `current`.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parse_version(candidate), parse_version(current));
    let len = a.len().max(b.len());
    for i in 0..len {
        match a
            .get(i)
            .copied()
            .unwrap_or(0)
            .cmp(&b.get(i).copied().unwrap_or(0))
        {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    false
}

/// The update offered by a `releases/latest` API response, if its tag
/// is newer than `installed` and the canonical Windows asset has a valid
/// GitHub SHA-256 digest.
pub fn update_from_release_json(v: &serde_json::Value, installed: &str) -> Option<UpdateInfo> {
    let tag = v.get("tag_name")?.as_str()?.to_string();
    if !valid_tag(&tag) || !version_newer(&tag, installed) {
        return None;
    }
    let (url, sha256) = release_asset(v, &tag)?;
    Some(UpdateInfo {
        tag,
        url,
        installed: installed.to_string(),
        sha256,
    })
}

/// Fetch the newest Basalt release; `Some` only when it is newer
/// than `installed`.
pub async fn latest_release(
    client: &reqwest::Client,
    installed: &str,
) -> Result<Option<UpdateInfo>, String> {
    let resp = client
        .get("https://api.github.com/repos/jesdga95/basalt/releases/latest")
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(update_from_release_json(&v, installed))
}

/// Fetch trusted metadata for a specific tag during installation. The
/// webview cannot supply a checksum that the backend will trust.
pub async fn release_by_tag(client: &reqwest::Client, tag: &str) -> Result<UpdateInfo, String> {
    if !valid_tag(tag) {
        return Err("invalid Basalt release tag".into());
    }
    let resp = client
        .get(format!(
            "https://api.github.com/repos/jesdga95/basalt/releases/tags/{tag}"
        ))
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if v.get("tag_name").and_then(|value| value.as_str()) != Some(tag) {
        return Err("GitHub returned a different release tag".into());
    }
    let (url, sha256) = release_asset(&v, tag)
        .ok_or_else(|| "release has no verified Windows x64 archive".to_string())?;
    Ok(UpdateInfo {
        tag: tag.to_string(),
        url,
        installed: String::new(),
        sha256,
    })
}

/// Verify a downloaded archive before it is extracted.
pub fn verify_sha256(path: &Path, expected: &str) -> std::io::Result<()> {
    use std::io::Read;

    let expected = parse_sha256(expected)
        .ok_or_else(|| std::io::Error::other("invalid expected SHA-256 digest"))?;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(std::io::Error::other(format!(
            "Basalt archive checksum mismatch (expected {expected}, got {actual})"
        )));
    }
    Ok(())
}

/// Stream a download to dest; keeps the shared progress handle updated.
pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    progress: &Progress,
) -> std::io::Result<()> {
    let mut resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .await
        .map_err(std::io::Error::other)?
        .error_for_status()
        .map_err(std::io::Error::other)?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest)?;
    let mut got: u64 = 0;
    while let Some(chunk) = resp.chunk().await.map_err(std::io::Error::other)? {
        use std::io::Write;
        file.write_all(&chunk)?;
        got += chunk.len() as u64;
        if total > 0 {
            let mut progress = progress
                .lock()
                .map_err(|error| std::io::Error::other(format!("progress lock failed: {error}")))?;
            *progress = Some((
                format!(
                    "downloading {} MiB / {} MiB",
                    got / 1048576,
                    total / 1048576
                ),
                got as f32 / total as f32 * 100.0,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(version_newer("v0.10.0", "v0.9.1"));
        assert!(version_newer("v0.10.1", "v0.10.0"));
        assert!(!version_newer("v0.10.0", "v0.10.0"));
        assert!(!version_newer("v0.9.9", "v0.10.0"));
        assert!(version_newer("v1.0", "v0.99.9"));
        assert_eq!(parse_version("v0.10.0-rc1"), vec![0, 10, 0]);
    }

    #[test]
    fn update_from_json_requires_verified_asset_metadata() {
        assert!(
            update_from_release_json(&serde_json::json!({"tag_name": "v0.11.0"}), "v0.10.0")
                .is_none()
        );
        let v = serde_json::json!({
            "tag_name": "v0.11.0",
            "assets": [{
                "name": "basalt-v0.11.0-windows-x64.zip",
                "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.11.0/basalt-v0.11.0-windows-x64.zip"
            }]
        });
        assert!(update_from_release_json(&v, "v0.10.0").is_none());
    }

    #[test]
    fn update_from_json_picks_windows_asset() {
        let digest = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
        let v = serde_json::json!({
            "tag_name": "v0.11.0",
            "assets": [
                {"name": "basalt-v0.11.0-linux-x64.zip", "browser_download_url": "https://example/linux.zip"},
                {"name": "basalt-v0.11.0-windows-x64.zip", "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.11.0/basalt-v0.11.0-windows-x64.zip", "digest": digest}
            ]
        });
        let u = update_from_release_json(&v, "v0.10.0").expect("newer");
        assert_eq!(u.url, release_url("v0.11.0"));
        assert_eq!(u.installed, "v0.10.0");
        assert_eq!(u.sha256, digest.trim_start_matches("sha256:"));
        // Same or older tag: no update.
        assert!(update_from_release_json(&v, "v0.11.0").is_none());
        assert!(
            update_from_release_json(&serde_json::json!({"tag_name": "v0.11.0"}), "v0.12.0")
                .is_none()
        );
    }

    #[test]
    fn checksum_verification_rejects_changed_bytes() {
        let path = std::env::temp_dir().join(format!(
            "basalt-station-sha256-test-{}.txt",
            std::process::id()
        ));
        std::fs::write(&path, b"abc").unwrap();
        assert!(verify_sha256(
            &path,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        .is_ok());
        assert!(verify_sha256(
            &path,
            "sha256:0000000000000000000000000000000000000000000000000000000000000000"
        )
        .is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn update_targets_reject_untrusted_urls() {
        assert!(validate_update_target("v0.11.0", &release_url("v0.11.0")));
        assert!(!validate_update_target(
            "v0.11.0",
            "https://example/win.zip"
        ));
        assert!(!validate_update_target(
            "v0.11.0",
            "https://github.com/jesdga95/basalt/releases/download/v0.11.0/other.zip"
        ));
        assert!(!validate_update_target(
            "v0.11.0",
            &(release_url("v0.11.0") + "?x=1")
        ));
    }
}
